#![deny(unsafe_op_in_unsafe_fn)]

//! Who the current user is, and the access control lists of pipes and events.

use super::*;

pub(super) fn may_launch_user_engine(
    service_account: bool,
    session_id: u32,
    secure_desktop: bool,
    user_sid: &str,
) -> bool {
    !service_account && session_id != 0 && !secure_desktop && !user_sid.is_empty()
}

pub(super) fn pipe_security_sddl(
    service_account: bool,
    session_id: u32,
    user_sid: &str,
) -> Option<String> {
    if service_account || session_id == 0 || user_sid.is_empty() {
        return None;
    }
    Some(format!(
        "D:P(A;;GA;;;SY)(A;;GA;;;{user_sid})S:(ML;;NW;;;ME)"
    ))
}

/// Like [`pipe_security_sddl`], but also admits the same user's packaged
/// (AppContainer) apps, which run at low integrity. They get read/write on the
/// pipe only; the user ACE still has to match, so other users stay out.
pub(super) fn app_container_pipe_security_sddl(
    service_account: bool,
    session_id: u32,
    user_sid: &str,
) -> Option<String> {
    if service_account || session_id == 0 || user_sid.is_empty() {
        return None;
    }
    Some(format!(
        "D:P(A;;GA;;;SY)(A;;GA;;;{user_sid})(A;;GRGW;;;AC)S:(ML;;NW;;;LW)"
    ))
}

pub(super) fn pipe_security_descriptor(
    service_account: bool,
    session_id: u32,
    user_sid: &str,
    allow_app_containers: bool,
) -> Option<*mut c_void> {
    let sddl = if allow_app_containers {
        app_container_pipe_security_sddl(service_account, session_id, user_sid)?
    } else {
        pipe_security_sddl(service_account, session_id, user_sid)?
    };
    let mut wide: Vec<u16> = sddl.encode_utf16().collect();
    wide.push(0);
    let mut descriptor: *mut c_void = std::ptr::null_mut();
    // SAFETY: `wide` is NUL-terminated UTF-16 and `descriptor` is a valid out
    // pointer. On success, Windows returns a LocalAlloc-owned descriptor that
    // the C++ RAII wrapper releases with LocalFree.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            std::ptr::null_mut(),
        )
    };
    (ok != 0 && !descriptor.is_null()).then_some(descriptor)
}

#[repr(C)]
/// Windows security attributes borrowed from a live descriptor owner.
///
/// The fields are intentionally private: callers can pass this borrowed value
/// to a native API during the borrow, but cannot safely extract or retain its
/// descriptor pointer.
pub(crate) struct SecurityAttributes {
    pub(super) n_length: u32,
    pub(super) security_descriptor: *mut c_void,
    pub(super) inherit_handle: i32,
}

pub(super) struct PipeSecurityState {
    pub(super) descriptor: *mut c_void,
    pub(super) attributes: SecurityAttributes,
}

/// Owns the current user's pipe security descriptor and its native attributes.
///
/// This type intentionally does not implement `Send` or `Sync`: its raw
/// LocalAlloc-backed descriptor is only exposed as an immutable borrow for a
/// synchronous native call on the constructing thread.
pub struct CurrentUserSecurityAttributes {
    pub(super) state: PipeSecurityState,
}

impl CurrentUserSecurityAttributes {
    pub(super) fn from_identity(
        service_account: bool,
        session_id: u32,
        secure_desktop: bool,
        user_sid: &str,
    ) -> Option<Self> {
        may_launch_user_engine(service_account, session_id, secure_desktop, user_sid)
            .then(|| Self::from_pipe_identity(service_account, session_id, user_sid))?
    }

    pub(super) fn from_pipe_identity(
        service_account: bool,
        session_id: u32,
        user_sid: &str,
    ) -> Option<Self> {
        Some(Self {
            state: pipe_security_state(service_account, session_id, user_sid, false)?,
        })
    }

    pub(super) fn from_app_container_pipe_identity(
        service_account: bool,
        session_id: u32,
        user_sid: &str,
    ) -> Option<Self> {
        Some(Self {
            state: pipe_security_state(service_account, session_id, user_sid, true)?,
        })
    }

