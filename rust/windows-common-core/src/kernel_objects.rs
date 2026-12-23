#![deny(unsafe_op_in_unsafe_fn)]

//! Owned mutexes, events and the server side of a named pipe.

use super::*;

/// Returns the shared monotonic deadline clock in milliseconds.
#[must_use]
pub fn monotonic_milliseconds() -> u64 {
    tick_milliseconds()
}

/// Returns the shared absolute deadline `milliseconds` from now.
#[must_use]
pub fn deadline_after(milliseconds: u32) -> u64 {
    deadline_after_milliseconds(milliseconds)
}

/// Reports whether an absolute deadline has not expired.
#[must_use]
pub fn deadline_has_time_remaining(deadline: u64) -> bool {
    deadline_has_time(deadline)
}

/// Resolves the deployment generation for the current executable.
#[must_use]
pub fn current_runtime_generation_for_current_process() -> String {
    current_runtime_generation()
}

pub(super) fn wide_nul(value: &OsStr) -> Vec<u16> {
    let mut wide = value.encode_wide().collect::<Vec<_>>();
    wide.push(0);
    wide
}

pub(super) fn owned_kernel_handle(raw: *mut c_void) -> io::Result<OwnedHandle> {
    if raw.is_null() || raw == invalid_handle_value() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: The successful Win32 creation call transfers sole ownership of
    // this non-null, non-invalid handle to the returned owner.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

/// Owns a per-user/session named mutex used to elect one launcher instance.
#[must_use = "keep this value alive while the launcher owns the singleton"]
pub struct SingleInstance {
    pub(super) _handle: OwnedHandle,
    pub(super) primary: bool,
}

impl SingleInstance {
    /// Acquires a named mutex using the supplied current-user security policy.
    ///
    /// A successful call always owns one mutex handle. `is_primary` distinguishes
    /// the launcher elected to host the command pipe from an existing instance.
    ///
    /// # Errors
    ///
    /// Returns the Win32 creation error when the named mutex cannot be opened
    /// or created.
    pub fn acquire(name: &OsStr, security: &CurrentUserSecurityAttributes) -> io::Result<Self> {
        let name = wide_nul(name);
        if name.len() == 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty mutex name",
            ));
        }
        // SAFETY: `name` is NUL-terminated UTF-16 and the security attributes
        // are borrowed for this synchronous call only.
        let raw = unsafe { CreateMutexW(security.native_attributes(), 0, name.as_ptr()) };
        let handle = owned_kernel_handle(raw)?;
        // SAFETY: Reads the thread-local result of CreateMutexW immediately.
        let primary = unsafe { GetLastError() } != ERROR_ALREADY_EXISTS;
        Ok(Self {
            _handle: handle,
            primary,
        })
    }

    /// Returns whether this process created the singleton mutex.
    #[must_use]
    pub const fn is_primary(&self) -> bool {
        self.primary
    }
}

/// Owns a manual-reset named event restricted to the current user/session.
#[must_use = "keep this value alive while another process must observe the event"]
pub struct NamedEvent {
    pub(super) handle: OwnedHandle,
}

