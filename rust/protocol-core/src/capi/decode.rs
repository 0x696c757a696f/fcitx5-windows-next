#![deny(unsafe_op_in_unsafe_fn)]

//! Decodes frames into C messages.

use super::*;

/// # Safety
/// `metadata`, `out`, `strings_needed` must be writable/valid pointers;
/// `body`/`body_length` must describe a readable buffer; `strings`/
/// `strings_capacity` must describe a writable buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_decode_hello_request(
    metadata: *const FcitxMetadataC,
    body: *const u8,
    body_length: usize,
    out: *mut FcitxHelloRequestC,
    strings: *mut u8,
    strings_capacity: usize,
    strings_needed: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if metadata.is_null()
            || out.is_null()
            || strings_needed.is_null()
            || (body.is_null() && body_length != 0)
            || (strings.is_null() && strings_capacity != 0)
        {
            return 0;
        }
        let frame = FrameView {
            message_type: MessageType::HelloRequest,
            // SAFETY: null is rejected above; the FFI ABI requires `metadata` to be
            // aligned, initialized, and immutable for this call's lifetime.
            metadata: metadata_from_c(unsafe { &*metadata }),
            body: if body_length == 0 {
                &[][..]
            } else {
                // SAFETY: caller provides a valid buffer of `body_length`.
                unsafe { std::slice::from_raw_parts(body, body_length) }
            },
        };
        let Some(msg) = decode_hello_request(&frame) else {
            return 0;
        };
        // SAFETY: `out` is writable (checked above).
        let o = unsafe { &mut *out };
        o.client_architecture_bits = msg.client_architecture_bits;
        o.client_process_id = msg.client_process_id;
        o.notification_event = msg.notification_event;
        // SAFETY: `strings_needed` is writable (checked above).
        unsafe { *strings_needed = 0 };
        1
    });
    result.unwrap_or(0)
}

/// # Safety
/// `metadata`, `out`, `strings_needed` must be writable/valid pointers;
/// `body`/`body_length` must describe a readable buffer; `strings`/
/// `strings_capacity` must describe a writable buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_decode_hello_response(
    metadata: *const FcitxMetadataC,
    body: *const u8,
    body_length: usize,
    out: *mut FcitxHelloResponseC,
    strings: *mut u8,
    strings_capacity: usize,
    strings_needed: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if metadata.is_null()
            || out.is_null()
            || strings_needed.is_null()
            || (body.is_null() && body_length != 0)
            || (strings.is_null() && strings_capacity != 0)
        {
            return 0;
        }
        let frame = FrameView {
            message_type: MessageType::HelloResponse,
            // SAFETY: null is rejected above; the FFI ABI requires `metadata` to be
            // aligned, initialized, and immutable for this call's lifetime.
            metadata: metadata_from_c(unsafe { &*metadata }),
            body: if body_length == 0 {
                &[][..]
            } else {
                // SAFETY: caller provides a valid buffer of `body_length`.
                unsafe { std::slice::from_raw_parts(body, body_length) }
            },
        };
        let Some(msg) = decode_hello_response(&frame) else {
            return 0;
        };
        // SAFETY: `out` is writable (checked above).
        let o = unsafe { &mut *out };
        o.status = msg.status as u32;
        o.server_architecture_bits = msg.server_architecture_bits;
        // SAFETY: `strings_needed` is writable (checked above).
        unsafe { *strings_needed = 0 };
        1
    });
    result.unwrap_or(0)
}

