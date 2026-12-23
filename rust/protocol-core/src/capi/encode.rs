#![deny(unsafe_op_in_unsafe_fn)]

//! Encodes C messages into frames.

use super::*;

/// # Safety
/// `message` must point at a valid structure; `out`/`out_capacity` must
/// describe a writable buffer; `out_length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_encode_hello_request(
    message: *const FcitxHelloRequestC,
    out: *mut u8,
    out_capacity: usize,
    out_length: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if message.is_null() || out_length.is_null() || (out.is_null() && out_capacity != 0) {
            return 0;
        }
        // SAFETY: `message` points at a valid structure.
        let m = unsafe { &*message };
        let rust = HelloRequest {
            metadata: metadata_from_c(&m.metadata),
            client_architecture_bits: m.client_architecture_bits,
            client_process_id: m.client_process_id,
            notification_event: m.notification_event,
        };
        let Some(bytes) = encode_hello_request(&rust) else {
            return 0;
        };
        // SAFETY: pointer contracts checked above.
        unsafe { write_out(out, out_capacity, out_length, &bytes) }
    });
    result.unwrap_or(0)
}

/// # Safety
/// `message` must point at a valid structure; `out`/`out_capacity` must
/// describe a writable buffer; `out_length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_encode_hello_response(
    message: *const FcitxHelloResponseC,
    out: *mut u8,
    out_capacity: usize,
    out_length: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if message.is_null() || out_length.is_null() || (out.is_null() && out_capacity != 0) {
            return 0;
        }
        // SAFETY: `message` points at a valid structure.
        let m = unsafe { &*message };
        let Some(status) = status_from_c(m.status) else {
            return 0;
        };
        let rust = HelloResponse {
            metadata: metadata_from_c(&m.metadata),
            status,
            server_architecture_bits: m.server_architecture_bits,
        };
        let Some(bytes) = encode_hello_response(&rust) else {
            return 0;
        };
        // SAFETY: pointer contracts checked above.
        unsafe { write_out(out, out_capacity, out_length, &bytes) }
    });
    result.unwrap_or(0)
}

/// # Safety
/// `message` must point at a valid structure; `out`/`out_capacity` must
/// describe a writable buffer; `out_length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_encode_key_request(
    message: *const FcitxKeyRequestC,
    out: *mut u8,
    out_capacity: usize,
    out_length: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if message.is_null() || out_length.is_null() || (out.is_null() && out_capacity != 0) {
            return 0;
        }
        // SAFETY: `message` points at a valid structure.
        let m = unsafe { &*message };
        let rust = KeyRequest {
            metadata: metadata_from_c(&m.metadata),
            virtual_key: m.virtual_key,
            key_flags: m.key_flags,
            scan_code: m.scan_code,
            extended_key: m.extended_key != 0,
            popup_allowed: m.popup_allowed != 0,
            keyboard_layout: m.keyboard_layout,
            logical_text_utf8: bytes_from_c(&m.logical_text),
            input_method_utf8: bytes_from_c(&m.input_method),
            surrounding_text_valid: m.surrounding_text_valid != 0,
            surrounding_text_utf8: bytes_from_c(&m.surrounding_text),
            surrounding_cursor: m.surrounding_cursor,
            surrounding_anchor: m.surrounding_anchor,
            caret: caret_from_c(&m.caret),
        };
        let Some(bytes) = encode_key_request(&rust) else {
            return 0;
        };
        // SAFETY: pointer contracts checked above.
        unsafe { write_out(out, out_capacity, out_length, &bytes) }
    });
    result.unwrap_or(0)
}

/// # Safety
/// `message` must point at a valid structure; `out`/`out_capacity` must
/// describe a writable buffer; `out_length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_encode_key_response(
    message: *const FcitxKeyResponseC,
    out: *mut u8,
    out_capacity: usize,
    out_length: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if message.is_null() || out_length.is_null() || (out.is_null() && out_capacity != 0) {
            return 0;
        }
        // SAFETY: `message` points at a valid structure.
        let m = unsafe { &*message };
        let Some(status) = status_from_c(m.status) else {
            return 0;
        };
        let mut candidates = Vec::with_capacity(m.candidate_count);
        if !m.candidates.is_null() && m.candidate_count != 0 {
            // SAFETY: `candidates` points at `candidate_count` valid records.
            let records = unsafe { std::slice::from_raw_parts(m.candidates, m.candidate_count) };
            for record in records {
                candidates.push(CandidateRecord {
                    id: record.id,
                    label_utf8: bytes_from_c(&record.label),
                    text_utf8: bytes_from_c(&record.text),
                    comment_utf8: bytes_from_c(&record.comment),
                });
            }
        }
        let rust = KeyResponse {
            metadata: metadata_from_c(&m.metadata),
            status,
            handled: m.handled != 0,
            commit_utf8: bytes_from_c(&m.commit),
            preedit_utf8: bytes_from_c(&m.preedit),
            preedit_caret_utf8: m.preedit_caret_utf8,
            candidates,
            selected_candidate: m.selected_candidate,
            candidate_page: m.candidate_page,
            candidate_total: m.candidate_total,
            candidate_visibility: m.candidate_visibility,
            candidate_page_size: m.candidate_page_size,
            candidate_bulk: m.candidate_bulk != 0,
            candidate_end: m.candidate_end != 0,
            delete_surrounding_text: m.delete_surrounding_text != 0,
            delete_surrounding_offset: m.delete_surrounding_offset,
            delete_surrounding_size: m.delete_surrounding_size,
            forward_key: m.forward_key != 0,
            forward_key_sym: m.forward_key_sym,
            forward_key_states: m.forward_key_states,
            forward_key_code: m.forward_key_code,
            forward_key_release: m.forward_key_release != 0,
            caret: caret_from_c(&m.caret),
            popup_allowed: m.popup_allowed != 0,
            content_locale_utf8: bytes_from_c(&m.content_locale),
        };
        let Some(bytes) = encode_key_response(&rust) else {
            return 0;
        };
        // SAFETY: pointer contracts checked above.
        unsafe { write_out(out, out_capacity, out_length, &bytes) }
    });
    result.unwrap_or(0)
}

