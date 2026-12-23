#![forbid(unsafe_code)]

//! Accepts the answers of the engine and the launcher.

use super::*;

pub fn ipc_status_ok(status: u32) -> bool {
    status == 0
}

pub(super) fn accept_hello_response(
    response_to: u64,
    session_id: u32,
    status: u32,
    expected_request_id: u64,
    expected_session_id: u32,
) -> bool {
    response_to == expected_request_id && session_id == expected_session_id && ipc_status_ok(status)
}

pub fn apply_hello_response_scalars(
    response_to: u64,
    engine_epoch: u64,
    session_id: u32,
    status: u32,
    expected_request_id: u64,
    expected_session_id: u32,
) -> Fcitx5WindowsCommonHelloResponseScalars {
    if !accept_hello_response(
        response_to,
        session_id,
        status,
        expected_request_id,
        expected_session_id,
    ) {
        return Fcitx5WindowsCommonHelloResponseScalars::default();
    }
    Fcitx5WindowsCommonHelloResponseScalars {
        status: 1,
        handshake_complete: 1,
        engine_epoch,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn accept_key_response(
    response_to: u64,
    engine_epoch: u64,
    session_id: u32,
    context_id: u64,
    revision: u64,
    status: u32,
    expected_request_id: u64,
    expected_engine_epoch: u64,
    expected_session_id: u32,
    expected_context_id: u64,
    previous_revision: u64,
) -> bool {
    response_to == expected_request_id
        && engine_epoch == expected_engine_epoch
        && session_id == expected_session_id
        && context_id == expected_context_id
        && revision > previous_revision
        && ipc_status_ok(status)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn accept_candidate_select_response(
    response_to: u64,
    engine_epoch: u64,
    session_id: u32,
    context_id: u64,
    revision: u64,
    status: u32,
    expected_request_id: u64,
    expected_engine_epoch: u64,
    expected_session_id: u32,
    expected_context_id: u64,
    previous_revision: u64,
) -> bool {
    accept_key_response(
        response_to,
        engine_epoch,
        session_id,
        context_id,
        revision,
        status,
        expected_request_id,
        expected_engine_epoch,
        expected_session_id,
        expected_context_id,
        previous_revision,
    )
}

pub(super) fn accept_candidate_select_request(
    current_engine_epoch: u64,
    expected_engine_epoch: u64,
    target_process_id: u32,
    context_id: u64,
    composition_id: u64,
    revision: u64,
    candidate_id: u64,
) -> bool {
    target_process_id != 0
        && expected_engine_epoch != 0
        && current_engine_epoch == expected_engine_epoch
        && context_id != 0
        && composition_id != 0
        && revision != 0
        && candidate_id != 0
}

pub(super) fn accept_launcher_response(
    response_to: u64,
    session_id: u32,
    expected_request_id: u64,
    expected_session_id: u32,
) -> bool {
    response_to == expected_request_id && session_id == expected_session_id
}

pub fn next_pipe_client_request_id() -> u64 {
    NEXT_PIPE_CLIENT_REQUEST_ID.fetch_add(1, Ordering::Relaxed)
}

pub fn apply_key_response_scalars(
    input: Fcitx5WindowsCommonKeyResponseScalarInput,
) -> Fcitx5WindowsCommonKeyResponseScalars {
    if !accept_key_response(
        input.response_to,
        input.engine_epoch,
        input.session_id,
        input.context_id,
        input.revision,
        input.status,
        input.expected_request_id,
        input.expected_engine_epoch,
        input.expected_session_id,
        input.expected_context_id,
        input.previous_revision,
    ) {
        return Fcitx5WindowsCommonKeyResponseScalars::default();
    }
    Fcitx5WindowsCommonKeyResponseScalars {
        status: 1,
        handled: input.handled,
        delete_surrounding_text: input.delete_surrounding_text,
        forward_key: input.forward_key,
        forward_key_release: input.forward_key_release,
        caret_valid: input.caret_valid,
        engine_epoch: input.engine_epoch,
        context_composition_id: input.composition_id,
        context_revision: input.revision,
        result_composition_id: input.composition_id,
        result_revision: input.revision,
        selected_candidate: input.selected_candidate,
        candidate_page: input.candidate_page,
        candidate_total: input.candidate_total,
        delete_surrounding_offset: input.delete_surrounding_offset,
        delete_surrounding_size: input.delete_surrounding_size,
        forward_key_sym: input.forward_key_sym,
        forward_key_states: input.forward_key_states,
        forward_key_code: input.forward_key_code,
        caret_left: input.caret_left,
        caret_top: input.caret_top,
        caret_right: input.caret_right,
        caret_bottom: input.caret_bottom,
        caret_dpi: input.caret_dpi,
        candidate_visibility: input.candidate_visibility,
    }
}

pub fn apply_launcher_response_scalars(
    input: Fcitx5WindowsCommonLauncherResponseScalarInput,
) -> Fcitx5WindowsCommonLauncherResponseScalars {
    if !accept_launcher_response(
        input.response_to,
        input.session_id,
        input.expected_request_id,
        input.expected_session_id,
    ) {
        return Fcitx5WindowsCommonLauncherResponseScalars::default();
    }
    Fcitx5WindowsCommonLauncherResponseScalars {
        status: 1,
        response_status: input.status,
        launcher_state: input.launcher_state,
        engine_state: input.engine_state,
        start_disposition: input.start_disposition,
        safe_mode: input.safe_mode,
        request_id: input.request_id,
        response_to: input.response_to,
        engine_epoch: input.engine_epoch,
        session_id: input.session_id,
        context_id: input.context_id,
        composition_id: input.composition_id,
        revision: input.revision,
        retry_after_milliseconds: input.retry_after_milliseconds,
    }
}
