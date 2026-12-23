#include "fcitx_runtime.h"
#include "fcitx_config_bridge.h"
#include "config_snapshot_ffi.h"
#include "engine_core_ffi.h"
#include "key_event.h"
#include "protocol_ffi.h"
#include "runtime_identity.h"
#include "status_icon.h"
#include <fcitx5_windows/release_identity.h>

#include <fcitx-utils/capabilityflags.h>
#include <fcitx-utils/environ.h>
#include <fcitx-utils/key.h>
#include <fcitx-utils/keysym.h>
#include <fcitx/action.h>
#include <fcitx/addonmanager.h>
#include <fcitx/globalconfig.h>
#include <fcitx/candidatelist.h>
#include <fcitx/inputcontext.h>
#include <fcitx/inputmethodengine.h>
#include <fcitx/inputmethodentry.h>
#include <fcitx/inputmethodgroup.h>
#include <fcitx/inputmethodmanager.h>
#include <fcitx/inputpanel.h>
#include <fcitx/instance.h>
#include <fcitx/menu.h>
#include <fcitx/statusarea.h>
#include <fcitx/userinterfacemanager.h>

#include <Windows.h>
#include <ShlObj.h>

#include <algorithm>
#include <cctype>
#include <chrono>
#include <cstdint>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <stdexcept>
#include <string>
#include <string_view>
#include <system_error>
#include <unordered_map>
#include <utility>
#include <vector>

extern "C" std::size_t fcitx5_package_active_dirs_utf16(const wchar_t* install_root,
                                                        std::size_t install_root_len,
                                                        std::uint32_t kind, wchar_t* output,
                                                        std::size_t capacity);

namespace fcitx::windows::engine {
namespace {

constexpr int kMaximumCandidateViews = 128;

struct EngineConfig {
    std::vector<std::string> enabled;
    std::optional<std::string> defaultInputMethod;
    std::optional<std::string> hotkeyToggle;
    std::optional<std::string> hotkeyNext;
    bool vertical{true};
    std::optional<int> candidatePageSize;
    bool scrollMode{};
    // Settings' display language: a tag such as "zh-CN", or "system".
    std::string uiLanguage;
    // Whether a switch of input mode or scheme shows a hint beside the caret.
    bool modeHint{true};
};

// Number of candidates reachable through the list's bulk API, or -1 when the
// list must be read page by page. Rime implements candidateFromAll() but
// reports totalSize() == -1, so in scroll mode its candidates are counted by
// reading ahead until the list ends; without that the expanded grid never
// opens for Rime.
int bulkCandidateCount(const CandidateList& list, bool scrollMode) {
    const auto* bulk = list.toBulk();
    if (!bulk)
        return -1;
    if (const int total = bulk->totalSize(); total >= 0)
        return total;
    if (!scrollMode)
        return -1;
    int count = 0;
    try {
        while (count < kMaximumCandidateViews) {
            (void)bulk->candidateFromAll(count);
            ++count;
        }
    } catch (const std::exception&) {
    }
    return count > list.size() ? count : -1;
}

const CandidateWord& candidateAt(const CandidateList& list, bool bulk, int index) {
    return bulk ? list.toBulk()->candidateFromAll(index) : list.candidate(index);
}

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
    return true;
}

struct KeyHash {
    std::size_t operator()(const ClientContextKey& key) const noexcept {
        const auto high = static_cast<std::size_t>(key.contextId >> 32U);
        const auto low = static_cast<std::size_t>(key.contextId);
        const auto connectionHigh = static_cast<std::size_t>(key.connectionId >> 32U);
        const auto connectionLow = static_cast<std::size_t>(key.connectionId);
        return (static_cast<std::size_t>(key.processId) * 0x9e3779b1U) ^
               (connectionHigh * 0x85ebca6bU) ^ connectionLow ^ high ^ low;
    }
};

// RAII owner of the Rust `fcitx5-engine-core` context/composition/revision
// ledger (E2 cutover: the ledger is the single authoritative owner; the C++
// `nextCompositionId`/`compositions`/`revisions` maps are deleted).
class EngineLedger final {
  public:
    EngineLedger() : handle_(fcitx5_engine_core_ledger_new()) {}
    ~EngineLedger() { fcitx5_engine_core_ledger_free(handle_); }
    EngineLedger(const EngineLedger&) = delete;
    EngineLedger& operator=(const EngineLedger&) = delete;
    [[nodiscard]] void* get() const noexcept { return handle_; }

  private:
    void* handle_;
};

FcitxEngineContextKeyC toLedgerKey(const ClientContextKey& key) {
    return FcitxEngineContextKeyC{key.processId, key.connectionId, key.contextId};
}

FcitxEngineCaretC toLedgerCaret(const FcitxCaretRectC& caret) {
    return FcitxEngineCaretC{caret.valid, caret.left,   caret.top,
                             caret.right, caret.bottom, caret.dpi};
}

FcitxCaretRectC fromLedgerCaret(const FcitxEngineCaretC& caret) {
    return FcitxCaretRectC{caret.valid, caret.left,   caret.top,
                           caret.right, caret.bottom, caret.dpi};
}

class EngineInputContext final : public InputContext {
  public:
    struct DeleteSurroundingOperation {
        std::int32_t offset{};
        std::uint32_t size{};
    };

    struct ForwardKeyOperation {
        std::uint32_t sym{};
        std::uint32_t states{};
        std::int32_t code{};
        bool release{};
    };

    explicit EngineInputContext(InputContextManager& manager, const std::string& program = "tsf")
        : InputContext(manager, program) {
        setEnablePreedit(true);
        setCapabilityFlags(CapabilityFlags{CapabilityFlag::Preedit, CapabilityFlag::SurroundingText,
                                           CapabilityFlag::ClientSideInputPanel});
        created();
    }

    ~EngineInputContext() override { destroy(); }

    const char* frontend() const override { return "tsf"; }

    std::string takeCommit() { return std::exchange(commit_, {}); }
    std::optional<DeleteSurroundingOperation> takeDeleteSurroundingText() {
        return std::exchange(deleteSurroundingText_, std::nullopt);
    }
    std::optional<ForwardKeyOperation> takeForwardKey() {
        return std::exchange(forwardKey_, std::nullopt);
    }
    bool applySurroundingText(const FcitxKeyRequestC& request,
                              const FcitxEngineKeyDecisionC& decision) {
        // E3: the surrounding-text decision is Rust-owned; this adapter only
        // executes the returned action against Fcitx.
        if (decision.surroundingAction == FCITX_ENGINE_CORE_SURROUNDING_TEXT_ACTION_SET) {
            const std::string text =
                request.surroundingText.data
                    ? std::string(reinterpret_cast<const char*>(request.surroundingText.data),
                                  request.surroundingText.len)
                    : std::string{};
            surroundingText().setText(text, request.surroundingCursor, request.surroundingAnchor);
            surroundingTextValid_ = true;
        } else {
            surroundingText().invalidate();
            surroundingTextValid_ = false;
        }
        return decision.surroundingUpdate != 0;
    }

    [[nodiscard]] bool hasSurroundingText() const noexcept { return surroundingTextValid_; }

  private:
    void commitStringImpl(const std::string& text) override { commit_ += text; }
    void forwardKeyImpl(const ForwardKeyEvent& key) override {
        const auto rawKey = key.rawKey();
        forwardKey_ = ForwardKeyOperation{static_cast<std::uint32_t>(rawKey.sym()),
                                          static_cast<std::uint32_t>(rawKey.states().toInteger()),
                                          rawKey.code(), key.isRelease()};
    }
    void deleteSurroundingTextImpl(int offset, unsigned int size) override {
        deleteSurroundingText_ = DeleteSurroundingOperation{static_cast<std::int32_t>(offset),
                                                            static_cast<std::uint32_t>(size)};
    }
    void updatePreeditImpl() override {}

