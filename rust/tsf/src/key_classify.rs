#![deny(unsafe_op_in_unsafe_fn)]

//! Which keys are text, navigation or modifiers, and modifier chords.

use super::*;

/// Letter, digit and punctuation keys, whose meaning depends on the keyboard
/// layout and the Shift state.
pub(super) fn is_character_key(virtual_key: u16) -> bool {
    (b'A' as u16..=b'Z' as u16).contains(&virtual_key)
        || (b'0' as u16..=b'9' as u16).contains(&virtual_key)
        || [
            VK_OEM_PLUS,
            VK_OEM_MINUS,
            VK_OEM_COMMA,
            VK_OEM_PERIOD,
            VK_OEM_1,
            VK_OEM_2,
            VK_OEM_3,
            VK_OEM_4,
            VK_OEM_5,
            VK_OEM_6,
            VK_OEM_7,
            VK_OEM_102,
        ]
        .iter()
        .any(|key| key.0 == virtual_key)
}

pub(super) fn ascii_letter_text(virtual_key: u32, key_flags: u32) -> String {
    if !(b'A' as u32..=b'Z' as u32).contains(&virtual_key) {
        return String::new();
    }
    let base = if key_flags & protocol::KEY_FLAG_SHIFT != 0 {
        b'A'
    } else {
        b'a'
    };
    char::from(base + (virtual_key as u8 - b'A')).to_string()
}

/// The character the active keyboard layout produces for this key, so that
/// Shift+1 reaches Fcitx as `!` and punctuation follows non-US layouts.
pub(super) fn layout_text_for_key(
    virtual_key: u32,
    scan_code: u32,
    keyboard_layout: u64,
) -> Option<char> {
    // Leave the kernel keyboard state (dead keys) untouched; Windows 10 1607+.
    const TO_UNICODE_KEEP_KEYBOARD_STATE: u32 = 0x4;
    let mut state = [0_u8; 256];
    // SAFETY: `state` is a valid 256-byte buffer for the calling thread's
    // keyboard state.
    unsafe { GetKeyboardState(&mut state) }.ok()?;
    let mut buffer = [0_u16; 8];
    // SAFETY: Both buffers are valid for the call and the layout handle came
    // from GetKeyboardLayout on this thread.
    let written = unsafe {
        ToUnicodeEx(
            virtual_key,
            scan_code,
            &state,
            &mut buffer,
            TO_UNICODE_KEEP_KEYBOARD_STATE,
            Some(HKL(keyboard_layout as usize as *mut c_void)),
        )
    };
    if written != 1 {
        return None;
    }
    char::from_u32(u32::from(buffer[0])).filter(|ch| !ch.is_control())
}

pub(super) fn logical_text_for_key(
    virtual_key: u32,
    scan_code: u32,
    key_flags: u32,
    keyboard_layout: u64,
) -> String {
    // AltGr arrives as Ctrl+Alt, but the layout's AltGr character is text.
    let chord = if key_flags & protocol::KEY_FLAG_ALTGR != 0 {
        protocol::KEY_FLAG_SUPER
    } else {
        protocol::KEY_FLAG_CONTROL | protocol::KEY_FLAG_ALT | protocol::KEY_FLAG_SUPER
    };
    if key_flags & chord != 0
        || key_flags & protocol::KEY_FLAG_RELEASE != 0
        || !is_character_key(virtual_key as u16)
    {
        return String::new();
    }
    match layout_text_for_key(virtual_key, scan_code, keyboard_layout) {
        Some(ch) => ch.to_string(),
        None => ascii_letter_text(virtual_key, key_flags),
    }
}

pub(super) fn is_text_or_candidate_key(virtual_key: u16) -> bool {
    is_character_key(virtual_key)
        || [
            VK_BACK, VK_SPACE, VK_RETURN, VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_PRIOR, VK_NEXT,
            VK_HOME, VK_END,
        ]
        .iter()
        .any(|key| key.0 == virtual_key)
}

