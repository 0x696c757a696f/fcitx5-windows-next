#![forbid(unsafe_code)]

//! Starts and stops the engine, the candidate window and the update check.

use super::*;

pub(super) struct EngineProcess {
    pub(super) child: Child,
    pub(super) stop: NamedEvent,
    pub(super) started: u64,
    pub(super) last_words: LastWords,
}
pub(super) struct UiProcess {
    pub(super) child: Child,
    pub(super) safe_mode: bool,
    pub(super) started: u64,
}

/// Paces restarts of the candidate window process so a UI that exits right
/// after starting cannot keep the launcher busy respawning it.
#[derive(Default)]
pub(super) struct UiRestart {
    pub(super) failures: u32,
    pub(super) next_start: u64,
}

impl UiRestart {
    pub(super) fn exited(&mut self, runtime: u64, now: u64) {
        if runtime >= STABLE_RUNTIME_MS {
            self.failures = 0;
        }
        self.failures = self.failures.saturating_add(1);
        let delay = INITIAL_BACKOFF_MS
            .saturating_mul(1_u64 << (self.failures - 1).min(16))
            .min(MAXIMUM_BACKOFF_MS);
        self.next_start = now.saturating_add(delay);
    }
}

/// What the launcher loop is waiting for besides requests and process exits.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct LoopTimers {
    /// The engine should run but does not; `next_engine_start` says from when.
    pub(super) engine_restart_pending: bool,
    pub(super) next_engine_start: u64,
    /// When a starting engine that has not reported ready counts as hung.
    pub(super) engine_ready_deadline: Option<u64>,
    /// When the candidate window may be started again.
    pub(super) ui_next_start: Option<u64>,
    /// When the next update check is due, unless one is running.
    pub(super) app_update_due: Option<u64>,
}

/// How long the launcher may sleep in the kernel before the next thing it has scheduled,
/// in milliseconds. A resident process that wakes on a timer keeps the CPU from idling,
/// so with nothing scheduled this is the idle bound, not a polling interval.
pub(super) fn loop_wait_milliseconds(timers: LoopTimers, now: u64) -> u32 {
    let retry = u64::from(PIPE_CONNECT_TIMEOUT_MS);
    let mut wake = now.saturating_add(IDLE_WAKE_MS);
    if timers.engine_restart_pending {
        // A start that was due and did not happen is retried at the loop's old pace.
        wake = wake.min(timers.next_engine_start.max(now.saturating_add(retry)));
    }
    for due in [
        timers.engine_ready_deadline,
        timers.ui_next_start,
        timers.app_update_due,
    ]
    .into_iter()
    .flatten()
    {
        wake = wake.min(due.max(now.saturating_add(retry)));
    }
    wake.saturating_sub(now) as u32
}

pub(super) struct EngineStartContext<'a> {
    pub(super) identity: &'a CurrentUserRuntimeIdentity,
    pub(super) security: &'a CurrentUserSecurityAttributes,
    pub(super) generation: &'a str,
    pub(super) engine_path: &'a Path,
    pub(super) ready_name: &'a OsStr,
    pub(super) ready: &'a NamedEvent,
    pub(super) job: &'a JobObject,
    pub(super) sequence: &'a mut u64,
}

pub(super) fn background(path: &Path) -> ProcessCommand {
    let mut command = ProcessCommand::new(path);
    command
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// First automatic update run after the launcher starts: late enough to stay
/// out of the way of sign-in, early enough that an update downloaded earlier
/// is installed in the same session.
pub(super) const APP_UPDATE_FIRST_RUN_MS: u64 = 3 * 60 * 1000;
/// Later runs. Control itself checks the network at most once a day.
pub(super) const APP_UPDATE_INTERVAL_MS: u64 = 6 * 60 * 60 * 1000;

/// Runs `fcitx5-control --app-update-auto` now and then. Control decides
/// whether updates are on, due and allowed for this installation; the
/// launcher only provides the long-running clock.
pub(super) struct AppUpdateTimer {
    pub(super) control: PathBuf,
    pub(super) next_run: u64,
    pub(super) running: Option<Child>,
}

impl AppUpdateTimer {
    pub(super) fn new(directory: &Path, now: u64) -> Self {
        Self {
            control: directory.join("fcitx5-control.exe"),
            next_run: now.saturating_add(APP_UPDATE_FIRST_RUN_MS),
            running: None,
        }
    }

    /// When the next check starts; none while one runs, whose exit wakes the loop.
    pub(super) fn due(&self) -> Option<u64> {
        self.running.is_none().then_some(self.next_run)
    }

    pub(super) fn tick(&mut self, now: u64) {
        if let Some(child) = self.running.as_mut() {
            if matches!(child.try_wait(), Ok(None)) {
                return;
            }
            self.running = None;
        }
        if now < self.next_run {
            return;
        }
        self.next_run = now.saturating_add(APP_UPDATE_INTERVAL_MS);
        if !self.control.is_file() {
            return;
        }
        let mut command = background(&self.control);
        command.arg("--app-update-auto");
        // Not in the launcher's job: an installer it starts retires this
        // launcher, and must not be killed with it.
        self.running = command.spawn().ok();
    }
}

pub(super) fn assign(job: &JobObject, child: &mut Child, label: &str) -> Result<(), LauncherError> {
    job.assign_process(child.as_handle()).map_err(|error| {
        let _ = child.kill();
        let _ = child.wait();
        LauncherError::Runtime(format!("{label} job assignment failed: {error}"))
    })
}

pub(super) fn spawn_engine(
    launch: &EngineLaunch,
    job: &JobObject,
    stop: NamedEvent,
) -> Result<EngineProcess, LauncherError> {
    let mut command = background(&launch.engine_path);
    command
        .arg("--ready-event")
        .arg(&launch.ready_event)
        .arg("--stop-event")
        .arg(&launch.stop_event)
        .arg("--generation")
        .arg(&launch.generation);
    if launch.safe_mode {
        command.arg("--safe-mode");
    }
    // The engine's error stream says why it ended when it ends by itself: the runtime's
    // message for an exception nobody caught, a panic, a failed check.
    command.stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| LauncherError::Runtime(format!("engine launch failed: {error}")))?;
    let last_words = child
        .stderr
        .take()
        .map(LastWords::follow)
        .unwrap_or_default();
    assign(job, &mut child, "engine")?;
    Ok(EngineProcess {
        child,
        stop,
        started: launcher_tick_milliseconds(),
        last_words,
    })
}