    pub(super) fn native_attributes(&self) -> *mut c_void {
        (&self.state.attributes as *const SecurityAttributes)
            .cast_mut()
            .cast::<c_void>()
    }
}

/// The current interactive user's process identity for namespaced IPC and
/// peer verification.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CurrentUserRuntimeIdentity {
    pub(super) process_id: u32,
    pub(super) session_id: u32,
    pub(super) user_sid: String,
    pub(super) executable_path: PathBuf,
    pub(super) service_account: bool,
    pub(super) secure_desktop: bool,
}

impl CurrentUserRuntimeIdentity {
    /// Resolves the identity only when this process may run the per-user
    /// launcher and engine.
    #[must_use]
    pub fn current() -> Option<Self> {
        let query = current_identity(std::ptr::null_mut(), 0, std::ptr::null_mut(), 0);
        if query.status == 0 || query.user_sid_len == 0 || query.executable_path_len == 0 {
            return None;
        }
        let mut user_sid = vec![0_u16; query.user_sid_len];
        let mut executable_path = vec![0_u16; query.executable_path_len];
        let identity = current_identity(
            user_sid.as_mut_ptr(),
            user_sid.len(),
            executable_path.as_mut_ptr(),
            executable_path.len(),
        );
        if identity.status == 0
            || identity.user_sid_len != user_sid.len()
            || identity.executable_path_len != executable_path.len()
        {
            return None;
        }
        let user_sid = String::from_utf16(&user_sid).ok()?;
        let executable_path = PathBuf::from(OsString::from_wide(&executable_path));
        may_launch_user_engine(
            identity.service_account != 0,
            identity.session_id,
            identity.secure_desktop != 0,
            &user_sid,
        )
        .then_some(Self {
            process_id: identity.process_id,
            session_id: identity.session_id,
            user_sid,
            executable_path,
            service_account: identity.service_account != 0,
            secure_desktop: identity.secure_desktop != 0,
        })
    }

    /// Returns the process id associated with this identity.
    #[must_use]
    pub const fn process_id(&self) -> u32 {
        self.process_id
    }

    /// Returns the interactive logon session id.
    #[must_use]
    pub const fn session_id(&self) -> u32 {
        self.session_id
    }

    /// Returns the launcher executable path captured with the identity.
    #[must_use]
    pub fn executable_path(&self) -> &Path {
        &self.executable_path
    }

    /// Creates security attributes for named objects restricted to this exact
    /// interactive user and session.
    #[must_use]
    pub fn security_attributes(&self) -> Option<CurrentUserSecurityAttributes> {
        CurrentUserSecurityAttributes::from_identity(
            self.service_account,
            self.session_id,
            self.secure_desktop,
            &self.user_sid,
        )
    }

    /// Creates security attributes for a pipe that text-service clients use.
    /// Unlike [`Self::security_attributes`], the same user's AppContainer
    /// apps may also connect, so input works in packaged apps.
    #[must_use]
    pub fn app_container_pipe_security_attributes(&self) -> Option<CurrentUserSecurityAttributes> {
        may_launch_user_engine(
            self.service_account,
            self.session_id,
            self.secure_desktop,
            &self.user_sid,
        )
        .then(|| {
            CurrentUserSecurityAttributes::from_app_container_pipe_identity(
                self.service_account,
                self.session_id,
                &self.user_sid,
            )
        })?
    }

    /// Creates the generation-aware, current-user/session named-pipe path.
    #[must_use]
    pub fn local_endpoint_name(&self, generation: &str, channel: &str) -> Option<OsString> {
        local_name(
            true,
            &self.user_sid,
            self.session_id,
            generation,
            channel,
            &local_test_namespace().unwrap_or_default(),
        )
        .map(OsString::from)
    }

    /// Creates the generation-aware, current-user/session local kernel-object
    /// name.
    #[must_use]
    pub fn local_object_name(&self, generation: &str, channel: &str) -> Option<OsString> {
        local_name(
            false,
            &self.user_sid,
            self.session_id,
            generation,
            channel,
            &local_test_namespace().unwrap_or_default(),
        )
        .map(OsString::from)
    }

