//! C ABI for the Engine context/composition/revision ledger (E2).
//!
//! All functions return an `FcitxEngineCoreErrorC` code: `0` success,
//! `1` stale state, `2` invalid candidate id. `end_result` writes the
//! resulting composition id and revision through output pointers.
//!
//! Every entry point is contained behind a panic boundary that fails closed
//! (returns the stale error) instead of unwinding across the FFI edge.

#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::c_void;
use std::panic::{self, AssertUnwindSafe};

#[cfg(windows)]
use std::ffi::OsString;
#[cfg(windows)]
use std::os::windows::ffi::OsStringExt;
#[cfg(windows)]
use std::path::PathBuf;

use crate::{
    classify_input_method_switch, navigation, CaretRect, ContextKey, ContextLedger, ImSwitchAction,
    LedgerError,
};

#[cfg(windows)]
use crate::presentation_publisher::PresentationPublisher;

/// Matches `ClientContextKey` and the C `FcitxEngineContextKeyC`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxEngineContextKeyC {
    pub process_id: u32,
    pub connection_id: u64,
    pub context_id: u64,
}

pub const FCITX_ENGINE_CORE_OK: i32 = 0;
pub const FCITX_ENGINE_CORE_STALE: i32 = 1;
pub const FCITX_ENGINE_CORE_INVALID_CANDIDATE: i32 = 2;

fn error_code(error: LedgerError) -> i32 {
    match error {
        LedgerError::StaleState => FCITX_ENGINE_CORE_STALE,
        LedgerError::InvalidCandidate => FCITX_ENGINE_CORE_INVALID_CANDIDATE,
    }
}

fn from_c(key: *const FcitxEngineContextKeyC) -> Option<ContextKey> {
    if key.is_null() {
        return None;
    }
    // SAFETY: caller provides a valid (or null) key pointer.
    let key = unsafe { *key };
    Some(ContextKey::new(
        key.process_id,
        key.connection_id,
        key.context_id,
    ))
}

/// Creates an empty ledger. Returns an opaque handle the caller must free
/// with `fcitx5_engine_core_ledger_free`.
#[unsafe(no_mangle)]
pub extern "C" fn fcitx5_engine_core_ledger_new() -> *mut c_void {
    let result =
        panic::catch_unwind(|| Box::into_raw(Box::new(ContextLedger::new())) as *mut c_void);
    result.unwrap_or(std::ptr::null_mut())
}

/// Frees a ledger created by `fcitx5_engine_core_ledger_new`. Null is a no-op.
///
/// # Safety
/// `ledger` must be null or a pointer returned by `fcitx5_engine_core_ledger_new`
/// that has not been freed before.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is null or the unique allocation returned by `ledger_new`, not previously freed.
pub unsafe extern "C" fn fcitx5_engine_core_ledger_free(ledger: *mut c_void) {
    if ledger.is_null() {
        return;
    }
    let _ = panic::catch_unwind(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        unsafe {
            drop(Box::from_raw(ledger as *mut ContextLedger));
        }
    });
}

/// Creates the Rust-owned Engine presentation publisher.
///
/// `pipe_name` and `ui_executable` are borrowed UTF-16 buffers. The publisher
/// copies both values before returning. A null result means validation,
/// allocation, or thread creation failed.
///
/// # Safety
/// `pipe_name` and `ui_executable` must each be null or a readable UTF-16
/// buffer containing exactly the stated number of code units for the duration
/// of this call. A successful result is a live opaque handle owned by the
/// caller and must be passed exactly once to `destroy`; it must not be used
/// concurrently with `destroy`.
#[cfg(windows)]
#[unsafe(no_mangle)]
// SAFETY: non-null `pipe_name` addresses `pipe_name_len` initialized UTF-16 code units for this call.
pub unsafe extern "C" fn fcitx5_engine_core_presentation_publisher_create(
    pipe_name: *const u16,
    pipe_name_len: usize,
    ui_executable: *const u16,
    ui_executable_len: usize,
) -> *mut c_void {
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        if pipe_name.is_null()
            || pipe_name_len == 0
            || ui_executable.is_null()
            || ui_executable_len == 0
        {
            return std::ptr::null_mut();
        }
        // SAFETY: each buffer is validated and borrowed only for this call.
        let pipe =
            unsafe { OsString::from_wide(std::slice::from_raw_parts(pipe_name, pipe_name_len)) };
        // SAFETY: each buffer is validated and borrowed only for this call.
        let executable = unsafe {
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(
                ui_executable,
                ui_executable_len,
            )))
        };
        PresentationPublisher::new(pipe, executable)
            .map(|publisher| Box::into_raw(Box::new(publisher)) as *mut c_void)
            .unwrap_or(std::ptr::null_mut())
    }));
    result.unwrap_or(std::ptr::null_mut())
}

/// Publishes one encoded KeyResponse frame. Returns 1 when accepted and 0
/// when the frame is malformed, unsupported, or the handle is invalid.
///
/// # Safety
/// `publisher` must be a live opaque handle returned by `create` and not yet
/// destroyed. `frame` must be null or a readable encoded frame buffer of
/// exactly `frame_len` bytes for the duration of this call. `publish` may be
/// called from the C++ Engine's single publisher thread, but concurrent calls
/// with `destroy` are forbidden; this ABI does not promise publish/destroy
/// concurrency safety.
#[cfg(windows)]
#[unsafe(no_mangle)]
// SAFETY: `publisher` is a live publisher handle; non-null `frame` addresses `frame_len` readable bytes.
pub unsafe extern "C" fn fcitx5_engine_core_presentation_publisher_publish(
    publisher: *mut c_void,
    frame: *const u8,
    frame_len: usize,
) -> i32 {
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        if publisher.is_null() || frame.is_null() || frame_len == 0 {
            return 0;
        }
        // SAFETY: caller guarantees the live opaque handle and readable frame buffer.
        let publisher = unsafe { &*(publisher as *mut PresentationPublisher) };
        // SAFETY: caller guarantees `frame` points to `frame_len` readable bytes.
        let frame = unsafe { std::slice::from_raw_parts(frame, frame_len) };
        i32::from(publisher.publish_frame(frame))
    }));
    result.unwrap_or(0)
}

/// Destroys a publisher. Null is a no-op; destruction stops and joins its
/// worker before releasing the opaque allocation.
///
/// # Safety
/// `publisher` must be null or a live opaque handle returned by `create` that
/// has not previously been passed to `destroy`. Destruction has exclusive
/// ownership of the handle: no `publish` or second `destroy` call may run
/// concurrently with it or after it begins.
#[cfg(windows)]
#[unsafe(no_mangle)]
// SAFETY: `publisher` is null or the unique allocation returned by publisher creation and not yet destroyed.
pub unsafe extern "C" fn fcitx5_engine_core_presentation_publisher_destroy(publisher: *mut c_void) {
    if publisher.is_null() {
        return;
    }
    let _ = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees this is a live handle returned by create.
        unsafe { drop(Box::from_raw(publisher as *mut PresentationPublisher)) };
    }));
}

