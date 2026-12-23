#![forbid(unsafe_code)]

//! Structures shared with C callers and the Win32 structures the crate reads.

use super::*;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Fcitx5WindowsCommonBasicFileIdentity {
    pub status: u8,
    pub volume_serial_number: u32,
    pub file_index_high: u32,
    pub file_index_low: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Fcitx5WindowsCommonExecutableFileIdentity {
    pub status: u8,
    pub contains_reparse_point: u8,
    pub volume_serial_number: u32,
    pub file_index_high: u32,
    pub file_index_low: u32,
    pub number_of_links: u32,
    pub final_path_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Fcitx5WindowsCommonProcessSession {
    pub status: u8,
    pub session_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Fcitx5WindowsCommonProcessIdentity {
    pub status: u8,
    pub service_account: u8,
    pub session_id: u32,
    pub user_sid_len: usize,
    pub executable_path_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Fcitx5WindowsCommonCurrentIdentity {
    pub status: u8,
    pub service_account: u8,
    pub secure_desktop: u8,
    pub process_id: u32,
    pub session_id: u32,
    pub user_sid_len: usize,
    pub executable_path_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Fcitx5WindowsCommonProcessExecutableIdentity {
    pub status: u8,
    pub service_account: u8,
    pub executable_file_status: u8,
    pub executable_file_contains_reparse_point: u8,
    pub session_id: u32,
    pub executable_file_volume_serial_number: u32,
    pub executable_file_index_high: u32,
    pub executable_file_index_low: u32,
    pub executable_file_number_of_links: u32,
    pub user_sid_len: usize,
    pub executable_path_len: usize,
    pub executable_final_path_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Fcitx5WindowsCommonVerifiedPipeClient {
    pub status: u8,
    pub service_account: u8,
    pub executable_file_status: u8,
    pub executable_file_contains_reparse_point: u8,
    pub process_id: u32,
    pub session_id: u32,
    pub executable_file_volume_serial_number: u32,
    pub executable_file_index_high: u32,
    pub executable_file_index_low: u32,
    pub executable_file_number_of_links: u32,
    pub user_sid_len: usize,
    pub executable_path_len: usize,
    pub executable_final_path_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Fcitx5WindowsCommonPipeTransact {
    pub status: u8,
    pub response_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Fcitx5WindowsCommonPipeTransactWithError {
    pub status: u8,
    pub failure_error: u32,
    pub response_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Fcitx5WindowsCommonHelloResponseScalars {
    pub status: u8,
    pub handshake_complete: u8,
    pub engine_epoch: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Fcitx5WindowsCommonKeyResponseScalarInput {
    pub response_to: u64,
    pub engine_epoch: u64,
    pub session_id: u32,
    pub context_id: u64,
    pub composition_id: u64,
    pub revision: u64,
    pub status: u32,
    pub expected_request_id: u64,
    pub expected_engine_epoch: u64,
    pub expected_session_id: u32,
    pub expected_context_id: u64,
    pub previous_revision: u64,
    pub handled: u8,
    pub selected_candidate: u32,
    pub candidate_page: u32,
    pub candidate_total: u32,
    pub candidate_visibility: u8,
    pub delete_surrounding_text: u8,
    pub delete_surrounding_offset: i32,
    pub delete_surrounding_size: u32,
    pub forward_key: u8,
    pub forward_key_sym: u32,
    pub forward_key_states: u32,
    pub forward_key_code: i32,
    pub forward_key_release: u8,
    pub caret_valid: u8,
    pub caret_left: i32,
    pub caret_top: i32,
    pub caret_right: i32,
    pub caret_bottom: i32,
    pub caret_dpi: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Fcitx5WindowsCommonKeyResponseScalars {
    pub status: u8,
    pub handled: u8,
    pub delete_surrounding_text: u8,
    pub forward_key: u8,
    pub forward_key_release: u8,
    pub caret_valid: u8,
    pub engine_epoch: u64,
    pub context_composition_id: u64,
    pub context_revision: u64,
    pub result_composition_id: u64,
    pub result_revision: u64,
    pub selected_candidate: u32,
    pub candidate_page: u32,
    pub candidate_total: u32,
    pub delete_surrounding_offset: i32,
    pub delete_surrounding_size: u32,
    pub forward_key_sym: u32,
    pub forward_key_states: u32,
    pub forward_key_code: i32,
    pub caret_left: i32,
    pub caret_top: i32,
    pub caret_right: i32,
    pub caret_bottom: i32,
    pub caret_dpi: u32,
    pub candidate_visibility: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Fcitx5WindowsCommonLauncherResponseScalarInput {
    pub request_id: u64,
    pub response_to: u64,
    pub engine_epoch: u64,
    pub session_id: u32,
    pub context_id: u64,
    pub composition_id: u64,
    pub revision: u64,
    pub status: u32,
    pub launcher_state: u32,
    pub engine_state: u32,
    pub start_disposition: u32,
    pub safe_mode: u8,
    pub retry_after_milliseconds: u64,
    pub expected_request_id: u64,
    pub expected_session_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Fcitx5WindowsCommonLauncherResponseScalars {
    pub status: u8,
    pub response_status: u32,
    pub launcher_state: u32,
    pub engine_state: u32,
    pub start_disposition: u32,
    pub safe_mode: u8,
    pub request_id: u64,
    pub response_to: u64,
    pub engine_epoch: u64,
    pub session_id: u32,
    pub context_id: u64,
    pub composition_id: u64,
    pub revision: u64,
    pub retry_after_milliseconds: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Fcitx5WindowsCommonCurrentExecutableIdentity {
    pub status: u8,
    pub service_account: u8,
    pub secure_desktop: u8,
    pub executable_file_status: u8,
    pub executable_file_contains_reparse_point: u8,
    pub process_id: u32,
    pub session_id: u32,
    pub executable_file_volume_serial_number: u32,
    pub executable_file_index_high: u32,
    pub executable_file_index_low: u32,
    pub executable_file_number_of_links: u32,
    pub user_sid_len: usize,
    pub executable_path_len: usize,
    pub executable_final_path_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct SidAndAttributes {
    pub(super) sid: *mut c_void,
    pub(super) attributes: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct TokenUser {
    pub(super) user: SidAndAttributes,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Overlapped {
    pub(super) internal: usize,
    pub(super) internal_high: usize,
    pub(super) offset: u32,
    pub(super) offset_high: u32,
    pub(super) event: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct FileTime {
    pub(super) low_date_time: u32,
    pub(super) high_date_time: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct ByHandleFileInformation {
    pub(super) file_attributes: u32,
    pub(super) creation_time: FileTime,
    pub(super) last_access_time: FileTime,
    pub(super) last_write_time: FileTime,
    pub(super) volume_serial_number: u32,
    pub(super) file_size_high: u32,
    pub(super) file_size_low: u32,
    pub(super) number_of_links: u32,
    pub(super) file_index_high: u32,
    pub(super) file_index_low: u32,
}