    std::string commit_;
    std::optional<DeleteSurroundingOperation> deleteSurroundingText_;
    std::optional<ForwardKeyOperation> forwardKey_;
    bool surroundingTextValid_{};
};

std::pair<std::string, std::uint32_t> readPreedit(EngineInputContext& context) {
    const auto& client = context.inputPanel().clientPreedit();
    const auto& server = context.inputPanel().preedit();
    const Text& selected = client.empty() ? server : client;
    std::string text = selected.toString();
    int cursor = selected.cursor();
    if (cursor < 0)
        cursor = static_cast<int>(text.size());
    cursor = std::clamp(cursor, 0, static_cast<int>(text.size()));
    return {std::move(text), static_cast<std::uint32_t>(cursor)};
}

bool warmupHasNoUserState(EngineInputContext& context) {
    if (!context.takeCommit().empty() || context.takeDeleteSurroundingText() ||
        context.takeForwardKey()) {
        return false;
    }
    if (const auto [preedit, caret] = readPreedit(context); !preedit.empty() || caret != 0) {
        return false;
    }
    const auto candidateList = context.inputPanel().candidateList();
    return !candidateList || candidateList->empty();
}

// E5-1: snapshot/status canonicalization is Rust-owned. The adapter maps the
// Rust content-locale code back to the display string and fetches the
// canonical short label through the C ABI.
std::string contentLocaleToString(int locale) {
    switch (locale) {
    case FCITX_ENGINE_CORE_CONTENT_LOCALE_ZH_CN:
        return "zh-CN";
    case FCITX_ENGINE_CORE_CONTENT_LOCALE_JA_JP:
        return "ja-JP";
    case FCITX_ENGINE_CORE_CONTENT_LOCALE_KO_KR:
        return "ko-KR";
    case FCITX_ENGINE_CORE_CONTENT_LOCALE_EN_US:
        return "en-US";
    default:
        return {};
    }
}

std::string shortLabelFromRust(std::string_view text) {
    std::uint8_t buffer[16]{};
    const auto written = fcitx5_engine_core_status_short_label(
        reinterpret_cast<const std::uint8_t*>(text.data()), text.size(), buffer, sizeof(buffer));
    if (written > sizeof(buffer))
        return {};
    return std::string(reinterpret_cast<const char*>(buffer), written);
}

// E5-3: canonical snapshot blob serialization. The blob format is
// Rust-authoritative (`rust/engine-core/src/snapshot.rs`); these helpers only
// marshal `RuntimeResult` in/out of that byte format for the pending store.
} // namespace

class FcitxRuntime::Impl final {
  public:
    std::unique_ptr<Instance> instance;
    std::unordered_map<ClientContextKey, std::unique_ptr<EngineInputContext>, KeyHash> contexts;
    std::unique_ptr<EngineInputContext> warmupContext;
    EngineInputContext* focused{};
    // Rust-authoritative context/composition/revision ledger (E2 cutover).
    // The ledger also owns the per-context product state maps
    // (`carets`/`popupAllowed`/`selectedOverride`/`inputMethodOverridden`).
    EngineLedger ledger;
    // Immutable snapshot of config.toml, loaded once at startup. The input
    // hot path (processKey) reads this in memory instead of reopening and
    // re-parsing the file on every keystroke.
    EngineConfig config;
    // config.toml's modification time when `config` was last read.
    std::optional<std::filesystem::file_time_type> configReadStamp;

    // The engine starts with only the addons of the startup configuration, so
    // an input method enabled later has no entry until the engine restarts.
    // Leaving it out keeps the switch hotkeys from cycling onto it.
    void dropUnavailableInputMethods(EngineConfig& next) {
        auto& manager = instance->inputMethodManager();
        // Fcitx lists the input methods of every installed addon, also of one that is
        // disabled (Rime in Safe Mode) or has failed to load.
        const auto available = [this, &manager](const std::string& id) {
            const auto* entry = manager.entry(id);
            const auto* addon =
                entry ? instance->addonManager().addonInfo(entry->addon()) : nullptr;
            return addon && addon->isEnabled();
        };
        std::erase_if(next.enabled, [&available](const std::string& id) { return !available(id); });
        // When none of the configured input methods loads, Pinyin keeps the user typing
        // instead of the engine refusing to start and being restarted over and over. The
        // default goes first, so the others stay unloaded when it works.
        const auto loads = [this](const std::string& id) {
            return instance->inputMethodEngine(id) != nullptr;
        };
        const std::string preferred = next.defaultInputMethod.value_or("");
        const bool usable =
            (std::find(next.enabled.begin(), next.enabled.end(), preferred) != next.enabled.end() &&
             loads(preferred)) ||
            std::any_of(next.enabled.begin(), next.enabled.end(), loads);
        if (!usable && available("pinyin")) {
            next.enabled.assign(1, "pinyin");
        }
    }

    // Loads the engine of `id` unless it is loaded, and gives it the page size from
    // Settings. Every switch goes through here: only the default input method is loaded
    // at startup, and idle ones are released. Returns whether `id` can be used.
    bool prepareInputMethod(const std::string& id) {
        if (!instance->inputMethodManager().entry(id) || !instance->inputMethodEngine(id))
            return false;
        applyPageSizeTo(id);
        return true;
    }

    // Releases an engine once no window has used it for a while; its dictionaries take
    // tens of megabytes. It loads again on the next switch. Only engines known to survive
    // being loaded twice in one process are listed; an addon's destructor normally runs
    // only when the engine exits.
    void releaseIdleInputMethods() {
        const auto now = std::chrono::steady_clock::now();
        std::set<std::string> used;
        const auto& manager = instance->inputMethodManager();
        const auto use = [&used, &manager](const std::string& id) {
            if (const auto* entry = manager.entry(id))
                used.insert(entry->addon());
        };
        use(manager.currentGroup().defaultInputMethod());
        if (warmupContext)
            use(instance->inputMethod(warmupContext.get()));
        for (const auto& [contextKey, context] : contexts)
            use(instance->inputMethod(context.get()));
        for (const char* addon : {"pinyin", "rime"}) {
            if (used.contains(addon) || !instance->addonManager().lookupAddon(addon)) {
                idleSince.erase(addon);
                continue;
            }
            const auto since = idleSince.try_emplace(addon, now).first->second;
            if (now - since < inputMethodIdleTime)
                continue;
            idleSince.erase(addon);
            instance->addonManager().unloadAddon(addon);
        }
    }

    // When each loaded but unused engine was first seen unused.
    std::map<std::string, std::chrono::steady_clock::time_point> idleSince;
    std::chrono::milliseconds inputMethodIdleTime = std::chrono::minutes(5);

    void ensureInputMethods() {
        auto& manager = instance->inputMethodManager();
        manager.refresh();
        configReadStamp = configStamp();
        config = readEngineConfig();
        dropUnavailableInputMethods(config);
        applyInputMethodGroup();
    }

