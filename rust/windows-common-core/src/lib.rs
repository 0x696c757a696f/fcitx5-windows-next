#![deny(unsafe_op_in_unsafe_fn)]
// 084: per-site SAFETY documentation is enforced by clippy; keep it green.
#![warn(clippy::undocumented_unsafe_blocks)]
// Rust-owned opaque candidate-select client used by the C++ Candidate
// renderer host (078 Stage 1).
mod candidate_select_client;
pub mod engine_client;
pub use candidate_select_client::safe::CandidateSelectClient;

use std::env;
use std::ffi::{c_void, OsStr, OsString};
use std::fs;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const VERSION_FALLBACK: &str = env!("CARGO_PKG_VERSION");
const RELEASE_CHANNEL_FALLBACK: &str = "stable";
const ENDPOINT_MAX_WIDE_UNITS: usize = 32_768;
const SMALL_TEXT_FILE_MAX_BYTES: u64 = 64 * 1024;
const MAX_DWORD_MINUS_ONE: u64 = u32::MAX as u64 - 1;
const IPC_MAGIC: u32 = 0x3457_4346;
const IPC_VERSION: u16 = 14;
const IPC_HEADER_SIZE: usize = 64;
const IPC_MAX_HOT_FRAME_SIZE: usize = 256 * 1024;
/// Settings' configuration request and response (types 13 and 14) may carry
/// a whole configuration description, so they use the control frame limit.
const IPC_MAX_CONTROL_FRAME_SIZE: usize = 1024 * 1024;
const IPC_CONFIG_REQUEST_TYPE: u16 = 13;
const IPC_CONFIG_RESPONSE_TYPE: u16 = 14;
const IPC_STATUS_AREA_RESPONSE_TYPE: u16 = 16;
const ERROR_INVALID_DATA: u32 = 13;
const ERROR_ALREADY_EXISTS: u32 = 183;
const ERROR_SUCCESS: i32 = 0;
const ERROR_TIMEOUT: u32 = 1460;
const KF_FLAG_CREATE: u32 = 0x0000_8000;
const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
const HKEY_CURRENT_USER: *mut c_void = 0x8000_0001usize as *mut c_void;
const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
const PIPE_WAIT: u32 = 0x0000_0000;
const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;
const WAIT_OBJECT_0: u32 = 0;
const DEFAULT_CHARSET: u8 = 1;
const LF_FACESIZE: usize = 32;
static NEXT_LAUNCHER_REQUEST_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_PIPE_CLIENT_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
struct LogFontW {
    height: i32,
    width: i32,
    escapement: i32,
    orientation: i32,
    weight: i32,
    italic: u8,
    underline: u8,
    strike_out: u8,
    char_set: u8,
    out_precision: u8,
    clip_precision: u8,
    quality: u8,
    pitch_and_family: u8,
    face_name: [u16; LF_FACESIZE],
}

impl Default for LogFontW {
    fn default() -> Self {
        Self {
            height: 0,
            width: 0,
            escapement: 0,
            orientation: 0,
            weight: 0,
            italic: 0,
            underline: 0,
            strike_out: 0,
            char_set: DEFAULT_CHARSET,
            out_precision: 0,
            clip_precision: 0,
            quality: 0,
            pitch_and_family: 0,
            face_name: [0; LF_FACESIZE],
        }
    }
}

const FOLDERID_LOCAL_APP_DATA: Guid = Guid {
    data1: 0xf1b3_2785,
    data2: 0x6fba,
    data3: 0x4fcf,
    data4: [0x9d, 0x55, 0x7b, 0x8e, 0x7f, 0x15, 0x70, 0x91],
};

fn version() -> &'static str {
    option_env!("FCITX_WINDOWS_VERSION").unwrap_or(VERSION_FALLBACK)
}

fn release_channel() -> &'static str {
    option_env!("FCITX_RELEASE_CHANNEL_NAME").unwrap_or(RELEASE_CHANNEL_FALLBACK)
}

