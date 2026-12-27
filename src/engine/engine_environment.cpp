#include "engine_environment.h"

#include "config_snapshot_ffi.h"
#include "runtime_identity.h"
#include <fcitx5_windows/release_identity.h>

#include <fcitx-utils/environ.h>

#include <Windows.h>
#include <ShlObj.h>

#include <algorithm>
#include <cctype>
#include <cstdint>
#include <fstream>
#include <iterator>
#include <utility>

extern "C" std::size_t fcitx5_package_active_dirs_utf16(const wchar_t* install_root,
                                                        std::size_t install_root_len,
                                                        std::uint32_t kind, wchar_t* output,
                                                        std::size_t capacity);

namespace fcitx::windows::engine {

namespace {

template <typename Function>
Function resolveProcAddress(HMODULE module, const char* name) noexcept {
#if defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wcast-function-type-mismatch"
#endif
    const auto function = reinterpret_cast<Function>(GetProcAddress(module, name));
#if defined(__clang__)
#pragma clang diagnostic pop
#endif
    return function;
}

std::filesystem::path pathFromUtf8(std::string_view value) {
    if (value.empty())
        return {};
    const int size = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, value.data(),
                                         static_cast<int>(value.size()), nullptr, 0);
    if (size <= 0)
        return {};
    std::wstring wide(static_cast<std::size_t>(size), L'\0');
    return MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, value.data(),
                               static_cast<int>(value.size()), wide.data(), size) == size
               ? std::filesystem::path(wide)
               : std::filesystem::path{};
}

std::filesystem::path portableDataDirectory() {
    std::wstring modulePath(32'768, L'\0');
    const DWORD size =
        GetModuleFileNameW(nullptr, modulePath.data(), static_cast<DWORD>(modulePath.size()));
    if (size == 0 || size >= modulePath.size())
        return {};
    modulePath.resize(size);
    return fcitx::windows::platform::portableDataRootForModule(modulePath);
}

// The product data root that Control and Settings share: config.toml and the
// installed plugin packages live here. FCITX_USER_DATA_ROOT stands in for
// %LOCALAPPDATA% (Fcitx keeps its own data in its Fcitx5 subdirectory), and
// a portable copy sets it to its data directory, which is itself the root.
std::filesystem::path localDataDirectory() {
    const auto portableData = portableDataDirectory();
    if (const auto dataRoot = getEnvironment("FCITX_USER_DATA_ROOT");
        dataRoot && !dataRoot->empty()) {
        const auto root = pathFromUtf8(*dataRoot);
        if (!portableData.empty() && root.lexically_normal() == portableData.lexically_normal())
            return portableData;
        return root / "Fcitx5";
    }
    if (!portableData.empty())
        return portableData;
    PWSTR path = nullptr;
    if (FAILED(SHGetKnownFolderPath(FOLDERID_LocalAppData, KF_FLAG_DEFAULT, nullptr, &path)))
        return {};
    std::filesystem::path result(path);
    CoTaskMemFree(path);
    return result / kReleaseIdentity.data_directory;
}

std::string copyConfigUtf8(Fcitx5ConfigUtf8 value) {
    if (!value.ptr || value.len == 0)
        return {};
    return {reinterpret_cast<const char*>(value.ptr), value.len};
}

} // namespace

// Config Core owns parsing, validation, Current/LKG/default recovery, and the
// resolved product schema. This direct Fcitx adapter only copies the few
// values needed to configure upstream Fcitx objects.
// The data directory cannot change while the engine runs, so it is resolved once.
const std::filesystem::path& engineConfigPath() {
    static const std::filesystem::path path = [] {
        const auto data = localDataDirectory();
        return data.empty() ? std::filesystem::path{} : data / L"config.toml";
    }();
    return path;
}

std::optional<std::filesystem::file_time_type> configStamp() {
    std::error_code error;
    const auto& path = engineConfigPath();
    if (path.empty())
        return std::nullopt;
    const auto stamp = std::filesystem::last_write_time(path, error);
    if (error)
        return std::nullopt;
    return stamp;
}

