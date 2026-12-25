#![forbid(unsafe_code)]

//! The start, restart and stop decisions.

use super::*;

/// How long the launcher waits before the next engine start after `failures` startup
/// failures in a row: 250 ms doubling to 16 s, then the circuit-breaker interval.
pub(super) fn restart_delay(failures: u32) -> u64 {
    if failures >= CIRCUIT_BREAKER_FAILURES {
        return CIRCUIT_BREAKER_RETRY_MS;
    }
    INITIAL_BACKOFF_MS
        .saturating_mul(1_u64 << failures.saturating_sub(1).min(16))
        .min(MAXIMUM_BACKOFF_MS)
}

/// When a Safe Mode engine gives way to a normal start again.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct SafeModeRetry {
    attempts: u32,
}

impl SafeModeRetry {
    /// How long the Safe Mode engine runs before the next normal start is tried.
    pub(super) fn delay(self) -> u64 {
        SAFE_MODE_RETRY_MS
            .saturating_mul(1_u64 << self.attempts.min(16))
            .min(SAFE_MODE_RETRY_MAXIMUM_MS)
    }

    /// Looks at the engine that has been running for `engine_runtime`. Returns whether it
    /// is a Safe Mode engine whose time is up; the machine is then back in the normal
    /// state with a stopped engine, and the caller stops the process and starts a new one.
    pub(super) fn due(
        &mut self,
        machine: &mut Fcitx5LauncherMachine,
        engine_runtime: Option<u64>,
    ) -> bool {
        let Some(runtime) = engine_runtime else {
            return false;
        };
        if machine.engine_state != EngineState::Ready as u32 {
            return false;
        }
        match launcher_state(machine.snapshot.state) {
            // A normal engine that lasted: whatever failed before is over.
            Some(LauncherState::Normal) if runtime >= STABLE_RUNTIME_MS => {
                self.attempts = 0;
                false
            }
            Some(LauncherState::SafeMode) if runtime >= self.delay() => {
                self.attempts = self.attempts.saturating_add(1);
                if !apply_command(machine, Command::ResetSafeMode) {
                    return false;
                }
                machine.engine_state = EngineState::Stopped as u32;
                true
            }
            _ => false,
        }
    }
}

pub(super) fn reset_crash_accounting(snapshot: &mut Fcitx5LauncherSnapshot) {
    snapshot.consecutive_startup_crashes = 0;
    snapshot.next_start_allowed_milliseconds = 0;
}

pub(super) fn normalize_snapshot(
    mut snapshot: Fcitx5LauncherSnapshot,
    now: u64,
) -> Option<Fcitx5LauncherSnapshot> {
    match launcher_state(snapshot.state)? {
        LauncherState::CrashBackoff => {
            snapshot.consecutive_startup_crashes = snapshot.consecutive_startup_crashes.max(1);
            if snapshot.next_start_allowed_milliseconds == 0
                || snapshot.next_start_allowed_milliseconds
                    > now.saturating_add(CIRCUIT_BREAKER_RETRY_MS)
            {
                snapshot.next_start_allowed_milliseconds = now.saturating_add(INITIAL_BACKOFF_MS);
            }
        }
        // Nothing in the product resets Safe Mode, so keeping it across
        // launcher sessions would leave the user on the fallback input method
        // for good after one bad start. Each session gets a normal attempt
        // and falls back again only if the engine keeps crashing.
        LauncherState::SafeMode => {
            snapshot.state = LauncherState::Normal as u32;
            reset_crash_accounting(&mut snapshot);
        }
        _ => reset_crash_accounting(&mut snapshot),
    }
    Some(snapshot)
}

pub(super) fn decision(
    disposition: StartDisposition,
    safe_mode: bool,
    retry_after_milliseconds: u64,
) -> Fcitx5LauncherStartDecision {
    Fcitx5LauncherStartDecision {
        disposition: disposition as u32,
        safe_mode,
        retry_after_milliseconds,
    }
}

