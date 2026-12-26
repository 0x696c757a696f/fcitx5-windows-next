// SPDX-License-Identifier: LGPL-2.1-or-later

#include <array>
#include <cstdint>
#include <cstdio>
#include <filesystem>
#include <string>
#include <string_view>
#include <vector>

#include <fcitx/addonfactory.h>
#include <fcitx/addoninstance.h>
#include <fcitx/addonmanager.h>
#include <notifications_public.h>

#include <windows.h>

namespace fcitx::windows::engine {
namespace {

std::wstring wide(std::string_view text) {
    if (text.empty())
        return {};
    const int size =
        MultiByteToWideChar(CP_UTF8, 0, text.data(), static_cast<int>(text.size()), nullptr, 0);
    std::wstring result(static_cast<std::size_t>(size > 0 ? size : 0), L'\0');
    if (size > 0)
        MultiByteToWideChar(CP_UTF8, 0, text.data(), static_cast<int>(text.size()), result.data(),
                            size);
    return result;
}

// One argument the way CommandLineToArgvW reads it back.
void appendArgument(std::wstring& line, std::wstring_view argument) {
    line += L" \"";
    std::size_t backslashes = 0;
    for (const wchar_t character : argument) {
        if (character == L'\\') {
            ++backslashes;
        } else if (character == L'"') {
            line.append(backslashes + 1, L'\\');
            backslashes = 0;
        } else {
            backslashes = 0;
        }
        line += character;
    }
    line.append(backslashes, L'\\');
    line += L'"';
}

// Settings beside the engine, or in the installation's top-level bin when the
// engine runs from runtime\<generation>\bin.
std::wstring settingsExecutable() {
    std::wstring path(MAX_PATH, L'\0');
    for (;;) {
        const DWORD size =
            GetModuleFileNameW(nullptr, path.data(), static_cast<DWORD>(path.size()));
        if (size == 0)
            return {};
        if (size < path.size()) {
            path.resize(size);
            break;
        }
        path.resize(path.size() * 2);
    }
    const auto bin = std::filesystem::path(path).parent_path();
    const std::array<std::filesystem::path, 2> candidates{
        bin / "fcitx5-config.exe",
        bin.parent_path().parent_path().parent_path() / "bin" / "fcitx5-config.exe"};
    for (const auto& candidate : candidates) {
        std::error_code error;
        if (std::filesystem::exists(candidate, error))
            return candidate.wstring();
    }
    return {};
}

// A test run has no desktop to notify; it reads the notice from the log.
bool testRun() { return GetEnvironmentVariableW(L"FCITX5_TEST_NAMESPACE", nullptr, 0) != 0; }

void startSettings(std::wstring arguments) {
    const std::wstring executable = settingsExecutable();
    if (executable.empty())
        return;
    std::wstring line;
    appendArgument(line, executable);
    line.erase(0, 1);
    line += arguments;
    STARTUPINFOW startup{};
    startup.cb = sizeof(startup);
    PROCESS_INFORMATION process{};
    if (!CreateProcessW(executable.c_str(), line.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW,
                        nullptr, nullptr, &startup, &process))
        return;
    CloseHandle(process.hThread);
    CloseHandle(process.hProcess);
}

// The notices Settings has its own words for, in the user's language.
bool knownNotice(std::string_view id) {
    constexpr std::array<std::string_view, 6> known{
        "fcitx-rime-deploy-start", "fcitx-rime-deploy-success", "fcitx-rime-deploy-failure",
        "fcitx-rime-sync-start",   "fcitx-rime-sync-success",   "fcitx-rime-sync-failure"};
    for (const auto name : known) {
        if (name == id)
            return true;
    }
    return false;
}

} // namespace

// Fcitx addons tell the user things through the "notifications" addon. On
// Windows that becomes a notification from the taskbar, shown by Settings: the
// engine has no window and must not wait for one.
class Notifications final : public AddonInstance {
  public:
    std::uint32_t sendNotification(const std::string&, std::uint32_t, const std::string&,
                                   const std::string&, const std::string&,
                                   const std::vector<std::string>&, std::int32_t,
                                   NotificationActionCallback, NotificationClosedCallback) {
        return ++lastId_;
    }

    // Only the notices Settings has words for are shown. Other addons send a
    // tip on every switch of a mode, which the indicator already shows.
    void showTip(const std::string& tipId, const std::string&, const std::string&,
                 const std::string&, const std::string&, std::int32_t) {
        if (!knownNotice(tipId))
            return;
        if (testRun()) {
            std::fprintf(stderr, "notice id=%s\n", tipId.c_str());
            std::fflush(stderr);
            return;
        }
        std::wstring arguments = L" --notice";
        appendArgument(arguments, wide(tipId));
        startSettings(std::move(arguments));
    }

    void closeNotification(std::uint64_t) {}

  private:
    std::uint32_t lastId_ = 0;
    FCITX_ADDON_EXPORT_FUNCTION(Notifications, sendNotification);
    FCITX_ADDON_EXPORT_FUNCTION(Notifications, showTip);
    FCITX_ADDON_EXPORT_FUNCTION(Notifications, closeNotification);
};

class NotificationsFactory final : public AddonFactory {
  public:
    AddonInstance* create(AddonManager*) override { return new Notifications(); }
};

} // namespace fcitx::windows::engine

FCITX_ADDON_FACTORY_V2(notifications, fcitx::windows::engine::NotificationsFactory);
