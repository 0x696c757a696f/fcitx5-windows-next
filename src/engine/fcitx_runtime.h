#pragma once

#include "protocol_ffi.h"

#include <chrono>
#include <cstdint>
#include <filesystem>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace fcitx {
class EventLoop;
}

namespace fcitx::windows::engine {

// This is the Fcitx candidate data flattened for the Rust protocol ABI. Its
// strings are owned only while the direct Fcitx adapter assembles a response.
struct CandidateView {
    std::uint64_t id{};
    std::string labelUtf8;
    std::string textUtf8;
    std::string commentUtf8;
};

struct ClientContextKey {
    std::uint32_t processId{};
    std::uint64_t connectionId{};
    std::uint64_t contextId{};

    bool operator==(const ClientContextKey&) const = default;
};

struct RuntimeResult {
    bool handled{};
    std::string commitUtf8;
    std::string preeditUtf8;
    std::uint32_t preeditCaretUtf8{};
    std::uint64_t compositionId{};
    std::uint64_t revision{};
    std::vector<CandidateView> candidates;
    std::uint32_t selectedCandidate{UINT32_MAX};
    std::uint32_t candidatePage{};
    std::uint32_t candidateTotal{};
    std::uint8_t candidateVisibility{};
    std::uint32_t candidatePageSize{};
    bool candidateBulk{};
    bool candidateEnd{};
    bool deleteSurroundingText{};
    std::int32_t deleteSurroundingOffset{};
    std::uint32_t deleteSurroundingSize{};
    bool forwardKey{};
    std::uint32_t forwardKeySym{};
    std::uint32_t forwardKeyStates{};
    std::int32_t forwardKeyCode{};
    bool forwardKeyRelease{};
    FcitxCaretRectC caret{0, 0, 0, 0, 0, 96};
    bool popupAllowed{true};
    std::string contentLocaleUtf8;
    // The engine connection that owns the context, set by selectCandidate.
    std::uint64_t ownerConnectionId{};
};

struct InputMethodInfo {
    std::string id;
    std::string name;
    std::string nativeName;
    bool selected{};
};

struct InputMethodStatus {
    std::string id;
    std::string name;
    std::string nativeName;
    std::string shortLabel;
};

class FcitxRuntime final {
  public:
    FcitxRuntime();
    ~FcitxRuntime();

    FcitxRuntime(const FcitxRuntime&) = delete;
    FcitxRuntime& operator=(const FcitxRuntime&) = delete;

    [[nodiscard]] bool initialize(bool safeMode = false);
    [[nodiscard]] ::fcitx::EventLoop& eventLoop();
    [[nodiscard]] RuntimeResult processKey(const ClientContextKey& key,
                                           const FcitxKeyRequestC& request);
    [[nodiscard]] RuntimeResult selectCandidate(std::uint32_t targetProcessId,
                                                const FcitxCandidateSelectRequestC& request);
    [[nodiscard]] RuntimeResult takePendingState(const ClientContextKey& key,
                                                 const FcitxStateRequestC& request);
    [[nodiscard]] std::vector<InputMethodInfo> inputMethods() const;
    [[nodiscard]] InputMethodStatus currentInputMethod() const;
    // Returns the input method of `key`'s context; with `toggle` it first
    // switches between the keyboard and the default input method, as the
    // toggle hotkey does.
    [[nodiscard]] InputMethodStatus inputMethodAction(const ClientContextKey& key, bool toggle);
    // The status area of `key`'s context as the StatusAreaResponse payload:
    // input method, sub-mode and the actions it offers. A nonzero `activate`
    // first triggers the listed action with that id.
    [[nodiscard]] std::string statusArea(const ClientContextKey& key, std::uint32_t activate);
    [[nodiscard]] bool setDefaultInputMethod(std::string_view id);
    // Applies config.toml again when Settings saved it since the last read,
    // so enabled input methods, the default and candidate options take
    // effect without restarting the engine.
    // Directory that holds the engine's config.toml; empty when it cannot be resolved.
    [[nodiscard]] static std::filesystem::path configDirectory();
    void reloadConfigIfChanged();
    // Saves what the input methods learned (user words, history) once typing
    // has paused for a few seconds, so a crash or restart does not lose it.
    void saveUserDataWhenIdle();
    // Unloads input methods other than the default that no window has used for a while.
    void releaseIdleInputMethods();
    void setInputMethodIdleTime(std::chrono::milliseconds time);
    // Settings' access to Fcitx configurations; see fcitx_config_bridge.h.
    [[nodiscard]] std::optional<std::string> configGet(std::string_view uri);
    [[nodiscard]] bool configSet(std::string_view uri, std::string_view value);
    void forgetConnection(std::uint64_t connectionId);

    class Impl;

  private:
    std::unique_ptr<Impl> impl_;
};

} // namespace fcitx::windows::engine
