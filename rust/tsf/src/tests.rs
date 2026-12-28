#![deny(unsafe_op_in_unsafe_fn)]

use super::*;
use windows::Win32::Foundation::S_FALSE;
use windows::Win32::UI::TextServices::{
    IS_CHAT, IS_DEFAULT, IS_EMAIL_SMTPEMAILADDRESS, IS_NUMBER, IS_SEARCH, IS_URL,
};

// Tests that hold COM objects or read the module reference count share
// process-wide state, so they must not run concurrently.
static MODULE_STATE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock_module_state() -> std::sync::MutexGuard<'static, ()> {
    MODULE_STATE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[test]
fn panic_boundary_converts_unwind_to_hresult() {
    let result = panic_to_hresult(|| panic!("forced TSF panic boundary regression"));
    assert_eq!(result, E_UNEXPECTED);
}

#[test]
fn sensitive_input_scope_policy_matches_frozen_cpp_contract() {
    for scope in [
        IS_PASSWORD,
        IS_PRIVATE,
        IS_NUMERIC_PASSWORD,
        IS_NUMERIC_PIN,
        IS_ALPHANUMERIC_PIN,
        IS_ALPHANUMERIC_PIN_SET,
    ] {
        assert!(is_sensitive_input_scope(scope));
    }
    for scope in [
        IS_DEFAULT,
        IS_URL,
        IS_EMAIL_SMTPEMAILADDRESS,
        IS_CHAT,
        IS_NUMBER,
        IS_SEARCH,
    ] {
        assert!(!is_sensitive_input_scope(scope));
    }
}

#[test]
fn key_filter_accepts_text_and_candidate_navigation_keys() {
    for key in [
        b'N' as u16,
        b'2' as u16,
        VK_BACK.0,
        VK_SPACE.0,
        VK_RETURN.0,
        VK_LEFT.0,
        VK_RIGHT.0,
        VK_UP.0,
        VK_DOWN.0,
        VK_PRIOR.0,
        VK_NEXT.0,
        VK_HOME.0,
        VK_END.0,
        VK_OEM_PLUS.0,
        VK_OEM_MINUS.0,
        VK_OEM_COMMA.0,
        VK_OEM_PERIOD.0,
        VK_OEM_1.0,
        VK_OEM_4.0,
        VK_OEM_6.0,
        VK_OEM_7.0,
        VK_OEM_2.0,
        VK_OEM_3.0,
        VK_OEM_5.0,
        VK_OEM_102.0,
    ] {
        assert!(is_text_or_candidate_key(key));
    }
    assert!(!is_text_or_candidate_key(VK_CONTROL.0));
    assert!(!is_text_or_candidate_key(VK_MENU.0));
    assert!(!is_text_or_candidate_key(VK_ESCAPE.0));
}

#[test]
fn navigation_keys_are_text_keys_but_letters_and_space_are_not_navigation() {
    for key in [
        VK_RETURN.0,
        VK_LEFT.0,
        VK_RIGHT.0,
        VK_UP.0,
        VK_DOWN.0,
        VK_PRIOR.0,
        VK_NEXT.0,
        VK_HOME.0,
        VK_END.0,
    ] {
        assert!(is_navigation_key(key));
        assert!(is_text_or_candidate_key(key));
    }
    for key in [
        b'N' as u16,
        b'2' as u16,
        VK_SPACE.0,
        VK_BACK.0,
        VK_OEM_COMMA.0,
    ] {
        assert!(!is_navigation_key(key));
    }
}

#[test]
fn numpad_keys_reach_the_engine_only_during_a_composition() {
    for key in [
        VK_NUMPAD0.0,
        VK_NUMPAD9.0,
        VK_DECIMAL.0,
        VK_ADD.0,
        VK_DIVIDE.0,
    ] {
        assert!(is_numpad_key(key));
        assert!(is_composition_only_key(key));
        assert!(!is_text_or_candidate_key(key));
    }
    assert!(!is_numpad_key(b'1' as u16));
}

#[test]
fn escape_tab_and_delete_reach_the_engine_only_during_a_composition() {
    for key in [VK_ESCAPE.0, VK_TAB.0, VK_DELETE.0] {
        assert!(is_composition_only_key(key));
        assert!(!is_text_or_candidate_key(key));
    }
    assert!(!is_composition_only_key(b'A' as u16));
}