/// Drops all ledger state for a context key.
///
/// # Safety
/// `ledger` must be a valid live handle; `key` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is a live unique ledger handle and non-null `key` is aligned and initialized.
pub unsafe extern "C" fn fcitx5_engine_core_ledger_forget(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
) {
    let Some(key) = from_c(key) else {
        return;
    };
    if ledger.is_null() {
        return;
    }
    let _ = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &mut *(ledger as *mut ContextLedger) };
        ledger.forget(key);
    }));
}

/// Validates a key request against current ledger state (mirrors the C++
/// `processKey` stale check).
///
/// # Safety
/// `ledger` must be a valid live handle; `key` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is a live unique ledger handle and non-null `key` is aligned and initialized.
pub unsafe extern "C" fn fcitx5_engine_core_ledger_begin_key(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    revision: u64,
    composition_id: u64,
) -> i32 {
    let Some(key) = from_c(key) else {
        return FCITX_ENGINE_CORE_STALE;
    };
    if ledger.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &*(ledger as *const ContextLedger) };
        ledger.begin_key(key, revision, composition_id)
    }));
    match result {
        Ok(Ok(())) => FCITX_ENGINE_CORE_OK,
        Ok(Err(error)) => error_code(error),
        Err(_) => FCITX_ENGINE_CORE_STALE,
    }
}

/// Validates a candidate-selection request (mirrors the C++
/// `selectCandidate` stale check).
///
/// # Safety
/// `ledger` must be a valid live handle; `key` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is a live unique ledger handle and non-null `key` is aligned and initialized.
pub unsafe extern "C" fn fcitx5_engine_core_ledger_select_candidate(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    revision: u64,
    composition_id: u64,
    candidate_id: u64,
) -> i32 {
    let Some(key) = from_c(key) else {
        return FCITX_ENGINE_CORE_STALE;
    };
    if ledger.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &*(ledger as *const ContextLedger) };
        ledger.select_candidate(key, revision, composition_id, candidate_id)
    }));
    match result {
        Ok(Ok(())) => FCITX_ENGINE_CORE_OK,
        Ok(Err(error)) => error_code(error),
        Err(_) => FCITX_ENGINE_CORE_STALE,
    }
}

/// Applies the end-of-result composition lifecycle and revision bump.
/// Writes the new `(composition_id, revision)` through the output pointers.
///
/// # Safety
/// `ledger` must be a valid live handle; `key` must be valid or null;
/// `out_composition_id`/`out_revision` must be writable or null (a null
/// output pointer fails closed without writing).
#[unsafe(no_mangle)]
// SAFETY: `ledger` is live; non-null `key` is readable and output pointers are aligned, writable, and non-aliasing.
pub unsafe extern "C" fn fcitx5_engine_core_ledger_end_result(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    has_content: i32,
    out_composition_id: *mut u64,
    out_revision: *mut u64,
) -> i32 {
    let Some(key) = from_c(key) else {
        return FCITX_ENGINE_CORE_STALE;
    };
    if ledger.is_null() || out_composition_id.is_null() || out_revision.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &mut *(ledger as *mut ContextLedger) };
        ledger.end_result(key, has_content != 0)
    }));
    match result {
        Ok((composition, revision)) => {
            // SAFETY: output pointers checked above.
            unsafe {
                *out_composition_id = composition;
                *out_revision = revision;
            }
            FCITX_ENGINE_CORE_OK
        }
        Err(_) => FCITX_ENGINE_CORE_STALE,
    }
}

#[cfg(test)]
#[path = "capi_tests.rs"]
mod capi_tests;

// ---------------------------------------------------------------------------
// E4: engine-process session epoch
// ---------------------------------------------------------------------------

/// Generates the engine-process session epoch (100ns since 1601-01-01 UTC,
/// mirroring `GetSystemTimeAsFileTime`). Called once at engine startup.
#[unsafe(no_mangle)]
pub extern "C" fn fcitx5_engine_core_generate_engine_epoch() -> u64 {
    panic::catch_unwind(crate::generate_engine_epoch).unwrap_or(0)
}

/// Validates a frame's engine epoch against the process epoch. Returns 1 when
/// they match, 0 otherwise.
#[unsafe(no_mangle)]
pub extern "C" fn fcitx5_engine_core_validate_engine_epoch(
    frame_epoch: u64,
    process_epoch: u64,
) -> i32 {
    if crate::validate_engine_epoch(frame_epoch, process_epoch) {
        1
    } else {
        0
    }
}

/// Accepts a request frame when its id is strictly newer than the last
/// accepted id on the connection. Returns 1 when accepted, 0 when stale or
/// duplicate.
#[unsafe(no_mangle)]
pub extern "C" fn fcitx5_engine_core_accept_frame_sequence(
    request_id: u64,
    last_request_id: u64,
) -> i32 {
    if crate::accept_frame_sequence(request_id, last_request_id) {
        1
    } else {
        0
    }
}

/// Key-request dispatcher deadline in milliseconds (cold context revision 0
/// gets 7500 ms, possible switch hotkeys 2000 ms, other warm keys 250 ms).
#[unsafe(no_mangle)]
pub extern "C" fn fcitx5_engine_core_key_request_timeout_ms(
    revision: u64,
    virtual_key: u32,
    key_flags: u32,
) -> u32 {
    panic::catch_unwind(|| crate::key_request_timeout_ms(revision, virtual_key, key_flags))
        .unwrap_or(250)
}

// ---------------------------------------------------------------------------
// E4-3: per-connection session state
//
// The engine server's per-connection session (handshake completion and last
// accepted request id) is Rust-owned; `fcitx_engine_main.cpp`
// (`handleRequest`/`serve`) only creates the session per connection and
// applies it through the ABI below. Every entry point is contained behind a
// panic boundary that fails closed (returns 0) instead of unwinding across
// the FFI edge, and null sessions are rejected.
// ---------------------------------------------------------------------------

/// Creates a per-connection engine session. Returns an opaque handle the
/// caller must free with `fcitx5_engine_core_session_destroy`, or null when
/// allocation fails.
#[unsafe(no_mangle)]
pub extern "C" fn fcitx5_engine_core_session_create() -> *mut c_void {
    let result = panic::catch_unwind(|| {
        Box::into_raw(Box::new(crate::session::ConnectionSession::new())) as *mut c_void
    });
    result.unwrap_or(std::ptr::null_mut())
}

/// Frees a session created by `fcitx5_engine_core_session_create`. Null is a
/// no-op.
///
/// # Safety
/// `session` must be null or a pointer returned by
/// `fcitx5_engine_core_session_create` that has not been freed before.
#[unsafe(no_mangle)]
// SAFETY: `session` is null or the unique allocation returned by `session_create`, not previously destroyed.
pub unsafe extern "C" fn fcitx5_engine_core_session_destroy(session: *mut c_void) {
    if session.is_null() {
        return;
    }
    let _ = panic::catch_unwind(|| {
        // SAFETY: caller guarantees the handle came from `session_create`.
        unsafe {
            drop(Box::from_raw(
                session as *mut crate::session::ConnectionSession,
            ));
        }
    });
}