EngineConfig readEngineConfig() {
    EngineConfig config;
    const auto data = localDataDirectory();
    if (!data.empty()) {
        const auto path = (data / L"config.toml").native();
        static_assert(sizeof(wchar_t) == sizeof(std::uint16_t));
        const Fcitx5ConfigUtf16 input{reinterpret_cast<const std::uint16_t*>(path.data()),
                                      path.size()};
        std::unique_ptr<void, decltype(&fcitx5_config_snapshot_destroy)> snapshot(
            fcitx5_config_snapshot_load_current_utf16(input), &fcitx5_config_snapshot_destroy);
        Fcitx5ConfigSnapshot view{};
        if (snapshot && fcitx5_config_snapshot_view(snapshot.get(), &view) != 0) {
            config.enabled.reserve(view.inputMethodCount);
            for (std::size_t index = 0; index < view.inputMethodCount; ++index) {
                auto id =
                    copyConfigUtf8(fcitx5_config_snapshot_input_method_at(snapshot.get(), index));
                if (!id.empty())
                    config.enabled.push_back(std::move(id));
            }
            if (auto value = copyConfigUtf8(view.defaultInputMethod); !value.empty())
                config.defaultInputMethod = std::move(value);
            if (auto value = copyConfigUtf8(view.hotkeyToggleInputMethod); !value.empty())
                config.hotkeyToggle = std::move(value);
            if (auto value = copyConfigUtf8(view.hotkeyNextInputMethod); !value.empty())
                config.hotkeyNext = std::move(value);
            config.vertical = copyConfigUtf8(view.candidateOrientation) != "horizontal";
            config.candidatePageSize = static_cast<int>(view.candidatePageSize);
            config.scrollMode = view.candidateScrollMode != 0;
            config.uiLanguage = copyConfigUtf8(view.uiLanguage);
            config.modeHint = view.uiModeHint != 0;
        }
    }
    // An unavailable ABI/path still fails soft to the same conservative
    // activation policy as Config Core's compiled defaults.
    if (config.enabled.empty())
        config.enabled = {"pinyin"};
    if (!config.defaultInputMethod || std::find(config.enabled.begin(), config.enabled.end(),
                                                *config.defaultInputMethod) == config.enabled.end())
        config.defaultInputMethod = config.enabled.front();
    if (!config.hotkeyToggle)
        config.hotkeyToggle = "Shift";
    if (!config.hotkeyNext)
        config.hotkeyNext = "Ctrl+Shift";
    return config;
}

namespace {

bool validAddonName(std::string_view name);

// The addon an input method runs on, from the Addon= line of its .conf file.
std::optional<std::string> inputMethodAddon(const std::filesystem::path& file) {
    std::ifstream input(file);
    std::string line;
    for (int count = 0; count < 256 && std::getline(input, line); ++count) {
        if (!line.empty() && line.back() == '\r')
            line.pop_back();
        if (line.starts_with("Addon=") && validAddonName(line.substr(6)))
            return line.substr(6);
    }
    return std::nullopt;
}

} // namespace

std::string startupAddonList(const EngineConfig& config,
                             const std::set<std::string>& packageAddons) {
    // fullwidth: Shift+Space full/half width. quickphrase: the pinyin "v" mode
    // and quick phrases. unicode: Ctrl+Alt+Shift+U character search. spell:
    // English word candidates in pinyin.
    std::set<std::string> addons{
        "windowskeyboard", "pinyin",    "punctuation", "pinyinhelper", "chttrans", "luaaddonloader",
        "imeapi",          "fullwidth", "quickphrase", "unicode",      "spell",
    };
    addons.insert(packageAddons.begin(), packageAddons.end());
    for (const auto& id : config.enabled) {
        if (id == "pinyin") {
            addons.insert("pinyin");
            addons.insert("punctuation");
            addons.insert("pinyinhelper");
        } else if (id == "rime" || id.starts_with("rime-")) {
            addons.insert("rime");
            addons.insert("notifications");
        } else if (id == "wbx" || id == "table" || id.starts_with("table-")) {
            addons.insert("table");
        }
    }
    // Any other built-in input method enabled in Settings needs its addon too.
    if (const auto data = getEnvironment("FCITX_DATA_DIRS"); data && !data->empty()) {
        const auto directory = pathFromUtf8(*data) / "inputmethod";
        for (const auto& id : config.enabled) {
            if (!validAddonName(id))
                continue;
            if (auto addon = inputMethodAddon(directory / pathFromUtf8(id + ".conf")))
                addons.insert(std::move(*addon));
        }
    }
    std::string joined;
    for (const auto& addon : addons) {
        if (!joined.empty())
            joined.push_back(',');
        joined.append(addon);
    }
    return joined;
}

