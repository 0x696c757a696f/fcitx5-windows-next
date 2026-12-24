#![forbid(unsafe_code)]

use super::{
    classify_input_method_switch, CaretRect, ContextKey, ContextLedger, ImSwitchAction,
    LedgerError, KEY_SYM_ALT_L, KEY_SYM_CONTROL_L, KEY_SYM_NONE, KEY_SYM_SHIFT_L, KEY_SYM_SPACE,
};

fn key_a() -> ContextKey {
    ContextKey::new(100, 1, 7)
}

fn key_b() -> ContextKey {
    ContextKey::new(200, 2, 9)
}

#[test]
fn new_ledger_reports_zero_state() {
    let ledger = ContextLedger::new();
    assert_eq!(ledger.revision_of(key_a()), 0);
    assert_eq!(ledger.composition_of(key_a()), 0);
}

#[test]
fn begin_key_accepts_unknown_context_at_zero() {
    let ledger = ContextLedger::new();
    assert!(ledger.begin_key(key_a(), 0, 0).is_ok());
}

#[test]
fn begin_key_rejects_stale_metadata() {
    let ledger = ContextLedger::new();
    assert_eq!(
        ledger.begin_key(key_a(), 1, 0),
        Err(LedgerError::StaleState)
    );
    assert_eq!(
        ledger.begin_key(key_a(), 0, 1),
        Err(LedgerError::StaleState)
    );
}

#[test]
fn end_result_allocates_composition_on_first_content() {
    let mut ledger = ContextLedger::new();
    let (composition, revision) = ledger.end_result(key_a(), true);
    assert_eq!(composition, 1);
    assert_eq!(revision, 1);
    assert_eq!(ledger.composition_of(key_a()), 1);
    assert_eq!(ledger.revision_of(key_a()), 1);
}

#[test]
fn end_result_keeps_composition_while_content_active() {
    let mut ledger = ContextLedger::new();
    let (first, _) = ledger.end_result(key_a(), true);
    assert_eq!(first, 1);
    let (second, revision) = ledger.end_result(key_a(), true);
    assert_eq!(second, 1);
    assert_eq!(revision, 2);
}

#[test]
fn end_result_resets_composition_without_content() {
    let mut ledger = ContextLedger::new();
    let (_, _) = ledger.end_result(key_a(), true);
    let (composition, revision) = ledger.end_result(key_a(), false);
    assert_eq!(composition, 0);
    assert_eq!(revision, 2);
    // Next content allocates a fresh composition id.
    let (composition, revision) = ledger.end_result(key_a(), true);
    assert_eq!(composition, 2);
    assert_eq!(revision, 3);
}

#[test]
fn end_result_increments_revision_even_without_content() {
    let mut ledger = ContextLedger::new();
    let (_, revision) = ledger.end_result(key_a(), false);
    assert_eq!(revision, 1);
    let (_, revision) = ledger.end_result(key_a(), false);
    assert_eq!(revision, 2);
}

#[test]
fn begin_key_follows_end_result_state() {
    let mut ledger = ContextLedger::new();
    let (composition, revision) = ledger.end_result(key_a(), true);
    assert!(ledger.begin_key(key_a(), revision, composition).is_ok());
    // Pre-result metadata is now stale.
    assert_eq!(
        ledger.begin_key(key_a(), 0, 0),
        Err(LedgerError::StaleState)
    );
}

#[test]
fn select_candidate_accepts_encoded_candidate() {
    let mut ledger = ContextLedger::new();
    let (composition, revision) = ledger.end_result(key_a(), true);
    // candidate id = (composition << 8) | (index + 1)
    let candidate_id = (composition << 8) | 1;
    assert!(ledger
        .select_candidate(key_a(), revision, composition, candidate_id)
        .is_ok());
}

#[test]
fn select_candidate_rejects_zero_id() {
    let mut ledger = ContextLedger::new();
    let (composition, revision) = ledger.end_result(key_a(), true);
    assert_eq!(
        ledger.select_candidate(key_a(), revision, composition, 0),
        Err(LedgerError::InvalidCandidate)
    );
}

#[test]
fn select_candidate_rejects_wrong_composition_bits() {
    let mut ledger = ContextLedger::new();
    let (composition, revision) = ledger.end_result(key_a(), true);
    let wrong = (composition.wrapping_add(1) << 8) | 1;
    assert_eq!(
        ledger.select_candidate(key_a(), revision, composition, wrong),
        Err(LedgerError::InvalidCandidate)
    );
}

