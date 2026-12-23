#![deny(unsafe_op_in_unsafe_fn)]

//! Who a process is: image path, session, user SID and executable file identity.

use super::*;

pub(super) fn local_test_namespace() -> Option<String> {
    env::var("FCITX5_TEST_NAMESPACE")
        .ok()
        .filter(|value| valid_channel(value))
}

pub(super) fn current_runtime_generation() -> String {
    let mut path = vec![0_u16; ENDPOINT_MAX_WIDE_UNITS];
    // SAFETY: Passing a null module handle asks Windows for the current process
    // image path. `path` is writable storage for `path.len()` UTF-16 units.
    let size =
        unsafe { GetModuleFileNameW(std::ptr::null_mut(), path.as_mut_ptr(), path.len() as u32) }
            as usize;
    if size > 0 && size < path.len() {
        path.truncate(size);
        let module_path = PathBuf::from(String::from_utf16_lossy(&path));
        if let Some(generation) = current_runtime_generation_for_module(&module_path) {
            return generation;
        }
    }
    "current".to_owned()
}

pub(super) fn process_image_path(process_id: u32) -> Option<String> {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    if process_id == 0 {
        return None;
    }
    // SAFETY: Opening by process id with query-only rights. Any successful
    // handle is closed before returning.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id) };
    if handle.is_null() || handle == invalid_handle_value() {
        return None;
    }
    let mut path = vec![0_u16; ENDPOINT_MAX_WIDE_UNITS];
    let mut length = path.len() as u32;
    // SAFETY: `handle` is valid and `path` is writable storage for `length`
    // UTF-16 code units. Windows updates `length` with the written count.
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut length) };
    // SAFETY: `handle` was returned by OpenProcess above.
    unsafe {
        CloseHandle(handle);
    }
    if ok == 0 || length == 0 || length as usize > path.len() {
        return None;
    }
    path.truncate(length as usize);
    String::from_utf16(&path)
        .ok()
        .filter(|value| !value.is_empty())
}

pub(super) fn process_session_id(process_id: u32) -> Fcitx5WindowsCommonProcessSession {
    if process_id == 0 {
        return Fcitx5WindowsCommonProcessSession::default();
    }
    let mut session_id = 0_u32;
    // SAFETY: `session_id` is a valid out pointer for the duration of the call.
    let ok = unsafe { ProcessIdToSessionId(process_id, &mut session_id) };
    if ok == 0 {
        return Fcitx5WindowsCommonProcessSession::default();
    }
    Fcitx5WindowsCommonProcessSession {
        status: 1,
        session_id,
    }
}

// PROCESS_MEMORY_COUNTERS (non-EX suffices: `PrivateUsage` is its final
// field and the engine-E2E harness samples only private bytes). SIZE_T is
// `usize` on both supported targets.
#[repr(C)]
pub(super) struct ProcessMemoryCounters {
    pub(super) cb: u32,
    pub(super) page_fault_count: u32,
    pub(super) peak_working_set_size: usize,
    pub(super) working_set_size: usize,
    pub(super) quota_peak_paged_pool_usage: usize,
    pub(super) quota_paged_pool_usage: usize,
    pub(super) quota_peak_non_paged_pool_usage: usize,
    pub(super) quota_non_paged_pool_usage: usize,
    pub(super) pagefile_usage: usize,
    pub(super) peak_pagefile_usage: usize,
    pub(super) private_usage: usize,
}

pub(super) fn open_query_limited_process(process_id: u32) -> *mut c_void {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    if process_id == 0 {
        return invalid_handle_value();
    }
    // SAFETY: Opening by process id with query-only rights; the caller closes
    // any successful handle before returning.
    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id) }
}

/// Returns `(kernel, user)` accumulated CPU time in 100 ns units for the
/// process, or `None` when the process cannot be queried.
#[must_use]
pub fn process_cpu_time_100ns(process_id: u32) -> Option<(u64, u64)> {
    let handle = open_query_limited_process(process_id);
    if handle.is_null() || handle == invalid_handle_value() {
        return None;
    }
    let mut creation = 0_u64;
    let mut exit = 0_u64;
    let mut kernel = 0_u64;
    let mut user = 0_u64;
    // SAFETY: All four out pointers are valid for the call duration.
    let ok = unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) };
    // SAFETY: `handle` was returned by open_query_limited_process above.
    unsafe {
        CloseHandle(handle);
    }
    (ok != 0).then_some((kernel, user))
}

