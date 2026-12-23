#![deny(unsafe_op_in_unsafe_fn)]

//! Whole key events, sessions and snapshots through the C ABI.

use super::*;

// ---------------------------------------------------------------------------
// E3 event-shape consolidation: handle_key_event C ABI
// ---------------------------------------------------------------------------

use super::super::{
    fcitx5_engine_core_handle_key_event, FcitxEngineKeyDecisionC, FcitxEngineKeyEventC,
};
use std::ffi::CString;

pub(super) fn key_event_c() -> FcitxEngineKeyEventC {
    FcitxEngineKeyEventC {
        key_sym: 0x61,
        key_flags: 0,
        is_release: 0,
        hotkey_toggle: std::ptr::null(),
        hotkey_next: std::ptr::null(),
        surrounding_text_valid: 1,
        current_surrounding_valid: 0,
        has_request_im: 0,
        request_im_valid: 0,
        default_im_valid: 1,
        default_im_nonempty: 1,
        current_eq_request: 0,
        current_eq_default: 1,
        im_overridden: 0,
        has_candidates: 0,
        view: FcitxCandidateViewC {
            count: 0,
            list_size: 0,
            cursor: 0,
            bulk_cursor: -1,
            has_bulk_cursor: 0,
            has_bulk: 0,
            pageable: 0,
            has_prev: 0,
            has_next: 0,
        },
        config: FcitxCandidateConfigC {
            scroll_mode: 0,
            vertical: 0,
            candidate_page_size: -1,
        },
        has_override: 0,
        override_value: 0,
    }
}

#[test]
fn handle_key_event_c_abi_forward() {
    let event = key_event_c();
    let mut out = FcitxEngineKeyDecisionC::default();
    assert_eq!(
        // SAFETY: `event` is an initialized aligned local and `out` is an aligned, uniquely writable local.
        unsafe { fcitx5_engine_core_handle_key_event(&event, &mut out) },
        FCITX_ENGINE_CORE_OK
    );
    assert_eq!(
        out.surrounding_action,
        FCITX_ENGINE_CORE_SURROUNDING_TEXT_ACTION_SET
    );
    assert_eq!(out.surrounding_update, 1);
    assert_eq!(out.im_selection, FCITX_ENGINE_CORE_IM_SELECTION_NONE);
    assert_eq!(out.im_switch, 0);
    assert_eq!(out.candidate_consume, 0);
    assert_eq!(
        out.candidate_action,
        FCITX_ENGINE_CORE_CANDIDATE_ACTION_NONE
    );
    assert_eq!(out.clear_override, 1);
    assert_eq!(out.forward_key, 1);
}

#[test]
fn handle_key_event_c_abi_hotkey() {
    let toggle = CString::new("Ctrl+Space").unwrap();
    let next = CString::new("Ctrl+Shift").unwrap();
    let mut event = key_event_c();
    event.key_sym = 0x20;
    event.key_flags = 0x2; // kKeyFlagControl
    event.hotkey_toggle = toggle.as_ptr();
    event.hotkey_next = next.as_ptr();
    let mut out = FcitxEngineKeyDecisionC::default();
    assert_eq!(
        // SAFETY: event owns no borrowed hotkey data; both C strings outlive this call and `out` is uniquely writable.
        unsafe { fcitx5_engine_core_handle_key_event(&event, &mut out) },
        FCITX_ENGINE_CORE_OK
    );
    assert_eq!(out.im_switch, FCITX_ENGINE_CORE_IM_ACTION_TOGGLE);
    assert_eq!(out.forward_key, 0);
    assert_eq!(out.clear_override, 0);

    let mut next_event = key_event_c();
    next_event.key_sym = 0xffe1;
    next_event.key_flags = 0x3; // kKeyFlagControl | kKeyFlagShift
    next_event.hotkey_toggle = toggle.as_ptr();
    next_event.hotkey_next = next.as_ptr();
    let mut next_out = FcitxEngineKeyDecisionC::default();
    assert_eq!(
        // SAFETY: event owns no borrowed hotkey data; both C strings outlive this call and `next_out` is uniquely writable.
        unsafe { fcitx5_engine_core_handle_key_event(&next_event, &mut next_out) },
        FCITX_ENGINE_CORE_OK
    );
    assert_eq!(next_out.im_switch, FCITX_ENGINE_CORE_IM_ACTION_NEXT);
    assert_eq!(next_out.forward_key, 0);
    assert_eq!(next_out.clear_override, 0);
}