    /// Accepts only a named-pipe client from the same interactive principal
    /// and session.
    #[must_use]
    pub(crate) fn verifies_pipe_client(&self, pipe: BorrowedHandle<'_>) -> bool {
        self.verified_pipe_client_process_id(pipe).is_some()
    }

    /// Returns the verified named-pipe client's process ID when it belongs to
    /// this exact interactive principal and session.
    #[must_use]
    pub(crate) fn verified_pipe_client_process_id(&self, pipe: BorrowedHandle<'_>) -> Option<u32> {
        let peer = verified_pipe_client_peer(
            pipe.as_raw_handle(),
            self.service_account,
            self.session_id,
            self.secure_desktop,
            &self.user_sid,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
        );
        (peer.status != 0 && peer.process_id != 0).then_some(peer.process_id)
    }

    /// Fully verifies a connected named-pipe client: user/session policy plus
    /// the client executable path and its on-disk file identity (082 slice 1).
    ///
    /// Mirrors the C++ `verifyPipeClient` two-phase query: the first call
    /// sizes the SID and path buffers, the second fills and validates them.
    #[must_use]
    pub(crate) fn verified_pipe_client(
        &self,
        pipe: BorrowedHandle<'_>,
    ) -> Option<VerifiedPipePeer> {
        let query = verified_pipe_client_peer(
            pipe.as_raw_handle(),
            self.service_account,
            self.session_id,
            self.secure_desktop,
            &self.user_sid,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
        );
        if query.status == 0 || query.user_sid_len == 0 || query.executable_path_len == 0 {
            return None;
        }
        let mut user_sid = vec![0_u16; query.user_sid_len];
        let mut executable_path = vec![0_u16; query.executable_path_len];
        let mut final_path = vec![0_u16; query.executable_final_path_len];
        let filled = verified_pipe_client_peer(
            pipe.as_raw_handle(),
            self.service_account,
            self.session_id,
            self.secure_desktop,
            &self.user_sid,
            user_sid.as_mut_ptr(),
            user_sid.len(),
            executable_path.as_mut_ptr(),
            executable_path.len(),
            final_path.as_mut_ptr(),
            final_path.len(),
        );
        if filled.status == 0
            || filled.user_sid_len != user_sid.len()
            || filled.executable_path_len != executable_path.len()
        {
            return None;
        }
        let user_sid = String::from_utf16(&user_sid).ok()?;
        let executable_path = String::from_utf16_lossy(&executable_path);
        let executable_final_path = String::from_utf16_lossy(&final_path);
        // The C++ copyExecutableFileIdentity contract: a verified file needs
        // a non-empty final path that fits the queried buffer.
        let executable_file = if filled.executable_file_status != 0
            && filled.executable_final_path_len != 0
            && filled.executable_final_path_len <= final_path.len()
        {
            Some(VerifiedExecutableFileIdentity {
                volume_serial_number: filled.executable_file_volume_serial_number,
                file_index_high: filled.executable_file_index_high,
                file_index_low: filled.executable_file_index_low,
                number_of_links: filled.executable_file_number_of_links,
                contains_reparse_point: filled.executable_file_contains_reparse_point != 0,
                final_path: executable_final_path.clone(),
            })
        } else {
            None
        };
        Some(VerifiedPipePeer {
            process_id: filled.process_id,
            session_id: filled.session_id,
            service_account: filled.service_account != 0,
            user_sid,
            executable_path,
            executable_final_path,
            executable_file,
        })
    }
}

impl Drop for PipeSecurityState {
    fn drop(&mut self) {
        if !self.descriptor.is_null() {
            // SAFETY: `descriptor` is a LocalAlloc-owned security descriptor
            // returned by ConvertStringSecurityDescriptorToSecurityDescriptorW.
            unsafe {
                LocalFree(self.descriptor);
            }
            self.descriptor = std::ptr::null_mut();
            self.attributes.security_descriptor = std::ptr::null_mut();
        }
    }
}