namespace {

std::string utf8Path(const std::filesystem::path& path) {
    const auto& native = path.native();
    if (native.empty())
        return {};
    const int size =
        WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, native.data(),
                            static_cast<int>(native.size()), nullptr, 0, nullptr, nullptr);
    if (size <= 0)
        return {};
    std::string output(static_cast<std::size_t>(size), '\0');
    return WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, native.data(),
                               static_cast<int>(native.size()), output.data(), size, nullptr,
                               nullptr) == size
               ? output
               : std::string{};
}

} // namespace

// The executable name of a client process, so that "Share Input State: Program"
// keeps one Chinese/English state per application.
std::string programForProcess(std::uint32_t processId) {
    if (HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, processId)) {
        std::wstring path(MAX_PATH * 4, L'\0');
        DWORD size = static_cast<DWORD>(path.size());
        const BOOL found = QueryFullProcessImageNameW(process, 0, path.data(), &size);
        CloseHandle(process);
        if (found && size > 0) {
            path.resize(size);
            auto name = utf8Path(std::filesystem::path(path).filename());
            std::transform(name.begin(), name.end(), name.begin(), [](unsigned char ch) {
                return static_cast<char>(ch >= 'A' && ch <= 'Z' ? ch - 'A' + 'a' : ch);
            });
            if (!name.empty())
                return name;
        }
    }
    return "pid:" + std::to_string(processId);
}

namespace {

constexpr std::uint32_t kActivePackagePrefixes = 0;

constexpr std::uint32_t kActivePackageLibraryDirs = 1;

std::vector<std::filesystem::path> activePackageDirectories(const std::filesystem::path& dataRoot,
                                                            std::uint32_t kind) {
    const auto packageRoot = dataRoot / L"packages";
    const std::size_t required = fcitx5_package_active_dirs_utf16(
        packageRoot.c_str(), packageRoot.native().size(), kind, nullptr, 0);
    if (required == 0)
        return {};
    std::wstring directories(required, L'\0');
    if (fcitx5_package_active_dirs_utf16(packageRoot.c_str(), packageRoot.native().size(), kind,
                                         directories.data(),
                                         directories.size()) != directories.size()) {
        return {};
    }
    std::vector<std::filesystem::path> result;
    for (std::size_t begin = 0; begin <= directories.size();) {
        const auto end = std::min(directories.find(L';', begin), directories.size());
        if (end > begin)
            result.emplace_back(directories.substr(begin, end - begin));
        begin = end + 1;
    }
    return result;
}

bool validAddonName(std::string_view name) {
    return !name.empty() && name.size() <= 64 && std::all_of(name.begin(), name.end(), [](char c) {
        return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') ||
               c == '-' || c == '_';
    });
}

} // namespace

