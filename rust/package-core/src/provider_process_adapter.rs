#![deny(unsafe_op_in_unsafe_fn)]

use super::ProviderProcessError;
use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

type Handle = *mut c_void;

const FALSE: i32 = 0;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_SUSPENDED: u32 = 0x0000_0004;
const CREATE_UNICODE_ENVIRONMENT: u32 = 0x0000_0400;
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;
const TOKEN_QUERY: u32 = 0x0008;
const TOKEN_ELEVATION_CLASS: u32 = 20;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 0x0000_0102;
const MAX_PATH: usize = 260;

#[repr(C)]
struct StartupInfoW {
    cb: u32,
    lp_reserved: *mut u16,
    lp_desktop: *mut u16,
    lp_title: *mut u16,
    dw_x: u32,
    dw_y: u32,
    dw_x_size: u32,
    dw_y_size: u32,
    dw_x_count_chars: u32,
    dw_y_count_chars: u32,
    dw_fill_attribute: u32,
    dw_flags: u32,
    w_show_window: u16,
    cb_reserved2: u16,
    lp_reserved2: *mut u8,
    h_std_input: Handle,
    h_std_output: Handle,
    h_std_error: Handle,
}

#[repr(C)]
struct ProcessInformation {
    h_process: Handle,
    h_thread: Handle,
    dw_process_id: u32,
    dw_thread_id: u32,
}

#[repr(C)]
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[repr(C)]
struct JobObjectBasicLimitInformation {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: u32,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
}

#[repr(C)]
struct JobObjectExtendedLimitInformation {
    basic_limit_information: JobObjectBasicLimitInformation,
    io_info: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[repr(C)]
struct TokenElevation {
    token_is_elevated: u32,
}

unsafe extern "system" {
    fn CreateProcessW(
        application_name: *const u16,
        command_line: *mut u16,
        process_attributes: *mut c_void,
        thread_attributes: *mut c_void,
        inherit_handles: i32,
        creation_flags: u32,
        environment: *mut c_void,
        current_directory: *const u16,
        startup_info: *mut StartupInfoW,
        process_information: *mut ProcessInformation,
    ) -> i32;
    fn CreateJobObjectW(attributes: *mut c_void, name: *const u16) -> Handle;
    fn SetInformationJobObject(
        job: Handle,
        info_class: i32,
        job_object_information: *mut c_void,
        job_object_information_length: u32,
    ) -> i32;
    fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
    fn ResumeThread(thread: Handle) -> u32;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
    fn TerminateJobObject(job: Handle, exit_code: u32) -> i32;
    fn TerminateProcess(process: Handle, exit_code: u32) -> i32;
    fn GetExitCodeProcess(process: Handle, exit_code: *mut u32) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn GetCurrentProcess() -> Handle;
    fn OpenProcessToken(process: Handle, desired_access: u32, token: *mut Handle) -> i32;
    fn GetTokenInformation(
        token: Handle,
        token_information_class: u32,
        token_information: *mut c_void,
        token_information_length: u32,
        return_length: *mut u32,
    ) -> i32;
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
}

struct OwnedHandle(Handle);

impl OwnedHandle {
    fn new(handle: Handle) -> Option<Self> {
        (!handle.is_null()).then_some(Self(handle))
    }

    fn raw(&self) -> Handle {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: Drop uniquely owns this successful Win32 handle and closes it once.
        // SAFETY: this FFI-owned byte allocation was created by `owned_slice`
        // with this pointer, length, capacity, and unique ownership transfer.
        // SAFETY: the result contains the unique Vec allocation transferred by `blob_result`.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub fn is_current_process_elevated() -> bool {
    let mut token = std::ptr::null_mut();
    // SAFETY: the pseudo-process handle is valid and `token` is writable output storage.
    let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
    let Some(token) = OwnedHandle::new(token) else {
        return true;
    };
    if opened == FALSE {
        return true;
    }
    let mut elevation = TokenElevation {
        token_is_elevated: 0,
    };
    let mut returned = 0_u32;
    // SAFETY: `token` is a live handle; the C-layout output and byte-count storage are writable.
    let ok = unsafe {
        GetTokenInformation(
            token.raw(),
            TOKEN_ELEVATION_CLASS,
            &mut elevation as *mut _ as *mut c_void,
            std::mem::size_of::<TokenElevation>() as u32,
            &mut returned,
        )
    };
    ok != FALSE && elevation.token_is_elevated != 0
}

pub fn system_cmd_exe() -> io::Result<PathBuf> {
    let mut buffer = vec![0_u16; MAX_PATH];
    // SAFETY: `buffer` is writable for the exact capacity passed to GetSystemDirectoryW.
    let copied = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) };
    if copied == 0 {
        return Err(io::Error::last_os_error());
    }
    buffer.truncate(copied as usize);
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buffer)).join("cmd.exe"))
}

