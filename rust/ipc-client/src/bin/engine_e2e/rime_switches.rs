#![forbid(unsafe_code)]

//! Rime: switches the user changes are shown and kept, and deploying is reported.

use super::*;
use fcitx5_protocol_core::{StatusArea, StatusTask};

const CONTEXT: u64 = 0x1414_2150;
const NEW_CONTEXT: u64 = 0x1414_2151;

/// Waits until the indicator shows `wanted` among the switches.
fn wait_for_states(
    client: &mut EngineClient,
    context: u64,
    step: &str,
    wanted: &[&str],
) -> Result<StatusArea, String> {
    let mut last = String::new();
    for _ in 0..60 {
        match client.status_area(context) {
            Ok(area) => {
                let shown: Vec<&str> = area.states.iter().map(|s| s.text.as_str()).collect();
                if wanted.iter().all(|state| shown.contains(state)) {
                    return Ok(area);
                }
                last = format!("{} {shown:?}", area.sub_mode);
            }
            Err(failed) => last = failed.to_owned(),
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(format!("{step}: expected {wanted:?}, Rime shows {last}"))
}

fn select_schema(client: &mut EngineClient, name: &str) -> Result<(), String> {
    let menu = client
        .process_key(CONTEXT, VK_OEM_3, KEY_FLAG_CONTROL, 0)
        .ok_or("Rime scheme menu transport failed")?;
    let index = menu
        .candidates
        .iter()
        .position(|candidate| candidate.text_utf8 == name.as_bytes())
        .ok_or(format!("Rime scheme menu lacks {name}"))?;
    client
        .process_key(CONTEXT, b'1' as u32 + index as u32, 0, 0)
        .ok_or("Rime scheme choice transport failed")?;
    wait_for_rime_schema(client, CONTEXT, name)
}

fn change_switches(client: &mut EngineClient) -> Result<(), String> {
    // Chinese or English is no switch here: the indicator itself shows it.
    wait_for_states(client, CONTEXT, "start", &["○ 半角", "中标", "简体"])?;
    let shortcut = client
        .process_key(
            CONTEXT,
            u32::from(b'4'),
            KEY_FLAG_CONTROL | KEY_FLAG_SHIFT,
            0,
        )
        .ok_or("Rime switch shortcut transport failed")?;
    if !shortcut.handled {
        return Err("Ctrl+Shift+4 did not change the characters".to_owned());
    }
    let area = wait_for_states(client, CONTEXT, "shortcut", &["○ 半角", "繁体"])?;
    let repeated = area
        .items
        .iter()
        .filter(|item| item.text.contains("简体") && item.text.contains("繁体"))
        .count();
    if repeated != 1 {
        return Err(format!(
            "a switch with a second name shows {repeated} times: {:?}",
            area.items
        ));
    }
    let width = area
        .items
        .iter()
        .find(|item| item.text.starts_with("半角"))
        .ok_or_else(|| format!("no width entry in the menu: {:?}", area.items))?;
    client
        .activate_status_item(CONTEXT, width.id)
        .map_err(|step| format!("menu switch: {step}"))?;
    wait_for_states(client, CONTEXT, "menu", &["● 全角", "繁体"])?;
    wait_for_states(client, NEW_CONTEXT, "another window", &["● 全角", "繁体"])?;
    Ok(())
}

/// Deploying shows as running, then ends without an error, and keeps the
/// switches.
fn deploy(client: &mut EngineClient) -> Result<(), String> {
    let area = client
        .status_area(CONTEXT)
        .map_err(|step| format!("deploy menu: {step}"))?;
    let item = area
        .items
        .iter()
        .find(|item| item.task)
        .ok_or_else(|| format!("no deploy entry in the menu: {:?}", area.items))?;
    let mut task = client
        .activate_status_item(CONTEXT, item.id)
        .map_err(|step| format!("deploy: {step}"))?
        .task;
    let started = task == StatusTask::Running;
    let deadline = deadline_after(60_000);
    while task == StatusTask::Running && deadline_has_time_remaining(deadline) {
        std::thread::sleep(Duration::from_millis(100));
        if let Ok(area) = client.status_area(CONTEXT) {
            task = area.task;
        }
    }
    if !started || task != StatusTask::None {
        return Err(format!("deploy: started={started}, ended as {task:?}"));
    }
    wait_for_states(client, CONTEXT, "after deploying", &["● 全角", "繁体"])?;
    Ok(())
}

pub(super) fn run_rime_switches_main(engine_path: &Path) -> Result<(), String> {
    let identity = identity_security()?;
    let mut process = start_and_settle(engine_path, 1, false, 0, None, true)?;
    let mut client = connect_engine(&identity, engine_path)?;
    let changed = change_switches(&mut client);
    client.close();
    // Killed, not stopped: a switch must be saved as soon as it changes.
    let _ = process.child.kill();
    let _ = process.child.wait();
    changed?;

    let notices = std::env::temp_dir().join(format!(
        "fcitx5-engine-e2e-notices-{}.log",
        std::process::id()
    ));
    let log = std::fs::File::create(&notices)
        .map_err(|error| format!("notice log could not be created: {error}"))?;
    let mut process = start_and_settle(engine_path, 2, false, 0, Some(log), true)?;
    let mut client = connect_engine(&identity, engine_path)?;
    let result = (|| {
        let kept = ["● 全角", "繁体"];
        wait_for_states(&mut client, CONTEXT, "after a restart", &kept)?;
        select_schema(&mut client, "Second probe")?;
        wait_for_states(&mut client, CONTEXT, "in another scheme", &kept)?;
        select_schema(&mut client, "Lua probe")?;
        deploy(&mut client)
    })();
    client.close();
    if !process.stop_and_wait(Duration::from_secs(5)) && result.is_ok() {
        return Err("real engine did not stop after the switch check".to_owned());
    }
    let told = std::fs::read_to_string(&notices).unwrap_or_default();
    let _ = std::fs::remove_file(&notices);
    result?;
    deploy_notices(&told)
}

/// Deploying tells the user when it starts and when it is done, in that order.
fn deploy_notices(log: &str) -> Result<(), String> {
    let start = log.find("notice id=fcitx-rime-deploy-start");
    let done = log.rfind("notice id=fcitx-rime-deploy-success");
    match (start, done) {
        (Some(start), Some(done)) if start < done => Ok(()),
        _ => Err(format!(
            "deploying did not tell the user about its start and end: {log}"
        )),
    }
}
