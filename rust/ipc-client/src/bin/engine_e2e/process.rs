#![forbid(unsafe_code)]

//! Starts, watches and stops the engine under test.

use super::*;

pub(super) struct TestEnvironment {
    pub(super) generation: String,
    pub(super) namespace: String,
    pub(super) user_data_root: PathBuf,
}

pub(super) fn valid_stage_generation(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

pub(super) fn stage_generation_from_engine_path(engine: &Path) -> Option<String> {
    let file_name = engine.file_name()?.to_str()?;
    if !file_name.eq_ignore_ascii_case("fcitx5-engine.exe") {
        return None;
    }
    let bin_dir = engine.parent()?;
    if !bin_dir.file_name()?.to_str()?.eq_ignore_ascii_case("bin") {
        return None;
    }
    let generation_dir = bin_dir.parent()?;
    let generation = generation_dir.file_name()?.to_str()?;
    if !valid_stage_generation(generation) {
        return None;
    }
    if !generation_dir
        .parent()?
        .file_name()?
        .to_str()?
        .eq_ignore_ascii_case("runtime")
    {
        return None;
    }
    Some(generation.to_owned())
}

pub(super) fn bind_test_environment(engine: &Path) -> Result<TestEnvironment, String> {
    let generation = stage_generation_from_engine_path(engine).ok_or_else(|| {
        "tested engine is not under runtime/<generation>/bin/fcitx5-engine.exe".to_owned()
    })?;
    env::set_var("FCITX5_RELEASE_GENERATION", &generation);

    let namespace = env::var("FCITX5_TEST_NAMESPACE")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("engine-e2e-{}", std::process::id()));
    env::set_var("FCITX5_TEST_NAMESPACE", &namespace);

    let user_data_root = if let Some(root) =
        env::var_os("FCITX_USER_DATA_ROOT").filter(|value| !value.is_empty())
    {
        PathBuf::from(root)
    } else {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| format!("system clock before Unix epoch: {error}"))?
            .as_nanos();
        let root =
            env::temp_dir().join(format!("fcitx5-engine-e2e-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(&root)
            .map_err(|error| format!("create isolated engine user data root failed: {error}"))?;
        env::set_var("FCITX_USER_DATA_ROOT", &root);
        root
    };

    Ok(TestEnvironment {
        generation,
        namespace,
        user_data_root,
    })
}

/// A spawned real-engine process plus its ready/stop kernel events, mirroring
/// the C++ `Process` RAII (signal stop on drop, wait, then terminate).
pub(super) struct EngineProcess {
    pub(super) child: Child,
    pub(super) stop: Option<NamedEvent>,
}

pub(super) fn identity_security() -> Result<CurrentUserRuntimeIdentity, String> {
    CurrentUserRuntimeIdentity::current()
        .ok_or_else(|| "current user runtime identity could not be resolved".to_owned())
}

pub(super) fn start_engine(
    engine: &Path,
    sequence: u32,
    safe_mode: bool,
    test_clients: u32,
    stderr_file: Option<File>,
) -> Result<EngineProcess, String> {
    let identity = identity_security()?;
    let security = identity
        .security_attributes()
        .ok_or_else(|| "security attributes unavailable".to_owned())?;
    let pid = std::process::id();
    let ready_name = OsString::from(format!(
        "Local\\Fcitx5WindowsNext.RealEngine.Ready.{pid}.{sequence}"
    ));
    let ready = NamedEvent::create(&ready_name, &security)
        .map_err(|error| format!("create ready event failed: {error}"))?;
    let stop = if test_clients == 0 {
        let stop_name = OsString::from(format!(
            "Local\\Fcitx5WindowsNext.RealEngine.Stop.{pid}.{sequence}"
        ));
        Some(
            NamedEvent::create(&stop_name, &security)
                .map_err(|error| format!("create stop event failed: {error}"))?,
        )
    } else {
        None
    };

    use std::os::windows::process::CommandExt;
    let mut command = Command::new(engine);
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    if test_clients == 0 {
        let stop_name = OsString::from(format!(
            "Local\\Fcitx5WindowsNext.RealEngine.Stop.{pid}.{sequence}"
        ));
        command.arg("--stop-event").arg(stop_name);
    } else {
        command.arg("--test-clients").arg(test_clients.to_string());
    }
    command.arg("--ready-event").arg(ready_name);
    if safe_mode {
        command.arg("--safe-mode");
    }
    if let Some(stderr) = stderr_file {
        command.stderr(stderr);
    }
    let child = command
        .spawn()
        .map_err(|error| format!("real engine creation failed: {error}"))?;

    let mut engine = EngineProcess { child, stop };
    let deadline = deadline_after(30_000);
    while !ready.is_signaled() && deadline_has_time_remaining(deadline) {
        if engine.exited() {
            return Err("real engine exited before signalling readiness".to_owned());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    if !ready.is_signaled() {
        return Err("real engine readiness timed out".to_owned());
    }
    Ok(engine)
}

impl EngineProcess {
    pub(super) fn exited(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }

    pub(super) fn request_stop(&self) {
        if let Some(stop) = &self.stop {
            let _ = stop.signal();
        }
    }

    /// Waits up to `timeout` for a clean exit (signal stop first when a stop
    /// event exists). Kills on timeout. Returns the exit success.
    pub(super) fn stop_and_wait(&mut self, timeout: Duration) -> bool {
        self.request_stop();
        let deadline = Instant::now() + timeout;
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => return status.success(),
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Ok(None) | Err(_) => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    return false;
                }
            }
        }
    }
}

