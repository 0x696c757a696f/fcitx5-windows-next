#![forbid(unsafe_code)]

//! Which metadata and payloads a frame may carry.

use super::*;

pub(super) fn is_request(message_type: MessageType) -> bool {
    matches!(
        message_type,
        MessageType::HelloRequest
            | MessageType::KeyRequest
            | MessageType::LauncherRequest
            | MessageType::CandidateSelectRequest
            | MessageType::StateRequest
            | MessageType::EngineStatusRequest
            | MessageType::InputMethodActionRequest
            | MessageType::ConfigRequest
            | MessageType::StatusAreaRequest
    )
}

pub(super) fn valid_metadata(message_type: MessageType, metadata: &Metadata) -> bool {
    if metadata.request_id == 0 {
        return false;
    }
    if is_request(message_type) {
        metadata.response_to == 0
    } else {
        metadata.response_to != 0
    }
}

pub(super) fn valid_hello_request_metadata(metadata: &Metadata) -> bool {
    metadata.engine_epoch == 0
        && metadata.context_id == 0
        && metadata.composition_id == 0
        && metadata.revision == 0
}

pub(super) fn valid_hello_response_metadata(metadata: &Metadata) -> bool {
    metadata.engine_epoch != 0
        && metadata.context_id == 0
        && metadata.composition_id == 0
        && metadata.revision == 0
}

pub(super) fn valid_key_metadata(metadata: &Metadata) -> bool {
    metadata.engine_epoch != 0 && metadata.context_id != 0
}

pub(super) fn valid_engine_status_metadata(metadata: &Metadata) -> bool {
    metadata.engine_epoch != 0
        && metadata.context_id == 0
        && metadata.composition_id == 0
        && metadata.revision == 0
}

pub(super) fn valid_launcher_metadata(metadata: &Metadata) -> bool {
    metadata.context_id == 0 && metadata.composition_id == 0 && metadata.revision == 0
}

pub(super) fn valid_caret(caret: &CaretRect) -> bool {
    if !caret.valid {
        return caret.left == 0
            && caret.top == 0
            && caret.right == 0
            && caret.bottom == 0
            && caret.dpi == 96;
    }
    caret.left >= -COORDINATE_LIMIT
        && caret.top >= -COORDINATE_LIMIT
        && caret.right <= COORDINATE_LIMIT
        && caret.bottom <= COORDINATE_LIMIT
        && caret.right >= caret.left
        && caret.bottom >= caret.top
        && caret.dpi >= 48
        && caret.dpi <= 960
}

/// Byte-structure UTF-8 check matching the C++ implementation exactly.
/// Returns the code-point count when the text is structurally valid.
pub(super) fn utf8_code_point_count(text: &[u8]) -> Option<usize> {
    let mut count = 0usize;
    let mut index = 0usize;
    while index < text.len() {
        let byte = text[index];
        let length = if byte & 0x80 == 0 {
            1
        } else if byte & 0xe0 == 0xc0 {
            if byte < 0xc2 {
                return None;
            }
            2
        } else if byte & 0xf0 == 0xe0 {
            3
        } else if byte & 0xf8 == 0xf0 {
            if byte > 0xf4 {
                return None;
            }
            4
        } else {
            return None;
        };
        if index + length > text.len() {
            return None;
        }
        for offset in 1..length {
            if text[index + offset] & 0xc0 != 0x80 {
                return None;
            }
        }
        index += length;
        count += 1;
    }
    Some(count)
}

pub(super) fn valid_surrounding_text(message: &KeyRequest) -> bool {
    if !message.surrounding_text_valid {
        return message.surrounding_text_utf8.is_empty()
            && message.surrounding_cursor == 0
            && message.surrounding_anchor == 0;
    }
    if message.surrounding_text_utf8.len() > MAX_SURROUNDING_TEXT_UTF8 {
        return false;
    }
    match utf8_code_point_count(&message.surrounding_text_utf8) {
        Some(length) => {
            message.surrounding_cursor as usize <= length
                && message.surrounding_anchor as usize <= length
        }
        None => false,
    }
}