fn pipe_prefix() -> &'static str {
    match release_channel() {
        "beta" => "Fcitx5WindowsNext.beta.v2",
        "nightly" => "Fcitx5WindowsNext.nightly.v2",
        _ => "Fcitx5WindowsNext.stable.v2",
    }
}

fn local_object_prefix() -> &'static str {
    match release_channel() {
        "beta" => "Fcitx5WindowsNext.Beta",
        "nightly" => "Fcitx5WindowsNext.Nightly",
        _ => "Fcitx5WindowsNext.Stable",
    }
}

fn valid_channel(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn valid_generation(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn wide_string_from_raw(text: *const u16, len: usize) -> Option<String> {
    if text.is_null() {
        return (len == 0).then(String::new);
    }
    // SAFETY: The caller supplies exactly `len` readable UTF-16 code units. The
    // slice is copied into an owned String and not retained.
    String::from_utf16(unsafe { std::slice::from_raw_parts(text, len) }).ok()
}

fn write_wide_string(value: &str, out: *mut u16, capacity: usize) -> usize {
    let wide: Vec<u16> = value.encode_utf16().collect();
    write_wide_units(&wide, out, capacity)
}

fn write_wide_path(value: &Path, out: *mut u16, capacity: usize) -> usize {
    let wide: Vec<u16> = value.as_os_str().encode_wide().collect();
    write_wide_units(&wide, out, capacity)
}

fn write_wide_units(wide: &[u16], out: *mut u16, capacity: usize) -> usize {
    if !out.is_null() && capacity != 0 {
        let count = wide.len().min(capacity);
        if count != 0 {
            // SAFETY: The caller supplied writable storage for `capacity` u16
            // values. We copy at most that many initialized code units.
            unsafe { std::ptr::copy_nonoverlapping(wide.as_ptr(), out, count) };
        }
    }
    wide.len()
}

fn path_from_raw(path: *const u16, len: usize) -> Option<PathBuf> {
    let value = wide_string_from_raw(path, len)?;
    (!value.is_empty()).then(|| PathBuf::from(value))
}

fn environment_generation() -> Option<String> {
    env::var("FCITX5_RELEASE_GENERATION")
        .ok()
        .filter(|value| valid_generation(value))
}

fn read_small_text_file(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > SMALL_TEXT_FILE_MAX_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn parse_plain_generation(bytes: &str) -> Option<String> {
    let candidate = bytes.trim_matches(['\n', '\r', ' ', '\t']);
    (candidate.is_ascii() && valid_generation(candidate)).then(|| candidate.to_owned())
}

fn parse_current_generation(json: &str) -> Option<String> {
    let key_position = json.find("\"current_generation\"")?;
    let colon = json[key_position..].find(':')? + key_position;
    let mut quote = colon + 1;
    while let Some(character) = json.as_bytes().get(quote) {
        if !matches!(character, b' ' | b'\t' | b'\r' | b'\n') {
            break;
        }
        quote += 1;
    }
    if json.as_bytes().get(quote) != Some(&b'"') {
        return None;
    }
    let begin = quote + 1;
    let end = json[begin..].find('"')? + begin;
    if end == begin {
        return None;
    }
    let candidate = &json[begin..end];
    (candidate.is_ascii() && valid_generation(candidate)).then(|| candidate.to_owned())
}

fn leaf_lower(path: &Path) -> String {
    path.file_name()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn install_root_for_module(module_path: &Path) -> Option<PathBuf> {
    let directory = module_path.parent()?;
    let parent_name = leaf_lower(directory);
    let grand_parent = directory.parent().unwrap_or_else(|| Path::new(""));
    let grand_parent_name = leaf_lower(grand_parent);
    if matches!(parent_name.as_str(), "x64" | "x86" | "arm64") && grand_parent_name == "tsf" {
        return directory.parent()?.parent().map(Path::to_path_buf);
    }
    if parent_name == "bin"
        && directory
            .parent()
            .and_then(|path| path.file_name())
            .and_then(|value| value.to_str())
            .is_some_and(valid_generation)
        && directory
            .parent()
            .and_then(Path::parent)
            .is_some_and(|path| leaf_lower(path) == "runtime")
    {
        return directory
            .parent()?
            .parent()?
            .parent()
            .map(Path::to_path_buf);
    }
    if matches!(parent_name.as_str(), "bin" | "management") {
        return directory.parent().map(Path::to_path_buf);
    }
    if directory
        .file_name()
        .and_then(|value| value.to_str())
        .is_some_and(valid_generation)
        && grand_parent_name == "runtime"
    {
        return directory.parent()?.parent().map(Path::to_path_buf);
    }
    None
}

fn runtime_generation_for_runtime_module(module_path: &Path) -> Option<String> {
    let directory = module_path.parent()?;
    if leaf_lower(directory) == "bin"
        && directory
            .parent()
            .and_then(|path| path.file_name())
            .and_then(|value| value.to_str())
            .is_some_and(valid_generation)
        && directory
            .parent()
            .and_then(Path::parent)
            .is_some_and(|path| leaf_lower(path) == "runtime")
    {
        return directory
            .parent()?
            .file_name()
            .and_then(|value| value.to_str())
            .map(ToOwned::to_owned);
    }
    if directory
        .parent()
        .is_none_or(|path| leaf_lower(path) != "runtime")
    {
        return None;
    }
    let generation = directory.file_name()?.to_str()?;
    valid_generation(generation).then(|| generation.to_owned())
}

fn current_runtime_generation_from_install_root(root: &Path) -> Option<String> {
    if let Some(generation) = environment_generation() {
        return Some(generation);
    }
    if root.as_os_str().is_empty() {
        return None;
    }
    parse_current_generation(&read_small_text_file(&root.join("current.json"))?)
}

fn current_runtime_generation_for_module(module_path: &Path) -> Option<String> {
    if let Some(generation) = environment_generation() {
        return Some(generation);
    }
    if module_path.as_os_str().is_empty() {
        return None;
    }
    if let Some(generation) = runtime_generation_for_runtime_module(module_path) {
        return Some(generation);
    }
    if let Some(generation) = module_path
        .parent()
        .and_then(|directory| read_small_text_file(&directory.join("fcitx5-tsf.generation")))
        .and_then(|bytes| parse_plain_generation(&bytes))
    {
        return Some(generation);
    }
    let root = install_root_for_module(module_path)?;
    current_runtime_generation_from_install_root(&root)
}

fn portable_data_root_for_module(module_path: &Path) -> Option<PathBuf> {
    if module_path.as_os_str().is_empty() {
        return None;
    }
    if let Some(root) = install_root_for_module(module_path) {
        if root.join("portable.flag").exists() {
            return Some(root.join("data"));
        }
    }
    let directory = module_path.parent()?;
    if directory.join("portable.flag").exists() {
        return Some(directory.join("data"));
    }
    let parent = directory.parent()?;
    parent
        .join("portable.flag")
        .exists()
        .then(|| parent.join("data"))
}

fn release_data_directory_from_raw(path: *const u16, len: usize) -> Option<PathBuf> {
    let directory = path_from_raw(path, len)?;
    let mut components = directory.components();
    let first = components.next()?;
    if !matches!(first, Component::Normal(_))
        || !components.all(|component| matches!(component, Component::Normal(_)))
    {
        return None;
    }
    Some(directory)
}

fn local_app_data_root() -> Option<PathBuf> {
    let mut local_app_data: *mut u16 = std::ptr::null_mut();
    // SAFETY: FOLDERID_LOCAL_APP_DATA is a stable KNOWNFOLDERID, the token is
    // null for the current user, and `local_app_data` is an out pointer freed
    // with CoTaskMemFree on success.
    let status = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_LOCAL_APP_DATA,
            KF_FLAG_CREATE,
            std::ptr::null_mut(),
            &mut local_app_data,
        )
    };
    if status < 0 || local_app_data.is_null() {
        return None;
    }
    let mut len = 0usize;
    // SAFETY: SHGetKnownFolderPath returns a NUL-terminated UTF-16 string.
    unsafe {
        while *local_app_data.add(len) != 0 {
            len += 1;
        }
    }
    // SAFETY: `len` was measured up to the terminating NUL.
    let path = PathBuf::from(OsString::from_wide(unsafe {
        std::slice::from_raw_parts(local_app_data, len)
    }));
    // SAFETY: Buffer ownership belongs to the caller and is released with
    // CoTaskMemFree according to SHGetKnownFolderPath.
    unsafe {
        CoTaskMemFree(local_app_data.cast());
    }
    Some(path)
}

fn default_data_root_for_module_with_local<F>(
    module_path: &Path,
    data_directory: &Path,
    local_app_data: F,
) -> Option<PathBuf>
where
    F: FnOnce() -> Option<PathBuf>,
{
    if let Some(root) = portable_data_root_for_module(module_path) {
        return Some(root);
    }
    local_app_data().map(|root| root.join(data_directory))
}

fn default_data_root_for_module(module_path: &Path, data_directory: &Path) -> Option<PathBuf> {
    default_data_root_for_module_with_local(module_path, data_directory, local_app_data_root)
}

/// Channel data directory from the release-identity contract
/// (`Fcitx5`, `Fcitx5-Beta`, `Fcitx5-Nightly`).
#[must_use]
pub(crate) fn release_data_directory() -> &'static str {
    match release_channel() {
        "beta" => "Fcitx5-Beta",
        "nightly" => "Fcitx5-Nightly",
        _ => "Fcitx5",
    }
}

/// Local data root for the current process module: the portable data root
/// when present, otherwise the per-user known-folder root for the release
/// channel. Mirrors the C++ `localDataDirectory` host helper.
#[must_use]
pub fn local_data_directory() -> Option<PathBuf> {
    let module_path = CurrentUserRuntimeIdentity::current()?.executable_path;
    local_data_directory_for_module(&module_path)
}

/// Local data root for an installed module such as the TSF DLL, which runs
/// inside other apps' processes, so the current executable says nothing about
/// where the install keeps its data.
#[must_use]
pub fn local_data_directory_for_module(module_path: &Path) -> Option<PathBuf> {
    portable_data_root_for_module(module_path)
        .or_else(|| default_data_root_for_module(module_path, Path::new(release_data_directory())))
}

/// Local kernel-object class prefix from the release-identity contract
/// (`Fcitx5WindowsNext.Stable`, `.Beta`, `.Nightly`).
#[must_use]
pub fn release_local_object_prefix() -> &'static str {
    local_object_prefix()
}

