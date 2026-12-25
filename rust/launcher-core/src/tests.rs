#![forbid(unsafe_code)]

use super::*;

#[test]
fn an_idle_launcher_sleeps_until_something_is_scheduled() {
    let now = 1_000_000;
    // Engine ready, candidate window running, update check far away.
    let idle = LoopTimers {
        app_update_due: Some(now + 6 * 60 * 60 * 1000),
        ..LoopTimers::default()
    };
    assert_eq!(loop_wait_milliseconds(idle, now), IDLE_WAKE_MS as u32);
    // A pending engine start waits out its back-off, not a polling interval.
    let backing_off = LoopTimers {
        engine_restart_pending: true,
        next_engine_start: now + 16_000,
        ..idle
    };
    assert_eq!(loop_wait_milliseconds(backing_off, now), 16_000);
    // A start that is already due is retried at the old loop pace.
    let due = LoopTimers {
        engine_restart_pending: true,
        next_engine_start: now - 5,
        ..idle
    };
    assert_eq!(loop_wait_milliseconds(due, now), PIPE_CONNECT_TIMEOUT_MS);
    // The open circuit breaker still sleeps at most the idle bound.
    let open_circuit = LoopTimers {
        engine_restart_pending: true,
        next_engine_start: now + CIRCUIT_BREAKER_RETRY_MS,
        ..idle
    };
    assert_eq!(
        loop_wait_milliseconds(open_circuit, now),
        IDLE_WAKE_MS as u32
    );
    // The soonest of the scheduled moments wins.
    let starting = LoopTimers {
        engine_ready_deadline: Some(now + 90_000),
        ui_next_start: Some(now + 2_000),
        app_update_due: Some(now + 30_000),
        ..LoopTimers::default()
    };
    assert_eq!(loop_wait_milliseconds(starting, now), 2_000);
    // A moment in the past never turns the loop into a spin.
    let overdue = LoopTimers {
        app_update_due: Some(now - 1),
        ..LoopTimers::default()
    };
    assert_eq!(
        loop_wait_milliseconds(overdue, now),
        PIPE_CONNECT_TIMEOUT_MS
    );
}

