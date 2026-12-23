#![deny(unsafe_op_in_unsafe_fn)]

//! Narrow C ABI for the E1 cutover.
//!
//! Consumers (the engine adapter, IPC clients, and the Candidate UI) marshal
//! their data into the flat `Fcitx*C` structures below and call these
//! functions; all validation and byte layout authority lives in Rust. The C++
//! `protocol.h`/`protocol.cpp` DTO bridge has been deleted.
//!
//! ABI conventions:
//!
//! * Encode: `fcitx5_protocol_core_encode_<type>(message, out, out_capacity,
//!   out_length)`. Returns 1 on success (writes `*out_length` = encoded
//!   length). Returns 0 on rejection without touching `*out_length`, or on
//!   insufficient space after writing `*out_length` = required length.
//! * Decode: `fcitx5_protocol_core_decode_<type>(metadata, body, body_length,
//!   out, strings, strings_capacity, strings_needed, [candidates,
//!   candidates_capacity, candidates_needed])`. Returns 1 on success; string
//!   bytes are appended into the caller-provided `strings` arena and each
//!   `out` string field points into it (`*strings_needed` = bytes used).
//!   Returns 0 on rejection (needed counters untouched), or on insufficient
//!   space after writing the required sizes.
//!
//! Every exported function contains panics; a panic surfaces as return 0.

use crate::{
    decode_candidate_select_request, decode_candidate_select_response, decode_config_request,
    decode_engine_status_request, decode_engine_status_response, decode_header,
    decode_hello_request, decode_hello_response, decode_input_method_action_request,
    decode_key_request, decode_key_response, decode_launcher_request, decode_launcher_response,
    decode_state_request, decode_status_area_request, encode_candidate_select_request,
    encode_candidate_select_response, encode_config_response, encode_engine_status_request,
    encode_engine_status_response, encode_hello_request, encode_hello_response, encode_key_request,
    encode_key_response, encode_launcher_request, encode_launcher_response, encode_state_request,
    encode_status_area_response, CandidateRecord, CandidateSelectRequest, CandidateSelectResponse,
    CaretRect, ConfigResponse, EngineStatusRequest, EngineStatusResponse, FrameView, HelloRequest,
    HelloResponse, KeyRequest, KeyResponse, LauncherCommand, LauncherRequest, LauncherResponse,
    MessageType, Metadata, StateRequest, Status, StatusAreaResponse,
};
use std::panic;