    // Rebuilds the current group from `config`. setGroup resets the input
    // method of every input context, so this runs only when the list or the
    // default changed.
    void applyInputMethodGroup() {
        auto& manager = instance->inputMethodManager();
        InputMethodGroup group = manager.currentGroup();
        auto& items = group.inputMethodList();
        auto contains = [&items](const std::string& name) {
            return std::any_of(items.begin(), items.end(),
                               [&](const auto& item) { return item.name() == name; });
        };
        const std::string previousDefault = group.defaultInputMethod();
        // Config Core owns the enabled list and its order, so an input method
        // removed in Settings also leaves the switch cycle.
        items.clear();
        for (const std::string& id : config.enabled) {
            if (manager.entry(id) && !contains(id)) {
                items.emplace_back(id);
            }
        }
        // Only the default input method is loaded here; the others load when the
        // user switches to them. A switch hotkey has its own, longer deadline for
        // that (`may_switch_input_method` in protocol-core).
        const auto usable = [this, &contains](const std::string& id) {
            return contains(id) && prepareInputMethod(id);
        };
        std::string selected;
        const std::string configuredDefault = config.defaultInputMethod.value_or("");
        if (!configuredDefault.empty() && usable(configuredDefault)) {
            selected = configuredDefault;
        }
        if (selected.empty() && !previousDefault.empty() && previousDefault != "keyboard-us" &&
            usable(previousDefault)) {
            selected = previousDefault;
        }
        for (auto fallback = config.enabled.begin();
             selected.empty() && fallback != config.enabled.end(); ++fallback) {
            if (usable(*fallback))
                selected = *fallback;
        }
        if (selected.empty())
            return;
        const auto keyboard = std::find_if(items.begin(), items.end(), [](const auto& item) {
            return item.name() == "keyboard-us";
        });
        if (!manager.entry("keyboard-us"))
            throw std::runtime_error("Windows keyboard passthrough addon is unavailable");
        if (keyboard == items.end())
            items.insert(items.begin(), InputMethodGroupItem("keyboard-us"));
        else if (keyboard != items.begin())
            std::rotate(items.begin(), keyboard, std::next(keyboard));
        group.setDefaultInputMethod(selected);
        manager.setGroup(std::move(group));
        manager.save();
        switchedForAll = false;
        switchedPrograms.clear();
        // A window the user had switched by hotkey keeps that input method on
        // its next key. A new default from Settings must win there too, not
        // only in windows that were never switched.
        for (auto& [contextKey, context] : contexts) {
            const FcitxEngineContextKeyC ledgerKey = toLedgerKey(contextKey);
            (void)fcitx5_engine_core_set_input_method_overridden(ledger.get(), &ledgerKey, 0);
            if (instance->inputMethod(context.get()) != selected)
                instance->setCurrentInputMethod(context.get(), selected, true);
        }
        // With no window focused, the status Settings and the language bar
        // read is the warm-up context's; it must show the new default too.
        if (warmupContext && instance->inputMethod(warmupContext.get()) != selected)
            instance->setCurrentInputMethod(warmupContext.get(), selected, true);
        dispatchPendingEvents();
    }

    // Fcitx copies a switch to the other input contexts that share input state
    // (Settings > Advanced > Share Input State). Those contexts must then keep the
    // shared input method instead of being reset to the default on their next key.
    // Pinyin learns from every commit, but Fcitx saves only after a long idle
    // period or on exit; a crash or forced restart would lose what it learned.
    bool userDataUnsaved{};
    std::chrono::steady_clock::time_point lastCommit;

    bool switchedForAll{};
    std::set<std::string> switchedPrograms;

    void recordSharedSwitch(const EngineInputContext& context) {
        switchedForAll = true;
        switchedPrograms.insert(context.program());
    }

    bool sharesSwitch(const EngineInputContext& context) const {
        switch (instance->globalConfig().shareInputState()) {
        case PropertyPropagatePolicy::All:
            return switchedForAll;
        case PropertyPropagatePolicy::Program:
            return switchedPrograms.contains(context.program());
        default:
            return false;
        }
    }

    void toggleInputMethod(const EngineConfig& config, const ClientContextKey& key,
                           EngineInputContext& context) {
        auto& manager = instance->inputMethodManager();
        const std::string current = instance->inputMethod(&context);
        if (current == "keyboard-us") {
            const auto defaultName = config.defaultInputMethod.value_or("pinyin");
            if (prepareInputMethod(defaultName))
                instance->setCurrentInputMethod(&context, defaultName, true);
        } else if (manager.entry("keyboard-us")) {
            instance->setCurrentInputMethod(&context, "keyboard-us", true);
        }
        // The per-key reset to the group default below must not undo a user
        // switch on the following keystroke.
        const FcitxEngineContextKeyC ledgerKey = toLedgerKey(key);
        (void)fcitx5_engine_core_set_input_method_overridden(ledger.get(), &ledgerKey, 1);
        recordSharedSwitch(context);
    }

    void nextInputMethod(const EngineConfig& config, const ClientContextKey& key,
                         EngineInputContext& context) {
        const std::string current = instance->inputMethod(&context);
        const std::size_t count = config.enabled.size();
        const auto iter = std::find(config.enabled.begin(), config.enabled.end(), current);
        const std::size_t first = iter == config.enabled.end()
                                      ? 0
                                      : static_cast<std::size_t>(iter - config.enabled.begin()) + 1;
        // One that fails to load is skipped, so it cannot block the cycle.
        for (std::size_t step = 0; step < count; ++step) {
            const std::string& next = config.enabled[(first + step) % count];
            if (!prepareInputMethod(next))
                continue;
            instance->setCurrentInputMethod(&context, next, true);
            const FcitxEngineContextKeyC ledgerKey = toLedgerKey(key);
            (void)fcitx5_engine_core_set_input_method_overridden(ledger.get(), &ledgerKey, 1);
            recordSharedSwitch(context);
            return;
        }
    }

    EngineInputContext& contextFor(const ClientContextKey& key) {
        auto found = contexts.find(key);
        if (found != contexts.end())
            return *found->second;
        for (auto iterator = contexts.begin(); iterator != contexts.end();) {
            if (iterator->first.processId == key.processId &&
                iterator->first.contextId == key.contextId &&
                iterator->first.connectionId != key.connectionId) {
                iterator = eraseContext(iterator);
            } else {
                ++iterator;
            }
        }
        auto context = std::make_unique<EngineInputContext>(instance->inputContextManager(),
                                                            programForProcess(key.processId));
        auto* result = context.get();
        contexts.emplace(key, std::move(context));
        return *result;
    }

    decltype(contexts)::iterator eraseContext(decltype(contexts)::iterator iterator) {
        auto* context = iterator->second.get();
        try {
            context->reset();
            if (context->hasFocus())
                context->focusOut();
        } catch (...) {
        }
        if (focused == context)
            focused = nullptr;
        const FcitxEngineContextKeyC ledgerKey = toLedgerKey(iterator->first);
        fcitx5_engine_core_ledger_forget(ledger.get(), &ledgerKey);
        return contexts.erase(iterator);
    }

    void applyFcitxPageSize() {
        if (!config.candidatePageSize)
            return;
        RawConfig raw;
        instance->globalConfig().save(raw);
        raw.setValueByPath("Behavior/DefaultPageSize", std::to_string(*config.candidatePageSize));
        instance->globalConfig().load(raw, true);
        for (const std::string& id : config.enabled)
            applyPageSizeTo(id);
    }

    // Pinyin, shuangpin and the tables page with their own PageSize option and
    // ignore DefaultPageSize, so the Settings value goes to each input method
    // that has one. One that is not loaded gets it when it loads.
    void applyPageSizeTo(const std::string& id) {
        if (!config.candidatePageSize)
            return;
        const auto* entry = instance->inputMethodManager().entry(id);
        if (!entry || !entry->isConfigurable())
            return;
        auto* engine =
            static_cast<InputMethodEngine*>(instance->addonManager().lookupAddon(entry->addon()));
        if (!engine)
            return;
        const auto* configuration = engine->getConfigForInputMethod(*entry);
        if (!configuration)
            return;
        // The input methods accept 3 to 10 candidates per page and fall back
        // to their default outside that range.
        const std::string pageSize = std::to_string(std::clamp(*config.candidatePageSize, 3, 10));
        RawConfig current;
        configuration->save(current);
        // Pinyin keeps PageSize at the top level, the tables in [Table].
        for (const char* path : {"PageSize", "Table/PageSize"}) {
            const auto* value = current.valueByPath(path);
            if (!value)
                continue;
            if (*value != pageSize) {
                RawConfig update;
                // Tables take the [Table] section itself.
                update.setValueByPath("PageSize", pageSize);
                engine->setConfigForInputMethod(*entry, update);
            }
            break;
        }
    }

    void dispatchPendingEvents() {
        if (instance)
            instance->eventDispatcher().dispatchPending();
    }