/// # Safety
/// `metadata`, `out`, `strings_needed` must be writable/valid pointers;
/// `body`/`body_length` must describe a readable buffer; `strings`/
/// `strings_capacity` must describe a writable buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_decode_key_request(
    metadata: *const FcitxMetadataC,
    body: *const u8,
    body_length: usize,
    out: *mut FcitxKeyRequestC,
    strings: *mut u8,
    strings_capacity: usize,
    strings_needed: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if metadata.is_null()
            || out.is_null()
            || strings_needed.is_null()
            || (body.is_null() && body_length != 0)
            || (strings.is_null() && strings_capacity != 0)
        {
            return 0;
        }
        let frame = FrameView {
            message_type: MessageType::KeyRequest,
            // SAFETY: null is rejected above; the FFI ABI requires `metadata` to be
            // aligned, initialized, and immutable for this call's lifetime.
            metadata: metadata_from_c(unsafe { &*metadata }),
            body: if body_length == 0 {
                &[][..]
            } else {
                // SAFETY: caller provides a valid buffer of `body_length`.
                unsafe { std::slice::from_raw_parts(body, body_length) }
            },
        };
        let Some(msg) = decode_key_request(&frame) else {
            return 0;
        };
        let needed = msg.logical_text_utf8.len()
            + msg.input_method_utf8.len()
            + msg.surrounding_text_utf8.len();
        if needed > strings_capacity {
            // SAFETY: `strings_needed` is writable (checked above).
            unsafe { *strings_needed = needed };
            return 0;
        }
        // SAFETY: `strings` is writable for `strings_capacity` bytes and
        // `needed <= strings_capacity`.
        let mut arena = ArenaWriter::new(strings, strings_capacity);
        // SAFETY: `out` is writable (checked above).
        let o = unsafe { &mut *out };
        o.virtual_key = msg.virtual_key;
        o.key_flags = msg.key_flags;
        o.scan_code = msg.scan_code;
        o.extended_key = msg.extended_key as u8;
        o.popup_allowed = msg.popup_allowed as u8;
        o.keyboard_layout = msg.keyboard_layout;
        // SAFETY: arena capacity pre-verified.
        o.logical_text = unsafe { arena.write(&msg.logical_text_utf8) };
        // SAFETY: arena capacity pre-verified.
        o.input_method = unsafe { arena.write(&msg.input_method_utf8) };
        o.surrounding_text_valid = msg.surrounding_text_valid as u8;
        // SAFETY: arena capacity pre-verified.
        o.surrounding_text = unsafe { arena.write(&msg.surrounding_text_utf8) };
        o.surrounding_cursor = msg.surrounding_cursor;
        o.surrounding_anchor = msg.surrounding_anchor;
        o.caret = caret_to_c(&msg.caret);
        // SAFETY: `strings_needed` is writable (checked above).
        unsafe { *strings_needed = needed };
        1
    });
    result.unwrap_or(0)
}

