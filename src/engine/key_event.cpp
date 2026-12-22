#include "key_event.h"

#include <Windows.h>

#include <string_view>

namespace fcitx::windows::engine {
namespace {

std::uint32_t firstUtf8CodePoint(std::string_view text) noexcept {
    if (text.empty())
        return 0;
    const auto byte0 = static_cast<unsigned char>(text[0]);
    if (byte0 < 0x80U)
        return byte0;
    if ((byte0 & 0xe0U) == 0xc0U && text.size() >= 2) {
        const auto byte1 = static_cast<unsigned char>(text[1]);
        if ((byte1 & 0xc0U) == 0x80U)
            return ((byte0 & 0x1fU) << 6U) | (byte1 & 0x3fU);
    }
    if ((byte0 & 0xf0U) == 0xe0U && text.size() >= 3) {
        const auto byte1 = static_cast<unsigned char>(text[1]);
        const auto byte2 = static_cast<unsigned char>(text[2]);
        if ((byte1 & 0xc0U) == 0x80U && (byte2 & 0xc0U) == 0x80U)
            return ((byte0 & 0x0fU) << 12U) | ((byte1 & 0x3fU) << 6U) | (byte2 & 0x3fU);
    }
    if ((byte0 & 0xf8U) == 0xf0U && text.size() >= 4) {
        const auto byte1 = static_cast<unsigned char>(text[1]);
        const auto byte2 = static_cast<unsigned char>(text[2]);
        const auto byte3 = static_cast<unsigned char>(text[3]);
        if ((byte1 & 0xc0U) == 0x80U && (byte2 & 0xc0U) == 0x80U && (byte3 & 0xc0U) == 0x80U)
            return ((byte0 & 0x07U) << 18U) | ((byte1 & 0x3fU) << 12U) | ((byte2 & 0x3fU) << 6U) |
                   (byte3 & 0x3fU);
    }
    return 0;
}

std::string_view stringView(FcitxBytesC bytes) noexcept {
    if (bytes.len == 0) {
        return {};
    }
    return {reinterpret_cast<const char*>(bytes.data), bytes.len};
}

KeyStates statesFromRequest(const FcitxKeyRequestC& request) noexcept {
    KeyStates states;
    const bool altGr = (request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_ALTGR) != 0;
    const bool printableAltGr = altGr && !stringView(request.logicalText).empty();
    if ((request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_SHIFT) != 0)
        states |= KeyState::Shift;
    if (!printableAltGr && (request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_CONTROL) != 0)
        states |= KeyState::Ctrl;
    if (!printableAltGr && (request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_ALT) != 0)
        states |= KeyState::Alt;
    if ((request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_SUPER) != 0)
        states |= KeyState::Super;
    return states;
}

KeySym logicalKeySym(std::string_view text) noexcept {
    const std::uint32_t codePoint = firstUtf8CodePoint(text);
    return codePoint == 0 ? FcitxKey_None : Key::keySymFromUnicode(codePoint);
}

} // namespace

Key keyFromRequest(const FcitxKeyRequestC& request) {
    const KeyStates states = statesFromRequest(request);
    if (const KeySym sym = logicalKeySym(stringView(request.logicalText));
        sym != FcitxKey_None && sym != FcitxKey_VoidSymbol) {
        return Key(sym, states, static_cast<int>(request.scanCode));
    }

    const auto vk = request.virtualKey;
    switch (vk) {
    case VK_BACK:
        return Key(FcitxKey_BackSpace, states, static_cast<int>(request.scanCode));
    case VK_RETURN:
        return Key(FcitxKey_Return, states, static_cast<int>(request.scanCode));
    case VK_SPACE:
        return Key(FcitxKey_space, states, static_cast<int>(request.scanCode));
    case VK_ESCAPE:
        return Key(FcitxKey_Escape, states, static_cast<int>(request.scanCode));
    case VK_TAB:
        return Key(FcitxKey_Tab, states, static_cast<int>(request.scanCode));
    case VK_DELETE:
        return Key(FcitxKey_Delete, states, static_cast<int>(request.scanCode));
    case VK_SHIFT:
        return Key(FcitxKey_Shift_L, states, static_cast<int>(request.scanCode));
    case VK_CONTROL:
        return Key(FcitxKey_Control_L, states, static_cast<int>(request.scanCode));
    case VK_MENU:
        return Key(FcitxKey_Alt_L, states, static_cast<int>(request.scanCode));
    case VK_LEFT:
        return Key(FcitxKey_Left, states, static_cast<int>(request.scanCode));
    case VK_RIGHT:
        return Key(FcitxKey_Right, states, static_cast<int>(request.scanCode));
    case VK_UP:
        return Key(FcitxKey_Up, states, static_cast<int>(request.scanCode));
    case VK_DOWN:
        return Key(FcitxKey_Down, states, static_cast<int>(request.scanCode));
    case VK_PRIOR:
        return Key(FcitxKey_Page_Up, states, static_cast<int>(request.scanCode));
    case VK_NEXT:
        return Key(FcitxKey_Page_Down, states, static_cast<int>(request.scanCode));
    case VK_HOME:
        return Key(FcitxKey_Home, states, static_cast<int>(request.scanCode));
    case VK_END:
        return Key(FcitxKey_End, states, static_cast<int>(request.scanCode));
    case VK_DECIMAL:
        return Key(FcitxKey_KP_Decimal, states, static_cast<int>(request.scanCode));
    case VK_ADD:
        return Key(FcitxKey_KP_Add, states, static_cast<int>(request.scanCode));
    case VK_SUBTRACT:
        return Key(FcitxKey_KP_Subtract, states, static_cast<int>(request.scanCode));
    case VK_MULTIPLY:
        return Key(FcitxKey_KP_Multiply, states, static_cast<int>(request.scanCode));
    case VK_DIVIDE:
        return Key(FcitxKey_KP_Divide, states, static_cast<int>(request.scanCode));
    case VK_OEM_PLUS:
        return Key((request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_SHIFT) != 0 ? FcitxKey_plus
                                                                            : FcitxKey_equal,
                   states, static_cast<int>(request.scanCode));
    case VK_OEM_MINUS:
        return Key((request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_SHIFT) != 0 ? FcitxKey_underscore
                                                                            : FcitxKey_minus,
                   states, static_cast<int>(request.scanCode));
    case VK_OEM_COMMA:
        return Key((request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_SHIFT) != 0 ? FcitxKey_less
                                                                            : FcitxKey_comma,
                   states, static_cast<int>(request.scanCode));
    case VK_OEM_PERIOD:
        return Key((request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_SHIFT) != 0 ? FcitxKey_greater
                                                                            : FcitxKey_period,
                   states, static_cast<int>(request.scanCode));
    case VK_OEM_1:
        return Key((request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_SHIFT) != 0 ? FcitxKey_colon
                                                                            : FcitxKey_semicolon,
                   states, static_cast<int>(request.scanCode));
    case VK_OEM_7:
        return Key((request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_SHIFT) != 0 ? FcitxKey_quotedbl
                                                                            : FcitxKey_apostrophe,
                   states, static_cast<int>(request.scanCode));
    case VK_OEM_4:
        return Key((request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_SHIFT) != 0 ? FcitxKey_braceleft
                                                                            : FcitxKey_bracketleft,
                   states, static_cast<int>(request.scanCode));
    case VK_OEM_6:
        return Key((request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_SHIFT) != 0 ? FcitxKey_braceright
                                                                            : FcitxKey_bracketright,
                   states, static_cast<int>(request.scanCode));
    case VK_OEM_2:
        return Key((request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_SHIFT) != 0 ? FcitxKey_question
                                                                            : FcitxKey_slash,
                   states, static_cast<int>(request.scanCode));
    case VK_OEM_3:
        return Key((request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_SHIFT) != 0 ? FcitxKey_asciitilde
                                                                            : FcitxKey_grave,
                   states, static_cast<int>(request.scanCode));
    case VK_OEM_5:
        return Key((request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_SHIFT) != 0 ? FcitxKey_bar
                                                                            : FcitxKey_backslash,
                   states, static_cast<int>(request.scanCode));
    default:
        break;
    }
    if (vk >= 'A' && vk <= 'Z') {
        const bool shifted = (request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_SHIFT) != 0;
        return Key(static_cast<KeySym>((shifted ? FcitxKey_A : FcitxKey_a) + (vk - 'A')), states,
                   static_cast<int>(request.scanCode));
    }
    if (vk >= VK_NUMPAD0 && vk <= VK_NUMPAD9) {
        return Key(static_cast<KeySym>(FcitxKey_KP_0 + (vk - VK_NUMPAD0)), states,
                   static_cast<int>(request.scanCode));
    }
    if (vk >= '0' && vk <= '9') {
        // The TSF sends the layout's character as logical text; this US
        // layout fallback only applies when it could not.
        static constexpr KeySym shiftedDigits[] = {
            FcitxKey_parenright, FcitxKey_exclam,    FcitxKey_at,          FcitxKey_numbersign,
            FcitxKey_dollar,     FcitxKey_percent,   FcitxKey_asciicircum, FcitxKey_ampersand,
            FcitxKey_asterisk,   FcitxKey_parenleft,
        };
        const bool shifted = (request.keyFlags & FCITX5_PROTOCOL_KEY_FLAG_SHIFT) != 0;
        return Key(shifted ? shiftedDigits[vk - '0'] : static_cast<KeySym>(FcitxKey_0 + (vk - '0')),
                   states, static_cast<int>(request.scanCode));
    }
    return Key::fromKeyCode(static_cast<int>(request.scanCode != 0 ? request.scanCode : vk),
                            states);
}

} // namespace fcitx::windows::engine