    RuntimeResult collectResult(const ClientContextKey& key, EngineInputContext& context,
                                bool handled) {
        dispatchPendingEvents();
        RuntimeResult output;
        output.handled = handled;
        const FcitxEngineContextKeyC ledgerKey = toLedgerKey(key);
        int popupAllowed = 0;
        if (fcitx5_engine_core_popup_allowed(ledger.get(), &ledgerKey, &popupAllowed))
            output.popupAllowed = popupAllowed != 0;
        output.contentLocaleUtf8 =
            contentLocaleToString(fcitx5_engine_core_content_locale_for_input_method(
                instance ? instance->inputMethod(&context).c_str() : ""));
        output.commitUtf8 = context.takeCommit();
        if (!output.commitUtf8.empty()) {
            lastCommit = std::chrono::steady_clock::now();
            userDataUnsaved = true;
        }
        auto [preedit, caretOffset] = readPreedit(context);
        output.preeditUtf8 = std::move(preedit);
        output.preeditCaretUtf8 = caretOffset;
        if (const auto operation = context.takeDeleteSurroundingText()) {
            output.deleteSurroundingText = true;
            output.deleteSurroundingOffset = operation->offset;
            output.deleteSurroundingSize = operation->size;
        }
        if (const auto operation = context.takeForwardKey()) {
            output.forwardKey = true;
            output.forwardKeySym = operation->sym;
            output.forwardKeyStates = operation->states;
            output.forwardKeyCode = operation->code;
            output.forwardKeyRelease = operation->release;
        }
        const auto candidateList = context.inputPanel().candidateList();
        const bool hasCandidates = candidateList && !candidateList->empty();
        std::uint64_t composition = 0;
        std::uint64_t revision = 0;
        // An empty preedit terminates the typing composition.  Fcitx may
        // briefly retain its old candidate list while processing Backspace,
        // but that stale list must not keep the Rust/TSF composition alive.
        (void)fcitx5_engine_core_ledger_end_result(
            ledger.get(), &ledgerKey, !output.preeditUtf8.empty() ? 1 : 0, &composition, &revision);
        if (hasCandidates) {
            const int fcitxPageSize = std::clamp(candidateList->size(), 0, kMaximumCandidateViews);
            // Rime exposes a BulkCandidateList whose totalSize() and
            // globalCursorIndex() are -1. Outside scroll mode it is read as an
            // ordinary pageable list, so the UI gets page-local candidates
            // plus a valid selection; in scroll mode its candidates are
            // counted ahead (bulkCandidateCount) so the grid can expand.
            const int reportedTotal = bulkCandidateCount(*candidateList, config.scrollMode);
            const bool realBulk = reportedTotal >= 0;
            const int pageSize = realBulk
                                     ? std::clamp(config.candidatePageSize.value_or(fcitxPageSize),
                                                  1, kMaximumCandidateViews)
                                     : fcitxPageSize;
            output.candidatePageSize = static_cast<std::uint32_t>(pageSize);
            const int size =
                realBulk ? std::clamp(reportedTotal, 0, kMaximumCandidateViews) : fcitxPageSize;
            output.candidateBulk = realBulk;
            output.candidateEnd = !realBulk || (reportedTotal >= 0 && size >= reportedTotal);
            int cursor = candidateList->cursorIndex();
            if (const auto* bulkCursor = candidateList->toBulkCursor()) {
                const int global = bulkCursor->globalCursorIndex();
                if (global >= 0)
                    cursor = global;
            }
            std::uint32_t overrideValue = 0;
            if (fcitx5_engine_core_selected_override(ledger.get(), &ledgerKey, &overrideValue)) {
                cursor = static_cast<int>(overrideValue);
            }
            if (cursor >= 0 && cursor < size)
                output.selectedCandidate = static_cast<std::uint32_t>(cursor);
            int page = 0;
            if (const auto* pageable = candidateList->toPageable(); pageable) {
                page = (std::max)(0, pageable->currentPage());
                output.candidatePage = static_cast<std::uint32_t>(page);
            }
            const int dimension = (std::max)(1, pageSize);
            output.candidates.reserve(static_cast<std::size_t>(size));
            for (int index = 0; index < size; ++index) {
                const auto& word = candidateAt(*candidateList, realBulk, index);
                std::string label;
                if (!realBulk) {
                    label = candidateList->label(index).toString();
                } else if (config.scrollMode) {
                    std::uint32_t scrollOffset = 0;
                    if (fcitx5_engine_core_scroll_label_offset(
                            config.vertical ? 1 : 0,
                            static_cast<std::uint32_t>((std::max)(0, cursor)),
                            static_cast<std::uint32_t>(index),
                            static_cast<std::uint32_t>(dimension), static_cast<std::uint32_t>(size),
                            &scrollOffset)) {
                        label = std::to_string(scrollOffset + 1U);
                    }
                } else if (index >= page * dimension && index < (page + 1) * dimension) {
                    label = std::to_string(index - page * dimension + 1);
                }
                output.candidates.push_back(CandidateView{
                    (composition << 8U) | static_cast<std::uint64_t>(index + 1), std::move(label),
                    word.text().toString(), word.comment().toString()});
            }
            output.candidateTotal = static_cast<std::uint32_t>(size);
            if (realBulk)
                output.candidateTotal = static_cast<std::uint32_t>(reportedTotal);
            // An empty preedit terminates the typing session. Do not expose
            // the stale Fcitx candidate list as a prediction popup: Backspace
            // must close the real candidate window immediately.
            output.candidateVisibility = output.preeditUtf8.empty() ? 0U : 1U;
        }
        output.compositionId = composition;
        output.revision = revision;
        FcitxEngineCaretC caretC{};
        if (fcitx5_engine_core_caret(ledger.get(), &ledgerKey, &caretC))
            output.caret = fromLedgerCaret(caretC);
        // E5-2: the canonical snapshot payload budgets are Rust-validated;
        // fail closed if the snapshot exceeds the wire limits.
        FcitxEngineSnapshotC snapshot{};
        snapshot.handled = output.handled ? 1U : 0U;
        snapshot.commitUtf8Len = output.commitUtf8.size();
        snapshot.preeditUtf8Len = output.preeditUtf8.size();
        snapshot.preeditCaretUtf8 = output.preeditCaretUtf8;
        snapshot.compositionId = output.compositionId;
        snapshot.revision = output.revision;
        snapshot.candidateCount = static_cast<std::uint32_t>(output.candidates.size());
        std::size_t labelMax = 0;
        std::size_t textMax = 0;
        std::size_t commentMax = 0;
        for (const auto& candidate : output.candidates) {
            labelMax = (std::max)(labelMax, candidate.labelUtf8.size());
            textMax = (std::max)(textMax, candidate.textUtf8.size());
            commentMax = (std::max)(commentMax, candidate.commentUtf8.size());
        }
        snapshot.candidateLabelLenMax = labelMax;
        snapshot.candidateTextLenMax = textMax;
        snapshot.candidateCommentLenMax = commentMax;
        snapshot.contentLocaleUtf8Len = output.contentLocaleUtf8.size();
        snapshot.selectedCandidate = output.selectedCandidate;
        snapshot.candidatePage = output.candidatePage;
        snapshot.candidateTotal = output.candidateTotal;
        snapshot.candidateVisibility = output.candidateVisibility;
        snapshot.candidatePageSize = output.candidatePageSize;
        snapshot.candidateBulk = output.candidateBulk ? 1U : 0U;
        snapshot.candidateEnd = output.candidateEnd ? 1U : 0U;
        snapshot.deleteSurroundingText = output.deleteSurroundingText ? 1U : 0U;
        snapshot.deleteSurroundingOffset = output.deleteSurroundingOffset;
        snapshot.deleteSurroundingSize = output.deleteSurroundingSize;
        snapshot.forwardKey = output.forwardKey ? 1U : 0U;
        snapshot.forwardKeySym = output.forwardKeySym;
        snapshot.forwardKeyStates = output.forwardKeyStates;
        snapshot.forwardKeyCode = output.forwardKeyCode;
        snapshot.forwardKeyRelease = output.forwardKeyRelease ? 1U : 0U;
        snapshot.caretValid = output.caret.valid ? 1U : 0U;
        snapshot.popupAllowed = output.popupAllowed ? 1U : 0U;
        if (fcitx5_engine_core_validate_snapshot(&snapshot) == 0) {
            throw std::invalid_argument("invalid engine snapshot");
        }
        return output;
    }
};

