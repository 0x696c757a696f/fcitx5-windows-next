#![deny(unsafe_op_in_unsafe_fn)]

//! Bounded reads and writes on a named pipe, and the client side of a connection.

use super::*;

pub(super) fn remaining_milliseconds(deadline: u64) -> Option<u32> {
    // SAFETY: Monotonic Windows tick query with no preconditions.
    let now = unsafe { GetTickCount64() };
    if now >= deadline {
        return None;
    }
    Some((deadline - now).min(MAX_DWORD_MINUS_ONE) as u32)
}

pub fn deadline_after_milliseconds(milliseconds: u32) -> u64 {
    // SAFETY: Monotonic Windows tick query with no preconditions.
    unsafe { GetTickCount64() }.saturating_add(milliseconds as u64)
}

pub fn tick_milliseconds() -> u64 {
    // SAFETY: Monotonic Windows tick query with no preconditions.
    unsafe { GetTickCount64() }
}

pub fn deadline_has_time(deadline: u64) -> bool {
    remaining_milliseconds(deadline).is_some()
}

pub(super) fn pipe_transfer(
    pipe: *mut c_void,
    write: bool,
    data: *mut u8,
    size: usize,
    deadline: u64,
) -> bool {
    pipe_transfer_with_stop(pipe, write, data, size, deadline, std::ptr::null_mut())
}

pub(super) fn pipe_transfer_with_stop(
    pipe: *mut c_void,
    write: bool,
    data: *mut u8,
    size: usize,
    deadline: u64,
    stop_handle: *mut c_void,
) -> bool {
    const ERROR_IO_PENDING: u32 = 997;
    const WAIT_OBJECT_0: u32 = 0;

    if pipe.is_null() || pipe == invalid_handle_value() || (data.is_null() && size != 0) {
        return false;
    }
    let mut completed = 0_usize;
    while completed < size {
        let Some(wait) = remaining_milliseconds(deadline) else {
            return false;
        };
        let remaining = size - completed;
        if remaining > u32::MAX as usize {
            return false;
        }
        // SAFETY: Creates an unnamed manual-reset event for one overlapped I/O.
        let event = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            return false;
        }
        let mut operation = Overlapped {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            event,
        };
        let mut transferred = 0_u32;
        // SAFETY: The caller supplies a valid pipe handle and a buffer covering
        // `size` bytes for this operation. Windows validates the handle. The
        // event and OVERLAPPED live until the operation is completed/cancelled.
        let immediate = unsafe {
            if write {
                WriteFile(
                    pipe,
                    data.add(completed).cast::<c_void>(),
                    remaining as u32,
                    &mut transferred,
                    &mut operation,
                )
            } else {
                ReadFile(
                    pipe,
                    data.add(completed).cast::<c_void>(),
                    remaining as u32,
                    &mut transferred,
                    &mut operation,
                )
            }
        };
        let mut success = immediate != 0;
        if !success {
            // SAFETY: Reads the thread-local Win32 error for the I/O call above.
            let error = unsafe { GetLastError() };
            if error == ERROR_IO_PENDING {
                let wait_result = if stop_handle.is_null() {
                    // SAFETY: Waits on the event owned by this operation.
                    unsafe { WaitForSingleObject(event, wait) }
                } else {
                    let handles = [event, stop_handle];
                    // SAFETY: Waits on the operation event and the stop handle;
                    // both are live handles for the duration of the call.
                    unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, wait) }
                };
                if wait_result == WAIT_OBJECT_0 {
                    // SAFETY: The event signaled that this overlapped operation completed.
                    success = unsafe {
                        GetOverlappedResult(pipe, &mut operation, &mut transferred, 0) != 0
                    };
                } else {
                    // SAFETY: Cancels and drains this specific outstanding operation before
                    // closing the event handle.
                    unsafe {
                        CancelIoEx(pipe, &mut operation);
                        GetOverlappedResult(pipe, &mut operation, &mut transferred, 1);
                    }
                    success = false;
                }
            }
        }
        // SAFETY: `event` is a live handle from CreateEventW above.
        unsafe { CloseHandle(event) };
        if !success || transferred == 0 {
            return false;
        }
        completed += transferred as usize;
    }
    true
}

pub(super) fn pipe_connect_client(
    pipe: *mut c_void,
    deadline: u64,
    stop_handle: *mut c_void,
) -> bool {
    if stop_handle.is_null() {
        pipe_connect_client_or_wake(pipe, deadline, &[])
    } else {
        pipe_connect_client_or_wake(pipe, deadline, &[stop_handle])
    }
}

