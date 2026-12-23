#![deny(unsafe_op_in_unsafe_fn)]

//! Named pipes: transfers, peers and responses.

use super::*;

#[test]
fn verified_pipe_client_connects_to_exact_current_executable_and_writes_full_frame() {
    let expected = env::current_exe().expect("current test executable");
    let frame = (0_u8..=255).cycle().take(4096).collect::<Vec<_>>();
    let expected_frame = frame.clone();
    let (pipe_name, events, server) = spawn_local_pipe_server(move |pipe, events| {
        let _ = events.send(PipeServerEvent::Connected);
        let event = read_partial_frame(pipe, expected_frame.len())
            .map(PipeServerEvent::Received)
            .unwrap_or(PipeServerEvent::Failed);
        let _ = events.send(event);
    });

    let mut client = VerifiedPipeClient::connect_exact(
        pipe_name.as_os_str(),
        &expected,
        Duration::from_millis(500),
    )
    .expect("verified client");
    assert!(matches!(
        next_pipe_server_event(&events),
        PipeServerEvent::Connected
    ));
    assert!(client.write_all(&frame, Duration::from_secs(1)));
    assert!(matches!(
        next_pipe_server_event(&events),
        PipeServerEvent::Received(received) if received == frame
    ));
    drop(client);
    server.join().expect("server thread");
}

#[test]
fn verified_pipe_client_rejects_wrong_server_executable() {
    let wrong_executable = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot"))
        .join("System32")
        .join("cmd.exe");
    assert!(wrong_executable.is_file(), "wrong executable fixture");
    let (pipe_name, events, server) = spawn_local_pipe_server(|pipe, events| {
        let _ = events.send(PipeServerEvent::Connected);
        let event = if peer_disconnected(pipe) {
            PipeServerEvent::Disconnected
        } else {
            PipeServerEvent::Failed
        };
        let _ = events.send(event);
    });

    assert!(VerifiedPipeClient::connect_exact(
        pipe_name.as_os_str(),
        &wrong_executable,
        Duration::from_millis(500),
    )
    .is_none());
    assert!(matches!(
        next_pipe_server_event(&events),
        PipeServerEvent::Connected
    ));
    assert!(matches!(
        next_pipe_server_event(&events),
        PipeServerEvent::Disconnected
    ));
    server.join().expect("server thread");
}

#[test]
fn verified_pipe_client_write_fails_after_server_disconnects() {
    let expected = env::current_exe().expect("current test executable");
    let (release_sender, release_receiver) = mpsc::sync_channel(1);
    let (pipe_name, events, server) = spawn_local_pipe_server(move |pipe, events| {
        let _ = events.send(PipeServerEvent::Connected);
        let _ = release_receiver.recv_timeout(Duration::from_secs(2));
        // SAFETY: `pipe` is the live fixture server handle. Disconnecting
        // it makes the peer's next write fail deterministically.
        unsafe {
            DisconnectNamedPipe(pipe);
        }
        let _ = events.send(PipeServerEvent::Disconnected);
    });
    let mut client = VerifiedPipeClient::connect_exact(
        pipe_name.as_os_str(),
        &expected,
        Duration::from_millis(500),
    )
    .expect("verified client");
    assert!(matches!(
        next_pipe_server_event(&events),
        PipeServerEvent::Connected
    ));
    release_sender.send(()).expect("release server disconnect");
    assert!(matches!(
        next_pipe_server_event(&events),
        PipeServerEvent::Disconnected
    ));
    assert!(!client.write_all(&[1], Duration::from_millis(100)));
    drop(client);
    server.join().expect("server thread");
}

