#![forbid(unsafe_code)]

//! Rime: schemas, Lua, the default schema and the scroll layout.

use super::*;

pub(super) fn run_rime_lua(client: &mut EngineClient) -> Result<(), String> {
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
            return Ok(());
        }
        last = format!("icon={:?} mode={:?}", area.icon, area.sub_mode);
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(format!("Rime schema icon was not reported: {last}"))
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

/// Every key that ends a composition must leave text behind and nothing
/// open, in whichever scheme is in use: Enter and a Shift tap commit the typed
/// letters, Shift+Enter the letters split into syllables.
pub(super) fn run_rime_leave_keys_main(engine_path: &Path) -> Result<(), String> {
    let identity = identity_security()?;
    let mut client = connect_engine(&identity, engine_path)?;
    let mut failures = Vec::new();
    for (index, (step, virtual_key, flags)) in [
        ("Enter", VK_RETURN, 0),
        ("Shift+Enter", VK_RETURN, KEY_FLAG_SHIFT),
        ("Shift", VK_SHIFT, KEY_FLAG_SHIFT),
    ]
    .into_iter()
    .enumerate()
    {
        let context = 0x1414_2140_u64 + index as u64;
        // Rime deploys in the background on its first start.
        let deadline = deadline_after(60_000);
        loop {
            let first = client.process_key(context, b'N' as u32, 0, 0);
            if first.is_some_and(|typed| typed.handled && !typed.preedit.is_empty()) {
                break;
            }
            if !deadline_has_time_remaining(deadline) {
                return Err(format!("{step}: Rime did not start composing"));
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        for key in b"IHAO" {
            client
                .process_key(context, u32::from(*key), 0, 0)
                .ok_or(format!("{step}: typing transport failed"))?;
        }
        let left = client
            .process_key(context, virtual_key, flags, 0)
            .ok_or(format!("{step}: transport failed"))?;
        println!(
            "rime-leave {step}: handled={} commit={:?} preedit={:?} candidates={}",
            left.handled,
            utf8(&left.commit),
            utf8(&left.preedit),
            left.candidates.len()
        );
        let letters: String = utf8(&left.commit).chars().filter(|c| *c != ' ').collect();
        if !left.handled || letters != "nihao" || !left.preedit.is_empty() {
            failures.push(step);
        }
    }
    client.close();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Rime did not commit the typed letters on: {}",
            failures.join(", ")
        ))
    }
}