/// Hello handshake through the Rust session. Returns 1 when the hello is
/// accepted (the session becomes handshake-complete and the request id is
/// recorded), 0 on rejection (session already complete, stale request id,
/// session/process mismatch) or a null session.
///
/// # Safety
/// `session` must be a valid live handle or null.
#[unsafe(no_mangle)]
// SAFETY: `session` is a live unique session handle for the duration of this call.
pub unsafe extern "C" fn fcitx5_engine_core_session_begin_hello(
    session: *mut c_void,
    request_id: u64,
    frame_session_id: u64,
    client_session_id: u64,
    request_process_id: u32,
    client_process_id: u32,
) -> i32 {
    if session.is_null() {
        return 0;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `session_create`.
        let session = unsafe { &mut *(session as *mut crate::session::ConnectionSession) };
        session.begin_hello(
            request_id,
            frame_session_id,
            client_session_id,
            request_process_id,
            client_process_id,
        )
    }));
    match result {
        Ok(true) => 1,
        Ok(false) | Err(_) => 0,
    }
}

/// Accepts a non-hello frame through the Rust session. Returns 1 when the
/// frame passes the handshake-complete / epoch / session-id / ordering
/// checks, 0 otherwise (or a null session).
///
/// # Safety
/// `session` must be a valid live handle or null.
#[unsafe(no_mangle)]
// SAFETY: `session` is a live unique session handle for the duration of this call.
pub unsafe extern "C" fn fcitx5_engine_core_session_accept_frame(
    session: *mut c_void,
    request_id: u64,
    frame_session_id: u64,
    client_session_id: u64,
    frame_epoch: u64,
    engine_epoch: u64,
) -> i32 {
    if session.is_null() {
        return 0;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `session_create`.
        let session = unsafe { &*(session as *const crate::session::ConnectionSession) };
        session.accept_frame(
            request_id,
            frame_session_id,
            client_session_id,
            frame_epoch,
            engine_epoch,
        )
    }));
    match result {
        Ok(true) => 1,
        Ok(false) | Err(_) => 0,
    }
}

/// Records a successfully processed request id through the Rust session.
/// Returns 1 when recorded, 0 for a null session.
///
/// # Safety
/// `session` must be a valid live handle or null.
#[unsafe(no_mangle)]
// SAFETY: `session` is a live unique session handle for the duration of this call.
pub unsafe extern "C" fn fcitx5_engine_core_session_complete_request(
    session: *mut c_void,
    request_id: u64,
) -> i32 {
    if session.is_null() {
        return 0;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `session_create`.
        let session = unsafe { &mut *(session as *mut crate::session::ConnectionSession) };
        session.complete_request(request_id);
    }));
    match result {
        Ok(()) => 1,
        Err(_) => 0,
    }
}

// ---------------------------------------------------------------------------
// E5-1: snapshot/status canonicalization
// ---------------------------------------------------------------------------

pub const FCITX_ENGINE_CORE_CONTENT_LOCALE_NONE: i32 = 0;
pub const FCITX_ENGINE_CORE_CONTENT_LOCALE_ZH_CN: i32 = 1;
pub const FCITX_ENGINE_CORE_CONTENT_LOCALE_JA_JP: i32 = 2;
pub const FCITX_ENGINE_CORE_CONTENT_LOCALE_KO_KR: i32 = 3;
pub const FCITX_ENGINE_CORE_CONTENT_LOCALE_EN_US: i32 = 4;

/// Maps an input-method id to the canonical content-locale code. Null or
/// empty ids map to NONE.
///
/// # Safety
/// `input_method_id` must be a valid NUL-terminated string or null.
#[unsafe(no_mangle)]
// SAFETY: non-null `input_method` points to a NUL-terminated UTF-8 byte string valid for this call.
pub unsafe extern "C" fn fcitx5_engine_core_content_locale_for_input_method(
    input_method_id: *const std::os::raw::c_char,
) -> i32 {
    if input_method_id.is_null() {
        return FCITX_ENGINE_CORE_CONTENT_LOCALE_NONE;
    }
    let result = panic::catch_unwind(|| {
        // SAFETY: caller provides a valid NUL-terminated string.
        let text = unsafe { std::ffi::CStr::from_ptr(input_method_id) };
        let id = std::str::from_utf8(text.to_bytes()).unwrap_or("");
        crate::content_locale_for_input_method(id)
    });
    match result {
        Ok(crate::ContentLocale::None) => FCITX_ENGINE_CORE_CONTENT_LOCALE_NONE,
        Ok(crate::ContentLocale::ZhCn) => FCITX_ENGINE_CORE_CONTENT_LOCALE_ZH_CN,
        Ok(crate::ContentLocale::JaJp) => FCITX_ENGINE_CORE_CONTENT_LOCALE_JA_JP,
        Ok(crate::ContentLocale::KoKr) => FCITX_ENGINE_CORE_CONTENT_LOCALE_KO_KR,
        Ok(crate::ContentLocale::EnUs) => FCITX_ENGINE_CORE_CONTENT_LOCALE_EN_US,
        Err(_) => FCITX_ENGINE_CORE_CONTENT_LOCALE_NONE,
    }
}

/// Writes the canonical short label into `out` and returns the number of
/// bytes written. When `out_capacity` is insufficient the required size is
/// returned without writing (the caller can retry).
///
/// # Safety
/// `text`/`text_len` must describe a readable buffer (null with length 0 is
/// allowed); `out` must be writable for `out_capacity` bytes or null with
/// capacity 0.
#[unsafe(no_mangle)]
// SAFETY: non-null `input_method` points to a NUL-terminated UTF-8 byte string valid for this call.
pub unsafe extern "C" fn fcitx5_engine_core_status_short_label(
    text: *const u8,
    text_len: usize,
    out: *mut u8,
    out_capacity: usize,
) -> usize {
    let result = panic::catch_unwind(|| {
        if text.is_null() && text_len != 0 {
            return Vec::new();
        }
        let slice = if text_len == 0 {
            &[][..]
        } else {
            // SAFETY: caller provides a valid buffer of `text_len` bytes.
            unsafe { std::slice::from_raw_parts(text, text_len) }
        };
        crate::status_short_label(slice).to_vec()
    });
    let label = match result {
        Ok(label) => label,
        Err(_) => return 0,
    };
    if label.len() > out_capacity {
        return label.len();
    }
    if !label.is_empty() && !out.is_null() {
        // SAFETY: caller provides a writable buffer of `out_capacity` bytes
        // and `label.len() <= out_capacity`.
        unsafe {
            std::ptr::copy_nonoverlapping(label.as_ptr(), out, label.len());
        }
    }
    label.len()
}

// ---------------------------------------------------------------------------
// E3 event-shape consolidation: unified handle_key_event
// ---------------------------------------------------------------------------