/// Returns the process private working-set bytes, or `None` when the process
/// cannot be queried.
#[must_use]
pub fn process_private_usage_bytes(process_id: u32) -> Option<u64> {
    let handle = open_query_limited_process(process_id);
    if handle.is_null() || handle == invalid_handle_value() {
        return None;
    }
    let mut counters = ProcessMemoryCounters {
        cb: 0,
        page_fault_count: 0,
        peak_working_set_size: 0,
        working_set_size: 0,
        quota_peak_paged_pool_usage: 0,
        quota_paged_pool_usage: 0,
        quota_peak_non_paged_pool_usage: 0,
        quota_non_paged_pool_usage: 0,
        pagefile_usage: 0,
        peak_pagefile_usage: 0,
        private_usage: 0,
    };
    counters.cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
    // SAFETY: `handle` is valid and `counters` is writable for its size.
    let ok = unsafe {
        K32GetProcessMemoryInfo(
            handle,
            &mut counters,
            std::mem::size_of::<ProcessMemoryCounters>() as u32,
        )
    };
    // SAFETY: `handle` was returned by open_query_limited_process above.
    unsafe {
        CloseHandle(handle);
    }
    (ok != 0).then_some(counters.private_usage as u64)
}

pub(super) fn process_user_sid(process_id: u32) -> Option<(Vec<u16>, bool)> {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const TOKEN_QUERY: u32 = 0x0008;

    if process_id == 0 {
        return None;
    }
    // SAFETY: Opening by process id with query-only rights. Any successful
    // handle is closed before returning.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id) };
    if process.is_null() || process == invalid_handle_value() {
        return None;
    }
    let mut token = std::ptr::null_mut();
    // SAFETY: `process` is valid and `token` is a valid out pointer.
    let token_ok = unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) };
    // SAFETY: `process` was returned by OpenProcess above.
    unsafe {
        CloseHandle(process);
    }
    if token_ok == 0 || token.is_null() {
        return None;
    }
    let user = token_user_sid(token);
    // SAFETY: `token` was returned by OpenProcessToken above.
    unsafe {
        CloseHandle(token);
    }
    user
}

/// The user behind the last message read from a server pipe, taken from the
/// token the client connected with.
///
/// An ordinary process may not open the token of a process that runs as
/// administrator, so [`process_user_sid`] cannot answer for one. Windows only
/// knows the sender once a message has been read, and hands out a token that
/// is good for looking at, not for acting with, when the client has more
/// rights than this process.
pub(super) fn pipe_client_user_sid(pipe: *mut c_void) -> Option<(Vec<u16>, bool)> {
    const TOKEN_QUERY: u32 = 0x0008;

    if pipe.is_null() || pipe == invalid_handle_value() {
        return None;
    }
    // SAFETY: `pipe` is the caller's live server pipe. The impersonation is
    // undone below before anything else runs on this thread.
    if unsafe { ImpersonateNamedPipeClient(pipe) } == 0 {
        return None;
    }
    let mut token = std::ptr::null_mut();
    // SAFETY: opens this thread's token with the process's own rights;
    // `token` is a valid out pointer.
    let token_ok = unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut token) };
    // SAFETY: takes no pointers and ends the impersonation started above.
    if unsafe { RevertToSelf() } == 0 {
        // Going on with someone else's identity is worse than stopping.
        std::process::abort();
    }
    if token_ok == 0 || token.is_null() {
        return None;
    }
    let user = token_user_sid(token);
    // SAFETY: `token` was returned by OpenThreadToken above.
    unsafe {
        CloseHandle(token);
    }
    user
}

