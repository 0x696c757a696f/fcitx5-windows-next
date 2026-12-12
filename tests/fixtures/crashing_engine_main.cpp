#include <Windows.h>

#include <cwchar>
#include <iterator>
#include <string>
#include <string_view>

namespace {

// Test switches, read from the environment the launcher passes on:
//   FCITX_TEST_ENGINE_START_LOG  file that gets one line per start ("normal" or "safe")
//   FCITX_TEST_READY_DELAY_MS    load time before readiness, like Rime building dictionaries
//   FCITX_TEST_STAY_RUNNING=1    a normal start keeps running until the stop event
//   FCITX_TEST_FAIL_EVERY_START=1  every start exits before readiness, Safe Mode included
std::wstring environment(const wchar_t* name) {
    wchar_t value[1024]{};
    const DWORD size = GetEnvironmentVariableW(name, value, static_cast<DWORD>(std::size(value)));
    return size == 0 || size >= std::size(value) ? std::wstring() : std::wstring(value, size);
}

void logStart(bool safeMode) {
    const std::wstring path = environment(L"FCITX_TEST_ENGINE_START_LOG");
    if (path.empty())
        return;
    HANDLE file = CreateFileW(path.c_str(), FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE,
                              nullptr, OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE)
        return;
    const std::string_view line = safeMode ? "safe\n" : "normal\n";
    DWORD written = 0;
    WriteFile(file, line.data(), static_cast<DWORD>(line.size()), &written, nullptr);
    CloseHandle(file);
}

int waitForStop(std::wstring_view stopEventName) {
    HANDLE stop = stopEventName.empty()
                      ? nullptr
                      : OpenEventW(SYNCHRONIZE, FALSE, std::wstring(stopEventName).c_str());
    if (!stop)
        return 4;
    const DWORD wait = WaitForSingleObject(stop, 120'000);
    CloseHandle(stop);
    return wait == WAIT_OBJECT_0 ? 0 : 5;
}

} // namespace

int wmain(int argc, wchar_t** argv) {
    std::wstring_view readyEventName;
    std::wstring_view stopEventName;
    bool safeMode = false;
    for (int index = 1; index < argc; ++index) {
        const std::wstring_view argument(argv[index]);
        if (argument == L"--ready-event" && index + 1 < argc) {
            readyEventName = argv[++index];
        } else if (argument == L"--stop-event" && index + 1 < argc) {
            stopEventName = argv[++index];
        } else if (argument == L"--generation" && index + 1 < argc) {
            ++index;
        } else if (argument == L"--safe-mode") {
            safeMode = true;
        } else {
            return 1;
        }
    }
    logStart(safeMode);
    if (environment(L"FCITX_TEST_FAIL_EVERY_START") == L"1")
        return 24;
    if (const std::wstring delay = environment(L"FCITX_TEST_READY_DELAY_MS"); !delay.empty())
        Sleep(static_cast<DWORD>(std::wcstoul(delay.c_str(), nullptr, 10)));
    HANDLE ready = readyEventName.empty() ? nullptr
                                          : OpenEventW(EVENT_MODIFY_STATE, FALSE,
                                                       std::wstring(readyEventName).c_str());
    if (!ready)
        return 2;
    SetEvent(ready);
    CloseHandle(ready);
    if (!safeMode) {
        if (environment(L"FCITX_TEST_STAY_RUNNING") == L"1")
            return waitForStop(stopEventName);
        return 23;
    }

    const std::wstring safeEventName = environment(L"FCITX_TEST_SAFE_MODE_EVENT");
    if (safeEventName.empty())
        return 3;
    HANDLE safe = OpenEventW(EVENT_MODIFY_STATE, FALSE, safeEventName.c_str());
    if (!safe)
        return 4;
    SetEvent(safe);
    CloseHandle(safe);
    return waitForStop(stopEventName);
}
