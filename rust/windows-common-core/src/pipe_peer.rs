#![forbid(unsafe_code)]

//! Checks which process is at the other end of a pipe.

use super::*;

#[allow(clippy::too_many_arguments)]
fn process_image_path_native(process_id: u32) -> Option<String> {
    process_image_path_as(process_id, 1)
}

fn note(step: String) {
    use std::io::Write;
    let error = std::io::Error::last_os_error();
    let Some(path) = std::env::var_os("FCITX5_TSF_TRACE_PATH") else {
        return;
    };
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
    {
        let _ = writeln!(file, "peer {step}: {error}");
    }
}

pub(super) fn verify_pipe_server_peer(
    pipe: *mut c_void,
    current_service_account: bool,
    current_session_id: u32,
    current_secure_desktop: bool,
    current_user_sid: &str,
    policy_mode: u32,
    expected_executable_path: &[u16],
    development_exception_enabled: bool,
) -> bool {
    const POLICY_EXACT_EXECUTABLE: u32 = 0;
    const POLICY_DEVELOPMENT_SAME_USER_SESSION: u32 = 1;

    if !may_launch_user_engine(
        current_service_account,
        current_session_id,
        current_secure_desktop,
        current_user_sid,
    ) {
        note(format!("stop 1"));
        return false;
    }
    let Some(server_process_id) = pipe_server_process_id(pipe) else {
        note(format!("stop 2"));
        return false;
    };
    let query = process_identity_with_executable_file(
        server_process_id,
        std::ptr::null_mut(),
        0,
        std::ptr::null_mut(),
        0,
        std::ptr::null_mut(),
        0,
    );
    if query.status == 0 || query.user_sid_len == 0 || query.executable_path_len == 0 {
        note(format!("stop 3"));
        return false;
    }
    let mut server_user_sid = vec![0_u16; query.user_sid_len];
    let mut server_executable_path = vec![0_u16; query.executable_path_len];
    let mut server_final_path = vec![0_u16; query.executable_final_path_len];
    let native = process_image_path_native(server_process_id);
    note(format!(
        "native {native:?} opens {:?}",
        native.as_ref().map(|p| {
            let wide: Vec<u16> = p.encode_utf16().collect();
            executable_file_identity_owned(&wide).map(|(i, f)| {
                (
                    i.file_index_low,
                    i.contains_reparse_point,
                    String::from_utf16_lossy(&f),
                )
            })
        })
    ));
    note(format!(
        "query {} {} {} {} {}",
        query.status,
        query.executable_path_len,
        query.executable_file_status,
        query.executable_final_path_len,
        query.user_sid_len
    ));
    let filled = process_identity_with_executable_file(
        server_process_id,
        server_user_sid.as_mut_ptr(),
        server_user_sid.len(),
        server_executable_path.as_mut_ptr(),
        server_executable_path.len(),
        if server_final_path.is_empty() {
            std::ptr::null_mut()
        } else {
            server_final_path.as_mut_ptr()
        },
        server_final_path.len(),
    );
    if filled.status == 0
        || filled.user_sid_len != server_user_sid.len()
        || filled.executable_path_len != server_executable_path.len()
    {
        note(format!("stop 4"));
        return false;
    }
    let Ok(server_user_sid) = String::from_utf16(&server_user_sid) else {
        note(format!("stop 5"));
        return false;
    };
    if !same_principal_and_session(
        filled.session_id,
        filled.service_account != 0,
        &server_user_sid,
        current_session_id,
        current_user_sid,
    ) {
        note(format!("stop 6"));
        return false;
    }
    if policy_mode == POLICY_DEVELOPMENT_SAME_USER_SESSION {
        return peer_development_policy_allowed(development_exception_enabled);
    }
    if policy_mode != POLICY_EXACT_EXECUTABLE
        || expected_executable_path.is_empty()
        || filled.executable_file_status == 0
        || filled.executable_final_path_len == 0
        || filled.executable_final_path_len > server_final_path.len()
    {
        note(format!("stop 7"));
        return false;
    }
    server_final_path.truncate(filled.executable_final_path_len);
    let Ok(server_final_path) = String::from_utf16(&server_final_path) else {
        note(format!("stop 8"));
        return false;
    };
    let Some((expected, expected_final_path)) =
        executable_file_identity_owned(expected_executable_path)
    else {
        note(format!("stop 9"));
        return false;
    };
    let Ok(expected_final_path) = String::from_utf16(&expected_final_path) else {
        note(format!("stop 10"));
        return false;
    };
    note(format!("server {} {} {} links {} reparse {} {server_final_path} from {} | expected {} {} {} links {} reparse {} {expected_final_path} from {}",
        filled.executable_file_volume_serial_number, filled.executable_file_index_high, filled.executable_file_index_low,
        filled.executable_file_number_of_links, filled.executable_file_contains_reparse_point,
        String::from_utf16_lossy(&server_executable_path),
        expected.volume_serial_number, expected.file_index_high, expected.file_index_low, expected.number_of_links, expected.contains_reparse_point,
        String::from_utf16_lossy(expected_executable_path)));
    executable_files_match(
        filled.executable_file_volume_serial_number,
        filled.executable_file_index_high,
        filled.executable_file_index_low,
        filled.executable_file_number_of_links,
        filled.executable_file_contains_reparse_point != 0,
        &server_final_path,
        expected.volume_serial_number,
        expected.file_index_high,
        expected.file_index_low,
        expected.number_of_links,
        expected.contains_reparse_point != 0,
        &expected_final_path,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn verified_pipe_client_peer(
    pipe: *mut c_void,
    current_service_account: bool,
    current_session_id: u32,
    current_secure_desktop: bool,
    current_user_sid: &str,
    user_sid_output: *mut u16,
    user_sid_capacity: usize,
    executable_path_output: *mut u16,
    executable_path_capacity: usize,
    executable_final_path_output: *mut u16,
    executable_final_path_capacity: usize,
) -> Fcitx5WindowsCommonVerifiedPipeClient {
    if !may_launch_user_engine(
        current_service_account,
        current_session_id,
        current_secure_desktop,
        current_user_sid,
    ) {
        return Fcitx5WindowsCommonVerifiedPipeClient::default();
    }
    let Some(client_process_id) = pipe_client_process_id(pipe) else {
        return Fcitx5WindowsCommonVerifiedPipeClient::default();
    };
    let query = process_identity_with_executable_file(
        client_process_id,
        std::ptr::null_mut(),
        0,
        std::ptr::null_mut(),
        0,
        std::ptr::null_mut(),
        0,
    );
    if query.status == 0 || query.user_sid_len == 0 || query.executable_path_len == 0 {
        return Fcitx5WindowsCommonVerifiedPipeClient::default();
    }
    let mut client_user_sid = vec![0_u16; query.user_sid_len];
    let mut client_executable_path = vec![0_u16; query.executable_path_len];
    let mut client_final_path = vec![0_u16; query.executable_final_path_len];
    let filled = process_identity_with_executable_file(
        client_process_id,
        client_user_sid.as_mut_ptr(),
        client_user_sid.len(),
        client_executable_path.as_mut_ptr(),
        client_executable_path.len(),
        if client_final_path.is_empty() {
            std::ptr::null_mut()
        } else {
            client_final_path.as_mut_ptr()
        },
        client_final_path.len(),
    );
    if filled.status == 0
        || filled.user_sid_len != client_user_sid.len()
        || filled.executable_path_len != client_executable_path.len()
    {
        return Fcitx5WindowsCommonVerifiedPipeClient::default();
    }
    let Ok(client_user_sid_string) = String::from_utf16(&client_user_sid) else {
        return Fcitx5WindowsCommonVerifiedPipeClient::default();
    };
    if !same_principal_and_session(
        filled.session_id,
        filled.service_account != 0,
        &client_user_sid_string,
        current_session_id,
        current_user_sid,
    ) {
        return Fcitx5WindowsCommonVerifiedPipeClient::default();
    }
    if filled.executable_file_status != 0 {
        if filled.executable_final_path_len == 0
            || filled.executable_final_path_len > client_final_path.len()
        {
            return Fcitx5WindowsCommonVerifiedPipeClient::default();
        }
        client_final_path.truncate(filled.executable_final_path_len);
    } else {
        client_final_path.clear();
    }
    write_wide_units(&client_user_sid, user_sid_output, user_sid_capacity);
    write_wide_units(
        &client_executable_path,
        executable_path_output,
        executable_path_capacity,
    );
    write_wide_units(
        &client_final_path,
        executable_final_path_output,
        executable_final_path_capacity,
    );
    Fcitx5WindowsCommonVerifiedPipeClient {
        status: 1,
        service_account: filled.service_account,
        executable_file_status: filled.executable_file_status,
        executable_file_contains_reparse_point: filled.executable_file_contains_reparse_point,
        process_id: client_process_id,
        session_id: filled.session_id,
        executable_file_volume_serial_number: filled.executable_file_volume_serial_number,
        executable_file_index_high: filled.executable_file_index_high,
        executable_file_index_low: filled.executable_file_index_low,
        executable_file_number_of_links: filled.executable_file_number_of_links,
        user_sid_len: client_user_sid.len(),
        executable_path_len: client_executable_path.len(),
        executable_final_path_len: client_final_path.len(),
    }
}

/// A named-pipe client whose server was verified as the exact expected
/// executable running under the current principal and session.
///
/// The pipe handle is owned privately and is closed when this value is
/// dropped.
#[must_use = "dropping the verified client closes its pipe handle"]
pub struct VerifiedPipeClient {
    pub(super) pipe: *mut c_void,
}

impl VerifiedPipeClient {
    /// Connects to `pipe_name` and accepts it only when its server is exactly
    /// `expected_server` and passes the current peer-identity policy.
    ///
    /// Returns `None` if opening or verifying the pipe cannot complete within
    /// `timeout`.
    pub fn connect_exact(
        pipe_name: &OsStr,
        expected_server: &Path,
        timeout: Duration,
    ) -> Option<Self> {
        let timeout_milliseconds =
            u32::try_from(timeout.as_millis().min(u128::from(MAX_DWORD_MINUS_ONE))).ok()?;
        if timeout_milliseconds == 0 {
            return None;
        }
        let deadline = deadline_after_milliseconds(timeout_milliseconds);
        let pipe_name = pipe_name.encode_wide().collect::<Vec<_>>();
        let expected_server = expected_server
            .as_os_str()
            .encode_wide()
            .collect::<Vec<_>>();
        if pipe_name.is_empty() || expected_server.is_empty() {
            return None;
        }

        let identity = current_identity_with_executable_file(
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
        );
        if identity.status == 0 || identity.user_sid_len == 0 {
            return None;
        }
        let mut user_sid = vec![0_u16; identity.user_sid_len];
        let identity = current_identity_with_executable_file(
            user_sid.as_mut_ptr(),
            user_sid.len(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
        );
        if identity.status == 0 || identity.user_sid_len != user_sid.len() {
            return None;
        }
        let Ok(user_sid) = String::from_utf16(&user_sid) else {
            return None;
        };

        let pipe = open_pipe_client(&pipe_name, deadline, true);
        if pipe.is_null() || pipe == invalid_handle_value() {
            return None;
        }
        if !verify_pipe_server_peer(
            pipe,
            identity.service_account != 0,
            identity.session_id,
            identity.secure_desktop != 0,
            &user_sid,
            0,
            &expected_server,
            false,
        ) {
            close_pipe_client(pipe);
            return None;
        }
        Some(Self { pipe })
    }

    /// Writes the complete `frame` before `timeout` expires.
    ///
    /// Returns `false` if the pipe disconnects, makes no progress, or the
    /// complete frame cannot be written before the deadline.
    pub fn write_all(&mut self, frame: &[u8], timeout: Duration) -> bool {
        if frame.is_empty() {
            return true;
        }
        let Ok(timeout_milliseconds) =
            u32::try_from(timeout.as_millis().min(u128::from(MAX_DWORD_MINUS_ONE)))
        else {
            return false;
        };
        if timeout_milliseconds == 0 {
            return false;
        }
        pipe_transfer(
            self.pipe,
            true,
            frame.as_ptr().cast_mut(),
            frame.len(),
            deadline_after_milliseconds(timeout_milliseconds),
        )
    }

    /// Exchanges one complete request frame for one complete response frame
    /// before `timeout` expires.
    ///
    /// Returns the response length only when it fits in `response` and the
    /// underlying pipe transfer completes successfully.
    #[must_use]
    pub fn transact(
        &mut self,
        request: &[u8],
        response: &mut [u8],
        timeout: Duration,
    ) -> Option<usize> {
        let timeout_milliseconds =
            u32::try_from(timeout.as_millis().min(u128::from(MAX_DWORD_MINUS_ONE))).ok()?;
        if timeout_milliseconds == 0 || request.is_empty() || response.is_empty() {
            return None;
        }
        let result = pipe_transact(
            self.pipe,
            request,
            response.as_mut_ptr(),
            response.len(),
            deadline_after_milliseconds(timeout_milliseconds),
        );
        (result.status != 0 && result.response_len <= response.len()).then_some(result.response_len)
    }
}

/// Returns a non-zero request id for a launcher-originated IPC request.
#[must_use]
pub fn next_launcher_request_id() -> u64 {
    NEXT_LAUNCHER_REQUEST_ID.fetch_add(1, Ordering::Relaxed)
}

impl Drop for VerifiedPipeClient {
    fn drop(&mut self) {
        close_pipe_client(self.pipe);
    }
}