#[test]
fn only_switch_chords_are_held_for_release() {
    let ctrl = protocol::KEY_FLAG_CONTROL;
    let shift = protocol::KEY_FLAG_SHIFT;
    let alt = protocol::KEY_FLAG_ALT;
    assert_eq!(modifier_chord_flags(ctrl | shift), Some(ctrl | shift));
    assert_eq!(modifier_chord_flags(alt | shift), Some(alt | shift));
    assert_eq!(
        modifier_chord_flags(ctrl | shift | protocol::KEY_FLAG_RELEASE),
        Some(ctrl | shift)
    );
    assert_eq!(modifier_chord_flags(shift), Some(shift));
    assert_eq!(modifier_chord_flags(ctrl), None);
    assert_eq!(modifier_chord_flags(ctrl | alt | shift), None);
    assert_eq!(
        modifier_chord_flags(ctrl | shift | protocol::KEY_FLAG_SUPER),
        None
    );
    for key in [VK_SHIFT.0, VK_CONTROL.0, VK_MENU.0] {
        assert!(is_modifier_key(key));
        assert_ne!(modifier_key_flag(key), 0);
    }
    assert_eq!(modifier_key_flag(b'A' as u16), 0);
}

#[test]
fn shift_counts_as_a_tap_only_when_released_quickly() {
    let shift = protocol::KEY_FLAG_SHIFT;
    let ctrl_shift = protocol::KEY_FLAG_CONTROL | shift;
    let tap = ModifierChord::pressed(None, shift, 1_000).expect("shift is a chord");
    assert_eq!(
        tap.released(1_000 + SHIFT_TAP_MAX_MILLISECONDS, false),
        Some(shift)
    );
    assert_eq!(
        tap.released(1_001 + SHIFT_TAP_MAX_MILLISECONDS, false),
        None
    );
    // Letters on screen are committed however long Shift was held.
    assert_eq!(tap.released(9_000, true), Some(shift));
    // Auto-repeat keeps the first press time.
    let repeated = ModifierChord::pressed(Some(tap), shift, 1_400).expect("still held");
    assert_eq!(repeated.started, 1_000);
    assert_eq!(repeated.released(1_600, false), None);
    // Adding Ctrl starts a new chord, which is not limited in time.
    let chord = ModifierChord::pressed(Some(tap), ctrl_shift, 1_200).expect("ctrl+shift");
    assert_eq!(chord.started, 1_200);
    assert_eq!(chord.released(9_000, false), Some(ctrl_shift));
    assert_eq!(
        ModifierChord::pressed(Some(tap), protocol::KEY_FLAG_CONTROL, 1_200),
        None
    );
}

#[test]
fn a_composition_the_engine_lost_is_detected() {
    // No answer at all: timeout, back-off or a stopped engine.
    assert!(composition_out_of_sync(None));
    // The engine ignored the key and has no preedit: it forgot the
    // composition, for example after switching to English.
    let forgotten = EngineKeyResult::default();
    assert!(composition_out_of_sync(Some(&forgotten)));
    // A reconnect gave the engine an empty context.
    let fresh = EngineKeyResult {
        handled: true,
        preedit: "m".to_owned(),
        fresh_context: true,
        ..EngineKeyResult::default()
    };
    assert!(composition_out_of_sync(Some(&fresh)));
    // Ordinary answers keep the composition in step.
    let typing = EngineKeyResult {
        handled: true,
        preedit: "ni'hao".to_owned(),
        ..EngineKeyResult::default()
    };
    assert!(!composition_out_of_sync(Some(&typing)));
    let enter_commits_raw_code = EngineKeyResult {
        handled: true,
        commit: "nihao".to_owned(),
        ..EngineKeyResult::default()
    };
    assert!(!composition_out_of_sync(Some(&enter_commits_raw_code)));
    let escape_clears = EngineKeyResult {
        handled: true,
        ..EngineKeyResult::default()
    };
    assert!(!composition_out_of_sync(Some(&escape_clears)));
    // A key the engine passes on while it still composes is not a loss.
    let tab_passed_on = EngineKeyResult {
        preedit: "ni'hao".to_owned(),
        ..EngineKeyResult::default()
    };
    assert!(!composition_out_of_sync(Some(&tab_passed_on)));
}

#[test]
fn a_lost_composition_is_committed_except_on_escape() {
    assert_eq!(
        orphaned_composition_action(VK_ESCAPE.0),
        OrphanedComposition::Clear
    );
    for key in [VK_RETURN.0, VK_SHIFT.0, VK_SPACE.0, VK_BACK.0, b'A' as u16] {
        assert_eq!(
            orphaned_composition_action(key),
            OrphanedComposition::Commit
        );
    }
    // Enter and Escape only end the composition: no new line, no
    // Escape reaching the app.
    assert!(orphaned_composition_consumes_key(VK_RETURN.0));
    assert!(orphaned_composition_consumes_key(VK_ESCAPE.0));
    for key in [VK_SPACE.0, VK_BACK.0, b'A' as u16, VK_OEM_PERIOD.0] {
        assert!(!orphaned_composition_consumes_key(key));
    }
}