/// # Safety
/// `metadata`, `out`, `strings_needed`, `candidates_needed` must be
/// writable/valid pointers; `body`/`body_length` must describe a readable
/// buffer; `strings`/`strings_capacity` and `candidates`/`candidates_capacity`
/// must describe writable buffers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_decode_key_response(
    metadata: *const FcitxMetadataC,
    body: *const u8,
    body_length: usize,
    out: *mut FcitxKeyResponseC,
    strings: *mut u8,
    strings_capacity: usize,
    strings_needed: *mut usize,
    candidates: *mut FcitxCandidateRecordC,
    candidates_capacity: usize,
    candidates_needed: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if metadata.is_null()
            || out.is_null()
            || strings_needed.is_null()
            || candidates_needed.is_null()
            || (body.is_null() && body_length != 0)
            || (strings.is_null() && strings_capacity != 0)
            || (candidates.is_null() && candidates_capacity != 0)
        {
            return 0;
        }
        let frame = FrameView {
            message_type: MessageType::KeyResponse,
            // SAFETY: null is rejected above; the FFI ABI requires `metadata` to be
            // aligned, initialized, and immutable for this call's lifetime.
            metadata: metadata_from_c(unsafe { &*metadata }),
            body: if body_length == 0 {
                &[][..]
            } else {
                // SAFETY: caller provides a valid buffer of `body_length`.
                unsafe { std::slice::from_raw_parts(body, body_length) }
            },
        };
        let Some(msg) = decode_key_response(&frame) else {
            return 0;
        };
        let mut strings_total =
            msg.commit_utf8.len() + msg.preedit_utf8.len() + msg.content_locale_utf8.len();
        for candidate in &msg.candidates {
            strings_total += candidate.label_utf8.len()
                + candidate.text_utf8.len()
                + candidate.comment_utf8.len();
        }
        if strings_total > strings_capacity || msg.candidates.len() > candidates_capacity {
            // SAFETY: `strings_needed`/`candidates_needed` are writable.
            unsafe {
                *strings_needed = strings_total;
                *candidates_needed = msg.candidates.len();
            }
            return 0;
        }
        // SAFETY: arena capacity pre-verified.
        let mut arena = ArenaWriter::new(strings, strings_capacity);
        // SAFETY: `out` is writable (checked above).
        let o = unsafe { &mut *out };
        o.status = msg.status as u32;
        o.handled = msg.handled as u8;
        // SAFETY: arena capacity pre-verified.
        o.commit = unsafe { arena.write(&msg.commit_utf8) };
        // SAFETY: arena capacity pre-verified.
        o.preedit = unsafe { arena.write(&msg.preedit_utf8) };
        o.preedit_caret_utf8 = msg.preedit_caret_utf8;
        o.selected_candidate = msg.selected_candidate;
        o.candidate_page = msg.candidate_page;
        o.candidate_total = msg.candidate_total;
        o.candidate_visibility = msg.candidate_visibility;
        o.candidate_page_size = msg.candidate_page_size;
        o.candidate_bulk = msg.candidate_bulk as u8;
        o.candidate_end = msg.candidate_end as u8;
        o.delete_surrounding_text = msg.delete_surrounding_text as u8;
        o.delete_surrounding_offset = msg.delete_surrounding_offset;
        o.delete_surrounding_size = msg.delete_surrounding_size;
        o.forward_key = msg.forward_key as u8;
        o.forward_key_sym = msg.forward_key_sym;
        o.forward_key_states = msg.forward_key_states;
        o.forward_key_code = msg.forward_key_code;
        o.forward_key_release = msg.forward_key_release as u8;
        o.caret = caret_to_c(&msg.caret);
        o.popup_allowed = msg.popup_allowed as u8;
        // SAFETY: arena capacity pre-verified.
        o.content_locale = unsafe { arena.write(&msg.content_locale_utf8) };
        // SAFETY: `candidates` is writable for `candidates_capacity` records
        // and `msg.candidates.len() <= candidates_capacity`.
        if !msg.candidates.is_empty() {
            // SAFETY: `candidates` is non-null when records are requested, and the
            // FFI ABI provides exclusive, aligned initialized record storage.
            let out_candidates =
                unsafe { std::slice::from_raw_parts_mut(candidates, msg.candidates.len()) };
            for (target, candidate) in out_candidates.iter_mut().zip(&msg.candidates) {
                target.id = candidate.id;
                // SAFETY: arena capacity pre-verified.
                target.label = unsafe { arena.write(&candidate.label_utf8) };
                // SAFETY: arena capacity pre-verified.
                target.text = unsafe { arena.write(&candidate.text_utf8) };
                // SAFETY: arena capacity pre-verified.
                target.comment = unsafe { arena.write(&candidate.comment_utf8) };
            }
        }
        o.candidates = candidates;
        o.candidate_count = msg.candidates.len();
        // SAFETY: `strings_needed`/`candidates_needed` are writable.
        unsafe {
            *strings_needed = strings_total;
            *candidates_needed = msg.candidates.len();
        }
        1
    });
    result.unwrap_or(0)
}

/// # Safety
/// `metadata`, `out`, `strings_needed` must be writable/valid pointers;
/// `body`/`body_length` must describe a readable buffer; `strings`/
/// `strings_capacity` must describe a writable buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_decode_candidate_select_request(
    metadata: *const FcitxMetadataC,
    body: *const u8,
    body_length: usize,
    out: *mut FcitxCandidateSelectRequestC,
    strings: *mut u8,
    strings_capacity: usize,
    strings_needed: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if metadata.is_null()
            || out.is_null()
            || strings_needed.is_null()
            || (body.is_null() && body_length != 0)
            || (strings.is_null() && strings_capacity != 0)
        {
            return 0;
        }
        let frame = FrameView {
            message_type: MessageType::CandidateSelectRequest,
            // SAFETY: null is rejected above; the FFI ABI requires `metadata` to be
            // aligned, initialized, and immutable for this call's lifetime.
            metadata: metadata_from_c(unsafe { &*metadata }),
            body: if body_length == 0 {
                &[][..]
            } else {
                // SAFETY: caller provides a valid buffer of `body_length`.
                unsafe { std::slice::from_raw_parts(body, body_length) }
            },
        };
        let Some(msg) = decode_candidate_select_request(&frame) else {
            return 0;
        };
        // SAFETY: `out` is writable (checked above).
        let o = unsafe { &mut *out };
        o.target_process_id = msg.target_process_id;
        o.candidate_id = msg.candidate_id;
        // SAFETY: `strings_needed` is writable (checked above).
        unsafe { *strings_needed = 0 };
        1
    });
    result.unwrap_or(0)
}

