#include "status_icon.h"

#include <fcitx-utils/standardpaths.h>

#include <algorithm>
#include <chrono>
#include <cstddef>
#include <cstdint>
#include <filesystem>
#include <fstream>
#include <mutex>
#include <stop_token>
#include <string>
#include <system_error>
#include <thread>
#include <unordered_map>
#include <vector>

namespace fcitx::windows::engine {
namespace {

constexpr std::uintmax_t kMaxIconBytes = 1024 * 1024;
constexpr std::uintmax_t kMaxSchemaBytes = 4 * 1024 * 1024;
constexpr std::size_t kMaxSchemaFiles = 512;
constexpr std::size_t kMaxRemembered = 64;

std::filesystem::path pathFromUtf8(std::string_view text) {
    return std::filesystem::path(std::u8string(text.begin(), text.end()));
}

std::string pathUtf8(const std::filesystem::path& path) {
    const auto value = path.u8string();
    return {reinterpret_cast<const char*>(value.data()), value.size()};
}

bool endsWith(std::string_view text, std::string_view suffix) {
    return text.size() >= suffix.size() && text.substr(text.size() - suffix.size()) == suffix;
}

std::string lowered(std::string_view text) {
    std::string output(text);
    std::transform(output.begin(), output.end(), output.begin(), [](unsigned char character) {
        return static_cast<char>(character >= 'A' && character <= 'Z' ? character + 32 : character);
    });
    return output;
}

// `base / name` when it is a regular file of that kind and of an acceptable
// size that stays inside `base`; otherwise empty.
std::string iconInside(const std::filesystem::path& base, std::string_view name,
                       std::string_view extension = ".ico") {
    if (base.empty() || name.empty() || !endsWith(lowered(name), extension))
        return {};
    const auto relative = pathFromUtf8(name).lexically_normal();
    if (relative.is_absolute() || relative.has_root_name() || relative.has_root_directory())
        return {};
    for (const auto& part : relative) {
        if (part == "..")
            return {};
    }
    const auto candidate = (base / relative).lexically_normal();
    std::error_code error;
    if (!std::filesystem::is_regular_file(candidate, error) || error)
        return {};
    const auto size = std::filesystem::file_size(candidate, error);
    if (error || size == 0 || size > kMaxIconBytes)
        return {};
    auto preferred = candidate;
    preferred.make_preferred();
    return pathUtf8(preferred);
}

// A scalar as Rime's YAML writes it: surrounding quotes and blanks removed.
std::string yamlScalar(std::string_view text) {
    const auto blank = [](char character) {
        return character == ' ' || character == '\t' || character == '\r';
    };
    while (!text.empty() && blank(text.front()))
        text.remove_prefix(1);
    while (!text.empty() && blank(text.back()))
        text.remove_suffix(1);
    if (text.size() >= 2 && (text.front() == '"' || text.front() == '\'') &&
        text.back() == text.front()) {
        text.remove_prefix(1);
        text.remove_suffix(1);
    }
    return std::string(text);
}

struct SchemaIcons {
    std::string name;
    std::string icon;
    std::string asciiIcon;
};

// The `schema:` block of one schema file: its direct keys only.
SchemaIcons readSchemaBlock(const std::filesystem::path& file) {
    SchemaIcons result;
    std::error_code error;
    const auto size = std::filesystem::file_size(file, error);
    if (error || size > kMaxSchemaBytes)
        return result;
    std::ifstream input(file, std::ios::binary);
    std::string line;
    bool inside = false;
    while (std::getline(input, line)) {
        if (!line.empty() && line.back() == '\r')
            line.pop_back();
        if (line.empty() || line.front() == '#')
            continue;
        if (line.front() != ' ') {
            if (inside)
                break;
            inside = line.rfind("schema:", 0) == 0;
            continue;
        }
        if (!inside || line.size() < 3 || line[0] != ' ' || line[1] != ' ' || line[2] == ' ')
            continue;
        const std::string_view entry(line.data() + 2, line.size() - 2);
        const auto colon = entry.find(':');
        if (colon == std::string_view::npos)
            continue;
        const auto key = entry.substr(0, colon);
        const auto value = yamlScalar(entry.substr(colon + 1));
        if (key == "name")
            result.name = value;
        else if (key == "icon")
            result.icon = value;
        else if (key == "ascii_icon")
            result.asciiIcon = value;
    }
    return result;
}

// The schema files to look through, deployed ones first: they include what
// the user's patches changed.
std::vector<std::filesystem::path> schemaFiles(const std::filesystem::path& user,
                                               const std::filesystem::path& shared) {
    std::vector<std::filesystem::path> directories;
    for (const auto& root : {user, shared}) {
        if (!root.empty()) {
            directories.push_back(root / "build");
            directories.push_back(root);
        }
    }
    // Both deployed directories come before the sources.
    std::stable_partition(directories.begin(), directories.end(),
                          [](const auto& directory) { return directory.filename() == "build"; });
    std::vector<std::filesystem::path> files;
    for (const auto& directory : directories) {
        std::error_code error;
        for (std::filesystem::directory_iterator entry(directory, error), end;
             !error && entry != end; entry.increment(error)) {
            if (files.size() >= kMaxSchemaFiles)
                return files;
            if (endsWith(pathUtf8(entry->path().filename()), ".schema.yaml"))
                files.push_back(entry->path());
        }
    }
    return files;
}

// Every schema's icons by display name, read on a worker thread: looking
// through the schema files can take longer than a status query may. Until
// the first reading ends, and for a schema installed since the last one,
// the answer is "no icon" and the glyph shows.
class RimeIcons {
  public:
    std::string find(std::string_view schemaName, bool latin) {
        if (schemaName.empty())
            return {};
        std::filesystem::path user;
        std::filesystem::path shared;
        std::string name;
        {
            const std::lock_guard lock(mutex_);
            const auto found = schemas_.find(std::string(schemaName));
            if (found == schemas_.end()) {
                const auto now = std::chrono::steady_clock::now();
                if (!reading_ && (!read_ || now - readAt_ >= kRereadAfter))
                    startReading();
                return {};
            }
            // A schema without a Latin icon keeps the glyph for that mode.
            name = latin ? found->second.asciiIcon : found->second.icon;
            user = user_;
            shared = shared_;
        }
        if (auto icon = iconInside(user, name); !icon.empty())
            return icon;
        return iconInside(shared, name);
    }

