#![forbid(unsafe_code)]

//! Message decoders.

use super::*;

pub fn decode_hello_request(frame: &FrameView<'_>) -> Option<HelloRequest> {
    if frame.message_type != MessageType::HelloRequest
        || !valid_hello_request_metadata(&frame.metadata)
    {
        return None;
    }
    let mut reader = Reader::new(frame.body);
    let client_architecture_bits = reader.read_u32()?;
    let client_process_id = reader.read_u32()?;
    let notification_event = if reader.done() { 0 } else { reader.read_u64()? };
    if !reader.done()
        || (client_architecture_bits != 32 && client_architecture_bits != 64)
        || client_process_id == 0
    {
        return None;
    }
    Some(HelloRequest {
        metadata: frame.metadata,
        client_architecture_bits,
        client_process_id,
        notification_event,
    })
}

pub fn decode_hello_response(frame: &FrameView<'_>) -> Option<HelloResponse> {
    if frame.message_type != MessageType::HelloResponse
        || !valid_hello_response_metadata(&frame.metadata)
    {
        return None;
    }
    let mut reader = Reader::new(frame.body);
    let status = reader.read_u32()?;
    let server_architecture_bits = reader.read_u32()?;
    if !reader.done()
        || status > STATUS_ACCESS_DENIED
        || (server_architecture_bits != 32 && server_architecture_bits != 64)
    {
        return None;
    }
    Some(HelloResponse {
        metadata: frame.metadata,
        status: status_from_raw(status),
        server_architecture_bits,
    })
}

pub(super) fn status_from_raw(raw: u32) -> Status {
    match raw {
        0 => Status::Ok,
        1 => Status::Malformed,
        2 => Status::VersionMismatch,
        3 => Status::Unsupported,
        4 => Status::StaleIdentity,
        _ => Status::AccessDenied,
    }
}

pub fn decode_key_request(frame: &FrameView<'_>) -> Option<KeyRequest> {
    if frame.message_type != MessageType::KeyRequest || !valid_key_metadata(&frame.metadata) {
        return None;
    }
    let mut reader = Reader::new(frame.body);
    let virtual_key = reader.read_u32()?;
    let key_flags = reader.read_u32()?;
    let scan_code = reader.read_u32()?;
    let extended = reader.read_u8()?;
    if extended > 1 {
        return None;
    }
    let popup_allowed = reader.read_u8()?;
    if popup_allowed > 1 {
        return None;
    }
    let keyboard_layout = reader.read_u64()?;
    let logical_text_utf8 = reader.read_string()?;
    let input_method_utf8 = reader.read_string()?;
    let surrounding_text_valid = reader.read_u8()?;
    if surrounding_text_valid > 1 {
        return None;
    }
    let surrounding_text_utf8 = reader.read_string()?;
    let surrounding_cursor = reader.read_u32()?;
    let surrounding_anchor = reader.read_u32()?;
    let caret_valid = reader.read_u8()?;
    if caret_valid > 1 {
        return None;
    }
    let caret_left = reader.read_i32()?;
    let caret_top = reader.read_i32()?;
    let caret_right = reader.read_i32()?;
    let caret_bottom = reader.read_i32()?;
    let caret_dpi = reader.read_u32()?;
    if !reader.done() {
        return None;
    }
    let message = KeyRequest {
        metadata: frame.metadata,
        virtual_key,
        key_flags,
        scan_code,
        extended_key: extended != 0,
        popup_allowed: popup_allowed != 0,
        keyboard_layout,
        logical_text_utf8,
        input_method_utf8,
        surrounding_text_valid: surrounding_text_valid != 0,
        surrounding_text_utf8,
        surrounding_cursor,
        surrounding_anchor,
        caret: CaretRect {
            valid: caret_valid != 0,
            left: caret_left,
            top: caret_top,
            right: caret_right,
            bottom: caret_bottom,
            dpi: caret_dpi,
        },
    };
    if !valid_key_request_payload(&message) {
        return None;
    }
    Some(message)
}