#[test]
fn verified_pipe_client_busy_wait_is_bounded() {
    let expected = env::current_exe().expect("current test executable");
    let (release_sender, release_receiver) = mpsc::sync_channel(1);
    let (pipe_name, events, server) = spawn_local_pipe_server(move |_pipe, events| {
        let _ = events.send(PipeServerEvent::Connected);
        let _ = release_receiver.recv_timeout(Duration::from_secs(2));
    });
    let client = VerifiedPipeClient::connect_exact(
        pipe_name.as_os_str(),
        &expected,
        Duration::from_millis(500),
    )
    .expect("first verified client");
    assert!(matches!(
        next_pipe_server_event(&events),
        PipeServerEvent::Connected
    ));

    let started = Instant::now();
    assert!(VerifiedPipeClient::connect_exact(
        pipe_name.as_os_str(),
        &expected,
        Duration::from_millis(50),
    )
    .is_none());
    assert!(started.elapsed() < Duration::from_secs(1));
    drop(client);
    release_sender.send(()).expect("release server");
    server.join().expect("server thread");
}

#[test]
fn verified_pipe_client_drop_disconnects_the_server_once() {
    let expected = env::current_exe().expect("current test executable");
    let (pipe_name, events, server) = spawn_local_pipe_server(|pipe, events| {
        let _ = events.send(PipeServerEvent::Connected);
        let event = if peer_disconnected(pipe) {
            PipeServerEvent::Disconnected
        } else {
            PipeServerEvent::Failed
        };
        let _ = events.send(event);
    });
    let client = VerifiedPipeClient::connect_exact(
        pipe_name.as_os_str(),
        &expected,
        Duration::from_millis(500),
    )
    .expect("verified client");
    assert!(matches!(
        next_pipe_server_event(&events),
        PipeServerEvent::Connected
    ));
    drop(client);
    assert!(matches!(
        next_pipe_server_event(&events),
        PipeServerEvent::Disconnected
    ));
    server.join().expect("server thread");
}

#[test]
fn pipe_server_peer_policy_rejects_invalid_pipe_like_cpp_contract() {
    assert!(pipe_server_process_id(std::ptr::null_mut()).is_none());
    assert!(pipe_server_process_id(invalid_handle_value()).is_none());
    assert!(!verify_pipe_server_peer(
        std::ptr::null_mut(),
        false,
        7,
        false,
        "S-1-5-21-test",
        0,
        &[],
        false
    ));
}

#[test]
fn pipe_transfer_rejects_invalid_pipe_like_cpp_contract() {
    assert!(!pipe_transfer(
        std::ptr::null_mut(),
        true,
        std::ptr::null_mut(),
        1,
        // SAFETY: GetTickCount64 has no pointer, ownership, or lifetime
        // preconditions and only reads the monotonic system tick count.
        unsafe { GetTickCount64() } + 100
    ));
    let mut byte = 0_u8;
    assert!(!pipe_transfer(
        invalid_handle_value(),
        false,
        &mut byte,
        1,
        // SAFETY: GetTickCount64 has no pointer, ownership, or lifetime
        // preconditions and only reads the monotonic system tick count.
        unsafe { GetTickCount64() } + 100
    ));
}

#[test]
fn pipe_transfer_with_stop_rejects_invalid_pipe_like_cpp_contract() {
    // SAFETY: Monotonic Windows tick query with no preconditions.
    let deadline = unsafe { GetTickCount64() } + 100;
    assert!(!pipe_transfer_with_stop(
        std::ptr::null_mut(),
        true,
        std::ptr::null_mut(),
        1,
        deadline,
        std::ptr::null_mut(),
    ));
    let mut byte = 0_u8;
    assert!(!pipe_transfer_with_stop(
        invalid_handle_value(),
        false,
        &mut byte,
        1,
        deadline,
        std::ptr::null_mut(),
    ));
    // SAFETY: The invalid pipe/null-buffer inputs are deliberately passed
    // to verify the C ABI's fail-closed validation path.
    assert_eq!(
        // SAFETY: This ABI explicitly accepts null/invalid inputs to return
        // failure without dereferencing them; the test exercises that path.
        unsafe {
            fcitx5_windows_common_pipe_transfer_with_stop(
                std::ptr::null_mut(),
                1,
                std::ptr::null_mut(),
                1,
                deadline,
                std::ptr::null_mut(),
            )
        },
        0
    );
}