#[test]
fn select_candidate_rejects_stale_metadata() {
    let mut ledger = ContextLedger::new();
    let (composition, _) = ledger.end_result(key_a(), true);
    assert_eq!(
        ledger.select_candidate(key_a(), 0, composition, (composition << 8) | 1),
        Err(LedgerError::StaleState)
    );
}

#[test]
fn forget_resets_context_state() {
    let mut ledger = ContextLedger::new();
    let (_, _) = ledger.end_result(key_a(), true);
    ledger.forget(key_a());
    assert_eq!(ledger.revision_of(key_a()), 0);
    assert_eq!(ledger.composition_of(key_a()), 0);
    assert!(ledger.begin_key(key_a(), 0, 0).is_ok());
}

#[test]
fn contexts_are_isolated() {
    let mut ledger = ContextLedger::new();
    let (composition_a, revision_a) = ledger.end_result(key_a(), true);
    let (composition_b, revision_b) = ledger.end_result(key_b(), true);
    assert_eq!(composition_a, 1);
    assert_eq!(composition_b, 2);
    assert_eq!(revision_a, 1);
    assert_eq!(revision_b, 1);
    // key_a state does not affect key_b.
    assert!(ledger.begin_key(key_b(), revision_b, composition_b).is_ok());
}

#[test]
fn composition_allocation_wraps_and_skips_zero() {
    let mut ledger = ContextLedger::new();
    ledger.next_composition_id = u64::MAX;
    let (composition, _) = ledger.end_result(key_a(), true);
    assert_eq!(composition, u64::MAX);
    // Second allocation wraps: id 0 is reserved and skipped.
    let (composition, _) = ledger.end_result(key_a(), false);
    assert_eq!(composition, 0);
    let (composition, _) = ledger.end_result(key_a(), true);
    assert_eq!(composition, 1);
    assert_eq!(ledger.next_composition_id, 2);
}

// ---------------------------------------------------------------------------
// E2 extension: per-context product state maps
// ---------------------------------------------------------------------------

#[test]
fn caret_set_get_roundtrip() {
    let mut ledger = ContextLedger::new();
    assert_eq!(ledger.caret(key_a()), None);
    let caret = CaretRect {
        valid: 1,
        left: -100,
        top: 200,
        right: -98,
        bottom: 222,
        dpi: 144,
    };
    ledger.set_caret(key_a(), caret);
    assert_eq!(ledger.caret(key_a()), Some(caret));
    // Contexts are isolated.
    assert_eq!(ledger.caret(key_b()), None);
    ledger.forget(key_a());
    assert_eq!(ledger.caret(key_a()), None);
}

#[test]
fn popup_allowed_set_get_roundtrip() {
    let mut ledger = ContextLedger::new();
    assert_eq!(ledger.popup_allowed(key_a()), None);
    ledger.set_popup_allowed(key_a(), false);
    assert_eq!(ledger.popup_allowed(key_a()), Some(false));
    ledger.set_popup_allowed(key_a(), true);
    assert_eq!(ledger.popup_allowed(key_a()), Some(true));
    ledger.forget(key_a());
    assert_eq!(ledger.popup_allowed(key_a()), None);
}

#[test]
fn selected_override_set_query_clear() {
    let mut ledger = ContextLedger::new();
    assert_eq!(ledger.selected_override(key_a()), None);
    ledger.set_selected_override(key_a(), 3);
    assert_eq!(ledger.selected_override(key_a()), Some(3));
    // A stored Some(0) is still reported as present (C++ `found->second`
    // semantics: the optional is engaged even when the value is 0).
    ledger.set_selected_override(key_a(), 0);
    assert_eq!(ledger.selected_override(key_a()), Some(0));
    ledger.clear_selected_override(key_a());
    assert_eq!(ledger.selected_override(key_a()), None);
    // forget also clears the override.
    ledger.set_selected_override(key_a(), 7);
    ledger.forget(key_a());
    assert_eq!(ledger.selected_override(key_a()), None);
}