impl NamedEvent {
    /// Creates or opens a manual-reset event under the supplied security policy.
    ///
    /// # Errors
    ///
    /// Returns the Win32 creation error when the event cannot be opened or
    /// created.
    pub fn create(name: &OsStr, security: &CurrentUserSecurityAttributes) -> io::Result<Self> {
        let name = wide_nul(name);
        if name.len() == 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty event name",
            ));
        }
        // SAFETY: `name` is NUL-terminated UTF-16 and the security attributes
        // are borrowed for this synchronous call only.
        let raw = unsafe { CreateEventW(security.native_attributes(), 1, 0, name.as_ptr()) };
        Ok(Self {
            handle: owned_kernel_handle(raw)?,
        })
    }

    /// Signals the event.
    ///
    /// # Errors
    ///
    /// Returns the Win32 signaling error.
    pub fn signal(&self) -> io::Result<()> {
        // SAFETY: `handle` owns a live event handle for this synchronous call.
        if unsafe { SetEvent(self.handle.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Resets the event to its non-signaled state.
    ///
    /// # Errors
    ///
    /// Returns the Win32 reset error.
    pub fn reset(&self) -> io::Result<()> {
        // SAFETY: `handle` owns a live event handle for this synchronous call.
        if unsafe { ResetEvent(self.handle.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Returns whether the event is currently signaled without blocking.
    #[must_use]
    pub fn is_signaled(&self) -> bool {
        // SAFETY: `handle` owns a live waitable handle for this zero-time wait.
        (unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) }) == WAIT_OBJECT_0
    }
}

impl AsHandle for NamedEvent {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.handle.as_handle()
    }
}

/// Owns an unnamed manual-reset event, for waking a thread that waits on kernel objects.
pub struct LocalEvent {
    pub(super) handle: OwnedHandle,
}

impl LocalEvent {
    /// Creates a non-signaled event.
    ///
    /// # Errors
    ///
    /// Returns the Win32 creation error.
    pub fn new() -> io::Result<Self> {
        // SAFETY: null attributes and a null name request a private, unnamed event.
        let raw = unsafe { CreateEventW(std::ptr::null_mut(), 1, 0, std::ptr::null()) };
        Ok(Self {
            handle: owned_kernel_handle(raw)?,
        })
    }

    /// Signals the event.
    ///
    /// # Errors
    ///
    /// Returns the Win32 signaling error.
    pub fn signal(&self) -> io::Result<()> {
        // SAFETY: `handle` owns a live event handle for this synchronous call.
        if unsafe { SetEvent(self.handle.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Returns the event to the non-signaled state.
    ///
    /// # Errors
    ///
    /// Returns the Win32 reset error.
    pub fn reset(&self) -> io::Result<()> {
        // SAFETY: `handle` owns a live event handle for this synchronous call.
        if unsafe { ResetEvent(self.handle.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl AsHandle for LocalEvent {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.handle.as_handle()
    }
}

/// Waits until one of `handles` is signaled and returns its index, or `None` when the wait
/// times out or fails.
#[must_use]
pub fn wait_for_any(handles: &[BorrowedHandle<'_>], timeout: Option<Duration>) -> Option<usize> {
    const WAIT_TIMEOUT_INFINITE: u32 = u32::MAX;
    const MAXIMUM_WAIT_OBJECTS: usize = 64;
    if handles.is_empty() || handles.len() > MAXIMUM_WAIT_OBJECTS {
        return None;
    }
    let milliseconds = match timeout {
        Some(timeout) => {
            u32::try_from(timeout.as_millis().min(u128::from(MAX_DWORD_MINUS_ONE))).ok()?
        }
        None => WAIT_TIMEOUT_INFINITE,
    };
    let raw = handles
        .iter()
        .map(AsRawHandle::as_raw_handle)
        .collect::<Vec<_>>();
    // SAFETY: `raw` holds `handles.len()` (at most 64) live handles borrowed for the
    // duration of this synchronous wait.
    let result = unsafe { WaitForMultipleObjects(raw.len() as u32, raw.as_ptr(), 0, milliseconds) };
    let index = result.wrapping_sub(WAIT_OBJECT_0) as usize;
    (index < handles.len()).then_some(index)
}

/// Waits for a borrowed waitable handle until `timeout` expires.
#[must_use]
pub fn wait_for_handle(handle: BorrowedHandle<'_>, timeout: Duration) -> bool {
    let Ok(milliseconds) = u32::try_from(timeout.as_millis().min(u128::from(MAX_DWORD_MINUS_ONE)))
    else {
        return false;
    };
    // SAFETY: `handle` remains borrowed and valid for this synchronous wait.
    (unsafe { WaitForSingleObject(handle.as_raw_handle(), milliseconds) }) == WAIT_OBJECT_0
}

/// Checks whether a primary launcher pipe is available without connecting to it.
#[must_use]
pub fn named_pipe_is_available(name: &OsStr, timeout: Duration) -> bool {
    let Ok(milliseconds) = u32::try_from(timeout.as_millis().min(u128::from(MAX_DWORD_MINUS_ONE)))
    else {
        return false;
    };
    let name = wide_nul(name);
    if name.len() == 1 {
        return false;
    }
    // SAFETY: `name` is a live NUL-terminated UTF-16 pipe path.
    (unsafe { WaitNamedPipeW(name.as_ptr(), milliseconds) }) != 0
}

/// Owns one overlapped local named-pipe server instance.
#[must_use = "dropping the server closes its pipe instance"]
pub struct NamedPipeServer {
    pub(super) handle: OwnedHandle,
}

impl NamedPipeServer {
    /// Creates a same-user/session, remote-client-rejecting duplex pipe.
    ///
    /// # Errors
    ///
    /// Returns a Win32 error for invalid buffer bounds or pipe creation failure.
    pub fn create(
        name: &OsStr,
        security: &CurrentUserSecurityAttributes,
        buffer_bytes: usize,
    ) -> io::Result<Self> {
        let Ok(buffer_bytes) = u32::try_from(buffer_bytes) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "pipe buffer too large",
            ));
        };
        if buffer_bytes == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty pipe buffer",
            ));
        }
        let name = wide_nul(name);
        if name.len() == 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "empty pipe name",
            ));
        }
        // SAFETY: `name` is NUL-terminated UTF-16 and the security attributes
        // are borrowed for this synchronous creation call only.
        let raw = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                // Let bounded server worker pools create every listener they
                // need; Windows still enforces the per-process pipe limit.
                255, // PIPE_UNLIMITED_INSTANCES
                buffer_bytes,
                buffer_bytes,
                100,
                security.native_attributes(),
            )
        };
        Ok(Self {
            handle: owned_kernel_handle(raw)?,
        })
    }

    /// Waits for one client until `deadline` or the supplied stop event.
    #[must_use]
    pub fn connect_until(&self, deadline: u64, stop: &NamedEvent) -> bool {
        pipe_connect_client(
            self.handle.as_raw_handle(),
            deadline,
            stop.handle.as_raw_handle(),
        )
    }

    /// Waits for one client until `deadline`, returning early without one
    /// when any of `wake` is signaled: a process that exited, an event. The
    /// caller sleeps in the kernel for as long as nothing needs it.
    #[must_use]
    pub fn connect_until_any(&self, deadline: u64, wake: &[BorrowedHandle<'_>]) -> bool {
        let wake = wake
            .iter()
            .map(AsRawHandle::as_raw_handle)
            .collect::<Vec<_>>();
        pipe_connect_client_or_wake(self.handle.as_raw_handle(), deadline, &wake)
    }

    /// Verifies the connected pipe client against this user/session identity.
    #[must_use]
    pub fn verifies_client(&self, identity: &CurrentUserRuntimeIdentity) -> bool {
        identity.verifies_pipe_client(self.handle.as_handle())
    }

    /// Waits for one client until `deadline`, or until `stop` is signaled
    /// when one is supplied.
    #[must_use]
    pub fn connect_waiting(&self, deadline: u64, stop: Option<BorrowedHandle<'_>>) -> bool {
        pipe_connect_client(
            self.handle.as_raw_handle(),
            deadline,
            stop.map_or(std::ptr::null_mut(), |stop| stop.as_raw_handle()),
        )
    }

    /// Returns the connected client's process ID after enforcing the same
    /// user/session peer policy as [`Self::verifies_client`].
    #[must_use]
    pub fn verified_client_process_id(&self, identity: &CurrentUserRuntimeIdentity) -> Option<u32> {
        identity.verified_pipe_client_process_id(self.handle.as_handle())
    }

    /// Fully verifies the connected client (peer policy + executable path and
    /// file identity) for same-executable gating such as the presentation
    /// pipe server (082 slice 1).
    #[must_use]
    pub fn verified_client(
        &self,
        identity: &CurrentUserRuntimeIdentity,
    ) -> Option<VerifiedPipePeer> {
        identity.verified_pipe_client(self.handle.as_handle())
    }

    /// Reads exactly `bytes.len()` bytes before `deadline`.
    #[must_use]
    pub fn read_exact(&self, bytes: &mut [u8], deadline: u64) -> bool {
        read_named_pipe_exact(self.handle.as_handle(), bytes, deadline)
    }

    /// Writes all bytes before `deadline`.
    #[must_use]
    pub fn write_all(&self, bytes: &[u8], deadline: u64) -> bool {
        write_named_pipe_all(self.handle.as_handle(), bytes, deadline)
    }

    /// Waits for the connected client to close after consuming a final response.
    ///
    /// This is bounded by `deadline`; it is intended only for process-shutdown
    /// responses where dropping the server immediately could discard unread bytes.
    #[must_use]
    pub fn wait_for_client_disconnect(&self, deadline: u64) -> bool {
        loop {
            // SAFETY: the pipe handle is live and all optional output buffers are
            // null because this call only probes whether the client remains connected.
            if unsafe {
                PeekNamedPipe(
                    self.handle.as_raw_handle(),
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            } == 0
            {
                return true;
            }
            if monotonic_milliseconds() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Drop for NamedPipeServer {
    fn drop(&mut self) {
        // SAFETY: `handle` remains live until its OwnedHandle field drops. A
        // best-effort disconnect releases a connected client before closure.
        unsafe {
            let _ = DisconnectNamedPipe(self.handle.as_raw_handle());
        }
    }
}

/// Reads exactly `bytes.len()` bytes from an overlapped named pipe before the
/// absolute deadline expires.
#[must_use]
pub(crate) fn read_named_pipe_exact(
    pipe: BorrowedHandle<'_>,
    bytes: &mut [u8],
    deadline: u64,
) -> bool {
    pipe_transfer(
        pipe.as_raw_handle(),
        false,
        bytes.as_mut_ptr(),
        bytes.len(),
        deadline,
    )
}

/// Writes all bytes to an overlapped named pipe before the absolute deadline
/// expires.
#[must_use]
pub(crate) fn write_named_pipe_all(pipe: BorrowedHandle<'_>, bytes: &[u8], deadline: u64) -> bool {
    pipe_transfer(
        pipe.as_raw_handle(),
        true,
        bytes.as_ptr().cast_mut(),
        bytes.len(),
        deadline,
    )
}
