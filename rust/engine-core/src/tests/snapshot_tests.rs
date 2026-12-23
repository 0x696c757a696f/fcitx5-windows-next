#![forbid(unsafe_code)]

//! The canonical snapshot and its pending store.

use super::super::snapshot::{Candidate, EngineSnapshot, FlatSnapshotArena};
use super::super::ContextLedger;

pub(super) fn sample() -> EngineSnapshot {
    EngineSnapshot {
        handled: true,
        preedit_caret_utf8: 2,
        composition_id: 7,
        revision: 4,
        selected_candidate: 1,
        candidate_page: 0,
        candidate_total: 2,
        candidate_visibility: 1,
        candidate_page_size: 2,
        candidate_bulk: false,
        candidate_end: true,
        delete_surrounding_text: true,
        delete_surrounding_offset: -1,
        delete_surrounding_size: 2,
        forward_key: true,
        forward_key_sym: 0x1234,
        forward_key_states: 0x7,
        forward_key_code: 42,
        forward_key_release: false,
        caret_valid: true,
        caret_left: -100,
        caret_top: 200,
        caret_right: -98,
        caret_bottom: 222,
        caret_dpi: 144,
        popup_allowed: true,
        commit_utf8: b"hi".to_vec(),
        preedit_utf8: vec![0xe4, 0xbd, 0xa0],
        content_locale_utf8: b"zh-CN".to_vec(),
        candidates: vec![Candidate {
            id: (7 << 8) | 1,
            label: b"1".to_vec(),
            text: vec![0xe4, 0xbd, 0xa0],
            comment: vec![0x6e, 0xc7, 0x90],
        }],
    }
}

#[test]
fn snapshot_flat_projection_roundtrip_fields() {
    let snapshot = sample();
    let (arena, flat) = FlatSnapshotArena::build(&snapshot);
    // The projection exposes the same scalar fields.
    assert_eq!(flat.handled, 1);
    assert_eq!(flat.composition_id, snapshot.composition_id);
    assert_eq!(flat.revision, snapshot.revision);
    assert_eq!(flat.candidate_page_size, snapshot.candidate_page_size);
    assert_eq!(flat.candidate_bulk, 0);
    assert_eq!(flat.candidate_end, 1);
    assert_eq!(flat.caret_dpi, snapshot.caret_dpi);
    assert_eq!(flat.candidate_count, snapshot.candidates.len());
    // The arena stores exactly the referenced payloads, in order:
    // commit, preedit, content locale, then per-candidate triples.
    let buffers: Vec<&[u8]> = arena.stored_buffers().collect();
    assert_eq!(buffers[0], snapshot.commit_utf8.as_slice());
    assert_eq!(buffers[1], snapshot.preedit_utf8.as_slice());
    assert_eq!(buffers[2], snapshot.content_locale_utf8.as_slice());
    assert_eq!(buffers[3], snapshot.candidates[0].label.as_slice());
    assert_eq!(buffers[4], snapshot.candidates[0].text.as_slice());
    assert_eq!(flat.commit_len, buffers[0].len());
    assert_eq!(flat.candidate_count, 1);
    drop(arena);
}

#[test]
fn snapshot_flat_projection_empty_strings_and_candidates() {
    let mut snapshot = sample();
    snapshot.commit_utf8.clear();
    snapshot.candidates.clear();
    let (arena, flat) = FlatSnapshotArena::build(&snapshot);
    assert_eq!(flat.commit_len, 0);
    assert_eq!(flat.candidate_count, 0);
    assert_eq!(arena.stored_buffers().count(), 3);
    drop(arena);
}

#[test]
fn pending_store_put_take_revision_ordering() {
    let mut ledger = ContextLedger::new();
    let key = super::key_a();
    assert!(ledger.snapshot_take(key, 0).is_none());
    // put with revision 5.
    ledger.snapshot_put(key, 5, sample());
    // Request revision >= stored revision is rejected.
    assert!(ledger.snapshot_take(key, 5).is_none());
    assert!(ledger.snapshot_take(key, 6).is_none());
    // Strictly older request revision takes and removes the entry.
    let taken = ledger
        .snapshot_take(key, 4)
        .expect("stale request must take");
    assert_eq!(taken.revision, 4);
    assert!(ledger.snapshot_take(key, 4).is_none());
}

#[test]
fn pending_store_forget_clears() {
    let mut ledger = ContextLedger::new();
    let key = super::key_b();
    ledger.snapshot_put(key, 1, sample());
    ledger.forget(key);
    assert!(ledger.snapshot_take(key, 0).is_none());
}
