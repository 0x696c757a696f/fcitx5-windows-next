#![deny(unsafe_op_in_unsafe_fn)]

use super::*;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering as TestOrdering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[link(name = "kernel32")]
unsafe extern "system" {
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
}

const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
const PIPE_WAIT: u32 = 0x0000_0000;
static NEXT_TEST_PIPE_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug)]
enum PipeServerEvent {
    Connected,
    Received(Vec<u8>),
    Disconnected,
    Failed,
}

fn next_test_pipe_name() -> OsString {
    let sequence = NEXT_TEST_PIPE_SEQUENCE.fetch_add(1, TestOrdering::Relaxed);
    let process_id = std::process::id();
    OsString::from(format!(
        r"\\.\pipe\fcitx5-windows-common-core-verified-client-{process_id}-{sequence}"
    ))
}

fn spawn_local_pipe_server<F>(body: F) -> (OsString, Receiver<PipeServerEvent>, JoinHandle<()>)
where
    F: FnOnce(*mut c_void, &Sender<PipeServerEvent>) + Send + 'static,
{
    let pipe_name = next_test_pipe_name();
    let mut wide_name: Vec<u16> = pipe_name.encode_wide().collect();
    wide_name.push(0);
    let (ready_sender, ready_receiver) = mpsc::sync_channel(1);
    let (event_sender, event_receiver) = mpsc::channel();
    let server = thread::spawn(move || {
        // SAFETY: `wide_name` is an owned null-terminated pipe name. The
        // server handle is closed on every path below.
        let pipe = unsafe {
            CreateNamedPipeW(
                wide_name.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                64,
                64,
                0,
                std::ptr::null_mut(),
            )
        };
        if pipe.is_null() || pipe == invalid_handle_value() {
            let _ = ready_sender.send(false);
            return;
        }
        let _ = ready_sender.send(true);
        // SAFETY: `pipe` is a synchronous server handle. A client connects
        // after the ready barrier is released.
        let connected = unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) } != 0
            || unsafe {
                // SAFETY: Reads the thread-local error from ConnectNamedPipe.
                GetLastError() == 535
            };
        if connected {
            body(pipe, &event_sender);
        } else {
            let _ = event_sender.send(PipeServerEvent::Failed);
        }
        // SAFETY: `pipe` is the live server handle created above. Disconnect
        // is best-effort before exactly one CloseHandle call.
        unsafe {
            DisconnectNamedPipe(pipe);
            CloseHandle(pipe);
        }
    });
    assert!(
        ready_receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("server fixture ready"),
        "server fixture created its pipe"
    );
    (pipe_name, event_receiver, server)
}

fn next_pipe_server_event(events: &Receiver<PipeServerEvent>) -> PipeServerEvent {
    events
        .recv_timeout(Duration::from_secs(2))
        .expect("server fixture event")
}