// Fcitx starts with --disable=all, so an installed plugin only works if its addons are in the
// --enable list: the addons it ships, and the addons its input methods run on (a table
// package ships only input method files that use the bundled "table" addon).
std::set<std::string> packageAddonNames() {
    std::set<std::string> addons;
    std::error_code error;
    const auto confFiles = [&error](const std::filesystem::path& directory) {
        std::vector<std::filesystem::path> files;
        for (std::filesystem::directory_iterator it(directory, error), end; !error && it != end;
             it.increment(error)) {
            std::error_code entryError;
            if (it->path().extension() == L".conf" && it->is_regular_file(entryError))
                files.push_back(it->path());
        }
        error.clear();
        return files;
    };
    for (const auto& prefix :
         activePackageDirectories(localDataDirectory(), kActivePackagePrefixes)) {
        const auto share = prefix / L"share" / L"fcitx5";
        for (const auto& file : confFiles(share / L"addon")) {
            if (const auto name = utf8Path(file.stem()); validAddonName(name))
                addons.insert(name);
        }
        for (const auto& file : confFiles(share / L"inputmethod")) {
            if (auto addon = inputMethodAddon(file))
                addons.insert(std::move(*addon));
        }
    }
    return addons;
}

namespace {

// Gettext locale names for Fcitx's own texts (option descriptions, addon
// and input method names), most preferred first: Settings' language, or the
// Windows display language when Settings follows the system.
std::vector<std::string> messageLocales(std::string tag) {
    if (tag.empty() || tag == "system") {
        tag.clear();
        wchar_t name[LOCALE_NAME_MAX_LENGTH]{};
        const LCID lcid = MAKELCID(GetUserDefaultUILanguage(), SORT_DEFAULT);
        if (const int length = LCIDToLocaleName(lcid, name, LOCALE_NAME_MAX_LENGTH, 0);
            length > 1) {
            for (int index = 0; index + 1 < length; ++index) {
                if (name[index] > 0x7F)
                    return {};
                tag.push_back(static_cast<char>(name[index]));
            }
        }
    }
    // "zh-Hant-TW" -> language "zh", region "TW"; scripts are dropped.
    std::vector<std::string> parts;
    for (std::size_t start = 0; start <= tag.size();) {
        const auto end = tag.find_first_of("-_", start);
        parts.push_back(tag.substr(start, end == std::string::npos ? end : end - start));
        if (end == std::string::npos)
            break;
        start = end + 1;
    }
    if (parts.empty() || parts.front().size() < 2 || parts.front().size() > 3)
        return {};
    std::string language = parts.front();
    std::transform(language.begin(), language.end(), language.begin(),
                   [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
    std::string region;
    bool traditional = false;
    for (std::size_t index = 1; index < parts.size(); ++index) {
        if (parts[index].size() == 2) {
            region = parts[index];
            std::transform(region.begin(), region.end(), region.begin(),
                           [](unsigned char c) { return static_cast<char>(std::toupper(c)); });
        } else if (parts[index] == "Hant") {
            traditional = true;
        }
    }
    std::vector<std::string> locales;
    if (language == "zh") {
        // Fcitx ships zh_CN and zh_TW only.
        if (region.empty())
            region = traditional ? "TW" : "CN";
        locales.push_back("zh_" + region);
        const bool hant = traditional || region == "TW" || region == "HK" || region == "MO";
        if (const std::string fallback = hant ? "zh_TW" : "zh_CN"; fallback != locales.front())
            locales.push_back(fallback);
        return locales;
    }
    if (!region.empty())
        locales.push_back(language + "_" + region);
    locales.push_back(language);
    return locales;
}

} // namespace

// Fcitx on Windows reads the language of its texts from these variables
// only: gettext from LANGUAGE/LC_MESSAGES, Fcitx's own .conf translations
// (Name[zh_CN]=...) from FCITX_LOCALE. A variable the user set wins.
void applyMessageLocale(const std::string& uiLanguage) {
    const auto locales = messageLocales(uiLanguage);
    if (locales.empty())
        return;
    std::string list;
    for (const auto& locale : locales) {
        if (!list.empty())
            list.push_back(':');
        list += locale;
    }
    // An empty variable counts as unset, as it does for gettext.
    const auto isSet = [](const char* name) {
        const auto value = getEnvironment(name);
        return value && !value->empty();
    };
    if (!isSet("LANGUAGE"))
        setEnvironment("LANGUAGE", list.c_str());
    // Gettext ignores LANGUAGE while the locale is "C", which is what it
    // reads on Windows when none of these is set.
    if (!isSet("LC_ALL") && !isSet("LC_MESSAGES") && !isSet("LANG"))
        setEnvironment("LC_MESSAGES", locales.front().c_str());
    if (!isSet("FCITX_LOCALE"))
        setEnvironment("FCITX_LOCALE", locales.front().c_str());
}

bool setupEnvironment() {
    std::wstring modulePath(32'768, L'\0');
    const DWORD size =
        GetModuleFileNameW(nullptr, modulePath.data(), static_cast<DWORD>(modulePath.size()));
    if (size == 0 || size >= modulePath.size())
        return false;
    modulePath.resize(size);
    const auto root = std::filesystem::path(modulePath).parent_path().parent_path();
    if (!getEnvironment("FCITX_USER_DATA_ROOT")) {
        const auto portableRoot = fcitx::windows::platform::portableDataRootForModule(modulePath);
        if (!portableRoot.empty()) {
            const auto portableData = utf8Path(portableRoot);
            if (portableData.empty())
                return false;
            setEnvironment("FCITX_USER_DATA_ROOT", portableData.c_str());
        }
    }
    using SetDefaultDirectories = BOOL(WINAPI*)(DWORD);
    using AddDirectory = DLL_DIRECTORY_COOKIE(WINAPI*)(PCWSTR);
    const HMODULE kernel = GetModuleHandleW(L"kernel32.dll");
    const auto setDefaultDirectories =
        kernel ? resolveProcAddress<SetDefaultDirectories>(kernel, "SetDefaultDllDirectories")
               : nullptr;
    const auto addDirectory =
        kernel ? resolveProcAddress<AddDirectory>(kernel, "AddDllDirectory") : nullptr;
    if (!setDefaultDirectories || !addDirectory ||
        !setDefaultDirectories(LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32 |
                               LOAD_LIBRARY_SEARCH_USER_DIRS) ||
        !addDirectory((root / "bin").c_str())) {
        return false;
    }
    const auto addon = utf8Path(root / "lib" / "fcitx5");
    const auto share = utf8Path(root / "share");
    const auto data = utf8Path(root / "share" / "fcitx5");
    const auto models = utf8Path(root / "lib" / "libime");
    if (addon.empty() || share.empty() || data.empty() || models.empty())
        return false;
    // Active packages each live in their own prefix. The patched Fcitx search
    // paths append the prefixes' share and lib/fcitx5 directories after the
    // built-in ones, and the addon packages' bin directories resolve the DLLs
    // their addons import.
    const auto dataRoot = localDataDirectory();
    std::string packagePrefixes;
    for (const auto& prefix : activePackageDirectories(dataRoot, kActivePackagePrefixes)) {
        const auto value = utf8Path(prefix);
        if (value.empty())
            continue;
        if (!packagePrefixes.empty())
            packagePrefixes.push_back(';');
        packagePrefixes.append(value);
    }
    for (const auto& library : activePackageDirectories(dataRoot, kActivePackageLibraryDirs)) {
        if (!addDirectory(library.c_str()))
            return false;
    }
    setEnvironment("FCITX_ADDON_DIRS", addon.c_str());
    setEnvironment("FCITX_PACKAGE_PREFIXES", packagePrefixes.c_str());
    setEnvironment("XDG_DATA_DIRS", share.c_str());
    setEnvironment("FCITX_DATA_DIRS", data.c_str());
    setEnvironment("LIBIME_MODEL_DIRS", models.c_str());
    // A scheme's JavaScript component that loops or keeps allocating would
    // otherwise hold every key: a call into a script ends after one second and
    // the scripts share at most 512 MB.
    if (!getEnvironment("RIME_JS_TIMEOUT_MS"))
        setEnvironment("RIME_JS_TIMEOUT_MS", "1000");
    if (!getEnvironment("RIME_JS_MEMORY_MB"))
        setEnvironment("RIME_JS_MEMORY_MB", "512");
    return true;
}

} // namespace fcitx::windows::engine