/// Returns the Fcitx5 user-data root for the current executable.
///
/// This follows the shared portable-install and LocalAppData policy used by the
/// native adapters, so Rust product frontends do not derive a competing path.
#[must_use]
pub fn default_fcitx5_data_root_for_current_process() -> Option<PathBuf> {
    // The same channel directory the engine and the Candidate window read, so
    // a beta or nightly Settings writes the config.toml they load.
    local_data_directory_for_module(&env::current_exe().ok()?)
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        string_security_descriptor: *const u16,
        string_sddl_revision: u32,
        security_descriptor: *mut *mut c_void,
        security_descriptor_size: *mut u32,
    ) -> i32;
    fn OpenProcessToken(process: *mut c_void, desired_access: u32, token: *mut *mut c_void) -> i32;
    fn GetTokenInformation(
        token: *mut c_void,
        token_information_class: u32,
        token_information: *mut c_void,
        token_information_length: u32,
        return_length: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: *mut c_void, string_sid: *mut *mut u16) -> i32;
    fn ConvertStringSidToSidW(string_sid: *const u16, sid: *mut *mut c_void) -> i32;
    fn GetSecurityInfo(
        handle: *mut c_void,
        object_type: u32,
        security_info: u32,
        owner: *mut *mut c_void,
        group: *mut *mut c_void,
        dacl: *mut *mut c_void,
        sacl: *mut *mut c_void,
        security_descriptor: *mut *mut c_void,
    ) -> u32;
    fn SetSecurityInfo(
        handle: *mut c_void,
        object_type: u32,
        security_info: u32,
        owner: *mut c_void,
        group: *mut c_void,
        dacl: *mut c_void,
        sacl: *mut c_void,
    ) -> u32;
    fn SetEntriesInAclW(
        count: u32,
        entries: *const ExplicitAccessW,
        old_acl: *mut c_void,
        new_acl: *mut *mut c_void,
    ) -> u32;
    fn IsWellKnownSid(sid: *mut c_void, well_known_sid_type: i32) -> i32;
    fn RegGetValueW(
        key: *mut c_void,
        sub_key: *const u16,
        value: *const u16,
        flags: u32,
        value_type: *mut u32,
        data: *mut c_void,
        data_size: *mut u32,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> *mut c_void;
    fn QueryFullProcessImageNameW(
        process: *mut c_void,
        flags: u32,
        exe_name: *mut u16,
        size: *mut u32,
    ) -> i32;
    fn ProcessIdToSessionId(process_id: u32, session_id: *mut u32) -> i32;
    fn CreateFileW(
        file_name: *const u16,
        desired_access: u32,
        share_mode: u32,
        security_attributes: *mut c_void,
        creation_disposition: u32,
        flags_and_attributes: u32,
        template_file: *mut c_void,
    ) -> *mut c_void;
    fn GetFileInformationByHandle(
        file: *mut c_void,
        file_information: *mut ByHandleFileInformation,
    ) -> i32;
    fn GetFinalPathNameByHandleW(
        file: *mut c_void,
        file_path: *mut u16,
        file_path_size: u32,
        flags: u32,
    ) -> u32;
    fn GetNamedPipeClientProcessId(pipe: *mut c_void, client_process_id: *mut u32) -> i32;
    fn GetNamedPipeServerProcessId(pipe: *mut c_void, server_process_id: *mut u32) -> i32;
    fn GetModuleFileNameW(module: *mut c_void, filename: *mut u16, size: u32) -> u32;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentProcess() -> *mut c_void;
    fn GetProcessTimes(
        process: *mut c_void,
        creation_time: *mut u64,
        exit_time: *mut u64,
        kernel_time: *mut u64,
        user_time: *mut u64,
    ) -> i32;
    fn K32GetProcessMemoryInfo(
        process: *mut c_void,
        counters: *mut ProcessMemoryCounters,
        size: u32,
    ) -> i32;
    fn GetTickCount64() -> u64;
    fn CreateMutexW(
        mutex_attributes: *mut c_void,
        initial_owner: i32,
        name: *const u16,
    ) -> *mut c_void;
    fn CreateEventW(
        event_attributes: *mut c_void,
        manual_reset: i32,
        initial_state: i32,
        name: *const u16,
    ) -> *mut c_void;
    fn SetEvent(event: *mut c_void) -> i32;
    fn ResetEvent(event: *mut c_void) -> i32;
    fn CreateNamedPipeW(
        name: *const u16,
        open_mode: u32,
        pipe_mode: u32,
        max_instances: u32,
        out_buffer_size: u32,
        in_buffer_size: u32,
        default_timeout: u32,
        security_attributes: *mut c_void,
    ) -> *mut c_void;
    fn DisconnectNamedPipe(pipe: *mut c_void) -> i32;
    fn PeekNamedPipe(
        pipe: *mut c_void,
        buffer: *mut c_void,
        buffer_size: u32,
        bytes_read: *mut u32,
        total_bytes_available: *mut u32,
        bytes_left_this_message: *mut u32,
    ) -> i32;
    fn WriteFile(
        file: *mut c_void,
        buffer: *const c_void,
        number_of_bytes_to_write: u32,
        number_of_bytes_written: *mut u32,
        overlapped: *mut Overlapped,
    ) -> i32;
    fn ReadFile(
        file: *mut c_void,
        buffer: *mut c_void,
        number_of_bytes_to_read: u32,
        number_of_bytes_read: *mut u32,
        overlapped: *mut Overlapped,
    ) -> i32;
    fn WaitNamedPipeW(name: *const u16, timeout: u32) -> i32;
    fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
    fn GetOverlappedResult(
        file: *mut c_void,
        overlapped: *mut Overlapped,
        number_of_bytes_transferred: *mut u32,
        wait: i32,
    ) -> i32;
    fn CancelIoEx(file: *mut c_void, overlapped: *mut Overlapped) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
    fn CloseHandle(object: *mut c_void) -> i32;
    fn ConnectNamedPipe(pipe: *mut c_void, overlapped: *mut Overlapped) -> i32;
    fn WaitForMultipleObjects(
        count: u32,
        handles: *const *mut c_void,
        wait_all: i32,
        milliseconds: u32,
    ) -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDC(window: *mut c_void) -> *mut c_void;
    fn ReleaseDC(window: *mut c_void, dc: *mut c_void) -> i32;
    fn RegisterWindowMessageW(string: *const u16) -> u32;
    fn PostMessageW(window: *mut c_void, message: u32, wparam: usize, lparam: isize) -> i32;
    fn OpenInputDesktop(flags: u32, inherit: i32, desired_access: u32) -> *mut c_void;
    fn GetUserObjectInformationW(
        object: *mut c_void,
        index: i32,
        information: *mut c_void,
        length: u32,
        length_needed: *mut u32,
    ) -> i32;
    fn CloseDesktop(desktop: *mut c_void) -> i32;
}