/// # Safety
/// `metadata`, `out`, `strings_needed` must be writable/valid pointers;
/// `body`/`body_length` must describe a readable buffer; `strings`/
/// `strings_capacity` must describe a writable buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_decode_candidate_select_response(
    metadata: *const FcitxMetadataC,
    body: *const u8,
    body_length: usize,
    out: *mut FcitxCandidateSelectResponseC,
    strings: *mut u8,
    strings_capacity: usize,
    strings_needed: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if metadata.is_null()
            || out.is_null()
            || strings_needed.is_null()
            || (body.is_null() && body_length != 0)
            || (strings.is_null() && strings_capacity != 0)
        {
            return 0;
        }
        let frame = FrameView {
            message_type: MessageType::CandidateSelectResponse,
            // SAFETY: null is rejected above; the FFI ABI requires `metadata` to be
            // aligned, initialized, and immutable for this call's lifetime.
            metadata: metadata_from_c(unsafe { &*metadata }),
            body: if body_length == 0 {
                &[][..]
            } else {
                // SAFETY: caller provides a valid buffer of `body_length`.
                unsafe { std::slice::from_raw_parts(body, body_length) }
            },
        };
        let Some(msg) = decode_candidate_select_response(&frame) else {
            return 0;
        };
        // SAFETY: `out` is writable (checked above).
        let o = unsafe { &mut *out };
        o.status = msg.status as u32;
        // SAFETY: `strings_needed` is writable (checked above).
        unsafe { *strings_needed = 0 };
        1
    });
    result.unwrap_or(0)
}

/// # Safety
/// `metadata`, `out`, `strings_needed` must be writable/valid pointers;
/// `body`/`body_length` must describe a readable buffer; `strings`/
/// `strings_capacity` must describe a writable buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_decode_state_request(
    metadata: *const FcitxMetadataC,
    body: *const u8,
    body_length: usize,
    out: *mut FcitxStateRequestC,
    strings: *mut u8,
    strings_capacity: usize,
    strings_needed: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if metadata.is_null()
            || out.is_null()
            || strings_needed.is_null()
            || (body.is_null() && body_length != 0)
            || (strings.is_null() && strings_capacity != 0)
        {
            return 0;
        }
        let frame = FrameView {
            message_type: MessageType::StateRequest,
            // SAFETY: null is rejected above; the FFI ABI requires `metadata` to be
            // aligned, initialized, and immutable for this call's lifetime.
            metadata: metadata_from_c(unsafe { &*metadata }),
            body: if body_length == 0 {
                &[][..]
            } else {
                // SAFETY: caller provides a valid buffer of `body_length`.
                unsafe { std::slice::from_raw_parts(body, body_length) }
            },
        };
        let Some(_msg) = decode_state_request(&frame) else {
            return 0;
        };
        // SAFETY: `strings_needed` is writable (checked above).
        unsafe { *strings_needed = 0 };
        1
    });
    result.unwrap_or(0)
}

/// # Safety
/// `metadata`, `out`, `strings_needed` must be writable/valid pointers;
/// `body`/`body_length` must describe a readable buffer; `strings`/
/// `strings_capacity` must describe a writable buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_decode_engine_status_request(
    metadata: *const FcitxMetadataC,
    body: *const u8,
    body_length: usize,
    out: *mut FcitxEngineStatusRequestC,
    strings: *mut u8,
    strings_capacity: usize,
    strings_needed: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if metadata.is_null()
            || out.is_null()
            || strings_needed.is_null()
            || (body.is_null() && body_length != 0)
            || (strings.is_null() && strings_capacity != 0)
        {
            return 0;
        }
        let frame = FrameView {
            message_type: MessageType::EngineStatusRequest,
            // SAFETY: null is rejected above; the FFI ABI requires `metadata` to be
            // aligned, initialized, and immutable for this call's lifetime.
            metadata: metadata_from_c(unsafe { &*metadata }),
            body: if body_length == 0 {
                &[][..]
            } else {
                // SAFETY: caller provides a valid buffer of `body_length`.
                unsafe { std::slice::from_raw_parts(body, body_length) }
            },
        };
        let Some(_msg) = decode_engine_status_request(&frame) else {
            return 0;
        };
        // SAFETY: `strings_needed` is writable (checked above).
        unsafe { *strings_needed = 0 };
        1
    });
    result.unwrap_or(0)
}

