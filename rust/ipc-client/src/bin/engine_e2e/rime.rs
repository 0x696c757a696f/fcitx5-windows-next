#![forbid(unsafe_code)]

//! Rime: schemas, Lua, the default schema and the scroll layout.

use super::*;

/// A scheme's script that asks Lua to collect on every key must not make
/// every key slow: five hundred requests in one key cost next to nothing.
fn run_rime_lua_collection(client: &mut EngineClient) -> Result<(), String> {
    const BUDGET_MS: u64 = 15;
    let context = 0x1414_2139_u64;
    let mut last = None;
    for key in *b"ZZGC" {
        last = client.process_key(context, u32::from(key), 0, 0);
    }
    let shown = last.ok_or("Rime collection probe transport failed")?;
    let (spent, switches) = shown
        .candidates
        .iter()
        .find_map(|candidate| {
            utf8(&candidate.text_utf8)
                .strip_prefix("gc-ms=")
                .and_then(|value| value.parse::<u64>().ok())
                .map(|spent| (spent, utf8(&candidate.comment_utf8)))
        })
        .ok_or("the Rime collection probe showed no candidate")?;
    client
        .process_key(context, VK_ESCAPE, 0, 0)
        .ok_or("Rime collection probe cleanup failed")?;
    println!("rime-lua-collection-requests=500 spent-ms={spent} {switches}");
    if spent > BUDGET_MS {
        return Err(format!(
            "500 collection requests of a script took {spent} ms, over {BUDGET_MS} ms"
        ));
    }
    Ok(())
}

pub(super) fn run_rime_lua(client: &mut EngineClient) -> Result<(), String> {
    run_rime_lua_collection(client)?;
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
    run_rime_js(client)?;
    run_rime_schema_icon(client, lua_context)?;
    run_rime_leave_composition(client)
}

/// Types `keys` and returns what the last key showed.
fn type_keys(client: &mut EngineClient, context: u64, keys: &[u8]) -> Result<KeyOutcome, String> {
    let mut last = None;
    for &key in keys {
        let outcome = client
            .process_key(context, u32::from(key), 0, 0)
            .ok_or("Rime script probe transport failed")?;
        if !outcome.handled {
            return Err(format!(
                "Rime script probe key {} was not handled",
                key as char
            ));
        }
        last = Some(outcome);
    }
    last.ok_or_else(|| "no probe keys".to_owned())
}

fn clear_composition(client: &mut EngineClient, context: u64) -> Result<(), String> {
    client
        .process_key(context, VK_ESCAPE, 0, 0)
        .map(|_| ())
        .ok_or_else(|| "Rime script probe cleanup failed".to_owned())
}

/// JavaScript components (librime-js) load, commit, and cost about what Lua
/// costs for the same work.
fn run_rime_js(client: &mut EngineClient) -> Result<(), String> {
    let context = 0x1414_2140_u64;
    let shown = type_keys(client, context, b"ZZJS")?;
    let index = shown
        .candidates
        .iter()
        .position(|candidate| candidate.text_utf8 == b"JS Works")
        .ok_or("Rime JavaScript translator did not produce its probe candidate")?;
    if index >= 9 {
        return Err("Rime JavaScript candidate index out of range".to_owned());
    }
    let select = client
        .process_key(context, b'1' as u32 + index as u32, 0, 0)
        .ok_or("Rime JavaScript select transport failed")?;
    if !select.handled || select.commit != b"JS Works" {
        return Err(format!(
            "Rime JavaScript candidate did not commit: {}",
            utf8(&select.commit)
        ));
    }

    // A script that never returns is stopped by the engine's time limit. The
    // key that starts it outlasts the client's input deadline, so only the
    // engine answering again afterwards, and the script still working, count.
    let started = Instant::now();
    type_keys(client, context, b"ZZJSLOO")?;
    let _ = client.process_key(context, u32::from(b'P'), 0, 0);
    let answered = client.process_key(context, VK_ESCAPE, 0, 0);
    let stopped_after = started.elapsed();
    println!("rime-js-endless-script-ms={}", stopped_after.as_millis());
    if answered.is_none() || stopped_after > Duration::from_secs(10) {
        return Err(format!(
            "an endless JavaScript component held the engine for {} ms",
            stopped_after.as_millis()
        ));
    }
    let after = 0x1414_2141_u64;
    let shown = type_keys(client, after, b"ZZJS")?;
    if !shown
        .candidates
        .iter()
        .any(|candidate| candidate.text_utf8 == b"JS Works")
    {
        return Err("Rime JavaScript stopped working after an endless script".to_owned());
    }
    clear_composition(client, after)?;

    let shown = type_keys(client, context, b"ZZJSBENCH")?;
    let bench = shown
        .candidates
        .iter()
        .find(|candidate| candidate.text_utf8 == b"js-bench")
        .map(|candidate| utf8(&candidate.comment_utf8).to_owned())
        .ok_or("the Rime JavaScript bench probe showed no candidate")?;
    clear_composition(client, context)?;
    println!("rime-js-probe {bench}");

    // The same hundred candidates from each runtime: the time of the key that
    // completes the input, the menu included, over many rounds.
    const ROUNDS: usize = 40;
    let mut medians = Vec::new();
    for (keys, first) in [(b"ZZLH", "lua1"), (b"ZZJH", "js1")] {
        let mut spent = Vec::with_capacity(ROUNDS);
        for round in 0..=ROUNDS {
            type_keys(client, context, &keys[..3])?;
            let started = Instant::now();
            let shown = type_keys(client, context, &keys[3..])?;
            let micros = started.elapsed().as_micros();
            if !shown
                .candidates
                .iter()
                .any(|candidate| candidate.text_utf8 == first.as_bytes())
            {
                return Err(format!("Rime script probe {first} was not shown"));
            }
            clear_composition(client, context)?;
            // The first round loads the component; it is not a typing key.
            if round > 0 {
                spent.push(micros);
            }
        }
        spent.sort_unstable();
        medians.push((spent[spent.len() / 2], spent[spent.len() * 9 / 10]));
    }
    println!(
        "rime-script-hundred lua-p50-us={} lua-p90-us={} js-p50-us={} js-p90-us={}",
        medians[0].0, medians[0].1, medians[1].0, medians[1].1
    );
    Ok(())
}

