#include "fcitx_dispatcher.h"

#include "crash_report.h"

#include <fcitx-utils/event.h>
#include <fcitx-utils/eventdispatcher.h>
#include <fcitx/instance.h>

#include <windows.h>

#include <algorithm>
#include <chrono>
#include <cstdlib>
#include <filesystem>
#include <future>
#include <iostream>
#include <optional>
#include <utility>

namespace fcitx::windows::engine {

namespace {

// The Fcitx event loop must answer a heartbeat within this window. A loop that
// is stuck this long, or that has exited, can no longer serve keys; ending the
// process lets the launcher start a fresh engine instead of leaving every
// client failing open.
constexpr auto kHeartbeatInterval = std::chrono::seconds(5);
constexpr auto kHeartbeatTimeout = std::chrono::seconds(30);

// Closes a FindFirstChangeNotificationW handle.
struct ChangeNotificationCloser {
    void operator()(void* handle) const noexcept { FindCloseChangeNotification(handle); }
};
using ChangeNotification = std::unique_ptr<void, ChangeNotificationCloser>;

// A setting saved in Settings replaces config.toml in its directory, which signals this
// notification, so the running engine picks it up without polling.
ChangeNotification watchConfigDirectory() {
    const auto directory = FcitxRuntime::configDirectory();
    if (directory.empty())
        return nullptr;
    const HANDLE handle = FindFirstChangeNotificationW(
        directory.c_str(), FALSE,
        FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE);
    return ChangeNotification(handle == INVALID_HANDLE_VALUE ? nullptr : handle);
}
constexpr UINT kRestartExitCode = 70;

std::int64_t steadyMilliseconds() {
    return std::chrono::duration_cast<std::chrono::milliseconds>(
               std::chrono::steady_clock::now().time_since_epoch())
        .count();
}

} // namespace

FcitxDispatcher::FcitxDispatcher() = default;
FcitxDispatcher::~FcitxDispatcher() { stop(); }

bool FcitxDispatcher::start(bool safeMode) {
    if (thread_.joinable())
        return false;
    auto ready = std::make_shared<std::promise<bool>>();
    auto future = ready->get_future();
    thread_ = std::thread([this, ready, safeMode] {
        // The Microsoft runtime keeps the terminate handler per thread.
        reportFatalErrors();
        bool acceptingStarted = false;
        try {
            runtime_ = std::make_unique<FcitxRuntime>();
            if (!runtime_->initialize(safeMode)) {
                runtime_.reset();
                ready->set_value(false);
                return;
            }
            if (testInputMethodIdleMs_ > 0)
                runtime_->setInputMethodIdleTime(std::chrono::milliseconds(testInputMethodIdleMs_));
            dispatcher_ = std::make_unique<::fcitx::EventDispatcher>();
            dispatcher_->attach(&runtime_->eventLoop());
            accepting_.store(true, std::memory_order_release);
            acceptingStarted = true;
            dispatcher_->schedule([ready] { ready->set_value(true); });
            runtime_->eventLoop().exec();
            accepting_.store(false, std::memory_order_release);
            if (!stopping_.load(std::memory_order_acquire))
                terminateForRestart("Fcitx event loop exited unexpectedly");
            dispatcher_->detach();
            dispatcher_.reset();
            runtime_.reset();
        } catch (...) {
            accepting_.store(false, std::memory_order_release);
            if (acceptingStarted && !stopping_.load(std::memory_order_acquire))
                terminateForRestart("Fcitx event loop failed");
            dispatcher_.reset();
            runtime_.reset();
            try {
                ready->set_value(false);
            } catch (...) {
            }
        }
    });
    if (!future.get()) {
        thread_.join();
        return false;
    }
    lastHeartbeatMs_.store(steadyMilliseconds(), std::memory_order_release);
    watchdogStop_.reset(CreateEventW(nullptr, TRUE, FALSE, nullptr));
    if (!watchdogStop_)
        terminateForRestart("Engine watchdog could not start");
    watchdog_ = std::thread([this] { watch(); });
    return true;
}

void FcitxDispatcher::HandleCloser::operator()(void* handle) const noexcept { CloseHandle(handle); }

void FcitxDispatcher::watch() {
    ChangeNotification configChanged = watchConfigDirectory();
    const auto heartbeatMs = static_cast<DWORD>(
        std::chrono::duration_cast<std::chrono::milliseconds>(kHeartbeatInterval).count());
    auto nextHeartbeat = std::chrono::steady_clock::now() + kHeartbeatInterval;
    while (!stopping_.load(std::memory_order_acquire)) {
        // The only periodic wake-up is the heartbeat; everything else is an event.
        const auto untilHeartbeat = std::chrono::duration_cast<std::chrono::milliseconds>(
            nextHeartbeat - std::chrono::steady_clock::now());
        const DWORD timeout = static_cast<DWORD>(
            std::clamp<std::int64_t>(untilHeartbeat.count() + 1, 0, heartbeatMs));
        const HANDLE handles[2] = {watchdogStop_.get(), configChanged.get()};
        const DWORD count = configChanged ? 2 : 1;
        const DWORD waited = WaitForMultipleObjects(count, handles, FALSE, timeout);
        if (waited == WAIT_OBJECT_0 || waited == WAIT_FAILED)
            break;
        const bool configSignaled = waited == WAIT_OBJECT_0 + 1;
        if (configSignaled && !FindNextChangeNotification(configChanged.get()))
            configChanged.reset();
        const bool heartbeatDue = std::chrono::steady_clock::now() >= nextHeartbeat;
        if (!accepting_.load(std::memory_order_acquire) || !dispatcher_) {
            if (heartbeatDue)
                nextHeartbeat = std::chrono::steady_clock::now() + kHeartbeatInterval;
            continue;
        }
        // The heartbeat re-reads only when there is no notification to wait on or the last
        // reload failed half-way.
        const bool retry =
            heartbeatDue && (!configChanged || configRetry_.load(std::memory_order_acquire));
        if (configSignaled || retry) {
            dispatcher_->schedule([this] {
                try {
                    runtime_->reloadConfigIfChanged();
                    configRetry_.store(false, std::memory_order_release);
                } catch (...) {
                    configRetry_.store(true, std::memory_order_release);
                }
            });
        }
        if (!heartbeatDue)
            continue;
        nextHeartbeat = std::chrono::steady_clock::now() + kHeartbeatInterval;
        const auto silentMs =
            steadyMilliseconds() - lastHeartbeatMs_.load(std::memory_order_acquire);
        if (silentMs >=
            std::chrono::duration_cast<std::chrono::milliseconds>(kHeartbeatTimeout).count()) {
            terminateForRestart("Fcitx event loop stopped responding");
        }
        dispatcher_->schedule([this] {
            lastHeartbeatMs_.store(steadyMilliseconds(), std::memory_order_release);
            try {
                runtime_->saveUserDataWhenIdle();
                runtime_->releaseIdleInputMethods();
            } catch (...) {
            }
        });
    }
}

void FcitxDispatcher::terminateForRestart(const char* reason) {
    std::cerr << reason << "; exiting so the launcher restarts the engine\n";
    std::cerr.flush();
    TerminateProcess(GetCurrentProcess(), kRestartExitCode);
    std::abort();
}

bool FcitxDispatcher::processKey(const ClientContextKey& context, const FcitxKeyRequestC& request,
                                 RuntimeResult& result, std::chrono::milliseconds timeout) {
    if (!accepting_.load(std::memory_order_acquire) || !dispatcher_)
        return false;
    auto completed = std::make_shared<std::promise<RuntimeResult>>();
    auto future = completed->get_future();
    // Absolute deadline: the queued work re-checks it right before touching
    // Fcitx state. If the caller already gave up (timeout), the task must not
    // execute at all - the client has fail-opened the key and a late
    // processKey would silently mutate composition/history after the caller
    // stopped listening. Already-running work cannot be aborted mid-flight,
    // but work that only got scheduled and then stalled is dropped here.
    const auto deadline = std::chrono::steady_clock::now() + timeout;
    dispatcher_->schedule([this, context, request, completed, deadline] {
        if (testDispatchDelayMs_ > 0 &&
            !testDispatchDelayConsumed_.exchange(true, std::memory_order_acq_rel)) {
            Sleep(testDispatchDelayMs_);
        }
        if (std::chrono::steady_clock::now() >= deadline) {
            droppedCount_.fetch_add(1, std::memory_order_acq_rel);
            try {
                completed->set_value(RuntimeResult{});
            } catch (...) {
            }
            return;
        }
        try {
            completed->set_value(runtime_->processKey(context, request));
        } catch (const std::exception& error) {
            std::cerr << "Fcitx dispatcher request failed: " << error.what() << '\n';
            completed->set_exception(std::current_exception());
        } catch (...) {
            std::cerr << "Fcitx dispatcher request failed with unknown exception\n";
            completed->set_exception(std::current_exception());
        }
    });
    if (future.wait_for(timeout) != std::future_status::ready) {
        std::cerr << "Fcitx dispatcher request exceeded " << timeout.count() << " ms\n";
        return false;
    }
    try {
        result = future.get();
        return true;
    } catch (...) {
        return false;
    }
}

bool FcitxDispatcher::selectCandidate(std::uint32_t targetProcessId,
                                      const FcitxCandidateSelectRequestC& request,
                                      RuntimeResult& result, std::chrono::milliseconds timeout) {
    if (!accepting_.load(std::memory_order_acquire) || !dispatcher_)
        return false;
    auto completed = std::make_shared<std::promise<RuntimeResult>>();
    auto future = completed->get_future();
    const auto deadline = std::chrono::steady_clock::now() + timeout;
    dispatcher_->schedule([this, targetProcessId, request, completed, deadline] {
        if (testDispatchDelayMs_ > 0 &&
            !testDispatchDelayConsumed_.exchange(true, std::memory_order_acq_rel)) {
            Sleep(testDispatchDelayMs_);
        }
        if (std::chrono::steady_clock::now() >= deadline) {
            droppedCount_.fetch_add(1, std::memory_order_acq_rel);
            try {
                completed->set_value(RuntimeResult{});
            } catch (...) {
            }
            return;
        }
        try {
            completed->set_value(runtime_->selectCandidate(targetProcessId, request));
        } catch (...) {
            completed->set_exception(std::current_exception());
        }
    });
    if (future.wait_for(timeout) != std::future_status::ready)
        return false;
    try {
        result = future.get();
        return true;
    } catch (...) {
        return false;
    }
}

bool FcitxDispatcher::takePendingState(const ClientContextKey& context,
                                       const FcitxStateRequestC& request, RuntimeResult& result,
                                       std::chrono::milliseconds timeout) {
    if (!accepting_.load(std::memory_order_acquire) || !dispatcher_)
        return false;
    auto completed = std::make_shared<std::promise<RuntimeResult>>();
    auto future = completed->get_future();
    const auto deadline = std::chrono::steady_clock::now() + timeout;
    dispatcher_->schedule([this, context, request, completed, deadline] {
        if (testDispatchDelayMs_ > 0 &&
            !testDispatchDelayConsumed_.exchange(true, std::memory_order_acq_rel)) {
            Sleep(testDispatchDelayMs_);
        }
        if (std::chrono::steady_clock::now() >= deadline) {
            droppedCount_.fetch_add(1, std::memory_order_acq_rel);
            try {
                completed->set_value(RuntimeResult{});
            } catch (...) {
            }
            return;
        }
        try {
            completed->set_value(runtime_->takePendingState(context, request));
        } catch (...) {
            completed->set_exception(std::current_exception());
        }
    });
    if (future.wait_for(timeout) != std::future_status::ready)
        return false;
    try {
        result = future.get();
        return true;
    } catch (...) {
        return false;
    }
}

bool FcitxDispatcher::queryInputMethodStatus(InputMethodStatus& result,
                                             std::chrono::milliseconds timeout) {
    result = {};
    if (!accepting_.load(std::memory_order_acquire) || !dispatcher_)
        return false;
    auto completed = std::make_shared<std::promise<InputMethodStatus>>();
    auto future = completed->get_future();
    const auto deadline = std::chrono::steady_clock::now() + timeout;
    dispatcher_->schedule([this, completed, deadline] {
        if (std::chrono::steady_clock::now() >= deadline) {
            droppedCount_.fetch_add(1, std::memory_order_acq_rel);
            try {
                completed->set_value(InputMethodStatus{});
            } catch (...) {
            }
            return;
        }
        try {
            completed->set_value(runtime_->currentInputMethod());
        } catch (...) {
            completed->set_exception(std::current_exception());
        }
    });
    if (future.wait_for(timeout) != std::future_status::ready)
        return false;
    try {
        result = future.get();
        return true;
    } catch (...) {
        result = {};
        return false;
    }
}

bool FcitxDispatcher::config(bool set, std::string uri, std::string value, std::string& payload,
                             std::chrono::milliseconds timeout) {
    payload.clear();
    if (!accepting_.load(std::memory_order_acquire) || !dispatcher_)
        return false;
    auto completed = std::make_shared<std::promise<std::optional<std::string>>>();
    auto future = completed->get_future();
    const auto deadline = std::chrono::steady_clock::now() + timeout;
    dispatcher_->schedule(
        [this, completed, deadline, set, uri = std::move(uri), value = std::move(value)] {
            // A late write must not change a setting after Settings gave up.
            if (std::chrono::steady_clock::now() >= deadline) {
                droppedCount_.fetch_add(1, std::memory_order_acq_rel);
                try {
                    completed->set_value(std::nullopt);
                } catch (...) {
                }
                return;
            }
            try {
                if (set) {
                    completed->set_value(runtime_->configSet(uri, value)
                                             ? std::optional<std::string>(std::string{})
                                             : std::nullopt);
                } else {
                    completed->set_value(runtime_->configGet(uri));
                }
            } catch (...) {
                completed->set_exception(std::current_exception());
            }
        });
    if (future.wait_for(timeout) != std::future_status::ready)
        return false;
    try {
        auto result = future.get();
        if (!result)
            return false;
        payload = std::move(*result);
        return true;
    } catch (...) {
        return false;
    }
}

bool FcitxDispatcher::statusArea(const ClientContextKey& key, std::uint32_t activate,
                                 std::string& payload, std::chrono::milliseconds timeout) {
    payload.clear();
    if (!accepting_.load(std::memory_order_acquire) || !dispatcher_)
        return false;
    auto completed = std::make_shared<std::promise<std::string>>();
    auto future = completed->get_future();
    const auto deadline = std::chrono::steady_clock::now() + timeout;
    dispatcher_->schedule([this, completed, deadline, key, activate] {
        // A late menu choice must not run after the client gave up.
        if (std::chrono::steady_clock::now() >= deadline) {
            droppedCount_.fetch_add(1, std::memory_order_acq_rel);
            try {
                completed->set_value(std::string{});
            } catch (...) {
            }
            return;
        }
        try {
            completed->set_value(runtime_->statusArea(key, activate));
        } catch (...) {
            completed->set_exception(std::current_exception());
        }
    });
    if (future.wait_for(timeout) != std::future_status::ready) {
        std::cerr << "status-area=late\n";
        return false;
    }
    try {
        payload = future.get();
        if (payload.empty())
            std::cerr << "status-area=empty\n";
        return !payload.empty();
    } catch (const std::exception& error) {
        std::cerr << "status-area=failed " << error.what() << '\n';
        payload.clear();
        return false;
    } catch (...) {
        std::cerr << "status-area=failed\n";
        payload.clear();
        return false;
    }
}

bool FcitxDispatcher::inputMethodAction(const ClientContextKey& key, bool toggle,
                                        InputMethodStatus& result,
                                        std::chrono::milliseconds timeout) {
    result = {};
    if (!accepting_.load(std::memory_order_acquire) || !dispatcher_)
        return false;
    auto completed = std::make_shared<std::promise<InputMethodStatus>>();
    auto future = completed->get_future();
    const auto deadline = std::chrono::steady_clock::now() + timeout;
    dispatcher_->schedule([this, completed, deadline, key, toggle] {
        // A late toggle must not flip the mode after the client gave up.
        if (std::chrono::steady_clock::now() >= deadline) {
            droppedCount_.fetch_add(1, std::memory_order_acq_rel);
            try {
                completed->set_value(InputMethodStatus{});
            } catch (...) {
            }
            return;
        }
        try {
            completed->set_value(runtime_->inputMethodAction(key, toggle));
        } catch (...) {
            completed->set_exception(std::current_exception());
        }
    });
    if (future.wait_for(timeout) != std::future_status::ready)
        return false;
    try {
        result = future.get();
        return !result.id.empty();
    } catch (...) {
        result = {};
        return false;
    }
}

void FcitxDispatcher::forgetConnection(std::uint64_t connectionId) {
    if (!accepting_.load(std::memory_order_acquire) || !dispatcher_ || connectionId == 0)
        return;
    dispatcher_->schedule([this, connectionId] { runtime_->forgetConnection(connectionId); });
}

void FcitxDispatcher::stop() {
    stopping_.store(true, std::memory_order_release);
    if (watchdogStop_)
        SetEvent(watchdogStop_.get());
    if (watchdog_.joinable())
        watchdog_.join();
    accepting_.store(false, std::memory_order_release);
    if (dispatcher_ && runtime_) {
        dispatcher_->schedule([this] { runtime_->eventLoop().exit(); });
    }
    if (thread_.joinable())
        thread_.join();
}

} // namespace fcitx::windows::engine
