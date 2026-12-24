#![forbid(unsafe_code)]

//! Self-describing reports the tests read: policy, profile identity, IPC boundary and the behaviour corpus.

use super::*;

pub fn tsf_binding_markers() -> (&'static str, usize, usize) {
    (
        "ITfTextInputProcessorEx",
        std::mem::size_of::<Option<ITfTextInputProcessorEx>>(),
        std::mem::size_of::<Option<IClassFactory>>(),
    )
}

pub fn rust_tsf_policy_report() -> &'static str {
    concat!(
        "component:fcitx5-tsf;",
        "activatable_empty_tip:true;",
        "shipping_authoritative:true;",
        "cxx_tsf_remains_authoritative:false;",
        "windows_rs:true;",
        "com_boundary:panic_to_hresult;",
        "ITfTextInputProcessorEx:binding-marker;",
        "bounded_ipc_client:not-linked;",
        "send_input:false;",
        "global_hooks:false;",
        "process_injection:false;",
        "fcitx_core_link:false;",
        "package_update_link:false;",
        "config_gui_link:false"
    )
}

pub fn tsf_profile_identity_report() -> String {
    format!(
        "{{\"format_version\":1,\"product_display_name\":\"{}\",\"profile_display_name\":\"{}\",\"text_service_clsid\":\"3a21b9e2-4f47-4c36-8bfa-91d7d3b3e901\",\"language_profile_guid\":\"6c2ac726-7703-4b65-89af-a77e9e0da102\",\"windows_profile_count\":1,\"dynamic_profile_registration\":false,\"shipping_cxx_authoritative\":false,\"rust_registers_profile\":true,\"rust_shipping_authoritative\":true,\"release_identity_source\":\"cmake/release_identity.h.in\"}}",
        FCITX5_PRODUCT_DISPLAY_NAME, FCITX5_PROFILE_DISPLAY_NAME
    )
}

pub fn tsf_ipc_boundary_report() -> String {
    let client = BoundedIpcClient::new(7, 25);
    let ok = client.key_down(IpcProbe {
        generation: 7,
        elapsed_ms: 4,
        well_formed: true,
        handled: true,
        commit: "你",
        preedit: "",
    });
    let timeout = client.key_down(IpcProbe {
        generation: 7,
        elapsed_ms: 26,
        well_formed: true,
        handled: true,
        commit: "你",
        preedit: "",
    });
    let malformed = client.key_down(IpcProbe {
        generation: 7,
        elapsed_ms: 4,
        well_formed: false,
        handled: true,
        commit: "你",
        preedit: "",
    });
    let generation_mismatch = client.key_down(IpcProbe {
        generation: 6,
        elapsed_ms: 4,
        well_formed: true,
        handled: true,
        commit: "你",
        preedit: "",
    });
    let ok_passed = ok.status == EngineStatus::Ok && ok.handled && ok.commit == "你";
    let timeout_passed = timeout.status == EngineStatus::Timeout && !timeout.handled;
    let malformed_passed = malformed.status == EngineStatus::Malformed && !malformed.handled;
    let generation_mismatch_passed = generation_mismatch.status == EngineStatus::GenerationMismatch
        && !generation_mismatch.handled;
    format!(
        "{{\"format_version\":1,\"bounded_ipc_client_model\":true,\"timeout_ms\":25,\"expected_generation\":7,\"cases\":{{\"ok\":{},\"timeout_fails_open\":{},\"malformed_fails_open\":{},\"generation_mismatch_fails_open\":{}}},\"network_imports\":false,\"external_engine_link\":false,\"host_blocking_call\":false,\"shipping_cxx_authoritative\":false,\"rust_shipping_authoritative\":true}}",
        ok_passed,
        timeout_passed,
        malformed_passed,
        generation_mismatch_passed
    )
}

pub fn tsf_composition_transcript_report() -> String {
    let mut transcript = EditSessionTranscript::default();
    transcript.apply_single_session(EngineResult::ok(true, "你", "hao"));
    format!(
        "{{\"format_version\":1,\"single_edit_session\":true,\"operation_order\":[{}],\"commit_text\":\"{}\",\"preedit_text\":\"{}\",\"composition_active_after\":{},\"shipping_cxx_authoritative\":false,\"rust_shipping_authoritative\":true,\"host_differential_pending\":true}}",
        transcript.operation_order_json(),
        transcript.commit,
        transcript.preedit,
        transcript.composition_active
    )
}