/// # Safety
/// `metadata`, `out`, `strings_needed` must be writable/valid pointers;
/// `body`/`body_length` must describe a readable buffer; `strings`/
/// `strings_capacity` must describe a writable buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_decode_status_area_request(
    metadata: *const FcitxMetadataC,
    body: *const u8,
    body_length: usize,
    out: *mut FcitxStatusAreaRequestC,
    strings: *mut u8,
    strings_capacity: usize,
    strings_needed: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if metadata.is_null()
            || out.is_null()
            || strings_needed.is_null()
            || (body.is_null() && body_length != 0)
            || (strings.is_null() && strings_capacity != 0)
        {
            return 0;
        }
        let frame = FrameView {
            message_type: MessageType::StatusAreaRequest,
            // SAFETY: null is rejected above; the FFI ABI requires `metadata` to be
            // aligned, initialized, and immutable for this call's lifetime.
            metadata: metadata_from_c(unsafe { &*metadata }),
            body: if body_length == 0 {
                &[][..]
            } else {
                // SAFETY: caller provides a valid buffer of `body_length`.
                unsafe { std::slice::from_raw_parts(body, body_length) }
            },
        };
        let Some(msg) = decode_status_area_request(&frame) else {
            return 0;
        };
        // SAFETY: `out` and `strings_needed` are writable (checked above).
        unsafe {
            *out = FcitxStatusAreaRequestC {
                metadata: metadata_to_c(&msg.metadata),
                activate: msg.activate,
            };
            *strings_needed = 0;
        }
        1
    });
    result.unwrap_or(0)
}

/// # Safety
/// `metadata`, `out`, `strings_needed` must be writable/valid pointers;
/// `body`/`body_length` must describe a readable buffer; `strings`/
/// `strings_capacity` must describe a writable buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_decode_input_method_action_request(
    metadata: *const FcitxMetadataC,
    body: *const u8,
    body_length: usize,
    out: *mut FcitxInputMethodActionRequestC,
    strings: *mut u8,
    strings_capacity: usize,
    strings_needed: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if metadata.is_null()
            || out.is_null()
            || strings_needed.is_null()
            || (body.is_null() && body_length != 0)
            || (strings.is_null() && strings_capacity != 0)
        {
            return 0;
        }
        let frame = FrameView {
            message_type: MessageType::InputMethodActionRequest,
            // SAFETY: null is rejected above; the FFI ABI requires `metadata` to be
            // aligned, initialized, and immutable for this call's lifetime.
            metadata: metadata_from_c(unsafe { &*metadata }),
            body: if body_length == 0 {
                &[][..]
            } else {
                // SAFETY: caller provides a valid buffer of `body_length`.
                unsafe { std::slice::from_raw_parts(body, body_length) }
            },
        };
        let Some(msg) = decode_input_method_action_request(&frame) else {
            return 0;
        };
        // SAFETY: `out` and `strings_needed` are writable (checked above).
        unsafe {
            *out = FcitxInputMethodActionRequestC {
                metadata: metadata_to_c(&msg.metadata),
                action: msg.action as u32,
            };
            *strings_needed = 0;
        }
        1
    });
    result.unwrap_or(0)
}