/// Notifies running Candidate windows that their resolved visual configuration changed.
pub fn broadcast_visual_config_changed() {
    let message_name: Vec<u16> = OsStr::new("Fcitx5WindowsNext.VisualConfigChanged.v1")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `message_name` is a live, NUL-terminated UTF-16 buffer for the call.
    let message = unsafe { RegisterWindowMessageW(message_name.as_ptr()) };
    if message != 0 {
        // SAFETY: HWND_BROADCAST is the documented pseudo-handle 0xffff; this posts a
        // registered message with no borrowed pointer payload.
        let _ = unsafe { PostMessageW(0xffffusize as *mut c_void, message, 0, 0) };
    }
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn EnumFontFamiliesExW(
        dc: *mut c_void,
        log_font: *mut LogFontW,
        callback: Option<
            unsafe extern "system" fn(*const LogFontW, *const c_void, u32, isize) -> i32,
        >,
        data: isize,
        flags: u32,
    ) -> i32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(
        known_folder_id: *const Guid,
        flags: u32,
        token: *mut c_void,
        path: *mut *mut u16,
    ) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(memory: *mut c_void);
}

fn same_principal_and_session(
    peer_session_id: u32,
    peer_service_account: bool,
    peer_user_sid: &str,
    current_session_id: u32,
    current_user_sid: &str,
) -> bool {
    peer_session_id == current_session_id
        && !peer_service_account
        && peer_user_sid.eq_ignore_ascii_case(current_user_sid)
        && !peer_user_sid.is_empty()
}