// ---------------------------------------------------------------------------
// Flat C structures (field order mirrors `protocol/protocol.h`)
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxMetadataC {
    pub request_id: u64,
    pub response_to: u64,
    pub engine_epoch: u64,
    pub session_id: u32,
    pub context_id: u64,
    pub composition_id: u64,
    pub revision: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxCaretRectC {
    pub valid: u8,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub dpi: u32,
}

/// Byte span used for every string field: encode inputs point at C++ string
/// storage, decode outputs point into the caller-provided strings arena.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxBytesC {
    pub data: *const u8,
    pub len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxHelloRequestC {
    pub metadata: FcitxMetadataC,
    pub client_architecture_bits: u32,
    pub client_process_id: u32,
    pub notification_event: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxHelloResponseC {
    pub metadata: FcitxMetadataC,
    pub status: u32,
    pub server_architecture_bits: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxKeyRequestC {
    pub metadata: FcitxMetadataC,
    pub virtual_key: u32,
    pub key_flags: u32,
    pub scan_code: u32,
    pub extended_key: u8,
    pub popup_allowed: u8,
    pub keyboard_layout: u64,
    pub logical_text: FcitxBytesC,
    pub input_method: FcitxBytesC,
    pub surrounding_text_valid: u8,
    pub surrounding_text: FcitxBytesC,
    pub surrounding_cursor: u32,
    pub surrounding_anchor: u32,
    pub caret: FcitxCaretRectC,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxCandidateRecordC {
    pub id: u64,
    pub label: FcitxBytesC,
    pub text: FcitxBytesC,
    pub comment: FcitxBytesC,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxKeyResponseC {
    pub metadata: FcitxMetadataC,
    pub status: u32,
    pub handled: u8,
    pub commit: FcitxBytesC,
    pub preedit: FcitxBytesC,
    pub preedit_caret_utf8: u32,
    pub selected_candidate: u32,
    pub candidate_page: u32,
    pub candidate_total: u32,
    pub candidate_visibility: u8,
    pub candidate_page_size: u32,
    pub candidate_bulk: u8,
    pub candidate_end: u8,
    pub delete_surrounding_text: u8,
    pub delete_surrounding_offset: i32,
    pub delete_surrounding_size: u32,
    pub forward_key: u8,
    pub forward_key_sym: u32,
    pub forward_key_states: u32,
    pub forward_key_code: i32,
    pub forward_key_release: u8,
    pub caret: FcitxCaretRectC,
    pub popup_allowed: u8,
    pub content_locale: FcitxBytesC,
    pub candidates: *const FcitxCandidateRecordC,
    pub candidate_count: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxCandidateSelectRequestC {
    pub metadata: FcitxMetadataC,
    pub target_process_id: u32,
    pub candidate_id: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxCandidateSelectResponseC {
    pub metadata: FcitxMetadataC,
    pub status: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxStateRequestC {
    pub metadata: FcitxMetadataC,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxEngineStatusRequestC {
    pub metadata: FcitxMetadataC,
}

/// `action`: 0 = query, 1 = toggle between keyboard and default input method.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxInputMethodActionRequestC {
    pub metadata: FcitxMetadataC,
    pub action: u32,
}

/// `activate`: 0 = only report; otherwise the Fcitx action id to trigger.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxStatusAreaRequestC {
    pub metadata: FcitxMetadataC,
    pub activate: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxStatusAreaResponseC {
    pub metadata: FcitxMetadataC,
    pub status: u32,
    pub payload: FcitxBytesC,
}

/// `operation`: 0 = get, 1 = set. `value` is empty for a get.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxConfigRequestC {
    pub metadata: FcitxMetadataC,
    pub operation: u32,
    pub uri: FcitxBytesC,
    pub value: FcitxBytesC,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxConfigResponseC {
    pub metadata: FcitxMetadataC,
    pub status: u32,
    pub payload: FcitxBytesC,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxEngineStatusResponseC {
    pub metadata: FcitxMetadataC,
    pub status: u32,
    pub current_input_method_id: FcitxBytesC,
    pub current_input_method_name: FcitxBytesC,
    pub current_input_method_native_name: FcitxBytesC,
    pub current_input_method_short_label: FcitxBytesC,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxLauncherRequestC {
    pub metadata: FcitxMetadataC,
    pub command: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxLauncherResponseC {
    pub metadata: FcitxMetadataC,
    pub status: u32,
    pub launcher_state: u32,
    pub engine_state: u32,
    pub start_disposition: u32,
    pub safe_mode: u8,
    pub retry_after_milliseconds: u64,
    pub current_input_method_id: FcitxBytesC,
    pub current_input_method_name: FcitxBytesC,
    pub current_input_method_native_name: FcitxBytesC,
    pub current_input_method_short_label: FcitxBytesC,
}

// ---------------------------------------------------------------------------
// Marshalling helpers
// ---------------------------------------------------------------------------

fn bytes_from_c(bytes: &FcitxBytesC) -> Vec<u8> {
    if bytes.len == 0 || bytes.data.is_null() {
        return Vec::new();
    }
    // SAFETY: the FFI entry points require a valid buffer of `len` bytes when
    // `len` is non-zero; a null pointer with a non-zero length is treated as
    // empty defensively (never dereferenced).
    unsafe { std::slice::from_raw_parts(bytes.data, bytes.len) }.to_vec()
}

fn metadata_from_c(metadata: &FcitxMetadataC) -> Metadata {
    Metadata {
        request_id: metadata.request_id,
        response_to: metadata.response_to,
        engine_epoch: metadata.engine_epoch,
        session_id: metadata.session_id,
        context_id: metadata.context_id,
        composition_id: metadata.composition_id,
        revision: metadata.revision,
    }
}

fn metadata_to_c(metadata: &Metadata) -> FcitxMetadataC {
    FcitxMetadataC {
        request_id: metadata.request_id,
        response_to: metadata.response_to,
        engine_epoch: metadata.engine_epoch,
        session_id: metadata.session_id,
        context_id: metadata.context_id,
        composition_id: metadata.composition_id,
        revision: metadata.revision,
    }
}

fn caret_from_c(caret: &FcitxCaretRectC) -> CaretRect {
    CaretRect {
        valid: caret.valid != 0,
        left: caret.left,
        top: caret.top,
        right: caret.right,
        bottom: caret.bottom,
        dpi: caret.dpi,
    }
}

fn caret_to_c(caret: &CaretRect) -> FcitxCaretRectC {
    FcitxCaretRectC {
        valid: caret.valid as u8,
        left: caret.left,
        top: caret.top,
        right: caret.right,
        bottom: caret.bottom,
        dpi: caret.dpi,
    }
}

fn status_from_c(raw: u32) -> Option<Status> {
    match raw {
        0 => Some(Status::Ok),
        1 => Some(Status::Malformed),
        2 => Some(Status::VersionMismatch),
        3 => Some(Status::Unsupported),
        4 => Some(Status::StaleIdentity),
        5 => Some(Status::AccessDenied),
        _ => None,
    }
}

fn launcher_command_from_c(raw: u32) -> Option<LauncherCommand> {
    match raw {
        1 => Some(LauncherCommand::StartDemand),
        2 => Some(LauncherCommand::UserStop),
        3 => Some(LauncherCommand::Resume),
        4 => Some(LauncherCommand::BeginUpdate),
        5 => Some(LauncherCommand::EndUpdate),
        6 => Some(LauncherCommand::BeginUninstall),
        7 => Some(LauncherCommand::ResetSafeMode),
        8 => Some(LauncherCommand::Status),
        9 => Some(LauncherCommand::Shutdown),
        _ => None,
    }
}

/// Copies `bytes` into `out` (which is writable for `out_capacity` bytes) and
/// reports the required length through `out_length`. Returns 1 on success,
/// 0 when `out_length` was set to the required size (caller reallocates).
///
/// # Safety
/// `out`/`out_capacity` must describe a writable buffer (or `out` may be null
/// with capacity 0) and `out_length` must be writable.
unsafe fn write_out(out: *mut u8, out_capacity: usize, out_length: *mut usize, bytes: &[u8]) -> u8 {
    if bytes.len() > out_capacity {
        // SAFETY: `out_length` is writable (checked by every caller).
        unsafe { *out_length = bytes.len() };
        return 0;
    }
    if !bytes.is_empty() {
        // SAFETY: `out` is writable for `out_capacity` bytes and `bytes.len()`
        // <= out_capacity.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len()) };
    }
    // SAFETY: `out_length` is writable.
    unsafe { *out_length = bytes.len() };
    1
}

/// Appends string bytes into the caller-provided arena. The caller must have
/// pre-verified total capacity; this function asserts the invariant.
struct ArenaWriter {
    base: *mut u8,
    capacity: usize,
    offset: usize,
}

impl ArenaWriter {
    fn new(base: *mut u8, capacity: usize) -> Self {
        ArenaWriter {
            base,
            capacity,
            offset: 0,
        }
    }

    /// # Safety
    /// `base` must be writable for `capacity` bytes and the accumulated
    /// writes must stay within `capacity`.
    unsafe fn write(&mut self, bytes: &[u8]) -> FcitxBytesC {
        if bytes.is_empty() {
            return FcitxBytesC {
                data: std::ptr::null(),
                len: 0,
            };
        }
        assert!(
            self.offset + bytes.len() <= self.capacity,
            "protocol-core arena capacity overflow"
        );
        // SAFETY: total writes stay within the caller-provided buffer; base is
        // non-null because `bytes.len() > 0` implies capacity > offset >= 0.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.base.add(self.offset), bytes.len());
        }
        let result = FcitxBytesC {
            // SAFETY: offset + len stays within the buffer.
            data: unsafe { self.base.add(self.offset) },
            len: bytes.len(),
        };
        self.offset += bytes.len();
        result
    }
}

// ---------------------------------------------------------------------------
// Frame header
// ---------------------------------------------------------------------------

/// Decodes and validates a 64-byte FCW4 header. Mirrors C++ `decodeHeader`.
///
/// # Safety
/// `bytes`/`length` must describe a readable buffer (null with length 0 is
/// allowed); `out_type`, `out_body_size`, `out_metadata` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_protocol_core_decode_header(
    bytes: *const u8,
    length: usize,
    out_type: *mut u16,
    out_body_size: *mut u32,
    out_metadata: *mut FcitxMetadataC,
) -> u8 {
    let result = panic::catch_unwind(|| {
        if (bytes.is_null() && length != 0)
            || out_type.is_null()
            || out_body_size.is_null()
            || out_metadata.is_null()
        {
            return 0;
        }
        let slice = if length == 0 {
            &[][..]
        } else {
            // SAFETY: caller provides a valid buffer of `length` bytes.
            unsafe { std::slice::from_raw_parts(bytes, length) }
        };
        let Some((message_type, body_size, metadata)) = decode_header(slice) else {
            return 0;
        };
        // SAFETY: output pointers are writable (checked above).
        unsafe {
            *out_type = message_type as u16;
            *out_body_size = body_size;
            *out_metadata = metadata_to_c(&metadata);
        }
        1
    });
    result.unwrap_or(0)
}

#[cfg(test)]
#[path = "capi_tests.rs"]
mod capi_tests;

mod encode;
pub use encode::*;
mod decode;
pub use decode::*;