/// # Safety
/// `message` must point at a valid structure; `out`/`out_capacity` must
/// describe a writable buffer; `out_length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_encode_candidate_select_request(
    message: *const FcitxCandidateSelectRequestC,
    out: *mut u8,
    out_capacity: usize,
    out_length: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if message.is_null() || out_length.is_null() || (out.is_null() && out_capacity != 0) {
            return 0;
        }
        // SAFETY: `message` points at a valid structure.
        let m = unsafe { &*message };
        let rust = CandidateSelectRequest {
            metadata: metadata_from_c(&m.metadata),
            target_process_id: m.target_process_id,
            candidate_id: m.candidate_id,
        };
        let Some(bytes) = encode_candidate_select_request(&rust) else {
            return 0;
        };
        // SAFETY: pointer contracts checked above.
        unsafe { write_out(out, out_capacity, out_length, &bytes) }
    });
    result.unwrap_or(0)
}

/// # Safety
/// `message` must point at a valid structure; `out`/`out_capacity` must
/// describe a writable buffer; `out_length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_encode_candidate_select_response(
    message: *const FcitxCandidateSelectResponseC,
    out: *mut u8,
    out_capacity: usize,
    out_length: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if message.is_null() || out_length.is_null() || (out.is_null() && out_capacity != 0) {
            return 0;
        }
        // SAFETY: `message` points at a valid structure.
        let m = unsafe { &*message };
        let Some(status) = status_from_c(m.status) else {
            return 0;
        };
        let rust = CandidateSelectResponse {
            metadata: metadata_from_c(&m.metadata),
            status,
        };
        let Some(bytes) = encode_candidate_select_response(&rust) else {
            return 0;
        };
        // SAFETY: pointer contracts checked above.
        unsafe { write_out(out, out_capacity, out_length, &bytes) }
    });
    result.unwrap_or(0)
}

/// # Safety
/// `message` must point at a valid structure; `out`/`out_capacity` must
/// describe a writable buffer; `out_length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_encode_state_request(
    message: *const FcitxStateRequestC,
    out: *mut u8,
    out_capacity: usize,
    out_length: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if message.is_null() || out_length.is_null() || (out.is_null() && out_capacity != 0) {
            return 0;
        }
        // SAFETY: `message` points at a valid structure.
        let m = unsafe { &*message };
        let rust = StateRequest {
            metadata: metadata_from_c(&m.metadata),
        };
        let Some(bytes) = encode_state_request(&rust) else {
            return 0;
        };
        // SAFETY: pointer contracts checked above.
        unsafe { write_out(out, out_capacity, out_length, &bytes) }
    });
    result.unwrap_or(0)
}

/// # Safety
/// `message` must point at a valid structure; `out`/`out_capacity` must
/// describe a writable buffer; `out_length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_encode_engine_status_request(
    message: *const FcitxEngineStatusRequestC,
    out: *mut u8,
    out_capacity: usize,
    out_length: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if message.is_null() || out_length.is_null() || (out.is_null() && out_capacity != 0) {
            return 0;
        }
        // SAFETY: `message` points at a valid structure.
        let m = unsafe { &*message };
        let rust = EngineStatusRequest {
            metadata: metadata_from_c(&m.metadata),
        };
        let Some(bytes) = encode_engine_status_request(&rust) else {
            return 0;
        };
        // SAFETY: pointer contracts checked above.
        unsafe { write_out(out, out_capacity, out_length, &bytes) }
    });
    result.unwrap_or(0)
}