/// The user SID of a token opened for query, and whether it is a service
/// account. The caller keeps ownership of `token`.
fn token_user_sid(token: *mut c_void) -> Option<(Vec<u16>, bool)> {
    const TOKEN_USER_CLASS: u32 = 1;
    const TOKEN_INFORMATION_MAX_BYTES: u32 = 64 * 1024;
    const WIN_LOCAL_SYSTEM_SID: i32 = 22;
    const WIN_LOCAL_SERVICE_SID: i32 = 23;
    const WIN_NETWORK_SERVICE_SID: i32 = 24;
    const SID_STRING_MAX_WIDE_UNITS: usize = 1024;

    let mut required = 0_u32;
    // SAFETY: The initial zero-length query asks Windows for the required
    // buffer size. `required` is writable.
    unsafe {
        GetTokenInformation(
            token,
            TOKEN_USER_CLASS,
            std::ptr::null_mut(),
            0,
            &mut required,
        );
    }
    if required == 0 || required > TOKEN_INFORMATION_MAX_BYTES {
        return None;
    }
    let mut buffer = vec![0_u8; required as usize];
    // SAFETY: `buffer` provides `required` writable bytes for the TOKEN_USER
    // payload and `required` remains a valid in/out length pointer.
    let info_ok = unsafe {
        GetTokenInformation(
            token,
            TOKEN_USER_CLASS,
            buffer.as_mut_ptr().cast::<c_void>(),
            required,
            &mut required,
        )
    };
    if info_ok == 0 {
        return None;
    }
    let token_user = buffer.as_ptr().cast::<TokenUser>();
    // SAFETY: A successful TokenUser query returns a TOKEN_USER-compatible
    // buffer whose first field is SID_AND_ATTRIBUTES.
    let sid = unsafe { (*token_user).user.sid };
    if sid.is_null() {
        return None;
    }
    let mut raw_sid = std::ptr::null_mut();
    // SAFETY: `sid` comes from a successful TOKEN_USER query and `raw_sid` is
    // an out pointer for a LocalAlloc-owned UTF-16 SID string.
    if unsafe { ConvertSidToStringSidW(sid, &mut raw_sid) } == 0 || raw_sid.is_null() {
        return None;
    }
    let mut len = 0_usize;
    while len < SID_STRING_MAX_WIDE_UNITS {
        // SAFETY: `raw_sid` points to a NUL-terminated Windows-allocated UTF-16
        // string. The loop is bounded to avoid untrusted unbounded scanning.
        if unsafe { *raw_sid.add(len) } == 0 {
            break;
        }
        len += 1;
    }
    if len == SID_STRING_MAX_WIDE_UNITS {
        // SAFETY: `raw_sid` was allocated by ConvertSidToStringSidW.
        unsafe {
            LocalFree(raw_sid.cast::<c_void>());
        }
        return None;
    }
    // SAFETY: `raw_sid` is readable for `len` initialized UTF-16 code units.
    let sid_units = unsafe { std::slice::from_raw_parts(raw_sid, len) }.to_vec();
    // SAFETY: `raw_sid` was allocated by ConvertSidToStringSidW.
    unsafe {
        LocalFree(raw_sid.cast::<c_void>());
    }
    let service_account = {
        // SAFETY: `sid` is valid for the lifetime of `buffer`, which is still
        // alive through this block.
        unsafe {
            IsWellKnownSid(sid, WIN_LOCAL_SYSTEM_SID) != 0
                || IsWellKnownSid(sid, WIN_LOCAL_SERVICE_SID) != 0
                || IsWellKnownSid(sid, WIN_NETWORK_SERVICE_SID) != 0
        }
    };
    Some((sid_units, service_account))
}

pub(super) fn process_identity(
    process_id: u32,
    user_sid_output: *mut u16,
    user_sid_capacity: usize,
    executable_path_output: *mut u16,
    executable_path_capacity: usize,
) -> Fcitx5WindowsCommonProcessIdentity {
    let session = process_session_id(process_id);
    if session.status == 0 {
        return Fcitx5WindowsCommonProcessIdentity::default();
    }
    let Some((user_sid, service_account)) = process_user_sid(process_id) else {
        return Fcitx5WindowsCommonProcessIdentity::default();
    };
    let Some(executable_path) = process_image_path(process_id) else {
        return Fcitx5WindowsCommonProcessIdentity::default();
    };
    let executable_path: Vec<u16> = executable_path.encode_utf16().collect();
    write_wide_units(&user_sid, user_sid_output, user_sid_capacity);
    write_wide_units(
        &executable_path,
        executable_path_output,
        executable_path_capacity,
    );
    Fcitx5WindowsCommonProcessIdentity {
        status: 1,
        service_account: service_account as u8,
        session_id: session.session_id,
        user_sid_len: user_sid.len(),
        executable_path_len: executable_path.len(),
    }
}

pub(super) fn current_identity(
    user_sid_output: *mut u16,
    user_sid_capacity: usize,
    executable_path_output: *mut u16,
    executable_path_capacity: usize,
) -> Fcitx5WindowsCommonCurrentIdentity {
    // SAFETY: Retrieves the current process id and has no preconditions.
    let process_id = unsafe { GetCurrentProcessId() };
    let process = process_identity(
        process_id,
        user_sid_output,
        user_sid_capacity,
        executable_path_output,
        executable_path_capacity,
    );
    if process.status == 0 {
        return Fcitx5WindowsCommonCurrentIdentity::default();
    }
    Fcitx5WindowsCommonCurrentIdentity {
        status: 1,
        service_account: process.service_account,
        secure_desktop: secure_input_desktop() as u8,
        process_id,
        session_id: process.session_id,
        user_sid_len: process.user_sid_len,
        executable_path_len: process.executable_path_len,
    }
}