pub(super) fn spawn_ui(
    path: &Path,
    parent: u32,
    generation: &str,
    safe_mode: bool,
    job: &JobObject,
) -> Result<UiProcess, LauncherError> {
    let mut command = background(path);
    command
        .arg("--parent-pid")
        .arg(parent.to_string())
        .arg("--generation")
        .arg(generation);
    if safe_mode {
        command.arg("--safe-mode");
    }
    let mut child = command
        .spawn()
        .map_err(|error| LauncherError::Runtime(format!("UI launch failed: {error}")))?;
    assign(job, &mut child, "UI")?;
    Ok(UiProcess {
        child,
        safe_mode,
        started: launcher_tick_milliseconds(),
    })
}

/// What the engine wrote last. After it ended by itself the reader gets a moment to take in
/// the rest of the stream.
pub(super) fn last_words_of(engine: &EngineProcess, failure: StartFailure) -> String {
    if matches!(failure, StartFailure::Exited(_)) {
        std::thread::sleep(Duration::from_millis(50));
    }
    engine.last_words.text()
}

pub(super) fn stop_engine(engine: &mut Option<EngineProcess>) {
    let Some(mut engine) = engine.take() else {
        return;
    };
    let _ = engine.stop.signal();
    if !wait_for_handle(engine.child.as_handle(), STOP_TIMEOUT) {
        let _ = engine.child.kill();
        let _ = wait_for_handle(engine.child.as_handle(), KILL_TIMEOUT);
    }
    let _ = engine.child.wait();
}

pub(super) fn stop_ui(ui: &mut Option<UiProcess>) {
    let Some(mut ui) = ui.take() else {
        return;
    };
    if !wait_for_handle(ui.child.as_handle(), Duration::ZERO) {
        let _ = ui.child.kill();
        let _ = wait_for_handle(ui.child.as_handle(), KILL_TIMEOUT);
    }
    let _ = ui.child.wait();
}

pub(super) fn start_engine(
    machine: &mut Fcitx5LauncherMachine,
    context: EngineStartContext<'_>,
) -> Result<(Fcitx5LauncherStartDecision, Option<EngineProcess>), LauncherError> {
    let start = request_start(machine, launcher_tick_milliseconds());
    if start.disposition != StartDisposition::Start as u32 {
        return Ok((start, None));
    }
    context
        .ready
        .reset()
        .map_err(|error| LauncherError::Runtime(format!("engine-ready reset failed: {error}")))?;
    *context.sequence = context.sequence.saturating_add(1).max(1);
    let stop_name = context
        .identity
        .local_object_name(
            context.generation,
            // With the launcher's own id: an event left signaled by an earlier launcher of this
            // generation, and still held by its engine while that exits, must not be taken
            // for this engine's and stop it the moment it starts.
            &format!("engine-stop-{}-{}", std::process::id(), context.sequence),
        )
        .ok_or_else(|| LauncherError::Runtime("invalid engine-stop name".to_owned()))?;
    let stop = NamedEvent::create(&stop_name, context.security)
        .map_err(|error| LauncherError::Runtime(format!("engine-stop event failed: {error}")))?;
    let launch = EngineLaunch::new(
        context.engine_path.to_path_buf(),
        context.ready_name.to_os_string(),
        stop_name,
        OsString::from(context.generation),
        start.safe_mode,
    );
    Ok((start, Some(spawn_engine(&launch, context.job, stop)?)))
}