// 083: flat ABI projection of RuntimeResult. The Rust ledger owns the
// authoritative snapshot form; no serialization format crosses the FFI edge
// (the previous hand-rolled C++ blob codec was deleted).
namespace {

Fcitx5EngineSnapshotRecordC toRecordC(const CandidateView& candidate) noexcept {
    const auto label = reinterpret_cast<const std::uint8_t*>(candidate.labelUtf8.data());
    const auto text = reinterpret_cast<const std::uint8_t*>(candidate.textUtf8.data());
    const auto comment = reinterpret_cast<const std::uint8_t*>(candidate.commentUtf8.data());
    return Fcitx5EngineSnapshotRecordC{
        candidate.id,
        label,
        candidate.labelUtf8.size(),
        text,
        candidate.textUtf8.size(),
        comment,
        candidate.commentUtf8.size(),
    };
}

Fcitx5EngineSnapshotFlatC toFlatC(std::vector<Fcitx5EngineSnapshotRecordC>& records,
                                  const RuntimeResult& result) noexcept {
    records.clear();
    records.reserve(result.candidates.size());
    for (const auto& candidate : result.candidates) {
        records.push_back(toRecordC(candidate));
    }
    const auto view = [](const std::string& text) {
        return std::pair<const std::uint8_t*, std::size_t>{
            reinterpret_cast<const std::uint8_t*>(text.data()), text.size()};
    };
    const auto commit = view(result.commitUtf8);
    const auto preedit = view(result.preeditUtf8);
    const auto contentLocale = view(result.contentLocaleUtf8);
    return Fcitx5EngineSnapshotFlatC{
        result.handled ? std::uint8_t{1U} : std::uint8_t{0U},
        result.preeditCaretUtf8,
        result.compositionId,
        result.revision,
        result.selectedCandidate,
        result.candidatePage,
        result.candidateTotal,
        result.candidateVisibility,
        result.candidatePageSize,
        result.candidateBulk ? std::uint8_t{1U} : std::uint8_t{0U},
        result.candidateEnd ? std::uint8_t{1U} : std::uint8_t{0U},
        result.deleteSurroundingText ? std::uint8_t{1U} : std::uint8_t{0U},
        result.deleteSurroundingOffset,
        result.deleteSurroundingSize,
        result.forwardKey ? std::uint8_t{1U} : std::uint8_t{0U},
        result.forwardKeySym,
        result.forwardKeyStates,
        result.forwardKeyCode,
        result.forwardKeyRelease ? std::uint8_t{1U} : std::uint8_t{0U},
        result.caret.valid ? std::uint8_t{1U} : std::uint8_t{0U},
        result.caret.left,
        result.caret.top,
        result.caret.right,
        result.caret.bottom,
        result.caret.dpi,
        result.popupAllowed ? std::uint8_t{1U} : std::uint8_t{0U},
        commit.first,
        commit.second,
        preedit.first,
        preedit.second,
        contentLocale.first,
        contentLocale.second,
        records.data(),
        records.size(),
    };
}

} // namespace

FcitxRuntime::FcitxRuntime() : impl_(std::make_unique<Impl>()) {}
FcitxRuntime::~FcitxRuntime() = default;

bool FcitxRuntime::initialize(bool safeMode) {
    try {
        if (!setupEnvironment())
            return false;
        impl_->config = readEngineConfig();
        applyMessageLocale(impl_->config.uiLanguage);
        std::string enabledAddons;
        std::vector<std::string> arguments;
        if (safeMode) {
            enabledAddons = "windowskeyboard,pinyin,punctuation";
        } else {
            // Do not let the set of installed optional addons decide the
            // product startup surface. A clean Windows profile defaults to
            // pinyin-only, so normal startup explicitly enables the adapter
            // and addons needed by the configured input methods/tests instead
            // of loading every bundled on-demand addon (for example Rime,
            // table, or spell) before the first TSF client can type.
            enabledAddons = startupAddonList(impl_->config, packageAddonNames());
        }
        arguments = {"fcitx5-engine", "--disable=all", "--enable=" + enabledAddons};
        std::vector<char*> argv;
        argv.reserve(arguments.size());
        for (auto& argument : arguments)
            argv.push_back(argument.data());
        impl_->instance = std::make_unique<Instance>(static_cast<int>(argv.size()), argv.data());
        impl_->instance->addonManager().registerDefaultLoader(nullptr);
        impl_->instance->initialize();
        impl_->ensureInputMethods();
        impl_->applyFcitxPageSize();
        const auto& group = impl_->instance->inputMethodManager().currentGroup();
        const std::string selected = group.defaultInputMethod();
        if (selected.empty() || !impl_->instance->inputMethodManager().entry(selected))
            return false;
        if (!impl_->instance->inputMethodEngine(selected))
            return false;
        // Activate the default engine before accepting TSF traffic.
        // This is an internal context initialization only: no synthetic text key
        // is sent. Addons that need deeper preload must expose an explicit,
        // side-effect-free preload hook; generic warmup must not learn,
        // commit, mutate history, or consume what looks like a real user key.
        impl_->warmupContext =
            std::make_unique<EngineInputContext>(impl_->instance->inputContextManager());
        impl_->warmupContext->focusIn();
        impl_->instance->setCurrentInputMethod(impl_->warmupContext.get(), selected, true);
        impl_->dispatchPendingEvents();
        if (!warmupHasNoUserState(*impl_->warmupContext))
            return false;
        impl_->focused = impl_->warmupContext.get();
        return true;
    } catch (...) {
        impl_->instance.reset();
        return false;
    }
}

::fcitx::EventLoop& FcitxRuntime::eventLoop() { return impl_->instance->eventLoop(); }