pub(super) fn request_start(
    machine: &mut Fcitx5LauncherMachine,
    now: u64,
) -> Fcitx5LauncherStartDecision {
    let state = launcher_state(machine.snapshot.state).unwrap_or(LauncherState::UserStopped);
    if matches!(
        state,
        LauncherState::UserStopped | LauncherState::Updating | LauncherState::Uninstalling
    ) {
        return decision(StartDisposition::Suppressed, false, 0);
    }
    if machine.engine_state != EngineState::Stopped as u32 {
        return decision(
            StartDisposition::AlreadyActive,
            state == LauncherState::SafeMode,
            0,
        );
    }
    // Safe Mode backs off too: an engine that cannot start even without the optional
    // addons would otherwise be respawned as fast as the launcher loop turns.
    if matches!(state, LauncherState::CrashBackoff | LauncherState::SafeMode)
        && now < machine.snapshot.next_start_allowed_milliseconds
    {
        return decision(
            StartDisposition::Backoff,
            state == LauncherState::SafeMode,
            machine.snapshot.next_start_allowed_milliseconds - now,
        );
    }
    if state == LauncherState::CrashBackoff {
        machine.snapshot.state = LauncherState::Normal as u32;
    }
    machine.engine_state = EngineState::Starting as u32;
    decision(
        StartDisposition::Start,
        launcher_state(machine.snapshot.state) == Some(LauncherState::SafeMode),
        0,
    )
}

pub(super) fn can_apply(state: LauncherState, command: Command) -> bool {
    match command {
        Command::UserStop | Command::BeginUpdate => {
            state != LauncherState::Updating && state != LauncherState::Uninstalling
        }
        Command::Resume => state == LauncherState::UserStopped,
        Command::EndUpdate => state == LauncherState::Updating,
        Command::BeginUninstall => state != LauncherState::Uninstalling,
        Command::ResetSafeMode => state == LauncherState::SafeMode,
    }
}

pub(super) fn apply_command(machine: &mut Fcitx5LauncherMachine, command: Command) -> bool {
    let Some(state) = launcher_state(machine.snapshot.state) else {
        return false;
    };
    if !can_apply(state, command) {
        return false;
    }
    machine.snapshot.state = match command {
        Command::UserStop => LauncherState::UserStopped,
        Command::BeginUpdate => LauncherState::Updating,
        Command::BeginUninstall => LauncherState::Uninstalling,
        Command::Resume | Command::EndUpdate | Command::ResetSafeMode => LauncherState::Normal,
    } as u32;
    if matches!(
        command,
        Command::UserStop | Command::BeginUpdate | Command::BeginUninstall
    ) {
        machine.engine_state = EngineState::Stopped as u32;
    } else {
        reset_crash_accounting(&mut machine.snapshot);
    }
    true
}

pub(super) fn engine_exited(machine: &mut Fcitx5LauncherMachine, runtime: u64, now: u64) {
    machine.engine_state = EngineState::Stopped as u32;
    let state = launcher_state(machine.snapshot.state).unwrap_or(LauncherState::UserStopped);
    if matches!(
        state,
        LauncherState::UserStopped | LauncherState::Updating | LauncherState::Uninstalling
    ) {
        return;
    }
    // Only a run that lasted counts as recovered. An addon that crashes the engine on the
    // first keys after every start would otherwise restart it forever without ever falling
    // back to Safe Mode, which loads no optional addons.
    if runtime >= STABLE_RUNTIME_MS {
        machine.snapshot.state = LauncherState::Normal as u32;
        reset_crash_accounting(&mut machine.snapshot);
        return;
    }
    machine.snapshot.consecutive_startup_crashes = machine
        .snapshot
        .consecutive_startup_crashes
        .saturating_add(1);
    machine.snapshot.state =
        if machine.snapshot.consecutive_startup_crashes >= SAFE_MODE_CRASH_THRESHOLD {
            LauncherState::SafeMode
        } else {
            LauncherState::CrashBackoff
        } as u32;
    machine.snapshot.next_start_allowed_milliseconds =
        now.saturating_add(restart_delay(machine.snapshot.consecutive_startup_crashes));
}
