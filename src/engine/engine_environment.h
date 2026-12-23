#pragma once

#include <cstdint>
#include <filesystem>
#include <optional>
#include <set>
#include <string>
#include <system_error>
#include <vector>

namespace fcitx::windows::engine {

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

// The path of config.toml; empty when the data directory cannot be resolved.
const std::filesystem::path& engineConfigPath();
// When config.toml was last written; nothing while it does not exist.
std::optional<std::filesystem::file_time_type> configStamp();
EngineConfig readEngineConfig();

// Points Fcitx at the installed files, the active packages and the user's data
// directory. Must run before the Fcitx instance is created.
bool setupEnvironment();
// Selects the language of Fcitx's own texts from Settings' display language.
void applyMessageLocale(const std::string& uiLanguage);

// The addons of the installed packages.
std::set<std::string> packageAddonNames();
// The comma-separated addons to start with for `config`.
std::string startupAddonList(const EngineConfig& config,
                             const std::set<std::string>& packageAddons);

// The lower-case executable name of a client process, or its id.
std::string programForProcess(std::uint32_t processId);

} // namespace fcitx::windows::engine