pub fn run_pinned_cmd(
    command_processor: &Path,
    script: &Path,
    working_directory: &Path,
    rime_user_directory: &Path,
    download_cache_directory: &Path,
    package_spec: &str,
    timeout: Duration,
) -> Result<i32, ProviderProcessError> {
    let job = create_kill_on_close_job()?;
    let mut command_processor_wide = wide_null(command_processor);
    let mut command_line = pinned_cmd_line(command_processor, script, package_spec);
    let mut current_directory = wide_null(working_directory);
    let mut environment = environment_block(rime_user_directory, download_cache_directory);
    let mut startup = StartupInfoW {
        cb: std::mem::size_of::<StartupInfoW>() as u32,
        lp_reserved: std::ptr::null_mut(),
        lp_desktop: std::ptr::null_mut(),
        lp_title: std::ptr::null_mut(),
        dw_x: 0,
        dw_y: 0,
        dw_x_size: 0,
        dw_y_size: 0,
        dw_x_count_chars: 0,
        dw_y_count_chars: 0,
        dw_fill_attribute: 0,
        dw_flags: 0,
        w_show_window: 0,
        cb_reserved2: 0,
        lp_reserved2: std::ptr::null_mut(),
        h_std_input: std::ptr::null_mut(),
        h_std_output: std::ptr::null_mut(),
        h_std_error: std::ptr::null_mut(),
    };
    let mut process = ProcessInformation {
        h_process: std::ptr::null_mut(),
        h_thread: std::ptr::null_mut(),
        dw_process_id: 0,
        dw_thread_id: 0,
    };
    // SAFETY: all UTF-16 vectors are NUL-terminated/mutable as required and
    // the startup/process records are writable C-layout storage for CreateProcessW.
    let created = unsafe {
        CreateProcessW(
            command_processor_wide.as_mut_ptr(),
            command_line.as_mut_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            FALSE,
            CREATE_NO_WINDOW | CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT,
            environment.as_mut_ptr() as *mut c_void,
            current_directory.as_mut_ptr(),
            &mut startup,
            &mut process,
        )
    };
    if created == FALSE {
        return Err(ProviderProcessError::launch());
    }
    let process_handle =
        OwnedHandle::new(process.h_process).ok_or_else(ProviderProcessError::launch)?;
    let thread_handle =
        OwnedHandle::new(process.h_thread).ok_or_else(ProviderProcessError::launch)?;
    // SAFETY: both OwnedHandle values own live job and process handles.
    let assigned = unsafe { AssignProcessToJobObject(job.raw(), process_handle.raw()) };
    if assigned == FALSE {
        // SAFETY: the owned process handle remains live until this scope exits.
        unsafe {
            let _ = TerminateProcess(process_handle.raw(), 2);
        }
        return Err(ProviderProcessError::launch());
    }
    // SAFETY: `thread_handle` uniquely owns the live suspended thread handle.
    let resumed = unsafe { ResumeThread(thread_handle.raw()) };
    if resumed == u32::MAX {
        // SAFETY: the owned job handle remains live and can terminate its assigned process.
        unsafe {
            let _ = TerminateJobObject(job.raw(), 2);
        }
        return Err(ProviderProcessError::launch());
    }
    let timeout_ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
    // SAFETY: `process_handle` owns a live waitable process handle.
    match unsafe { WaitForSingleObject(process_handle.raw(), timeout_ms) } {
        WAIT_OBJECT_0 => {
            let mut exit_code = 1_u32;
            // SAFETY: the process handle is live and `exit_code` is writable output storage.
            let ok = unsafe { GetExitCodeProcess(process_handle.raw(), &mut exit_code) };
            if ok == FALSE {
                return Err(ProviderProcessError::launch());
            }
            Ok(exit_code as i32)
        }
        WAIT_TIMEOUT => {
            // SAFETY: the owned job and process handles remain live for termination and wait.
            unsafe {
                let _ = TerminateJobObject(job.raw(), 2);
                let _ = WaitForSingleObject(process_handle.raw(), 5000);
            }
            Err(ProviderProcessError::timeout())
        }
        _ => Err(ProviderProcessError::launch()),
    }
}

