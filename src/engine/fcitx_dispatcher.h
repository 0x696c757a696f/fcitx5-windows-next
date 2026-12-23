#pragma once

#include "fcitx_runtime.h"

#include <atomic>
#include <chrono>
#include <cstdint>
#include <memory>
#include <string>
#include <thread>

namespace fcitx {
class EventDispatcher;
}

namespace fcitx::windows::engine {

class FcitxDispatcher final {
  public:
    FcitxDispatcher();
    ~FcitxDispatcher();

    FcitxDispatcher(const FcitxDispatcher&) = delete;
    FcitxDispatcher& operator=(const FcitxDispatcher&) = delete;

    [[nodiscard]] bool start(bool safeMode = false);
    // Test hook: make the FIRST queued dispatcher task sleep before execution
    // so integration tests can drive the timeout-then-late-execution path
    // (the client times out while the task is stalled, then the stalled task
    // is dropped at its deadline check). Subsequent tasks run normally.
    // Honored when FCITX5_TEST_DISPATCH_DELAY_MS is set at startup.
    void setTestDispatchDelay(std::uint32_t milliseconds) { testDispatchDelayMs_ = milliseconds; }
    // Test hook: release unused input methods after this time instead of minutes.
    // Honored when FCITX5_TEST_INPUT_METHOD_IDLE_MS is set at startup.
    void setTestInputMethodIdleTime(std::uint32_t milliseconds) {
        testInputMethodIdleMs_ = milliseconds;
    }
    [[nodiscard]] bool processKey(const ClientContextKey& context, const FcitxKeyRequestC& request,
                                  RuntimeResult& result, std::chrono::milliseconds timeout);
    [[nodiscard]] bool selectCandidate(std::uint32_t targetProcessId,
                                       const FcitxCandidateSelectRequestC& request,
                                       RuntimeResult& result, std::chrono::milliseconds timeout);
    [[nodiscard]] bool takePendingState(const ClientContextKey& context,
                                        const FcitxStateRequestC& request, RuntimeResult& result,
                                        std::chrono::milliseconds timeout);
    [[nodiscard]] bool queryInputMethodStatus(InputMethodStatus& result,
                                              std::chrono::milliseconds timeout);
    // Reports, and with `toggle` first switches, the input method of `key`.
    [[nodiscard]] bool inputMethodAction(const ClientContextKey& key, bool toggle,
                                         InputMethodStatus& result,
                                         std::chrono::milliseconds timeout);
    // Reports, and with a nonzero `activate` first triggers an action from,
    // the status area of `key`; `payload` receives FcitxRuntime::statusArea.
    [[nodiscard]] bool statusArea(const ClientContextKey& key, std::uint32_t activate,
                                  std::string& payload, std::chrono::milliseconds timeout);
    // Reads (`set == false`) or writes one Fcitx configuration; see
    // fcitx_config_bridge.h for the URIs and formats. A read fills `payload`.
    [[nodiscard]] bool config(bool set, std::string uri, std::string value, std::string& payload,
                              std::chrono::milliseconds timeout);
    void forgetConnection(std::uint64_t connectionId);
    void stop();

    // Number of queued tasks dropped at their deadline check because the
    // caller had already timed out. Exposed for the REG-DISPATCH-LATE
    // integration test, which asserts the stalled key never touched Fcitx.
    [[nodiscard]] std::uint64_t droppedCount() const noexcept {
        return droppedCount_.load(std::memory_order_acquire);
    }

  private:
    void watch();
    [[noreturn]] static void terminateForRestart(const char* reason);

    std::thread thread_;
    std::thread watchdog_;
    struct HandleCloser {
        void operator()(void* handle) const noexcept;
    };
    // Signaled by stop(); the watchdog sleeps on it and on the config change notification.
    std::unique_ptr<void, HandleCloser> watchdogStop_;
    std::atomic<bool> stopping_{};
    std::atomic<bool> configRetry_{};
    std::atomic<std::int64_t> lastHeartbeatMs_{};
    std::unique_ptr<FcitxRuntime> runtime_;
    std::unique_ptr<::fcitx::EventDispatcher> dispatcher_;
    std::atomic<bool> accepting_{};
    std::uint32_t testDispatchDelayMs_{};
    std::uint32_t testInputMethodIdleMs_{};
    std::atomic<bool> testDispatchDelayConsumed_{};
    std::atomic<std::uint64_t> droppedCount_{};
};

} // namespace fcitx::windows::engine