pub(super) fn process_identity_with_executable_file(
    process_id: u32,
    user_sid_output: *mut u16,
    user_sid_capacity: usize,
    executable_path_output: *mut u16,
    executable_path_capacity: usize,
    executable_final_path_output: *mut u16,
    executable_final_path_capacity: usize,
) -> Fcitx5WindowsCommonProcessExecutableIdentity {
    process_identity_with_executable_file_of(
        process_id,
        process_user_sid(process_id),
        user_sid_output,
        user_sid_capacity,
        executable_path_output,
        executable_path_capacity,
        executable_final_path_output,
        executable_final_path_capacity,
    )
}

/// Like [`process_identity_with_executable_file`], for a caller that already
/// knows the process's user.
#[allow(clippy::too_many_arguments)]
pub(super) fn process_identity_with_executable_file_of(
    process_id: u32,
    user: Option<(Vec<u16>, bool)>,
    user_sid_output: *mut u16,
    user_sid_capacity: usize,
    executable_path_output: *mut u16,
    executable_path_capacity: usize,
    executable_final_path_output: *mut u16,
    executable_final_path_capacity: usize,
) -> Fcitx5WindowsCommonProcessExecutableIdentity {
    let session = process_session_id(process_id);
    if session.status == 0 {
        return Fcitx5WindowsCommonProcessExecutableIdentity::default();
    }
    let Some((user_sid, service_account)) = user else {
        return Fcitx5WindowsCommonProcessExecutableIdentity::default();
    };
    let Some(executable_path) = process_image_path(process_id) else {
        return Fcitx5WindowsCommonProcessExecutableIdentity::default();
    };
    let executable_path: Vec<u16> = executable_path.encode_utf16().collect();
    write_wide_units(&user_sid, user_sid_output, user_sid_capacity);
    write_wide_units(
        &executable_path,
        executable_path_output,
        executable_path_capacity,
    );

    if let Some((identity, final_path)) = executable_file_identity_owned(&executable_path) {
        write_wide_units(
            &final_path,
            executable_final_path_output,
            executable_final_path_capacity,
        );
        return Fcitx5WindowsCommonProcessExecutableIdentity {
            status: 1,
            service_account: service_account as u8,
            executable_file_status: 1,
            executable_file_contains_reparse_point: identity.contains_reparse_point,
            session_id: session.session_id,
            executable_file_volume_serial_number: identity.volume_serial_number,
            executable_file_index_high: identity.file_index_high,
            executable_file_index_low: identity.file_index_low,
            executable_file_number_of_links: identity.number_of_links,
            user_sid_len: user_sid.len(),
            executable_path_len: executable_path.len(),
            executable_final_path_len: final_path.len(),
        };
    }

    Fcitx5WindowsCommonProcessExecutableIdentity {
        status: 1,
        service_account: service_account as u8,
        session_id: session.session_id,
        user_sid_len: user_sid.len(),
        executable_path_len: executable_path.len(),
        ..Default::default()
    }
}

pub(super) fn current_identity_with_executable_file(
    user_sid_output: *mut u16,
    user_sid_capacity: usize,
    executable_path_output: *mut u16,
    executable_path_capacity: usize,
    executable_final_path_output: *mut u16,
    executable_final_path_capacity: usize,
) -> Fcitx5WindowsCommonCurrentExecutableIdentity {
    // SAFETY: Retrieves the current process id and has no preconditions.
    let process_id = unsafe { GetCurrentProcessId() };
    let process = process_identity_with_executable_file(
        process_id,
        user_sid_output,
        user_sid_capacity,
        executable_path_output,
        executable_path_capacity,
        executable_final_path_output,
        executable_final_path_capacity,
    );
    if process.status == 0 {
        return Fcitx5WindowsCommonCurrentExecutableIdentity::default();
    }
    Fcitx5WindowsCommonCurrentExecutableIdentity {
        status: 1,
        service_account: process.service_account,
        secure_desktop: secure_input_desktop() as u8,
        executable_file_status: process.executable_file_status,
        executable_file_contains_reparse_point: process.executable_file_contains_reparse_point,
        process_id,
        session_id: process.session_id,
        executable_file_volume_serial_number: process.executable_file_volume_serial_number,
        executable_file_index_high: process.executable_file_index_high,
        executable_file_index_low: process.executable_file_index_low,
        executable_file_number_of_links: process.executable_file_number_of_links,
        user_sid_len: process.user_sid_len,
        executable_path_len: process.executable_path_len,
        executable_final_path_len: process.executable_final_path_len,
    }
}