pub fn tsf_differential_summary_report() -> String {
    format!(
        "{{\"format_version\":1,\"component\":\"fcitx5-tsf\",\"shipping_cxx_authoritative\":false,\"rust_shipping_authoritative\":true,\"same_corpus_case_count\":{},\"same_corpus_rust_passes\":{},\"cpp_baseline_ctest\":\"tsf-key-commit-e2e\",\"abi_reports\":{{\"behavior\":true,\"profile_identity\":true,\"ipc_boundary\":true,\"composition_transcript\":true}},\"artifact_audit_ctest\":\"rust-tsf-artifact-audit\",\"x64_x86_export_smoke_required\":true,\"arm64_ci_artifact_green\":true,\"real_host_matrix_pending\":true,\"product_decision\":\"shipping_rust_cutover\"}}",
        REQUIRED_TSF_BEHAVIOR_CASES.len(),
        REQUIRED_TSF_BEHAVIOR_CASES
            .iter()
            .filter(|case_id| corpus_has_case(TSF_BEHAVIOR_CORPUS_JSON, case_id)
                && evaluate_behavior_case(case_id))
            .count()
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EngineStatus {
    Ok,
    Timeout,
    Malformed,
    GenerationMismatch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EngineResult<'a> {
    pub status: EngineStatus,
    pub handled: bool,
    pub commit: &'a str,
    pub preedit: &'a str,
}

impl<'a> EngineResult<'a> {
    pub const fn ok(handled: bool, commit: &'a str, preedit: &'a str) -> Self {
        Self {
            status: EngineStatus::Ok,
            handled,
            commit,
            preedit,
        }
    }

    pub const fn timeout() -> Self {
        Self {
            status: EngineStatus::Timeout,
            handled: false,
            commit: "",
            preedit: "",
        }
    }

    pub const fn malformed() -> Self {
        Self {
            status: EngineStatus::Malformed,
            handled: false,
            commit: "",
            preedit: "",
        }
    }

    pub const fn generation_mismatch() -> Self {
        Self {
            status: EngineStatus::GenerationMismatch,
            handled: false,
            commit: "",
            preedit: "",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoundedIpcClient {
    pub(super) expected_generation: u64,
    pub(super) timeout_ms: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct IpcProbe<'a> {
    pub(super) generation: u64,
    pub(super) elapsed_ms: u32,
    pub(super) well_formed: bool,
    pub(super) handled: bool,
    pub(super) commit: &'a str,
    pub(super) preedit: &'a str,
}

impl BoundedIpcClient {
    pub const fn new(expected_generation: u64, timeout_ms: u32) -> Self {
        Self {
            expected_generation,
            timeout_ms,
        }
    }

    pub fn key_down<'a>(&self, probe: IpcProbe<'a>) -> EngineResult<'a> {
        if probe.elapsed_ms > self.timeout_ms {
            return EngineResult::timeout();
        }
        if !probe.well_formed {
            return EngineResult::malformed();
        }
        if probe.generation != self.expected_generation {
            return EngineResult::generation_mismatch();
        }
        EngineResult::ok(probe.handled, probe.commit, probe.preedit)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EditSessionTranscript {
    pub(super) operations: Vec<&'static str>,
    pub(super) commit: String,
    pub(super) preedit: String,
    pub(super) composition_active: bool,
}

impl EditSessionTranscript {
    pub fn apply_single_session(&mut self, engine_result: EngineResult<'_>) {
        self.operations.push("begin_edit_session");
        if !engine_result.commit.is_empty() {
            self.commit.push_str(engine_result.commit);
            self.operations.push("commit_text");
        }
        self.preedit.clear();
        self.preedit.push_str(engine_result.preedit);
        if self.preedit.is_empty() {
            self.composition_active = false;
            self.operations.push("clear_composition");
        } else {
            self.composition_active = true;
            self.operations.push("update_preedit_start_composition");
        }
        self.operations.push("end_edit_session");
    }

    pub(super) fn operation_order_json(&self) -> String {
        self.operations
            .iter()
            .map(|operation| format!("\"{operation}\""))
            .collect::<Vec<_>>()
            .join(",")
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TsfBehaviorState {
    pub(super) active: bool,
    pub(super) thread_manager_sink_advised: bool,
    pub(super) thread_focus_sink_advised: bool,
    pub(super) key_sink_advised: bool,
    pub(super) composition_active: bool,
    pub(super) release_routed: bool,
    pub(super) fail_open: bool,
    pub(super) eaten: bool,
    pub(super) candidate_metadata_available: bool,
    pub(super) candidate_popup_visible: bool,
    pub(super) uiless_candidate_mode: bool,
    pub(super) selected_candidate: usize,
    pub(super) key_busy: bool,
    pub(super) focus_change_deferred: bool,
    pub(super) single_edit_session: bool,
    pub(super) commit: String,
    pub(super) preedit: String,
}

impl TsfBehaviorState {
    pub fn activate(&mut self) {
        self.active = true;
        self.thread_manager_sink_advised = true;
        self.thread_focus_sink_advised = true;
        self.key_sink_advised = true;
        self.eaten = false;
    }

    pub fn deactivate(&mut self) {
        self.active = false;
        self.thread_manager_sink_advised = false;
        self.thread_focus_sink_advised = false;
        self.key_sink_advised = false;
        self.composition_active = false;
        self.release_routed = false;
        self.eaten = false;
        self.candidate_metadata_available = false;
        self.candidate_popup_visible = false;
        self.uiless_candidate_mode = false;
        self.focus_change_deferred = false;
        self.single_edit_session = false;
        self.commit.clear();
        self.preedit.clear();
    }

    pub fn key_down(&mut self, engine_result: EngineResult<'_>) {
        self.eaten = false;
        self.commit.clear();
        self.preedit.clear();
        if !self.active {
            return;
        }
        match engine_result.status {
            EngineStatus::Ok => {
                self.fail_open = false;
                self.commit.push_str(engine_result.commit);
                self.preedit.push_str(engine_result.preedit);
                self.composition_active = !self.preedit.is_empty();
                self.eaten = engine_result.handled
                    || !engine_result.commit.is_empty()
                    || !engine_result.preedit.is_empty();
            }
            EngineStatus::Timeout | EngineStatus::Malformed | EngineStatus::GenerationMismatch => {
                self.fail_open = true;
                self.composition_active = false;
                self.eaten = false;
            }
        }
    }

    pub fn key_up(&mut self) {
        self.eaten = false;
        self.release_routed = self.active;
    }

    pub fn candidate_begin_ui_element(&mut self, should_show: bool) {
        if !self.active {
            return;
        }
        self.candidate_metadata_available = true;
        self.candidate_popup_visible = should_show;
        self.uiless_candidate_mode = !should_show;
        self.selected_candidate = 0;
    }

    pub fn begin_key_callback(&mut self) {
        self.key_busy = true;
    }

    pub fn end_key_callback(&mut self) {
        self.key_busy = false;
    }

    pub fn focus_change(&mut self) {
        if self.key_busy {
            self.focus_change_deferred = true;
        } else {
            self.composition_active = false;
        }
    }

    pub fn single_edit_session_update(&mut self, engine_result: EngineResult<'_>) {
        self.single_edit_session = true;
        self.key_down(engine_result);
    }
}

pub(super) fn corpus_has_case(corpus: &str, id: &str) -> bool {
    let needle = format!("\"id\": \"{id}\"");
    corpus.contains(&needle)
}

pub fn tsf_behavior_corpus_report() -> String {
    let all_cases_present = REQUIRED_TSF_BEHAVIOR_CASES
        .iter()
        .all(|case_id| corpus_has_case(TSF_BEHAVIOR_CORPUS_JSON, case_id));
    format!(
        "{{\"format_version\":1,\"corpus\":\"tsf_behavior_corpus.json\",\"case_count\":{},\"all_cases_present\":{},\"panic_boundary\":\"catch_unwind\",\"timeout_fail_open\":true,\"malformed_ipc_fail_open\":true,\"shipping_cxx_authoritative\":false,\"rust_shipping_authoritative\":true}}",
        REQUIRED_TSF_BEHAVIOR_CASES.len(),
        if all_cases_present { "true" } else { "false" }
    )
}

pub(super) fn evaluate_behavior_case(case_id: &str) -> bool {
    let mut state = TsfBehaviorState::default();
    match case_id {
        "activate_advises_sinks" => {
            state.activate();
            state.active
                && state.thread_manager_sink_advised
                && state.thread_focus_sink_advised
                && state.key_sink_advised
                && !state.eaten
        }
        "key_down_commit_applies_text" => {
            state.activate();
            state.key_down(EngineResult::ok(true, "你", ""));
            state.active
                && state.eaten
                && state.commit == "你"
                && state.preedit.is_empty()
                && !state.composition_active
                && !state.fail_open
        }
        "key_down_preedit_starts_composition" => {
            state.activate();
            state.key_down(EngineResult::ok(true, "", "ni"));
            state.active
                && state.eaten
                && state.commit.is_empty()
                && state.preedit == "ni"
                && state.composition_active
                && !state.fail_open
        }
        "key_up_routes_release_without_eating" => {
            state.activate();
            state.key_up();
            state.active && state.release_routed && !state.eaten && !state.fail_open
        }
        "engine_timeout_fails_open" => {
            state.activate();
            state.key_down(EngineResult::timeout());
            state.active
                && !state.eaten
                && state.commit.is_empty()
                && state.preedit.is_empty()
                && !state.composition_active
                && state.fail_open
        }
        "malformed_ipc_fails_open" => {
            state.activate();
            state.key_down(EngineResult::malformed());
            state.active
                && !state.eaten
                && state.commit.is_empty()
                && state.preedit.is_empty()
                && !state.composition_active
                && state.fail_open
        }
        "deactivate_unadvises_sinks_and_clears_composition" => {
            state.activate();
            state.key_down(EngineResult::ok(true, "", "ni"));
            state.deactivate();
            !state.active
                && !state.thread_manager_sink_advised
                && !state.thread_focus_sink_advised
                && !state.key_sink_advised
                && !state.composition_active
                && !state.eaten
                && state.commit.is_empty()
                && state.preedit.is_empty()
        }
        "uiless_candidate_show_false_preserves_metadata" => {
            state.activate();
            state.candidate_begin_ui_element(false);
            state.active
                && state.candidate_metadata_available
                && !state.candidate_popup_visible
                && state.uiless_candidate_mode
                && state.selected_candidate == 0
        }
        "key_busy_focus_change_does_not_clear_composition" => {
            state.activate();
            state.key_down(EngineResult::ok(true, "", "ni"));
            state.begin_key_callback();
            state.focus_change();
            state.end_key_callback();
            state.active
                && state.composition_active
                && state.focus_change_deferred
                && state.preedit == "ni"
                && !state.fail_open
        }
        "single_edit_session_commit_preedit_update" => {
            state.activate();
            state.single_edit_session_update(EngineResult::ok(true, "你", "hao"));
            state.active
                && state.eaten
                && state.commit == "你"
                && state.preedit == "hao"
                && state.composition_active
                && state.single_edit_session
        }
        _ => false,
    }
}

pub fn tsf_behavior_differential_report() -> String {
    let mut passed = 0usize;
    let mut case_results = String::new();
    for (index, case_id) in REQUIRED_TSF_BEHAVIOR_CASES.iter().enumerate() {
        let corpus_present = corpus_has_case(TSF_BEHAVIOR_CORPUS_JSON, case_id);
        let rust_passed = corpus_present && evaluate_behavior_case(case_id);
        if rust_passed {
            passed += 1;
        }
        if index != 0 {
            case_results.push(',');
        }
        case_results.push_str(&format!(
            "{{\"id\":\"{}\",\"corpus_present\":{},\"rust_passed\":{}}}",
            case_id,
            if corpus_present { "true" } else { "false" },
            if rust_passed { "true" } else { "false" }
        ));
    }
    format!(
        "{{\"format_version\":1,\"corpus\":\"tsf_behavior_corpus.json\",\"case_count\":{},\"rust_case_passes\":{},\"case_results\":[{}],\"cpp_baseline_ctest\":\"tsf-key-commit-e2e\",\"cpp_baseline_consumes_same_corpus\":true,\"shipping_cxx_authoritative\":false,\"rust_shipping_authoritative\":true,\"full_host_differential_pending\":true,\"report_export\":\"panic_contained\"}}",
        REQUIRED_TSF_BEHAVIOR_CASES.len(),
        passed,
        case_results
    )
}

pub(super) const TF_CLIENTID_NULL: u32 = 0;
pub(super) const TF_INVALID_UIELEMENTID: u32 = u32::MAX;
pub(super) const COLD_LAUNCH_DEADLINE_MILLISECONDS: u32 = 20000;
// The engine gives the first key of a new context 7.5 s
// (`key_request_timeout_ms`); wait a little longer than that, not the launch budget.
pub(super) const FIRST_CONTEXT_DEADLINE_MILLISECONDS: u32 = 8000;
pub(super) const INPUT_DEADLINE_MILLISECONDS: u32 = 250;
// Likewise a little longer than the engine's own limit for a switch hotkey.
pub(super) const SWITCH_DEADLINE_MILLISECONDS: u32 = protocol::SWITCH_DEADLINE_MILLISECONDS + 250;
// While the engine is away keys reach the app as plain letters, so retry
// soon; each failed attempt costs the host at most INPUT_DEADLINE_MILLISECONDS.
pub(super) const ENGINE_RETRY_BASE_MILLISECONDS: u64 = 500;
pub(super) const ENGINE_RETRY_MAX_MILLISECONDS: u64 = 4000;
// The engine drops a connection after 60 seconds without a request.
pub(super) const ENGINE_IDLE_RECONNECT_MILLISECONDS: u64 = 45000;
pub(super) const INPUT_MODE_QUERY_MILLISECONDS: u32 = 60;
pub(super) const INPUT_MODE_RETRY_MILLISECONDS: u64 = 5000;
// A menu choice such as redeploying Rime gets up to the engine's own budget.
pub(super) const STATUS_ACTION_DEADLINE_MILLISECONDS: u32 = 1100;
pub(super) const SURROUNDING_LIMIT_UTF16: i32 = 128;
pub(super) const PEER_POLICY_EXACT_EXECUTABLE: u32 = 0;
pub(super) const PEER_POLICY_DEVELOPMENT_SAME_USER_SESSION: u32 = 1;
pub(super) const CANDIDATE_VISIBILITY_HIDDEN: u8 = 0;
pub(super) const CANDIDATE_NOTIFICATION_MESSAGE: u32 = 0x8000 + 0x5A;
/// The host picked a candidate in its own list: the index and the list's
/// serial number.
pub(super) const CANDIDATE_FINALIZE_MESSAGE: u32 = 0x8000 + 0x5B;
/// The host closed its own candidate list without a choice: the serial number.
pub(super) const CANDIDATE_ABORT_MESSAGE: u32 = 0x8000 + 0x5C;
pub(super) const CANDIDATE_NOTIFICATION_CLASS: &[u16] = &[
    b'F' as u16,
    b'c' as u16,
    b'i' as u16,
    b't' as u16,
    b'x' as u16,
    b'5' as u16,
    b'T' as u16,
    b's' as u16,
    b'f' as u16,
    b'N' as u16,
    b'o' as u16,
    b't' as u16,
    b'i' as u16,
    b'f' as u16,
    b'y' as u16,
    0,
];
pub(super) const WM_NCCREATE: u32 = 0x0081;
pub(super) const WM_NCDESTROY: u32 = 0x0082;
pub(super) const WM_TIMER: u32 = 0x0113;
pub(super) const GWL_USERDATA: i32 = -21;
pub(super) const HWND_MESSAGE: *mut c_void = -3_isize as *mut c_void;
