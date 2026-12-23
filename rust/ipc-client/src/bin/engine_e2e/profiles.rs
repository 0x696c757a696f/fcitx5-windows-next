#![forbid(unsafe_code)]

//! Checks that start their own engine with their own configuration.

use super::*;

pub(super) fn config_text(client: &mut EngineClient, uri: &str) -> Result<String, String> {
    let payload = client
        .config(fcitx5_protocol_core::ConfigOperation::Get, uri, "")
        .ok_or_else(|| format!("{uri} did not answer"))?;
    String::from_utf8(payload).map_err(|_| format!("{uri} answered with invalid UTF-8"))
}

/// The profile's config.toml selects zh-CN for Settings: the engine must
/// show Fcitx's own texts in that language, including those of addons whose
/// catalogs the build placed in a build-machine directory.
pub(super) fn run_i18n(client: &mut EngineClient) -> Result<(), String> {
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
pub(super) fn json_string_field(json: &str, name: &str) -> Option<String> {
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

pub(super) fn run_i18n_main(engine_path: &Path) -> Result<(), String> {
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
pub(super) fn run_hangul(client: &mut EngineClient) -> Result<(), String> {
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

pub(super) fn run_hangul_main(engine_path: &Path) -> Result<(), String> {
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

pub(super) fn write_input_methods(config: &Path, default: &str) -> Result<(), String> {
    write_enabled_input_methods(config, &["pinyin", "shuangpin"], default)
}

pub(super) fn write_enabled_input_methods(
    config: &Path,
    enabled: &[&str],
    default: &str,
) -> Result<(), String> {
    let text = format!(
        "format_version = 1\n\n[input_methods]\nenabled = {enabled:?}\ndefault = \"{default}\"\n"
    );
    std::fs::write(config, text).map_err(|error| format!("write {}: {error}", config.display()))
}

pub(super) fn focused_input_method(client: &mut EngineClient) -> String {
    client.query_status().map_or_else(
        || "unknown".to_owned(),
        |status| utf8(&status.input_method_id),
    )
}

/// Settings writes a new default while a window sits on another input method
/// after a hotkey switch. That window must move to the new default too, not
/// only windows that were never switched.
pub(super) fn run_default_switch(client: &mut EngineClient, config: &Path) -> Result<(), String> {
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

pub(super) fn run_default_switch_main(engine_path: &Path) -> Result<(), String> {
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
pub(super) fn switch_and_type(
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
pub(super) fn run_input_method_release(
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

pub(super) fn run_input_method_release_main(engine_path: &Path) -> Result<(), String> {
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
pub(super) fn run_safe_mode_fallback_main(engine_path: &Path) -> Result<(), String> {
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
pub(super) fn run_running_engine_main(engine_path: &Path) -> Result<(), String> {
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