/// Flattened key-event facts for the unified decision
/// (`FcitxEngineKeyEventC` in `engine_core_ffi.h`).
#[repr(C)]
pub struct FcitxEngineKeyEventC {
    pub key_sym: u32,
    pub key_flags: u32,
    pub is_release: u8,
    pub hotkey_toggle: *const std::os::raw::c_char,
    pub hotkey_next: *const std::os::raw::c_char,
    pub surrounding_text_valid: u8,
    pub current_surrounding_valid: u8,
    pub has_request_im: u8,
    pub request_im_valid: u8,
    pub default_im_valid: u8,
    pub default_im_nonempty: u8,
    pub current_eq_request: u8,
    pub current_eq_default: u8,
    pub im_overridden: u8,
    pub has_candidates: u8,
    pub view: FcitxCandidateViewC,
    pub config: FcitxCandidateConfigC,
    pub has_override: u8,
    pub override_value: u32,
}

/// Unified decision output (`FcitxEngineKeyDecisionC`).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FcitxEngineKeyDecisionC {
    pub surrounding_action: i32,
    pub surrounding_update: u8,
    pub im_selection: i32,
    pub im_switch: i32,
    pub candidate_consume: u8,
    pub candidate_action: i32,
    pub candidate_value: u32,
    pub clear_override: u8,
    pub forward_key: u8,
}

const FLAG_SHIFT: u32 = 1 << 0;
const FLAG_CONTROL: u32 = 1 << 1;
const FLAG_ALT: u32 = 1 << 2;

fn cstr_option(pointer: *const std::os::raw::c_char) -> Option<String> {
    if pointer.is_null() {
        return None;
    }
    // SAFETY: caller provides a valid NUL-terminated string.
    let text = unsafe { std::ffi::CStr::from_ptr(pointer) };
    Some(text.to_string_lossy().into_owned())
}

/// Unified Event→Action decision for a key request (E3 consolidation).
/// Writes `out_decision` and returns FCITX_ENGINE_CORE_OK (0); returns
/// FCITX_ENGINE_CORE_STALE (1) on null input (fail closed).
///
/// # Safety
/// `event`/`out_decision` must be valid or null; hotkey strings must be
/// NUL-terminated or null.
#[unsafe(no_mangle)]
// SAFETY: non-null `event` is initialized and aligned; non-null `out` is aligned, writable, and non-aliasing.
pub unsafe extern "C" fn fcitx5_engine_core_handle_key_event(
    event: *const FcitxEngineKeyEventC,
    out_decision: *mut FcitxEngineKeyDecisionC,
) -> i32 {
    if event.is_null() || out_decision.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller provides valid pointers (checked above).
        let event = unsafe { &*event };
        crate::handle_key_event(&crate::EngineKeyEvent {
            key_sym: event.key_sym,
            ctrl: event.key_flags & FLAG_CONTROL != 0,
            shift: event.key_flags & FLAG_SHIFT != 0,
            alt: event.key_flags & FLAG_ALT != 0,
            plain_shortcut: event.key_flags & (FLAG_SHIFT | FLAG_CONTROL | FLAG_ALT) == 0,
            is_release: event.is_release != 0,
            hotkey_toggle: cstr_option(event.hotkey_toggle).as_deref(),
            hotkey_next: cstr_option(event.hotkey_next).as_deref(),
            surrounding_text_valid: event.surrounding_text_valid != 0,
            current_surrounding_valid: event.current_surrounding_valid != 0,
            has_request_im: event.has_request_im != 0,
            request_im_valid: event.request_im_valid != 0,
            default_im_valid: event.default_im_valid != 0,
            default_im_nonempty: event.default_im_nonempty != 0,
            current_eq_request: event.current_eq_request != 0,
            current_eq_default: event.current_eq_default != 0,
            im_overridden: event.im_overridden != 0,
            has_candidates: event.has_candidates != 0,
            candidate_count: event.view.count,
            candidate_list_size: event.view.list_size,
            candidate_cursor: event.view.cursor,
            candidate_bulk_cursor: event.view.bulk_cursor,
            candidate_has_bulk_cursor: event.view.has_bulk_cursor != 0,
            candidate_has_bulk: event.view.has_bulk != 0,
            candidate_pageable: event.view.pageable != 0,
            candidate_has_prev: event.view.has_prev != 0,
            candidate_has_next: event.view.has_next != 0,
            scroll_mode: event.config.scroll_mode != 0,
            vertical: event.config.vertical != 0,
            candidate_page_size: if event.config.candidate_page_size < 0 {
                None
            } else {
                Some(event.config.candidate_page_size)
            },
            has_override: event.has_override != 0,
            override_value: event.override_value,
        })
    }));
    match result {
        Ok(decision) => {
            let (candidate_consume, candidate_action, candidate_value) = match decision.candidate {
                Some(candidate) => (
                    if candidate.consume { 1 } else { 0 },
                    candidate_action_code(candidate.action),
                    candidate_action_value(candidate.action),
                ),
                None => (0, FCITX_ENGINE_CORE_CANDIDATE_ACTION_NONE, 0),
            };
            let im_switch = match decision.im_switch {
                Some(ImSwitchAction::Toggle) => FCITX_ENGINE_CORE_IM_ACTION_TOGGLE,
                Some(ImSwitchAction::Next) => FCITX_ENGINE_CORE_IM_ACTION_NEXT,
                None => 0,
            };
            let im_selection = match decision.im_selection {
                crate::InputMethodSelection::NoChange => FCITX_ENGINE_CORE_IM_SELECTION_NONE,
                crate::InputMethodSelection::SelectRequest => {
                    FCITX_ENGINE_CORE_IM_SELECTION_REQUEST
                }
                crate::InputMethodSelection::SelectDefault => {
                    FCITX_ENGINE_CORE_IM_SELECTION_DEFAULT
                }
            };
            let surrounding_action = match decision.surrounding.action {
                crate::SurroundingTextAction::Set => FCITX_ENGINE_CORE_SURROUNDING_TEXT_ACTION_SET,
                crate::SurroundingTextAction::Invalidate => {
                    FCITX_ENGINE_CORE_SURROUNDING_TEXT_ACTION_INVALIDATE
                }
            };
            let output = FcitxEngineKeyDecisionC {
                surrounding_action,
                surrounding_update: if decision.surrounding.update { 1 } else { 0 },
                im_selection,
                im_switch,
                candidate_consume,
                candidate_action,
                candidate_value,
                clear_override: if decision.clear_override { 1 } else { 0 },
                forward_key: if decision.forward_key { 1 } else { 0 },
            };
            // SAFETY: output pointer checked above.
            unsafe {
                *out_decision = output;
            }
            FCITX_ENGINE_CORE_OK
        }
        Err(_) => FCITX_ENGINE_CORE_STALE,
    }
}

// ---------------------------------------------------------------------------
// E3-3: surrounding-text and input-method-selection decisions
// ---------------------------------------------------------------------------

/// Decision output for the surrounding-text decision
/// (`FcitxSurroundingTextDecisionC`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxSurroundingTextDecisionC {
    pub action: i32,
    pub update: u8,
}

pub const FCITX_ENGINE_CORE_SURROUNDING_TEXT_ACTION_SET: i32 = 0;
pub const FCITX_ENGINE_CORE_SURROUNDING_TEXT_ACTION_INVALIDATE: i32 = 1;