/// # Safety
/// `metadata`, `out`, `strings_needed` must be writable/valid pointers;
/// `body`/`body_length` must describe a readable buffer; `strings`/
/// `strings_capacity` must describe a writable buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_decode_config_request(
    metadata: *const FcitxMetadataC,
    body: *const u8,
    body_length: usize,
    out: *mut FcitxConfigRequestC,
    strings: *mut u8,
    strings_capacity: usize,
    strings_needed: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if metadata.is_null()
            || out.is_null()
            || strings_needed.is_null()
            || (body.is_null() && body_length != 0)
            || (strings.is_null() && strings_capacity != 0)
        {
            return 0;
        }
        let frame = FrameView {
            message_type: MessageType::ConfigRequest,
            // SAFETY: null is rejected above; the FFI ABI requires `metadata` to be
            // aligned, initialized, and immutable for this call's lifetime.
            metadata: metadata_from_c(unsafe { &*metadata }),
            body: if body_length == 0 {
                &[][..]
            } else {
                // SAFETY: caller provides a valid buffer of `body_length`.
                unsafe { std::slice::from_raw_parts(body, body_length) }
            },
        };
        let Some(msg) = decode_config_request(&frame) else {
            return 0;
        };
        let needed = msg.uri.len() + msg.value.len();
        if needed > strings_capacity {
            // SAFETY: `strings_needed` is writable (checked above).
            unsafe { *strings_needed = needed };
            return 0;
        }
        // SAFETY: `strings` is writable for `strings_capacity` bytes.
        let mut arena = ArenaWriter::new(strings, strings_capacity);
        // SAFETY: `out` is writable (checked above).
        let o = unsafe { &mut *out };
        o.metadata = metadata_to_c(&msg.metadata);
        o.operation = msg.operation as u32;
        // SAFETY: arena capacity pre-verified.
        o.uri = unsafe { arena.write(&msg.uri) };
        // SAFETY: arena capacity pre-verified.
        o.value = unsafe { arena.write(&msg.value) };
        // SAFETY: `strings_needed` is writable (checked above).
        unsafe { *strings_needed = needed };
        1
    });
    result.unwrap_or(0)
}

/// # Safety
/// `metadata`, `out`, `strings_needed` must be writable/valid pointers;
/// `body`/`body_length` must describe a readable buffer; `strings`/
/// `strings_capacity` must describe a writable buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_decode_engine_status_response(
    metadata: *const FcitxMetadataC,
    body: *const u8,
    body_length: usize,
    out: *mut FcitxEngineStatusResponseC,
    strings: *mut u8,
    strings_capacity: usize,
    strings_needed: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if metadata.is_null()
            || out.is_null()
            || strings_needed.is_null()
            || (body.is_null() && body_length != 0)
            || (strings.is_null() && strings_capacity != 0)
        {
            return 0;
        }
        let frame = FrameView {
            message_type: MessageType::EngineStatusResponse,
            // SAFETY: null is rejected above; the FFI ABI requires `metadata` to be
            // aligned, initialized, and immutable for this call's lifetime.
            metadata: metadata_from_c(unsafe { &*metadata }),
            body: if body_length == 0 {
                &[][..]
            } else {
                // SAFETY: caller provides a valid buffer of `body_length`.
                unsafe { std::slice::from_raw_parts(body, body_length) }
            },
        };
        let Some(msg) = decode_engine_status_response(&frame) else {
            return 0;
        };
        let needed = msg.current_input_method_id.len()
            + msg.current_input_method_name.len()
            + msg.current_input_method_native_name.len()
            + msg.current_input_method_short_label.len();
        if needed > strings_capacity {
            // SAFETY: `strings_needed` is writable (checked above).
            unsafe { *strings_needed = needed };
            return 0;
        }
        // SAFETY: `strings` is writable for `strings_capacity` bytes.
        let mut arena = ArenaWriter::new(strings, strings_capacity);
        // SAFETY: `out` is writable (checked above).
        let o = unsafe { &mut *out };
        o.status = msg.status as u32;
        // SAFETY: arena capacity pre-verified.
        o.current_input_method_id = unsafe { arena.write(&msg.current_input_method_id) };
        // SAFETY: arena capacity pre-verified.
        o.current_input_method_name = unsafe { arena.write(&msg.current_input_method_name) };
        // SAFETY: arena capacity pre-verified.
        o.current_input_method_native_name =
            unsafe { arena.write(&msg.current_input_method_native_name) };
        // SAFETY: arena capacity pre-verified.
        o.current_input_method_short_label =
            unsafe { arena.write(&msg.current_input_method_short_label) };
        // SAFETY: `strings_needed` is writable (checked above).
        unsafe { *strings_needed = needed };
        1
    });
    result.unwrap_or(0)
}