pub(super) fn valid_input_method_text(text: &[u8], maximum_bytes: usize) -> bool {
    text.len() <= maximum_bytes && utf8_code_point_count(text).is_some()
}

pub(super) fn valid_input_method_status(
    id: &[u8],
    name: &[u8],
    native_name: &[u8],
    short_label: &[u8],
) -> bool {
    valid_input_method_text(id, MAX_INPUT_METHOD_ID_UTF8)
        && valid_input_method_text(name, MAX_INPUT_METHOD_NAME_UTF8)
        && valid_input_method_text(native_name, MAX_INPUT_METHOD_NAME_UTF8)
        && valid_input_method_text(short_label, MAX_INPUT_METHOD_NAME_UTF8)
}

pub(super) fn valid_launcher_response_payload(message: &LauncherResponse) -> bool {
    valid_input_method_status(
        &message.current_input_method_id,
        &message.current_input_method_name,
        &message.current_input_method_native_name,
        &message.current_input_method_short_label,
    )
}

pub(super) fn valid_engine_status_response_payload(message: &EngineStatusResponse) -> bool {
    valid_input_method_status(
        &message.current_input_method_id,
        &message.current_input_method_name,
        &message.current_input_method_native_name,
        &message.current_input_method_short_label,
    )
}

pub(super) fn valid_content_locale(locale: &[u8]) -> bool {
    locale.len() <= MAX_LOCALE_UTF8
        && locale
            .iter()
            .copied()
            .all(|character| character.is_ascii_alphanumeric() || character == b'-')
}

pub(super) fn valid_key_response_payload(message: &KeyResponse) -> bool {
    if message.commit_utf8.len() > MAX_COMMIT_UTF8
        || message.preedit_utf8.len() > MAX_PREEDIT_UTF8
        || message.preedit_caret_utf8 as usize > message.preedit_utf8.len()
        || message.candidates.len() > MAX_CANDIDATES
        || message.candidate_visibility > 2
        || message.candidate_page_size as usize > MAX_CANDIDATES
        || (message.selected_candidate != u32::MAX
            && message.selected_candidate as usize >= message.candidates.len())
        || message.candidate_total < message.candidates.len() as u32
        || !valid_caret(&message.caret)
    {
        return false;
    }
    if message.candidate_visibility == 0 && !message.candidates.is_empty() {
        return false;
    }
    if !message.delete_surrounding_text
        && (message.delete_surrounding_offset != 0 || message.delete_surrounding_size != 0)
    {
        return false;
    }
    if !message.forward_key
        && (message.forward_key_sym != 0
            || message.forward_key_states != 0
            || message.forward_key_code != 0
            || message.forward_key_release)
    {
        return false;
    }
    if !valid_content_locale(&message.content_locale_utf8) {
        return false;
    }
    message.candidates.iter().all(|candidate| {
        candidate.id != 0
            && candidate.label_utf8.len() <= MAX_CANDIDATE_FIELD_UTF8
            && candidate.text_utf8.len() <= MAX_CANDIDATE_FIELD_UTF8
            && candidate.comment_utf8.len() <= MAX_CANDIDATE_FIELD_UTF8
    })
}

pub(super) fn valid_key_request_payload(message: &KeyRequest) -> bool {
    (message.key_flags & !KNOWN_KEY_FLAGS) == 0
        && message.scan_code <= 0xff
        && message.logical_text_utf8.len() <= MAX_LOGICAL_KEY_UTF8
        && message.input_method_utf8.len() <= MAX_INPUT_METHOD_ID_UTF8
        && valid_surrounding_text(message)
        && valid_caret(&message.caret)
}

pub(super) fn maximum_frame_size(message_type: MessageType) -> usize {
    if matches!(
        message_type,
        MessageType::LauncherRequest
            | MessageType::LauncherResponse
            | MessageType::ConfigRequest
            | MessageType::ConfigResponse
    ) {
        MAX_CONTROL_FRAME_SIZE
    } else {
        MAX_HOT_FRAME_SIZE
    }
}

pub(super) fn status_in_range(status: Status) -> bool {
    (status as u32) <= STATUS_ACCESS_DENIED
}