#[test]
fn handle_key_event_c_abi_null_fails_closed() {
    let event = key_event_c();
    assert_eq!(
        // SAFETY: the ABI specifies null event/output pointers as fail-closed and does not dereference them.
        unsafe { fcitx5_engine_core_handle_key_event(std::ptr::null(), std::ptr::null_mut()) },
        FCITX_ENGINE_CORE_STALE
    );
    assert_eq!(
        // SAFETY: the ABI specifies a null output pointer as fail-closed and does not dereference it.
        unsafe { fcitx5_engine_core_handle_key_event(&event, std::ptr::null_mut()) },
        FCITX_ENGINE_CORE_STALE
    );
}

// ---------------------------------------------------------------------------
// E5-2: snapshot validation C ABI
// ---------------------------------------------------------------------------

use super::super::{fcitx5_engine_core_validate_snapshot, FcitxEngineSnapshotC};

pub(super) fn snapshot_c() -> FcitxEngineSnapshotC {
    FcitxEngineSnapshotC {
        handled: 1,
        commit_utf8_len: 3,
        preedit_utf8_len: 2,
        preedit_caret_utf8: 1,
        composition_id: 1,
        revision: 1,
        candidate_count: 5,
        candidate_label_len_max: 1,
        candidate_text_len_max: 4,
        candidate_comment_len_max: 8,
        content_locale_utf8_len: 5,
        selected_candidate: 0,
        candidate_page: 0,
        candidate_total: 5,
        candidate_visibility: 1,
        candidate_page_size: 5,
        candidate_bulk: 0,
        candidate_end: 1,
        delete_surrounding_text: 0,
        delete_surrounding_offset: 0,
        delete_surrounding_size: 0,
        forward_key: 0,
        forward_key_sym: 0,
        forward_key_states: 0,
        forward_key_code: 0,
        forward_key_release: 0,
        caret_valid: 0,
        popup_allowed: 1,
    }
}

#[test]
fn validate_snapshot_c_abi() {
    let snapshot = snapshot_c();
    assert_eq!(
        // SAFETY: `snapshot` is an aligned, initialized local valid for this synchronous ABI read.
        unsafe { fcitx5_engine_core_validate_snapshot(&snapshot) },
        1
    );
    // Oversized candidate count.
    let mut bad = snapshot_c();
    bad.candidate_count = 129;
    // SAFETY: `bad` is an aligned, initialized local valid for this synchronous ABI read.
    assert_eq!(unsafe { fcitx5_engine_core_validate_snapshot(&bad) }, 0);
    // Oversized commit.
    let mut bad = snapshot_c();
    bad.commit_utf8_len = 16 * 1024 + 1;
    // SAFETY: `bad` is an aligned, initialized local valid for this synchronous ABI read.
    assert_eq!(unsafe { fcitx5_engine_core_validate_snapshot(&bad) }, 0);
    // Null fails closed.
    assert_eq!(
        // SAFETY: the ABI specifies a null snapshot pointer as fail-closed and does not dereference it.
        unsafe { fcitx5_engine_core_validate_snapshot(std::ptr::null()) },
        0
    );
}

// ---------------------------------------------------------------------------
// E4-3: per-connection session ABI
// ---------------------------------------------------------------------------

use super::super::{
    fcitx5_engine_core_session_accept_frame, fcitx5_engine_core_session_begin_hello,
    fcitx5_engine_core_session_complete_request, fcitx5_engine_core_session_create,
    fcitx5_engine_core_session_destroy,
};

pub(super) fn new_session() -> *mut std::ffi::c_void {
    fcitx5_engine_core_session_create()
}

pub(super) fn free_session(session: *mut std::ffi::c_void) {
    // SAFETY: this helper receives the unique, live handle returned by `new_session` and consumes it once.
    unsafe { fcitx5_engine_core_session_destroy(session) };
}