/// Decides the surrounding-text action (E3-3). Writes `out_decision` and
/// returns FCITX_ENGINE_CORE_OK (0); returns FCITX_ENGINE_CORE_STALE (1) on
/// null output (fail closed).
///
/// # Safety
/// `out_decision` must be writable or null.
#[unsafe(no_mangle)]
// SAFETY: non-null `out_decision` is aligned, writable, and non-aliasing for this synchronous call.
pub unsafe extern "C" fn fcitx5_engine_core_decide_surrounding_text(
    request_valid: i32,
    current_valid: i32,
    out_decision: *mut FcitxSurroundingTextDecisionC,
) -> i32 {
    if out_decision.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(|| {
        crate::decide_surrounding_text(request_valid != 0, current_valid != 0)
    });
    match result {
        Ok(decision) => {
            let action = match decision.action {
                crate::SurroundingTextAction::Set => FCITX_ENGINE_CORE_SURROUNDING_TEXT_ACTION_SET,
                crate::SurroundingTextAction::Invalidate => {
                    FCITX_ENGINE_CORE_SURROUNDING_TEXT_ACTION_INVALIDATE
                }
            };
            let output = FcitxSurroundingTextDecisionC {
                action,
                update: if decision.update { 1 } else { 0 },
            };
            // SAFETY: output pointer checked above.
            unsafe {
                *out_decision = output;
            }
            FCITX_ENGINE_CORE_OK
        }
        Err(_) => FCITX_ENGINE_CORE_STALE,
    }
}

pub const FCITX_ENGINE_CORE_IM_SELECTION_NONE: i32 = 0;
pub const FCITX_ENGINE_CORE_IM_SELECTION_REQUEST: i32 = 1;
pub const FCITX_ENGINE_CORE_IM_SELECTION_DEFAULT: i32 = 2;

/// Decides the input-method selection (E3-3). Returns FCITX_ENGINE_CORE_OK
/// (0) and writes `out_selection` (NONE/REQUEST/DEFAULT); returns
/// FCITX_ENGINE_CORE_STALE (1) on null output (fail closed).
///
/// # Safety
/// `out_selection` must be writable or null.
#[unsafe(no_mangle)]
// SAFETY: non-null `out_selection` is aligned, writable, and non-aliasing for this synchronous call.
pub unsafe extern "C" fn fcitx5_engine_core_decide_input_method_selection(
    has_request_im: i32,
    request_im_valid: i32,
    default_im_valid: i32,
    default_im_nonempty: i32,
    current_eq_request: i32,
    current_eq_default: i32,
    overridden: i32,
    out_selection: *mut i32,
) -> i32 {
    if out_selection.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(|| {
        crate::decide_input_method_selection(
            has_request_im != 0,
            request_im_valid != 0,
            default_im_valid != 0,
            default_im_nonempty != 0,
            current_eq_request != 0,
            current_eq_default != 0,
            overridden != 0,
        )
    });
    match result {
        Ok(selection) => {
            let code = match selection {
                crate::InputMethodSelection::NoChange => FCITX_ENGINE_CORE_IM_SELECTION_NONE,
                crate::InputMethodSelection::SelectRequest => {
                    FCITX_ENGINE_CORE_IM_SELECTION_REQUEST
                }
                crate::InputMethodSelection::SelectDefault => {
                    FCITX_ENGINE_CORE_IM_SELECTION_DEFAULT
                }
            };
            // SAFETY: output pointer checked above.
            unsafe {
                *out_selection = code;
            }
            FCITX_ENGINE_CORE_OK
        }
        Err(_) => FCITX_ENGINE_CORE_STALE,
    }
}

// ---------------------------------------------------------------------------
// E3-2: Event → Action — candidate navigation decision
// ---------------------------------------------------------------------------

/// Candidate view facts flattened by the C++ adapter from the Fcitx candidate
/// list (`FcitxCandidateViewC` in `engine_core_ffi.h`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxCandidateViewC {
    pub count: i32,
    pub list_size: i32,
    pub cursor: i32,
    pub bulk_cursor: i32,
    pub has_bulk_cursor: u8,
    pub has_bulk: u8,
    pub pageable: u8,
    pub has_prev: u8,
    pub has_next: u8,
}

/// Candidate-navigation config facts (`FcitxCandidateConfigC`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxCandidateConfigC {
    pub scroll_mode: u8,
    pub vertical: u8,
    pub candidate_page_size: i32,
}

/// Decision output (`FcitxCandidateDecisionC`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxCandidateDecisionC {
    pub consume: u8,
    pub action: i32,
    pub value: u32,
}

pub const FCITX_ENGINE_CORE_CANDIDATE_ACTION_NONE: i32 = 0;
pub const FCITX_ENGINE_CORE_CANDIDATE_ACTION_CONSUME_ONLY: i32 = 1;
pub const FCITX_ENGINE_CORE_CANDIDATE_ACTION_SELECT_AND_CLEAR: i32 = 2;
pub const FCITX_ENGINE_CORE_CANDIDATE_ACTION_SET_OVERRIDE: i32 = 3;
pub const FCITX_ENGINE_CORE_CANDIDATE_ACTION_PAGE_NEXT_AND_SET_OVERRIDE: i32 = 4;
pub const FCITX_ENGINE_CORE_CANDIDATE_ACTION_PAGE_PREV_AND_SET_OVERRIDE: i32 = 5;

fn candidate_action_code(action: navigation::CandidateAction) -> i32 {
    match action {
        navigation::CandidateAction::None => FCITX_ENGINE_CORE_CANDIDATE_ACTION_NONE,
        navigation::CandidateAction::ConsumeOnly => FCITX_ENGINE_CORE_CANDIDATE_ACTION_CONSUME_ONLY,
        navigation::CandidateAction::SelectAndClear(_) => {
            FCITX_ENGINE_CORE_CANDIDATE_ACTION_SELECT_AND_CLEAR
        }
        navigation::CandidateAction::SetOverride(_) => {
            FCITX_ENGINE_CORE_CANDIDATE_ACTION_SET_OVERRIDE
        }
        navigation::CandidateAction::PageNextAndSetOverride(_) => {
            FCITX_ENGINE_CORE_CANDIDATE_ACTION_PAGE_NEXT_AND_SET_OVERRIDE
        }
        navigation::CandidateAction::PagePrevAndSetOverride(_) => {
            FCITX_ENGINE_CORE_CANDIDATE_ACTION_PAGE_PREV_AND_SET_OVERRIDE
        }
    }
}

fn candidate_action_value(action: navigation::CandidateAction) -> u32 {
    match action {
        navigation::CandidateAction::SelectAndClear(value)
        | navigation::CandidateAction::SetOverride(value)
        | navigation::CandidateAction::PageNextAndSetOverride(value)
        | navigation::CandidateAction::PagePrevAndSetOverride(value) => value,
        _ => 0,
    }
}