/// Waits until the indicator names `schema` as the scheme in use. Deploying
/// runs in the background, so a change may take a moment to show.
pub(super) fn wait_for_rime_schema(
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
pub(super) fn run_rime_default_schema(client: &mut EngineClient) -> Result<(), String> {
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

pub(super) fn run_rime_default_schema_main(engine_path: &Path) -> Result<(), String> {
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
pub(super) fn run_rime_schema_icon(client: &mut EngineClient, context: u64) -> Result<(), String> {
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
            return run_rime_latin_icon(client, context);
        }
        last = format!("icon={:?} mode={:?}", area.icon, area.sub_mode);
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(format!("Rime schema icon was not reported: {last}"))
}

/// A Shift tap turns the schema's own Latin mode on. The indicator then shows
/// the schema's Latin icon, and the schema's icon again after the next tap.
fn run_rime_latin_icon(client: &mut EngineClient, context: u64) -> Result<(), String> {
    let tap = |client: &mut EngineClient| {
        let _ = client.process_key(context, VK_SHIFT, KEY_FLAG_SHIFT, 0);
        client
            .process_key(context, VK_SHIFT, KEY_FLAG_SHIFT | KEY_FLAG_RELEASE, 0)
            .ok_or("Shift tap transport failed")
    };
    tap(client)?;
    let area = client
        .status_area(context)
        .map_err(|step| format!("status in the schema's Latin mode: {step}"))?;
    let name = Path::new(&area.icon)
        .file_name()
        .and_then(|name| name.to_str());
    // The tap is the schema's own: Rime stays the input method and turns
    // its ascii_mode on.
    let left = area.input_method_id == "rime" && name == Some("lua_probe_ascii.ico");
    tap(client)?;
    if !left {
        return Err(format!(
            "a Shift tap in a Rime schema does not show its Latin mode: im={} icon={:?}",
            area.input_method_id, area.icon
        ));
    }
    let area = client
        .status_area(context)
        .map_err(|step| format!("status after returning to the schema: {step}"))?;
    if area.input_method_id != "rime"
        || Path::new(&area.icon)
            .file_name()
            .and_then(|name| name.to_str())
            != Some("lua_probe.ico")
    {
        return Err(format!(
            "returning to the schema did not bring its icon back: im={} icon={:?}",
            area.input_method_id, area.icon
        ));
    }
    Ok(())
}

/// In Rime, Enter and a Shift tap must both end the composition and commit
/// the typed letters, as they do with Fcitx's own pinyin.
pub(super) fn run_rime_leave_composition(client: &mut EngineClient) -> Result<(), String> {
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
pub(super) fn run_rime_scroll(client: &mut EngineClient) -> Result<(), String> {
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