#[test]
fn session_c_abi_create_destroy_roundtrip() {
    let session = new_session();
    assert!(!session.is_null());
    free_session(session);
    // Null destroy is a no-op.
    // SAFETY: the ABI explicitly accepts a null session pointer and performs no dereference.
    unsafe { fcitx5_engine_core_session_destroy(std::ptr::null_mut()) };
}

#[test]
fn session_c_abi_hello_then_frame() {
    let session = new_session();
    assert_eq!(
        // SAFETY: `session` is a live test-owned handle for this synchronous ABI call.
        unsafe { fcitx5_engine_core_session_begin_hello(session, 1, 77, 77, 100, 100) },
        1
    );
    assert_eq!(
        // SAFETY: `session` remains a live test-owned handle for this synchronous ABI call.
        unsafe { fcitx5_engine_core_session_accept_frame(session, 2, 77, 77, 42, 42) },
        1
    );
    // Duplicate handshake rejected.
    assert_eq!(
        // SAFETY: `session` remains a live test-owned handle for this synchronous ABI call.
        unsafe { fcitx5_engine_core_session_begin_hello(session, 3, 77, 77, 100, 100) },
        0
    );
    // Accepted but not completed: still retryable.
    assert_eq!(
        // SAFETY: `session` remains a live test-owned handle for this synchronous ABI call.
        unsafe { fcitx5_engine_core_session_accept_frame(session, 2, 77, 77, 42, 42) },
        1
    );
    // Completed: the same id is now stale.
    assert_eq!(
        // SAFETY: `session` remains a live test-owned handle for this synchronous ABI call.
        unsafe { fcitx5_engine_core_session_complete_request(session, 2) },
        1
    );
    assert_eq!(
        // SAFETY: `session` remains a live test-owned handle for this synchronous ABI call.
        unsafe { fcitx5_engine_core_session_accept_frame(session, 2, 77, 77, 42, 42) },
        0
    );
    free_session(session);
}

#[test]
fn session_c_abi_handshake_rejections() {
    let session = new_session();
    // Session mismatch.
    assert_eq!(
        // SAFETY: `session` is a live test-owned handle for this synchronous ABI call.
        unsafe { fcitx5_engine_core_session_begin_hello(session, 1, 78, 77, 100, 100) },
        0
    );
    // Process mismatch.
    assert_eq!(
        // SAFETY: `session` remains a live test-owned handle for this synchronous ABI call.
        unsafe { fcitx5_engine_core_session_begin_hello(session, 1, 77, 77, 101, 100) },
        0
    );
    // Valid hello still possible after rejections.
    assert_eq!(
        // SAFETY: `session` remains a live test-owned handle for this synchronous ABI call.
        unsafe { fcitx5_engine_core_session_begin_hello(session, 1, 77, 77, 100, 100) },
        1
    );
    free_session(session);
}

#[test]
fn session_c_abi_fails_closed_on_null() {
    assert_eq!(
        // SAFETY: the ABI specifies a null session pointer as fail-closed and does not dereference it.
        unsafe {
            fcitx5_engine_core_session_begin_hello(std::ptr::null_mut(), 1, 77, 77, 100, 100)
        },
        0
    );
    assert_eq!(
        // SAFETY: the ABI specifies a null session pointer as fail-closed and does not dereference it.
        unsafe { fcitx5_engine_core_session_accept_frame(std::ptr::null_mut(), 1, 77, 77, 42, 42) },
        0
    );
    assert_eq!(
        // SAFETY: the ABI specifies a null session pointer as fail-closed and does not dereference it.
        unsafe { fcitx5_engine_core_session_complete_request(std::ptr::null_mut(), 1) },
        0
    );
}

#[test]
fn session_c_abi_complete_request_advances_last_id() {
    let session = new_session();
    assert_eq!(
        // SAFETY: `session` is a live test-owned handle for this synchronous ABI call.
        unsafe { fcitx5_engine_core_session_begin_hello(session, 1, 77, 77, 100, 100) },
        1
    );
    // Accepted but not completed: retryable.
    assert_eq!(
        // SAFETY: `session` remains a live test-owned handle for this synchronous ABI call.
        unsafe { fcitx5_engine_core_session_accept_frame(session, 2, 77, 77, 42, 42) },
        1
    );
    assert_eq!(
        // SAFETY: `session` remains a live test-owned handle for this synchronous ABI call.
        unsafe { fcitx5_engine_core_session_complete_request(session, 2) },
        1
    );
    // Now stale.
    assert_eq!(
        // SAFETY: `session` remains a live test-owned handle for this synchronous ABI call.
        unsafe { fcitx5_engine_core_session_accept_frame(session, 2, 77, 77, 42, 42) },
        0
    );
    free_session(session);
}