pub fn decode_key_response(frame: &FrameView<'_>) -> Option<KeyResponse> {
    if frame.message_type != MessageType::KeyResponse || !valid_key_metadata(&frame.metadata) {
        return None;
    }
    let mut reader = Reader::new(frame.body);
    let status = reader.read_u32()?;
    let handled = reader.read_u8()?;
    if handled > 1 {
        return None;
    }
    let commit_utf8 = reader.read_string()?;
    let preedit_utf8 = reader.read_string()?;
    let preedit_caret_utf8 = reader.read_u32()?;
    let candidate_count = reader.read_u32()?;
    if candidate_count as usize > MAX_CANDIDATES {
        return None;
    }
    let selected_candidate = reader.read_u32()?;
    let candidate_page = reader.read_u32()?;
    let candidate_total = reader.read_u32()?;
    let candidate_visibility = reader.read_u8()?;
    let candidate_page_size = reader.read_u32()?;
    let candidate_bulk = reader.read_u8()?;
    if candidate_bulk > 1 {
        return None;
    }
    let candidate_end = reader.read_u8()?;
    if candidate_end > 1 {
        return None;
    }
    let delete_surrounding_text = reader.read_u8()?;
    if delete_surrounding_text > 1 {
        return None;
    }
    let delete_surrounding_offset = reader.read_i32()?;
    let delete_surrounding_size = reader.read_u32()?;
    let forward_key = reader.read_u8()?;
    if forward_key > 1 {
        return None;
    }
    let forward_key_sym = reader.read_u32()?;
    let forward_key_states = reader.read_u32()?;
    let forward_key_code = reader.read_i32()?;
    let forward_key_release = reader.read_u8()?;
    if forward_key_release > 1 {
        return None;
    }
    let caret_valid = reader.read_u8()?;
    if caret_valid > 1 {
        return None;
    }
    let caret_left = reader.read_i32()?;
    let caret_top = reader.read_i32()?;
    let caret_right = reader.read_i32()?;
    let caret_bottom = reader.read_i32()?;
    let caret_dpi = reader.read_u32()?;
    let popup_allowed = reader.read_u8()?;
    if popup_allowed > 1 {
        return None;
    }
    let content_locale_utf8 = reader.read_string()?;
    let mut candidates = Vec::with_capacity(candidate_count as usize);
    for _ in 0..candidate_count {
        let id = reader.read_u64()?;
        let label_utf8 = reader.read_string()?;
        let text_utf8 = reader.read_string()?;
        let comment_utf8 = reader.read_string()?;
        candidates.push(CandidateRecord {
            id,
            label_utf8,
            text_utf8,
            comment_utf8,
        });
    }
    if !reader.done() || status > STATUS_ACCESS_DENIED {
        return None;
    }
    let message = KeyResponse {
        metadata: frame.metadata,
        status: status_from_raw(status),
        handled: handled != 0,
        commit_utf8,
        preedit_utf8,
        preedit_caret_utf8,
        candidates,
        selected_candidate,
        candidate_page,
        candidate_total,
        candidate_visibility,
        candidate_page_size,
        candidate_bulk: candidate_bulk != 0,
        candidate_end: candidate_end != 0,
        delete_surrounding_text: delete_surrounding_text != 0,
        delete_surrounding_offset,
        delete_surrounding_size,
        forward_key: forward_key != 0,
        forward_key_sym,
        forward_key_states,
        forward_key_code,
        forward_key_release: forward_key_release != 0,
        caret: CaretRect {
            valid: caret_valid != 0,
            left: caret_left,
            top: caret_top,
            right: caret_right,
            bottom: caret_bottom,
            dpi: caret_dpi,
        },
        popup_allowed: popup_allowed != 0,
        content_locale_utf8,
    };
    if !valid_key_response_payload(&message) {
        return None;
    }
    Some(message)
}

pub fn decode_candidate_select_request(frame: &FrameView<'_>) -> Option<CandidateSelectRequest> {
    if frame.message_type != MessageType::CandidateSelectRequest
        || !valid_key_metadata(&frame.metadata)
    {
        return None;
    }
    let mut reader = Reader::new(frame.body);
    let target_process_id = reader.read_u32()?;
    let candidate_id = reader.read_u64()?;
    if !reader.done() || target_process_id == 0 || candidate_id == 0 {
        return None;
    }
    Some(CandidateSelectRequest {
        metadata: frame.metadata,
        target_process_id,
        candidate_id,
    })
}

