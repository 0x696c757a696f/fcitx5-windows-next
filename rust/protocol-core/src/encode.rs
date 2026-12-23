#![forbid(unsafe_code)]

//! Message encoders.

use super::*;

pub fn encode_hello_request(message: &HelloRequest) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::HelloRequest, &message.metadata)
        || !valid_hello_request_metadata(&message.metadata)
        || (message.client_architecture_bits != 32 && message.client_architecture_bits != 64)
        || message.client_process_id == 0
    {
        return None;
    }
    let mut writer = Writer::new(MessageType::HelloRequest, &message.metadata);
    writer.append_u32(message.client_architecture_bits);
    writer.append_u32(message.client_process_id);
    if message.notification_event != 0 {
        writer.append_u64(message.notification_event);
    }
    Some(writer.finish())
}

pub fn encode_hello_response(message: &HelloResponse) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::HelloResponse, &message.metadata)
        || !valid_hello_response_metadata(&message.metadata)
        || (message.server_architecture_bits != 32 && message.server_architecture_bits != 64)
        || !status_in_range(message.status)
    {
        return None;
    }
    let mut writer = Writer::new(MessageType::HelloResponse, &message.metadata);
    writer.append_u32(message.status as u32);
    writer.append_u32(message.server_architecture_bits);
    Some(writer.finish())
}

pub fn encode_key_request(message: &KeyRequest) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::KeyRequest, &message.metadata)
        || !valid_key_metadata(&message.metadata)
        || !valid_key_request_payload(message)
    {
        return None;
    }
    let mut writer = Writer::new(MessageType::KeyRequest, &message.metadata);
    writer.append_u32(message.virtual_key);
    writer.append_u32(message.key_flags);
    writer.append_u32(message.scan_code);
    writer.append_u8(message.extended_key as u8);
    writer.append_u8(message.popup_allowed as u8);
    writer.append_u64(message.keyboard_layout);
    writer.append_string(&message.logical_text_utf8);
    writer.append_string(&message.input_method_utf8);
    writer.append_u8(message.surrounding_text_valid as u8);
    writer.append_string(&message.surrounding_text_utf8);
    writer.append_u32(message.surrounding_cursor);
    writer.append_u32(message.surrounding_anchor);
    writer.append_u8(message.caret.valid as u8);
    writer.append_i32(message.caret.left);
    writer.append_i32(message.caret.top);
    writer.append_i32(message.caret.right);
    writer.append_i32(message.caret.bottom);
    writer.append_u32(message.caret.dpi);
    Some(writer.finish())
}

pub fn encode_key_response(message: &KeyResponse) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::KeyResponse, &message.metadata)
        || !valid_key_metadata(&message.metadata)
        || !valid_key_response_payload(message)
        || !status_in_range(message.status)
    {
        return None;
    }
    let mut writer = Writer::new(MessageType::KeyResponse, &message.metadata);
    writer.append_u32(message.status as u32);
    writer.append_u8(message.handled as u8);
    writer.append_string(&message.commit_utf8);
    writer.append_string(&message.preedit_utf8);
    writer.append_u32(message.preedit_caret_utf8);
    writer.append_u32(message.candidates.len() as u32);
    writer.append_u32(message.selected_candidate);
    writer.append_u32(message.candidate_page);
    writer.append_u32(message.candidate_total);
    writer.append_u8(message.candidate_visibility);
    writer.append_u32(message.candidate_page_size);
    writer.append_u8(message.candidate_bulk as u8);
    writer.append_u8(message.candidate_end as u8);
    writer.append_u8(message.delete_surrounding_text as u8);
    writer.append_i32(message.delete_surrounding_offset);
    writer.append_u32(message.delete_surrounding_size);
    writer.append_u8(message.forward_key as u8);
    writer.append_u32(message.forward_key_sym);
    writer.append_u32(message.forward_key_states);
    writer.append_i32(message.forward_key_code);
    writer.append_u8(message.forward_key_release as u8);
    writer.append_u8(message.caret.valid as u8);
    writer.append_i32(message.caret.left);
    writer.append_i32(message.caret.top);
    writer.append_i32(message.caret.right);
    writer.append_i32(message.caret.bottom);
    writer.append_u32(message.caret.dpi);
    writer.append_u8(message.popup_allowed as u8);
    writer.append_string(&message.content_locale_utf8);
    for candidate in &message.candidates {
        writer.append_u64(candidate.id);
        writer.append_string(&candidate.label_utf8);
        writer.append_string(&candidate.text_utf8);
        writer.append_string(&candidate.comment_utf8);
    }
    Some(writer.finish())
}

pub fn encode_candidate_select_request(message: &CandidateSelectRequest) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::CandidateSelectRequest, &message.metadata)
        || !valid_key_metadata(&message.metadata)
        || message.target_process_id == 0
        || message.candidate_id == 0
    {
        return None;
    }
    let mut writer = Writer::new(MessageType::CandidateSelectRequest, &message.metadata);
    writer.append_u32(message.target_process_id);
    writer.append_u64(message.candidate_id);
    Some(writer.finish())
}

pub fn encode_candidate_select_response(message: &CandidateSelectResponse) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::CandidateSelectResponse, &message.metadata)
        || !valid_key_metadata(&message.metadata)
        || !status_in_range(message.status)
    {
        return None;
    }
    let mut writer = Writer::new(MessageType::CandidateSelectResponse, &message.metadata);
    writer.append_u32(message.status as u32);
    Some(writer.finish())
}