fn read_partial_frame(pipe: *mut c_void, len: usize) -> Option<Vec<u8>> {
    let mut received = Vec::with_capacity(len);
    while received.len() < len {
        let mut chunk = [0_u8; 3];
        let mut transferred = 0_u32;
        let count = (len - received.len()).min(chunk.len());
        // SAFETY: `pipe` is the live fixture server handle and `chunk`
        // provides `count` writable bytes for this synchronous read.
        let ok = unsafe {
            ReadFile(
                pipe,
                chunk.as_mut_ptr().cast::<c_void>(),
                count as u32,
                &mut transferred,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || transferred == 0 || transferred as usize > count {
            return None;
        }
        received.extend_from_slice(&chunk[..transferred as usize]);
    }
    Some(received)
}

fn peer_disconnected(pipe: *mut c_void) -> bool {
    let mut byte = 0_u8;
    let mut transferred = 0_u32;
    // SAFETY: `pipe` is the live fixture server handle and `byte` is
    // writable storage for this synchronous read.
    let ok = unsafe {
        ReadFile(
            pipe,
            (&mut byte as *mut u8).cast::<c_void>(),
            1,
            &mut transferred,
            std::ptr::null_mut(),
        )
    };
    ok == 0 || transferred == 0
}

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

fn wide_units(value: &str) -> Vec<u16> {
    value.encode_utf16().collect()
}

#[test]
fn version_and_release_channel_are_stable_static_strings() {
    assert!(!version().is_empty());
    assert_eq!(version().as_ptr(), fcitx5_windows_common_version());
    assert_eq!(version().len(), fcitx5_windows_common_version_len());
    assert!(!release_channel().is_empty());
    assert_eq!(
        release_channel().as_ptr(),
        fcitx5_windows_common_release_channel()
    );
    assert_eq!(
        release_channel().len(),
        fcitx5_windows_common_release_channel_len()
    );
}

#[test]
fn architecture_matches_target_pointer_width() {
    let expected = if cfg!(target_pointer_width = "64") {
        1
    } else {
        0
    };
    assert_eq!(fcitx5_windows_common_architecture(), expected);
}

#[test]
fn local_endpoint_and_object_names_match_cpp_contract() {
    let pipe =
        local_name(true, "S-1-5-21-test", 7, "00000042", "engine", "").expect("valid pipe name");
    assert_eq!(
        pipe,
        r"\\.\pipe\Fcitx5WindowsNext.stable.v2.S-1-5-21-test.Session.7.Generation.00000042.engine"
    );
    let namespaced = local_name(false, "S-1-5-21-test", 7, "00000042", "engine", "abc-1")
        .expect("valid object name");
    assert_eq!(
            namespaced,
            "Local\\Fcitx5WindowsNext.Stable.S-1-5-21-test.Session.7.Generation.00000042.Test.abc-1.engine"
        );
    assert!(local_name(true, "", 7, "00000042", "engine", "").is_none());
    assert!(local_name(true, "S", 0, "00000042", "engine", "").is_none());
    assert!(local_name(true, "S", 7, "../bad", "engine", "").is_none());
    assert!(local_name(true, "S", 7, "00000042", "Engine", "").is_none());
    assert!(local_name(true, "S", 7, "00000042", "engine", "../bad").is_none());
}

#[test]
fn local_test_namespace_matches_cpp_contract() {
    // SAFETY: This single-threaded test changes process environment only
    // before invoking code that reads this variable.
    unsafe {
        env::set_var("FCITX5_TEST_NAMESPACE", "contract-42");
    }
    assert_eq!(local_test_namespace().as_deref(), Some("contract-42"));
    // SAFETY: This single-threaded test changes process environment only
    // before invoking code that reads this variable.
    unsafe {
        env::set_var("FCITX5_TEST_NAMESPACE", "../bad");
    }
    assert_eq!(local_test_namespace(), None);
    // SAFETY: This test has finished reading the variable before removing it.
    unsafe {
        env::remove_var("FCITX5_TEST_NAMESPACE");
    }
}

#[test]
fn current_runtime_generation_abi_matches_cpp_contract() {
    let generation = current_runtime_generation();
    assert!(!generation.is_empty());
    assert!(valid_generation(&generation));
}

#[test]
fn process_image_path_query_matches_cpp_contract() {
    // SAFETY: GetCurrentProcessId has no pointer, ownership, or lifetime
    // preconditions and only reads the current process identity.
    let current_process_id = unsafe { GetCurrentProcessId() };
    let path = process_image_path(current_process_id).expect("current process image path");
    assert!(path.to_ascii_lowercase().ends_with(".exe"));
    assert!(process_image_path(0).is_none());
}

#[test]
fn process_session_id_query_matches_cpp_contract() {
    // SAFETY: GetCurrentProcessId has no pointer, ownership, or lifetime
    // preconditions and only reads the current process identity.
    let current_process_id = unsafe { GetCurrentProcessId() };
    let session = process_session_id(current_process_id);
    assert_eq!(session.status, 1);
    assert_eq!(process_session_id(0).status, 0);
}

#[test]
fn process_user_sid_query_matches_cpp_contract() {
    // SAFETY: GetCurrentProcessId has no pointer, ownership, or lifetime
    // preconditions and only reads the current process identity.
    let current_process_id = unsafe { GetCurrentProcessId() };
    let (sid, _service_account) =
        process_user_sid(current_process_id).expect("current process user sid");
    let sid = String::from_utf16(&sid).expect("sid is utf16");
    assert!(sid.starts_with("S-1-"));
    assert!(process_user_sid(0).is_none());
}

#[test]
fn process_identity_query_matches_cpp_contract() {
    // SAFETY: GetCurrentProcessId has no pointer, ownership, or lifetime
    // preconditions and only reads the current process identity.
    let current_process_id = unsafe { GetCurrentProcessId() };
    let query = process_identity(
        current_process_id,
        std::ptr::null_mut(),
        0,
        std::ptr::null_mut(),
        0,
    );
    assert_eq!(query.status, 1);
    assert!(query.user_sid_len > 0);
    assert!(query.executable_path_len > 0);
    let mut sid = vec![0_u16; query.user_sid_len];
    let mut path = vec![0_u16; query.executable_path_len];
    let filled = process_identity(
        current_process_id,
        sid.as_mut_ptr(),
        sid.len(),
        path.as_mut_ptr(),
        path.len(),
    );
    assert_eq!(filled.status, 1);
    assert_eq!(filled.user_sid_len, sid.len());
    assert_eq!(filled.executable_path_len, path.len());
    assert!(String::from_utf16(&sid).expect("sid").starts_with("S-1-"));
    assert!(String::from_utf16(&path)
        .expect("path")
        .to_ascii_lowercase()
        .ends_with(".exe"));
    assert_eq!(
        process_identity(0, std::ptr::null_mut(), 0, std::ptr::null_mut(), 0).status,
        0
    );
}

#[test]
fn current_identity_query_matches_cpp_contract() {
    let query = current_identity(std::ptr::null_mut(), 0, std::ptr::null_mut(), 0);
    assert_eq!(query.status, 1);
    // SAFETY: GetCurrentProcessId has no pointer, ownership, or lifetime
    // preconditions and only reads the current process identity.
    assert_eq!(query.process_id, unsafe { GetCurrentProcessId() });
    assert!(query.user_sid_len > 0);
    assert!(query.executable_path_len > 0);
    let mut sid = vec![0_u16; query.user_sid_len];
    let mut path = vec![0_u16; query.executable_path_len];
    let filled = current_identity(sid.as_mut_ptr(), sid.len(), path.as_mut_ptr(), path.len());
    assert_eq!(filled.status, 1);
    assert_eq!(filled.user_sid_len, sid.len());
    assert_eq!(filled.executable_path_len, path.len());
    assert!(String::from_utf16(&sid).expect("sid").starts_with("S-1-"));
    assert!(String::from_utf16(&path)
        .expect("path")
        .to_ascii_lowercase()
        .ends_with(".exe"));
}

#[test]
fn process_identity_with_executable_file_matches_cpp_contract() {
    // SAFETY: GetCurrentProcessId has no pointer, ownership, or lifetime
    // preconditions and only reads the current process identity.
    let current_process_id = unsafe { GetCurrentProcessId() };
    let query = process_identity_with_executable_file(
        current_process_id,
        std::ptr::null_mut(),
        0,
        std::ptr::null_mut(),
        0,
        std::ptr::null_mut(),
        0,
    );
    assert_eq!(query.status, 1);
    assert!(query.user_sid_len > 0);
    assert!(query.executable_path_len > 0);
    assert_eq!(query.executable_file_status, 1);
    assert!(query.executable_final_path_len > 0);
    let mut sid = vec![0_u16; query.user_sid_len];
    let mut path = vec![0_u16; query.executable_path_len];
    let mut final_path = vec![0_u16; query.executable_final_path_len];
    let filled = process_identity_with_executable_file(
        current_process_id,
        sid.as_mut_ptr(),
        sid.len(),
        path.as_mut_ptr(),
        path.len(),
        final_path.as_mut_ptr(),
        final_path.len(),
    );
    assert_eq!(filled.status, 1);
    assert_eq!(filled.user_sid_len, sid.len());
    assert_eq!(filled.executable_path_len, path.len());
    assert_eq!(filled.executable_file_status, 1);
    assert_eq!(filled.executable_final_path_len, final_path.len());
    assert!(String::from_utf16(&sid).expect("sid").starts_with("S-1-"));
    assert!(String::from_utf16(&path)
        .expect("path")
        .to_ascii_lowercase()
        .ends_with(".exe"));
    assert!(String::from_utf16(&final_path)
        .expect("final path")
        .to_ascii_lowercase()
        .ends_with(".exe"));
    assert_eq!(
        process_identity_with_executable_file(
            0,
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

#[test]
fn current_identity_with_executable_file_matches_cpp_contract() {
    let query = current_identity_with_executable_file(
        std::ptr::null_mut(),
        0,
        std::ptr::null_mut(),
        0,
        std::ptr::null_mut(),
        0,
    );
    assert_eq!(query.status, 1);
    // SAFETY: GetCurrentProcessId has no pointer, ownership, or lifetime
    // preconditions and only reads the current process identity.
    assert_eq!(query.process_id, unsafe { GetCurrentProcessId() });
    assert_eq!(query.executable_file_status, 1);
    assert!(query.user_sid_len > 0);
    assert!(query.executable_path_len > 0);
    assert!(query.executable_final_path_len > 0);
    let mut sid = vec![0_u16; query.user_sid_len];
    let mut path = vec![0_u16; query.executable_path_len];
    let mut final_path = vec![0_u16; query.executable_final_path_len];
    let filled = current_identity_with_executable_file(
        sid.as_mut_ptr(),
        sid.len(),
        path.as_mut_ptr(),
        path.len(),
        final_path.as_mut_ptr(),
        final_path.len(),
    );
    assert_eq!(filled.status, 1);
    assert_eq!(filled.user_sid_len, sid.len());
    assert_eq!(filled.executable_path_len, path.len());
    assert_eq!(filled.executable_file_status, 1);
    assert_eq!(filled.executable_final_path_len, final_path.len());
    assert!(String::from_utf16(&sid).expect("sid").starts_with("S-1-"));
    assert!(String::from_utf16(&path)
        .expect("path")
        .to_ascii_lowercase()
        .ends_with(".exe"));
    assert!(String::from_utf16(&final_path)
        .expect("final path")
        .to_ascii_lowercase()
        .ends_with(".exe"));
}

#[test]
fn secure_input_desktop_query_matches_cpp_contract() {
    let _ = secure_input_desktop();
}

#[test]
fn runtime_generation_and_install_roots_match_cpp_contract() {
    let root = env::temp_dir().join(format!(
        "fcitx5-windows-common-generation-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("tsf").join("x64")).expect("create tsf root");
    fs::create_dir_all(root.join("runtime").join("00000041").join("bin"))
        .expect("create runtime root");
    fs::write(root.join("portable.flag"), b"portable\n").expect("write portable flag");
    fs::write(
            root.join("current.json"),
            b"{\n  \"format_version\": 1,\n  \"current_generation\": \"00000042\",\n  \"previous_generation\": \"00000041\",\n  \"build_id\": \"build-42\"\n}\n",
        )
        .expect("write current generation");
    fs::write(
        root.join("tsf").join("x64").join("fcitx5-tsf.generation"),
        b"00000044\n",
    )
    .expect("write tsf generation");
    let tsf_module = root.join("tsf").join("x64").join("fcitx5-tsf.dll");
    let runtime_module = root
        .join("runtime")
        .join("00000041")
        .join("fcitx5-engine.exe");
    let runtime_bin_module = root
        .join("runtime")
        .join("00000041")
        .join("bin")
        .join("fcitx5-engine.exe");
    assert_eq!(
        current_runtime_generation_from_install_root(&root).as_deref(),
        Some("00000042")
    );
    assert_eq!(
        current_runtime_generation_for_module(&tsf_module).as_deref(),
        Some("00000044")
    );
    assert_eq!(
        current_runtime_generation_for_module(&runtime_module).as_deref(),
        Some("00000041")
    );
    assert_eq!(
        current_runtime_generation_for_module(&runtime_bin_module).as_deref(),
        Some("00000041")
    );
    assert_eq!(
        install_root_for_module(&runtime_bin_module).as_deref(),
        Some(root.as_path())
    );
    assert_eq!(
        portable_data_root_for_module(&runtime_bin_module).as_deref(),
        Some(root.join("data").as_path())
    );
    assert_eq!(
        default_data_root_for_module_with_local(&runtime_bin_module, Path::new("Fcitx5"), || Some(
            root.join("local")
        ))
        .as_deref(),
        Some(root.join("data").as_path())
    );
    fs::File::create(root.join("current.json"))
        .expect("truncate current")
        .write_all(b"{\"current_generation\":\"../bad\"}\n")
        .expect("write invalid current");
    assert_eq!(current_runtime_generation_from_install_root(&root), None);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn default_data_root_falls_back_to_local_app_data_contract() {
    let root = env::temp_dir().join(format!(
        "fcitx5-windows-common-local-data-root-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    let module = root
        .join("runtime")
        .join("00000041")
        .join("fcitx5-control.exe");
    assert_eq!(
        default_data_root_for_module_with_local(&module, Path::new("Fcitx5"), || {
            Some(root.join("local-app-data"))
        })
        .as_deref(),
        Some(root.join("local-app-data").join("Fcitx5").as_path())
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn release_data_directory_rejects_absolute_or_traversal_contract() {
    let empty = wide_units("");
    let absolute = wide_units(r"C:\Users\test\AppData");
    let traversal = wide_units(r"..\Fcitx5");
    let nested = wide_units(r"Fcitx5\stable");
    assert!(release_data_directory_from_raw(empty.as_ptr(), empty.len()).is_none());
    assert!(release_data_directory_from_raw(absolute.as_ptr(), absolute.len()).is_none());
    assert!(release_data_directory_from_raw(traversal.as_ptr(), traversal.len()).is_none());
    assert_eq!(
        release_data_directory_from_raw(nested.as_ptr(), nested.len()).as_deref(),
        Some(Path::new(r"Fcitx5\stable"))
    );
}

#[test]
fn user_engine_launch_policy_matches_cpp_contract() {
    assert!(may_launch_user_engine(false, 1, false, "S-1-5-21-test"));
    assert!(!may_launch_user_engine(true, 1, false, "S-1-5-21-test"));
    assert!(!may_launch_user_engine(false, 0, false, "S-1-5-21-test"));
    assert!(!may_launch_user_engine(false, 1, true, "S-1-5-21-test"));
    assert!(!may_launch_user_engine(false, 1, false, ""));
}

#[test]
fn pipe_security_sddl_matches_cpp_contract() {
    assert_eq!(
        pipe_security_sddl(false, 7, "S-1-5-21-test").as_deref(),
        Some("D:P(A;;GA;;;SY)(A;;GA;;;S-1-5-21-test)S:(ML;;NW;;;ME)")
    );
    assert_eq!(pipe_security_sddl(true, 7, "S-1-5-21-test"), None);
    assert_eq!(
        app_container_pipe_security_sddl(false, 7, "S-1-5-21-test").as_deref(),
        Some("D:P(A;;GA;;;SY)(A;;GA;;;S-1-5-21-test)(A;;GRGW;;;AC)S:(ML;;NW;;;LW)")
    );
    assert_eq!(
        app_container_pipe_security_sddl(true, 7, "S-1-5-21-test"),
        None
    );
    assert_eq!(
        app_container_pipe_security_sddl(false, 0, "S-1-5-21-test"),
        None
    );
    assert_eq!(app_container_pipe_security_sddl(false, 7, ""), None);
    assert_eq!(pipe_security_sddl(false, 0, "S-1-5-21-test"), None);
    assert_eq!(pipe_security_sddl(false, 7, ""), None);
}

#[test]
fn pipe_security_state_matches_cpp_attributes_contract() {
    // SAFETY: GetCurrentProcessId has no pointer, ownership, or lifetime
    // preconditions and only reads the current process identity.
    let current_process_id = unsafe { GetCurrentProcessId() };
    let (sid, _service_account) =
        process_user_sid(current_process_id).expect("current process user sid");
    let sid = String::from_utf16(&sid).expect("sid is utf16");
    let state = pipe_security_state(false, 7, &sid, false).expect("valid pipe security state");
    assert!(!state.descriptor.is_null());
    assert_eq!(
        state.attributes.n_length,
        std::mem::size_of::<SecurityAttributes>() as u32
    );
    assert_eq!(state.attributes.security_descriptor, state.descriptor);
    assert_eq!(state.attributes.inherit_handle, 0);
    assert!(pipe_security_state(true, 7, &sid, false).is_none());
    assert!(pipe_security_state(false, 0, &sid, true).is_none());
    assert!(pipe_security_state(false, 7, "", true).is_none());
    assert!(pipe_security_state(false, 7, &sid, true).is_some());
}

#[test]
fn current_user_security_attributes_fail_closed_for_invalid_identity() {
    const USER_SID: &str = "S-1-5-21-100";

    assert!(CurrentUserSecurityAttributes::from_identity(true, 7, false, USER_SID).is_none());
    assert!(CurrentUserSecurityAttributes::from_identity(false, 0, false, USER_SID).is_none());
    assert!(CurrentUserSecurityAttributes::from_identity(false, 7, false, "").is_none());
}

#[test]
fn peer_verification_policy_matches_cpp_contract() {
    assert!(same_principal_and_session(
        7,
        false,
        "S-1-5-21-TEST",
        7,
        "s-1-5-21-test"
    ));
    assert!(!same_principal_and_session(
        8,
        false,
        "S-1-5-21-test",
        7,
        "S-1-5-21-test"
    ));
    assert!(!same_principal_and_session(
        7,
        true,
        "S-1-5-21-test",
        7,
        "S-1-5-21-test"
    ));
    assert!(!same_principal_and_session(
        7,
        false,
        "",
        7,
        "S-1-5-21-test"
    ));
    assert!(peer_development_policy_allowed(true));
    assert!(!peer_development_policy_allowed(false));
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

/// The way to name a client whose process may not be opened: a program run as
/// administrator, seen from the ordinary engine.
#[test]
fn a_pipe_client_is_named_by_its_connection_after_the_first_message() {
    let identity = CurrentUserRuntimeIdentity::current().expect("identity");
    let security = identity.security_attributes().expect("security");
    let name = format!(
        r"\\.\pipe\Fcitx5WindowsNext.ClientUser.{}",
        std::process::id()
    );
    let server = NamedPipeServer::create(OsStr::new(&name), &security, 4096).expect("server");
    let wide = name.encode_utf16().collect::<Vec<_>>();
    let client = open_pipe_client(&wide, deadline_after(1000), true);
    assert_ne!(client, invalid_handle_value());
    let mut sent = [7_u8];
    assert!(pipe_transfer(
        client,
        true,
        sent.as_mut_ptr(),
        sent.len(),
        deadline_after(1000)
    ));
    let mut received = [0_u8];
    assert!(server.read_exact(&mut received, deadline_after(1000)));
    // SAFETY: GetCurrentProcessId has no preconditions.
    let own = process_user_sid(unsafe { GetCurrentProcessId() });
    assert!(own.is_some());
    assert_eq!(
        pipe_client_user_sid(server.handle.as_handle().as_raw_handle()),
        own
    );
    assert!(pipe_client_user_sid(std::ptr::null_mut()).is_none());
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

#[test]
fn executable_file_match_policy_matches_cpp_contract() {
    assert!(executable_files_match(
        11,
        22,
        33,
        1,
        false,
        r"\\?\C:\Program Files\Fcitx5\fcitx5-engine.exe",
        11,
        22,
        33,
        1,
        false,
        r"\\?\c:\program files\fcitx5\FCITX5-ENGINE.EXE",
    ));
    assert!(!executable_files_match(
        11,
        22,
        33,
        2,
        false,
        r"\\?\C:\Program Files\Fcitx5\fcitx5-engine.exe",
        11,
        22,
        33,
        1,
        false,
        r"\\?\C:\Program Files\Fcitx5\fcitx5-engine.exe",
    ));
    assert!(!executable_files_match(
        11,
        22,
        33,
        1,
        true,
        r"\\?\C:\Program Files\Fcitx5\fcitx5-engine.exe",
        11,
        22,
        33,
        1,
        false,
        r"\\?\C:\Program Files\Fcitx5\fcitx5-engine.exe",
    ));
    assert!(!executable_files_match(
        11,
        22,
        33,
        1,
        false,
        "",
        11,
        22,
        33,
        1,
        false,
        r"\\?\C:\Program Files\Fcitx5\fcitx5-engine.exe",
    ));
}

#[test]
fn basic_file_identity_match_policy_matches_cpp_contract() {
    assert!(basic_file_identities_match(11, 22, 33, 11, 22, 33));
    assert!(!basic_file_identities_match(12, 22, 33, 11, 22, 33));
    assert!(!basic_file_identities_match(11, 23, 33, 11, 22, 33));
    assert!(!basic_file_identities_match(11, 22, 34, 11, 22, 33));
}

#[test]
fn paths_refer_to_same_file_query_matches_cpp_contract() {
    let current = env::current_exe().expect("current exe");
    let current_wide: Vec<u16> = current.as_os_str().encode_wide().collect();
    let missing = env::temp_dir().join(format!(
        "fcitx5-windows-common-missing-basic-file-{}",
        std::process::id()
    ));
    let missing_wide: Vec<u16> = missing.as_os_str().encode_wide().collect();
    assert!(paths_refer_to_same_file(&current_wide, &current_wide));
    assert!(!paths_refer_to_same_file(&current_wide, &missing_wide));
    assert!(!paths_refer_to_same_file(&[], &current_wide));
}

#[test]
fn basic_file_identity_query_rejects_empty_path_like_cpp_contract() {
    let empty = basic_file_identity(&[]);
    assert_eq!(empty.status, 0);
}

#[test]
fn executable_file_identity_query_rejects_empty_path_like_cpp_contract() {
    let mut final_path = [0_u16; 16];
    let empty = executable_file_identity(&[], final_path.as_mut_ptr(), final_path.len());
    assert_eq!(empty.status, 0);
}

#[test]
fn executable_paths_match_query_matches_cpp_contract() {
    let current = env::current_exe().expect("current exe");
    let current_wide: Vec<u16> = current.as_os_str().encode_wide().collect();
    let missing = env::temp_dir().join(format!(
        "fcitx5-windows-common-missing-executable-file-{}",
        std::process::id()
    ));
    let missing_wide: Vec<u16> = missing.as_os_str().encode_wide().collect();
    assert!(executable_paths_match(&current_wide, &current_wide));
    assert!(!executable_paths_match(&current_wide, &missing_wide));
    assert!(!executable_paths_match(&[], &current_wide));
}

#[test]
fn path_reparse_policy_fails_closed_like_cpp_contract() {
    let missing = env::temp_dir().join(format!(
        "fcitx5-windows-common-missing-reparse-{}",
        std::process::id()
    ));
    let _ = fs::remove_file(&missing);
    assert!(path_is_reparse_point_or_untrusted(&missing));
}