#[test]
fn input_method_overridden_default_false() {
    let mut ledger = ContextLedger::new();
    assert!(!ledger.input_method_overridden(key_a()));
    ledger.set_input_method_overridden(key_a(), true);
    assert!(ledger.input_method_overridden(key_a()));
    ledger.set_input_method_overridden(key_a(), false);
    assert!(!ledger.input_method_overridden(key_a()));
    ledger.forget(key_a());
    assert!(!ledger.input_method_overridden(key_a()));
}

#[test]
fn product_state_maps_survive_ledger_lifecycle() {
    let mut ledger = ContextLedger::new();
    let (composition, revision) = ledger.end_result(key_a(), true);
    let caret = CaretRect {
        valid: 0,
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
        dpi: 96,
    };
    ledger.set_caret(key_a(), caret);
    ledger.set_popup_allowed(key_a(), true);
    ledger.set_selected_override(key_a(), 2);
    ledger.set_input_method_overridden(key_a(), true);
    // Ledger state and product state coexist per context.
    assert_eq!(ledger.revision_of(key_a()), revision);
    assert_eq!(ledger.composition_of(key_a()), composition);
    assert_eq!(ledger.caret(key_a()), Some(caret));
    assert_eq!(ledger.popup_allowed(key_a()), Some(true));
    assert_eq!(ledger.selected_override(key_a()), Some(2));
    assert!(ledger.input_method_overridden(key_a()));
}

// ---------------------------------------------------------------------------
// E3: input-method switch hotkey decision corpus
// ---------------------------------------------------------------------------

const TOGGLE: &str = "Ctrl+Space";
const NEXT: &str = "Ctrl+Shift";

fn classify(ctrl: bool, shift: bool, alt: bool, sym: u32) -> Option<ImSwitchAction> {
    classify_input_method_switch(ctrl, shift, alt, sym, Some(TOGGLE), Some(NEXT))
}

#[test]
fn ctrl_space_toggles() {
    assert_eq!(
        classify(true, false, false, KEY_SYM_SPACE),
        Some(ImSwitchAction::Toggle)
    );
}

#[test]
fn ctrl_shift_nexts() {
    assert_eq!(
        classify(true, true, false, KEY_SYM_SHIFT_L),
        Some(ImSwitchAction::Next)
    );
}

#[test]
fn ctrl_shift_space_toggles() {
    // "Ctrl+Shift+Space" is the default toggle string; the decision matches
    // the toggle hotkey before the next hotkey.
    assert_eq!(
        classify_input_method_switch(
            true,
            true,
            false,
            KEY_SYM_SPACE,
            Some("Ctrl+Shift+Space"),
            Some(NEXT)
        ),
        Some(ImSwitchAction::Toggle)
    );
}

#[test]
fn alt_shift_toggles() {
    assert_eq!(
        classify_input_method_switch(
            false,
            true,
            true,
            KEY_SYM_SHIFT_L,
            Some("Alt+Shift"),
            Some(NEXT)
        ),
        Some(ImSwitchAction::Toggle)
    );
}

#[test]
fn modifier_combinations_do_not_match() {
    // Shift+Space without Ctrl: not a hotkey.
    assert_eq!(classify(false, true, false, KEY_SYM_SPACE), None);
    // Ctrl+Alt+Space: Alt disqualifies Ctrl+Space.
    assert_eq!(classify(true, false, true, KEY_SYM_SPACE), None);
    // Shift_L with only Ctrl (no Shift): not Ctrl+Shift.
    assert_eq!(classify(true, false, false, KEY_SYM_SHIFT_L), None);
    // Shift_L with only Shift (no Ctrl/Alt): nothing.
    assert_eq!(classify(false, true, false, KEY_SYM_SHIFT_L), None);
}

#[test]
fn ordinary_keys_never_match_hotkeys() {
    assert_eq!(classify(true, false, false, 0x41), None);
    assert_eq!(classify(true, false, false, KEY_SYM_CONTROL_L), None);
    assert_eq!(classify(false, false, true, KEY_SYM_ALT_L), None);
}

#[test]
fn none_keysym_never_matches() {
    assert_eq!(classify(true, false, false, KEY_SYM_NONE), None);
    assert_eq!(
        classify_input_method_switch(true, false, false, KEY_SYM_NONE, Some(TOGGLE), Some(NEXT)),
        None
    );
}