/// Waits for a client until `deadline` or until one of `wake_handles` is
/// signaled, whichever comes first. Only a connected client returns true.
pub(super) fn pipe_connect_client_or_wake(
    pipe: *mut c_void,
    deadline: u64,
    wake_handles: &[*mut c_void],
) -> bool {
    // WaitForMultipleObjects takes at most 64 handles; one is the connect event.
    const MAXIMUM_WAKE_HANDLES: usize = 63;
    const ERROR_PIPE_CONNECTED: u32 = 535;
    const ERROR_IO_PENDING: u32 = 997;
    const WAIT_OBJECT_0: u32 = 0;

    if pipe.is_null() || pipe == invalid_handle_value() || wake_handles.len() > MAXIMUM_WAKE_HANDLES
    {
        return false;
    }
    // SAFETY: Creates an unnamed manual-reset event for one overlapped connect.
    let event = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
    if event.is_null() {
        return false;
    }
    let mut operation = Overlapped {
        internal: 0,
        internal_high: 0,
        offset: 0,
        offset_high: 0,
        event,
    };
    // SAFETY: The pipe is a live named-pipe server handle created for
    // overlapped I/O; the event/OVERLAPPED live until the connect completes.
    let immediate = unsafe { ConnectNamedPipe(pipe, &mut operation) };
    let mut connected = immediate != 0;
    if !connected {
        // SAFETY: Reads the thread-local Win32 error for the connect call above.
        let error = unsafe { GetLastError() };
        if error == ERROR_PIPE_CONNECTED {
            connected = true;
        } else if error == ERROR_IO_PENDING {
            let Some(wait) = remaining_milliseconds(deadline) else {
                let mut transferred = 0_u32;
                // SAFETY: `operation` is the outstanding connect on this live
                // pipe; Windows permits cancelling and then draining it before
                // the event handle is closed.
                unsafe {
                    CancelIoEx(pipe, &mut operation);
                    GetOverlappedResult(pipe, &mut operation, &mut transferred, 1);
                    CloseHandle(event);
                }
                return false;
            };
            let wait_result = if wake_handles.is_empty() {
                // SAFETY: Waits on the event owned by this operation.
                unsafe { WaitForSingleObject(event, wait) }
            } else {
                let mut handles = Vec::with_capacity(wake_handles.len() + 1);
                handles.push(event);
                handles.extend_from_slice(wake_handles);
                // SAFETY: Waits on the operation event and the caller's wake
                // handles; all are live for the duration of the call.
                unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, wait) }
            };
            if wait_result == WAIT_OBJECT_0 {
                let mut transferred = 0_u32;
                // SAFETY: The event signaled that the connect completed.
                connected =
                    unsafe { GetOverlappedResult(pipe, &mut operation, &mut transferred, 0) != 0 };
            } else {
                let mut transferred = 0_u32;
                // SAFETY: `operation` is the outstanding connect on this live
                // pipe; Windows permits cancelling and then draining it before
                // the event handle is closed.
                unsafe {
                    CancelIoEx(pipe, &mut operation);
                    GetOverlappedResult(pipe, &mut operation, &mut transferred, 1);
                }
            }
        }
    }
    // SAFETY: `event` is a live handle from CreateEventW above.
    unsafe { CloseHandle(event) };
    connected
}

pub(super) fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let chunk = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([chunk[0], chunk[1]]))
}

pub(super) fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let chunk = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
}

pub(super) fn read_u64_le(bytes: &[u8], offset: usize) -> Option<u64> {
    let chunk = bytes.get(offset..offset + 8)?;
    Some(u64::from_le_bytes([
        chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
    ]))
}

pub(super) fn ipc_response_header_body_size(header: &[u8]) -> Option<usize> {
    if header.len() != IPC_HEADER_SIZE
        || read_u32_le(header, 0)? != IPC_MAGIC
        || read_u16_le(header, 4)? != IPC_VERSION
    {
        return None;
    }
    let message_type = read_u16_le(header, 6)?;
    let frame_limit = match message_type {
        IPC_CONFIG_RESPONSE_TYPE => IPC_MAX_CONTROL_FRAME_SIZE,
        3 | 5 => return None,
        2..=11 | IPC_STATUS_AREA_RESPONSE_TYPE => IPC_MAX_HOT_FRAME_SIZE,
        _ => return None,
    };
    let body_size = read_u32_le(header, 8)? as usize;
    let request_id = read_u64_le(header, 12)?;
    let response_to = read_u64_le(header, 20)?;
    if request_id == 0 || response_to == 0 {
        return None;
    }
    (body_size <= frame_limit - IPC_HEADER_SIZE).then_some(body_size)
}