/// Keys that only mean something to the engine while a composition is open:
/// Escape cancels it, Tab and Delete edit it in some input methods.
pub(super) fn is_composition_only_key(virtual_key: u16) -> bool {
    [VK_ESCAPE, VK_TAB, VK_DELETE]
        .iter()
        .any(|key| key.0 == virtual_key)
        || is_numpad_key(virtual_key)
}

/// Numpad digits and operators. Outside a composition they type as they are;
/// during one the input method decides (Fcitx's keypad candidate selection).
pub(super) fn is_numpad_key(virtual_key: u16) -> bool {
    (VK_NUMPAD0.0..=VK_NUMPAD9.0).contains(&virtual_key)
        || [VK_DECIMAL, VK_ADD, VK_SUBTRACT, VK_MULTIPLY, VK_DIVIDE]
            .iter()
            .any(|key| key.0 == virtual_key)
}

/// Keys that move through or confirm a composition or a candidate list.
pub(super) fn is_navigation_key(virtual_key: u16) -> bool {
    [
        VK_RETURN, VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_PRIOR, VK_NEXT, VK_HOME, VK_END,
    ]
    .iter()
    .any(|key| key.0 == virtual_key)
}

pub(super) fn is_modifier_key(virtual_key: u16) -> bool {
    [VK_SHIFT, VK_CONTROL, VK_MENU]
        .iter()
        .any(|key| key.0 == virtual_key)
}

/// The modifier-only switch hotkey being held, as the flags the engine
/// matches it with ("Shift", "Ctrl+Shift" or "Alt+Shift" on Shift_L).
pub(super) fn modifier_chord_flags(key_flags: u32) -> Option<u32> {
    let held = key_flags
        & (protocol::KEY_FLAG_CONTROL
            | protocol::KEY_FLAG_SHIFT
            | protocol::KEY_FLAG_ALT
            | protocol::KEY_FLAG_SUPER);
    let ctrl_shift = protocol::KEY_FLAG_CONTROL | protocol::KEY_FLAG_SHIFT;
    let alt_shift = protocol::KEY_FLAG_ALT | protocol::KEY_FLAG_SHIFT;
    (held == protocol::KEY_FLAG_SHIFT || held == ctrl_shift || held == alt_shift).then_some(held)
}

/// The flag of the modifier key `virtual_key` itself. The keyboard state read
/// while its own key-down is being tested may not include it yet.
pub(super) fn modifier_key_flag(virtual_key: u16) -> u32 {
    if virtual_key == VK_SHIFT.0 {
        protocol::KEY_FLAG_SHIFT
    } else if virtual_key == VK_CONTROL.0 {
        protocol::KEY_FLAG_CONTROL
    } else if virtual_key == VK_MENU.0 {
        protocol::KEY_FLAG_ALT
    } else {
        0
    }
}

/// A Shift held longer than this is not a tap: the user held it for a
/// Shift+click or changed their mind, so releasing it switches nothing.
pub(super) const SHIFT_TAP_MAX_MILLISECONDS: u64 = 500;

/// A held switch chord and when it began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ModifierChord {
    pub(super) flags: u32,
    pub(super) started: u64,
}

impl ModifierChord {
    /// The chord after a modifier key-down at `now`. Auto-repeat of the same
    /// chord keeps its start time, so a long press is never mistaken for a tap.
    pub(super) fn pressed(previous: Option<Self>, key_flags: u32, now: u64) -> Option<Self> {
        let flags = modifier_chord_flags(key_flags)?;
        Some(match previous {
            Some(chord) if chord.flags == flags => chord,
            _ => Self {
                flags,
                started: now,
            },
        })
    }

    /// The flags to send on release at `now`, or `None` when a lone Shift
    /// was held too long to count as a tap. While composing, any lone Shift
    /// ends the composition: a slow press must not leave the letters behind.
    pub(super) fn released(self, now: u64, composing: bool) -> Option<u32> {
        (composing
            || self.flags != protocol::KEY_FLAG_SHIFT
            || now.saturating_sub(self.started) <= SHIFT_TAP_MAX_MILLISECONDS)
            .then_some(self.flags)
    }
}