#[test]
fn top_level_launcher_hands_over_to_the_generation_copy() {
    let root = std::env::temp_dir().join(format!(
        "fcitx5-launcher-handover-{}-{}",
        std::process::id(),
        TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let bin = root.join("bin");
    let runtime_bin = root.join("runtime").join("0123456789ab").join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&runtime_bin).unwrap();
    let generation = OsStr::new("0123456789ab");
    // An incomplete generation keeps the top-level launcher in charge.
    fs::write(runtime_bin.join("fcitx5-launcher.exe"), b"").unwrap();
    assert_eq!(generation_launcher_in(&bin, generation), None);
    fs::write(runtime_bin.join("fcitx5-engine.exe"), b"").unwrap();
    fs::write(runtime_bin.join("fcitx5-ui.exe"), b"").unwrap();
    assert_eq!(
        generation_launcher_in(&bin, generation),
        Some(runtime_bin.join("fcitx5-launcher.exe"))
    );
    assert_eq!(
        generation_launcher_in(&bin, OsStr::new("ffffffffffff")),
        None
    );
    // The generation copy itself never forwards again.
    assert_eq!(generation_launcher_in(&runtime_bin, generation), None);
    // A caller that chose its processes, generation or state file is never forwarded.
    for options in [
        LauncherOptions {
            installed_defaults: true,
            generation: Some(generation.to_os_string()),
            ..LauncherOptions::default()
        },
        LauncherOptions {
            installed_defaults: true,
            engine_path: Some(runtime_bin.join("fcitx5-engine.exe")),
            ..LauncherOptions::default()
        },
        LauncherOptions::default(),
    ] {
        assert_eq!(generation_launcher_for(&options, &bin), None);
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn startup_crashes_enter_safe_mode_without_respawn_loop() {
    let mut machine = Fcitx5LauncherMachine {
        snapshot: Fcitx5LauncherSnapshot {
            state: LauncherState::Normal as u32,
            consecutive_startup_crashes: 0,
            next_start_allowed_milliseconds: 0,
        },
        engine_state: EngineState::Stopped as u32,
    };
    let mut now = 1_u64;
    for _ in 0..SAFE_MODE_CRASH_THRESHOLD {
        assert_eq!(
            request_start(&mut machine, now).disposition,
            StartDisposition::Start as u32
        );
        engine_exited(&mut machine, 0, now);
        now = machine.snapshot.next_start_allowed_milliseconds;
    }
    assert_eq!(machine.snapshot.state, LauncherState::SafeMode as u32);
}

#[test]
fn engines_that_crash_soon_after_starting_enter_safe_mode() {
    let mut machine = Fcitx5LauncherMachine {
        snapshot: Fcitx5LauncherSnapshot {
            state: LauncherState::Normal as u32,
            consecutive_startup_crashes: 0,
            next_start_allowed_milliseconds: 0,
        },
        engine_state: EngineState::Stopped as u32,
    };
    let mut now = 1_u64;
    engine_exited(&mut machine, STABLE_RUNTIME_MS, now);
    assert_eq!(machine.snapshot.consecutive_startup_crashes, 0);
    for _ in 0..SAFE_MODE_CRASH_THRESHOLD {
        now = now.max(machine.snapshot.next_start_allowed_milliseconds);
        assert_eq!(
            request_start(&mut machine, now).disposition,
            StartDisposition::Start as u32
        );
        now += 30_000;
        engine_exited(&mut machine, 30_000, now);
    }
    assert_eq!(machine.snapshot.state, LauncherState::SafeMode as u32);
}

/// Replays a machine whose engine dies at once in every mode: 82 minutes of it used to
/// mean 14,538 Safe Mode restarts, one per turn of the launcher loop.
#[test]
fn an_engine_that_never_starts_is_not_respawned_in_a_tight_loop() {
    let mut machine = Fcitx5LauncherMachine {
        snapshot: Fcitx5LauncherSnapshot {
            state: LauncherState::Normal as u32,
            consecutive_startup_crashes: 0,
            next_start_allowed_milliseconds: 0,
        },
        engine_state: EngineState::Stopped as u32,
    };
    let end = 82 * 60 * 1000;
    let mut starts = Vec::new();
    // One request every 250 ms, as the launcher loop and the TSF start demands make.
    let mut now = 1_u64;
    while now < end {
        let start = request_start(&mut machine, now);
        if start.disposition == StartDisposition::Start as u32 {
            starts.push((now, start.safe_mode));
            engine_exited(&mut machine, 400, now + 400);
        } else {
            assert_eq!(start.disposition, StartDisposition::Backoff as u32);
            assert!(start.retry_after_milliseconds > 0);
        }
        now += 250;
    }
    assert!(starts.len() <= 12, "{} starts in 82 minutes", starts.len());
    assert!(starts.iter().skip(3).all(|(_, safe_mode)| *safe_mode));
    assert_eq!(machine.snapshot.state, LauncherState::SafeMode as u32);
    // Once the circuit is open, the gap between attempts is the breaker interval.
    let late = starts
        .windows(2)
        .skip(CIRCUIT_BREAKER_FAILURES as usize)
        .map(|pair| pair[1].0 - pair[0].0);
    assert!(late.clone().count() >= 1);
    assert!(late.into_iter().all(|gap| gap >= CIRCUIT_BREAKER_RETRY_MS));
    // A restart from Settings (stop + resume) closes the circuit at once.
    assert!(apply_command(&mut machine, Command::UserStop));
    assert!(apply_command(&mut machine, Command::Resume));
    assert_eq!(
        request_start(&mut machine, now).disposition,
        StartDisposition::Start as u32
    );
}

#[test]
fn restart_delays_double_then_open_the_circuit() {
    let delays = (1..=CIRCUIT_BREAKER_FAILURES + 1)
        .map(restart_delay)
        .collect::<Vec<_>>();
    assert_eq!(
        delays,
        [
            250,
            500,
            1_000,
            2_000,
            4_000,
            8_000,
            16_000,
            CIRCUIT_BREAKER_RETRY_MS,
            CIRCUIT_BREAKER_RETRY_MS
        ]
    );
}

#[test]
fn safe_mode_does_not_outlive_the_launcher_session() {
    let snapshot = normalize_snapshot(
        Fcitx5LauncherSnapshot {
            state: LauncherState::SafeMode as u32,
            consecutive_startup_crashes: SAFE_MODE_CRASH_THRESHOLD,
            next_start_allowed_milliseconds: 0,
        },
        1,
    )
    .expect("snapshot");
    assert_eq!(snapshot.state, LauncherState::Normal as u32);
    assert_eq!(snapshot.consecutive_startup_crashes, 0);
}

#[test]
fn safe_mode_gives_way_to_a_normal_start_and_waits_longer_each_time() {
    let safe = || Fcitx5LauncherMachine {
        snapshot: Fcitx5LauncherSnapshot {
            state: LauncherState::SafeMode as u32,
            consecutive_startup_crashes: SAFE_MODE_CRASH_THRESHOLD,
            next_start_allowed_milliseconds: 0,
        },
        engine_state: EngineState::Ready as u32,
    };
    let mut retry = SafeModeRetry::default();
    let mut machine = safe();
    assert!(!retry.due(&mut machine, None));
    assert!(!retry.due(&mut machine, Some(SAFE_MODE_RETRY_MS - 1)));
    assert_eq!(machine.snapshot.state, LauncherState::SafeMode as u32);
    // An engine that is still starting is left alone.
    machine.engine_state = EngineState::Starting as u32;
    assert!(!retry.due(&mut machine, Some(SAFE_MODE_RETRY_MS)));
    machine.engine_state = EngineState::Ready as u32;
    assert!(retry.due(&mut machine, Some(SAFE_MODE_RETRY_MS)));
    assert_eq!(machine.snapshot.state, LauncherState::Normal as u32);
    assert_eq!(machine.snapshot.consecutive_startup_crashes, 0);
    assert_eq!(machine.engine_state, EngineState::Stopped as u32);
    assert_eq!(
        request_start(&mut machine, 0).disposition,
        StartDisposition::Start as u32
    );

    // The normal start failed again: the next attempt waits twice as long.
    let mut machine = safe();
    assert!(!retry.due(&mut machine, Some(SAFE_MODE_RETRY_MS)));
    assert!(retry.due(&mut machine, Some(SAFE_MODE_RETRY_MS * 2)));
    for _ in 0..40 {
        let mut machine = safe();
        let _ = retry.due(&mut machine, Some(u64::MAX));
    }
    assert_eq!(retry.delay(), SAFE_MODE_RETRY_MAXIMUM_MS);

    // A normal engine that lasted starts the count afresh.
    let mut machine = safe();
    machine.snapshot.state = LauncherState::Normal as u32;
    assert!(!retry.due(&mut machine, Some(STABLE_RUNTIME_MS)));
    assert_eq!(retry.delay(), SAFE_MODE_RETRY_MS);
}

#[test]
fn failed_starts_are_recorded_in_a_file_that_stays_small() {
    use start_failures::{appended, line, path_beside};
    assert_eq!(
        path_beside(std::path::Path::new("C:/data/launcher-state.v1")),
        std::path::Path::new("C:/data/engine-start-failures.log")
    );
    assert_eq!(
        line(7, "abc", true, StartFailure::Exited(Some(5)), 1200, ""),
        "7 generation=abc safe-mode=1 exited code=0x00000005 runtime-ms=1200"
    );
    assert_eq!(
        line(
            7,
            "abc",
            false,
            StartFailure::Exited(Some(-1073741819)),
            3,
            ""
        ),
        "7 generation=abc safe-mode=0 exited code=0xc0000005 runtime-ms=3"
    );
    assert_eq!(
        line(
            7,
            "abc",
            false,
            StartFailure::NotStarted,
            0,
            "denied\nby\tpolicy"
        ),
        "7 generation=abc safe-mode=0 not-started runtime-ms=0 denied by policy"
    );
    assert!(line(7, "abc", false, StartFailure::NeverReady, 90_000, "").contains("never-ready"));
    let words = LastWords::default();
    words.push(&[b'x'; 5_000]);
    words.push(b"\nterminate: bad dictionary\r\n\n  at fcitx5-engine.exe+0x1a2b\n");
    let said = words.text();
    assert!(said.len() <= 4 * 1024);
    assert_eq!(
        start_failures::indented(&said)[1..],
        [
            "  terminate: bad dictionary".to_owned(),
            "    at fcitx5-engine.exe+0x1a2b".to_owned()
        ]
    );
    assert_eq!(start_failures::indented(&"line\n".repeat(40)).len(), 16);
    let followed = LastWords::follow(std::io::Cursor::new(b"last line".to_vec()));
    for _ in 0..200 {
        if !followed.text().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(followed.text(), "last line");
    let mut text = String::new();
    for index in 0..2_000 {
        text = appended(&text, &format!("line {index}"));
    }
    assert!(text.len() <= 16 * 1024);
    assert!(text.ends_with("line 1999\n"));
    assert!(text.starts_with("line "));
}

#[test]
fn ui_restarts_back_off_and_recover_after_a_stable_run() {
    let mut restart = UiRestart::default();
    assert_eq!(restart.next_start, 0);
    restart.exited(0, 1_000);
    assert_eq!(restart.next_start, 1_000 + INITIAL_BACKOFF_MS);
    restart.exited(0, 2_000);
    assert_eq!(restart.next_start, 2_000 + 2 * INITIAL_BACKOFF_MS);
    for _ in 0..20 {
        restart.exited(0, 3_000);
    }
    assert_eq!(restart.next_start, 3_000 + MAXIMUM_BACKOFF_MS);
    restart.exited(STABLE_RUNTIME_MS, 4_000);
    assert_eq!(restart.next_start, 4_000 + INITIAL_BACKOFF_MS);
}

#[test]
fn update_marker_suppresses_demand_start() {
    let mut machine = Fcitx5LauncherMachine {
        snapshot: Fcitx5LauncherSnapshot {
            state: LauncherState::Updating as u32,
            consecutive_startup_crashes: 0,
            next_start_allowed_milliseconds: 0,
        },
        engine_state: EngineState::Stopped as u32,
    };
    assert_eq!(
        request_start(&mut machine, 0).disposition,
        StartDisposition::Suppressed as u32
    );
}