/// The largest request frame the client sends for `request`'s type.
pub(super) fn ipc_request_frame_limit(request: &[u8]) -> usize {
    match read_u16_le(request, 6) {
        Some(IPC_CONFIG_REQUEST_TYPE) => IPC_MAX_CONTROL_FRAME_SIZE,
        _ => IPC_MAX_HOT_FRAME_SIZE,
    }
}

pub(super) fn pipe_transact(
    pipe: *mut c_void,
    request: &[u8],
    response_output: *mut u8,
    response_capacity: usize,
    deadline: u64,
) -> Fcitx5WindowsCommonPipeTransact {
    if request.is_empty()
        || request.len() > ipc_request_frame_limit(request)
        || response_output.is_null()
        || response_capacity < IPC_HEADER_SIZE
        || !pipe_transfer(
            pipe,
            true,
            request.as_ptr() as *mut u8,
            request.len(),
            deadline,
        )
    {
        return Fcitx5WindowsCommonPipeTransact::default();
    }
    let mut header = [0_u8; IPC_HEADER_SIZE];
    if !pipe_transfer(pipe, false, header.as_mut_ptr(), header.len(), deadline) {
        return Fcitx5WindowsCommonPipeTransact::default();
    }
    let Some(body_size) = ipc_response_header_body_size(&header) else {
        return Fcitx5WindowsCommonPipeTransact::default();
    };
    let response_len = IPC_HEADER_SIZE + body_size;
    if response_len > response_capacity {
        return Fcitx5WindowsCommonPipeTransact::default();
    }
    // SAFETY: The caller supplied writable response storage for
    // `response_capacity` bytes. The checked response length is within it.
    unsafe { std::ptr::copy_nonoverlapping(header.as_ptr(), response_output, header.len()) };
    if body_size != 0
        && !pipe_transfer(
            pipe,
            false,
            // SAFETY: `response_len <= response_capacity`, so the body starts
            // inside the same writable allocation.
            unsafe { response_output.add(IPC_HEADER_SIZE) },
            body_size,
            deadline,
        )
    {
        return Fcitx5WindowsCommonPipeTransact::default();
    }
    Fcitx5WindowsCommonPipeTransact {
        status: 1,
        response_len,
    }
}

pub(super) fn pipe_transact_with_error(
    pipe: *mut c_void,
    request: &[u8],
    response_output: *mut u8,
    response_capacity: usize,
    deadline: u64,
) -> Fcitx5WindowsCommonPipeTransactWithError {
    if request.is_empty()
        || request.len() > ipc_request_frame_limit(request)
        || response_output.is_null()
        || response_capacity < IPC_HEADER_SIZE
    {
        return Fcitx5WindowsCommonPipeTransactWithError {
            failure_error: ERROR_INVALID_DATA,
            ..Default::default()
        };
    }
    if !pipe_transfer(
        pipe,
        true,
        request.as_ptr() as *mut u8,
        request.len(),
        deadline,
    ) {
        return Fcitx5WindowsCommonPipeTransactWithError {
            failure_error: ERROR_TIMEOUT,
            ..Default::default()
        };
    }
    let mut header = [0_u8; IPC_HEADER_SIZE];
    if !pipe_transfer(pipe, false, header.as_mut_ptr(), header.len(), deadline) {
        return Fcitx5WindowsCommonPipeTransactWithError {
            failure_error: ERROR_TIMEOUT,
            ..Default::default()
        };
    }
    let Some(body_size) = ipc_response_header_body_size(&header) else {
        return Fcitx5WindowsCommonPipeTransactWithError {
            failure_error: ERROR_INVALID_DATA,
            ..Default::default()
        };
    };
    let response_len = IPC_HEADER_SIZE + body_size;
    if response_len > response_capacity {
        return Fcitx5WindowsCommonPipeTransactWithError {
            failure_error: ERROR_INVALID_DATA,
            ..Default::default()
        };
    }
    // SAFETY: The caller supplied writable response storage for
    // `response_capacity` bytes. The checked response length is within it.
    unsafe { std::ptr::copy_nonoverlapping(header.as_ptr(), response_output, header.len()) };
    if body_size != 0
        && !pipe_transfer(
            pipe,
            false,
            // SAFETY: `response_len <= response_capacity`, so the body starts
            // inside the same writable allocation.
            unsafe { response_output.add(IPC_HEADER_SIZE) },
            body_size,
            deadline,
        )
    {
        return Fcitx5WindowsCommonPipeTransactWithError {
            failure_error: ERROR_TIMEOUT,
            ..Default::default()
        };
    }
    Fcitx5WindowsCommonPipeTransactWithError {
        status: 1,
        failure_error: 0,
        response_len,
    }
}