#[test]
fn pipe_connect_client_rejects_invalid_pipe_like_cpp_contract() {
    // SAFETY: Monotonic Windows tick query with no preconditions.
    let deadline = unsafe { GetTickCount64() } + 100;
    assert!(!pipe_connect_client(
        std::ptr::null_mut(),
        deadline,
        std::ptr::null_mut(),
    ));
    assert!(!pipe_connect_client(
        invalid_handle_value(),
        deadline,
        std::ptr::null_mut(),
    ));
    // SAFETY: The invalid pipe is deliberately passed to verify the C ABI's
    // fail-closed validation path.
    assert_eq!(
        // SAFETY: This ABI explicitly accepts an invalid pipe to return
        // failure; the test exercises that validation path.
        unsafe {
            fcitx5_windows_common_pipe_connect_client(
                std::ptr::null_mut(),
                deadline,
                std::ptr::null_mut(),
            )
        },
        0
    );
}

#[test]
fn pipe_transact_rejects_invalid_pipe_like_cpp_contract() {
    let request = [0_u8; IPC_HEADER_SIZE];
    let mut response = [0_u8; IPC_HEADER_SIZE];
    assert_eq!(
        pipe_transact(
            std::ptr::null_mut(),
            &request,
            response.as_mut_ptr(),
            response.len(),
            // SAFETY: GetTickCount64 has no pointer, ownership, or lifetime
            // preconditions and only reads the monotonic system tick count.
            unsafe { GetTickCount64() } + 100
        )
        .status,
        0
    );
    assert_eq!(
        ipc_response_header_body_size(&[0_u8; IPC_HEADER_SIZE]),
        None
    );
}

/// Every response the engine sends must pass the client's header check, or
/// the feature behind it never reaches the user.
#[test]
fn every_engine_response_type_passes_the_header_check() {
    let header = |message_type: u16| {
        let mut header = [0_u8; IPC_HEADER_SIZE];
        header[0..4].copy_from_slice(&IPC_MAGIC.to_le_bytes());
        header[4..6].copy_from_slice(&IPC_VERSION.to_le_bytes());
        header[6..8].copy_from_slice(&message_type.to_le_bytes());
        header[8..12].copy_from_slice(&4_u32.to_le_bytes());
        header[12..20].copy_from_slice(&7_u64.to_le_bytes());
        header[20..28].copy_from_slice(&6_u64.to_le_bytes());
        header
    };
    for response in [2_u16, 4, 6, 8, 11, 14, 16] {
        assert_eq!(
            ipc_response_header_body_size(&header(response)),
            Some(4),
            "response type {response}"
        );
    }
    for request in [1_u16, 3, 5, 12, 13, 15] {
        assert_eq!(
            ipc_response_header_body_size(&header(request)),
            None,
            "request type {request}"
        );
    }
}

#[test]
fn pipe_transact_with_error_preserves_launcher_failure_contract() {
    let mut response = [0_u8; IPC_HEADER_SIZE];
    let invalid_request = pipe_transact_with_error(
        std::ptr::null_mut(),
        &[],
        response.as_mut_ptr(),
        response.len(),
        deadline_after_milliseconds(100),
    );
    assert_eq!(invalid_request.status, 0);
    assert_eq!(invalid_request.failure_error, ERROR_INVALID_DATA);

    let request = [0_u8; IPC_HEADER_SIZE];
    let invalid_pipe = pipe_transact_with_error(
        std::ptr::null_mut(),
        &request,
        response.as_mut_ptr(),
        response.len(),
        deadline_after_milliseconds(100),
    );
    assert_eq!(invalid_pipe.status, 0);
    assert_eq!(invalid_pipe.failure_error, ERROR_TIMEOUT);
}

#[test]
fn deadline_and_current_process_id_match_cpp_contract() {
    assert_ne!(deadline_after_milliseconds(1), 0);
    assert_ne!(tick_milliseconds(), 0);
    assert!(deadline_has_time(deadline_after_milliseconds(100)));
    assert!(!deadline_has_time(0));
    // SAFETY: GetCurrentProcessId has no pointer, ownership, or lifetime
    // preconditions and only reads the current process identity.
    assert_ne!(unsafe { GetCurrentProcessId() }, 0);
    // SAFETY: GetCurrentProcessId has no pointer, ownership, or lifetime
    // preconditions and only reads the current process identity.
    assert_eq!(std::process::id(), unsafe { GetCurrentProcessId() });
}