/// # Safety
/// `message` must point at a valid structure; `out`/`out_capacity` must
/// describe a writable buffer; `out_length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_encode_engine_status_response(
    message: *const FcitxEngineStatusResponseC,
    out: *mut u8,
    out_capacity: usize,
    out_length: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if message.is_null() || out_length.is_null() || (out.is_null() && out_capacity != 0) {
            return 0;
        }
        // SAFETY: `message` points at a valid structure.
        let m = unsafe { &*message };
        let Some(status) = status_from_c(m.status) else {
            return 0;
        };
        let rust = EngineStatusResponse {
            metadata: metadata_from_c(&m.metadata),
            status,
            current_input_method_id: bytes_from_c(&m.current_input_method_id),
            current_input_method_name: bytes_from_c(&m.current_input_method_name),
            current_input_method_native_name: bytes_from_c(&m.current_input_method_native_name),
            current_input_method_short_label: bytes_from_c(&m.current_input_method_short_label),
        };
        let Some(bytes) = encode_engine_status_response(&rust) else {
            return 0;
        };
        // SAFETY: pointer contracts checked above.
        unsafe { write_out(out, out_capacity, out_length, &bytes) }
    });
    result.unwrap_or(0)
}

/// # Safety
/// `message` must point at a valid structure whose byte views are readable;
/// `out`/`out_capacity` must describe a writable buffer; `out_length` must be
/// writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_encode_config_response(
    message: *const FcitxConfigResponseC,
    out: *mut u8,
    out_capacity: usize,
    out_length: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if message.is_null() || out_length.is_null() || (out.is_null() && out_capacity != 0) {
            return 0;
        }
        // SAFETY: `message` points at a valid structure.
        let m = unsafe { &*message };
        let Some(status) = status_from_c(m.status) else {
            return 0;
        };
        let rust = ConfigResponse {
            metadata: metadata_from_c(&m.metadata),
            status,
            payload: bytes_from_c(&m.payload),
        };
        let Some(bytes) = encode_config_response(&rust) else {
            return 0;
        };
        // SAFETY: pointer contracts checked above.
        unsafe { write_out(out, out_capacity, out_length, &bytes) }
    });
    result.unwrap_or(0)
}

/// # Safety
/// `message` must point at a valid structure; `out`/`out_capacity` must
/// describe a writable buffer; `out_length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_encode_launcher_request(
    message: *const FcitxLauncherRequestC,
    out: *mut u8,
    out_capacity: usize,
    out_length: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if message.is_null() || out_length.is_null() || (out.is_null() && out_capacity != 0) {
            return 0;
        }
        // SAFETY: `message` points at a valid structure.
        let m = unsafe { &*message };
        let Some(command) = launcher_command_from_c(m.command) else {
            return 0;
        };
        let rust = LauncherRequest {
            metadata: metadata_from_c(&m.metadata),
            command,
        };
        let Some(bytes) = encode_launcher_request(&rust) else {
            return 0;
        };
        // SAFETY: pointer contracts checked above.
        unsafe { write_out(out, out_capacity, out_length, &bytes) }
    });
    result.unwrap_or(0)
}

/// # Safety
/// `message` must point at a valid structure; `out`/`out_capacity` must
/// describe a writable buffer; `out_length` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_encode_launcher_response(
    message: *const FcitxLauncherResponseC,
    out: *mut u8,
    out_capacity: usize,
    out_length: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if message.is_null() || out_length.is_null() || (out.is_null() && out_capacity != 0) {
            return 0;
        }
        // SAFETY: `message` points at a valid structure.
        let m = unsafe { &*message };
        let Some(status) = status_from_c(m.status) else {
            return 0;
        };
        let rust = LauncherResponse {
            metadata: metadata_from_c(&m.metadata),
            status,
            launcher_state: m.launcher_state,
            engine_state: m.engine_state,
            start_disposition: m.start_disposition,
            safe_mode: m.safe_mode != 0,
            retry_after_milliseconds: m.retry_after_milliseconds,
            current_input_method_id: bytes_from_c(&m.current_input_method_id),
            current_input_method_name: bytes_from_c(&m.current_input_method_name),
            current_input_method_native_name: bytes_from_c(&m.current_input_method_native_name),
            current_input_method_short_label: bytes_from_c(&m.current_input_method_short_label),
        };
        let Some(bytes) = encode_launcher_response(&rust) else {
            return 0;
        };
        // SAFETY: pointer contracts checked above.
        unsafe { write_out(out, out_capacity, out_length, &bytes) }
    });
    result.unwrap_or(0)
}

/// # Safety
/// `message` must point at a valid structure whose byte views are readable;
/// `out`/`out_capacity` must describe a writable buffer; `out_length` must be
/// writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_encode_status_area_response(
    message: *const FcitxStatusAreaResponseC,
    out: *mut u8,
    out_capacity: usize,
    out_length: *mut usize,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if message.is_null() || out_length.is_null() || (out.is_null() && out_capacity != 0) {
            return 0;
        }
        // SAFETY: `message` points at a valid structure.
        let m = unsafe { &*message };
        let Some(status) = status_from_c(m.status) else {
            return 0;
        };
        let rust = StatusAreaResponse {
            metadata: metadata_from_c(&m.metadata),
            status,
            payload: bytes_from_c(&m.payload),
        };
        let Some(bytes) = encode_status_area_response(&rust) else {
            return 0;
        };
        // SAFETY: pointer contracts checked above.
        unsafe { write_out(out, out_capacity, out_length, &bytes) }
    });
    result.unwrap_or(0)
}
