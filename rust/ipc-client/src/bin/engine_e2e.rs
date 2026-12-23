#![forbid(unsafe_code)]

//! Real-Fcitx engine E2E acceptance harness — Rust port of the deleted C++
//! `fcitx_engine_integration_test.cpp` (078 engine-E2E slice).
//!
//! This is the retained final *mixed-binary* E2E: it drives the REAL shipping
//! `fcitx5-engine.exe` (C++ Fcitx core/addons) and the REAL `fcitx5-ui.exe`
//! (C++ renderer host) through the frozen named-pipe protocol using the Safe
//! Rust [`fcitx5_ipc_client::EngineClient`]. Every scenario and assertion of
//! the deleted C++ acceptance is preserved verbatim in behaviour; the release
//! gate in `tools/test-fcitx.ps1` invokes this binary exactly as it invoked
//! the C++ one.
//!
//! Scenarios (single flag each, plus the shared baseline flow):
//! * baseline                 — pinyin key drive, candidate UI select, navigation
//! * `--safe-mode`            — engine started in safe mode
//! * `--first-run-rime`       — Rime first context isolation
//! * `--rime-lua`             — Rime Lua translator probe candidate (implies rime)
//! * `--rime-scroll`          — Rime under the scroll layout (page size 5): the
//!   whole candidate list is published and paging moves the highlight through it
//! * `--typing-fuzz`          — reconnect + 4000-iteration stateful typing fuzz
//! * `--chttrans`             — Ctrl+Shift+F toggle, pinyin "shu", 書 commit
//! * `--i18n`                 — Settings language zh-CN: option pages and addon
//!   names come back in Chinese, and Rime's data directories resolve
//! * `--hangul`               — the installed Hangul plugin package is loaded and,
//!   as the profile's default input method, composes "gks" into 한
//! * `--default-switch`       — a window switched to English by the Shift hotkey
//!   takes the new default input method as soon as Settings changes it
//! * `--running-engine`       — types through an engine something else started:
//!   one with standard rights from an elevated app, or the emulated x64 engine
//!   from an ARM64 app
//! * `--safe-mode-fallback`   — a profile whose only input method is Rime still
//!   starts in Safe Mode (no Rime addon) and types with Pinyin
// 084: per-site SAFETY documentation is enforced by clippy; keep it green.
#![warn(clippy::undocumented_unsafe_blocks)]

use std::collections::HashMap;
use std::env;
use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fcitx5_ipc_client::{EngineClient, KeyOutcome};
use fcitx5_windows_common_core::{
    current_runtime_generation_for_current_process, deadline_after, deadline_has_time_remaining,
    process_cpu_time_100ns, process_private_usage_bytes, CurrentUserRuntimeIdentity, NamedEvent,
};

// Flat protocol-core key flag and budget constants (mirrors the C++ test).
const KEY_FLAG_SHIFT: u32 = 1 << 0;
const KEY_FLAG_CONTROL: u32 = 1 << 1;
const KEY_FLAG_RELEASE: u32 = 1 << 4;
const MAX_PREEDIT_UTF8: usize = 16 * 1024;
const MAX_COMMIT_UTF8: usize = 16 * 1024;
const MAX_CANDIDATES: usize = 128;

const VK_SPACE: u32 = 0x20;
const VK_BACK: u32 = 0x08;
const VK_RETURN: u32 = 0x0D;
const VK_ESCAPE: u32 = 0x1B;
const VK_LEFT: u32 = 0x25;
const VK_RIGHT: u32 = 0x27;
const VK_UP: u32 = 0x26;
const VK_DOWN: u32 = 0x28;
const VK_PRIOR: u32 = 0x21;
const VK_NEXT: u32 = 0x22;
const VK_OEM_1: u32 = 0xBA; // ';'
const VK_OEM_3: u32 = 0xC0; // '`'
const VK_OEM_7: u32 = 0xDE; // '\''
const VK_OEM_PERIOD: u32 = 0xBE;
const VK_SHIFT: u32 = 0x10;

#[derive(Default)]
struct Flags {
    safe_mode: bool,
    first_run_rime: bool,
    rime_lua: bool,
    rime_default_schema: bool,
    rime_scroll: bool,
    typing_fuzz: bool,
    chttrans: bool,
    i18n: bool,
    hangul: bool,
    default_switch: bool,
    input_method_release: bool,
    safe_mode_fallback: bool,
    running_engine: bool,
}

fn parse_flags(arguments: &[String]) -> Option<Flags> {
    let mut flags = Flags::default();
    for argument in arguments {
        match argument.as_str() {
            "--safe-mode" => flags.safe_mode = true,
            "--first-run-rime" => flags.first_run_rime = true,
            "--rime-lua" => {
                flags.first_run_rime = true;
                flags.rime_lua = true;
            }
            "--rime-scroll" => {
                flags.first_run_rime = true;
                flags.rime_scroll = true;
            }
            "--typing-fuzz" => flags.typing_fuzz = true,
            "--chttrans" => flags.chttrans = true,
            "--i18n" => flags.i18n = true,
            "--hangul" => flags.hangul = true,
            "--default-switch" => flags.default_switch = true,
            "--rime-default-schema" => flags.rime_default_schema = true,
            "--input-method-release" => flags.input_method_release = true,
            "--safe-mode-fallback" => flags.safe_mode_fallback = true,
            "--running-engine" => flags.running_engine = true,
            _ => return None,
        }
    }
    if flags.safe_mode && flags.first_run_rime
        || flags.i18n && (flags.safe_mode || flags.first_run_rime)
        || flags.hangul && (flags.safe_mode || flags.first_run_rime || flags.i18n)
        || flags.default_switch
            && (flags.safe_mode || flags.first_run_rime || flags.i18n || flags.hangul)
        || (flags.safe_mode_fallback || flags.running_engine)
            && (flags.safe_mode
                || flags.first_run_rime
                || flags.i18n
                || flags.hangul
                || flags.default_switch)
    {
        return None;
    }
    Some(flags)
}

struct TestEnvironment {
    generation: String,
    namespace: String,
    user_data_root: PathBuf,
}