RuntimeResult FcitxRuntime::processKey(const ClientContextKey& key,
                                       const FcitxKeyRequestC& request) {
    const FcitxEngineContextKeyC ledgerKey = toLedgerKey(key);
    if (fcitx5_engine_core_ledger_begin_key(
            impl_->ledger.get(), &ledgerKey, request.metadata.revision,
            request.metadata.compositionId) != FCITX_ENGINE_CORE_OK) {
        throw std::invalid_argument("stale input context state");
    }
    auto& context = impl_->contextFor(key);
    (void)fcitx5_engine_core_set_popup_allowed(impl_->ledger.get(), &ledgerKey,
                                               request.popupAllowed ? 1 : 0);
    if (impl_->focused != &context) {
        if (impl_->focused && impl_->focused->hasFocus())
            impl_->focused->focusOut();
        context.focusIn();
        impl_->focused = &context;
        impl_->dispatchPendingEvents();
    }
    // E3 event-shape consolidation: the unified Event→Action decision is
    // Rust-owned (`fcitx5_engine_core_handle_key_event`); the adapter only
    // flattens Fcitx facts and executes the returned decision.
    KeyEvent event(&context, keyFromRequest(request),
                   (request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_RELEASE) != 0);
    const KeySym keySym = event.key().sym();
    const auto& group = impl_->instance->inputMethodManager().currentGroup();
    const std::string requestIm =
        request.inputMethod.data
            ? std::string(reinterpret_cast<const char*>(request.inputMethod.data),
                          request.inputMethod.len)
            : std::string{};
    const std::string& defaultIm = group.defaultInputMethod();
    const bool hasRequestIm = !requestIm.empty();
    const bool requestImValid =
        hasRequestIm && impl_->instance->inputMethodManager().entry(requestIm) != nullptr;
    const bool defaultImValid = impl_->instance->inputMethodManager().entry(defaultIm) != nullptr;
    const std::string& currentIm = impl_->instance->inputMethod(&context);
    int inputMethodOverridden = 0;
    const bool hasImOverride = fcitx5_engine_core_input_method_overridden(
                                   impl_->ledger.get(), &ledgerKey, &inputMethodOverridden) != 0;
    FcitxEngineKeyEventC keyEvent{};
    keyEvent.keySym = static_cast<std::uint32_t>(keySym);
    keyEvent.keyFlags = request.keyFlags;
    keyEvent.isRelease = event.isRelease() ? 1U : 0U;
    keyEvent.hotkeyToggle =
        impl_->config.hotkeyToggle ? impl_->config.hotkeyToggle->c_str() : nullptr;
    keyEvent.hotkeyNext = impl_->config.hotkeyNext ? impl_->config.hotkeyNext->c_str() : nullptr;
    keyEvent.surroundingTextValid = request.surroundingTextValid ? 1U : 0U;
    keyEvent.currentSurroundingValid = context.hasSurroundingText() ? 1U : 0U;
    keyEvent.hasRequestIm = hasRequestIm ? 1U : 0U;
    keyEvent.requestImValid = requestImValid ? 1U : 0U;
    keyEvent.defaultImValid = defaultImValid ? 1U : 0U;
    keyEvent.defaultImNonempty = !defaultIm.empty() ? 1U : 0U;
    keyEvent.currentEqRequest = hasRequestIm && currentIm == requestIm ? 1U : 0U;
    keyEvent.currentEqDefault = currentIm == defaultIm ? 1U : 0U;
    keyEvent.imOverridden =
        (hasImOverride && inputMethodOverridden != 0) || impl_->sharesSwitch(context) ? 1U : 0U;
    if (const auto list = context.inputPanel().candidateList(); list && !list->empty()) {
        const int bulkCount = bulkCandidateCount(*list, impl_->config.scrollMode);
        const auto* bulkCursor = list->toBulkCursor();
        auto* pageable = list->toPageable();
        keyEvent.hasCandidates = 1U;
        keyEvent.view.count = bulkCount >= 0 ? bulkCount : list->size();
        keyEvent.view.listSize = static_cast<std::int32_t>(list->size());
        keyEvent.view.cursor = static_cast<std::int32_t>(list->cursorIndex());
        keyEvent.view.bulkCursor =
            bulkCursor ? static_cast<std::int32_t>(bulkCursor->globalCursorIndex()) : -1;
        keyEvent.view.hasBulkCursor = bulkCursor ? 1U : 0U;
        keyEvent.view.hasBulk = bulkCount >= 0 ? 1U : 0U;
        keyEvent.view.pageable = pageable ? 1U : 0U;
        keyEvent.view.hasPrev = pageable && pageable->hasPrev() ? 1U : 0U;
        keyEvent.view.hasNext = pageable && pageable->hasNext() ? 1U : 0U;
        keyEvent.config.scrollMode = impl_->config.scrollMode ? 1U : 0U;
        keyEvent.config.vertical = impl_->config.vertical ? 1U : 0U;
        keyEvent.config.candidatePageSize =
            impl_->config.candidatePageSize
                ? static_cast<std::int32_t>(*impl_->config.candidatePageSize)
                : -1;
        std::uint32_t overrideValue = 0;
        if (fcitx5_engine_core_selected_override(impl_->ledger.get(), &ledgerKey, &overrideValue)) {
            keyEvent.hasOverride = 1U;
            keyEvent.overrideValue = overrideValue;
        }
    }
    FcitxEngineKeyDecisionC decision{};
    if (fcitx5_engine_core_handle_key_event(&keyEvent, &decision) != FCITX_ENGINE_CORE_OK) {
        // Fail closed: forward the key to Fcitx without any product action.
        context.keyEvent(event);
        const FcitxEngineCaretC failCaret = toLedgerCaret(request.caret);
        (void)fcitx5_engine_core_set_caret(impl_->ledger.get(), &ledgerKey, &failCaret);
        return impl_->collectResult(key, context, event.accepted());
    }
    // Execute the surrounding-text action.
    if (context.applySurroundingText(request, decision)) {
        context.updateSurroundingText();
    }
    // Execute the input-method selection.
    if (decision.imSelection != FCITX_ENGINE_CORE_IM_SELECTION_NONE) {
        const std::string& target =
            decision.imSelection == FCITX_ENGINE_CORE_IM_SELECTION_REQUEST ? requestIm : defaultIm;
        if (impl_->prepareInputMethod(target))
            impl_->instance->setCurrentInputMethod(&context, target, true);
        impl_->dispatchPendingEvents();
    }
    // Main path: input-method switch hotkey.
    if (decision.imSwitch == FCITX_ENGINE_CORE_IM_ACTION_TOGGLE) {
        impl_->toggleInputMethod(impl_->config, key, context);
        event.filterAndAccept();
        return impl_->collectResult(key, context, true);
    }
    if (decision.imSwitch == FCITX_ENGINE_CORE_IM_ACTION_NEXT) {
        impl_->nextInputMethod(impl_->config, key, context);
        event.filterAndAccept();
        return impl_->collectResult(key, context, true);
    }
    // Main path: candidate navigation.
    if (decision.candidateConsume) {
        const auto list = context.inputPanel().candidateList();
        if (list) {
            const bool bulk = bulkCandidateCount(*list, impl_->config.scrollMode) >= 0;
            auto* pageable = list->toPageable();
            const auto selectCandidate = [&](std::uint32_t index) {
                candidateAt(*list, bulk, static_cast<int>(index)).select(&context);
            };
            switch (decision.candidateAction) {
            case FCITX_ENGINE_CORE_CANDIDATE_ACTION_SELECT_AND_CLEAR:
                selectCandidate(decision.candidateValue);
                (void)fcitx5_engine_core_clear_selected_override(impl_->ledger.get(), &ledgerKey);
                break;
            case FCITX_ENGINE_CORE_CANDIDATE_ACTION_SET_OVERRIDE:
                (void)fcitx5_engine_core_set_selected_override(impl_->ledger.get(), &ledgerKey,
                                                               decision.candidateValue);
                break;
            case FCITX_ENGINE_CORE_CANDIDATE_ACTION_PAGE_NEXT_AND_SET_OVERRIDE:
                if (pageable) {
                    pageable->next();
                }
                (void)fcitx5_engine_core_set_selected_override(impl_->ledger.get(), &ledgerKey,
                                                               decision.candidateValue);
                break;
            case FCITX_ENGINE_CORE_CANDIDATE_ACTION_PAGE_PREV_AND_SET_OVERRIDE:
                if (pageable) {
                    pageable->prev();
                }
                (void)fcitx5_engine_core_set_selected_override(impl_->ledger.get(), &ledgerKey,
                                                               decision.candidateValue);
                break;
            default:
                break;
            }
        }
        event.filterAndAccept();
        return impl_->collectResult(key, context, true);
    }
    // Forward the key to Fcitx.
    if (decision.clearOverride) {
        (void)fcitx5_engine_core_clear_selected_override(impl_->ledger.get(), &ledgerKey);
    }
    context.keyEvent(event);
    const FcitxEngineCaretC caretC = toLedgerCaret(request.caret);
    (void)fcitx5_engine_core_set_caret(impl_->ledger.get(), &ledgerKey, &caretC);
    return impl_->collectResult(key, context, event.accepted());
}

RuntimeResult FcitxRuntime::selectCandidate(std::uint32_t targetProcessId,
                                            const FcitxCandidateSelectRequestC& request) {
    const auto found =
        std::find_if(impl_->contexts.begin(), impl_->contexts.end(), [&](const auto& item) {
            return item.first.processId == targetProcessId &&
                   item.first.contextId == request.metadata.contextId;
        });
    if (found == impl_->contexts.end()) {
        throw std::invalid_argument("stale candidate selection state");
    }
    const FcitxEngineContextKeyC ledgerKey = toLedgerKey(found->first);
    if (fcitx5_engine_core_ledger_select_candidate(
            impl_->ledger.get(), &ledgerKey, request.metadata.revision,
            request.metadata.compositionId, request.candidateId) != FCITX_ENGINE_CORE_OK) {
        throw std::invalid_argument("stale candidate selection state");
    }
    auto& context = *found->second;
    const auto candidateList = context.inputPanel().candidateList();
    const std::uint64_t encodedIndex = request.candidateId & 0xffU;
    if (!candidateList || encodedIndex == 0)
        throw std::invalid_argument("candidate selection is unavailable");
    const std::size_t index = static_cast<std::size_t>(encodedIndex - 1U);
    // Indices are global when collectResult published the bulk list and
    // page-local otherwise; bulkCandidateCount decides both the same way.
    const int bulkCount = bulkCandidateCount(*candidateList, impl_->config.scrollMode);
    const int count = bulkCount >= 0 ? bulkCount : candidateList->size();
    if (index >= static_cast<std::size_t>(std::clamp(count, 0, kMaximumCandidateViews))) {
        throw std::invalid_argument("candidate selection index is invalid");
    }
    candidateAt(*candidateList, bulkCount >= 0, static_cast<int>(index)).select(&context);
    (void)fcitx5_engine_core_clear_selected_override(impl_->ledger.get(), &ledgerKey);
    RuntimeResult output = impl_->collectResult(found->first, context, true);
    output.ownerConnectionId = found->first.connectionId;
    // E5-3 (083): the pending snapshot store is Rust-owned; the flat
    // projection is marshaled without any serialization format crossing the
    // FFI edge. The record vector lives in this scope so the flat projection's
    // candidate pointers stay valid for the duration of the put call.
    std::vector<Fcitx5EngineSnapshotRecordC> flatRecords;
    const Fcitx5EngineSnapshotFlatC flat = toFlatC(flatRecords, output);
    (void)fcitx5_engine_core_snapshot_store_put_flat(impl_->ledger.get(), &ledgerKey,
                                                     output.revision, &flat);
    return output;
}