#[test]
fn snapshot_store_flat_c_abi_roundtrip() {
    // Builds a flat projection through the Rust arena, stores it through the
    // C ABI, takes it back, and verifies the returned projection matches.
    let ledger = fcitx5_engine_core_ledger_new();
    assert!(!ledger.is_null());
    let key = FcitxEngineContextKeyC {
        process_id: 11,
        connection_id: 22,
        context_id: 33,
    };
    let snapshot = crate::snapshot::EngineSnapshot {
        handled: true,
        preedit_caret_utf8: 3,
        composition_id: 9,
        revision: 5,
        selected_candidate: 1,
        candidate_page: 0,
        candidate_total: 2,
        candidate_visibility: 1,
        candidate_page_size: 2,
        candidate_bulk: false,
        candidate_end: true,
        delete_surrounding_text: false,
        delete_surrounding_offset: 0,
        delete_surrounding_size: 0,
        forward_key: false,
        forward_key_sym: 0,
        forward_key_states: 0,
        forward_key_code: 0,
        forward_key_release: false,
        caret_valid: true,
        caret_left: 10,
        caret_top: 20,
        caret_right: 12,
        caret_bottom: 42,
        caret_dpi: 96,
        popup_allowed: true,
        commit_utf8: b"ni".to_vec(),
        preedit_utf8: vec![0xe4, 0xbd, 0xa0],
        content_locale_utf8: b"zh-CN".to_vec(),
        candidates: vec![
            crate::snapshot::Candidate {
                id: 1,
                label: b"1".to_vec(),
                text: vec![0xe4, 0xbd, 0xa0],
                comment: Vec::new(),
            },
            crate::snapshot::Candidate {
                id: 2,
                label: b"2".to_vec(),
                text: vec![0xe5, 0xa5, 0xbd],
                comment: b"hao".to_vec(),
            },
        ],
    };
    let (arena, flat) = crate::snapshot::FlatSnapshotArena::build(&snapshot);
    // SAFETY: `ledger` is live; `key` and `flat` are aligned locals, and `arena` keeps every flat pointer valid.
    let put =
        unsafe { fcitx5_engine_core_snapshot_store_put_flat(ledger, &key, flat.revision, &flat) };
    assert_eq!(put, 0);
    // Keep the arena alive past the call: the put contract only needs it for
    // the call duration, but the take must still return owned data.
    // SAFETY: `ledger` is live and `key` is an aligned local valid for this synchronous ABI call.
    let taken = unsafe {
        fcitx5_engine_core_snapshot_store_take_flat(ledger, &key, flat.revision.wrapping_sub(1))
    };
    assert!(!taken.is_null());
    // SAFETY: non-null `taken` was returned by `take_flat` and points to initialized ledger-owned storage.
    let taken = unsafe { &*taken };
    assert_eq!(taken.handled, flat.handled);
    assert_eq!(taken.composition_id, flat.composition_id);
    assert_eq!(taken.revision, flat.revision);
    assert_eq!(taken.candidate_count, flat.candidate_count);
    // SAFETY: `taken.candidates` and count describe initialized ledger-owned records that outlive this borrow.
    let records = unsafe { std::slice::from_raw_parts(taken.candidates, taken.candidate_count) };
    assert_eq!(records.len(), 2);
    assert_eq!(records[1].id, 2);
    // SAFETY: `taken.commit` and length describe initialized ledger-owned bytes that outlive this borrow.
    let commit = unsafe { std::slice::from_raw_parts(taken.commit, taken.commit_len) };
    assert_eq!(commit, b"ni");
    let _ = arena;
    // SAFETY: ledger created by fcitx5_engine_core_ledger_new above.
    unsafe { fcitx5_engine_core_ledger_free(ledger) };
}
