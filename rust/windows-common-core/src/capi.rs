#![deny(unsafe_op_in_unsafe_fn)]

//! The C ABI of this crate.

use super::*;

#[unsafe(no_mangle)]
pub extern "C" fn fcitx5_windows_common_version() -> *const u8 {
    version().as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn fcitx5_windows_common_version_len() -> usize {
    version().len()
}

#[unsafe(no_mangle)]
pub extern "C" fn fcitx5_windows_common_release_channel() -> *const u8 {
    release_channel().as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn fcitx5_windows_common_release_channel_len() -> usize {
    release_channel().len()
}

#[unsafe(no_mangle)]
pub extern "C" fn fcitx5_windows_common_architecture() -> u32 {
    if cfg!(target_pointer_width = "64") {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
/// # Safety
///
/// UTF-16 input pointers must be null only when their corresponding length is
/// zero, or point to valid UTF-16 buffers with exactly the provided lengths.
/// `output` may be null for size queries or writable UTF-16 storage for
/// `capacity` code units. No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_local_name_utf16(
    kind: u32,
    user_sid: *const u16,
    user_sid_len: usize,
    session_id: u32,
    generation: *const u16,
    generation_len: usize,
    channel: *const u16,
    channel_len: usize,
    test_namespace: *const u16,
    test_namespace_len: usize,
    output: *mut u16,
    capacity: usize,
) -> usize {
    let Some(user_sid) = wide_string_from_raw(user_sid, user_sid_len) else {
        return 0;
    };
    let Some(generation) = wide_string_from_raw(generation, generation_len) else {
        return 0;
    };
    let Some(channel) = wide_string_from_raw(channel, channel_len) else {
        return 0;
    };
    let Some(test_namespace) = wide_string_from_raw(test_namespace, test_namespace_len) else {
        return 0;
    };
    let Some(name) = local_name(
        kind == 0,
        &user_sid,
        session_id,
        &generation,
        &channel,
        &test_namespace,
    ) else {
        return 0;
    };
    write_wide_string(&name, output, capacity)
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `output` may be null for size queries or writable UTF-16 storage for
/// `capacity` code units. No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_local_test_namespace_utf16(
    output: *mut u16,
    capacity: usize,
) -> usize {
    let Some(namespace) = local_test_namespace() else {
        return 0;
    };
    write_wide_string(&namespace, output, capacity)
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `output` may be null for size queries or writable UTF-16 storage for
/// `capacity` code units. No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_current_generation_utf16(
    output: *mut u16,
    capacity: usize,
) -> usize {
    write_wide_string(&current_runtime_generation(), output, capacity)
}

#[unsafe(no_mangle)]
/// # Safety
///
/// Output pointers may be null for size queries or point to writable UTF-16
/// storage for their paired capacities. No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_process_identity_with_executable_file_utf16(
    process_id: u32,
    user_sid_output: *mut u16,
    user_sid_capacity: usize,
    executable_path_output: *mut u16,
    executable_path_capacity: usize,
    executable_final_path_output: *mut u16,
    executable_final_path_capacity: usize,
) -> Fcitx5WindowsCommonProcessExecutableIdentity {
    process_identity_with_executable_file(
        process_id,
        user_sid_output,
        user_sid_capacity,
        executable_path_output,
        executable_path_capacity,
        executable_final_path_output,
        executable_final_path_capacity,
    )
}

#[unsafe(no_mangle)]
/// # Safety
///
/// Output pointers may be null for size queries or point to writable UTF-16
/// storage for their paired capacities. No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_current_identity_with_executable_file_utf16(
    user_sid_output: *mut u16,
    user_sid_capacity: usize,
    executable_path_output: *mut u16,
    executable_path_capacity: usize,
    executable_final_path_output: *mut u16,
    executable_final_path_capacity: usize,
) -> Fcitx5WindowsCommonCurrentExecutableIdentity {
    current_identity_with_executable_file(
        user_sid_output,
        user_sid_capacity,
        executable_path_output,
        executable_path_capacity,
        executable_final_path_output,
        executable_final_path_capacity,
    )
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `module_path` must point to exactly `module_path_len` readable UTF-16 code
/// units. `output` may be null for size queries or writable UTF-16 storage for
/// `capacity` code units. No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_current_generation_for_module_utf16(
    module_path: *const u16,
    module_path_len: usize,
    output: *mut u16,
    capacity: usize,
) -> usize {
    let Some(module_path) = path_from_raw(module_path, module_path_len) else {
        return 0;
    };
    let Some(generation) = current_runtime_generation_for_module(&module_path) else {
        return 0;
    };
    write_wide_string(&generation, output, capacity)
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `install_root` must point to exactly `install_root_len` readable UTF-16 code
/// units. `output` may be null for size queries or writable UTF-16 storage for
/// `capacity` code units. No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_current_generation_from_install_root_utf16(
    install_root: *const u16,
    install_root_len: usize,
    output: *mut u16,
    capacity: usize,
) -> usize {
    let Some(install_root) = path_from_raw(install_root, install_root_len) else {
        return 0;
    };
    let Some(generation) = current_runtime_generation_from_install_root(&install_root) else {
        return 0;
    };
    write_wide_string(&generation, output, capacity)
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `module_path` must point to exactly `module_path_len` readable UTF-16 code
/// units. `output` may be null for size queries or writable UTF-16 storage for
/// `capacity` code units. No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_installation_root_for_module_utf16(
    module_path: *const u16,
    module_path_len: usize,
    output: *mut u16,
    capacity: usize,
) -> usize {
    let Some(module_path) = path_from_raw(module_path, module_path_len) else {
        return 0;
    };
    let Some(root) = install_root_for_module(&module_path) else {
        return 0;
    };
    write_wide_path(&root, output, capacity)
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `module_path` must point to exactly `module_path_len` readable UTF-16 code
/// units. `output` may be null for size queries or writable UTF-16 storage for
/// `capacity` code units. No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_portable_data_root_for_module_utf16(
    module_path: *const u16,
    module_path_len: usize,
    output: *mut u16,
    capacity: usize,
) -> usize {
    let Some(module_path) = path_from_raw(module_path, module_path_len) else {
        return 0;
    };
    let Some(root) = portable_data_root_for_module(&module_path) else {
        return 0;
    };
    write_wide_path(&root, output, capacity)
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `module_path` and `data_directory` must point to exactly their paired
/// readable UTF-16 code unit lengths. `data_directory` must be a non-empty
/// relative product data directory. `output` may be null for size queries or
/// writable UTF-16 storage for `capacity` code units. No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_default_data_root_for_module_utf16(
    module_path: *const u16,
    module_path_len: usize,
    data_directory: *const u16,
    data_directory_len: usize,
    output: *mut u16,
    capacity: usize,
) -> usize {
    let Some(module_path) = path_from_raw(module_path, module_path_len) else {
        return 0;
    };
    let Some(data_directory) = release_data_directory_from_raw(data_directory, data_directory_len)
    else {
        return 0;
    };
    let Some(root) = default_data_root_for_module(&module_path, &data_directory) else {
        return 0;
    };
    write_wide_path(&root, output, capacity)
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `user_sid` must be null only when `user_sid_len` is zero, or point to a valid
/// UTF-16 buffer with exactly `user_sid_len` code units. No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_may_launch_user_engine_utf16(
    service_account: u8,
    session_id: u32,
    secure_desktop: u8,
    user_sid: *const u16,
    user_sid_len: usize,
) -> u8 {
    let Some(user_sid) = wide_string_from_raw(user_sid, user_sid_len) else {
        return 0;
    };
    may_launch_user_engine(
        service_account != 0,
        session_id,
        secure_desktop != 0,
        &user_sid,
    ) as u8
}

/// Lets AppContainer text-service clients verify this process as the engine
/// pipe server. Returns 1 when both grants succeeded.
#[unsafe(no_mangle)]
pub extern "C" fn fcitx5_windows_common_allow_app_container_peer_queries() -> u8 {
    u8::from(allow_app_container_peer_queries())
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `user_sid` must be null only when `user_sid_len` is zero, or point to a valid
/// UTF-16 buffer with exactly `user_sid_len` code units. The returned pointer is
/// a Rust-owned opaque handle that must be released with
/// `fcitx5_windows_common_pipe_security_destroy`. The pipe also admits the
/// same user's AppContainer apps so input works in packaged apps.
pub unsafe extern "C" fn fcitx5_windows_common_pipe_security_create_utf16(
    service_account: u8,
    session_id: u32,
    user_sid: *const u16,
    user_sid_len: usize,
) -> *mut c_void {
    let Some(user_sid) = wide_string_from_raw(user_sid, user_sid_len) else {
        return std::ptr::null_mut();
    };
    let Some(security) = CurrentUserSecurityAttributes::from_app_container_pipe_identity(
        service_account != 0,
        session_id,
        &user_sid,
    ) else {
        return std::ptr::null_mut();
    };
    Box::into_raw(Box::new(security)).cast::<c_void>()
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `state` must be a live opaque handle returned by
/// `fcitx5_windows_common_pipe_security_create_utf16`. The returned pointer is
/// borrowed from that handle and is valid only until it is destroyed.
pub unsafe extern "C" fn fcitx5_windows_common_pipe_security_attributes(
    state: *mut c_void,
) -> *mut c_void {
    if state.is_null() {
        return std::ptr::null_mut();
    }
    let state = state.cast::<CurrentUserSecurityAttributes>();
    // SAFETY: `state` is an opaque handle returned by
    // fcitx5_windows_common_pipe_security_create_utf16 and remains owned by
    // the caller until destroy.
    unsafe { std::ptr::addr_of_mut!((*state).state.attributes).cast::<c_void>() }
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `state` must be null or an opaque handle returned by
/// `fcitx5_windows_common_pipe_security_create_utf16` that has not yet been
/// destroyed.
pub unsafe extern "C" fn fcitx5_windows_common_pipe_security_destroy(state: *mut c_void) {
    if state.is_null() {
        return;
    }
    // SAFETY: `state` must be a handle returned by
    // fcitx5_windows_common_pipe_security_create_utf16 that has not yet been
    // destroyed. Dropping the Box releases the LocalAlloc descriptor.
    unsafe {
        drop(Box::from_raw(state.cast::<CurrentUserSecurityAttributes>()));
    }
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `pipe` must be a live overlapped pipe handle. `data` must be null only when
/// `size` is zero, or point to a buffer covering exactly `size` bytes. For
/// write operations the buffer is read; for read operations the buffer is
/// written. `stop_handle` may be null, or must be a live waitable handle that
/// remains valid for this call. No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_pipe_transfer_with_stop(
    pipe: *mut c_void,
    write: u8,
    data: *mut u8,
    size: usize,
    deadline: u64,
    stop_handle: *mut c_void,
) -> u8 {
    pipe_transfer_with_stop(pipe, write != 0, data, size, deadline, stop_handle) as u8
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `pipe` must be a live named-pipe server handle created for overlapped I/O.
/// `stop_handle` may be null, or must be a live waitable handle that remains
/// valid for this call. No handle is closed or retained.
pub unsafe extern "C" fn fcitx5_windows_common_pipe_connect_client(
    pipe: *mut c_void,
    deadline: u64,
    stop_handle: *mut c_void,
) -> u8 {
    pipe_connect_client(pipe, deadline, stop_handle) as u8
}

#[unsafe(no_mangle)]
pub extern "C" fn fcitx5_windows_common_deadline_after_milliseconds(milliseconds: u32) -> u64 {
    deadline_after_milliseconds(milliseconds)
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `pipe` must be a live named-pipe handle. `current_user_sid` and
/// `expected_executable_path` must be null only when their corresponding length
/// is zero, or point to valid UTF-16 buffers with exactly the provided lengths.
/// No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_verify_pipe_server_peer_utf16(
    pipe: *mut c_void,
    current_service_account: u8,
    current_session_id: u32,
    current_secure_desktop: u8,
    current_user_sid: *const u16,
    current_user_sid_len: usize,
    policy_mode: u32,
    expected_executable_path: *const u16,
    expected_executable_path_len: usize,
    development_exception_enabled: u8,
) -> u8 {
    let Some(current_user_sid) = wide_string_from_raw(current_user_sid, current_user_sid_len)
    else {
        return 0;
    };
    let expected_executable_path = if expected_executable_path.is_null() {
        if expected_executable_path_len != 0 {
            return 0;
        }
        &[]
    } else {
        // SAFETY: The caller supplies exactly `expected_executable_path_len`
        // readable UTF-16 code units. The slice is only used during this call.
        unsafe {
            std::slice::from_raw_parts(expected_executable_path, expected_executable_path_len)
        }
    };
    verify_pipe_server_peer(
        pipe,
        current_service_account != 0,
        current_session_id,
        current_secure_desktop != 0,
        &current_user_sid,
        policy_mode,
        expected_executable_path,
        development_exception_enabled != 0,
    ) as u8
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `pipe` must be a live named-pipe handle. `current_user_sid` must be null
/// only when `current_user_sid_len` is zero, or point to a valid UTF-16 buffer
/// with exactly the provided length. Output pointers may be null for size
/// queries or point to writable UTF-16 storage for their paired capacities. No
/// pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_verify_pipe_client_peer_utf16(
    pipe: *mut c_void,
    current_service_account: u8,
    current_session_id: u32,
    current_secure_desktop: u8,
    current_user_sid: *const u16,
    current_user_sid_len: usize,
    user_sid_output: *mut u16,
    user_sid_capacity: usize,
    executable_path_output: *mut u16,
    executable_path_capacity: usize,
    executable_final_path_output: *mut u16,
    executable_final_path_capacity: usize,
) -> Fcitx5WindowsCommonVerifiedPipeClient {
    let Some(current_user_sid) = wide_string_from_raw(current_user_sid, current_user_sid_len)
    else {
        return Fcitx5WindowsCommonVerifiedPipeClient::default();
    };
    verified_pipe_client_peer(
        pipe,
        current_service_account != 0,
        current_session_id,
        current_secure_desktop != 0,
        &current_user_sid,
        user_sid_output,
        user_sid_capacity,
        executable_path_output,
        executable_path_capacity,
        executable_final_path_output,
        executable_final_path_capacity,
    )
}

#[unsafe(no_mangle)]
/// # Safety
///
/// Final-path pointers must be null only when their corresponding length is
/// zero, or point to valid UTF-16 buffers with exactly the provided lengths. No
/// pointer is retained.
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn fcitx5_windows_common_executable_files_match_utf16(
    left_volume_serial_number: u32,
    left_file_index_high: u32,
    left_file_index_low: u32,
    left_number_of_links: u32,
    left_contains_reparse_point: u8,
    left_final_path: *const u16,
    left_final_path_len: usize,
    right_volume_serial_number: u32,
    right_file_index_high: u32,
    right_file_index_low: u32,
    right_number_of_links: u32,
    right_contains_reparse_point: u8,
    right_final_path: *const u16,
    right_final_path_len: usize,
) -> u8 {
    let Some(left_final_path) = wide_string_from_raw(left_final_path, left_final_path_len) else {
        return 0;
    };
    let Some(right_final_path) = wide_string_from_raw(right_final_path, right_final_path_len)
    else {
        return 0;
    };
    executable_files_match(
        left_volume_serial_number,
        left_file_index_high,
        left_file_index_low,
        left_number_of_links,
        left_contains_reparse_point != 0,
        &left_final_path,
        right_volume_serial_number,
        right_file_index_high,
        right_file_index_low,
        right_number_of_links,
        right_contains_reparse_point != 0,
        &right_final_path,
    ) as u8
}

#[unsafe(no_mangle)]
/// # Safety
///
/// Both path pointers must point to exactly their corresponding readable UTF-16
/// code-unit lengths. No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_paths_refer_to_same_file_utf16(
    left_path: *const u16,
    left_path_len: usize,
    right_path: *const u16,
    right_path_len: usize,
) -> u8 {
    if left_path.is_null() || right_path.is_null() {
        return 0;
    }
    // SAFETY: The ABI requires `left_path` to be readable for exactly
    // `left_path_len` UTF-16 code units; the slice is not retained.
    let left = unsafe { std::slice::from_raw_parts(left_path, left_path_len) };
    // SAFETY: The ABI requires `right_path` to be readable for exactly
    // `right_path_len` UTF-16 code units; the slice is not retained.
    let right = unsafe { std::slice::from_raw_parts(right_path, right_path_len) };
    paths_refer_to_same_file(left, right) as u8
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `path` must point to exactly `path_len` readable UTF-16 code units.
/// `final_path_output` must point to writable storage for `final_path_capacity`
/// UTF-16 code units. No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_executable_file_identity_utf16(
    path: *const u16,
    path_len: usize,
    final_path_output: *mut u16,
    final_path_capacity: usize,
) -> Fcitx5WindowsCommonExecutableFileIdentity {
    if path.is_null() {
        return Fcitx5WindowsCommonExecutableFileIdentity::default();
    }
    // SAFETY: The caller supplies exactly `path_len` readable UTF-16 code units.
    // The path is copied and not retained.
    executable_file_identity(
        unsafe { std::slice::from_raw_parts(path, path_len) },
        final_path_output,
        final_path_capacity,
    )
}

#[unsafe(no_mangle)]
/// # Safety
///
/// Both path pointers must point to exactly their corresponding readable UTF-16
/// code-unit lengths. No pointer is retained.
pub unsafe extern "C" fn fcitx5_windows_common_executable_paths_match_utf16(
    left_path: *const u16,
    left_path_len: usize,
    right_path: *const u16,
    right_path_len: usize,
) -> u8 {
    if left_path.is_null() || right_path.is_null() {
        return 0;
    }
    // SAFETY: The ABI requires `left_path` to be readable for exactly
    // `left_path_len` UTF-16 code units; the slice is not retained.
    let left = unsafe { std::slice::from_raw_parts(left_path, left_path_len) };
    // SAFETY: The ABI requires `right_path` to be readable for exactly
    // `right_path_len` UTF-16 code units; the slice is not retained.
    let right = unsafe { std::slice::from_raw_parts(right_path, right_path_len) };
    executable_paths_match(left, right) as u8
}