#[test]
fn logical_text_is_empty_for_shortcuts_and_non_character_keys() {
    let layout = 0x0409_0409;
    assert!(logical_text_for_key(b'C' as u32, 0x2e, protocol::KEY_FLAG_CONTROL, layout).is_empty());
    assert!(logical_text_for_key(u32::from(VK_RETURN.0), 0x1c, 0, layout).is_empty());
    assert!(logical_text_for_key(u32::from(VK_ESCAPE.0), 0x01, 0, layout).is_empty());
    assert_eq!(ascii_letter_text(b'N' as u32, 0), "n");
    assert_eq!(
        ascii_letter_text(b'N' as u32, protocol::KEY_FLAG_SHIFT),
        "N"
    );
    assert!(ascii_letter_text(b'1' as u32, 0).is_empty());
}

#[test]
fn empty_preedit_never_reopens_candidate_ui_as_prediction() {
    let result = EngineKeyResult {
        handled: true,
        preedit: String::new(),
        candidates: vec![CandidateUiRecord {
            id: 1,
            text: "残留候选".to_owned(),
        }],
        candidate_visibility: 2,
        ..EngineKeyResult::default()
    };
    assert!(!should_begin_candidate_ui(true, &result));
}

#[test]
fn text_ext_caret_preserves_host_dpi_for_candidate_scaling() {
    let caret = Fcitx5ReadSurroundingSession::rect_to_caret(
        RECT {
            left: 10,
            top: 20,
            right: 10,
            bottom: 44,
        },
        192,
    )
    .expect("valid caret rect");
    assert_eq!(caret.dpi, 192);
}

#[test]
fn dll_exports_fail_closed_without_object_on_unsupported_class() {
    let _module_state = lock_module_state();
    let unsupported = GUID::from_u128(0xaaaaaaaa_bbbb_cccc_dddd_eeeeeeeeeeee);
    let mut object = std::ptr::dangling_mut::<c_void>();
    // SAFETY: both GUID references are aligned immutable values, and
    // `object` is a uniquely borrowed writable out-pointer for this call.
    let result = unsafe { DllGetClassObject(&unsupported, &GUID::zeroed(), &mut object) };
    assert_eq!(result, CLASS_E_CLASSNOTAVAILABLE);
    assert!(object.is_null());
}