#[repr(C)]
pub(super) struct TrusteeW {
    pub(super) multiple_trustee: *mut TrusteeW,
    pub(super) multiple_trustee_operation: i32,
    pub(super) trustee_form: i32,
    pub(super) trustee_type: i32,
    pub(super) name: *mut c_void,
}

#[repr(C)]
pub(super) struct ExplicitAccessW {
    pub(super) access_permissions: u32,
    pub(super) access_mode: i32,
    pub(super) inheritance: u32,
    pub(super) trustee: TrusteeW,
}

const SE_FILE_OBJECT: u32 = 1;
const SE_KERNEL_OBJECT: u32 = 6;

const NO_INHERITANCE: u32 = 0;
const SUB_CONTAINERS_AND_OBJECTS_INHERIT: u32 = 3;

/// Adds an allow ACE for ALL APPLICATION PACKAGES to the DACL of `object`.
pub(super) fn grant_app_containers(
    object: *mut c_void,
    object_type: u32,
    access: u32,
    inheritance: u32,
) -> bool {
    const DACL_SECURITY_INFORMATION: u32 = 0x4;
    const GRANT_ACCESS: i32 = 1;
    const TRUSTEE_IS_SID: i32 = 0;
    const TRUSTEE_IS_WELL_KNOWN_GROUP: i32 = 5;
    const ERROR_SUCCESS_CODE: u32 = 0;

    let all_app_packages: Vec<u16> = "S-1-15-2-1\0".encode_utf16().collect();
    let mut sid = std::ptr::null_mut();
    // SAFETY: `all_app_packages` is NUL-terminated UTF-16 and `sid` is a
    // valid out pointer; a returned SID is released with LocalFree below.
    if unsafe { ConvertStringSidToSidW(all_app_packages.as_ptr(), &mut sid) } == 0 || sid.is_null()
    {
        return false;
    }
    let mut dacl = std::ptr::null_mut();
    let mut descriptor = std::ptr::null_mut();
    // SAFETY: `object` is a live handle opened with READ_CONTROL, and the out
    // pointers are valid. `dacl` points into `descriptor`, which is released
    // with LocalFree below.
    let read = unsafe {
        GetSecurityInfo(
            object,
            object_type,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut descriptor,
        )
    };
    let mut granted = false;
    if read == ERROR_SUCCESS_CODE {
        let entry = ExplicitAccessW {
            access_permissions: access,
            access_mode: GRANT_ACCESS,
            inheritance,
            trustee: TrusteeW {
                multiple_trustee: std::ptr::null_mut(),
                multiple_trustee_operation: 0,
                trustee_form: TRUSTEE_IS_SID,
                trustee_type: TRUSTEE_IS_WELL_KNOWN_GROUP,
                name: sid,
            },
        };
        let mut new_dacl = std::ptr::null_mut();
        // SAFETY: `entry` names a live SID, `dacl` is the object's current
        // DACL (or null), and `new_dacl` is a valid out pointer released with
        // LocalFree below.
        if unsafe { SetEntriesInAclW(1, &entry, dacl, &mut new_dacl) } == ERROR_SUCCESS_CODE
            && !new_dacl.is_null()
        {
            // SAFETY: `object` was opened with WRITE_DAC and `new_dacl` is a
            // valid ACL for the duration of the call.
            granted = unsafe {
                SetSecurityInfo(
                    object,
                    object_type,
                    DACL_SECURITY_INFORMATION,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    new_dacl,
                    std::ptr::null_mut(),
                )
            } == ERROR_SUCCESS_CODE;
            // SAFETY: `new_dacl` was allocated by SetEntriesInAclW.
            unsafe { LocalFree(new_dacl) };
        }
    }
    // SAFETY: Each pointer is either null or was allocated by the matching
    // Windows call above.
    unsafe {
        if !descriptor.is_null() {
            LocalFree(descriptor);
        }
        LocalFree(sid);
    }
    granted
}