RuntimeResult FcitxRuntime::takePendingState(const ClientContextKey& key,
                                             const FcitxStateRequestC& request) {
    const FcitxEngineContextKeyC ledgerKey = toLedgerKey(key);
    const auto* flat = fcitx5_engine_core_snapshot_store_take_flat(impl_->ledger.get(), &ledgerKey,
                                                                   request.metadata.revision);
    if (flat == nullptr)
        throw std::invalid_argument("pending state is unavailable");
    RuntimeResult output;
    output.handled = flat->handled != 0;
    output.commitUtf8.assign(reinterpret_cast<const char*>(flat->commit), flat->commitLen);
    output.preeditUtf8.assign(reinterpret_cast<const char*>(flat->preedit), flat->preeditLen);
    output.preeditCaretUtf8 = flat->preeditCaretUtf8;
    output.compositionId = flat->compositionId;
    output.revision = flat->revision;
    output.selectedCandidate = flat->selectedCandidate;
    output.candidatePage = flat->candidatePage;
    output.candidateTotal = flat->candidateTotal;
    output.candidateVisibility = flat->candidateVisibility;
    output.candidatePageSize = flat->candidatePageSize;
    output.candidateBulk = flat->candidateBulk != 0;
    output.candidateEnd = flat->candidateEnd != 0;
    output.deleteSurroundingText = flat->deleteSurroundingText != 0;
    output.deleteSurroundingOffset = flat->deleteSurroundingOffset;
    output.deleteSurroundingSize = flat->deleteSurroundingSize;
    output.forwardKey = flat->forwardKey != 0;
    output.forwardKeySym = flat->forwardKeySym;
    output.forwardKeyStates = flat->forwardKeyStates;
    output.forwardKeyCode = flat->forwardKeyCode;
    output.forwardKeyRelease = flat->forwardKeyRelease != 0;
    output.caret = FcitxCaretRectC{flat->caretValid != 0, flat->caretLeft,   flat->caretTop,
                                   flat->caretRight,      flat->caretBottom, flat->caretDpi};
    output.popupAllowed = flat->popupAllowed != 0;
    output.contentLocaleUtf8.assign(reinterpret_cast<const char*>(flat->contentLocale),
                                    flat->contentLocaleLen);
    output.candidates.reserve(flat->candidateCount);
    for (std::size_t index = 0; index < flat->candidateCount; ++index) {
        const auto& record = flat->candidates[index];
        const auto view = [](const std::uint8_t* data, std::size_t length) {
            if (length == 0)
                return std::string{};
            return std::string(reinterpret_cast<const char*>(data), length);
        };
        output.candidates.push_back(CandidateView{record.id, view(record.label, record.labelLen),
                                                  view(record.text, record.textLen),
                                                  view(record.comment, record.commentLen)});
    }
    return output;
}

std::vector<InputMethodInfo> FcitxRuntime::inputMethods() const {
    std::vector<InputMethodInfo> output;
    if (!impl_->instance)
        return output;
    const auto& manager = impl_->instance->inputMethodManager();
    const auto& group = manager.currentGroup();
    output.reserve(group.inputMethodList().size());
    for (const auto& item : group.inputMethodList()) {
        const auto* entry = manager.entry(item.name());
        if (!entry || entry->uniqueName() == "keyboard-us")
            continue;
        output.push_back(InputMethodInfo{entry->uniqueName(), entry->name(), entry->nativeName(),
                                         entry->uniqueName() == group.defaultInputMethod()});
    }
    return output;
}

namespace {

InputMethodStatus inputMethodStatusFor(Instance& instance, InputContext* context) {
    InputMethodStatus output;
    auto& manager = instance.inputMethodManager();
    const std::string id =
        context ? instance.inputMethod(context) : manager.currentGroup().defaultInputMethod();
    if (id.empty())
        return output;
    output.id = id;
    const auto* entry = manager.entry(id);
    if (!entry) {
        output.name = id;
        output.shortLabel = shortLabelFromRust(output.name);
        return output;
    }
    output.name = entry->name();
    output.nativeName = entry->nativeName();
    std::string display;
    if (context) {
        if (auto* engine = instance.inputMethodEngine(context)) {
            display = engine->subModeLabel(*entry, *context);
        }
    }
    if (display.empty())
        display = entry->label().empty() ? output.nativeName : entry->label();
    if (display.empty())
        display = output.nativeName.empty() ? output.name : output.nativeName;
    output.shortLabel = shortLabelFromRust(display);
    return output;
}

// The status area payload is lines of tab-separated fields; see
// fcitx5_protocol_core::StatusArea. Texts must not break a line or a field.
std::string statusAreaField(std::string_view text) {
    std::string output(text);
    std::replace_if(
        output.begin(), output.end(),
        [](char character) { return character == '\t' || character == '\n' || character == '\r'; },
        ' ');
    return output;
}

struct StatusAreaEntry {
    int id{};
    std::string text;
    bool checked{};
    bool separator{};
};

// The actions the input method shows in its status area, flattened for one
// popup menu: an action with a menu contributes its entries, between
// separators. Rime's schema menu has plain actions, so the entry naming the
// current schema, or the Latin mode while it is on, counts as checked.
std::vector<StatusAreaEntry> statusAreaEntries(InputContext& context, std::string_view subMode) {
    std::vector<StatusAreaEntry> entries;
    auto separator = [&entries] {
        if (!entries.empty() && !entries.back().separator)
            entries.push_back(StatusAreaEntry{0, {}, false, true});
    };
    for (const auto group : {StatusGroup::InputMethod, StatusGroup::AfterInputMethod}) {
        for (Action* action : context.statusArea().actions(group)) {
            if (!action)
                continue;
            if (action->isSeparator()) {
                separator();
                continue;
            }
            Menu* menu = action->menu();
            if (!menu || menu->actions().empty()) {
                entries.push_back(StatusAreaEntry{action->id(), action->shortText(&context),
                                                  action->isChecked(&context), false});
                continue;
            }
            const std::string parentShort = action->shortText(&context);
            const std::string parentLong = action->longText(&context);
            separator();
            for (Action* child : menu->actions()) {
                if (!child)
                    continue;
                if (child->isSeparator()) {
                    separator();
                    continue;
                }
                std::string text = child->shortText(&context);
                const bool current =
                    !text.empty() && (text == parentShort || text == parentLong || text == subMode);
                const bool checked = child->isChecked(&context) || current;
                entries.push_back(StatusAreaEntry{child->id(), std::move(text), checked, false});
            }
            separator();
        }
    }
    while (!entries.empty() && entries.back().separator)
        entries.pop_back();
    return entries;
}

bool typesLatinLetters(Instance& instance, InputContext& context, const std::string& id) {
    if (id.rfind("keyboard-", 0) == 0)
        return true;
    const auto* entry = instance.inputMethodManager().entry(id);
    auto* engine = instance.inputMethodEngine(&context);
    if (!entry || !engine)
        return false;
    // fcitx5-rime names this icon while ascii_mode is on.
    return engine->subModeIcon(*entry, context).rfind("fcitx_rime_latin", 0) == 0;
}

// The current Rime schema's display name. fcitx5-rime's sub-mode names the
// Latin mode while that is on, but the long text of its status action, the
// one that carries the schema menu, always names the schema.
std::string schemaNameFor(InputContext& context, std::string_view inputMethodId) {
    if (inputMethodId != "rime")
        return {};
    for (Action* action : context.statusArea().actions(StatusGroup::InputMethod)) {
        if (action && !action->isSeparator() && action->menu())
            return action->longText(&context);
    }
    return {};
}

std::string statusAreaPayload(Instance& instance, InputContext& context, bool modeHint) {
    const InputMethodStatus status = inputMethodStatusFor(instance, &context);
    std::string subMode;
    if (const auto* entry = instance.inputMethodManager().entry(status.id)) {
        if (auto* engine = instance.inputMethodEngine(&context))
            subMode = engine->subMode(*entry, context);
    }
    std::string payload = "im\t" + statusAreaField(status.id) + '\t' +
                          statusAreaField(status.name) + '\t' + statusAreaField(status.nativeName) +
                          '\t' + statusAreaField(status.shortLabel) + '\n';
    const bool latin = typesLatinLetters(instance, context, status.id);
    payload += "mode\t" + statusAreaField(subMode) + '\t' + (latin ? "1" : "0") + '\n';
    // The icon is an extra: nothing about it may cost the indicator its
    // status.
    try {
        if (const auto icon = statusIconPath(status.id, schemaNameFor(context, status.id),
                                             instance.inputMethodIcon(&context), latin);
            !icon.empty()) {
            payload += "icon\t" + statusAreaField(icon) + '\n';
        }
    } catch (...) {
    }
    if (!modeHint)
        payload += "hint\t0\n";
    for (const auto& entry : statusAreaEntries(context, subMode)) {
        if (entry.id < 0)
            continue;
        payload += "item\t" + std::to_string(entry.separator ? 0 : entry.id) + '\t' +
                   (entry.separator ? "1" : (entry.checked ? "2" : "0")) + '\t' +
                   statusAreaField(entry.text) + '\n';
    }
    // The protocol caps the payload; a menu this long is cut, never sent broken.
    constexpr std::size_t kMaxPayload = 16 * 1024;
    if (payload.size() > kMaxPayload) {
        payload.resize(payload.rfind('\n', kMaxPayload - 1) + 1);
    }
    return payload;
}

} // namespace

