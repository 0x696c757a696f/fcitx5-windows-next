#pragma once

#include "engine_core_ffi.h"
#include "fcitx_runtime.h"
#include "protocol_ffi.h"

#include <fcitx-utils/capabilityflags.h>
#include <fcitx-utils/key.h>
#include <fcitx/event.h>
#include <fcitx/inputcontext.h>
#include <fcitx/surroundingtext.h>

#include <cstddef>
#include <cstdint>
#include <optional>
#include <string>
#include <utility>

namespace fcitx::windows::engine {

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

inline FcitxEngineContextKeyC toLedgerKey(const ClientContextKey& key) {
    return FcitxEngineContextKeyC{key.processId, key.connectionId, key.contextId};
}

inline FcitxEngineCaretC toLedgerCaret(const FcitxCaretRectC& caret) {
    return FcitxEngineCaretC{caret.valid, caret.left,   caret.top,
                             caret.right, caret.bottom, caret.dpi};
}

inline FcitxCaretRectC fromLedgerCaret(const FcitxEngineCaretC& caret) {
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

// The preedit the application shows, and the caret in it as a UTF-8 offset.
std::pair<std::string, std::uint32_t> readPreedit(EngineInputContext& context);
// Whether starting an engine left nothing behind that a user would see.
bool warmupHasNoUserState(EngineInputContext& context);

} // namespace fcitx::windows::engine
