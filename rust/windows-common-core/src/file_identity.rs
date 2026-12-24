#![deny(unsafe_op_in_unsafe_fn)]

//! File identity checks that tell whether two paths are the same trusted executable.

use super::*;

pub(super) fn invalid_handle_value() -> *mut c_void {
    (-1_isize) as *mut c_void
}

pub(super) fn basic_file_identity(path: &[u16]) -> Fcitx5WindowsCommonBasicFileIdentity {
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_WRITE: u32 = 0x2;
    const FILE_SHARE_DELETE: u32 = 0x4;
    const OPEN_EXISTING: u32 = 3;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

    if path.is_empty() || path.len() >= 32_768 {
        return Fcitx5WindowsCommonBasicFileIdentity::default();
    }
    let mut nul_terminated = path.to_vec();
    nul_terminated.push(0);
    // SAFETY: `nul_terminated` is a NUL-terminated UTF-16 path. We request
    // metadata-only access and close the returned handle on every success path.
    let handle = unsafe {
        CreateFileW(
            nul_terminated.as_ptr(),
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null_mut(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    if handle.is_null() || handle == invalid_handle_value() {
        return Fcitx5WindowsCommonBasicFileIdentity::default();
    }
    let mut information = ByHandleFileInformation {
        file_attributes: 0,
        creation_time: FileTime {
            low_date_time: 0,
            high_date_time: 0,
        },
        last_access_time: FileTime {
            low_date_time: 0,
            high_date_time: 0,
        },
        last_write_time: FileTime {
            low_date_time: 0,
            high_date_time: 0,
        },
        volume_serial_number: 0,
        file_size_high: 0,
        file_size_low: 0,
        number_of_links: 0,
        file_index_high: 0,
        file_index_low: 0,
    };
    // SAFETY: `handle` is valid and `information` points to initialized writable
    // storage matching BY_HANDLE_FILE_INFORMATION layout.
    let ok = unsafe { GetFileInformationByHandle(handle, &mut information) };
    // SAFETY: `handle` was returned by CreateFileW above.
    unsafe {
        CloseHandle(handle);
    }
    if ok == 0 {
        return Fcitx5WindowsCommonBasicFileIdentity::default();
    }
    Fcitx5WindowsCommonBasicFileIdentity {
        status: 1,
        volume_serial_number: information.volume_serial_number,
        file_index_high: information.file_index_high,
        file_index_low: information.file_index_low,
    }
}

/// An AppContainer on some machines gets the image path of a process as
/// `\Device\HarddiskVolume5\...`, without a drive letter. Files open by such a
/// path only below `\\?\GLOBALROOT`.
fn openable_path(path: &[u16]) -> Vec<u16> {
    let device: Vec<u16> = r"\Device\".encode_utf16().collect();
    if path.starts_with(&device) {
        r"\\?\GLOBALROOT"
            .encode_utf16()
            .chain(path.iter().copied())
            .collect()
    } else {
        path.to_vec()
    }
}

pub(super) fn executable_file_identity(
    path: &[u16],
    final_path_output: *mut u16,
    final_path_capacity: usize,
) -> Fcitx5WindowsCommonExecutableFileIdentity {
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_WRITE: u32 = 0x2;
    const FILE_SHARE_DELETE: u32 = 0x4;
    const OPEN_EXISTING: u32 = 3;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
    const NORMALIZED_DOS_PATH: u32 = 0;
    const NORMALIZED_NT_PATH: u32 = 0x2;
    const OPENED_NT_PATH: u32 = 0x2 | 0x8;

    if path.is_empty()
        || path.len() >= 32_768
        || final_path_output.is_null()
        || final_path_capacity == 0
    {
        return Fcitx5WindowsCommonExecutableFileIdentity::default();
    }
    let path = openable_path(path);
    let mut nul_terminated = path.clone();
    nul_terminated.push(0);
    // SAFETY: `nul_terminated` is a NUL-terminated UTF-16 path. We request
    // metadata-only access and close the returned handle before returning.
    let handle = unsafe {
        CreateFileW(
            nul_terminated.as_ptr(),
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null_mut(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    if handle.is_null() || handle == invalid_handle_value() {
        return Fcitx5WindowsCommonExecutableFileIdentity::default();
    }
    let mut information = ByHandleFileInformation {
        file_attributes: 0,
        creation_time: FileTime {
            low_date_time: 0,
            high_date_time: 0,
        },
        last_access_time: FileTime {
            low_date_time: 0,
            high_date_time: 0,
        },
        last_write_time: FileTime {
            low_date_time: 0,
            high_date_time: 0,
        },
        volume_serial_number: 0,
        file_size_high: 0,
        file_size_low: 0,
        number_of_links: 0,
        file_index_high: 0,
        file_index_low: 0,
    };
    // SAFETY: `handle` is valid and `information` points to initialized writable
    // storage matching BY_HANDLE_FILE_INFORMATION layout.
    let info_ok = unsafe { GetFileInformationByHandle(handle, &mut information) };
    // SAFETY: `final_path_output` points to writable storage for
    // `final_path_capacity` UTF-16 code units supplied by the caller.
    let final_path = |name_type| unsafe {
        GetFinalPathNameByHandleW(
            handle,
            final_path_output,
            final_path_capacity as u32,
            name_type,
        )
    };
    // Drive letters come from the mount manager, which an AppContainer may not
    // ask, and long names come from the parent directories, which it may not
    // list. The path as opened names the same file, and both sides of a
    // comparison are read by the same process.
    let final_path_len = [NORMALIZED_DOS_PATH, NORMALIZED_NT_PATH, OPENED_NT_PATH]
        .into_iter()
        .map(final_path)
        .find(|length| *length != 0)
        .unwrap_or(0);
    // SAFETY: `handle` was returned by CreateFileW above.
    unsafe {
        CloseHandle(handle);
    }
    if info_ok == 0 || final_path_len == 0 || final_path_len as usize >= final_path_capacity {
        return Fcitx5WindowsCommonExecutableFileIdentity::default();
    }
    let path_buf = PathBuf::from(String::from_utf16_lossy(&path));
    Fcitx5WindowsCommonExecutableFileIdentity {
        status: 1,
        contains_reparse_point: path_is_reparse_point_or_untrusted(&path_buf) as u8,
        volume_serial_number: information.volume_serial_number,
        file_index_high: information.file_index_high,
        file_index_low: information.file_index_low,
        number_of_links: information.number_of_links,
        final_path_len: final_path_len as usize,
    }
}

pub(super) fn executable_file_identity_owned(
    path: &[u16],
) -> Option<(Fcitx5WindowsCommonExecutableFileIdentity, Vec<u16>)> {
    let mut final_path = vec![0_u16; ENDPOINT_MAX_WIDE_UNITS];
    let identity = executable_file_identity(path, final_path.as_mut_ptr(), final_path.len());
    if identity.status == 0
        || identity.final_path_len == 0
        || identity.final_path_len > final_path.len()
    {
        return None;
    }
    final_path.truncate(identity.final_path_len);
    Some((identity, final_path))
}

pub(super) fn executable_paths_match(left: &[u16], right: &[u16]) -> bool {
    let Some((left_identity, left_final_path)) = executable_file_identity_owned(left) else {
        return false;
    };
    let Ok(left_final_path) = String::from_utf16(&left_final_path) else {
        return false;
    };

    let Some((right_identity, right_final_path)) = executable_file_identity_owned(right) else {
        return false;
    };
    let Ok(right_final_path) = String::from_utf16(&right_final_path) else {
        return false;
    };

    executable_files_match(
        left_identity.volume_serial_number,
        left_identity.file_index_high,
        left_identity.file_index_low,
        left_identity.number_of_links,
        left_identity.contains_reparse_point != 0,
        &left_final_path,
        right_identity.volume_serial_number,
        right_identity.file_index_high,
        right_identity.file_index_low,
        right_identity.number_of_links,
        right_identity.contains_reparse_point != 0,
        &right_final_path,
    )
}

pub(super) fn path_is_reparse_point_or_untrusted(path: &Path) -> bool {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    fs::symlink_metadata(path)
        .map(|metadata| metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
        .unwrap_or(true)
}

pub(super) fn local_name(
    pipe: bool,
    user_sid: &str,
    session_id: u32,
    generation: &str,
    channel: &str,
    test_namespace: &str,
) -> Option<String> {
    if user_sid.is_empty()
        || session_id == 0
        || !valid_generation(generation)
        || !valid_channel(channel)
        || (!test_namespace.is_empty() && !valid_channel(test_namespace))
    {
        return None;
    }
    let namespace_part = if test_namespace.is_empty() {
        String::new()
    } else {
        format!(".Test.{test_namespace}")
    };
    let result = if pipe {
        format!(
            r"\\.\pipe\{}.{user_sid}.Session.{session_id}.Generation.{generation}{namespace_part}.{channel}",
            pipe_prefix()
        )
    } else {
        format!(
            "Local\\{}.{user_sid}.Session.{session_id}.Generation.{generation}{namespace_part}.{channel}",
            local_object_prefix()
        )
    };
    (result.encode_utf16().count() < ENDPOINT_MAX_WIDE_UNITS).then_some(result)
}