/// Decides the action for a non-release candidate-navigation key (E3-2).
/// Writes `out_decision` and returns FCITX_ENGINE_CORE_OK (0) on success;
/// returns FCITX_ENGINE_CORE_STALE (1) on null input (fail closed).
///
/// # Safety
/// `view`/`config`/`out_decision` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: non-null view/config inputs are aligned initialized values; non-null output is aligned, writable, and non-aliasing.
pub unsafe extern "C" fn fcitx5_engine_core_decide_candidate_action(
    key_sym: u32,
    plain_shortcut: i32,
    view: *const FcitxCandidateViewC,
    config: *const FcitxCandidateConfigC,
    has_override: i32,
    override_value: u32,
    out_decision: *mut FcitxCandidateDecisionC,
) -> i32 {
    if view.is_null() || config.is_null() || out_decision.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller provides valid pointers (checked above).
        let view = unsafe { *view };
        // SAFETY: `config` was checked non-null and the ABI caller guarantees an aligned,
        // initialized `FcitxCandidateConfigC` readable for this synchronous call.
        let config = unsafe { *config };
        navigation::decide_candidate_action(
            key_sym,
            plain_shortcut != 0,
            view.count,
            view.list_size,
            view.cursor,
            view.bulk_cursor,
            view.has_bulk_cursor != 0,
            view.has_bulk != 0,
            view.pageable != 0,
            view.has_prev != 0,
            view.has_next != 0,
            config.scroll_mode != 0,
            config.vertical != 0,
            if config.candidate_page_size < 0 {
                None
            } else {
                Some(config.candidate_page_size)
            },
            if has_override != 0 {
                Some(override_value)
            } else {
                None
            },
        )
    }));
    match result {
        Ok(decision) => {
            let output = FcitxCandidateDecisionC {
                consume: if decision.consume { 1 } else { 0 },
                action: candidate_action_code(decision.action),
                value: candidate_action_value(decision.action),
            };
            // SAFETY: output pointer checked above.
            unsafe {
                *out_decision = output;
            }
            FCITX_ENGINE_CORE_OK
        }
        Err(_) => FCITX_ENGINE_CORE_STALE,
    }
}

// ---------------------------------------------------------------------------
// E3: Event → Action — input-method switch decision
// ---------------------------------------------------------------------------

pub const FCITX_ENGINE_CORE_IM_ACTION_TOGGLE: i32 = 1;
pub const FCITX_ENGINE_CORE_IM_ACTION_NEXT: i32 = 2;

/// Decides whether a non-release key event triggers the configured
/// input-method switch hotkey. Returns 1 and writes `out_action` (TOGGLE or
/// NEXT) when a hotkey matches; 0 when nothing matches or on null output.
///
/// `hotkey_toggle`/`hotkey_next` are NUL-terminated UTF-8 strings or null
/// (null means "not configured").
///
/// # Safety
/// `hotkey_toggle`/`hotkey_next` must be valid NUL-terminated strings or
/// null; `out_action` must be writable or null.
#[unsafe(no_mangle)]
// SAFETY: non-null hotkey pointers are NUL-terminated UTF-8 strings and `out_action` is aligned and uniquely writable.
pub unsafe extern "C" fn fcitx5_engine_core_classify_input_method_switch(
    ctrl: i32,
    shift: i32,
    alt: i32,
    key_sym: u32,
    hotkey_toggle: *const std::os::raw::c_char,
    hotkey_next: *const std::os::raw::c_char,
    out_action: *mut i32,
) -> i32 {
    if out_action.is_null() {
        return 0;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        let toggler = if hotkey_toggle.is_null() {
            None
        } else {
            // SAFETY: caller provides a valid NUL-terminated string.
            let text = unsafe { std::ffi::CStr::from_ptr(hotkey_toggle) };
            Some(text.to_str().unwrap_or(""))
        };
        let next = if hotkey_next.is_null() {
            None
        } else {
            // SAFETY: caller provides a valid NUL-terminated string.
            let text = unsafe { std::ffi::CStr::from_ptr(hotkey_next) };
            Some(text.to_str().unwrap_or(""))
        };
        classify_input_method_switch(ctrl != 0, shift != 0, alt != 0, key_sym, toggler, next)
    }));
    let Some(action) = result.unwrap_or(None) else {
        return 0;
    };
    let code = match action {
        ImSwitchAction::Toggle => FCITX_ENGINE_CORE_IM_ACTION_TOGGLE,
        ImSwitchAction::Next => FCITX_ENGINE_CORE_IM_ACTION_NEXT,
    };
    // SAFETY: output pointer checked above.
    unsafe {
        *out_action = code;
    }
    1
}

// ---------------------------------------------------------------------------
// Per-context product state (E2 extension: carets / popupAllowed /
// selectedOverride / inputMethodOverridden)
// ---------------------------------------------------------------------------

/// Stores the last-known caret rectangle for a context.
///
/// # Safety
/// `ledger` must be a valid live handle; `key`/`caret` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is a live unique handle; non-null `key` and `caret` are aligned initialized values.
pub unsafe extern "C" fn fcitx5_engine_core_set_caret(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    caret: *const CaretRect,
) -> i32 {
    let Some(key) = from_c(key) else {
        return FCITX_ENGINE_CORE_STALE;
    };
    if ledger.is_null() || caret.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &mut *(ledger as *mut ContextLedger) };
        // SAFETY: caller provides a valid caret pointer (checked above).
        let caret = unsafe { *caret };
        ledger.set_caret(key, caret);
    }));
    if result.is_ok() {
        FCITX_ENGINE_CORE_OK
    } else {
        FCITX_ENGINE_CORE_STALE
    }
}

/// Returns the stored caret for a context. Returns 1 and writes `out_caret`
/// when present; 0 when absent or on null input (nothing written).
///
/// # Safety
/// `ledger` must be a valid live handle; `key`/`out_caret` must be valid or
/// null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is live; non-null `key` is readable and `out_caret` is aligned, writable, and non-aliasing.
pub unsafe extern "C" fn fcitx5_engine_core_caret(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    out_caret: *mut CaretRect,
) -> i32 {
    let Some(key) = from_c(key) else {
        return 0;
    };
    if ledger.is_null() || out_caret.is_null() {
        return 0;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &*(ledger as *const ContextLedger) };
        ledger.caret(key)
    }));
    match result {
        Ok(Some(caret)) => {
            // SAFETY: output pointer checked above.
            unsafe {
                *out_caret = caret;
            }
            1
        }
        _ => 0,
    }
}

/// Stores the popup policy for a context.
///
/// # Safety
/// `ledger` must be a valid live handle; `key` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is a live unique handle and non-null `key` is aligned and initialized.
pub unsafe extern "C" fn fcitx5_engine_core_set_popup_allowed(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    allowed: i32,
) -> i32 {
    let Some(key) = from_c(key) else {
        return FCITX_ENGINE_CORE_STALE;
    };
    if ledger.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &mut *(ledger as *mut ContextLedger) };
        ledger.set_popup_allowed(key, allowed != 0);
    }));
    if result.is_ok() {
        FCITX_ENGINE_CORE_OK
    } else {
        FCITX_ENGINE_CORE_STALE
    }
}

