#![forbid(unsafe_code)]

//! The real shipping `fcitx5-launcher.exe` supervising the crash-engine fixture in the two
//! situations behind the "14,538 restarts in 82 minutes" report: an engine that needs a long
//! time to load must be left alone until it is ready, and an engine that cannot start even
//! in Safe Mode must be restarted with growing pauses instead of several times a second.

mod support;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fcitx5_ipc_client::{send_launcher_command, LauncherOutcome};
use fcitx5_protocol_core as protocol;
use fcitx5_windows_common_core::{CurrentUserRuntimeIdentity, NamedEvent};

use support::{create_event, spawn_nowindow, wait_event};

const LAUNCHER_NORMAL: u32 = 0;
const LAUNCHER_SAFE_MODE: u32 = 5;
const ENGINE_STOPPED: u32 = 0;
const ENGINE_READY: u32 = 2;
const START_BACKOFF: u32 = 3;

const SWITCHES: [&str; 5] = [
    "FCITX_TEST_ENGINE_START_LOG",
    "FCITX_TEST_READY_DELAY_MS",
    "FCITX_TEST_STAY_RUNNING",
    "FCITX_TEST_FAIL_EVERY_START",
    "FCITX_TEST_SAFE_MODE_EVENT",
];

struct Harness {
    launcher: PathBuf,
    /// Kept alive so the named events stay open for the launcher and the engine.
    _events: Vec<NamedEvent>,
    state_file: PathBuf,
    start_log: PathBuf,
    child: std::process::Child,
}

impl Harness {
    fn start(tag: &str, switches: &[(&str, &str)]) -> Self {
        let identity = CurrentUserRuntimeIdentity::current().expect("current identity");
        assert!(
            identity.session_id() != 0,
            "launcher back-off E2E requires an interactive session"
        );
        let suffix = format!("{tag}-{}", std::process::id());
        std::env::set_var("FCITX5_TEST_NAMESPACE", format!("backoff-{suffix}"));
        let launcher_ready_name = format!("Local\\Fcitx5WindowsNext.BackoffTest.Launcher.{suffix}");
        let stop_name = format!("Local\\Fcitx5WindowsNext.BackoffTest.Stop.{suffix}");
        let safe_name = format!("Local\\Fcitx5WindowsNext.BackoffTest.Safe.{suffix}");
        let launcher_ready = create_event(&launcher_ready_name);
        let events = vec![create_event(&stop_name), create_event(&safe_name)];

        let state_file = std::env::temp_dir().join(format!("fcitx5-backoff-{suffix}.state"));
        let start_log = std::env::temp_dir().join(format!("fcitx5-backoff-{suffix}.starts"));
        let _ = std::fs::remove_file(&state_file);
        let _ = std::fs::remove_file(&start_log);
        for name in SWITCHES {
            std::env::remove_var(name);
        }
        std::env::set_var("FCITX_TEST_SAFE_MODE_EVENT", &safe_name);
        std::env::set_var("FCITX_TEST_ENGINE_START_LOG", &start_log);
        for (name, value) in switches {
            std::env::set_var(name, value);
        }

        let launcher = fcitx5_ipc_client::launcher_exe_path();
        let arguments = vec![
            OsString::from("--engine"),
            fcitx5_ipc_client::crash_engine_exe_path().into_os_string(),
            OsString::from("--no-warmup"),
            OsString::from("--ready-event"),
            OsString::from(&launcher_ready_name),
            OsString::from("--stop-event"),
            OsString::from(&stop_name),
            OsString::from("--state-file"),
            state_file.clone().into_os_string(),
        ];
        let child = spawn_nowindow(&launcher, &arguments);
        assert!(wait_event(&launcher_ready, 2000), "launcher readiness");
        Self {
            launcher,
            _events: events,
            state_file,
            start_log,
            child,
        }
    }

    fn send(&self, command: protocol::LauncherCommand) -> LauncherOutcome {
        send_launcher_command(&self.launcher, command).expect("launcher response")
    }

    fn starts(&self) -> Vec<String> {
        read_starts(&self.start_log)
    }

    fn finish(mut self) {
        let _ = send_launcher_command(&self.launcher, protocol::LauncherCommand::Shutdown);
        let deadline = Instant::now() + Duration::from_secs(10);
        let exit = loop {
            match self.child.try_wait() {
                Ok(Some(status)) => break status.code(),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Ok(None) | Err(_) => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    break Some(-1);
                }
            }
        };
        let _ = std::fs::remove_file(&self.state_file);
        let _ = std::fs::remove_file(&self.start_log);
        for name in SWITCHES {
            std::env::remove_var(name);
        }
        std::env::remove_var("FCITX5_TEST_NAMESPACE");
        assert_eq!(exit, Some(0), "launcher must exit 0 after shutdown");
    }
}

fn read_starts(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_slow_loading_engine_is_left_to_finish_loading() {
    // Longer than the old fixed 20 s budget that killed engines in the middle of a Rime
    // dictionary build.
    let harness = Harness::start(
        "slow",
        &[
            ("FCITX_TEST_READY_DELAY_MS", "22000"),
            ("FCITX_TEST_STAY_RUNNING", "1"),
        ],
    );
    let demand = harness.send(protocol::LauncherCommand::StartDemand);
    assert_eq!(demand.status, protocol::Status::Ok);
    let deadline = Instant::now() + Duration::from_secs(40);
    let mut status = harness.send(protocol::LauncherCommand::Status);
    while status.engine_state != ENGINE_READY && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(200));
        status = harness.send(protocol::LauncherCommand::Status);
    }
    assert_eq!(
        status.engine_state, ENGINE_READY,
        "slow engine must become ready"
    );
    assert_eq!(status.launcher_state, LAUNCHER_NORMAL);
    assert_eq!(
        harness.starts(),
        ["normal"],
        "the loading engine must not be restarted"
    );
    harness.finish();
}

#[test]
fn an_engine_that_fails_even_in_safe_mode_is_restarted_with_growing_pauses() {
    let harness = Harness::start("failing", &[("FCITX_TEST_FAIL_EVERY_START", "1")]);
    let demand = harness.send(protocol::LauncherCommand::StartDemand);
    assert_eq!(demand.status, protocol::Status::Ok);
    // Starts are due at 0, 0.25, 0.75, 1.75, 3.75 and 7.75 s. The old launcher restarted a
    // failing Safe Mode engine on every turn of its loop, about three times a second.
    std::thread::sleep(Duration::from_secs(6));
    let starts = harness.starts();
    assert!(
        (4..=6).contains(&starts.len()),
        "expected a handful of starts in 6 s, got {}: {starts:?}",
        starts.len()
    );
    assert!(
        starts.iter().skip(3).all(|mode| mode == "safe"),
        "{starts:?}"
    );
    assert!(starts.iter().any(|mode| mode == "safe"), "{starts:?}");

    // Demand starts from text fields wait out the pause too.
    let demand = harness.send(protocol::LauncherCommand::StartDemand);
    assert_eq!(demand.start_disposition, START_BACKOFF);
    assert!(demand.retry_after_milliseconds > 0);
    assert!(demand.safe_mode);
    let status = harness.send(protocol::LauncherCommand::Status);
    assert_eq!(status.launcher_state, LAUNCHER_SAFE_MODE);
    assert_eq!(status.engine_state, ENGINE_STOPPED);
    harness.finish();
}