  private:
    static constexpr auto kRereadAfter = std::chrono::seconds(10);

    // Called with the lock held. The previous reader, if any, has finished.
    void startReading() {
        reading_ = true;
        reader_ = std::jthread([this](const std::stop_token& stop) {
            const auto& paths = StandardPaths::global();
            auto user = paths.userDirectory(StandardPathsType::PkgData) / "rime";
            const auto defaultYaml =
                paths.locate(StandardPathsType::Data, "rime-data/default.yaml");
            auto shared = defaultYaml.empty() ? std::filesystem::path{} : defaultYaml.parent_path();
            std::unordered_map<std::string, SchemaIcons> schemas;
            for (const auto& file : schemaFiles(user, shared)) {
                if (stop.stop_requested())
                    break;
                auto schema = readSchemaBlock(file);
                if (!schema.name.empty()) {
                    auto name = schema.name;
                    // The first file wins: deployed schemas come first.
                    schemas.try_emplace(std::move(name), std::move(schema));
                }
            }
            const std::lock_guard lock(mutex_);
            schemas_ = std::move(schemas);
            user_ = std::move(user);
            shared_ = std::move(shared);
            read_ = true;
            reading_ = false;
            readAt_ = std::chrono::steady_clock::now();
        });
    }

    std::mutex mutex_;
    std::unordered_map<std::string, SchemaIcons> schemas_;
    std::filesystem::path user_;
    std::filesystem::path shared_;
    std::chrono::steady_clock::time_point readAt_{};
    bool read_{};
    bool reading_{};
    // Last, so that it stops and joins before the state it writes goes away.
    std::jthread reader_;
};

// A name that is safe to build a file name from.
bool plainName(std::string_view name) {
    return !name.empty() && name.size() <= 96 && name.front() != '.' &&
           std::all_of(name.begin(), name.end(), [](unsigned char character) {
               return (character >= 'a' && character <= 'z') ||
                      (character >= 'A' && character <= 'Z') ||
                      (character >= '0' && character <= '9') || character == '-' ||
                      character == '_' || character == '.';
           });
}

std::string ownIcon(std::string_view inputMethodId) {
    if (!plainName(inputMethodId))
        return {};
    const auto name = "status-icons/" + std::string(inputMethodId) + ".ico";
    const auto file = StandardPaths::global().locate(StandardPathsType::PkgData, name);
    if (file.empty())
        return {};
    return iconInside(file.parent_path(), pathUtf8(file.filename()));
}

// The PNG an addon installs for Linux desktops. The indicator is 16 to 32
// pixels wide on most screens, so 48 pixels scale down cleanly; the other
// sizes follow by how well they would.
std::string themeIcon(std::string_view iconName) {
    if (!plainName(iconName))
        return {};
    const auto fileName = std::string(iconName) + ".png";
    for (const std::string_view size :
         {"48x48", "64x64", "32x32", "128x128", "256x256", "24x24", "22x22", "16x16"}) {
        for (const std::string_view context : {"apps", "status"}) {
            const auto name =
                "icons/hicolor/" + std::string(size) + '/' + std::string(context) + '/' + fileName;
            const auto file = StandardPaths::global().locate(StandardPathsType::Data, name);
            if (file.empty())
                continue;
            if (auto icon = iconInside(file.parent_path(), fileName, ".png"); !icon.empty())
                return icon;
        }
    }
    return {};
}

} // namespace

std::string statusIconPath(std::string_view inputMethodId, std::string_view schemaName,
                           std::string_view iconName, bool latin) {
    if (inputMethodId.empty() || inputMethodId.rfind("keyboard-", 0) == 0)
        return {};
    if (inputMethodId == "rime") {
        static RimeIcons rime;
        return rime.find(schemaName, latin);
    }
    if (latin)
        return {};
    static std::mutex mutex;
    static std::unordered_map<std::string, std::string> remembered;
    const std::lock_guard lock(mutex);
    // One input method can have an icon for each of its modes.
    std::string key = std::string(inputMethodId) + '\n' + std::string(iconName);
    if (const auto found = remembered.find(key); found != remembered.end())
        return found->second;
    auto icon = ownIcon(inputMethodId);
    // The built-in Pinyin keeps the 中 glyph every Windows user knows.
    if (icon.empty() && inputMethodId != "pinyin" && inputMethodId != "shuangpin")
        icon = themeIcon(iconName);
    if (remembered.size() >= kMaxRemembered)
        remembered.clear();
    remembered.emplace(std::move(key), icon);
    return icon;
}

} // namespace fcitx::windows::engine