#[test]
fn unconfigured_hotkeys_do_not_match() {
    assert_eq!(
        classify_input_method_switch(true, false, false, KEY_SYM_SPACE, None, Some(NEXT)),
        None
    );
    assert_eq!(
        classify_input_method_switch(true, false, false, KEY_SYM_SPACE, Some(TOGGLE), None),
        Some(ImSwitchAction::Toggle)
    );
    assert_eq!(
        classify_input_method_switch(true, false, false, KEY_SYM_SPACE, None, None),
        None
    );
}

#[test]
fn unknown_hotkey_string_never_matches() {
    assert_eq!(
        classify_input_method_switch(
            true,
            false,
            false,
            KEY_SYM_SPACE,
            Some("F11"),
            Some("Ctrl+Shift")
        ),
        None
    );
}

#[test]
fn toggle_wins_when_both_hotkeys_identical() {
    assert_eq!(
        classify_input_method_switch(
            true,
            false,
            false,
            KEY_SYM_SPACE,
            Some(TOGGLE),
            Some(TOGGLE)
        ),
        Some(ImSwitchAction::Toggle)
    );
}

// ---------------------------------------------------------------------------
// E3-3: surrounding-text and input-method-selection decision corpus
// ---------------------------------------------------------------------------

use super::{
    decide_input_method_selection, decide_surrounding_text, InputMethodSelection,
    SurroundingTextAction, SurroundingTextDecision,
};

#[test]
fn surrounding_text_valid_sets() {
    assert_eq!(
        decide_surrounding_text(true, false),
        SurroundingTextDecision {
            action: SurroundingTextAction::Set,
            update: true,
        }
    );
    assert_eq!(
        decide_surrounding_text(true, true),
        SurroundingTextDecision {
            action: SurroundingTextAction::Set,
            update: true,
        }
    );
}

#[test]
fn surrounding_text_invalid_with_valid_state_invalidates_and_updates() {
    assert_eq!(
        decide_surrounding_text(false, true),
        SurroundingTextDecision {
            action: SurroundingTextAction::Invalidate,
            update: true,
        }
    );
}

#[test]
fn surrounding_text_invalid_with_invalid_state_invalidates_without_update() {
    assert_eq!(
        decide_surrounding_text(false, false),
        SurroundingTextDecision {
            action: SurroundingTextAction::Invalidate,
            update: false,
        }
    );
}

fn select(
    has_request: bool,
    request_valid: bool,
    default_valid: bool,
    default_nonempty: bool,
    current_eq_request: bool,
    current_eq_default: bool,
    overridden: bool,
) -> InputMethodSelection {
    decide_input_method_selection(
        has_request,
        request_valid,
        default_valid,
        default_nonempty,
        current_eq_request,
        current_eq_default,
        overridden,
    )
}

#[test]
fn im_selection_valid_request_wins() {
    // request valid + current differs -> SelectRequest.
    assert_eq!(
        select(true, true, true, true, false, false, false),
        InputMethodSelection::SelectRequest
    );
}

#[test]
fn im_selection_falls_back_to_default() {
    // request empty -> default valid + differs -> SelectDefault.
    assert_eq!(
        select(false, false, true, true, false, false, false),
        InputMethodSelection::SelectDefault
    );
}

#[test]
fn im_selection_no_change_when_current_matches() {
    // request valid but current already equals it.
    assert_eq!(
        select(true, true, true, true, true, false, false),
        InputMethodSelection::NoChange
    );
    // default valid and current already equals it.
    assert_eq!(
        select(false, false, true, true, false, true, false),
        InputMethodSelection::NoChange
    );
}

#[test]
fn im_selection_respects_override_marker() {
    // overridden -> no switch even when everything else matches.
    assert_eq!(
        select(true, true, true, true, false, false, true),
        InputMethodSelection::NoChange
    );
}

#[test]
fn im_selection_rejects_invalid_selected() {
    // request provided but invalid -> falls to default; default invalid too.
    assert_eq!(
        select(true, false, false, true, false, false, false),
        InputMethodSelection::NoChange
    );
    // request valid but default invalid when request empty.
    assert_eq!(
        select(false, false, false, true, false, false, false),
        InputMethodSelection::NoChange
    );
}

#[test]
fn im_selection_rejects_empty_default() {
    assert_eq!(
        select(false, false, true, false, false, false, false),
        InputMethodSelection::NoChange
    );
}

#[test]
fn im_selection_ignores_invalid_request_but_uses_default() {
    // has_request but entry(request) invalid -> use default (valid + differs).
    assert_eq!(
        select(true, false, true, true, false, false, false),
        InputMethodSelection::SelectDefault
    );
}