pub fn decode_candidate_select_response(frame: &FrameView<'_>) -> Option<CandidateSelectResponse> {
    if frame.message_type != MessageType::CandidateSelectResponse
        || !valid_key_metadata(&frame.metadata)
    {
        return None;
    }
    let mut reader = Reader::new(frame.body);
    let status = reader.read_u32()?;
    if !reader.done() || status > STATUS_ACCESS_DENIED {
        return None;
    }
    Some(CandidateSelectResponse {
        metadata: frame.metadata,
        status: status_from_raw(status),
    })
}

pub fn decode_state_request(frame: &FrameView<'_>) -> Option<StateRequest> {
    if frame.message_type != MessageType::StateRequest
        || !valid_key_metadata(&frame.metadata)
        || !frame.body.is_empty()
    {
        return None;
    }
    Some(StateRequest {
        metadata: frame.metadata,
    })
}

pub fn decode_engine_status_request(frame: &FrameView<'_>) -> Option<EngineStatusRequest> {
    if frame.message_type != MessageType::EngineStatusRequest
        || !valid_engine_status_metadata(&frame.metadata)
        || !frame.body.is_empty()
    {
        return None;
    }
    Some(EngineStatusRequest {
        metadata: frame.metadata,
    })
}

pub fn decode_input_method_action_request(
    frame: &FrameView<'_>,
) -> Option<InputMethodActionRequest> {
    if frame.message_type != MessageType::InputMethodActionRequest
        || !valid_key_metadata(&frame.metadata)
    {
        return None;
    }
    let mut reader = Reader::new(frame.body);
    let action = match reader.read_u32()? {
        0 => InputMethodAction::Query,
        1 => InputMethodAction::Toggle,
        _ => return None,
    };
    if !reader.done() {
        return None;
    }
    Some(InputMethodActionRequest {
        metadata: frame.metadata,
        action,
    })
}

pub fn decode_engine_status_response(frame: &FrameView<'_>) -> Option<EngineStatusResponse> {
    if frame.message_type != MessageType::EngineStatusResponse
        || !valid_engine_status_metadata(&frame.metadata)
    {
        return None;
    }
    let mut reader = Reader::new(frame.body);
    let status = reader.read_u32()?;
    let current_input_method_id = reader.read_string()?;
    let current_input_method_name = reader.read_string()?;
    let current_input_method_native_name = reader.read_string()?;
    let current_input_method_short_label = reader.read_string()?;
    if !reader.done() || status > STATUS_ACCESS_DENIED {
        return None;
    }
    let message = EngineStatusResponse {
        metadata: frame.metadata,
        status: status_from_raw(status),
        current_input_method_id,
        current_input_method_name,
        current_input_method_native_name,
        current_input_method_short_label,
    };
    if !valid_engine_status_response_payload(&message) {
        return None;
    }
    Some(message)
}

pub fn decode_status_area_request(frame: &FrameView<'_>) -> Option<StatusAreaRequest> {
    if frame.message_type != MessageType::StatusAreaRequest || !valid_key_metadata(&frame.metadata)
    {
        return None;
    }
    let mut reader = Reader::new(frame.body);
    let activate = reader.read_u32()?;
    if !reader.done() {
        return None;
    }
    Some(StatusAreaRequest {
        metadata: frame.metadata,
        activate,
    })
}

pub fn decode_status_area_response(frame: &FrameView<'_>) -> Option<StatusAreaResponse> {
    if frame.message_type != MessageType::StatusAreaResponse
        || !valid_engine_status_metadata(&frame.metadata)
    {
        return None;
    }
    let mut reader = Reader::new(frame.body);
    let status = reader.read_u32()?;
    let payload = reader.read_string()?;
    if !reader.done() || status > STATUS_ACCESS_DENIED || !valid_status_area_payload(&payload) {
        return None;
    }
    Some(StatusAreaResponse {
        metadata: frame.metadata,
        status: status_from_raw(status),
        payload,
    })
}