fn create_kill_on_close_job() -> Result<OwnedHandle, ProviderProcessError> {
    // SAFETY: null security/name arguments select Windows defaults for a new job object.
    let raw = unsafe { CreateJobObjectW(std::ptr::null_mut(), std::ptr::null()) };
    let job = OwnedHandle::new(raw).ok_or_else(ProviderProcessError::launch)?;
    let mut limits = JobObjectExtendedLimitInformation {
        basic_limit_information: JobObjectBasicLimitInformation {
            per_process_user_time_limit: 0,
            per_job_user_time_limit: 0,
            limit_flags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            minimum_working_set_size: 0,
            maximum_working_set_size: 0,
            active_process_limit: 0,
            affinity: 0,
            priority_class: 0,
            scheduling_class: 0,
        },
        io_info: IoCounters {
            read_operation_count: 0,
            write_operation_count: 0,
            other_operation_count: 0,
            read_transfer_count: 0,
            write_transfer_count: 0,
            other_transfer_count: 0,
        },
        process_memory_limit: 0,
        job_memory_limit: 0,
        peak_process_memory_used: 0,
        peak_job_memory_used: 0,
    };
    // SAFETY: `job` is live and `limits` is writable C-layout input storage of the stated size.
    let ok = unsafe {
        SetInformationJobObject(
            job.raw(),
            JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
            &mut limits as *mut _ as *mut c_void,
            std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
        )
    };
    if ok == FALSE {
        Err(ProviderProcessError::launch())
    } else {
        Ok(job)
    }
}

fn wide_null(path: &Path) -> Vec<u16> {
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    wide
}

fn push_wide_literal(output: &mut Vec<u16>, value: &str) {
    output.extend(value.encode_utf16());
}

fn push_quoted_path(output: &mut Vec<u16>, path: &Path) {
    output.push('"' as u16);
    output.extend(path.as_os_str().encode_wide());
    output.push('"' as u16);
}

fn pinned_cmd_line(command_processor: &Path, script: &Path, package_spec: &str) -> Vec<u16> {
    let mut output = Vec::new();
    push_quoted_path(&mut output, command_processor);
    push_wide_literal(&mut output, " /d /s /c \"");
    push_quoted_path(&mut output, script);
    output.push(' ' as u16);
    output.extend(package_spec.encode_utf16());
    output.push('"' as u16);
    output.push(0);
    output
}

fn environment_block(rime_user_directory: &Path, download_cache_directory: &Path) -> Vec<u16> {
    let override_keys = ["rime_dir", "rime_frontend", "download_cache_dir"];
    let mut pairs: Vec<(String, Vec<u16>)> = std::env::vars_os()
        .filter_map(|(key, value)| {
            let key = key.to_string_lossy().into_owned();
            if override_keys
                .iter()
                .any(|candidate| key.eq_ignore_ascii_case(candidate))
            {
                return None;
            }
            let mut encoded = Vec::new();
            encoded.extend(key.encode_utf16());
            encoded.push('=' as u16);
            encoded.extend(value.encode_wide());
            Some((key.to_ascii_uppercase(), encoded))
        })
        .collect();
    pairs.push((
        "RIME_DIR".to_owned(),
        env_pair("rime_dir", rime_user_directory),
    ));
    pairs.push((
        "RIME_FRONTEND".to_owned(),
        env_pair_literal("rime_frontend", "fcitx5-rime"),
    ));
    pairs.push((
        "DOWNLOAD_CACHE_DIR".to_owned(),
        env_pair("download_cache_dir", download_cache_directory),
    ));
    pairs.sort_by(|left, right| left.0.cmp(&right.0));
    let mut block = Vec::new();
    for (_key, mut encoded) in pairs {
        block.append(&mut encoded);
        block.push(0);
    }
    block.push(0);
    block
}

fn env_pair(name: &str, path: &Path) -> Vec<u16> {
    let mut output = Vec::new();
    output.extend(name.encode_utf16());
    output.push('=' as u16);
    output.extend(path.as_os_str().encode_wide());
    output
}

fn env_pair_literal(name: &str, value: &str) -> Vec<u16> {
    let mut output = Vec::new();
    output.extend(name.encode_utf16());
    output.push('=' as u16);
    output.extend(value.encode_utf16());
    output
}