#[test]
fn dll_exports_are_panic_contained_and_unloadable() {
    let _module_state = lock_module_state();
    // SAFETY: this export has no arguments and only reads module state.
    assert_eq!(unsafe { DllCanUnloadNow() }, S_OK);
    // SAFETY: the class and IID references are aligned immutable values;
    // the null output pointer deliberately exercises its documented error path.
    let result = unsafe {
        DllGetClassObject(
            &FCITX5_TEXT_SERVICE_CLSID,
            &GUID::zeroed(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(result, E_POINTER);
}

#[test]
fn rust_factory_creates_minimal_tsf_service_interfaces() {
    let _module_state = lock_module_state();
    assert_eq!(module_reference_count(), 0);
    let mut factory_object = null_mut();
    // SAFETY: the CLSID/IID references are aligned immutable values and
    // `factory_object` is a unique writable out-pointer for this call.
    let result = unsafe {
        DllGetClassObject(
            &FCITX5_TEXT_SERVICE_CLSID,
            &IClassFactory::IID,
            &mut factory_object,
        )
    };
    assert_eq!(result, S_OK);
    assert!(!factory_object.is_null());
    // SAFETY: this export has no arguments and only reads module state.
    assert_eq!(unsafe { DllCanUnloadNow() }, S_FALSE);
    // SAFETY: `factory_object` is the non-null COM interface pointer just
    // returned by `DllGetClassObject`, with its initial owned reference.
    let factory = unsafe { IClassFactory::from_raw(factory_object) };
    // SAFETY: `factory` owns a valid IClassFactory interface and this call
    // obtains a COM interface through its documented creation contract.
    let service: ITfTextInputProcessorEx = unsafe {
        factory
            .CreateInstance(None)
            .expect("Rust TSF factory should create empty service")
    };
    let key_sink: ITfKeyEventSink = service.cast().expect("key sink should be queryable");
    let thread_sink: ITfThreadMgrEventSink = service
        .cast()
        .expect("thread event sink should be queryable");
    let focus_sink: ITfThreadFocusSink = service.cast().expect("focus sink should be queryable");
    drop((key_sink, thread_sink, focus_sink, service, factory));
    assert_eq!(module_reference_count(), 0);
    // SAFETY: this export has no arguments and only reads module state.
    assert_eq!(unsafe { DllCanUnloadNow() }, S_OK);
}

#[test]
fn policy_report_documents_prohibited_capabilities_absent() {
    let report = rust_tsf_policy_report();
    assert!(report.contains("windows_rs:true"));
    assert!(report.contains("activatable_empty_tip:true"));
    assert!(report.contains("ITfTextInputProcessorEx:binding-marker"));
    assert!(report.contains("shipping_authoritative:true"));
    assert!(report.contains("send_input:false"));
    assert!(report.contains("global_hooks:false"));
    assert!(report.contains("process_injection:false"));
    assert!(report.contains("cxx_tsf_remains_authoritative:false"));
    let (name, tsf_size, factory_size) = tsf_binding_markers();
    assert_eq!(name, "ITfTextInputProcessorEx");
    assert!(tsf_size > 0);
    assert!(factory_size > 0);
}

#[test]
fn behavior_corpus_has_required_tsf_lifecycle_cases() {
    let report = tsf_behavior_corpus_report();
    assert!(report.contains(r#""corpus":"tsf_behavior_corpus.json""#));
    assert!(report.contains(r#""case_count":10"#));
    assert!(report.contains(r#""all_cases_present":true"#));
    assert!(report.contains(r#""timeout_fail_open":true"#));
    assert!(report.contains(r#""malformed_ipc_fail_open":true"#));
    assert!(TSF_BEHAVIOR_CORPUS_JSON.contains("key_down_commit_applies_text"));
    assert!(TSF_BEHAVIOR_CORPUS_JSON.contains("deactivate_unadvises_sinks"));
    assert!(TSF_BEHAVIOR_CORPUS_JSON.contains("uiless_candidate_show_false"));
    assert!(TSF_BEHAVIOR_CORPUS_JSON.contains("key_busy_focus_change"));
    assert!(TSF_BEHAVIOR_CORPUS_JSON.contains("single_edit_session_commit_preedit"));
}

#[test]
fn behavior_differential_report_lists_every_case_result() {
    let report = tsf_behavior_differential_report();
    assert!(report.contains(r#""case_count":10"#));
    assert!(report.contains(r#""rust_case_passes":10"#));
    assert!(report.contains(r#""cpp_baseline_ctest":"tsf-key-commit-e2e""#));
    assert!(report.contains(r#""cpp_baseline_consumes_same_corpus":true"#));
    assert!(report.contains(r#""full_host_differential_pending":true"#));
    for case_id in REQUIRED_TSF_BEHAVIOR_CASES {
        assert!(report.contains(case_id));
    }
}

#[test]
fn behavior_report_export_is_panic_contained_and_length_delimited() {
    let mut length = 0usize;
    // SAFETY: `length` is a unique aligned out-pointer that remains live
    // for the duration of this synchronous export call.
    let pointer = unsafe { Fcitx5TsfBehaviorReport(&mut length) };
    assert!(!pointer.is_null());
    assert!(length > 0);
    // SAFETY: the export returned a non-null pointer and initialized length
    // for its static report, which remains immutable during this read.
    let bytes = unsafe { std::slice::from_raw_parts(pointer, length) };
    let report = std::str::from_utf8(bytes).expect("behavior report must be UTF-8 JSON");
    assert!(report.contains(r#""report_export":"panic_contained""#));
    assert!(report.contains(r#""rust_case_passes":10"#));
}

#[test]
fn forced_failure_export_converts_panic_to_hresult() {
    // SAFETY: this test-only export has no arguments and owns no caller memory.
    assert_eq!(unsafe { Fcitx5TsfForcedFailureForTest() }, E_UNEXPECTED);
}

#[test]
fn service_lifecycle_callbacks_mutate_and_cleanup_domain_state() {
    let _module_state = lock_module_state();
    let service = Fcitx5TsfService::new();
    service.activate_for_test();
    let activated = service.lifecycle_state_for_test();
    assert!(activated.active);
    assert!(activated.thread_manager_sink_advised);
    assert!(activated.thread_focus_sink_advised);
    assert!(activated.key_sink_advised);

    service.fail_open_key_down_for_test();
    let after_key_down = service.lifecycle_state_for_test();
    assert!(after_key_down.fail_open);
    assert!(!after_key_down.eaten);
    assert!(!after_key_down.composition_active);

    service.fail_open_key_up_for_test();
    let after_key_up = service.lifecycle_state_for_test();
    assert!(after_key_up.release_routed);
    assert!(!after_key_up.eaten);

    service.deactivate_for_test();
    let deactivated = service.lifecycle_state_for_test();
    assert!(!deactivated.active);
    assert!(!deactivated.thread_manager_sink_advised);
    assert!(!deactivated.thread_focus_sink_advised);
    assert!(!deactivated.key_sink_advised);
    assert!(!deactivated.composition_active);
    assert_eq!(deactivated.commit, "");
    assert_eq!(deactivated.preedit, "");
}

#[test]
fn behavior_model_matches_activation_and_sink_corpus() {
    let mut state = TsfBehaviorState::default();
    state.activate();
    assert!(state.active);
    assert!(state.thread_manager_sink_advised);
    assert!(state.thread_focus_sink_advised);
    assert!(state.key_sink_advised);
    assert!(!state.eaten);
    assert!(!state.fail_open);
}

#[test]
fn behavior_model_applies_commit_and_preedit_corpus() {
    let mut commit_state = TsfBehaviorState::default();
    commit_state.activate();
    commit_state.key_down(EngineResult::ok(true, "你", ""));
    assert!(commit_state.eaten);
    assert_eq!(commit_state.commit, "你");
    assert_eq!(commit_state.preedit, "");
    assert!(!commit_state.composition_active);
    assert!(!commit_state.fail_open);

    let mut preedit_state = TsfBehaviorState::default();
    preedit_state.activate();
    preedit_state.key_down(EngineResult::ok(true, "", "ni"));
    assert!(preedit_state.eaten);
    assert_eq!(preedit_state.commit, "");
    assert_eq!(preedit_state.preedit, "ni");
    assert!(preedit_state.composition_active);
    assert!(!preedit_state.fail_open);
}

#[test]
fn behavior_model_routes_key_up_without_eating() {
    let mut state = TsfBehaviorState::default();
    state.activate();
    state.key_up();
    assert!(state.release_routed);
    assert!(!state.eaten);
    assert!(!state.fail_open);
}

#[test]
fn behavior_model_fails_open_on_timeout_and_malformed_ipc() {
    let mut timeout_state = TsfBehaviorState::default();
    timeout_state.activate();
    timeout_state.key_down(EngineResult::timeout());
    assert!(timeout_state.fail_open);
    assert!(!timeout_state.eaten);
    assert_eq!(timeout_state.commit, "");
    assert_eq!(timeout_state.preedit, "");
    assert!(!timeout_state.composition_active);

    let mut malformed_state = TsfBehaviorState::default();
    malformed_state.activate();
    malformed_state.key_down(EngineResult::malformed());
    assert!(malformed_state.fail_open);
    assert!(!malformed_state.eaten);
    assert_eq!(malformed_state.commit, "");
    assert_eq!(malformed_state.preedit, "");
    assert!(!malformed_state.composition_active);

    let mut generation_state = TsfBehaviorState::default();
    generation_state.activate();
    generation_state.key_down(EngineResult::generation_mismatch());
    assert!(generation_state.fail_open);
    assert!(!generation_state.eaten);
    assert_eq!(generation_state.commit, "");
    assert_eq!(generation_state.preedit, "");
    assert!(!generation_state.composition_active);
}

#[test]
fn behavior_model_deactivate_unadvises_and_clears_composition() {
    let mut state = TsfBehaviorState::default();
    state.activate();
    state.key_down(EngineResult::ok(true, "", "ni"));
    assert!(state.composition_active);
    state.deactivate();
    assert!(!state.active);
    assert!(!state.thread_manager_sink_advised);
    assert!(!state.thread_focus_sink_advised);
    assert!(!state.key_sink_advised);
    assert!(!state.composition_active);
    assert!(!state.eaten);
    assert_eq!(state.commit, "");
    assert_eq!(state.preedit, "");
}

#[test]
fn behavior_model_preserves_uiless_candidate_metadata() {
    let mut state = TsfBehaviorState::default();
    state.activate();
    state.candidate_begin_ui_element(false);
    assert!(state.candidate_metadata_available);
    assert!(!state.candidate_popup_visible);
    assert!(state.uiless_candidate_mode);
    assert_eq!(state.selected_candidate, 0);
}

#[test]
fn behavior_model_defers_focus_change_during_key_callback() {
    let mut state = TsfBehaviorState::default();
    state.activate();
    state.key_down(EngineResult::ok(true, "", "ni"));
    state.begin_key_callback();
    state.focus_change();
    state.end_key_callback();
    assert!(state.composition_active);
    assert!(state.focus_change_deferred);
    assert_eq!(state.preedit, "ni");
}

#[test]
fn behavior_model_uses_single_edit_session_for_commit_preedit() {
    let mut state = TsfBehaviorState::default();
    state.activate();
    state.single_edit_session_update(EngineResult::ok(true, "你", "hao"));
    assert!(state.single_edit_session);
    assert!(state.eaten);
    assert_eq!(state.commit, "你");
    assert_eq!(state.preedit, "hao");
    assert!(state.composition_active);
}

#[test]
fn stable_profile_identity_is_shared_with_current_release_identity() {
    assert_eq!(
        FCITX5_TEXT_SERVICE_CLSID,
        GUID::from_u128(0x3a21b9e2_4f47_4c36_8bfa_91d7d3b3e901)
    );
    assert_eq!(
        FCITX5_LANGUAGE_PROFILE_GUID,
        GUID::from_u128(0x6c2ac726_7703_4b65_89af_a77e9e0da102)
    );
    let report = tsf_profile_identity_report();
    assert!(report.contains("\"product_display_name\":\"Fcitx5 for Windows Next\""));
    assert!(report.contains("\"profile_display_name\":\"Fcitx5\""));
    assert!(report.contains("\"windows_profile_count\":1"));
    assert!(report.contains("\"dynamic_profile_registration\":false"));
    assert!(report.contains("\"shipping_cxx_authoritative\":false"));
    assert!(report.contains("\"rust_registers_profile\":true"));
    assert!(report.contains("\"rust_shipping_authoritative\":true"));
}

#[test]
fn profile_identity_export_is_panic_contained_and_length_delimited() {
    let mut length = 0usize;
    // SAFETY: `length` is a unique aligned out-pointer that remains live
    // for the duration of this synchronous export call.
    let pointer = unsafe { Fcitx5TsfProfileIdentityReport(&mut length) };
    assert!(!pointer.is_null());
    assert!(length > 0);
    // SAFETY: the export returned a non-null pointer and initialized length
    // for its static report, which remains immutable during this read.
    let bytes = unsafe { std::slice::from_raw_parts(pointer, length) };
    let report = std::str::from_utf8(bytes).expect("profile identity report should be utf8");
    assert!(report.contains("\"text_service_clsid\":\"3a21b9e2-4f47-4c36-8bfa-91d7d3b3e901\""));
    assert!(report.contains("\"language_profile_guid\":\"6c2ac726-7703-4b65-89af-a77e9e0da102\""));
}

#[test]
fn bounded_ipc_client_fails_open_on_untrusted_or_slow_replies() {
    let client = BoundedIpcClient::new(42, 30);
    let ok = client.key_down(IpcProbe {
        generation: 42,
        elapsed_ms: 5,
        well_formed: true,
        handled: true,
        commit: "",
        preedit: "ni",
    });
    assert_eq!(ok.status, EngineStatus::Ok);
    assert_eq!(ok.preedit, "ni");

    assert_eq!(
        client
            .key_down(IpcProbe {
                generation: 42,
                elapsed_ms: 31,
                well_formed: true,
                handled: true,
                commit: "你",
                preedit: "",
            })
            .status,
        EngineStatus::Timeout
    );
    assert_eq!(
        client
            .key_down(IpcProbe {
                generation: 42,
                elapsed_ms: 5,
                well_formed: false,
                handled: true,
                commit: "你",
                preedit: "",
            })
            .status,
        EngineStatus::Malformed
    );
    assert_eq!(
        client
            .key_down(IpcProbe {
                generation: 41,
                elapsed_ms: 5,
                well_formed: true,
                handled: true,
                commit: "你",
                preedit: "",
            })
            .status,
        EngineStatus::GenerationMismatch
    );
}

#[test]
fn ipc_boundary_export_is_panic_contained_and_length_delimited() {
    let mut length = 0usize;
    // SAFETY: `length` is a unique aligned out-pointer that remains live
    // for the duration of this synchronous export call.
    let pointer = unsafe { Fcitx5TsfIpcBoundaryReport(&mut length) };
    assert!(!pointer.is_null());
    assert!(length > 0);
    // SAFETY: the export returned a non-null pointer and initialized length
    // for its static report, which remains immutable during this read.
    let bytes = unsafe { std::slice::from_raw_parts(pointer, length) };
    let report = std::str::from_utf8(bytes).expect("ipc boundary report should be utf8");
    assert!(report.contains("\"bounded_ipc_client_model\":true"));
    assert!(report.contains("\"timeout_fails_open\":true"));
    assert!(report.contains("\"malformed_fails_open\":true"));
    assert!(report.contains("\"generation_mismatch_fails_open\":true"));
    assert!(report.contains("\"network_imports\":false"));
    assert!(report.contains("\"external_engine_link\":false"));
    assert!(report.contains("\"host_blocking_call\":false"));
}

#[test]
fn edit_session_transcript_records_commit_before_preedit_in_one_session() {
    let mut transcript = EditSessionTranscript::default();
    transcript.apply_single_session(EngineResult::ok(true, "你", "hao"));
    assert_eq!(
        transcript.operations,
        vec![
            "begin_edit_session",
            "commit_text",
            "update_preedit_start_composition",
            "end_edit_session"
        ]
    );
    assert_eq!(transcript.commit, "你");
    assert_eq!(transcript.preedit, "hao");
    assert!(transcript.composition_active);
}

#[test]
fn composition_transcript_export_is_panic_contained_and_length_delimited() {
    let mut length = 0usize;
    // SAFETY: `length` is a unique aligned out-pointer that remains live
    // for the duration of this synchronous export call.
    let pointer = unsafe { Fcitx5TsfCompositionTranscriptReport(&mut length) };
    assert!(!pointer.is_null());
    assert!(length > 0);
    // SAFETY: the export returned a non-null pointer and initialized length
    // for its static report, which remains immutable during this read.
    let bytes = unsafe { std::slice::from_raw_parts(pointer, length) };
    let report = std::str::from_utf8(bytes).expect("composition transcript report should be utf8");
    assert!(report.contains("\"single_edit_session\":true"));
    assert!(report.contains(
            "\"operation_order\":[\"begin_edit_session\",\"commit_text\",\"update_preedit_start_composition\",\"end_edit_session\"]"
        ));
    assert!(report.contains("\"commit_text\":\"你\""));
    assert!(report.contains("\"preedit_text\":\"hao\""));
    assert!(report.contains("\"composition_active_after\":true"));
    assert!(report.contains("\"host_differential_pending\":true"));
}

#[test]
fn differential_summary_export_lists_green_and_pending_evidence() {
    let mut length = 0usize;
    // SAFETY: `length` is a unique aligned out-pointer that remains live
    // for the duration of this synchronous export call.
    let pointer = unsafe { Fcitx5TsfDifferentialSummaryReport(&mut length) };
    assert!(!pointer.is_null());
    assert!(length > 0);
    // SAFETY: the export returned a non-null pointer and initialized length
    // for its static report, which remains immutable during this read.
    let bytes = unsafe { std::slice::from_raw_parts(pointer, length) };
    let report = std::str::from_utf8(bytes).expect("differential summary should be utf8");
    assert!(report.contains("\"component\":\"fcitx5-tsf\""));
    assert!(report.contains("\"same_corpus_case_count\":10"));
    assert!(report.contains("\"same_corpus_rust_passes\":10"));
    assert!(report.contains("\"profile_identity\":true"));
    assert!(report.contains("\"ipc_boundary\":true"));
    assert!(report.contains("\"composition_transcript\":true"));
    assert!(report.contains("\"artifact_audit_ctest\":\"rust-tsf-artifact-audit\""));
    assert!(report.contains("\"arm64_ci_artifact_green\":true"));
    assert!(report.contains("\"real_host_matrix_pending\":true"));
    assert!(report.contains("\"product_decision\":\"shipping_rust_cutover\""));
}

#[test]
fn engine_failures_back_off_without_blocking_the_next_key() {
    let mut client = EngineClient::default();
    let mut previous = 0;
    for _ in 0..8 {
        let before = common::engine_client::tick_milliseconds();
        client.record_failure();
        let backoff = client.retry_at - before;
        assert!(backoff >= previous.min(ENGINE_RETRY_MAX_MILLISECONDS));
        assert!(backoff <= ENGINE_RETRY_MAX_MILLISECONDS + 100);
        previous = backoff;
    }
    assert!(previous >= ENGINE_RETRY_MAX_MILLISECONDS);
    let started = common::engine_client::tick_milliseconds();
    assert!(client.begin_request(true).is_none());
    assert!(common::engine_client::tick_milliseconds() - started < 100);
}

#[test]
fn objects_tsf_keeps_after_the_service_hold_the_module() {
    let _module_state = lock_module_state();
    let before = module_reference_count();
    let sink = ComObject::new(Fcitx5CompositionSink::new(Rc::default()));
    let element = ComObject::new(Fcitx5CandidateListUiElement::new(
        Vec::new(),
        0,
        None,
        CandidateChoiceTarget {
            window: null_mut(),
            serial: 0,
        },
    ));
    assert_eq!(module_reference_count(), before + 2);
    drop(sink);
    drop(element);
    assert_eq!(module_reference_count(), before);
}

/// Games that draw the candidates themselves pick one through this interface.
#[test]
fn a_host_can_move_the_selection_and_choose_from_its_own_list() {
    let _module_state = lock_module_state();
    let record = |id: u64, text: &str| CandidateUiRecord {
        id,
        text: text.to_owned(),
    };
    let element = ComObject::new(Fcitx5CandidateListUiElement::new(
        vec![record(11, "你"), record(12, "呢")],
        0,
        None,
        CandidateChoiceTarget {
            window: null_mut(),
            serial: 1,
        },
    ));
    let list = element.to_interface::<ITfCandidateListUIElement>();
    let behavior: ITfCandidateListUIElementBehavior =
        list.cast().expect("hosts ask the list for its behavior");
    // SAFETY: in-process calls on a live COM object with valid out pointers.
    unsafe {
        let (mut start, mut pages) = ([9_u32], 0_u32);
        list.GetPageIndex(&mut start, &mut pages).expect("pages");
        assert_eq!((start, pages), ([0], 1));
        behavior.SetSelection(1).expect("second candidate");
        assert_eq!(list.GetSelection().expect("selection"), 1);
        assert!(behavior.SetSelection(2).is_err());
        assert_eq!(list.GetSelection().expect("selection"), 1);
        // Nothing listens any more: the host learns that, and nothing breaks.
        assert!(behavior.Finalize().is_err());
        assert!(behavior.Abort().is_err());
    }
}

#[test]
fn engine_client_drops_closed_or_idle_connections_before_the_next_key() {
    let identity = common::CurrentUserRuntimeIdentity::current().expect("identity");
    let security = identity.security_attributes().expect("security");
    let name = format!(
        r"\\.\pipe\Fcitx5WindowsNext.TsfStale.{}",
        std::process::id()
    );
    let wide = name.encode_utf16().collect::<Vec<_>>();
    let connected_client = |server: &common::NamedPipeServer| {
        let _ = server;
        let pipe = PipeClient::open(
            &wide,
            common::engine_client::deadline_after_milliseconds(1000),
            true,
        )
        .expect("pipe client");
        let mut client = EngineClient {
            pipe: Some(pipe),
            handshake_complete: true,
            last_used: common::engine_client::tick_milliseconds(),
            ..EngineClient::default()
        };
        client.contexts.insert(1, EngineContextState::default());
        client
    };

    let server = common::NamedPipeServer::create(std::ffi::OsStr::new(&name), &security, 4096)
        .expect("server");
    let mut client = connected_client(&server);
    client.drop_stale_connection(client.last_used);
    assert!(client.pipe.is_some());
    client.drop_stale_connection(client.last_used + ENGINE_IDLE_RECONNECT_MILLISECONDS);
    assert!(client.pipe.is_none());
    assert!(!client.handshake_complete);
    assert!(client.contexts.is_empty());
    drop(server);

    let server = common::NamedPipeServer::create(std::ffi::OsStr::new(&name), &security, 4096)
        .expect("server");
    let mut client = connected_client(&server);
    drop(server);
    client.drop_stale_connection(client.last_used);
    assert!(client.pipe.is_none());
    assert!(client.contexts.is_empty());
}

#[test]
fn module_unload_uses_refcounted_s_false() {
    let _module_state = lock_module_state();
    module_add_ref();
    // SAFETY: this export has no arguments and only reads module state.
    assert_eq!(unsafe { DllCanUnloadNow() }, S_FALSE);
    module_release();
    // SAFETY: this export has no arguments and only reads module state.
    assert_eq!(unsafe { DllCanUnloadNow() }, S_OK);
}

#[test]
fn arm64_windows_registers_the_forwarding_dll() {
    let registered = |path: &str| {
        String::from_utf16(&registration::registered_server_path(
            path.encode_utf16().collect(),
        ))
        .unwrap()
    };
    for own in ["fcitx5-tsf-arm64.dll", "fcitx5-tsf-x64.DLL"] {
        assert_eq!(
            registered(&format!(r"C:\Fcitx5\tsf\arm64\{own}")),
            r"C:\Fcitx5\tsf\arm64\fcitx5-tsf.dll"
        );
    }
    let x64 = r"C:\Fcitx5\tsf\x64\fcitx5-tsf.dll";
    assert_eq!(registered(x64), x64);
}

#[test]
fn setup_language_choice_selects_profile_languages() {
    let parse = registration::parse_profile_languages;
    assert_eq!(parse("zh-CN"), [LANG_ZH_CN]);
    assert_eq!(parse("zh-TW"), [LANG_ZH_TW]);
    assert_eq!(parse("zh-CN,zh-TW"), [LANG_ZH_CN, LANG_ZH_TW]);
    assert_eq!(parse(" zh-tw ; ZH-CN ; zh-TW"), [LANG_ZH_TW, LANG_ZH_CN]);
    // No value or nothing known keeps the language of earlier versions.
    assert_eq!(parse(""), [LANG_ZH_CN]);
    assert_eq!(parse("ja-JP"), [LANG_ZH_CN]);
    assert_eq!(registration::PROFILE_LANGUAGES, [LANG_ZH_CN, LANG_ZH_TW]);
}
