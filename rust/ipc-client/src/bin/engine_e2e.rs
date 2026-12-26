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
//! * `--rime-typing-cost`     — the profile's own Rime scheme typed fast for
//!   thousands of keys: processor time per key and memory growth stay in budget
//! * `--rime-typing-cost-plain` — the same typing, printed without a budget
//! * `--rime-switches`        — Rime switches change by shortcut and menu, are
//!   kept across schemes and a killed engine, and deploying is reported.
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
    rime_typing_cost: bool,
    rime_typing_cost_plain: bool,
    rime_switches: bool,
    scheme_walk: bool,
    rime_scroll: bool,
    rime_pages: bool,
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
            "--rime-pages" => {
                flags.first_run_rime = true;
                flags.rime_pages = true;
            }
            "--typing-fuzz" => flags.typing_fuzz = true,
            "--chttrans" => flags.chttrans = true,
            "--i18n" => flags.i18n = true,
            "--hangul" => flags.hangul = true,
            "--default-switch" => flags.default_switch = true,
            "--rime-default-schema" => flags.rime_default_schema = true,
            "--rime-typing-cost" => flags.rime_typing_cost = true,
            "--rime-typing-cost-plain" => flags.rime_typing_cost_plain = true,
            "--rime-switches" => flags.rime_switches = true,
            "--scheme-walk" => flags.scheme_walk = true,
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
    // A keyboard lets the key through. Rime in its own Latin mode may commit
    // the letter itself, as a full width one while that switch is on, which
    // an earlier run may have left so.
    let latin = |outcome: &KeyOutcome| {
        let commit = utf8(&outcome.commit);
        outcome.preedit.is_empty()
            && (!outcome.handled || ["n", "N", "ｎ", "Ｎ"].contains(&commit.as_str()))
    };
    if !latin(&passthrough) {
        return Err(format!(
            "toggle did not reach Latin letters: handled={} preedit={} commit={}",
            passthrough.handled,
            utf8(&passthrough.preedit),
            utf8(&passthrough.commit)
        ));
    }
    let _ = client.process_key(hotkey_context, VK_SHIFT, shift_release, 0);
    let still_passthrough = client
        .process_key(hotkey_context, b'N' as u32, 0, 0)
        .ok_or("passthrough-after-release probe transport failed")?;
    if !latin(&still_passthrough) {
        return Err(format!(
            "key-up of Shift changed the input method: handled={} preedit={} commit={}",
            still_passthrough.handled,
            utf8(&still_passthrough.preedit),
            utf8(&still_passthrough.commit)
        ));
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
    if flags.rime_typing_cost || flags.rime_typing_cost_plain {
        return run_rime_typing_cost_main(engine_path, flags.rime_typing_cost);
    }
    if flags.rime_default_schema {
        return run_rime_default_schema_main(engine_path);
    }
    if flags.input_method_release {
        return run_input_method_release_main(engine_path);
    }
    if flags.rime_switches {
        return run_rime_switches_main(engine_path);
    }
    if flags.scheme_walk {
        return run_scheme_walk_main(engine_path);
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
    // The indicator names Safe Mode, and only there.
    let states = client
        .status_area(0x1414_3200)
        .map_err(|step| format!("status area: {step}"))?
        .states;
    let named = states.iter().any(|state| {
        ["Safe Mode", "安全模式", "セーフモード", "안전 모드"].contains(&state.text.as_str())
    });
    if named != flags.safe_mode {
        return Err(format!(
            "safe mode is {}, but the indicator shows {states:?}",
            flags.safe_mode
        ));
    }
    if !flags.safe_mode && !flags.first_run_rime {
        run_shared_input_state(&mut client)?;
    }
    run_context_isolation(&mut client, flags.first_run_rime)?;
    // Pinyin publishes its whole list; Rime sends a page at a time when the layout pages.
    if !flags.safe_mode && (!flags.first_run_rime || flags.rime_pages) {
        run_page_arrows(&mut client, flags.rime_pages)?;
    }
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
    if flags.typing_fuzz || flags.rime_lua {
        let scenario = if flags.rime_lua { "rime" } else { "pinyin" };
        run_typing_cost(&mut client, process.child.id(), scenario, 5)?;
        run_frame_latency(&mut client, engine_path, scenario)?;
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
    let shown = |client: &mut EngineClient| -> Result<Vec<String>, String> {
        let area = client
            .status_area(conversion_context)
            .map_err(|step| format!("chttrans status: {step}"))?;
        Ok(area.states.into_iter().map(|state| state.text).collect())
    };
    let traditional = shown(client)?;
    let restore = client
        .process_key(conversion_context, b'F' as u32, conversion_flags, 0)
        .ok_or("chttrans restore transport failed")?;
    if !restore.handled {
        return Err("chttrans restore hotkey was not handled".to_owned());
    }
    // The indicator names the script, the punctuation and the width, and
    // follows the change.
    let simplified = shown(client)?;
    if traditional.len() != 3 || simplified.len() != 3 || traditional == simplified {
        return Err(format!(
            "the indicator shows {traditional:?}, then {simplified:?}"
        ));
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

#[path = "engine_e2e/process.rs"]
mod process;
use process::*;
#[path = "engine_e2e/frame_latency.rs"]
mod frame_latency;
use frame_latency::*;
#[path = "engine_e2e/paging.rs"]
mod paging;
use paging::*;
#[path = "engine_e2e/rime.rs"]
mod rime;
use rime::*;

#[path = "engine_e2e/rime_switches.rs"]
mod rime_switches;
use rime_switches::*;
#[path = "engine_e2e/scheme_walk.rs"]
mod scheme_walk;
use scheme_walk::*;
#[path = "engine_e2e/typing.rs"]
mod typing;
use typing::*;
#[path = "engine_e2e/profiles.rs"]
mod profiles;
use profiles::*;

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