/// Lets AppContainer apps, such as those from the Microsoft Store, load the
/// text service in `root` and check which program serves its pipe. Program
/// Files already allows it; a copy installed or extracted anywhere else does
/// not, and typing would do nothing in those apps. The user data of a portable
/// copy, next to these directories, stays closed to them.
pub fn allow_app_containers_to_read_programs(root: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;

    const FILE_GENERIC_READ_EXECUTE: u32 = 0x0012_00A9;
    const WRITE_DAC: u32 = 0x0004_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

    ["tsf", "bin", "runtime"]
        .map(|name| root.join(name))
        .iter()
        .filter(|directory| directory.is_dir())
        .fold(true, |granted, directory| {
            // Windows also gives the entry to the files that are already there.
            let handle = std::fs::OpenOptions::new()
                .access_mode(FILE_GENERIC_READ_EXECUTE | WRITE_DAC)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(directory);
            handle.is_ok_and(|handle| {
                grant_app_containers(
                    handle.as_raw_handle().cast(),
                    SE_FILE_OBJECT,
                    FILE_GENERIC_READ_EXECUTE,
                    SUB_CONTAINERS_AND_OBJECTS_INHERIT,
                )
            }) && granted
        })
}

/// Lets the same user's AppContainer apps verify this process as a pipe
/// server. Their text service opens the server process for
/// `PROCESS_QUERY_LIMITED_INFORMATION` and its token for `TOKEN_QUERY` to
/// check who is serving the pipe, and the default DACLs do not admit
/// AppContainers.
pub fn allow_app_container_peer_queries() -> bool {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const TOKEN_QUERY: u32 = 0x0008;
    const READ_CONTROL: u32 = 0x0002_0000;
    const WRITE_DAC: u32 = 0x0004_0000;

    // SAFETY: GetCurrentProcess returns a pseudo-handle with full access that
    // does not need closing.
    let process = unsafe { GetCurrentProcess() };
    let process_granted = grant_app_containers(
        process,
        SE_KERNEL_OBJECT,
        PROCESS_QUERY_LIMITED_INFORMATION,
        NO_INHERITANCE,
    );
    let mut token = std::ptr::null_mut();
    // SAFETY: `process` is the current-process pseudo-handle and `token` is a
    // valid out pointer; a returned token is closed below.
    if unsafe { OpenProcessToken(process, READ_CONTROL | WRITE_DAC, &mut token) } == 0
        || token.is_null()
    {
        return false;
    }
    let token_granted = grant_app_containers(token, SE_KERNEL_OBJECT, TOKEN_QUERY, NO_INHERITANCE);
    // SAFETY: `token` was returned by OpenProcessToken above.
    unsafe {
        CloseHandle(token);
    }
    process_granted && token_granted
}

/// Whether the current process runs inside an AppContainer (a packaged or
/// sandboxed app).
#[must_use]
pub fn current_process_is_app_container() -> bool {
    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_IS_APP_CONTAINER: u32 = 29;

    let mut token = std::ptr::null_mut();
    // SAFETY: GetCurrentProcess returns a pseudo-handle and `token` is a valid
    // out pointer; a returned token is closed below.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0
        || token.is_null()
    {
        return false;
    }
    let mut value = 0_u32;
    let mut returned = 0_u32;
    // SAFETY: `value` provides four writable bytes for the DWORD result and
    // `returned` is a valid out pointer.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TOKEN_IS_APP_CONTAINER,
            (&mut value as *mut u32).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
            &mut returned,
        )
    };
    // SAFETY: `token` was returned by OpenProcessToken above.
    unsafe {
        CloseHandle(token);
    }
    ok != 0 && value != 0
}

pub(super) fn pipe_security_state(
    service_account: bool,
    session_id: u32,
    user_sid: &str,
    allow_app_containers: bool,
) -> Option<PipeSecurityState> {
    let descriptor =
        pipe_security_descriptor(service_account, session_id, user_sid, allow_app_containers)?;
    Some(PipeSecurityState {
        descriptor,
        attributes: SecurityAttributes {
            n_length: std::mem::size_of::<SecurityAttributes>() as u32,
            security_descriptor: descriptor,
            inherit_handle: 0,
        },
    })
}