// ---------------------------------------------------------------------------
// E4: engine epoch
// ---------------------------------------------------------------------------

use super::{generate_engine_epoch, validate_engine_epoch};

#[test]
fn engine_epoch_generation_is_plausible_filetime() {
    let epoch = generate_engine_epoch();
    // FILETIME for 2026 is ~1.34e17 (100ns since 1601); assert magnitude.
    assert!(epoch > 130_000_000_000_000_000, "epoch too small: {epoch}");
    assert!(epoch < 140_000_000_000_000_000, "epoch too large: {epoch}");
}

#[test]
fn engine_epoch_generation_monotonic_enough() {
    let first = generate_engine_epoch();
    let second = generate_engine_epoch();
    assert!(second >= first);
}

#[test]
fn engine_epoch_validation_matches() {
    assert!(validate_engine_epoch(42, 42));
    assert!(!validate_engine_epoch(41, 42));
    assert!(!validate_engine_epoch(42, 43));
}

// ---------------------------------------------------------------------------
// E4-2: request sequence and deadline policy
// ---------------------------------------------------------------------------

use super::{accept_frame_sequence, key_request_timeout_ms};

#[test]
fn frame_sequence_accepts_strictly_newer_ids() {
    assert!(accept_frame_sequence(1, 0));
    assert!(accept_frame_sequence(10, 5));
    assert!(!accept_frame_sequence(0, 0)); // duplicate rejected
    assert!(!accept_frame_sequence(5, 5));
    assert!(!accept_frame_sequence(4, 5)); // stale rejected
}

#[test]
fn key_request_timeout_policy() {
    // Cold context (revision 0) gets the widened first-context deadline.
    assert_eq!(key_request_timeout_ms(0, 0x41, 0, false), 7500);
    // Warm keys get the tight input deadline shared with the IPC client.
    assert_eq!(key_request_timeout_ms(1, 0x41, 0, false), 250);
    assert_eq!(
        key_request_timeout_ms(42, 0x41, fcitx5_protocol_core::KEY_FLAG_SHIFT, false),
        250
    );
    // A switch hotkey may have to load the next input method first.
    let control = fcitx5_protocol_core::KEY_FLAG_CONTROL;
    assert_eq!(key_request_timeout_ms(42, 0x10, 0, false), 2000);
    assert_eq!(key_request_timeout_ms(42, 0x20, control, false), 2000);
    // So does the first key after it, and only that one.
    let mut session = super::session::ConnectionSession::new();
    assert_eq!(session.key_timeout_ms(42, 0x41, 0), 250);
    assert_eq!(session.key_timeout_ms(42, 0x10, control), 2000);
    assert_eq!(session.key_timeout_ms(43, 0x41, 0), 2000);
    assert_eq!(session.key_timeout_ms(44, 0x41, 0), 250);
    // Space alone and shortcuts of the application are not switch hotkeys.
    assert_eq!(key_request_timeout_ms(42, 0x20, 0, false), 250);
    assert_eq!(key_request_timeout_ms(42, 0x43, control, false), 250);
}

// ---------------------------------------------------------------------------
// E4-3: per-connection session state
// ---------------------------------------------------------------------------

use super::session::ConnectionSession;

#[test]
fn session_hello_accepts_valid_first_request() {
    let mut session = ConnectionSession::new();
    assert!(session.begin_hello(1, 77, 77, 100, 100));
    // The hello request id is now the last accepted id; the next frame with a
    // matching epoch/session and a strictly newer id is accepted.
    assert!(session.accept_frame(2, 77, 77, 42, 42));
}

#[test]
fn session_hello_rejects_repeat_handshake() {
    let mut session = ConnectionSession::new();
    assert!(session.begin_hello(1, 77, 77, 100, 100));
    assert!(!session.begin_hello(2, 77, 77, 100, 100));
}

#[test]
fn session_hello_rejects_session_mismatch() {
    let mut session = ConnectionSession::new();
    assert!(!session.begin_hello(1, 78, 77, 100, 100)); // frame session differs
    assert!(!session.begin_hello(1, 77, 78, 100, 100)); // client session differs
}

#[test]
fn session_hello_rejects_process_mismatch() {
    let mut session = ConnectionSession::new();
    assert!(!session.begin_hello(1, 77, 77, 101, 100));
}