#[test]
fn open_pipe_client_rejects_empty_name_like_cpp_contract() {
    assert_eq!(
        open_pipe_client(
            &[],
            // SAFETY: GetTickCount64 has no pointer, ownership, or lifetime
            // preconditions and only reads the monotonic system tick count.
            unsafe { GetTickCount64() } + 100,
            true,
        ),
        invalid_handle_value()
    );
    assert_eq!(
        open_pipe_client(
            &[b'x' as u16],
            // SAFETY: GetTickCount64 has no pointer, ownership, or lifetime
            // preconditions and only reads the monotonic system tick count.
            unsafe { GetTickCount64() },
            true,
        ),
        invalid_handle_value()
    );
}

#[test]
fn wait_for_any_reports_the_first_signaled_handle() {
    let first = LocalEvent::new().expect("first event");
    let second = LocalEvent::new().expect("second event");
    let handles = [first.as_handle(), second.as_handle()];
    assert_eq!(wait_for_any(&handles, Some(Duration::ZERO)), None);
    second.signal().expect("signal second");
    assert_eq!(wait_for_any(&handles, Some(Duration::ZERO)), Some(1));
    first.signal().expect("signal first");
    assert_eq!(wait_for_any(&handles, None), Some(0));
    assert_eq!(wait_for_any(&[], None), None);
}

#[test]
fn pipe_client_reports_a_closed_server_end() {
    assert!(!pipe_client_is_connected(std::ptr::null_mut()));
    assert!(!pipe_client_is_connected(invalid_handle_value()));
    let identity = CurrentUserRuntimeIdentity::current().expect("identity");
    let security = identity.security_attributes().expect("security");
    let name = format!(
        r"\\.\pipe\Fcitx5WindowsNext.ClientConnected.{}",
        std::process::id()
    );
    let server = NamedPipeServer::create(OsStr::new(&name), &security, 4096).expect("server");
    let wide = name.encode_utf16().collect::<Vec<_>>();
    let client = open_pipe_client(&wide, deadline_after(1000), true);
    assert_ne!(client, invalid_handle_value());
    assert!(pipe_client_is_connected(client));
    drop(server);
    assert!(!pipe_client_is_connected(client));
    close_pipe_client(client);
}

#[test]
fn close_pipe_client_ignores_invalid_handle_like_cpp_contract() {
    close_pipe_client(std::ptr::null_mut());
    close_pipe_client(invalid_handle_value());
}

#[test]
fn hello_response_scalar_application_matches_cpp_contract() {
    let accepted = apply_hello_response_scalars(11, 99, 7, 0, 11, 7);
    assert_eq!(accepted.status, 1);
    assert_eq!(accepted.handshake_complete, 1);
    assert_eq!(accepted.engine_epoch, 99);

    let rejected = apply_hello_response_scalars(12, 99, 7, 0, 11, 7);
    assert_eq!(rejected.status, 0);
    assert_eq!(rejected.handshake_complete, 0);
    assert_eq!(rejected.engine_epoch, 0);
}

#[test]
fn launcher_request_id_and_status_policy_match_cpp_contract() {
    let first = next_launcher_request_id();
    let second = next_launcher_request_id();
    assert_eq!(second, first + 1);
    let pipe_first = next_pipe_client_request_id();
    let pipe_second = next_pipe_client_request_id();
    assert_ne!(pipe_first, 0);
    assert_eq!(pipe_second, pipe_first + 1);
    assert!(ipc_status_ok(0));
    assert!(!ipc_status_ok(1));
}

