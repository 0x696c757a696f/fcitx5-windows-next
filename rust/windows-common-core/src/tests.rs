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
    let arm64_module = root.join("tsf").join("arm64").join("fcitx5-tsf-arm64.dll");
    assert_eq!(
        install_root_for_module(&arm64_module).as_deref(),
        Some(root.as_path())
    );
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

mod pipes;

#[test]
fn a_device_path_opens_the_same_program() {
    let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let device = r"\Device\HarddiskVolume5\Fcitx5\bin\fcitx5-engine.exe";
    assert_eq!(
        openable_path(&wide(device)),
        wide(&format!(r"\\?\GLOBALROOT{device}"))
    );
    let dos = r"D:\Fcitx5\bin\fcitx5-engine.exe";
    assert_eq!(openable_path(&wide(dos)), wide(dos));
}