pub fn decode_config_request(frame: &FrameView<'_>) -> Option<ConfigRequest> {
    if frame.message_type != MessageType::ConfigRequest
        || !valid_engine_status_metadata(&frame.metadata)
    {
        return None;
    }
    let mut reader = Reader::new(frame.body);
    let operation = match reader.read_u32()? {
        0 => ConfigOperation::Get,
        1 => ConfigOperation::Set,
        _ => return None,
    };
    let uri = reader.read_string()?;
    let value = reader.read_string()?;
    if !reader.done() {
        return None;
    }
    let message = ConfigRequest {
        metadata: frame.metadata,
        operation,
        uri,
        value,
    };
    valid_config_request_payload(&message).then_some(message)
}

pub fn decode_config_response(frame: &FrameView<'_>) -> Option<ConfigResponse> {
    if frame.message_type != MessageType::ConfigResponse
        || !valid_engine_status_metadata(&frame.metadata)
    {
        return None;
    }
    let mut reader = Reader::new(frame.body);
    let status = reader.read_u32()?;
    let payload = reader.read_string()?;
    if !reader.done() || status > STATUS_ACCESS_DENIED || std::str::from_utf8(&payload).is_err() {
        return None;
    }
    Some(ConfigResponse {
        metadata: frame.metadata,
        status: status_from_raw(status),
        payload,
    })
}

pub fn decode_launcher_request(frame: &FrameView<'_>) -> Option<LauncherRequest> {
    if frame.message_type != MessageType::LauncherRequest
        || !valid_launcher_metadata(&frame.metadata)
    {
        return None;
    }
    let mut reader = Reader::new(frame.body);
    let command = reader.read_u32()?;
    if !reader.done()
        || command < LauncherCommand::StartDemand as u32
        || command > LauncherCommand::Shutdown as u32
    {
        return None;
    }
    Some(LauncherRequest {
        metadata: frame.metadata,
        command: launcher_command_from_raw(command),
    })
}

pub(super) fn launcher_command_from_raw(raw: u32) -> LauncherCommand {
    match raw {
        1 => LauncherCommand::StartDemand,
        2 => LauncherCommand::UserStop,
        3 => LauncherCommand::Resume,
        4 => LauncherCommand::BeginUpdate,
        5 => LauncherCommand::EndUpdate,
        6 => LauncherCommand::BeginUninstall,
        7 => LauncherCommand::ResetSafeMode,
        8 => LauncherCommand::Status,
        _ => LauncherCommand::Shutdown,
    }
}

pub fn decode_launcher_response(frame: &FrameView<'_>) -> Option<LauncherResponse> {
    if frame.message_type != MessageType::LauncherResponse
        || !valid_launcher_metadata(&frame.metadata)
    {
        return None;
    }
    let mut reader = Reader::new(frame.body);
    let status = reader.read_u32()?;
    let launcher_state = reader.read_u32()?;
    let engine_state = reader.read_u32()?;
    let start_disposition = reader.read_u32()?;
    let safe_mode = reader.read_u8()?;
    if safe_mode > 1 {
        return None;
    }
    let retry_after_milliseconds = reader.read_u64()?;
    let current_input_method_id = reader.read_string()?;
    let current_input_method_name = reader.read_string()?;
    let current_input_method_native_name = reader.read_string()?;
    let current_input_method_short_label = reader.read_string()?;
    if !reader.done() || status > STATUS_ACCESS_DENIED {
        return None;
    }
    let message = LauncherResponse {
        metadata: frame.metadata,
        status: status_from_raw(status),
        launcher_state,
        engine_state,
        start_disposition,
        safe_mode: safe_mode != 0,
        retry_after_milliseconds,
        current_input_method_id,
        current_input_method_name,
        current_input_method_native_name,
        current_input_method_short_label,
    };
    if !valid_launcher_response_payload(&message) {
        return None;
    }
    Some(message)
}
