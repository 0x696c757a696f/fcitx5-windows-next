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

mod session;
pub use session::*;
mod decisions;
pub use decisions::*;
mod context_state;
pub use context_state::*;