pub fn encode_state_request(message: &StateRequest) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::StateRequest, &message.metadata)
        || !valid_key_metadata(&message.metadata)
    {
        return None;
    }
    let writer = Writer::new(MessageType::StateRequest, &message.metadata);
    Some(writer.finish())
}

pub fn encode_engine_status_request(message: &EngineStatusRequest) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::EngineStatusRequest, &message.metadata)
        || !valid_engine_status_metadata(&message.metadata)
    {
        return None;
    }
    let writer = Writer::new(MessageType::EngineStatusRequest, &message.metadata);
    Some(writer.finish())
}

pub fn encode_input_method_action_request(message: &InputMethodActionRequest) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::InputMethodActionRequest, &message.metadata)
        || !valid_key_metadata(&message.metadata)
    {
        return None;
    }
    let mut writer = Writer::new(MessageType::InputMethodActionRequest, &message.metadata);
    writer.append_u32(message.action as u32);
    Some(writer.finish())
}

pub fn encode_engine_status_response(message: &EngineStatusResponse) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::EngineStatusResponse, &message.metadata)
        || !valid_engine_status_metadata(&message.metadata)
        || !valid_engine_status_response_payload(message)
        || !status_in_range(message.status)
    {
        return None;
    }
    let mut writer = Writer::new(MessageType::EngineStatusResponse, &message.metadata);
    writer.append_u32(message.status as u32);
    writer.append_string(&message.current_input_method_id);
    writer.append_string(&message.current_input_method_name);
    writer.append_string(&message.current_input_method_native_name);
    writer.append_string(&message.current_input_method_short_label);
    Some(writer.finish())
}

pub fn encode_status_area_request(message: &StatusAreaRequest) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::StatusAreaRequest, &message.metadata)
        || !valid_key_metadata(&message.metadata)
    {
        return None;
    }
    let mut writer = Writer::new(MessageType::StatusAreaRequest, &message.metadata);
    writer.append_u32(message.activate);
    Some(writer.finish())
}

pub(super) fn valid_status_area_payload(payload: &[u8]) -> bool {
    payload.len() <= MAX_STATUS_AREA_PAYLOAD_UTF8 && std::str::from_utf8(payload).is_ok()
}

pub fn encode_status_area_response(message: &StatusAreaResponse) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::StatusAreaResponse, &message.metadata)
        || !valid_engine_status_metadata(&message.metadata)
        || !status_in_range(message.status)
        || !valid_status_area_payload(&message.payload)
    {
        return None;
    }
    let mut writer = Writer::new(MessageType::StatusAreaResponse, &message.metadata);
    writer.append_u32(message.status as u32);
    writer.append_string(&message.payload);
    Some(writer.finish())
}

pub(super) fn valid_config_request_payload(message: &ConfigRequest) -> bool {
    !message.uri.is_empty()
        && message.uri.len() <= MAX_CONFIG_URI_UTF8
        && message.uri.starts_with(b"fcitx://config/")
        && std::str::from_utf8(&message.uri).is_ok()
        && std::str::from_utf8(&message.value).is_ok()
        && (message.operation == ConfigOperation::Set || message.value.is_empty())
}

pub fn encode_config_request(message: &ConfigRequest) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::ConfigRequest, &message.metadata)
        || !valid_engine_status_metadata(&message.metadata)
        || !valid_config_request_payload(message)
    {
        return None;
    }
    let mut writer = Writer::new(MessageType::ConfigRequest, &message.metadata);
    writer.append_u32(message.operation as u32);
    writer.append_string(&message.uri);
    writer.append_string(&message.value);
    let bytes = writer.finish();
    (bytes.len() <= MAX_CONTROL_FRAME_SIZE).then_some(bytes)
}

pub fn encode_config_response(message: &ConfigResponse) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::ConfigResponse, &message.metadata)
        || !valid_engine_status_metadata(&message.metadata)
        || !status_in_range(message.status)
        || std::str::from_utf8(&message.payload).is_err()
    {
        return None;
    }
    let mut writer = Writer::new(MessageType::ConfigResponse, &message.metadata);
    writer.append_u32(message.status as u32);
    writer.append_string(&message.payload);
    let bytes = writer.finish();
    (bytes.len() <= MAX_CONTROL_FRAME_SIZE).then_some(bytes)
}

pub fn encode_launcher_request(message: &LauncherRequest) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::LauncherRequest, &message.metadata)
        || !valid_launcher_metadata(&message.metadata)
        || (message.command as u32) < LauncherCommand::StartDemand as u32
        || (message.command as u32) > LauncherCommand::Shutdown as u32
    {
        return None;
    }
    let mut writer = Writer::new(MessageType::LauncherRequest, &message.metadata);
    writer.append_u32(message.command as u32);
    Some(writer.finish())
}

pub fn encode_launcher_response(message: &LauncherResponse) -> Option<Vec<u8>> {
    if !valid_metadata(MessageType::LauncherResponse, &message.metadata)
        || !valid_launcher_metadata(&message.metadata)
        || !valid_launcher_response_payload(message)
        || !status_in_range(message.status)
    {
        return None;
    }
    let mut writer = Writer::new(MessageType::LauncherResponse, &message.metadata);
    writer.append_u32(message.status as u32);
    writer.append_u32(message.launcher_state);
    writer.append_u32(message.engine_state);
    writer.append_u32(message.start_disposition);
    writer.append_u8(message.safe_mode as u8);
    writer.append_u64(message.retry_after_milliseconds);
    writer.append_string(&message.current_input_method_id);
    writer.append_string(&message.current_input_method_name);
    writer.append_string(&message.current_input_method_native_name);
    writer.append_string(&message.current_input_method_short_label);
    Some(writer.finish())
}