fn peer_development_policy_allowed(development_exception_enabled: bool) -> bool {
    development_exception_enabled
}

fn secure_input_desktop() -> bool {
    const DESKTOP_READOBJECTS: u32 = 0x0001;
    const UOI_NAME: i32 = 2;

    // SAFETY: Opens the current input desktop for read-only object metadata.
    // Failure is treated as secure/fail-closed, matching the C++ contract.
    let desktop = unsafe { OpenInputDesktop(0, 0, DESKTOP_READOBJECTS) };
    if desktop.is_null() {
        return true;
    }
    let mut name = [0_u16; 256];
    let mut required = 0_u32;
    // SAFETY: `desktop` is valid and `name` is writable storage. The handle is
    // closed immediately after the metadata query.
    let read = unsafe {
        GetUserObjectInformationW(
            desktop,
            UOI_NAME,
            name.as_mut_ptr().cast::<c_void>(),
            (name.len() * std::mem::size_of::<u16>()) as u32,
            &mut required,
        )
    };
    // SAFETY: `desktop` was returned by OpenInputDesktop above.
    unsafe {
        CloseDesktop(desktop);
    }
    if read == 0 {
        return true;
    }
    let end = name
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(name.len());
    let lowered = String::from_utf16_lossy(&name[..end]).to_lowercase();
    lowered == "winlogon" || lowered == "disconnect"
}

