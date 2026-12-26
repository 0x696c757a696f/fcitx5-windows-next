#include "crash_report.h"

#include <Windows.h>

#include <array>
#include <atomic>
#include <csignal>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <exception>
#include <typeinfo>

#if __has_include(<cxxabi.h>)
#include <cxxabi.h>
#define FCITX_ENGINE_HAS_CXXABI 1
#else
#define FCITX_ENGINE_HAS_CXXABI 0
#endif

namespace fcitx::windows::engine {
namespace {

std::atomic<bool> reported{};

// An address as the file it lies in and the offset there, which the release's symbols resolve.
void printAddress(const void* address) {
    HMODULE module = nullptr;
    std::array<char, MAX_PATH> path{};
    const char* name = "?";
    std::size_t offset = reinterpret_cast<std::size_t>(address);
    if (GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS |
                               GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                           static_cast<LPCSTR>(address), &module) &&
        module) {
        const DWORD size = GetModuleFileNameA(module, path.data(), static_cast<DWORD>(path.size()));
        if (size != 0 && size < path.size()) {
            name = path.data();
            for (const char* cursor = path.data(); *cursor; ++cursor) {
                if (*cursor == '\\' || *cursor == '/')
                    name = cursor + 1;
            }
        }
        offset -= reinterpret_cast<std::size_t>(module);
    }
    std::fprintf(stderr, "  at %s+0x%zx\n", name, offset);
}

void printStack() {
    std::array<void*, 24> frames{};
    const USHORT count =
        CaptureStackBackTrace(0, static_cast<DWORD>(frames.size()), frames.data(), nullptr);
    for (USHORT index = 0; index < count; ++index)
        printAddress(frames[index]);
    std::fflush(stderr);
}

void printException() {
    const std::exception_ptr pending = std::current_exception();
    if (!pending)
        return;
    try {
        std::rethrow_exception(pending);
    } catch (const std::exception& error) {
        std::fprintf(stderr, "engine failure: exception %s: %s\n", typeid(error).name(),
                     error.what());
    } catch (...) {
        std::fprintf(stderr, "engine failure: exception of an unknown type\n");
    }
}

void onTerminate() {
    if (!reported.exchange(true)) {
        std::fprintf(stderr, "engine failure: terminate on thread %lu\n", GetCurrentThreadId());
        printException();
        printStack();
    }
    std::abort();
}

void onAbort(int) {
    if (!reported.exchange(true)) {
        std::fprintf(stderr, "engine failure: abort on thread %lu\n", GetCurrentThreadId());
        printException();
        printStack();
    }
}

LONG WINAPI onUnhandledException(EXCEPTION_POINTERS* information) {
    if (information && information->ExceptionRecord && !reported.exchange(true)) {
        const EXCEPTION_RECORD& record = *information->ExceptionRecord;
        std::fprintf(stderr, "engine failure: exception code 0x%08lx on thread %lu\n",
                     record.ExceptionCode, GetCurrentThreadId());
        printAddress(record.ExceptionAddress);
#if FCITX_ENGINE_HAS_CXXABI
        // A C++ exception that no frame catches arrives here with this code and never reaches
        // the terminate handler. Entering its catch makes it the current exception, so it can
        // be named.
        constexpr DWORD kCppException = 0x20474343;
        if (record.ExceptionCode == kCppException && record.NumberParameters >= 1) {
            abi::__cxa_begin_catch(reinterpret_cast<void*>(record.ExceptionInformation[0]));
            printException();
        }
#endif
        printStack();
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

// The C runtime ends the process at once, and without a word, when one of its functions is
// handed an argument it rejects: a date outside its range, a bad format, a closed file. With a
// handler the function fails with an error instead, which every caller here already has to
// expect, and the engine goes on. The first few are written down with where they came from.
void onInvalidParameter(const wchar_t*, const wchar_t*, const wchar_t*, unsigned int, uintptr_t) {
    static std::atomic<int> noted{};
    if (noted.fetch_add(1) < 3) {
        std::fprintf(stderr, "engine failure avoided: a C runtime call rejected its argument\n");
        printStack();
    }
}

} // namespace

void reportFatalErrors() {
    _set_invalid_parameter_handler(onInvalidParameter);
    std::set_terminate(onTerminate);
    std::signal(SIGABRT, onAbort);
    SetUnhandledExceptionFilter(onUnhandledException);
}

} // namespace fcitx::windows::engine