InputMethodStatus FcitxRuntime::currentInputMethod() const {
    if (!impl_->instance)
        return {};
    return inputMethodStatusFor(*impl_->instance,
                                impl_->focused ? impl_->focused : impl_->warmupContext.get());
}

InputMethodStatus FcitxRuntime::inputMethodAction(const ClientContextKey& key, bool toggle) {
    if (!impl_->instance)
        return {};
    auto& context = impl_->contextFor(key);
    if (toggle) {
        impl_->toggleInputMethod(impl_->config, key, context);
        impl_->dispatchPendingEvents();
    }
    return inputMethodStatusFor(*impl_->instance, &context);
}

std::string FcitxRuntime::statusArea(const ClientContextKey& key, std::uint32_t activate) {
    if (!impl_->instance)
        return {};
    auto& context = impl_->contextFor(key);
    // A context's status area is filled while it has focus and cleared when
    // it loses it.
    if (impl_->focused != &context) {
        if (impl_->focused && impl_->focused->hasFocus())
            impl_->focused->focusOut();
        context.focusIn();
        impl_->focused = &context;
        impl_->dispatchPendingEvents();
    }
    if (activate != 0) {
        // Only an action this context offers may run: the pipe also admits
        // sandboxed apps, which must not reach other registered actions.
        const auto offered = statusAreaEntries(context, {});
        const bool listed =
            std::any_of(offered.begin(), offered.end(), [activate](const auto& entry) {
                return !entry.separator && entry.id == static_cast<int>(activate);
            });
        if (listed) {
            if (auto* action = impl_->instance->userInterfaceManager().lookupActionById(
                    static_cast<int>(activate))) {
                action->activate(&context);
                impl_->dispatchPendingEvents();
            }
        }
    }
    return statusAreaPayload(*impl_->instance, context, impl_->config.modeHint);
}

std::filesystem::path FcitxRuntime::configDirectory() { return engineConfigPath().parent_path(); }

void FcitxRuntime::reloadConfigIfChanged() {
    if (!impl_->instance)
        return;
    const auto stamp = configStamp();
    if (!stamp || stamp == impl_->configReadStamp)
        return;
    EngineConfig next = readEngineConfig();
    impl_->dropUnavailableInputMethods(next);
    const bool groupChanged = next.enabled != impl_->config.enabled ||
                              next.defaultInputMethod != impl_->config.defaultInputMethod;
    const bool pageSizeChanged = next.candidatePageSize != impl_->config.candidatePageSize;
    EngineConfig previous = std::exchange(impl_->config, std::move(next));
    try {
        if (groupChanged)
            impl_->applyInputMethodGroup();
        if (pageSizeChanged)
            impl_->applyFcitxPageSize();
    } catch (...) {
        // Retry at the next heartbeat instead of keeping a half-applied file.
        impl_->config = std::move(previous);
        throw;
    }
    impl_->configReadStamp = stamp;
}

void FcitxRuntime::saveUserDataWhenIdle() {
    constexpr auto kQuietTime = std::chrono::seconds(10);
    if (!impl_->instance || !impl_->userDataUnsaved ||
        std::chrono::steady_clock::now() - impl_->lastCommit < kQuietTime)
        return;
    impl_->userDataUnsaved = false;
    impl_->instance->save();
}

void FcitxRuntime::releaseIdleInputMethods() {
    if (impl_->instance)
        impl_->releaseIdleInputMethods();
}

void FcitxRuntime::setInputMethodIdleTime(std::chrono::milliseconds time) {
    impl_->inputMethodIdleTime = time;
}

std::optional<std::string> FcitxRuntime::configGet(std::string_view uri) {
    if (!impl_->instance)
        return std::nullopt;
    return fcitxConfigGet(*impl_->instance, uri);
}

bool FcitxRuntime::configSet(std::string_view uri, std::string_view value) {
    if (!impl_->instance)
        return false;
    const bool saved = fcitxConfigSet(*impl_->instance, uri, value);
    // Reloading the global configuration resets the page size that
    // config.toml overrides.
    impl_->applyFcitxPageSize();
    impl_->dispatchPendingEvents();
    return saved;
}

bool FcitxRuntime::setDefaultInputMethod(std::string_view id) {
    if (!impl_->instance || id.empty() || id == "keyboard-us")
        return false;
    auto& manager = impl_->instance->inputMethodManager();
    InputMethodGroup group = manager.currentGroup();
    if (!manager.entry(std::string(id)))
        return false;
    auto& items = group.inputMethodList();
    const bool present = std::any_of(items.begin(), items.end(),
                                     [&](const auto& item) { return item.name() == id; });
    if (!present)
        items.emplace_back(std::string(id));
    const auto keyboard = std::find_if(
        items.begin(), items.end(), [](const auto& item) { return item.name() == "keyboard-us"; });
    if (!manager.entry("keyboard-us"))
        return false;
    if (keyboard == items.end())
        items.insert(items.begin(), InputMethodGroupItem("keyboard-us"));
    else if (keyboard != items.begin())
        std::rotate(items.begin(), keyboard, std::next(keyboard));
    group.setDefaultInputMethod(std::string(id));
    manager.setGroup(std::move(group));
    manager.save();
    return manager.currentGroup().defaultInputMethod() == id;
}

void FcitxRuntime::forgetConnection(std::uint64_t connectionId) {
    for (auto iterator = impl_->contexts.begin(); iterator != impl_->contexts.end();) {
        if (iterator->first.connectionId == connectionId) {
            iterator = impl_->eraseContext(iterator);
        } else {
            ++iterator;
        }
    }
}

} // namespace fcitx::windows::engine