#[allow(clippy::too_many_arguments)]
fn executable_files_match(
    left_volume_serial_number: u32,
    left_file_index_high: u32,
    left_file_index_low: u32,
    left_number_of_links: u32,
    left_contains_reparse_point: bool,
    left_final_path: &str,
    right_volume_serial_number: u32,
    right_file_index_high: u32,
    right_file_index_low: u32,
    right_number_of_links: u32,
    right_contains_reparse_point: bool,
    right_final_path: &str,
) -> bool {
    !left_contains_reparse_point
        && !right_contains_reparse_point
        && left_number_of_links == 1
        && right_number_of_links == 1
        && left_volume_serial_number == right_volume_serial_number
        && left_file_index_high == right_file_index_high
        && left_file_index_low == right_file_index_low
        && !left_final_path.is_empty()
        && !right_final_path.is_empty()
        && left_final_path.to_uppercase() == right_final_path.to_uppercase()
}

fn basic_file_identities_match(
    left_volume_serial_number: u32,
    left_file_index_high: u32,
    left_file_index_low: u32,
    right_volume_serial_number: u32,
    right_file_index_high: u32,
    right_file_index_low: u32,
) -> bool {
    left_volume_serial_number == right_volume_serial_number
        && left_file_index_high == right_file_index_high
        && left_file_index_low == right_file_index_low
}

