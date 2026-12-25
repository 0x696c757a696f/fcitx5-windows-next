#![forbid(unsafe_code)]

//! Any Rime scheme: the engine must stay alive through typing, every menu entry,
//! deploying and a restart. Nothing here knows what the scheme's keys or switches mean.

use super::*;
use fcitx5_protocol_core::StatusTask;

const CONTEXT: u64 = 0x1414_3100;

fn key(client: &mut EngineClient, step: &str, virtual_key: u32, flags: u32) -> Result<(), String> {
    client
        .process_key(CONTEXT, virtual_key, flags, 0)
        .map(|_| ())
        .ok_or_else(|| format!("{step}: the engine stopped answering at key {virtual_key:#x}"))
}

/// Letters in runs, digits, punctuation with and without Shift, and the editing keys.
fn type_everything(client: &mut EngineClient, step: &str) -> Result<(), String> {
    for word in [
        "nihao", "shurufa", "zhongwen", "ceshi", "aa", "bbb", "qwer", "zxcv", "ov", "date", "time",
    ] {
        for letter in word.bytes() {
            key(client, step, u32::from(letter.to_ascii_uppercase()), 0)?;
        }
        key(client, step, VK_SPACE, 0)?;
    }
    for letter in b'A'..=b'Z' {
        key(client, step, u32::from(letter), 0)?;
        key(client, step, u32::from(letter), 0)?;
        key(client, step, VK_BACK, 0)?;
        key(client, step, VK_ESCAPE, 0)?;
    }
    let punctuation = [
        VK_OEM_1,
        0xBB,
        0xBC,
        0xBD,
        VK_OEM_PERIOD,
        0xBF,
        VK_OEM_3,
        0xDB,
        0xDC,
        0xDD,
        VK_OEM_7,
    ];
    for flags in [0, KEY_FLAG_SHIFT] {
        for digit in b'0'..=b'9' {
            key(client, step, u32::from(digit), flags)?;
        }
        for mark in punctuation {
            key(client, step, mark, flags)?;
            key(client, step, VK_ESCAPE, 0)?;
        }
    }
    for letter in "ni".bytes() {
        key(client, step, u32::from(letter.to_ascii_uppercase()), 0)?;
    }
    for edit in [
        VK_DOWN, VK_UP, VK_NEXT, VK_PRIOR, VK_LEFT, VK_RIGHT, VK_RETURN,
    ] {
        key(client, step, edit, 0)?;
    }
    key(client, step, u32::from(b'N'), 0)?;
    key(client, step, VK_SHIFT, 0)?;
    key(client, step, VK_SHIFT, KEY_FLAG_RELEASE)?;
    key(client, step, VK_SHIFT, 0)?;
    key(client, step, VK_SHIFT, KEY_FLAG_RELEASE)?;
    key(client, step, VK_ESCAPE, 0)
}

/// Waits until the entry's background work is over. While Rime deploys, the engine may not
/// answer a status query in time; that is not an engine that died, as long as it answers
/// again. Returns how long the engine stayed silent.
fn wait_for_task(client: &mut EngineClient, step: &str) -> Result<Duration, String> {
    let deadline = deadline_after(180_000);
    let mut silent_since: Option<Instant> = None;
    let mut silent = Duration::ZERO;
    loop {
        match client.status_area(CONTEXT) {
            Ok(area) => {
                if let Some(since) = silent_since.take() {
                    silent += since.elapsed();
                }
                if area.task != StatusTask::Running {
                    return Ok(silent);
                }
            }
            Err(_) => {
                silent_since.get_or_insert_with(Instant::now);
            }
        }
        if !deadline_has_time_remaining(deadline) {
            return Err(format!(
                "{step}: the task did not end (the engine was silent for {silent:?})"
            ));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Runs every entry of the indicator's menu once, the background tasks last.
fn walk_menu(client: &mut EngineClient) -> Result<(), String> {
    let area = client
        .status_area(CONTEXT)
        .map_err(|failed| format!("menu: {failed}"))?;
    println!(
        "scheme-walk scheme={} entries={}",
        area.sub_mode,
        area.items.len()
    );
    let (tasks, switches): (Vec<_>, Vec<_>) = area.items.iter().partition(|item| item.task);
    for item in switches.iter().chain(&tasks) {
        let step = format!("menu entry {:?}", item.text);
        client
            .activate_status_item(CONTEXT, item.id)
            .map_err(|failed| format!("{step}: {failed}"))?;
        let silent = wait_for_task(client, &step)?;
        if !silent.is_zero() {
            println!(
                "scheme-walk entry={:?} engine-silent-ms={}",
                item.text,
                silent.as_millis()
            );
        }
        type_everything(client, &step)?;
    }
    Ok(())
}

pub(super) fn run_scheme_walk_main(engine_path: &Path) -> Result<(), String> {
    let identity = identity_security()?;
    let mut process = start_and_settle(engine_path, 1, false, 0, None, true)?;
    let mut client = connect_engine(&identity, engine_path)?;
    let walked = type_everything(&mut client, "first typing").and_then(|()| walk_menu(&mut client));
    client.close();
    // Killed, as an update or a crash ends it.
    let _ = process.child.kill();
    let _ = process.child.wait();
    walked?;

    let mut process = start_and_settle(engine_path, 2, false, 0, None, true)?;
    let mut client = connect_engine(&identity, engine_path)?;
    let result = type_everything(&mut client, "after a restart");
    client.close();
    if !process.stop_and_wait(Duration::from_secs(5)) && result.is_ok() {
        return Err("real engine did not stop after the scheme walk".to_owned());
    }
    result?;
    println!("scheme-walk ok");
    Ok(())
}