/// # Safety
/// `metadata`, `out`, `strings_needed` must be writable/valid pointers;
/// `body`/`body_length` must describe a readable buffer; `strings`/
/// `strings_capacity` must describe a writable buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_decode_launcher_request(
    metadata: *const FcitxMetadataC,
    body: *const u8,
    body_length: usize,
    out: *mut FcitxLauncherRequestC,
    strings: *mut u8,
    strings_capacity: usize,
    strings_needed: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if metadata.is_null()
            || out.is_null()
            || strings_needed.is_null()
            || (body.is_null() && body_length != 0)
            || (strings.is_null() && strings_capacity != 0)
        {
            return 0;
        }
        let frame = FrameView {
            message_type: MessageType::LauncherRequest,
            // SAFETY: null is rejected above; the FFI ABI requires `metadata` to be
            // aligned, initialized, and immutable for this call's lifetime.
            metadata: metadata_from_c(unsafe { &*metadata }),
            body: if body_length == 0 {
                &[][..]
            } else {
                // SAFETY: caller provides a valid buffer of `body_length`.
                unsafe { std::slice::from_raw_parts(body, body_length) }
            },
        };
        let Some(msg) = decode_launcher_request(&frame) else {
            return 0;
        };
        // SAFETY: `out` is writable (checked above).
        let o = unsafe { &mut *out };
        o.command = msg.command as u32;
        // SAFETY: `strings_needed` is writable (checked above).
        unsafe { *strings_needed = 0 };
        1
    });
    result.unwrap_or(0)
}

/// # Safety
/// `metadata`, `out`, `strings_needed` must be writable/valid pointers;
/// `body`/`body_length` must describe a readable buffer; `strings`/
/// `strings_capacity` must describe a writable buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_decode_launcher_response(
    metadata: *const FcitxMetadataC,
    body: *const u8,
    body_length: usize,
    out: *mut FcitxLauncherResponseC,
    strings: *mut u8,
    strings_capacity: usize,
    strings_needed: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if metadata.is_null()
            || out.is_null()
            || strings_needed.is_null()
            || (body.is_null() && body_length != 0)
            || (strings.is_null() && strings_capacity != 0)
        {
            return 0;
        }
        let frame = FrameView {
            message_type: MessageType::LauncherResponse,
            // SAFETY: null is rejected above; the FFI ABI requires `metadata` to be
            // aligned, initialized, and immutable for this call's lifetime.
            metadata: metadata_from_c(unsafe { &*metadata }),
            body: if body_length == 0 {
                &[][..]
            } else {
                // SAFETY: caller provides a valid buffer of `body_length`.
                unsafe { std::slice::from_raw_parts(body, body_length) }
            },
        };
        let Some(msg) = decode_launcher_response(&frame) else {
            return 0;
        };
        let needed = msg.current_input_method_id.len()
            + msg.current_input_method_name.len()
            + msg.current_input_method_native_name.len()
            + msg.current_input_method_short_label.len();
        if needed > strings_capacity {
            // SAFETY: `strings_needed` is writable (checked above).
            unsafe { *strings_needed = needed };
            return 0;
        }
        // SAFETY: `strings` is writable for `strings_capacity` bytes.
        let mut arena = ArenaWriter::new(strings, strings_capacity);
        // SAFETY: `out` is writable (checked above).
        let o = unsafe { &mut *out };
        o.status = msg.status as u32;
        o.launcher_state = msg.launcher_state;
        o.engine_state = msg.engine_state;
        o.start_disposition = msg.start_disposition;
        o.safe_mode = msg.safe_mode as u8;
        o.retry_after_milliseconds = msg.retry_after_milliseconds;
        // SAFETY: arena capacity pre-verified.
        o.current_input_method_id = unsafe { arena.write(&msg.current_input_method_id) };
        // SAFETY: arena capacity pre-verified.
        o.current_input_method_name = unsafe { arena.write(&msg.current_input_method_name) };
        // SAFETY: arena capacity pre-verified.
        o.current_input_method_native_name =
            unsafe { arena.write(&msg.current_input_method_native_name) };
        // SAFETY: arena capacity pre-verified.
        o.current_input_method_short_label =
            unsafe { arena.write(&msg.current_input_method_short_label) };
        // SAFETY: `strings_needed` is writable (checked above).
        unsafe { *strings_needed = needed };
        1
    });
    result.unwrap_or(0)
}