pub(super) fn open_pipe_client(
    pipe_name: &[u16],
    deadline: u64,
    wait_when_busy: bool,
) -> *mut c_void {
    const ERROR_PIPE_BUSY: u32 = 231;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;

    if pipe_name.is_empty() || remaining_milliseconds(deadline).is_none() {
        return invalid_handle_value();
    }
    let mut name = pipe_name.to_vec();
    name.push(0);
    loop {
        // SAFETY: `name` is an owned null-terminated UTF-16 string. The pipe is
        // opened for overlapped client I/O, matching the previous C++ clients.
        let pipe = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                std::ptr::null_mut(),
            )
        };
        if !pipe.is_null() && pipe != invalid_handle_value() {
            return pipe;
        }
        // SAFETY: Reads the thread-local Win32 error for CreateFileW above.
        let error = unsafe { GetLastError() };
        let Some(wait) = remaining_milliseconds(deadline) else {
            // SAFETY: Restores the opening failure as the externally visible error.
            unsafe { SetLastError(error) };
            return invalid_handle_value();
        };
        if !wait_when_busy || error != ERROR_PIPE_BUSY || wait == 0 {
            // SAFETY: Restores the opening failure as the externally visible error.
            unsafe { SetLastError(error) };
            return invalid_handle_value();
        }
        // SAFETY: `name` remains alive and null-terminated for the wait call.
        if unsafe { WaitNamedPipeW(name.as_ptr(), wait) } == 0 {
            // SAFETY: Preserve the original busy/open failure, matching the C++
            // retry loop's externally visible error behavior.
            unsafe { SetLastError(error) };
            return invalid_handle_value();
        }
    }
}

pub(super) fn close_pipe_client(pipe: *mut c_void) {
    if pipe.is_null() || pipe == invalid_handle_value() {
        return;
    }
    // SAFETY: `pipe` is expected to be a live overlapped pipe client handle.
    // CancelIoEx is best-effort cleanup before CloseHandle, matching the
    // previous C++ client shutdown behavior.
    unsafe {
        CancelIoEx(pipe, std::ptr::null_mut());
        CloseHandle(pipe);
    }
}

/// Reports whether the server end of a client pipe is still connected. A
/// server that closed the pipe is only noticed by the next write otherwise,
/// after the request is already lost.
pub(super) fn pipe_client_is_connected(pipe: *mut c_void) -> bool {
    if pipe.is_null() || pipe == invalid_handle_value() {
        return false;
    }
    // SAFETY: `pipe` is a caller-owned pipe handle that Windows validates; all
    // optional output buffers are null because this only probes the connection.
    unsafe {
        PeekNamedPipe(
            pipe,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ) != 0
    }
}

pub(super) fn pipe_server_process_id(pipe: *mut c_void) -> Option<u32> {
    if pipe.is_null() || pipe == invalid_handle_value() {
        return None;
    }
    let mut process_id = 0_u32;
    // SAFETY: `pipe` is a caller-supplied named-pipe handle. Windows validates
    // the handle and writes a process id only on success.
    let ok = unsafe { GetNamedPipeServerProcessId(pipe, &mut process_id) };
    (ok != 0 && process_id != 0).then_some(process_id)
}

pub(super) fn pipe_client_process_id(pipe: *mut c_void) -> Option<u32> {
    if pipe.is_null() || pipe == invalid_handle_value() {
        return None;
    }
    let mut process_id = 0_u32;
    // SAFETY: `pipe` is a caller-supplied named-pipe handle. Windows validates
    // the handle and writes a process id only on success.
    let ok = unsafe { GetNamedPipeClientProcessId(pipe, &mut process_id) };
    (ok != 0 && process_id != 0).then_some(process_id)
}