fn valid_stage_generation(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

fn stage_generation_from_engine_path(engine: &Path) -> Option<String> {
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

fn bind_test_environment(engine: &Path) -> Result<TestEnvironment, String> {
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
struct EngineProcess {
    child: Child,
    stop: Option<NamedEvent>,
}

fn identity_security() -> Result<CurrentUserRuntimeIdentity, String> {
    CurrentUserRuntimeIdentity::current()
        .ok_or_else(|| "current user runtime identity could not be resolved".to_owned())
}

fn start_engine(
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
    fn exited(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }

    fn request_stop(&self) {
        if let Some(stop) = &self.stop {
            let _ = stop.signal();
        }
    }

    /// Waits up to `timeout` for a clean exit (signal stop first when a stop
    /// event exists). Kills on timeout. Returns the exit success.
    fn stop_and_wait(&mut self, timeout: Duration) -> bool {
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
fn start_and_settle(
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

fn utf8(value: &[u8]) -> String {
    String::from_utf8_lossy(value).into_owned()
}

fn local_engine_pipe(identity: &CurrentUserRuntimeIdentity) -> Result<OsString, String> {
    let generation = current_runtime_generation_for_current_process();
    identity
        .local_endpoint_name(&generation, "engine")
        .ok_or_else(|| "engine endpoint name unavailable".to_owned())
}

fn connect_engine(
    identity: &CurrentUserRuntimeIdentity,
    engine_path: &Path,
) -> Result<EngineClient, String> {
    let pipe = local_engine_pipe(identity)?;
    EngineClient::new(pipe, engine_path.to_path_buf())
        .ok_or_else(|| "engine client could not be created".to_owned())
}

/// The shared baseline flow every scenario runs first (C++ order preserved).
fn run_baseline(client: &mut EngineClient, engine_path: &Path) -> Result<(), String> {
    let context_id = 0x3141_5926_u64;
    let first = client
        .process_key(context_id, b'N' as u32, 0, 0)
        .ok_or("first pinyin key transport failed")?;
    if !first.handled || first.preedit != b"n" || !first.commit.is_empty() {
        return Err(format!(
            "first pinyin key failed: handled={} preedit={} commit={}",
            first.handled,
            utf8(&first.preedit),
            utf8(&first.commit)
        ));
    }
    let second = client
        .process_key(context_id, b'I' as u32, 0, 0)
        .ok_or("second pinyin key transport failed")?;
    if !second.handled
        || second.preedit != b"ni"
        || !second.commit.is_empty()
        || second.candidates.is_empty()
        || second.candidate_visibility != 1
    {
        return Err(format!(
            "second pinyin key failed: preedit={} candidates={} visibility={}",
            utf8(&second.preedit),
            second.candidates.len(),
            second.candidate_visibility
        ));
    }
    let commit = client
        .process_key(context_id, VK_SPACE, 0, 0)
        .ok_or("pinyin commit transport failed")?;
    if !commit.handled || commit.commit.is_empty() || !commit.preedit.is_empty() {
        return Err(format!(
            "pinyin commit failed: commit={} preedit={}",
            utf8(&commit.commit),
            utf8(&commit.preedit)
        ));
    }
    run_candidate_ui_and_navigation(client, engine_path)?;
    Ok(())
}

/// Candidate UI cross-process select + state poll + navigation keys.
fn run_candidate_ui_and_navigation(
    client: &mut EngineClient,
    engine_path: &Path,
) -> Result<(), String> {
    let candidate_context = 0x4341_4E44_4944_4154_u64;
    client
        .process_key(candidate_context, b'N' as u32, 0, 0)
        .ok_or("candidate setup N transport failed")?;
    let i = client
        .process_key(candidate_context, b'I' as u32, 0, 0)
        .ok_or("candidate setup I transport failed")?;
    if i.candidates.is_empty() || i.composition_id == 0 || i.revision == 0 {
        return Err("candidate selection setup failed".to_owned());
    }
    let engine_epoch = i.engine_epoch;
    let composition_id = i.composition_id;
    let revision = i.revision;
    let candidate_id = i.candidates[0].id;

    // The real fcitx5-ui.exe selects the candidate through the Rust opaque
    // candidate-select client; the engine then signals the UI notification
    // event (candidate-{pid}) that this harness waits on.
    let identity = identity_security()?;
    let generation = current_runtime_generation_for_current_process();
    let notification_name = identity
        .local_object_name(&generation, &format!("candidate-{}", std::process::id()))
        .ok_or("notification object name unavailable")?;
    let security = identity
        .security_attributes()
        .ok_or("security attributes unavailable")?;
    let notification = NamedEvent::create(&notification_name, &security)
        .map_err(|error| format!("create notification event failed: {error}"))?;

    let ui = engine_path
        .parent()
        .map(|directory| directory.join("fcitx5-ui.exe"))
        .ok_or("engine parent directory unavailable")?;
    use std::os::windows::process::CommandExt;
    let mut ui_child = Command::new(&ui)
        .arg("--candidate-select-test")
        .arg(engine_path)
        .arg(std::process::id().to_string())
        .arg(engine_epoch.to_string())
        .arg(candidate_context.to_string())
        .arg(composition_id.to_string())
        .arg(revision.to_string())
        .arg(candidate_id.to_string())
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|error| format!("ui spawn failed: {error}"))?;
    let ui_exit_ok = ui_child
        .wait()
        .map_err(|error| format!("ui wait failed: {error}"))?
        .success();
    let notified = {
        let deadline = deadline_after(2_000);
        while !notification.is_signaled() && deadline_has_time_remaining(deadline) {
            std::thread::sleep(Duration::from_millis(5));
        }
        notification.is_signaled()
    };
    if !ui_exit_ok || !notified {
        return Err(
            "semantic candidate selection did not commit through Engine and TSF state".to_owned(),
        );
    }
    let polled = client
        .poll_state(candidate_context)
        .ok_or("candidate poll state failed")?;
    if polled.commit.is_empty() || !polled.preedit.is_empty() {
        return Err("polled candidate commit missing".to_owned());
    }

    // A game that draws the list itself chooses in its own process.
    let own_context = 0x4F57_4E4C_4953_5454_u64;
    client
        .process_key(own_context, b'N' as u32, 0, 0)
        .ok_or("own list N transport failed")?;
    let own = client
        .process_key(own_context, b'I' as u32, 0, 0)
        .ok_or("own list I transport failed")?;
    let wanted = own
        .candidates
        .get(1)
        .ok_or("own list shows no second candidate")?;
    if !client.select_candidate(own_context, wanted.id) {
        return Err("the engine refused an app's choice in its own list".to_owned());
    }
    let chosen = client
        .poll_state(own_context)
        .ok_or("own list poll state failed")?;
    if chosen.commit != wanted.text_utf8 {
        return Err(format!(
            "the app's own list committed {} instead of {}",
            utf8(&chosen.commit),
            utf8(&wanted.text_utf8)
        ));
    }

    let nav_context = 0x4E41_5649_4741_5445_u64;
    let type_ni = |client: &mut EngineClient| -> Result<KeyOutcome, String> {
        client
            .process_key(nav_context, b'N' as u32, 0, 0)
            .ok_or_else(|| "nav N transport failed".to_owned())?;
        client
            .process_key(nav_context, b'I' as u32, 0, 0)
            .ok_or_else(|| "nav I transport failed".to_owned())
    };
    let ni = type_ni(client)?;
    if !ni.handled || ni.candidates.len() < 3 || ni.selected_candidate == u32::MAX {
        return Err("navigation setup failed (need >= 3 candidates)".to_owned());
    }
    let second_candidate = ni.candidates[1].text_utf8.clone();
    let number_two = client
        .process_key(nav_context, b'2' as u32, 0, 0)
        .ok_or("number 2 transport failed")?;
    if !number_two.handled || number_two.commit != second_candidate {
        return Err("number 2 committed a candidate other than its label".to_owned());
    }
    let ni = type_ni(client)?;
    if !ni.handled || ni.candidates.len() < 2 {
        return Err(format!(
            "semicolon setup failed: preedit={} candidates={}",
            utf8(&ni.preedit),
            ni.candidates.len()
        ));
    }
    let semicolon_candidate = ni.candidates[1].text_utf8.clone();
    let semicolon = client
        .process_key(nav_context, VK_OEM_1, 0, 0)
        .ok_or("semicolon transport failed")?;
    if !semicolon.handled || semicolon.commit != semicolon_candidate {
        return Err("semicolon did not select the 2nd candidate".to_owned());
    }
    let ni = type_ni(client)?;
    if !ni.handled {
        return Err("apostrophe setup failed".to_owned());
    }
    let apostrophe = client
        .process_key(nav_context, VK_OEM_7, 0, 0)
        .ok_or("apostrophe transport failed")?;
    if !apostrophe.handled || apostrophe.commit.is_empty() {
        return Err("apostrophe did not select the 3rd candidate".to_owned());
    }
    let ni = type_ni(client)?;
    if !ni.handled
        || ni.selected_candidate == u32::MAX
        || ni.selected_candidate as usize + 1 >= ni.candidates.len()
    {
        return Err("left/right setup failed".to_owned());
    }
    let focus_before = ni.selected_candidate;
    let right = client
        .process_key(nav_context, VK_RIGHT, 0, 0)
        .ok_or("right transport failed")?;
    if !right.handled
        || !right.commit.is_empty()
        || right.selected_candidate == focus_before
        || right.selected_candidate as usize >= right.candidates.len()
    {
        return Err(format!(
            "Right did not advance the highlight without committing: {} -> {} commit={}",
            focus_before,
            right.selected_candidate,
            utf8(&right.commit)
        ));
    }
    let focus_after_right = right.selected_candidate;
    let left = client
        .process_key(nav_context, VK_LEFT, 0, 0)
        .ok_or("left transport failed")?;
    if !left.handled || !left.commit.is_empty() || left.selected_candidate != focus_before {
        return Err("Left did not restore the highlight without committing".to_owned());
    }
    let right_again = client
        .process_key(nav_context, VK_RIGHT, 0, 0)
        .ok_or("right-again transport failed")?;
    if !right_again.handled
        || right_again.selected_candidate != focus_after_right
        || right_again.selected_candidate as usize >= right_again.candidates.len()
    {
        return Err("Right did not prepare an Enter-selectable highlight".to_owned());
    }
    let highlighted = right_again.candidates[right_again.selected_candidate as usize]
        .text_utf8
        .clone();
    let enter = client
        .process_key(nav_context, VK_RETURN, 0, 0)
        .ok_or("enter transport failed")?;
    if !enter.handled || enter.commit != highlighted || !enter.preedit.is_empty() {
        return Err("Enter committed a candidate other than the Left/Right highlight".to_owned());
    }
    Ok(())
}

/// Engine-side switch hotkeys through the routing layer (every scenario).
fn run_hotkeys(client: &mut EngineClient) -> Result<(), String> {
    let hotkey_context = 0x0048_4F54_4B45_5953_u64;
    let shift = KEY_FLAG_SHIFT;
    let shift_release = shift | KEY_FLAG_RELEASE;
    // The default toggle is a Shift tap, which the TSF sends as a Shift press.
    let toggle = client
        .process_key(hotkey_context, VK_SHIFT, shift, 0)
        .ok_or("Shift toggle hotkey transport failed")?;
    if !toggle.handled {
        return Err("Shift toggle hotkey was not handled".to_owned());
    }
    let passthrough = client
        .process_key(hotkey_context, b'N' as u32, 0, 0)
        .ok_or("passthrough probe transport failed")?;
    if passthrough.handled || !passthrough.preedit.is_empty() {
        return Err(format!(
            "toggle did not reach keyboard passthrough: preedit={}",
            utf8(&passthrough.preedit)
        ));
    }
    let _ = client.process_key(hotkey_context, VK_SHIFT, shift_release, 0);
    let still_passthrough = client
        .process_key(hotkey_context, b'N' as u32, 0, 0)
        .ok_or("passthrough-after-release probe transport failed")?;
    if still_passthrough.handled {
        return Err("key-up of Shift changed the input method".to_owned());
    }
    let restore = client
        .process_key(hotkey_context, VK_SHIFT, shift, 0)
        .ok_or("Shift restore transport failed")?;
    if !restore.handled {
        return Err("Shift restore hotkey was not handled".to_owned());
    }
    let ctrl_shift = KEY_FLAG_CONTROL | KEY_FLAG_SHIFT;
    let next = client
        .process_key(hotkey_context, VK_SHIFT, ctrl_shift, 0)
        .ok_or("Ctrl+Shift next transport failed")?;
    if !next.handled {
        return Err(format!(
            "Ctrl+Shift next hotkey was not handled: handled={} preedit={} commit={} candidates={} selected={}",
            next.handled,
            utf8(&next.preedit),
            utf8(&next.commit),
            next.candidates.len(),
            next.selected_candidate
        ));
    }
    Ok(())
}

/// A Shift tap commits the typed letters and switches every window to English,
/// as Windows input methods do (Share Input State defaults to All).
fn run_shared_input_state(client: &mut EngineClient) -> Result<(), String> {
    let first = 0x5348_4152_4544_0001_u64;
    let second = 0x5348_4152_4544_0002_u64;
    let shift = KEY_FLAG_SHIFT;
    for key in [b'N' as u32, b'I' as u32] {
        let typed = client
            .process_key(first, key, 0, 0)
            .ok_or("shared state typing transport failed")?;
        if !typed.handled {
            return Err("shared state typing was not handled".to_owned());
        }
    }
    let toggle = client
        .process_key(first, VK_SHIFT, shift, 0)
        .ok_or("shared state toggle transport failed")?;
    if !toggle.handled || toggle.commit != b"ni" {
        return Err(format!(
            "Shift did not commit the typed letters: handled={} commit={}",
            toggle.handled,
            utf8(&toggle.commit)
        ));
    }
    let _ = client.process_key(first, VK_SHIFT, shift | KEY_FLAG_RELEASE, 0);
    let other = client
        .process_key(second, b'N' as u32, 0, 0)
        .ok_or("shared state probe transport failed")?;
    if other.handled || !other.preedit.is_empty() {
        return Err(format!(
            "another window did not share English mode: preedit={}",
            utf8(&other.preedit)
        ));
    }
    let restore = client
        .process_key(second, VK_SHIFT, shift, 0)
        .ok_or("shared state restore transport failed")?;
    if !restore.handled {
        return Err("Shift restore in another window was not handled".to_owned());
    }
    let _ = client.process_key(second, VK_SHIFT, shift | KEY_FLAG_RELEASE, 0);
    let back = client
        .process_key(first, b'N' as u32, 0, 0)
        .ok_or("shared state return transport failed")?;
    if back.preedit != b"n" {
        return Err(format!(
            "the first window did not share Chinese mode: preedit={}",
            utf8(&back.preedit)
        ));
    }
    let _ = client.process_key(first, VK_ESCAPE, 0, 0);
    Ok(())
}

fn run_context_isolation(client: &mut EngineClient, first_run_rime: bool) -> Result<(), String> {
    let context_id = 0x3141_5926_u64;
    let second_context = 0x2718_2818_u64;
    if first_run_rime {
        let h = client
            .process_key(context_id, b'H' as u32, 0, 0)
            .ok_or("rime first context transport failed")?;
        if h.preedit != b"h" {
            return Err(format!(
                "Rime first context start failed: {}",
                utf8(&h.preedit)
            ));
        }
        let n = client
            .process_key(second_context, b'N' as u32, 0, 0)
            .ok_or("rime second context transport failed")?;
        if n.preedit != b"n" {
            return Err(format!(
                "Rime second context start failed: {}",
                utf8(&n.preedit)
            ));
        }
        let back = client
            .process_key(context_id, VK_BACK, 0, 0)
            .ok_or("rime backspace transport failed")?;
        if !back.preedit.is_empty() {
            return Err(format!(
                "Rime first context clear failed: {}",
                utf8(&back.preedit)
            ));
        }
        if back.candidate_visibility != 0 {
            return Err(format!(
                "Rime first context candidate popup remained visible after Backspace: visibility={}",
                back.candidate_visibility
            ));
        }
        let resume = client
            .process_key(second_context, b'I' as u32, 0, 0)
            .ok_or("rime resume transport failed")?;
        if resume.preedit != b"i" {
            return Err(format!(
                "Rime second context resume failed: {}",
                utf8(&resume.preedit)
            ));
        }
    } else {
        let h = client
            .process_key(second_context, b'H' as u32, 0, 0)
            .ok_or("second context transport failed")?;
        if h.preedit != b"h" {
            return Err(format!(
                "second context did not start independently: preedit={}",
                utf8(&h.preedit)
            ));
        }
        let h1 = client
            .process_key(context_id, b'H' as u32, 0, 0)
            .ok_or("first context transport failed")?;
        if h1.preedit != b"h" {
            return Err(format!(
                "first context retained state from second context: preedit={} commit={}",
                utf8(&h1.preedit),
                utf8(&h1.commit)
            ));
        }
        let a2 = client
            .process_key(second_context, b'A' as u32, 0, 0)
            .ok_or("second context A transport failed")?;
        if a2.preedit != b"a" || a2.commit != b"h" {
            return Err(format!(
                "second context state was not preserved: preedit={} commit={}",
                utf8(&a2.preedit),
                utf8(&a2.commit)
            ));
        }
        let a1 = client
            .process_key(context_id, b'A' as u32, 0, 0)
            .ok_or("first context A transport failed")?;
        if a1.preedit != b"a" || a1.commit != b"h" {
            return Err("first context received state from second context".to_owned());
        }
    }
    Ok(())
}

fn run_rime_lua(client: &mut EngineClient) -> Result<(), String> {
    let lua_context = 0x1414_2135_u64;
    let mut probe = None;
    for key in [
        b'Z' as u32,
        b'Z' as u32,
        b'L' as u32,
        b'U' as u32,
        b'A' as u32,
    ] {
        let outcome = client
            .process_key(lua_context, key, 0, 0)
            .ok_or("Rime Lua probe input transport failed")?;
        if !outcome.handled {
            return Err("Rime Lua probe input failed".to_owned());
        }
        probe = Some(outcome);
    }
    let probe = probe.expect("five probe keys");
    let lua_index = probe
        .candidates
        .iter()
        .position(|candidate| candidate.text_utf8 == b"Lua Works");
    let Some(lua_index) = lua_index else {
        return Err("Rime Lua translator did not produce its probe candidate".to_owned());
    };
    if lua_index >= 9 {
        return Err("Rime Lua candidate index out of range".to_owned());
    }
    let select = client
        .process_key(lua_context, b'1' as u32 + lua_index as u32, 0, 0)
        .ok_or("Rime Lua select transport failed")?;
    if !select.handled || select.commit != b"Lua Works" {
        return Err(format!(
            "Rime Lua candidate did not commit: {}",
            utf8(&select.commit)
        ));
    }
    run_rime_schema_icon(client, lua_context)?;
    run_rime_leave_composition(client)
}

/// Waits until the indicator names `schema` as the scheme in use. Deploying
/// runs in the background, so a change may take a moment to show.
fn wait_for_rime_schema(
    client: &mut EngineClient,
    context: u64,
    schema: &str,
) -> Result<(), String> {
    let mut last = String::new();
    for _ in 0..60 {
        match client.status_area(context) {
            Ok(area) if area.sub_mode == schema => return Ok(()),
            Ok(area) => last = area.sub_mode,
            Err(step) => last = step.to_owned(),
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(format!(
        "Rime did not switch to {schema:?}; it reports {last:?}"
    ))
}

/// A scheme picked from the Ctrl+` menu stays in use, but choosing the default
/// scheme in Settings switches back to it at once.
fn run_rime_default_schema(client: &mut EngineClient) -> Result<(), String> {
    let context = 0x1414_2137_u64;
    let menu = client
        .process_key(context, VK_OEM_3, KEY_FLAG_CONTROL, 0)
        .ok_or("Rime scheme menu transport failed")?;
    let Some(index) = menu
        .candidates
        .iter()
        .position(|candidate| candidate.text_utf8 == b"Second probe")
    else {
        let shown: Vec<String> = menu
            .candidates
            .iter()
            .map(|candidate| utf8(&candidate.text_utf8).to_string())
            .collect();
        return Err(format!(
            "Rime scheme menu lacks the second scheme: {shown:?}"
        ));
    };
    client
        .process_key(context, b'1' as u32 + index as u32, 0, 0)
        .ok_or("Rime scheme choice transport failed")?;
    wait_for_rime_schema(client, context, "Second probe")?;
    client
        .config(
            fcitx5_protocol_core::ConfigOperation::Set,
            "fcitx://config/windows/rime/default",
            "",
        )
        .ok_or("the engine refused to use the default Rime scheme")?;
    wait_for_rime_schema(client, context, "Lua probe")
}

fn run_rime_default_schema_main(engine_path: &Path) -> Result<(), String> {
    let mut process = start_and_settle(engine_path, 1, false, 0, None, true)?;
    let identity = identity_security()?;
    let mut client = connect_engine(&identity, engine_path)?;
    let result = run_rime_default_schema(&mut client);
    client.close();
    if !process.stop_and_wait(Duration::from_secs(5)) && result.is_ok() {
        return Err("real engine did not stop after the default scheme check".to_owned());
    }
    result
}

/// The fixture schema names an icon the way Weasel schemas do; the engine
/// must hand the indicator that file. The engine reads schema files in the
/// background, so the icon may take a moment to appear.
fn run_rime_schema_icon(client: &mut EngineClient, context: u64) -> Result<(), String> {
    let mut last = String::new();
    for _ in 0..12 {
        let asked = std::time::Instant::now();
        let area = match client.status_area(context) {
            Ok(area) => area,
            Err(step) => {
                last = format!("{step} after {} ms", asked.elapsed().as_millis());
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
        };
        if area.input_method_id != "rime" {
            return Err(format!(
                "Rime status area names another input method: {}",
                area.input_method_id
            ));
        }
        let icon = Path::new(&area.icon);
        if icon.is_absolute()
            && icon.file_name().and_then(|name| name.to_str()) == Some("lua_probe.ico")
            && icon.is_file()
        {
            return Ok(());
        }
        last = format!("icon={:?} mode={:?}", area.icon, area.sub_mode);
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(format!("Rime schema icon was not reported: {last}"))
}

/// In Rime, Enter and a Shift tap must both end the composition and commit
/// the typed letters, as they do with Fcitx's own pinyin.
fn run_rime_leave_composition(client: &mut EngineClient) -> Result<(), String> {
    let context = 0x1414_2136_u64;
    let type_ni = |client: &mut EngineClient, step: &str| -> Result<(), String> {
        let mut last = None;
        for key in [b'N' as u32, b'I' as u32] {
            last = client.process_key(context, key, 0, 0);
        }
        let last = last.ok_or(format!("Rime {step} typing transport failed"))?;
        if !last.handled || last.preedit.is_empty() {
            return Err(format!(
                "Rime {step} typing did not compose: handled={} preedit={}",
                last.handled,
                utf8(&last.preedit)
            ));
        }
        Ok(())
    };
    type_ni(client, "Enter")?;
    let enter = client
        .process_key(context, VK_RETURN, 0, 0)
        .ok_or("Rime Enter transport failed")?;
    if !enter.handled || enter.commit != b"ni" || !enter.preedit.is_empty() {
        return Err(format!(
            "Rime Enter did not commit the typed letters: handled={} commit={} preedit={}",
            enter.handled,
            utf8(&enter.commit),
            utf8(&enter.preedit)
        ));
    }
    type_ni(client, "Shift")?;
    let shift = client
        .process_key(context, VK_SHIFT, KEY_FLAG_SHIFT, 0)
        .ok_or("Rime Shift transport failed")?;
    let release = client
        .process_key(context, VK_SHIFT, KEY_FLAG_SHIFT | KEY_FLAG_RELEASE, 0)
        .ok_or("Rime Shift release transport failed")?;
    let committed = [shift.commit.as_slice(), release.commit.as_slice()].concat();
    if committed != b"ni" || !release.preedit.is_empty() {
        return Err(format!(
            "Rime Shift did not commit the typed letters: press handled={} commit={} preedit={}; release handled={} commit={} preedit={}",
            shift.handled,
            utf8(&shift.commit),
            utf8(&shift.preedit),
            release.handled,
            utf8(&release.commit),
            utf8(&release.preedit)
        ));
    }
    // Back to Chinese for whatever runs next.
    let _ = client.process_key(context, VK_SHIFT, KEY_FLAG_SHIFT, 0);
    let _ = client.process_key(context, VK_SHIFT, KEY_FLAG_SHIFT | KEY_FLAG_RELEASE, 0);
    Ok(())
}

/// Rime reports no candidate total, so the engine counts its candidates ahead
/// in scroll mode. The test profile sets the scroll layout with page size 5.
fn run_rime_scroll(client: &mut EngineClient) -> Result<(), String> {
    const PAGE_SIZE: usize = 5;
    let scroll_context = 0x5343_524F_4C4C_u64;
    let mut typed = None;
    for key in [b'S' as u32, b'H' as u32, b'I' as u32] {
        let outcome = client
            .process_key(scroll_context, key, 0, 0)
            .ok_or("Rime scroll input transport failed")?;
        if !outcome.handled {
            return Err("Rime scroll input was not handled".to_owned());
        }
        typed = Some(outcome);
    }
    let typed = typed.expect("three scroll keys");
    if typed.candidates.len() <= 2 * PAGE_SIZE {
        return Err(format!(
            "Rime scroll mode published {} candidates, not the whole list",
            typed.candidates.len()
        ));
    }
    let next = client
        .process_key(scroll_context, VK_OEM_PERIOD, 0, 0)
        .ok_or("Rime scroll page key transport failed")?;
    if !next.handled
        || !next.commit.is_empty()
        || next.selected_candidate as usize != PAGE_SIZE
        || next.candidates.len() != typed.candidates.len()
    {
        return Err(format!(
            "Rime scroll page key did not move the highlight to the next column: selected={} candidates={} commit={}",
            next.selected_candidate,
            next.candidates.len(),
            utf8(&next.commit)
        ));
    }
    let expected = next.candidates[PAGE_SIZE].text_utf8.clone();
    let commit = client
        .process_key(scroll_context, VK_SPACE, 0, 0)
        .ok_or("Rime scroll commit transport failed")?;
    if !commit.handled || commit.commit != expected || !commit.preedit.is_empty() {
        return Err(format!(
            "Rime scroll Space committed {} instead of {}",
            utf8(&commit.commit),
            utf8(&expected)
        ));
    }
    Ok(())
}

fn run_typing_fuzz_reconnect(
    identity: &CurrentUserRuntimeIdentity,
    engine_path: &Path,
) -> Result<(), String> {
    let reconnect_context = 0x4242_4242_u64;
    {
        let mut abandoned = connect_engine(identity, engine_path)?;
        let h = abandoned
            .process_key(reconnect_context, b'H' as u32, 0, 0)
            .ok_or("disconnect recovery setup transport failed")?;
        if h.preedit != b"h" {
            return Err("disconnect recovery setup failed".to_owned());
        }
        // Drop: the pipe closes, the engine keeps the context alive.
    }
    let mut recovered = connect_engine(identity, engine_path)?;
    let n = recovered
        .process_key(reconnect_context, b'N' as u32, 0, 0)
        .ok_or("same-epoch reconnect transport failed")?;
    if n.preedit != b"n" {
        return Err(format!(
            "same-epoch reconnect retained stale composition: {}",
            utf8(&n.preedit)
        ));
    }
    recovered.close();
    Ok(())
}

/// Minimal reproducible MT19937-64 (matches std::mt19937_64 so the typing-fuzz
/// key stream is byte-identical to the C++ corpus).
struct Mt19937_64 {
    state: [u64; 312],
    index: usize,
}

impl Mt19937_64 {
    fn new(seed: u64) -> Self {
        let mut state = [0_u64; 312];
        state[0] = seed;
        for i in 1..312 {
            state[i] = 6_364_136_223_846_793_005_u64
                .wrapping_mul(state[i - 1] ^ (state[i - 1] >> 62))
                + i as u64;
        }
        Mt19937_64 { state, index: 312 }
    }

    fn next_u64(&mut self) -> u64 {
        const LOWER_MASK: u64 = (1 << 31) - 1;
        const UPPER_MASK: u64 = !LOWER_MASK;
        if self.index >= 312 {
            for i in 0..312 {
                let y = (self.state[i] & UPPER_MASK) | (self.state[(i + 1) % 312] & LOWER_MASK);
                let x = (self.state[(i + 397) % 312] ^ (y >> 1))
                    ^ if y & 1 != 0 { 0xB502_6F5A_A966_19E9 } else { 0 };
                self.state[i] = x;
            }
            self.index = 0;
        }
        let mut y = self.state[self.index];
        self.index += 1;
        y ^= (y >> 29) & 0x5555_5555_5555_5555;
        y ^= (y << 17) & 0x71D6_7FFF_ED60_0600;
        y ^= (y << 37) & 0xFFF7_EEE0_0000_0000;
        y ^= y >> 43;
        y
    }
}

fn run_typing_fuzz(client: &mut EngineClient) -> Result<(), String> {
    const COMMON_KEYS: [u32; 48] = [
        b'A' as u32,
        b'B' as u32,
        b'C' as u32,
        b'D' as u32,
        b'E' as u32,
        b'F' as u32,
        b'G' as u32,
        b'H' as u32,
        b'I' as u32,
        b'J' as u32,
        b'K' as u32,
        b'L' as u32,
        b'M' as u32,
        b'N' as u32,
        b'O' as u32,
        b'P' as u32,
        b'Q' as u32,
        b'R' as u32,
        b'S' as u32,
        b'T' as u32,
        b'U' as u32,
        b'V' as u32,
        b'W' as u32,
        b'X' as u32,
        b'Y' as u32,
        b'Z' as u32,
        b'0' as u32,
        b'1' as u32,
        b'2' as u32,
        b'3' as u32,
        b'4' as u32,
        b'5' as u32,
        b'6' as u32,
        b'7' as u32,
        b'8' as u32,
        b'9' as u32,
        VK_SPACE,
        VK_BACK,
        VK_RETURN,
        VK_ESCAPE,
        VK_LEFT,
        VK_RIGHT,
        VK_UP,
        VK_DOWN,
        VK_PRIOR,
        VK_NEXT,
        0,
        u32::MAX,
    ];
    const LONG_STRING_ROUNDS: u32 = 300;
    const LONG_STRING_CONTEXT: u64 = 0x4841_4841;
    const LONG_STRING_KEYS: [u32; 3] = [b'H' as u32, b'A' as u32, VK_SPACE];
    let mut latencies = Vec::with_capacity(LONG_STRING_ROUNDS as usize * 3);
    for round in 0..LONG_STRING_ROUNDS {
        let mut outcome = None;
        for &key in &LONG_STRING_KEYS {
            let start = Instant::now();
            let current = client
                .process_key(LONG_STRING_CONTEXT, key, 0, 0)
                .ok_or_else(|| {
                    format!("continuous ha typing smoke failed at round {round} key=0x{key:x}")
                })?;
            latencies.push(start.elapsed().as_micros() as i64);
            outcome = Some(current);
        }
        let round_end = outcome.expect("three keys per round");
        if round_end.commit.is_empty() || !round_end.preedit.is_empty() {
            return Err(format!(
                "continuous ha typing did not commit cleanly at round {round}"
            ));
        }
    }
    // Per key position (letter, letter, space): shows which step of a syllable is slow.
    for (position, name) in ["first-letter", "second-letter", "commit"]
        .iter()
        .enumerate()
    {
        let mut samples: Vec<i64> = latencies
            .iter()
            .skip(position)
            .step_by(3)
            .copied()
            .collect();
        samples.sort_unstable();
        let at = |value: usize| samples[(samples.len() - 1) * value / 100];
        println!(
            "continuous-typing-{name} p50-us={} p99-us={} max-us={}",
            at(50),
            at(99),
            samples[samples.len() - 1]
        );
    }
    latencies.sort_unstable();
    let percentile = |value: usize| -> i64 { latencies[(latencies.len() - 1) * value / 100] };
    println!(
        "continuous-typing-rounds={} keys={} p50-us={} p95-us={} p99-us={} max-us={}",
        LONG_STRING_ROUNDS,
        LONG_STRING_ROUNDS * 3,
        percentile(50),
        percentile(95),
        percentile(99),
        latencies[latencies.len() - 1]
    );
    // docs/requirements.md: a key round trip stays under one 60 Hz frame at the 99th percentile.
    const KEY_ROUND_TRIP_P99_BUDGET_US: i64 = 16_000;
    if percentile(99) > KEY_ROUND_TRIP_P99_BUDGET_US {
        return Err(format!(
            "key round trip p99 is {} us, over the {KEY_ROUND_TRIP_P99_BUDGET_US} us budget",
            percentile(99)
        ));
    }

    const ITERATIONS: u32 = 4_000;
    const CONTEXT_BASE: u64 = 0xF022_0000;
    let mut random = Mt19937_64::new(0x4657_5F54_5950_494E);
    let mut active_contexts: HashMap<u64, bool> = HashMap::new();
    let mut recovered_failures = 0_u32;
    let fuzz_start = Instant::now();
    for index in 0..ITERATIONS {
        let context = CONTEXT_BASE + (random.next_u64() % 16);
        let active = active_contexts.get(&context).copied().unwrap_or(false);
        let reachable = if active { COMMON_KEYS.len() - 2 } else { 36 };
        let key = COMMON_KEYS[(random.next_u64() as usize) % reachable];
        let flags = if random.next_u64() & 1 == 0 {
            0
        } else {
            KEY_FLAG_SHIFT
        };
        let outcome = client.process_key(context, key, flags, 0);
        let Some(outcome) = outcome else {
            recovered_failures += 1;
            active_contexts.clear();
            let recovery_context = CONTEXT_BASE + 100;
            let recovered = client
                .process_key(recovery_context, b'N' as u32, 0, 0)
                .ok_or_else(|| {
                    format!("typing fuzz did not recover after transport failure at {index} key=0x{key:x}")
                })?;
            if recovered.preedit != b"n" {
                return Err(format!(
                    "typing fuzz did not recover after transport failure at {index}"
                ));
            }
            active_contexts.insert(recovery_context, true);
            continue;
        };
        if outcome.preedit.len() > MAX_PREEDIT_UTF8
            || outcome.commit.len() > MAX_COMMIT_UTF8
            || outcome.candidates.len() > MAX_CANDIDATES
            || outcome.candidate_visibility > 2
            || (outcome.selected_candidate != u32::MAX
                && outcome.selected_candidate as usize >= outcome.candidates.len())
        {
            return Err(format!(
                "typing fuzz response invariant failed at iteration {index}"
            ));
        }
        active_contexts.insert(
            context,
            !outcome.preedit.is_empty() || !outcome.candidates.is_empty(),
        );
        if index % 64 == 63 {
            for cleanup in 0..16 {
                client
                    .process_key(CONTEXT_BASE + cleanup, VK_ESCAPE, 0, 0)
                    .ok_or("typing fuzz context cleanup failed")?;
                active_contexts.insert(CONTEXT_BASE + cleanup, false);
            }
        }
    }
    if recovered_failures > ITERATIONS / 100 {
        return Err(format!(
            "typing fuzz transport failure rate exceeded 1%: {recovered_failures}/{ITERATIONS}"
        ));
    }
    println!(
        "typing-fuzz-seed=0x46575f545950494e iterations={ITERATIONS} recovered-failures={recovered_failures} elapsed-ms={}",
        fuzz_start.elapsed().as_millis()
    );
    Ok(())
}

fn run_key_repeat(client: &mut EngineClient) -> Result<u64, String> {
    let repeat_context = 0x1618_0339_u64;
    const REPEAT_COUNT: u32 = 120;
    const REPEAT_PERIOD: Duration = Duration::from_micros(16_667);
    let repeat_start = Instant::now();
    let mut deadline = repeat_start;
    let mut last_epoch = 0_u64;
    for index in 0..REPEAT_COUNT {
        deadline += REPEAT_PERIOD;
        let key = if index & 1 == 0 { b'N' as u32 } else { VK_BACK };
        let outcome = client
            .process_key(repeat_context, key, 0, 0)
            .ok_or_else(|| format!("60 Hz key-repeat request failed at {index}"))?;
        if !outcome.handled {
            return Err(format!("60 Hz key-repeat not handled at {index}"));
        }
        last_epoch = outcome.engine_epoch;
        let now = Instant::now();
        if now < deadline {
            std::thread::sleep(deadline - now);
        }
    }
    let repeat_elapsed = repeat_start.elapsed();
    let budget = REPEAT_PERIOD * REPEAT_COUNT + Duration::from_millis(750);
    if repeat_elapsed > budget {
        return Err(format!(
            "60 Hz key-repeat accumulated backlog elapsed-ms={}",
            repeat_elapsed.as_millis()
        ));
    }
    println!(
        "key-repeat-count={REPEAT_COUNT} elapsed-ms={}",
        repeat_elapsed.as_millis()
    );
    Ok(last_epoch)
}

fn config_text(client: &mut EngineClient, uri: &str) -> Result<String, String> {
    let payload = client
        .config(fcitx5_protocol_core::ConfigOperation::Get, uri, "")
        .ok_or_else(|| format!("{uri} did not answer"))?;
    String::from_utf8(payload).map_err(|_| format!("{uri} answered with invalid UTF-8"))
}

/// The profile's config.toml selects zh-CN for Settings: the engine must
/// show Fcitx's own texts in that language, including those of addons whose
/// catalogs the build placed in a build-machine directory.
fn run_i18n(client: &mut EngineClient) -> Result<(), String> {
    for (uri, expected) in [
        // fcitx5 core catalog.
        ("fcitx://config/global", "共享输入状态"),
        // fcitx5-chinese-addons catalog, registered with its build directory.
        ("fcitx://config/inputmethod/shuangpin", "双拼方案"),
        // Translated .conf names, chosen by FCITX_LOCALE.
        ("fcitx://config/addons", "\"拼音\""),
    ] {
        let text = config_text(client, uri)?;
        if !text.contains(expected) {
            let preview: String = text.chars().take(400).collect();
            return Err(format!(
                "{uri} is not in Chinese (no {expected}): {preview}"
            ));
        }
    }
    let paths = config_text(client, "fcitx://config/windows/rime")?;
    let shared = json_string_field(&paths, "shared_dir").unwrap_or_default();
    if shared.is_empty() || !Path::new(&shared).join("default.yaml").is_file() {
        return Err(format!("Rime shared data directory not found: {paths}"));
    }
    if json_string_field(&paths, "user_dir").is_none_or(|dir| dir.is_empty()) {
        return Err(format!("Rime user directory missing: {paths}"));
    }
    Ok(())
}

/// A top-level string field of a flat JSON object, unescaped.
fn json_string_field(json: &str, name: &str) -> Option<String> {
    let start = json.find(&format!("\"{name}\":\""))? + name.len() + 4;
    let mut value = String::new();
    let mut characters = json[start..].chars();
    while let Some(character) = characters.next() {
        match character {
            '"' => return Some(value),
            '\\' => match characters.next()? {
                'n' => value.push('\n'),
                't' => value.push('\t'),
                'u' => {
                    let code: String = characters.by_ref().take(4).collect();
                    value.push(char::from_u32(u32::from_str_radix(&code, 16).ok()?)?);
                }
                other => value.push(other),
            },
            other => value.push(other),
        }
    }
    None
}

fn run_i18n_main(engine_path: &Path) -> Result<(), String> {
    let mut process = start_and_settle(engine_path, 1, false, 0, None, false)?;
    let identity = identity_security()?;
    let mut client = connect_engine(&identity, engine_path)?;
    let result = run_i18n(&mut client);
    client.close();
    process.request_stop();
    if !process.stop_and_wait(Duration::from_secs(5)) && result.is_ok() {
        return Err("real engine did not stop after the i18n check".to_owned());
    }
    result
}

/// A plugin package installed through the package manager must load with the
/// engine: its addon is enabled, its data files resolve, and it types.
fn run_hangul(client: &mut EngineClient) -> Result<(), String> {
    let context = 0x4841_4E47_554C_u64;
    let mut last = None;
    // Dubeolsik: g = ㅎ, k = ㅏ, s = ㄴ.
    for key in [b'G' as u32, b'K' as u32, b'S' as u32] {
        let outcome = client
            .process_key(context, key, 0, 0)
            .ok_or("Hangul input transport failed")?;
        if !outcome.handled {
            let status = client.query_status();
            return Err(format!(
                "Hangul key was not handled; current input method: {}",
                status.map_or_else(|| "unknown".to_owned(), |s| utf8(&s.input_method_id))
            ));
        }
        last = Some(outcome);
    }
    let typed = last.expect("three Hangul keys");
    if typed.preedit != "한".as_bytes() {
        return Err(format!(
            "Hangul composed {} instead of 한",
            utf8(&typed.preedit)
        ));
    }
    let committed = client
        .process_key(context, VK_SPACE, 0, 0)
        .ok_or("Hangul commit transport failed")?;
    if committed.commit != "한".as_bytes() || !committed.preedit.is_empty() {
        return Err(format!(
            "Space committed {} with preedit {} instead of 한",
            utf8(&committed.commit),
            utf8(&committed.preedit)
        ));
    }
    Ok(())
}

fn run_hangul_main(engine_path: &Path) -> Result<(), String> {
    let mut process = start_and_settle(engine_path, 1, false, 0, None, false)?;
    let identity = identity_security()?;
    let mut client = connect_engine(&identity, engine_path)?;
    let result = run_hangul(&mut client);
    client.close();
    process.request_stop();
    if !process.stop_and_wait(Duration::from_secs(5)) && result.is_ok() {
        return Err("real engine did not stop after the Hangul check".to_owned());
    }
    result
}

fn write_input_methods(config: &Path, default: &str) -> Result<(), String> {
    write_enabled_input_methods(config, &["pinyin", "shuangpin"], default)
}

fn write_enabled_input_methods(
    config: &Path,
    enabled: &[&str],
    default: &str,
) -> Result<(), String> {
    let text = format!(
        "format_version = 1\n\n[input_methods]\nenabled = {enabled:?}\ndefault = \"{default}\"\n"
    );
    std::fs::write(config, text).map_err(|error| format!("write {}: {error}", config.display()))
}

fn focused_input_method(client: &mut EngineClient) -> String {
    client.query_status().map_or_else(
        || "unknown".to_owned(),
        |status| utf8(&status.input_method_id),
    )
}

/// Settings writes a new default while a window sits on another input method
/// after a hotkey switch. That window must move to the new default too, not
/// only windows that were never switched.
fn run_default_switch(client: &mut EngineClient, config: &Path) -> Result<(), String> {
    let context = 0x0044_4546_4155_4C54_u64;
    let typed = client
        .process_key(context, b'N' as u32, 0, 0)
        .ok_or("default switch typing transport failed")?;
    if !typed.handled {
        return Err(format!(
            "pinyin did not take the first key; current input method: {}",
            focused_input_method(client)
        ));
    }
    let _ = client.process_key(context, VK_ESCAPE, 0, 0);
    let toggle = client
        .process_key(context, VK_SHIFT, KEY_FLAG_SHIFT, 0)
        .ok_or("default switch toggle transport failed")?;
    let _ = client.process_key(context, VK_SHIFT, KEY_FLAG_SHIFT | KEY_FLAG_RELEASE, 0);
    let current = focused_input_method(client);
    if !toggle.handled || current != "keyboard-us" {
        return Err(format!("Shift did not switch to English: {current}"));
    }
    // The engine notices config.toml by its modification time.
    std::thread::sleep(Duration::from_millis(1_100));
    write_input_methods(config, "shuangpin")?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut current = focused_input_method(client);
    while current != "shuangpin" && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(200));
        current = focused_input_method(client);
    }
    if current != "shuangpin" {
        return Err(format!(
            "the switched window stayed on {current} after the default became shuangpin"
        ));
    }
    let typed = client
        .process_key(context, b'N' as u32, 0, 0)
        .ok_or("typing after the default change transport failed")?;
    let current = focused_input_method(client);
    if !typed.handled || current != "shuangpin" {
        return Err(format!(
            "the next key went to {current} instead of the new default shuangpin"
        ));
    }
    let _ = client.process_key(context, VK_ESCAPE, 0, 0);
    Ok(())
}

fn run_default_switch_main(engine_path: &Path) -> Result<(), String> {
    let root = env::var_os("FCITX_USER_DATA_ROOT")
        .map(PathBuf::from)
        .ok_or("FCITX_USER_DATA_ROOT is not set")?;
    let data = root.join("Fcitx5");
    std::fs::create_dir_all(&data)
        .map_err(|error| format!("create {}: {error}", data.display()))?;
    let config = data.join("config.toml");
    let previous = std::fs::read(&config).ok();
    write_input_methods(&config, "pinyin")?;
    let result = (|| {
        let mut process = start_and_settle(engine_path, 1, false, 0, None, false)?;
        let identity = identity_security()?;
        let mut client = connect_engine(&identity, engine_path)?;
        let result = run_default_switch(&mut client, &config);
        client.close();
        process.request_stop();
        if !process.stop_and_wait(Duration::from_secs(5)) && result.is_ok() {
            return Err("real engine did not stop after the default switch check".to_owned());
        }
        result
    })();
    let restored = match previous {
        Some(bytes) => std::fs::write(&config, bytes),
        None => std::fs::remove_file(&config),
    };
    result?;
    restored.map_err(|error| format!("restore {}: {error}", config.display()))
}

/// Switches with Ctrl+Shift, checks where that leads and types "ni" there.
/// Returns how long the switch took. An input method that has just loaded may
/// still be deploying, so typing gets a few attempts.
fn switch_and_type(
    client: &mut EngineClient,
    context: u64,
    expected: &str,
) -> Result<Duration, String> {
    let chord = KEY_FLAG_CONTROL | KEY_FLAG_SHIFT;
    let started = Instant::now();
    let switched = client
        .process_key(context, VK_SHIFT, chord, 0)
        .ok_or(format!("the switch to {expected} got no answer"))?;
    let elapsed = started.elapsed();
    let current = focused_input_method(client);
    if !switched.handled || current != expected {
        return Err(format!("Ctrl+Shift led to {current}, not {expected}"));
    }
    for _ in 0..40 {
        let _ = client.process_key(context, b'N' as u32, 0, 0);
        let typed = client.process_key(context, b'I' as u32, 0, 0);
        let _ = client.process_key(context, VK_ESCAPE, 0, 0);
        if typed.is_some_and(|typed| !typed.preedit.is_empty() && !typed.candidates.is_empty()) {
            return Ok(elapsed);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(format!("{expected} did not compose after the switch"))
}

/// Only the default input method is loaded at startup. Another one loads on the
/// first switch and is released once no window uses it, and both it and a
/// former default still work when they are loaded again.
fn run_input_method_release(
    client: &mut EngineClient,
    config: &Path,
    pid: u32,
) -> Result<(), String> {
    const RELEASED_BYTES: u64 = 20 * 1024 * 1024;
    let context = 0x5245_4C45_4153_4500_u64;
    let private = || process_private_usage_bytes(pid).unwrap_or(0);
    let typed = client
        .process_key(context, b'N' as u32, 0, 0)
        .ok_or("typing with the default input method got no answer")?;
    let _ = client.process_key(context, VK_ESCAPE, 0, 0);
    if !typed.handled {
        return Err("the default input method did not take the first key".to_owned());
    }
    let default_only = private();
    let load = switch_and_type(client, context, "pinyin")?;
    let with_pinyin = private();
    if with_pinyin < default_only + RELEASED_BYTES {
        return Err(format!(
            "pinyin was loaded before the first switch: {default_only} -> {with_pinyin} bytes"
        ));
    }
    switch_and_type(client, context, "rime")?;
    let deadline = Instant::now() + Duration::from_secs(30);
    while private() + RELEASED_BYTES > with_pinyin {
        if Instant::now() > deadline {
            return Err(format!(
                "pinyin was not released: {with_pinyin} -> {} bytes",
                private()
            ));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let released = private();
    let reload = switch_and_type(client, context, "pinyin")?;
    println!(
        "pinyin-load-ms={} pinyin-reload-ms={} private-kib default-only={} with-pinyin={} released={}",
        load.as_millis(),
        reload.as_millis(),
        default_only / 1024,
        with_pinyin / 1024,
        released / 1024
    );
    // With pinyin as the default, Rime is the one that goes idle.
    let with_rime = private();
    write_enabled_input_methods(config, &["rime", "pinyin"], "pinyin")?;
    std::thread::sleep(Duration::from_secs(15));
    let without_rime = private();
    let reload = switch_and_type(client, context, "rime")?;
    println!(
        "rime-reload-ms={} private-kib with-rime={} released={}",
        reload.as_millis(),
        with_rime / 1024,
        without_rime / 1024
    );
    Ok(())
}

fn run_input_method_release_main(engine_path: &Path) -> Result<(), String> {
    let config = env::var_os("FCITX_USER_DATA_ROOT")
        .map(|root| PathBuf::from(root).join("Fcitx5/config.toml"))
        .ok_or("FCITX_USER_DATA_ROOT is not set")?;
    let previous =
        std::fs::read(&config).map_err(|error| format!("read {}: {error}", config.display()))?;
    write_enabled_input_methods(&config, &["rime", "pinyin"], "rime")?;
    let result = (|| {
        let mut process = start_and_settle(engine_path, 1, false, 0, None, true)?;
        let identity = identity_security()?;
        let mut client = connect_engine(&identity, engine_path)?;
        let result = run_input_method_release(&mut client, &config, process.child.id());
        client.close();
        if !process.stop_and_wait(Duration::from_secs(5)) && result.is_ok() {
            return Err("real engine did not stop after the release check".to_owned());
        }
        result
    })();
    let restored = std::fs::write(&config, previous);
    result?;
    restored.map_err(|error| format!("restore {}: {error}", config.display()))
}

/// The profile's only input method is Rime, which Safe Mode does not load. The engine
/// used to refuse to start there, and the launcher restarted it several times a second
/// for as long as the user stayed signed in. It must start and type with Pinyin.
fn run_safe_mode_fallback_main(engine_path: &Path) -> Result<(), String> {
    let mut process = start_engine(engine_path, 1, true, 0, None)?;
    let identity = identity_security()?;
    let result = (|| {
        let mut client = connect_engine(&identity, engine_path)?;
        let current = focused_input_method(&mut client);
        if current != "pinyin" {
            client.close();
            return Err(format!(
                "Safe Mode without the profile's input method selected {current}, not pinyin"
            ));
        }
        let context = 0x5341_4645_5249_4D45_u64;
        let typed = client
            .process_key(context, b'N' as u32, 0, 0)
            .ok_or("Safe Mode fallback typing transport failed")?;
        let _ = client.process_key(context, VK_ESCAPE, 0, 0);
        client.close();
        if !typed.handled || typed.preedit.is_empty() {
            return Err(format!(
                "Safe Mode fallback did not compose: handled={} preedit={}",
                typed.handled,
                utf8(&typed.preedit)
            ));
        }
        Ok(())
    })();
    if !process.stop_and_wait(Duration::from_secs(5)) && result.is_ok() {
        return Err("Safe Mode fallback engine did not stop cleanly".to_owned());
    }
    result
}

/// Types through an engine that is already running
/// (tools/test-elevated-client.ps1, tools/test-arm64-install.ps1).
fn run_running_engine_main(engine_path: &Path) -> Result<(), String> {
    let identity = identity_security()?;
    let mut client = connect_engine(&identity, engine_path)?;
    let context = 0x454C_4556_u64;
    let deadline = deadline_after(30_000);
    let typed = loop {
        if let Some(typed) = client.process_key(context, b'N' as u32, 0, 0) {
            break typed;
        }
        if !deadline_has_time_remaining(deadline) {
            return Err("the running engine did not answer".to_owned());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let _ = client.process_key(context, VK_ESCAPE, 0, 0);
    client.close();
    if !typed.handled || typed.preedit != b"n" {
        return Err(format!(
            "typing through the running engine did not compose: handled={} preedit={}",
            typed.handled,
            utf8(&typed.preedit)
        ));
    }
    Ok(())
}

fn run_main(engine_path: &Path, flags: &Flags) -> Result<(), String> {
    if flags.i18n {
        return run_i18n_main(engine_path);
    }
    if flags.hangul {
        return run_hangul_main(engine_path);
    }
    if flags.default_switch {
        return run_default_switch_main(engine_path);
    }
    if flags.rime_default_schema {
        return run_rime_default_schema_main(engine_path);
    }
    if flags.input_method_release {
        return run_input_method_release_main(engine_path);
    }
    if flags.running_engine {
        return run_running_engine_main(engine_path);
    }
    if flags.safe_mode_fallback {
        return run_safe_mode_fallback_main(engine_path);
    }
    let engine_stderr = std::env::temp_dir().join(format!(
        "fcitx5-real-engine-{}.stderr.log",
        std::process::id()
    ));
    let stderr_file = File::create(&engine_stderr).ok();

    let mut process = start_and_settle(
        engine_path,
        1,
        flags.safe_mode,
        0,
        stderr_file,
        flags.first_run_rime,
    )?;
    let identity = identity_security()?;
    let mut client = connect_engine(&identity, engine_path)?;
    run_baseline(&mut client, engine_path)?;
    if flags.chttrans {
        run_chttrans(&mut client)?;
    }
    // Full width and quick input hang off pinyin; the Rime runs use Rime.
    if !flags.safe_mode && !flags.first_run_rime {
        run_input_helpers(&mut client)?;
    }
    run_hotkeys(&mut client)?;
    if !flags.safe_mode && !flags.first_run_rime {
        run_shared_input_state(&mut client)?;
    }
    run_context_isolation(&mut client, flags.first_run_rime)?;
    if flags.rime_lua {
        run_rime_lua(&mut client).map_err(|error| {
            let said = std::fs::read_to_string(&engine_stderr).unwrap_or_default();
            let tail: Vec<&str> = said.lines().rev().take(6).collect();
            format!("{error}; engine said: {}", tail.join(" | "))
        })?;
    }
    if flags.rime_scroll {
        run_rime_scroll(&mut client)?;
    }
    if flags.typing_fuzz {
        run_typing_fuzz_reconnect(&identity, engine_path)?;
        run_typing_fuzz(&mut client)?;
    }
    let first_epoch = run_key_repeat(&mut client)?;
    client.close();
    process.request_stop();
    if !process.stop_and_wait(Duration::from_secs(5)) {
        return Err("real engine did not stop after test client disconnected".to_owned());
    }
    if first_epoch == 0 {
        return Err("engine epoch was zero".to_owned());
    }
    let _ = std::fs::remove_file(&engine_stderr);

    // Engine restart advances the epoch.
    let mut restarted = start_engine(engine_path, 2, flags.safe_mode, 1, None)?;
    let mut restarted_client = connect_engine(&identity, engine_path)?;
    let restart_key = restarted_client
        .process_key(0x3141_5926_u64, b'N' as u32, 0, 0)
        .ok_or("engine restart key transport failed")?;
    if restart_key.engine_epoch <= first_epoch {
        return Err(format!(
            "engine restart did not advance epoch: first-epoch={first_epoch} restart-epoch={}",
            restart_key.engine_epoch
        ));
    }
    restarted_client.close();
    if !restarted.stop_and_wait(Duration::from_secs(5)) {
        return Err("restarted engine did not exit cleanly".to_owned());
    }
    run_dispatch_late(engine_path, flags.safe_mode, &identity)?;
    Ok(())
}

/// Full width (Shift+Space) and the pinyin "v" quick input are loaded at startup.
fn run_input_helpers(client: &mut EngineClient) -> Result<(), String> {
    let context = 0x4845_4C50_4552_5321_u64;
    let toggle = client
        .process_key(context, VK_SPACE, KEY_FLAG_SHIFT, 0)
        .ok_or("full width toggle transport failed")?;
    if !toggle.handled {
        return Err("Shift+Space did not toggle full width".to_owned());
    }
    let restore = client
        .process_key(context, VK_SPACE, KEY_FLAG_SHIFT, 0)
        .ok_or("full width restore transport failed")?;
    if !restore.handled {
        return Err("Shift+Space did not restore half width".to_owned());
    }
    for key in [b'V' as u32, b'A' as u32, b'B' as u32, b'C' as u32] {
        let outcome = client
            .process_key(context, key, 0, 0)
            .ok_or("quick input transport failed")?;
        if !outcome.handled {
            return Err(format!("quick input did not take key {key:#x}"));
        }
    }
    let committed = client
        .process_key(context, VK_RETURN, 0, 0)
        .ok_or("quick input commit transport failed")?;
    // Pinyin's v mode types text that starts with v ("vim", "vs"), which pinyin
    // itself never forms.
    if committed.commit != b"vabc" {
        return Err(format!(
            "the v mode did not commit the typed letters: {}",
            utf8(&committed.commit)
        ));
    }
    // Semicolon stays the Chinese semicolon instead of opening quick phrases.
    let semicolon = client
        .process_key(context, VK_OEM_1, 0, 0)
        .ok_or("semicolon transport failed")?;
    if semicolon.commit != "；".as_bytes() {
        return Err(format!(
            "semicolon did not commit the Chinese semicolon: handled={} preedit={} commit={}",
            semicolon.handled,
            utf8(&semicolon.preedit),
            utf8(&semicolon.commit)
        ));
    }
    Ok(())
}

fn run_chttrans(client: &mut EngineClient) -> Result<(), String> {
    let conversion_context = 0x4348_5454_5241_4E53_u64;
    let conversion_flags = KEY_FLAG_CONTROL | KEY_FLAG_SHIFT;
    let toggle = client
        .process_key(conversion_context, b'F' as u32, conversion_flags, 0)
        .ok_or("chttrans toggle transport failed")?;
    if !toggle.handled {
        return Err(format!(
            "chttrans toggle hotkey was not handled: handled={} preedit={} commit={}",
            toggle.handled,
            utf8(&toggle.preedit),
            utf8(&toggle.commit)
        ));
    }
    for key in [b'S' as u32, b'H' as u32, b'U' as u32] {
        let outcome = client
            .process_key(conversion_context, key, 0, 0)
            .ok_or("chttrans pinyin input transport failed")?;
        if !outcome.handled {
            return Err("chttrans pinyin input failed".to_owned());
        }
    }
    let committed = client
        .process_key(conversion_context, VK_SPACE, 0, 0)
        .ok_or("chttrans commit transport failed")?;
    if committed.commit != "書".as_bytes() {
        return Err(format!(
            "chttrans did not convert the committed word: {}",
            utf8(&committed.commit)
        ));
    }
    let restore = client
        .process_key(conversion_context, b'F' as u32, conversion_flags, 0)
        .ok_or("chttrans restore transport failed")?;
    if !restore.handled {
        return Err("chttrans restore hotkey was not handled".to_owned());
    }
    Ok(())
}

/// REG-DISPATCH-LATE: a key request that times out must never execute late.
fn run_dispatch_late(
    engine_path: &Path,
    safe_mode: bool,
    identity: &CurrentUserRuntimeIdentity,
) -> Result<(), String> {
    let stderr_path =
        std::env::temp_dir().join(format!("fcitx5-engine-late-{}.log", std::process::id()));
    let stderr_file = File::create(&stderr_path).ok();
    env::set_var("FCITX5_TEST_DISPATCH_DELAY_MS", "8200");
    let late_start = start_engine(engine_path, 3, safe_mode, 0, stderr_file);
    env::remove_var("FCITX5_TEST_DISPATCH_DELAY_MS");
    let mut late = late_start.map_err(|_| "late-engine start failed".to_owned())?;
    let mut late_client = connect_engine(identity, engine_path)?;
    let late_context = 0x004C_4154_454B_4559_u64;
    let late_first = late_client.process_key(late_context, b'N' as u32, 0, 0);
    if late_first.is_some() {
        return Err("stalled dispatcher task did not time out the client".to_owned());
    }
    // Give the stalled task time to reach its deadline check and be dropped.
    std::thread::sleep(Duration::from_millis(8_500));
    let late_second = late_client
        .process_key(late_context, b'N' as u32, 0, 0)
        .ok_or("late-engine recovery transport failed")?;
    if !late_second.handled || late_second.preedit != b"n" {
        return Err(format!(
            "engine unhealthy after dropped late key: handled={} preedit={}",
            late_second.handled,
            utf8(&late_second.preedit)
        ));
    }
    late_client.close();
    late.request_stop();
    if !late.stop_and_wait(Duration::from_secs(5)) {
        return Err("late engine did not stop".to_owned());
    }
    let mut log = String::new();
    if File::open(&stderr_path)
        .and_then(|mut file| file.read_to_string(&mut log))
        .is_err()
    {
        log = String::new();
    }
    let _ = std::fs::remove_file(&stderr_path);
    let marker = log.find("dispatcher-dropped=").ok_or_else(|| {
        format!(
            "late engine did not report dropped count: {}",
            log.trim_end()
        )
    })?;
    let value_start = marker + "dispatcher-dropped=".len();
    let value_end = log[value_start..]
        .find(|character: char| !character.is_ascii_digit())
        .map(|offset| value_start + offset)
        .unwrap_or(log.len());
    let dropped: u64 = log[value_start..value_end]
        .parse()
        .map_err(|_| "dispatcher-dropped count unparseable".to_owned())?;
    if dropped == 0 {
        return Err("stalled key was executed instead of dropped".to_owned());
    }
    println!("dispatcher-dropped={dropped}");
    Ok(())
}

fn main() {
    let arguments: Vec<String> = env::args().collect();
    // argv[0]=exe, argv[1]=engine, argv[2..]=flags. The C++ accepted 2..=6
    // arguments (engine plus up to four flags).
    if arguments.len() < 2 || arguments.len() > 6 {
        eprintln!("engine executable argument required");
        std::process::exit(1);
    }
    let engine_path = PathBuf::from(&arguments[1]);
    let Some(flags) = parse_flags(&arguments[2..]) else {
        eprintln!("invalid scenario flags");
        std::process::exit(1);
    };
    let environment = match bind_test_environment(&engine_path) {
        Ok(environment) => environment,
        Err(message) => {
            eprintln!("real-Fcitx acceptance failed: {message}");
            std::process::exit(1);
        }
    };
    println!(
        "engine-e2e-generation={} engine-e2e-namespace={} engine-e2e-user-data-root={}",
        environment.generation,
        environment.namespace,
        environment.user_data_root.display()
    );

    match run_main(&engine_path, &flags) {
        Ok(()) => {}
        Err(message) => {
            eprintln!("real-Fcitx acceptance failed: {message}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{json_string_field, stage_generation_from_engine_path};

    #[test]
    fn json_string_field_unescapes_windows_paths() {
        let json = r#"{"user_dir":"C:\\Users\\a\u00e9\\fcitx5\\rime","shared_dir":""}"#;
        assert_eq!(
            json_string_field(json, "user_dir").as_deref(),
            Some(r"C:\Users\aé\fcitx5\rime")
        );
        assert_eq!(json_string_field(json, "shared_dir").as_deref(), Some(""));
        assert_eq!(json_string_field(json, "missing"), None);
    }
    use std::path::{Path, PathBuf};

    #[test]
    fn stage_generation_from_engine_path_accepts_runtime_bin() {
        let path = Path::new(r"C:\stage\Fcitx5\runtime\33cc36c163b5\bin\fcitx5-engine.exe");
        assert_eq!(
            stage_generation_from_engine_path(path).as_deref(),
            Some("33cc36c163b5")
        );
    }

    #[test]
    fn stage_generation_from_engine_path_rejects_build_tree() {
        let path = Path::new(r"C:\build\Release\engine_e2e.exe");
        assert!(stage_generation_from_engine_path(path).is_none());
    }

    #[test]
    fn stage_generation_from_engine_path_rejects_missing_generation() {
        let path = Path::new(r"C:\stage\Fcitx5\runtime\bin\fcitx5-engine.exe");
        assert!(stage_generation_from_engine_path(path).is_none());
    }

    #[test]
    fn stage_generation_from_engine_path_rejects_invalid_generation() {
        for generation in ["Release", "has space"] {
            let path = PathBuf::from(format!(
                r"C:\stage\Fcitx5\runtime\{generation}\bin\fcitx5-engine.exe"
            ));
            assert!(
                stage_generation_from_engine_path(&path).is_none(),
                "{generation}"
            );
        }
        let too_long = "a".repeat(33);
        let path = PathBuf::from(format!(
            r"C:\stage\Fcitx5\runtime\{too_long}\bin\fcitx5-engine.exe"
        ));
        assert!(stage_generation_from_engine_path(&path).is_none());
    }
}