#[test]
fn session_hello_rejects_stale_request_id() {
    let mut session = ConnectionSession::new();
    assert!(session.begin_hello(5, 77, 77, 100, 100));
    assert!(!session.begin_hello(5, 77, 77, 100, 100)); // duplicate
    assert!(!session.begin_hello(4, 77, 77, 100, 100)); // stale
}

#[test]
fn session_accept_frame_requires_handshake() {
    let session = ConnectionSession::new();
    assert!(!session.accept_frame(1, 77, 77, 42, 42));
}

#[test]
fn session_accept_frame_checks_epoch_and_session() {
    let mut session = ConnectionSession::new();
    assert!(session.begin_hello(1, 77, 77, 100, 100));
    assert!(!session.accept_frame(2, 77, 77, 43, 42)); // epoch mismatch
    assert!(!session.accept_frame(2, 78, 77, 42, 42)); // session mismatch
    assert!(session.accept_frame(2, 77, 77, 42, 42));
}

#[test]
fn session_accept_frame_rejects_stale_after_complete() {
    let mut session = ConnectionSession::new();
    assert!(session.begin_hello(1, 77, 77, 100, 100));
    assert!(session.accept_frame(3, 77, 77, 42, 42));
    // Accepted but not completed yet: retryable (mirrors a dropped request).
    assert!(session.accept_frame(3, 77, 77, 42, 42));
    session.complete_request(3);
    assert!(!session.accept_frame(3, 77, 77, 42, 42)); // duplicate
    assert!(!session.accept_frame(2, 77, 77, 42, 42)); // stale
    assert!(session.accept_frame(4, 77, 77, 42, 42));
}

#[test]
fn session_complete_request_advances_last_accepted_id() {
    let mut session = ConnectionSession::new();
    assert!(session.begin_hello(1, 77, 77, 100, 100));
    // A frame can be accepted but never completed (dropped) without advancing
    // the last accepted id, so its id can be retried.
    assert!(session.accept_frame(2, 77, 77, 42, 42));
    assert!(session.accept_frame(2, 77, 77, 42, 42)); // still accepted (not completed)
    session.complete_request(2);
    assert!(!session.accept_frame(2, 77, 77, 42, 42)); // now stale
    assert!(session.accept_frame(3, 77, 77, 42, 42));
}

// ---------------------------------------------------------------------------
// E5-1: snapshot/status canonicalization
// ---------------------------------------------------------------------------

use super::{content_locale_for_input_method, status_short_label, ContentLocale};

#[test]
fn content_locale_maps_input_method_families() {
    assert_eq!(content_locale_for_input_method("mozc"), ContentLocale::JaJp);
    assert_eq!(
        content_locale_for_input_method("mozcjp"),
        ContentLocale::JaJp
    );
    assert_eq!(
        content_locale_for_input_method("hangul"),
        ContentLocale::KoKr
    );
    assert_eq!(
        content_locale_for_input_method("keyboard-us"),
        ContentLocale::EnUs
    );
    assert_eq!(content_locale_for_input_method("rime"), ContentLocale::ZhCn);
    assert_eq!(
        content_locale_for_input_method("pinyin"),
        ContentLocale::ZhCn
    );
    assert_eq!(
        content_locale_for_input_method("libime"),
        ContentLocale::ZhCn
    );
    assert_eq!(
        content_locale_for_input_method("libime-pinyin"),
        ContentLocale::ZhCn
    );
    assert_eq!(
        content_locale_for_input_method("unknown"),
        ContentLocale::None
    );
    assert_eq!(content_locale_for_input_method(""), ContentLocale::None);
}

#[test]
fn status_short_label_ascii_pair_or_first_code_point() {
    assert_eq!(status_short_label(b""), b"");
    assert_eq!(status_short_label(b"ab"), b"ab");
    assert_eq!(status_short_label(b"abc"), b"ab");
    assert_eq!(status_short_label("中文".as_bytes()), "中".as_bytes());
    // Mixed leading ASCII then multibyte: the ASCII lead is one code point.
    assert_eq!(status_short_label(b"a\xe4\xb8\xad"), b"a");
    // Non-ASCII lead: first code point (3-byte).
    assert_eq!(status_short_label("中".as_bytes()), "中".as_bytes());
    // Overlong (invalid UTF-8) lead is still classified by the leading byte.
    assert_eq!(status_short_label(b"\xc0\x80"), b"\xc0\x80");
    assert_eq!(status_short_label("🌟晨星".as_bytes()), "晨".as_bytes());
    assert_eq!(status_short_label("★ ab".as_bytes()), b"ab");
    assert_eq!(status_short_label("🌟".as_bytes()), "🌟".as_bytes());
}