/// Returns the stored popup policy for a context. Returns 1 and writes
/// `out_allowed` when present; 0 when absent or on null input.
///
/// # Safety
/// `ledger` must be a valid live handle; `key`/`out_allowed` must be valid or
/// null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is live; non-null `key` is readable and `out_allowed` is aligned, writable, and non-aliasing.
pub unsafe extern "C" fn fcitx5_engine_core_popup_allowed(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    out_allowed: *mut i32,
) -> i32 {
    let Some(key) = from_c(key) else {
        return 0;
    };
    if ledger.is_null() || out_allowed.is_null() {
        return 0;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &*(ledger as *const ContextLedger) };
        ledger.popup_allowed(key)
    }));
    match result {
        Ok(Some(allowed)) => {
            // SAFETY: output pointer checked above.
            unsafe {
                *out_allowed = if allowed { 1 } else { 0 };
            }
            1
        }
        _ => 0,
    }
}

/// Sets the candidate-highlight override for a context.
///
/// # Safety
/// `ledger` must be a valid live handle; `key` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is a live unique handle and non-null `key` is aligned and initialized.
pub unsafe extern "C" fn fcitx5_engine_core_set_selected_override(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    value: u32,
) -> i32 {
    let Some(key) = from_c(key) else {
        return FCITX_ENGINE_CORE_STALE;
    };
    if ledger.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &mut *(ledger as *mut ContextLedger) };
        ledger.set_selected_override(key, value);
    }));
    if result.is_ok() {
        FCITX_ENGINE_CORE_OK
    } else {
        FCITX_ENGINE_CORE_STALE
    }
}

/// Clears the candidate-highlight override for a context.
///
/// # Safety
/// `ledger` must be a valid live handle; `key` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is a live unique handle and non-null `key` is aligned and initialized.
pub unsafe extern "C" fn fcitx5_engine_core_clear_selected_override(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
) -> i32 {
    let Some(key) = from_c(key) else {
        return FCITX_ENGINE_CORE_STALE;
    };
    if ledger.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &mut *(ledger as *mut ContextLedger) };
        ledger.clear_selected_override(key);
    }));
    if result.is_ok() {
        FCITX_ENGINE_CORE_OK
    } else {
        FCITX_ENGINE_CORE_STALE
    }
}

/// Returns the candidate-highlight override for a context. Returns 1 and
/// writes `out_value` when set (a stored `Some(0)` is reported as set);
/// 0 when absent or on null input.
///
/// # Safety
/// `ledger` must be a valid live handle; `key`/`out_value` must be valid or
/// null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is live; non-null `key` is readable and `out_value` is aligned, writable, and non-aliasing.
pub unsafe extern "C" fn fcitx5_engine_core_selected_override(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    out_value: *mut u32,
) -> i32 {
    let Some(key) = from_c(key) else {
        return 0;
    };
    if ledger.is_null() || out_value.is_null() {
        return 0;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &*(ledger as *const ContextLedger) };
        ledger.selected_override(key)
    }));
    match result {
        Ok(Some(value)) => {
            // SAFETY: output pointer checked above.
            unsafe {
                *out_value = value;
            }
            1
        }
        _ => 0,
    }
}

/// Marks a context as input-method-overridden.
///
/// # Safety
/// `ledger` must be a valid live handle; `key` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is a live unique handle and non-null `key` is aligned and initialized.
pub unsafe extern "C" fn fcitx5_engine_core_set_input_method_overridden(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    overridden: i32,
) -> i32 {
    let Some(key) = from_c(key) else {
        return FCITX_ENGINE_CORE_STALE;
    };
    if ledger.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &mut *(ledger as *mut ContextLedger) };
        ledger.set_input_method_overridden(key, overridden != 0);
    }));
    if result.is_ok() {
        FCITX_ENGINE_CORE_OK
    } else {
        FCITX_ENGINE_CORE_STALE
    }
}

/// Returns whether a context is marked input-method-overridden. Returns 1 and
/// writes `out_overridden` when the context has a stored marker; 0 when the
/// context is unknown or on null input (the C++ default is `false`).
///
/// # Safety
/// `ledger` must be a valid live handle; `key`/`out_overridden` must be valid
/// or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is live; non-null `key` is readable and `out_overridden` is aligned, writable, and non-aliasing.
pub unsafe extern "C" fn fcitx5_engine_core_input_method_overridden(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    out_overridden: *mut i32,
) -> i32 {
    let Some(key) = from_c(key) else {
        return 0;
    };
    if ledger.is_null() || out_overridden.is_null() {
        return 0;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &*(ledger as *const ContextLedger) };
        ledger.input_method_overridden(key)
    }));
    match result {
        Ok(true) => {
            // SAFETY: output pointer checked above.
            unsafe {
                *out_overridden = 1;
            }
            1
        }
        Ok(false) | Err(_) => 0,
    }
}

// ---------------------------------------------------------------------------
// E5-2: typed EngineSnapshot DTO + limits validation C ABI
// ---------------------------------------------------------------------------

/// Flat canonical engine snapshot facts (`FcitxEngineSnapshotC`). Length
/// fields are byte lengths of the payloads held by the C++ adapter.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FcitxEngineSnapshotC {
    pub handled: u8,
    pub commit_utf8_len: usize,
    pub preedit_utf8_len: usize,
    pub preedit_caret_utf8: u32,
    pub composition_id: u64,
    pub revision: u64,
    pub candidate_count: u32,
    pub candidate_label_len_max: usize,
    pub candidate_text_len_max: usize,
    pub candidate_comment_len_max: usize,
    pub content_locale_utf8_len: usize,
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
    pub caret_valid: u8,
    pub popup_allowed: u8,
}

/// Validates the canonical engine snapshot payload budgets. Returns 1 when
/// valid, 0 when invalid or on null input (fail closed).
///
/// # Safety
/// `snapshot` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: non-null `snapshot` points to one aligned, initialized snapshot valid for this synchronous read.
pub unsafe extern "C" fn fcitx5_engine_core_validate_snapshot(
    snapshot: *const FcitxEngineSnapshotC,
) -> i32 {
    if snapshot.is_null() {
        return 0;
    }
    let result = panic::catch_unwind(|| {
        // SAFETY: caller provides a valid pointer (checked above).
        let snapshot = unsafe { &*snapshot };
        crate::validate_snapshot(&crate::SnapshotFacts {
            commit_utf8_len: snapshot.commit_utf8_len,
            preedit_utf8_len: snapshot.preedit_utf8_len,
            candidate_count: snapshot.candidate_count,
            candidate_label_len_max: snapshot.candidate_label_len_max,
            candidate_text_len_max: snapshot.candidate_text_len_max,
            candidate_comment_len_max: snapshot.candidate_comment_len_max,
            content_locale_utf8_len: snapshot.content_locale_utf8_len,
        })
    });
    match result {
        Ok(true) => 1,
        _ => 0,
    }
}

// ---------------------------------------------------------------------------
// E5-3: pending snapshot store C ABI
// ---------------------------------------------------------------------------