/// Fully verified named-pipe client identity (082 slice 1): peer policy plus
/// the client executable path and its on-disk file identity when verifiable.
#[derive(Clone, Debug)]
pub struct VerifiedPipePeer {
    pub process_id: u32,
    pub session_id: u32,
    pub service_account: bool,
    pub user_sid: String,
    pub executable_path: String,
    pub executable_final_path: String,
    pub executable_file: Option<VerifiedExecutableFileIdentity>,
}

/// On-disk identity of the verified client's executable file.
#[derive(Clone, Debug)]
pub struct VerifiedExecutableFileIdentity {
    pub volume_serial_number: u32,
    pub file_index_high: u32,
    pub file_index_low: u32,
    pub number_of_links: u32,
    pub contains_reparse_point: bool,
    pub final_path: String,
}

/// Compares two paths by on-disk file identity, mirroring the C++
/// `pathsReferToSameFile` contract.
#[must_use]
pub fn paths_refer_to_same_file(left: &[u16], right: &[u16]) -> bool {
    let left = basic_file_identity(left);
    if left.status == 0 {
        return false;
    }
    let right = basic_file_identity(right);
    right.status != 0
        && basic_file_identities_match(
            left.volume_serial_number,
            left.file_index_high,
            left.file_index_low,
            right.volume_serial_number,
            right.file_index_high,
            right.file_index_low,
        )
}

mod system_appearance;
pub use system_appearance::*;
mod process_identity;
pub use process_identity::*;
mod abi_types;
pub use abi_types::*;
mod file_identity;
use file_identity::*;
mod capi;
pub use capi::*;

mod security;
pub use security::*;
mod kernel_objects;
pub use kernel_objects::*;
mod pipe_io;
pub use pipe_io::*;
mod pipe_peer;
pub use pipe_peer::*;
mod responses;
pub use responses::*;

#[cfg(test)]
mod tests;