// ---------------------------------------------------------------------------
// E5-2: snapshot DTO limits validation
// ---------------------------------------------------------------------------

use super::{validate_snapshot, SnapshotFacts};

fn facts() -> SnapshotFacts {
    SnapshotFacts {
        commit_utf8_len: 3,
        preedit_utf8_len: 2,
        candidate_count: 5,
        candidate_label_len_max: 1,
        candidate_text_len_max: 4,
        candidate_comment_len_max: 8,
        content_locale_utf8_len: 5,
    }
}

#[test]
fn snapshot_validation_accepts_normal_facts() {
    assert!(validate_snapshot(&facts()));
}

#[test]
fn snapshot_validation_rejects_oversized_fields() {
    let mut f = facts();
    f.commit_utf8_len = 16 * 1024 + 1;
    assert!(!validate_snapshot(&f));
    f = facts();
    f.preedit_utf8_len = 16 * 1024 + 1;
    assert!(!validate_snapshot(&f));
    f = facts();
    f.candidate_count = 129;
    assert!(!validate_snapshot(&f));
    f = facts();
    f.candidate_label_len_max = 4097;
    assert!(!validate_snapshot(&f));
    f = facts();
    f.candidate_text_len_max = 4097;
    assert!(!validate_snapshot(&f));
    f = facts();
    f.candidate_comment_len_max = 4097;
    assert!(!validate_snapshot(&f));
    f = facts();
    f.content_locale_utf8_len = 36;
    assert!(!validate_snapshot(&f));
}

#[test]
fn snapshot_validation_accepts_boundary_values() {
    let mut f = facts();
    f.commit_utf8_len = 16 * 1024;
    f.preedit_utf8_len = 16 * 1024;
    f.candidate_count = 128;
    f.candidate_label_len_max = 4096;
    f.candidate_text_len_max = 4096;
    f.candidate_comment_len_max = 4096;
    f.content_locale_utf8_len = 35;
    assert!(validate_snapshot(&f));
}

// ---------------------------------------------------------------------------
// E6: scroll label offset canonicalization
// ---------------------------------------------------------------------------

use super::navigation::scroll_label_offset;

#[test]
fn scroll_label_offset_vertical_uses_column_row() {
    // Vertical: column_selection_row(4, 7, 5, 20): 4/5=0, 7/5=1 -> different
    // rows -> None.
    assert_eq!(scroll_label_offset(true, 4, 7, 5, 20), None);
    // Same row: column_selection_row(4, 2, 5, 20): 4/5=0, 2/5=0 -> 2%5=2.
    assert_eq!(scroll_label_offset(true, 4, 2, 5, 20), Some(2));
}

#[test]
fn scroll_label_offset_horizontal_uses_row_column() {
    // Horizontal: row_selection_column(4, 6, 5, 20): 4/5=0, 6/5=1 -> None.
    assert_eq!(scroll_label_offset(false, 4, 6, 5, 20), None);
    // Same row: row_selection_column(4, 1, 5, 20) -> 1%5=1.
    assert_eq!(scroll_label_offset(false, 4, 1, 5, 20), Some(1));
}

#[test]
fn shift_tap_toggles_only_when_configured() {
    assert_eq!(
        classify_input_method_switch(
            false,
            true,
            false,
            KEY_SYM_SHIFT_L,
            Some("Shift"),
            Some(NEXT)
        ),
        Some(ImSwitchAction::Toggle)
    );
    assert_eq!(
        classify_input_method_switch(true, true, false, KEY_SYM_SHIFT_L, Some("Shift"), None),
        None
    );
    assert_eq!(
        classify_input_method_switch(
            false,
            true,
            false,
            KEY_SYM_SHIFT_L,
            Some("Ctrl+Space"),
            Some("Ctrl+Shift")
        ),
        None
    );
}

#[path = "tests/handle_tests.rs"]
mod handle_tests;
#[path = "tests/navigation_tests.rs"]
mod navigation_tests;
#[path = "tests/snapshot_tests.rs"]
mod snapshot_tests;