/// Mirrors the C++ engine-start + idle-settle probe: waits for a steady idle
/// (a 100 ms window with <= 5 ms process CPU), rejects busy-loop engines, and
/// samples private memory.
pub(super) fn start_and_settle(
    engine: &Path,
    sequence: u32,
    safe_mode: bool,
    test_clients: u32,
    stderr_file: Option<File>,
    first_run_rime: bool,
) -> Result<EngineProcess, String> {
    let mut process = start_engine(engine, sequence, safe_mode, test_clients, stderr_file)?;
    let startup = Instant::now();
    let pid = process.child.id();
    let required_quiet = if first_run_rime { 20 } else { 3 };
    let maximum_samples = if first_run_rime { 1_200 } else { 300 };
    let mut quiet = 0_u32;
    let initial = process_cpu_time_100ns(pid).ok_or("initial cpu query failed")?;
    let settle_begin = Instant::now();
    let mut peak_cpu = 0_u64;
    let mut total_cpu = 0_u64;
    let mut sampled = 0_u32;
    let mut busy = 0_u32;
    let mut last_kernel = initial.0;
    let mut last_user = initial.1;
    for _ in 0..maximum_samples {
        std::thread::sleep(Duration::from_millis(100));
        if process.exited() {
            return Err("engine exited during idle settle".to_owned());
        }
        let Some(current) = process_cpu_time_100ns(pid) else {
            return Err("engine cpu query failed during idle settle".to_owned());
        };
        let cpu_100ns = (current.0 - last_kernel) + (current.1 - last_user);
        peak_cpu = peak_cpu.max(cpu_100ns);
        total_cpu += cpu_100ns;
        sampled += 1;
        if cpu_100ns > 50_000 {
            busy += 1;
        }
        quiet = if cpu_100ns <= 50_000 { quiet + 1 } else { 0 };
        last_kernel = current.0;
        last_user = current.1;
        if quiet >= required_quiet {
            break;
        }
    }
    if quiet < required_quiet {
        return Err(format!(
            "engine did not reach a steady idle state peak-cpu-us={} avg-cpu-us={} busy-windows={}/{}",
            peak_cpu / 10,
            if sampled == 0 { 0 } else { total_cpu / u64::from(sampled) / 10 },
            busy,
            sampled
        ));
    }
    let settle = settle_begin.elapsed();
    let private_kib = process_private_usage_bytes(pid).unwrap_or(0) / 1024;
    // 1 s idle CPU cap: <= 50 ms of process CPU in that second.
    std::thread::sleep(Duration::from_millis(1000));
    let Some(after) = process_cpu_time_100ns(pid) else {
        return Err("engine cpu query after settle failed".to_owned());
    };
    let idle_cpu_100ns = (after.0 - last_kernel) + (after.1 - last_user);
    if idle_cpu_100ns > 500_000 {
        return Err(format!(
            "engine idle CPU exceeded 50 ms per second: {} us",
            idle_cpu_100ns / 10
        ));
    }
    println!(
        "engine-startup-ms={} idle-cpu-us={} settle-ms={} private-kib={}",
        startup.elapsed().as_millis(),
        idle_cpu_100ns / 10,
        settle.as_millis(),
        private_kib
    );
    Ok(process)
}

pub(super) fn utf8(value: &[u8]) -> String {
    String::from_utf8_lossy(value).into_owned()
}

pub(super) fn local_engine_pipe(identity: &CurrentUserRuntimeIdentity) -> Result<OsString, String> {
    let generation = current_runtime_generation_for_current_process();
    identity
        .local_endpoint_name(&generation, "engine")
        .ok_or_else(|| "engine endpoint name unavailable".to_owned())
}

pub(super) fn connect_engine(
    identity: &CurrentUserRuntimeIdentity,
    engine_path: &Path,
) -> Result<EngineClient, String> {
    let pipe = local_engine_pipe(identity)?;
    EngineClient::new(pipe, engine_path.to_path_buf())
        .ok_or_else(|| "engine client could not be created".to_owned())
}
