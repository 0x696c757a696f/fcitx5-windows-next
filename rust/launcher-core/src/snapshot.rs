#![forbid(unsafe_code)]

//! The launcher state kept on disk, and where its programs are.

use super::*;

pub(super) fn launcher_state(value: u32) -> Option<LauncherState> {
    match value {
        0 => Some(LauncherState::Normal),
        1 => Some(LauncherState::UserStopped),
        2 => Some(LauncherState::Updating),
        3 => Some(LauncherState::Uninstalling),
        4 => Some(LauncherState::CrashBackoff),
        5 => Some(LauncherState::SafeMode),
        _ => None,
    }
}

pub(super) fn state_name(state: LauncherState) -> &'static str {
    match state {
        LauncherState::Normal => "normal",
        LauncherState::UserStopped => "user-stopped",
        LauncherState::Updating => "updating",
        LauncherState::Uninstalling => "uninstalling",
        LauncherState::CrashBackoff => "crash-backoff",
        LauncherState::SafeMode => "safe-mode",
    }
}

pub(super) fn parse_state_name(value: &str) -> Option<LauncherState> {
    match value {
        "normal" => Some(LauncherState::Normal),
        "user-stopped" => Some(LauncherState::UserStopped),
        "updating" => Some(LauncherState::Updating),
        "uninstalling" => Some(LauncherState::Uninstalling),
        "crash-backoff" => Some(LauncherState::CrashBackoff),
        "safe-mode" => Some(LauncherState::SafeMode),
        _ => None,
    }
}

pub(super) fn line_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let marker = format!("{key}=");
    text.lines().find_map(|line| {
        line.strip_suffix('\r')
            .unwrap_or(line)
            .strip_prefix(&marker)
    })
}

pub(super) fn parse_unsigned(value: &str) -> Option<u64> {
    (!value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())).then_some(())?;
    value.bytes().try_fold(0_u64, |result, byte| {
        result.checked_mul(10)?.checked_add(u64::from(byte - b'0'))
    })
}

pub(super) fn parse_snapshot(text: &str) -> Option<Fcitx5LauncherSnapshot> {
    if let Some(state) = text.strip_suffix('\n').and_then(parse_state_name) {
        return Some(Fcitx5LauncherSnapshot {
            state: state as u32,
            consecutive_startup_crashes: 0,
            next_start_allowed_milliseconds: 0,
        });
    }
    let crashes = parse_unsigned(line_value(text, "consecutive_startup_crashes")?)?;
    (line_value(text, "format_version")? == "2" && crashes <= u64::from(u32::MAX)).then_some(
        Fcitx5LauncherSnapshot {
            state: parse_state_name(line_value(text, "state")?)? as u32,
            consecutive_startup_crashes: crashes as u32,
            next_start_allowed_milliseconds: parse_unsigned(line_value(
                text,
                "next_start_allowed_ms",
            )?)?,
        },
    )
}

pub(super) fn serialize_snapshot(snapshot: Fcitx5LauncherSnapshot) -> Option<String> {
    Some(format!(
        "format_version=2\nstate={}\nconsecutive_startup_crashes={}\nnext_start_allowed_ms={}\n",
        state_name(launcher_state(snapshot.state)?),
        snapshot.consecutive_startup_crashes,
        snapshot.next_start_allowed_milliseconds
    ))
}

pub(super) fn is_absolute_windows_path(path: &Path) -> bool {
    let path = path.as_os_str().encode_wide().collect::<Vec<_>>();
    path.len() >= 3
        && ((u16::from(b'A')..=u16::from(b'Z')).contains(&path[0])
            || (u16::from(b'a')..=u16::from(b'z')).contains(&path[0]))
        && path[1] == u16::from(b':')
        && matches!(path[2], value if value == u16::from(b'\\') || value == u16::from(b'/'))
}

pub(super) fn resolve_default_process_paths(
    directory: &Path,
    generation: &OsStr,
) -> (PathBuf, PathBuf) {
    let root = if directory.file_name() == Some(OsStr::new("bin")) {
        directory.parent().unwrap_or(directory)
    } else {
        directory
    };
    let runtime = root.join("runtime").join(generation).join("bin");
    let engine = runtime.join("fcitx5-engine.exe");
    let ui = runtime.join("fcitx5-ui.exe");
    if engine.exists() && ui.exists() {
        (engine, ui)
    } else {
        (
            directory.join("fcitx5-engine.exe"),
            directory.join("fcitx5-ui.exe"),
        )
    }
}

/// The launcher of the current runtime generation, when this launcher is the top-level
/// `bin` copy of an installation that has one. The sign-in entry and the portable "Start
/// Fcitx5" start the top-level copy; it hands over to the generation copy so no long-running
/// process keeps files in the top-level `bin` open, and an update can replace them while the
/// input method keeps running.
#[must_use]
pub fn generation_launcher_for(
    options: &LauncherOptions,
    executable_directory: &Path,
) -> Option<PathBuf> {
    if !options.installed_defaults
        || options.engine_path.is_some()
        || options.ui_path.is_some()
        || options.generation.is_some()
        || options.state_file.is_some()
    {
        return None;
    }
    generation_launcher_in(executable_directory, &generation(options))
}

pub(super) fn generation_launcher_in(
    executable_directory: &Path,
    generation: &OsStr,
) -> Option<PathBuf> {
    if executable_directory.file_name() != Some(OsStr::new("bin")) || generation.is_empty() {
        return None;
    }
    let bin = executable_directory
        .parent()?
        .join("runtime")
        .join(generation)
        .join("bin");
    let launcher = bin.join("fcitx5-launcher.exe");
    (launcher.is_file()
        && bin.join("fcitx5-engine.exe").is_file()
        && bin.join("fcitx5-ui.exe").is_file())
    .then_some(launcher)
}

pub(super) fn temporary_path(path: &Path) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(format!(
        ".tmp.{}.{}",
        std::process::id(),
        TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    PathBuf::from(value)
}

pub(super) fn load_snapshot_from_path(path: &Path) -> Result<Fcitx5LauncherSnapshot, u32> {
    if path.as_os_str().is_empty() {
        return Err(3);
    }
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(0),
        Err(_) => return Err(3),
    };
    let mut bytes = Vec::with_capacity(256);
    if file.take(256).read_to_end(&mut bytes).is_err() {
        return Err(3);
    }
    std::str::from_utf8(&bytes)
        .ok()
        .and_then(parse_snapshot)
        .ok_or(2)
}

pub(super) fn save_snapshot_to_path(path: &Path, snapshot: Fcitx5LauncherSnapshot) -> bool {
    let Some(text) = serialize_snapshot(snapshot) else {
        return false;
    };
    let temporary = temporary_path(path);
    let published = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })()
    .is_ok();
    if !published {
        let _ = fs::remove_file(temporary);
    }
    published
}

pub(super) fn default_state_store_path() -> Option<PathBuf> {
    let directory = default_fcitx5_data_root_for_current_process()?;
    fs::create_dir_all(&directory).ok()?;
    Some(directory.join(STATE_FILE_NAME))
}