#[test]
fn launcher_response_scalar_application_matches_cpp_contract() {
    let input = Fcitx5WindowsCommonLauncherResponseScalarInput {
        request_id: 0,
        response_to: 14,
        engine_epoch: 0,
        session_id: 7,
        context_id: 0,
        composition_id: 0,
        revision: 0,
        status: 0,
        launcher_state: 2,
        engine_state: 3,
        start_disposition: 4,
        safe_mode: 1,
        retry_after_milliseconds: 1500,
        expected_request_id: 14,
        expected_session_id: 7,
    };
    let accepted = apply_launcher_response_scalars(input);
    assert_eq!(accepted.status, 1);
    assert_eq!(accepted.response_status, 0);
    assert_eq!(accepted.launcher_state, 2);
    assert_eq!(accepted.engine_state, 3);
    assert_eq!(accepted.start_disposition, 4);
    assert_eq!(accepted.safe_mode, 1);
    assert_eq!(accepted.response_to, 14);
    assert_eq!(accepted.session_id, 7);
    assert_eq!(accepted.retry_after_milliseconds, 1500);

    let rejected =
        apply_launcher_response_scalars(Fcitx5WindowsCommonLauncherResponseScalarInput {
            session_id: 8,
            ..input
        });
    assert_eq!(rejected.status, 0);
    assert_eq!(rejected.launcher_state, 0);
}

#[test]
fn key_response_scalar_application_matches_cpp_contract() {
    let input = Fcitx5WindowsCommonKeyResponseScalarInput {
        response_to: 11,
        engine_epoch: 99,
        session_id: 7,
        context_id: 42,
        composition_id: 123,
        revision: 5,
        status: 0,
        expected_request_id: 11,
        expected_engine_epoch: 99,
        expected_session_id: 7,
        expected_context_id: 42,
        previous_revision: 4,
        handled: 1,
        selected_candidate: 2,
        candidate_page: 3,
        candidate_total: 9,
        candidate_visibility: 1,
        delete_surrounding_text: 1,
        delete_surrounding_offset: -1,
        delete_surrounding_size: 2,
        forward_key: 1,
        forward_key_sym: 0xff0d,
        forward_key_states: 4,
        forward_key_code: 28,
        forward_key_release: 1,
        caret_valid: 1,
        caret_left: 10,
        caret_top: 20,
        caret_right: 30,
        caret_bottom: 40,
        caret_dpi: 144,
    };
    let applied = apply_key_response_scalars(input);
    assert_eq!(applied.status, 1);
    assert_eq!(applied.handled, 1);
    assert_eq!(applied.engine_epoch, 99);
    assert_eq!(applied.context_composition_id, 123);
    assert_eq!(applied.context_revision, 5);
    assert_eq!(applied.result_composition_id, 123);
    assert_eq!(applied.result_revision, 5);
    assert_eq!(applied.selected_candidate, 2);
    assert_eq!(applied.candidate_page, 3);
    assert_eq!(applied.candidate_total, 9);
    assert_eq!(applied.candidate_visibility, 1);
    assert_eq!(applied.delete_surrounding_text, 1);
    assert_eq!(applied.delete_surrounding_offset, -1);
    assert_eq!(applied.delete_surrounding_size, 2);
    assert_eq!(applied.forward_key, 1);
    assert_eq!(applied.forward_key_sym, 0xff0d);
    assert_eq!(applied.forward_key_states, 4);
    assert_eq!(applied.forward_key_code, 28);
    assert_eq!(applied.forward_key_release, 1);
    assert_eq!(applied.caret_valid, 1);
    assert_eq!(applied.caret_left, 10);
    assert_eq!(applied.caret_top, 20);
    assert_eq!(applied.caret_right, 30);
    assert_eq!(applied.caret_bottom, 40);
    assert_eq!(applied.caret_dpi, 144);

    let stale = Fcitx5WindowsCommonKeyResponseScalarInput {
        revision: 4,
        ..input
    };
    assert_eq!(apply_key_response_scalars(stale).status, 0);
}

#[test]
fn pipe_client_peer_policy_rejects_invalid_pipe_like_cpp_contract() {
    assert!(pipe_client_process_id(std::ptr::null_mut()).is_none());
    assert!(pipe_client_process_id(invalid_handle_value()).is_none());
    assert_eq!(
        verified_pipe_client_peer(
            std::ptr::null_mut(),
            false,
            7,
            false,
            "S-1-5-21-test",
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0
        )
        .status,
        0
    );
}