/// Stores a pending snapshot for a context from a flat self-contained ABI
/// projection ([`crate::snapshot::Fcitx5EngineSnapshotFlatC`]). The Rust
/// ledger converts it to the authoritative [`EngineSnapshot`] form; no
/// serialization format crosses the FFI edge (083). Returns
/// FCITX_ENGINE_CORE_OK (0) on success, FCITX_ENGINE_CORE_STALE (1) on null
/// input or an inconsistent projection (fail closed).
///
/// # Safety
/// `ledger` must be a valid live handle; `key` and `snapshot` must be valid
/// or null; string/candidate pointers inside `snapshot` must reference
/// readable memory for their documented lengths for the duration of the call.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is live; `key`/flat snapshot are aligned and readable, and each flat buffer remains valid for its length.
pub unsafe extern "C" fn fcitx5_engine_core_snapshot_store_put_flat(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    revision: u64,
    snapshot: *const crate::snapshot::Fcitx5EngineSnapshotFlatC,
) -> i32 {
    let Some(key) = from_c(key) else {
        return FCITX_ENGINE_CORE_STALE;
    };
    if ledger.is_null() || snapshot.is_null() {
        return FCITX_ENGINE_CORE_STALE;
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees `snapshot` points to one initialized
        // flat snapshot for the duration of the call.
        let flat = unsafe { &*snapshot };
        let snapshot = snapshot_from_flat(flat)?;
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &mut *(ledger as *mut ContextLedger) };
        ledger.snapshot_put(key, revision, snapshot);
        Some(())
    }));
    match result {
        Ok(Some(())) => FCITX_ENGINE_CORE_OK,
        _ => FCITX_ENGINE_CORE_STALE,
    }
}

/// Takes the pending snapshot for a context when the request revision is
/// strictly older than the stored revision, removing the entry. Returns a
/// pointer to a flat self-contained projection whose strings reference
/// ledger-owned arena storage valid until the next flat take or ledger
/// destroy; null when absent/stale (083: replaces the blob two-phase take).
///
/// # Safety
/// `ledger` must be a valid live handle; `key` must be valid or null.
#[unsafe(no_mangle)]
// SAFETY: `ledger` is a live unique handle and non-null `key` is aligned and initialized.
pub unsafe extern "C" fn fcitx5_engine_core_snapshot_store_take_flat(
    ledger: *mut c_void,
    key: *const FcitxEngineContextKeyC,
    request_revision: u64,
) -> *const crate::snapshot::Fcitx5EngineSnapshotFlatC {
    let Some(key) = from_c(key) else {
        return std::ptr::null();
    };
    if ledger.is_null() {
        return std::ptr::null();
    }
    let result = panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller guarantees the handle came from `ledger_new`.
        let ledger = unsafe { &mut *(ledger as *mut ContextLedger) };
        ledger.snapshot_take_flat(key, request_revision)
    }));
    result.unwrap_or(None).unwrap_or(std::ptr::null())
}

/// Reads one caller-provided string view; None on null pointer with
/// non-zero length (fail closed).
fn flat_view(bytes: *const u8, len: usize) -> Option<&'static [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if bytes.is_null() {
        return None;
    }
    // SAFETY: the caller's flat snapshot contract guarantees a readable
    // buffer of exactly `len` bytes for the duration of the put call; the
    // returned slice is only used to build an owned snapshot.
    Some(unsafe { std::slice::from_raw_parts(bytes, len) })
}

/// Converts a caller-provided flat snapshot into the authoritative owned
/// [`crate::snapshot::EngineSnapshot`]. Returns None on null string or
/// candidate pointers with non-zero lengths (fail closed).
fn snapshot_from_flat(
    flat: &crate::snapshot::Fcitx5EngineSnapshotFlatC,
) -> Option<crate::snapshot::EngineSnapshot> {
    let commit_utf8 = flat_view(flat.commit, flat.commit_len)?.to_vec();
    let preedit_utf8 = flat_view(flat.preedit, flat.preedit_len)?.to_vec();
    let content_locale_utf8 = flat_view(flat.content_locale, flat.content_locale_len)?.to_vec();
    // An empty candidate list may carry a null pointer; slice::from_raw_parts
    // is UB for a null pointer even with length 0, so branch on the count.
    let records: &[crate::snapshot::Fcitx5EngineSnapshotRecordC] = if flat.candidate_count == 0 {
        &[]
    } else if flat.candidates.is_null() {
        return None;
    } else {
        // SAFETY: the flat contract guarantees `candidate_count`
        // initialized records when the pointer is non-null.
        unsafe { std::slice::from_raw_parts(flat.candidates, flat.candidate_count) }
    };
    let mut candidates = Vec::with_capacity(records.len());
    for record in records {
        candidates.push(crate::snapshot::Candidate {
            id: record.id,
            label: flat_view(record.label, record.label_len)?.to_vec(),
            text: flat_view(record.text, record.text_len)?.to_vec(),
            comment: flat_view(record.comment, record.comment_len)?.to_vec(),
        });
    }
    Some(crate::snapshot::EngineSnapshot {
        handled: flat.handled != 0,
        preedit_caret_utf8: flat.preedit_caret_utf8,
        composition_id: flat.composition_id,
        revision: flat.revision,
        selected_candidate: flat.selected_candidate,
        candidate_page: flat.candidate_page,
        candidate_total: flat.candidate_total,
        candidate_visibility: flat.candidate_visibility,
        candidate_page_size: flat.candidate_page_size,
        candidate_bulk: flat.candidate_bulk != 0,
        candidate_end: flat.candidate_end != 0,
        delete_surrounding_text: flat.delete_surrounding_text != 0,
        delete_surrounding_offset: flat.delete_surrounding_offset,
        delete_surrounding_size: flat.delete_surrounding_size,
        forward_key: flat.forward_key != 0,
        forward_key_sym: flat.forward_key_sym,
        forward_key_states: flat.forward_key_states,
        forward_key_code: flat.forward_key_code,
        forward_key_release: flat.forward_key_release != 0,
        caret_valid: flat.caret_valid != 0,
        caret_left: flat.caret_left,
        caret_top: flat.caret_top,
        caret_right: flat.caret_right,
        caret_bottom: flat.caret_bottom,
        caret_dpi: flat.caret_dpi,
        popup_allowed: flat.popup_allowed != 0,
        commit_utf8,
        preedit_utf8,
        content_locale_utf8,
        candidates,
    })
}

/// # Safety
///
/// A non-null `out_offset` must be aligned, writable, and non-aliasing for this synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fcitx5_engine_core_scroll_label_offset(
    vertical: i32,
    cursor: u32,
    index: u32,
    dimension: u32,
    size: u32,
    out_offset: *mut u32,
) -> i32 {
    if out_offset.is_null() {
        return 0;
    }
    let result = panic::catch_unwind(|| {
        navigation::scroll_label_offset(
            vertical != 0,
            cursor as usize,
            index as usize,
            dimension as usize,
            size as usize,
        )
    });
    match result {
        Ok(Some(offset)) => {
            // SAFETY: output pointer checked above.
            unsafe {
                *out_offset = offset as u32;
            }
            1
        }
        _ => 0,
    }
}
