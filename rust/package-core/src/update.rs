#![forbid(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![allow(clippy::missing_safety_doc)]

use super::win32_fs_adapter;
use super::{path_contains_reparse_component, JsonParser, JsonValue, PackageId};
use std::ffi::OsString;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

const TSF_UPDATE_RESULT_PATH_U16: usize = 32768;
const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_PATH_NOT_FOUND: i32 = 3;
const ERROR_ACCESS_DENIED: i32 = 5;
const ERROR_SHARING_VIOLATION: i32 = 32;
const ERROR_LOCK_VIOLATION: i32 = 33;

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fcitx5UpdateOwner {
    Builtin = 0,
    Chocolatey = 1,
    Winget = 2,
    Enterprise = 3,
    Manual = 4,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Fcitx5DeploymentState {
    pub format_version: u32,
    pub channel: [u8; 65],
    pub owner: u32,
    pub current: [u8; 65],
    pub previous: [u8; 65],
    pub pending: [u8; 65],
    pub healthy: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Fcitx5GenerationState {
    pub format_version: u32,
    pub current_generation: [u8; 33],
    pub previous_generation: [u8; 33],
    pub build_id: [u8; 65],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Fcitx5StringResult {
    pub status: i32,
    pub error_code: [u8; 64],
    pub error_message: [u8; 512],
    pub value: [u8; 65],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Fcitx5TsfDllUpdateResult {
    pub status: i32,
    pub old_dll_renamed: u8,
    pub new_dll_installed: u8,
    pub old_cleanup_pending: u8,
    pub old_cleanup_scheduled_for_reboot: u8,
    pub renamed_old_path: [u16; TSF_UPDATE_RESULT_PATH_U16],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Fcitx5RuntimeGenerationInstallResult {
    pub status: i32,
    pub runtime_installed: u8,
    pub tsf_x64_installed: u8,
    pub tsf_x86_installed: u8,
    pub current_published: u8,
    pub tsf_x64_old_dll_renamed: u8,
    pub tsf_x64_old_cleanup_pending: u8,
    pub tsf_x64_old_cleanup_scheduled_for_reboot: u8,
    pub tsf_x86_old_dll_renamed: u8,
    pub tsf_x86_old_cleanup_pending: u8,
    pub tsf_x86_old_cleanup_scheduled_for_reboot: u8,
    pub generation_directory: [u16; TSF_UPDATE_RESULT_PATH_U16],
}

#[derive(Clone, Copy)]
struct TsfDllUpdateSummary {
    old_dll_renamed: u8,
    new_dll_installed: u8,
    old_cleanup_pending: u8,
    old_cleanup_scheduled_for_reboot: u8,
}

fn write_ascii<const N: usize>(buffer: &mut [u8; N], value: &str) -> bool {
    if value.len() >= N {
        return false;
    }
    buffer.fill(0);
    buffer[..value.len()].copy_from_slice(value.as_bytes());
    true
}

pub fn owner_name(owner: Fcitx5UpdateOwner) -> &'static str {
    match owner {
        Fcitx5UpdateOwner::Builtin => "builtin",
        Fcitx5UpdateOwner::Chocolatey => "chocolatey",
        Fcitx5UpdateOwner::Winget => "winget",
        Fcitx5UpdateOwner::Enterprise => "enterprise",
        Fcitx5UpdateOwner::Manual => "manual",
    }
}

pub fn parse_owner(value: &str) -> Option<Fcitx5UpdateOwner> {
    match value {
        "builtin" => Some(Fcitx5UpdateOwner::Builtin),
        "chocolatey" => Some(Fcitx5UpdateOwner::Chocolatey),
        "winget" => Some(Fcitx5UpdateOwner::Winget),
        "enterprise" => Some(Fcitx5UpdateOwner::Enterprise),
        "manual" => Some(Fcitx5UpdateOwner::Manual),
        _ => None,
    }
}

fn token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_uppercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'.' | b'-' | b'_' | b'+')
        })
}

fn generation_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn write_wide_path<const N: usize>(buffer: &mut [u16; N], path: &Path) -> bool {
    let value = path.as_os_str().encode_wide().collect::<Vec<_>>();
    if value.len() >= N {
        return false;
    }
    buffer.fill(0);
    buffer[..value.len()].copy_from_slice(&value);
    true
}

fn state_path(root: &Path) -> PathBuf {
    root.join("deployment.json")
}

fn update_owner_path(root: &Path) -> PathBuf {
    root.join("update-owner.json")
}

fn publish_text(path: &Path, text: &str) -> Result<(), String> {
    fs::create_dir_all(path.parent().ok_or("deployment path is invalid")?)
        .map_err(|_| "deployment publication failed".to_owned())?;
    let temporary = path.with_extension("json.new");
    fs::write(&temporary, text).map_err(|_| "deployment publication failed".to_owned())?;
    win32_fs_adapter::replace_file(&temporary, path).map_err(|_| {
        let _ = fs::remove_file(&temporary);
        "deployment publication failed".to_owned()
    })?;
    Ok(())
}

fn required_string(object: &[(String, JsonValue)], key: &str) -> Result<String, String> {
    object
        .iter()
        .find(|(candidate, _)| candidate == key)
        .and_then(|(_, value)| value.as_string())
        .map(|value| value.to_owned())
        .ok_or_else(|| "deployment state schema is invalid".to_owned())
}

fn required_bool(object: &[(String, JsonValue)], key: &str) -> Result<bool, String> {
    match object
        .iter()
        .find(|(candidate, _)| candidate == key)
        .map(|(_, value)| value)
    {
        Some(JsonValue::Bool(value)) => Ok(*value),
        Some(_) => Err("deployment state schema is invalid".to_owned()),
        None => Err("deployment state schema is invalid".to_owned()),
    }
}

fn required_number(object: &[(String, JsonValue)], key: &str) -> Result<u64, String> {
    object
        .iter()
        .find(|(candidate, _)| candidate == key)
        .and_then(|(_, value)| value.as_number())
        .ok_or_else(|| "deployment state schema is invalid".to_owned())
}

fn parse_update_owner(bytes: &str) -> Result<Fcitx5UpdateOwner, String> {
    let document = JsonParser::new(bytes)
        .parse()
        .map_err(|_| "update owner schema is invalid".to_owned())?;
    let object = document
        .as_object()
        .ok_or_else(|| "update owner schema is invalid".to_owned())?;
    if object.len() != 2
        || required_number(object, "format_version")? != 1
        || !object.iter().any(|(key, _)| key == "update_owner")
    {
        return Err("update owner schema is invalid".to_owned());
    }
    let owner = required_string(object, "update_owner")?;
    parse_owner(&owner).ok_or_else(|| "unknown update owner".to_owned())
}

pub fn read_update_owner(root: &Path) -> Result<Fcitx5UpdateOwner, String> {
    let path = update_owner_path(root);
    if !path.exists() {
        return Ok(Fcitx5UpdateOwner::Manual);
    }
    let bytes =
        fs::read_to_string(&path).map_err(|_| "update owner schema is invalid".to_owned())?;
    parse_update_owner(&bytes)
}

pub fn write_update_owner(root: &Path, owner: Fcitx5UpdateOwner) -> Result<(), String> {
    let text = format!(
        "{{\"format_version\":1,\"update_owner\":\"{}\"}}\n",
        owner_name(owner)
    );
    publish_text(&update_owner_path(root), &text)
}

pub fn read_deployment_state(root: &Path, channel: &str) -> Result<Fcitx5DeploymentState, String> {
    let path = state_path(root);
    if !path.exists() {
        let mut state = Fcitx5DeploymentState {
            format_version: 1,
            channel: [0; 65],
            owner: Fcitx5UpdateOwner::Manual as u32,
            current: [0; 65],
            previous: [0; 65],
            pending: [0; 65],
            healthy: 0,
        };
        let owner = read_update_owner(root)?;
        state.owner = owner as u32;
        let _ = write_ascii(&mut state.channel, channel);
        return Ok(state);
    }
    let bytes = fs::read_to_string(&path).map_err(|_| "deployment state read failed".to_owned())?;
    let document = JsonParser::new(&bytes)
        .parse()
        .map_err(|_| "deployment state schema is invalid".to_owned())?;
    let object = document
        .as_object()
        .ok_or_else(|| "deployment state schema is invalid".to_owned())?;
    let expected = [
        "format_version",
        "channel",
        "update_owner",
        "current",
        "previous",
        "pending",
        "healthy",
    ];
    if object.len() != expected.len() {
        return Err("deployment state schema is invalid".to_owned());
    }
    for key in expected {
        if !object.iter().any(|(candidate, _)| candidate == key) {
            return Err("deployment state schema is invalid".to_owned());
        }
    }
    if required_number(object, "format_version")? != 1 {
        return Err("deployment state schema is invalid".to_owned());
    }
    let channel_value = required_string(object, "channel")?;
    let owner_value = parse_owner(&required_string(object, "update_owner")?)
        .ok_or_else(|| "deployment state schema is invalid".to_owned())?;
    let current = required_string(object, "current")?;
    let previous = required_string(object, "previous")?;
    let pending = required_string(object, "pending")?;
    let healthy = required_bool(object, "healthy")?;
    if channel_value != channel
        || (!current.is_empty() && !token(&current))
        || (!previous.is_empty() && !token(&previous))
        || (!pending.is_empty() && !token(&pending))
    {
        return Err("deployment state identity is invalid".to_owned());
    }
    let mut result = Fcitx5DeploymentState {
        format_version: 1,
        channel: [0; 65],
        owner: owner_value as u32,
        current: [0; 65],
        previous: [0; 65],
        pending: [0; 65],
        healthy: healthy as u8,
    };
    let _ = write_ascii(&mut result.channel, &channel_value);
    let _ = write_ascii(&mut result.current, &current);
    let _ = write_ascii(&mut result.previous, &previous);
    let _ = write_ascii(&mut result.pending, &pending);
    Ok(result)
}

fn write_deployment_state(root: &Path, state: &Fcitx5DeploymentState) -> Result<(), String> {
    let channel = String::from_utf8(
        state
            .channel
            .iter()
            .copied()
            .take_while(|byte| *byte != 0)
            .collect(),
    )
    .map_err(|_| "deployment state schema is invalid".to_owned())?;
    let current = String::from_utf8(
        state
            .current
            .iter()
            .copied()
            .take_while(|byte| *byte != 0)
            .collect(),
    )
    .map_err(|_| "deployment state schema is invalid".to_owned())?;
    let previous = String::from_utf8(
        state
            .previous
            .iter()
            .copied()
            .take_while(|byte| *byte != 0)
            .collect(),
    )
    .map_err(|_| "deployment state schema is invalid".to_owned())?;
    let pending = String::from_utf8(
        state
            .pending
            .iter()
            .copied()
            .take_while(|byte| *byte != 0)
            .collect(),
    )
    .map_err(|_| "deployment state schema is invalid".to_owned())?;
    let owner = match state.owner {
        0 => "builtin",
        1 => "chocolatey",
        2 => "winget",
        3 => "enterprise",
        4 => "manual",
        _ => return Err("deployment state schema is invalid".to_owned()),
    };
    let text = format!(
            "{{\"format_version\":1,\"channel\":\"{}\",\"update_owner\":\"{}\",\"current\":\"{}\",\"previous\":\"{}\",\"pending\":\"{}\",\"healthy\":{}}}\n",
            channel, owner, current, previous, pending, if state.healthy != 0 { "true" } else { "false" }
        );
    publish_text(&state_path(root), &text)
}

pub fn begin_activation(
    root: &Path,
    channel: &str,
    version: &str,
    caller: Fcitx5UpdateOwner,
) -> Result<(), String> {
    if !token(version) {
        return Err("release version is invalid".to_owned());
    }
    let mut state = read_deployment_state(root, channel)?;
    let owner = read_update_owner(root)?;
    if owner != caller || owner != Fcitx5UpdateOwner::Builtin {
        return Err("builtin updater does not own Core updates".to_owned());
    }
    let current = state
        .current
        .iter()
        .copied()
        .take_while(|byte| *byte != 0)
        .collect::<Vec<_>>();
    let pending = state
        .pending
        .iter()
        .copied()
        .take_while(|byte| *byte != 0)
        .collect::<Vec<_>>();
    if !pending.is_empty() {
        return Err("another activation is pending".to_owned());
    }
    let previous = state
        .previous
        .iter()
        .copied()
        .take_while(|byte| *byte != 0)
        .collect::<Vec<_>>();
    let healthy = state.healthy != 0;
    if healthy {
        let _ = write_ascii(
            &mut state.previous,
            std::str::from_utf8(&current).unwrap_or(""),
        );
    } else {
        state.previous = [0; 65];
        let _ = write_ascii(
            &mut state.previous,
            std::str::from_utf8(&previous).unwrap_or(""),
        );
    }
    let _ = write_ascii(&mut state.current, version);
    let _ = write_ascii(&mut state.pending, version);
    state.healthy = 0;
    write_deployment_state(root, &state)
}

pub fn mark_current_healthy(root: &Path, channel: &str) -> Result<(), String> {
    let mut state = read_deployment_state(root, channel)?;
    let current_bytes = state
        .current
        .iter()
        .copied()
        .take_while(|byte| *byte != 0)
        .collect::<Vec<_>>();
    let pending_bytes = state
        .pending
        .iter()
        .copied()
        .take_while(|byte| *byte != 0)
        .collect::<Vec<_>>();
    let current = std::str::from_utf8(&current_bytes).unwrap_or("");
    let pending = std::str::from_utf8(&pending_bytes).unwrap_or("");
    if pending.is_empty() || pending != current {
        return Err("no matching pending release".to_owned());
    }
    state.pending = [0; 65];
    state.healthy = 1;
    write_deployment_state(root, &state)
}

pub fn rollback_target(root: &Path, channel: &str) -> Result<String, String> {
    let state = read_deployment_state(root, channel)?;
    let previous_bytes = state
        .previous
        .iter()
        .copied()
        .take_while(|byte| *byte != 0)
        .collect::<Vec<_>>();
    let current_bytes = state
        .current
        .iter()
        .copied()
        .take_while(|byte| *byte != 0)
        .collect::<Vec<_>>();
    let previous = std::str::from_utf8(&previous_bytes).unwrap_or("");
    let current = std::str::from_utf8(&current_bytes).unwrap_or("");
    if previous.is_empty() || previous == current {
        return Err("no previous-known-good release exists".to_owned());
    }
    Ok(previous.to_owned())
}

pub fn finish_rollback(root: &Path, channel: &str) -> Result<(), String> {
    let mut state = read_deployment_state(root, channel)?;
    let target = rollback_target(root, channel)?;
    let _ = write_ascii(&mut state.current, &target);
    state.previous = [0; 65];
    state.pending = [0; 65];
    state.healthy = 1;
    write_deployment_state(root, &state)
}

pub fn clear_previous_known_good(root: &Path, channel: &str) -> Result<(), String> {
    let mut state = read_deployment_state(root, channel)?;
    if state.healthy == 0
        || !state
            .pending
            .iter()
            .copied()
            .take_while(|byte| *byte != 0)
            .collect::<Vec<_>>()
            .is_empty()
    {
        return Err("deployment is not stable".to_owned());
    }
    state.previous = [0; 65];
    write_deployment_state(root, &state)
}

/// What tsf/arm64 holds, in install order: one DLL per architecture an ARM64
/// Windows app can have, then the registered DLL that forwards to them.
const ARM64_TSF_DLLS: [&str; 3] = [
    "fcitx5-tsf-arm64.dll",
    "fcitx5-tsf-x64.dll",
    "fcitx5-tsf.dll",
];

fn old_tsf_name(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    name.len() > "fcitx5-tsf.old.".len() + ".dll".len()
        && name.starts_with("fcitx5-tsf.old.")
        && name.ends_with(".dll")
}

fn validate_tsf_update_inputs(
    registered_dll_path: &Path,
    verified_new_dll_path: &Path,
    generation: &str,
) -> Result<(), String> {
    if !registered_dll_path.is_absolute()
        || !registered_dll_path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == "fcitx5-tsf.dll" || ARM64_TSF_DLLS.contains(&name))
        || registered_dll_path.parent().is_none()
    {
        return Err("registered TSF DLL path is invalid".to_owned());
    }
    if !verified_new_dll_path.is_absolute()
        || !verified_new_dll_path.is_file()
        || path_contains_reparse_component(verified_new_dll_path)
            .map_err(|_| "verified TSF DLL path is invalid".to_owned())?
    {
        return Err("verified TSF DLL path is invalid".to_owned());
    }
    if !generation_token(generation) {
        return Err("TSF generation is invalid".to_owned());
    }
    Ok(())
}

fn unique_old_tsf_path(registered_dll_path: &Path, generation: &str) -> Result<PathBuf, String> {
    let directory = registered_dll_path
        .parent()
        .ok_or_else(|| "registered TSF DLL path is invalid".to_owned())?;
    let process_id = win32_fs_adapter::current_process_id();
    let tick = win32_fs_adapter::tick_count64();
    for attempt in 0..64_u32 {
        let candidate = directory.join(format!(
            "fcitx5-tsf.old.{generation}.{process_id}.{tick}.{attempt}.dll"
        ));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err("unable to allocate old TSF DLL path".to_owned())
}

fn cleanup_old_tsf_dll(path: &Path) -> Result<(bool, bool), String> {
    match win32_fs_adapter::delete_file(path) {
        Ok(()) => Ok((true, false)),
        Err(error) => match error.raw_os_error() {
            Some(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) => Ok((true, false)),
            Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION) => {
                let scheduled = win32_fs_adapter::schedule_delete_on_reboot(path).is_ok();
                Ok((false, scheduled))
            }
            _ => Ok((false, false)),
        },
    }
}

fn restore_renamed_tsf(registered_dll_path: &Path, renamed_old_path: &Path) {
    if renamed_old_path.as_os_str().is_empty()
        || !renamed_old_path.exists()
        || registered_dll_path.exists()
    {
        return;
    }
    let _ = win32_fs_adapter::replace_file(renamed_old_path, registered_dll_path);
}

pub fn install_tsf_dll_generation(
    registered_dll_path: &Path,
    verified_new_dll_path: &Path,
    generation: &str,
) -> Result<Fcitx5TsfDllUpdateResult, String> {
    validate_tsf_update_inputs(registered_dll_path, verified_new_dll_path, generation)?;
    fs::create_dir_all(
        registered_dll_path
            .parent()
            .ok_or_else(|| "registered TSF DLL path is invalid".to_owned())?,
    )
    .map_err(|_| "registered TSF DLL path is invalid".to_owned())?;
    let mut result = Fcitx5TsfDllUpdateResult {
        status: 0,
        old_dll_renamed: 0,
        new_dll_installed: 0,
        old_cleanup_pending: 0,
        old_cleanup_scheduled_for_reboot: 0,
        renamed_old_path: [0; TSF_UPDATE_RESULT_PATH_U16],
    };
    let mut renamed_old_path = PathBuf::new();
    if registered_dll_path.exists() {
        if !registered_dll_path.is_file() {
            return Err("registered TSF DLL path is not a regular file".to_owned());
        }
        renamed_old_path = unique_old_tsf_path(registered_dll_path, generation)?;
        win32_fs_adapter::move_file(registered_dll_path, &renamed_old_path)
            .map_err(|_| "old TSF DLL rename failed".to_owned())?;
        result.old_dll_renamed = 1;
        if !write_wide_path(&mut result.renamed_old_path, &renamed_old_path) {
            restore_renamed_tsf(registered_dll_path, &renamed_old_path);
            return Err("old TSF DLL path is too long".to_owned());
        }
    }

    let mut temporary_name = OsString::from(registered_dll_path.as_os_str());
    temporary_name.push(format!(
        ".new.{}.{}",
        win32_fs_adapter::current_process_id(),
        win32_fs_adapter::tick_count64()
    ));
    let temporary = PathBuf::from(temporary_name);
    let staged = (|| {
        fs::copy(verified_new_dll_path, &temporary)
            .map_err(|_| "new TSF DLL staging copy failed".to_owned())?;
        win32_fs_adapter::replace_file(&temporary, registered_dll_path)
            .map_err(|_| "new TSF DLL publication failed".to_owned())?;
        publish_text(
            &registered_dll_path
                .parent()
                .ok_or_else(|| "registered TSF DLL path is invalid".to_owned())?
                .join("fcitx5-tsf.generation"),
            &format!("{generation}\n"),
        )
        .map_err(|_| "TSF generation publication failed".to_owned())?;
        Ok::<(), String>(())
    })();
    if let Err(error) = staged {
        let _ = fs::remove_file(&temporary);
        restore_renamed_tsf(registered_dll_path, &renamed_old_path);
        return Err(error);
    }
    result.new_dll_installed = 1;
    if result.old_dll_renamed != 0 {
        let (removed, scheduled) = cleanup_old_tsf_dll(&renamed_old_path)?;
        if !removed {
            result.old_cleanup_pending = 1;
            result.old_cleanup_scheduled_for_reboot = scheduled as u8;
        }
    }
    Ok(result)
}

fn install_tsf_dll_generation_summary(
    registered_dll_path: &Path,
    verified_new_dll_path: &Path,
    generation: &str,
) -> Result<TsfDllUpdateSummary, String> {
    validate_tsf_update_inputs(registered_dll_path, verified_new_dll_path, generation)?;
    fs::create_dir_all(
        registered_dll_path
            .parent()
            .ok_or_else(|| "registered TSF DLL path is invalid".to_owned())?,
    )
    .map_err(|_| "registered TSF DLL path is invalid".to_owned())?;
    let mut result = TsfDllUpdateSummary {
        old_dll_renamed: 0,
        new_dll_installed: 0,
        old_cleanup_pending: 0,
        old_cleanup_scheduled_for_reboot: 0,
    };
    let mut renamed_old_path = PathBuf::new();
    if registered_dll_path.exists() {
        if !registered_dll_path.is_file() {
            return Err("registered TSF DLL path is not a regular file".to_owned());
        }
        renamed_old_path = unique_old_tsf_path(registered_dll_path, generation)?;
        win32_fs_adapter::move_file(registered_dll_path, &renamed_old_path)
            .map_err(|_| "old TSF DLL rename failed".to_owned())?;
        result.old_dll_renamed = 1;
    }

    let mut temporary_name = OsString::from(registered_dll_path.as_os_str());
    temporary_name.push(format!(
        ".new.{}.{}",
        win32_fs_adapter::current_process_id(),
        win32_fs_adapter::tick_count64()
    ));
    let temporary = PathBuf::from(temporary_name);
    let staged = (|| {
        fs::copy(verified_new_dll_path, &temporary)
            .map_err(|_| "new TSF DLL staging copy failed".to_owned())?;
        win32_fs_adapter::replace_file(&temporary, registered_dll_path)
            .map_err(|_| "new TSF DLL publication failed".to_owned())?;
        publish_text(
            &registered_dll_path
                .parent()
                .ok_or_else(|| "registered TSF DLL path is invalid".to_owned())?
                .join("fcitx5-tsf.generation"),
            &format!("{generation}\n"),
        )
        .map_err(|_| "TSF generation publication failed".to_owned())?;
        Ok::<(), String>(())
    })();
    if let Err(error) = staged {
        let _ = fs::remove_file(&temporary);
        restore_renamed_tsf(registered_dll_path, &renamed_old_path);
        return Err(error);
    }
    result.new_dll_installed = 1;
    if result.old_dll_renamed != 0 {
        let (removed, scheduled) = cleanup_old_tsf_dll(&renamed_old_path)?;
        if !removed {
            result.old_cleanup_pending = 1;
            result.old_cleanup_scheduled_for_reboot = scheduled as u8;
        }
    }
    Ok(result)
}

pub fn cleanup_old_tsf_dlls(tsf_arch_directory: &Path) -> Result<Vec<PathBuf>, String> {
    let mut pending = Vec::new();
    if !tsf_arch_directory.is_dir() {
        return Ok(pending);
    }
    for entry in
        fs::read_dir(tsf_arch_directory).map_err(|_| "old TSF DLL cleanup failed".to_owned())?
    {
        let entry = entry.map_err(|_| "old TSF DLL cleanup failed".to_owned())?;
        let path = entry.path();
        if !path.is_file() || !old_tsf_name(&path) {
            continue;
        }
        let (removed, _) = cleanup_old_tsf_dll(&path)?;
        if !removed {
            pending.push(path);
        }
    }
    Ok(pending)
}

fn empty_runtime_generation_install_result(status: i32) -> Fcitx5RuntimeGenerationInstallResult {
    Fcitx5RuntimeGenerationInstallResult {
        status,
        runtime_installed: 0,
        tsf_x64_installed: 0,
        tsf_x86_installed: 0,
        current_published: 0,
        tsf_x64_old_dll_renamed: 0,
        tsf_x64_old_cleanup_pending: 0,
        tsf_x64_old_cleanup_scheduled_for_reboot: 0,
        tsf_x86_old_dll_renamed: 0,
        tsf_x86_old_cleanup_pending: 0,
        tsf_x86_old_cleanup_scheduled_for_reboot: 0,
        generation_directory: [0; TSF_UPDATE_RESULT_PATH_U16],
    }
}

pub fn runtime_generation_directory(root: &Path, generation: &str) -> Result<PathBuf, String> {
    if !generation_token(generation) {
        return Err("runtime generation is invalid".to_owned());
    }
    Ok(root.join("runtime").join(generation))
}

fn runtime_payload_complete(root: &Path) -> bool {
    root.join("bin").join("fcitx5-engine.exe").is_file()
        && root.join("bin").join("fcitx5-launcher.exe").is_file()
        && root.join("bin").join("fcitx5-ui.exe").is_file()
        && root.join("lib").is_dir()
        && root.join("share").is_dir()
}

/// Copies `source`, or with `link_data` gives files other than programs and
/// libraries a second name instead of a second copy. Links keep the access
/// rights of the source, so only an installation's own files may be linked.
fn copy_directory_tree(source: &Path, destination: &Path, link_data: bool) -> Result<(), String> {
    if !source.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(destination)
        .map_err(|_| "runtime destination directory creation failed".to_owned())?;
    for entry in
        fs::read_dir(source).map_err(|_| "runtime source directory inspection failed".to_owned())?
    {
        let entry = entry.map_err(|_| "runtime source directory inspection failed".to_owned())?;
        let source_path = entry.path();
        if path_contains_reparse_component(&source_path).unwrap_or(true) {
            return Err("runtime source contains unsupported file type".to_owned());
        }
        let target_path = destination.join(entry.file_name());
        let metadata = fs::symlink_metadata(&source_path)
            .map_err(|_| "runtime source file inspection failed".to_owned())?;
        let file_type = metadata.file_type();
        if file_type.is_dir() {
            copy_directory_tree(&source_path, &target_path, link_data)?;
        } else if file_type.is_file() {
            fs::create_dir_all(
                target_path
                    .parent()
                    .ok_or_else(|| "runtime destination path is invalid".to_owned())?,
            )
            .map_err(|_| "runtime destination directory creation failed".to_owned())?;
            let program = source_path.extension().is_some_and(|extension| {
                extension.eq_ignore_ascii_case("exe") || extension.eq_ignore_ascii_case("dll")
            });
            if link_data && !program {
                crate::data_pack::link_or_copy(&source_path, &target_path)
            } else {
                fs::copy(&source_path, &target_path).map(|_| ())
            }
            .map_err(|_| "runtime payload copy failed".to_owned())?;
        } else {
            return Err("runtime source contains unsupported file type".to_owned());
        }
    }
    Ok(())
}

fn copy_optional_file(source: &Path, destination: &Path) -> Result<(), String> {
    if !source.is_file() {
        return Ok(());
    }
    fs::create_dir_all(
        destination
            .parent()
            .ok_or_else(|| "runtime destination path is invalid".to_owned())?,
    )
    .map_err(|_| "runtime destination directory creation failed".to_owned())?;
    fs::copy(source, destination).map_err(|_| "runtime payload copy failed".to_owned())?;
    Ok(())
}

/// `include_data` is false when an installation builds a generation from its own
/// top-level payload; dictionaries and other data then take their space once.
fn stage_runtime_payload(
    verified_payload_root: &Path,
    destination: &Path,
    include_data: bool,
) -> Result<(), String> {
    if !verified_payload_root.is_dir() {
        return Err("runtime generation payload is incomplete".to_owned());
    }
    copy_directory_tree(
        &verified_payload_root.join("bin"),
        &destination.join("bin"),
        false,
    )?;
    copy_directory_tree(
        &verified_payload_root.join("lib"),
        &destination.join("lib"),
        !include_data,
    )?;
    copy_directory_tree(
        &verified_payload_root.join("share"),
        &destination.join("share"),
        !include_data,
    )?;
    copy_directory_tree(
        &verified_payload_root.join("themes"),
        &destination.join("themes"),
        false,
    )?;
    if include_data {
        copy_directory_tree(
            &verified_payload_root.join("data"),
            &destination.join("data"),
            false,
        )?;
    } else {
        fs::create_dir_all(destination.join("data"))
            .map_err(|_| "runtime destination directory creation failed".to_owned())?;
    }
    copy_optional_file(
        &verified_payload_root.join("portable.flag"),
        &destination.join("portable.flag"),
    )
}

fn validate_runtime_generation_payload(verified_payload_root: &Path) -> Result<(), String> {
    if !verified_payload_root.is_dir()
        || !runtime_payload_complete(verified_payload_root)
        || !verified_payload_root
            .join("tsf")
            .join("x64")
            .join("fcitx5-tsf.dll")
            .is_file()
        || !verified_payload_root
            .join("tsf")
            .join("x86")
            .join("fcitx5-tsf.dll")
            .is_file()
    {
        return Err("runtime generation payload is incomplete".to_owned());
    }
    Ok(())
}

fn is_transient_publish_error(error: &std::io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
    )
}

fn publish_runtime_directory(
    verified_payload_root: &Path,
    destination: &Path,
    include_data: bool,
) -> Result<(), String> {
    let mut temporary_name = OsString::from(destination.as_os_str());
    temporary_name.push(format!(
        ".new.{}.{}",
        win32_fs_adapter::current_process_id(),
        win32_fs_adapter::tick_count64()
    ));
    let temporary = PathBuf::from(temporary_name);
    let _ = fs::remove_dir_all(&temporary);
    let published = (|| {
        stage_runtime_payload(verified_payload_root, &temporary, include_data)?;
        fs::create_dir_all(
            destination
                .parent()
                .ok_or_else(|| "runtime destination path is invalid".to_owned())?,
        )
        .map_err(|_| "runtime destination directory creation failed".to_owned())?;
        if destination.exists() {
            if !runtime_payload_complete(destination) {
                return Err("existing runtime generation is incomplete".to_owned());
            }
            let _ = fs::remove_dir_all(&temporary);
            return Ok(());
        }
        let mut last_error = None;
        for attempt in 0..5 {
            match win32_fs_adapter::publish_directory(&temporary, destination) {
                Ok(()) => return Ok(()),
                Err(error) => {
                    let transient = is_transient_publish_error(&error);
                    last_error = Some(error);
                    if !transient {
                        break;
                    }
                    win32_fs_adapter::sleep_ms(25 * (attempt + 1));
                }
            }
        }
        if let Some(error) = last_error.as_ref() {
            if is_transient_publish_error(error) {
                if destination.exists() {
                    if runtime_payload_complete(destination) {
                        let _ = fs::remove_dir_all(&temporary);
                        return Ok(());
                    }
                    let _ = fs::remove_dir_all(destination);
                }
                match stage_runtime_payload(&temporary, destination, include_data) {
                    Ok(()) => {
                        let _ = fs::remove_dir_all(&temporary);
                        return Ok(());
                    }
                    Err(error) => {
                        let _ = fs::remove_dir_all(destination);
                        return Err(error);
                    }
                }
            }
            return Err(format!(
                "runtime generation publication failed: {}",
                error.raw_os_error().unwrap_or_default()
            ));
        }
        Err("runtime generation publication failed".to_owned())
    })();
    if published.is_err() {
        let _ = fs::remove_dir_all(&temporary);
    }
    published
}

pub fn install_runtime_generation(
    root: &Path,
    verified_payload_root: &Path,
    generation: &str,
    build_id: &str,
) -> Result<Fcitx5RuntimeGenerationInstallResult, String> {
    if !root.is_absolute()
        || !verified_payload_root.is_absolute()
        || !token(build_id)
        || path_contains_reparse_component(root).unwrap_or(true)
        || path_contains_reparse_component(verified_payload_root).unwrap_or(true)
    {
        return Err("runtime generation install inputs are invalid".to_owned());
    }
    validate_runtime_generation_payload(verified_payload_root)?;
    let generation_directory = runtime_generation_directory(root, generation)?;
    let mut result = empty_runtime_generation_install_result(0);
    if !write_wide_path(&mut result.generation_directory, &generation_directory) {
        return Err("runtime generation directory path is too long".to_owned());
    }
    publish_runtime_directory(verified_payload_root, &generation_directory, true)?;
    result.runtime_installed = 1;
    let incoming_x64 = verified_payload_root
        .join("tsf")
        .join("x64")
        .join("fcitx5-tsf.dll");
    let tsf_x64 = install_tsf_dll_generation_summary(
        &root.join("tsf").join("x64").join("fcitx5-tsf.dll"),
        &incoming_x64,
        generation,
    )?;
    result.tsf_x64_installed = 1;
    result.tsf_x64_old_dll_renamed = tsf_x64.old_dll_renamed;
    result.tsf_x64_old_cleanup_pending = tsf_x64.old_cleanup_pending;
    result.tsf_x64_old_cleanup_scheduled_for_reboot = tsf_x64.old_cleanup_scheduled_for_reboot;
    let incoming_x86 = verified_payload_root
        .join("tsf")
        .join("x86")
        .join("fcitx5-tsf.dll");
    let tsf_x86 = install_tsf_dll_generation_summary(
        &root.join("tsf").join("x86").join("fcitx5-tsf.dll"),
        &incoming_x86,
        generation,
    )?;
    result.tsf_x86_installed = 1;
    result.tsf_x86_old_dll_renamed = tsf_x86.old_dll_renamed;
    result.tsf_x86_old_cleanup_pending = tsf_x86.old_cleanup_pending;
    result.tsf_x86_old_cleanup_scheduled_for_reboot = tsf_x86.old_cleanup_scheduled_for_reboot;
    let incoming_arm64 = verified_payload_root.join("tsf").join("arm64");
    if incoming_arm64.is_dir() {
        for name in ARM64_TSF_DLLS {
            install_tsf_dll_generation_summary(
                &root.join("tsf").join("arm64").join(name),
                &incoming_arm64.join(name),
                generation,
            )?;
        }
    }
    publish_runtime_generation(root, generation, build_id)?;
    result.current_published = 1;
    Ok(result)
}

/// Creates the current runtime generation from the top-level payload when
/// it is missing. Portable archives ship that payload only once; the
/// portable user data under `data` stays at the top level and is not copied.
pub fn materialize_runtime_generation(root: &Path) -> Result<bool, String> {
    if !root.is_absolute() || path_contains_reparse_component(root).unwrap_or(true) {
        return Err("runtime generation root is invalid".to_owned());
    }
    let state = read_runtime_generation_state(root)?;
    let generation = ascii_from_buffer(&state.current_generation)?;
    let generation_directory = runtime_generation_directory(root, &generation)?;
    if runtime_payload_complete(&generation_directory) {
        return Ok(false);
    }
    if !runtime_payload_complete(root) {
        return Err("runtime generation payload is incomplete".to_owned());
    }
    if generation_directory.exists() {
        fs::remove_dir_all(&generation_directory)
            .map_err(|_| "incomplete runtime generation removal failed".to_owned())?;
    }
    publish_runtime_directory(root, &generation_directory, false)?;
    Ok(true)
}

/// Directory, under the installation root, where the installer moves files that a running
/// process kept open, so it can write the new version next to them.
pub const PENDING_DELETE_DIRECTORY: &str = "pending-delete";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct InstallCleanupSummary {
    /// Old runtime generations removed now.
    pub generations_removed: Vec<String>,
    /// Old runtime generations still in use; the next update removes them.
    pub generations_in_use: Vec<String>,
    /// Files and directories Windows deletes at the next restart.
    pub scheduled_for_reboot: usize,
    /// Leftovers that could neither be deleted nor scheduled.
    pub failed: usize,
}

/// Whether a process still runs from, or has loaded a module of, `directory`. Windows
/// refuses write access to a mapped executable image, so a failed write open of any
/// program or library means the generation is still in use.
fn directory_images_in_use(directory: &Path) -> bool {
    let Ok(entries) = fs::read_dir(directory) else {
        return false;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            return true;
        };
        if kind.is_dir() {
            if directory_images_in_use(&path) {
                return true;
            }
            continue;
        }
        let image = path
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| {
                value.eq_ignore_ascii_case("exe") || value.eq_ignore_ascii_case("dll")
            });
        if image && fs::OpenOptions::new().write(true).open(&path).is_err() {
            return true;
        }
    }
    false
}

/// Deletes `path` and everything below it. What a running process keeps open is
/// registered for deletion at the next restart, files before their directories so the
/// directories are empty by then.
fn remove_tree_or_schedule(path: &Path, summary: &mut InstallCleanupSummary) {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return;
    };
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.filter_map(Result::ok) {
                remove_tree_or_schedule(&entry.path(), summary);
            }
        }
        if fs::remove_dir(path).is_err() {
            if win32_fs_adapter::schedule_delete_on_reboot(path).is_ok() {
                summary.scheduled_for_reboot += 1;
            } else {
                summary.failed += 1;
            }
        }
        return;
    }
    let removed = if metadata.is_dir() {
        fs::remove_dir(path)
    } else {
        win32_fs_adapter::delete_file(path)
    };
    if removed.is_err() {
        if win32_fs_adapter::schedule_delete_on_reboot(path).is_ok() {
            summary.scheduled_for_reboot += 1;
        } else {
            summary.failed += 1;
        }
    }
}

/// Removes what an update leaves behind: runtime generations other than the current one
/// once nothing runs from them, files the installer moved aside because they were open,
/// and renamed TSF DLLs that applications no longer hold.
pub fn cleanup_install_leftovers(root: &Path) -> Result<InstallCleanupSummary, String> {
    if !root.is_absolute() || path_contains_reparse_component(root).unwrap_or(true) {
        return Err("installation root is invalid".to_owned());
    }
    let mut summary = InstallCleanupSummary::default();
    let state = read_runtime_generation_state(root)?;
    let current = ascii_from_buffer(&state.current_generation)?;
    let runtime = root.join("runtime");
    // Without a published current generation every runtime directory may be the live
    // one, so none of them is touched.
    if generation_token(&current) && runtime.join(&current).is_dir() {
        if let Ok(entries) = fs::read_dir(&runtime) {
            let mut generations = entries
                .filter_map(Result::ok)
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                .filter_map(|entry| entry.file_name().to_str().map(ToOwned::to_owned))
                .filter(|name| *name != current && generation_token(name))
                .collect::<Vec<_>>();
            generations.sort();
            for generation in generations {
                let directory = runtime.join(&generation);
                if directory_images_in_use(&directory) {
                    summary.generations_in_use.push(generation);
                    continue;
                }
                if fs::remove_dir_all(&directory).is_err() {
                    remove_tree_or_schedule(&directory, &mut summary);
                }
                summary.generations_removed.push(generation);
            }
        }
    }
    let pending = root.join(PENDING_DELETE_DIRECTORY);
    if pending.is_dir() && fs::remove_dir_all(&pending).is_err() {
        remove_tree_or_schedule(&pending, &mut summary);
    }
    for architecture in ["x64", "x86", "arm64"] {
        let pending_tsf = cleanup_old_tsf_dlls(&root.join("tsf").join(architecture))?;
        for path in pending_tsf {
            if win32_fs_adapter::schedule_delete_on_reboot(&path).is_ok() {
                summary.scheduled_for_reboot += 1;
            } else {
                summary.failed += 1;
            }
        }
    }
    Ok(summary)
}

fn ascii_from_buffer(buffer: &[u8]) -> Result<String, String> {
    String::from_utf8(
        buffer
            .iter()
            .copied()
            .take_while(|byte| *byte != 0)
            .collect(),
    )
    .map_err(|_| "deployment state schema is invalid".to_owned())
}

pub fn cleanup_previous_known_good(
    root: &Path,
    channel: &str,
    package_id: &str,
) -> Result<(), String> {
    let package_id = PackageId::parse(package_id)
        .map_err(|_| "invalid core package id for --cleanup-previous".to_owned())?;
    let state = read_deployment_state(root, channel)?;
    if state.healthy == 0
        || !state
            .pending
            .iter()
            .copied()
            .take_while(|byte| *byte != 0)
            .collect::<Vec<_>>()
            .is_empty()
    {
        return Err("deployment is not stable".to_owned());
    }
    let previous = ascii_from_buffer(&state.previous)?;
    if !previous.is_empty() && (!token(&previous) || matches!(previous.as_str(), "." | "..")) {
        return Err("invalid previous version for --cleanup-previous".to_owned());
    }
    let versions = root.join("packages").join("versions");
    let target = versions.join(package_id.as_str()).join(&previous);
    if !previous.is_empty() && !target.starts_with(&versions) {
        return Err("cleanup target escapes the versions directory".to_owned());
    }
    clear_previous_known_good(root, channel)?;
    if !previous.is_empty() {
        let _ = fs::remove_dir_all(target);
    }
    Ok(())
}

fn runtime_state_path(root: &Path) -> PathBuf {
    root.join("current.json")
}

pub fn read_runtime_generation_state(root: &Path) -> Result<Fcitx5GenerationState, String> {
    let path = runtime_state_path(root);
    if !path.exists() {
        return Ok(Fcitx5GenerationState {
            format_version: 1,
            current_generation: [0; 33],
            previous_generation: [0; 33],
            build_id: [0; 65],
        });
    }
    let bytes =
        fs::read_to_string(&path).map_err(|_| "runtime generation read failed".to_owned())?;
    let document = JsonParser::new(&bytes)
        .parse()
        .map_err(|_| "runtime generation schema is invalid".to_owned())?;
    let object = document
        .as_object()
        .ok_or_else(|| "runtime generation schema is invalid".to_owned())?;
    let expected = [
        "format_version",
        "current_generation",
        "previous_generation",
        "build_id",
    ];
    if object.len() != expected.len() {
        return Err("runtime generation schema is invalid".to_owned());
    }
    for key in expected {
        if !object.iter().any(|(candidate, _)| candidate == key) {
            return Err("runtime generation schema is invalid".to_owned());
        }
    }
    if required_number(object, "format_version")? != 1 {
        return Err("runtime generation schema is invalid".to_owned());
    }
    let current_generation = required_string(object, "current_generation")?;
    let previous_generation = required_string(object, "previous_generation")?;
    let build_id = required_string(object, "build_id")?;
    if (!current_generation.is_empty() && !generation_token(&current_generation))
        || (!previous_generation.is_empty() && !generation_token(&previous_generation))
        || (!build_id.is_empty() && !token(&build_id))
    {
        return Err("runtime generation identity is invalid".to_owned());
    }
    let mut result = Fcitx5GenerationState {
        format_version: 1,
        current_generation: [0; 33],
        previous_generation: [0; 33],
        build_id: [0; 65],
    };
    let _ = write_ascii(&mut result.current_generation, &current_generation);
    let _ = write_ascii(&mut result.previous_generation, &previous_generation);
    let _ = write_ascii(&mut result.build_id, &build_id);
    Ok(result)
}

pub fn publish_runtime_generation(
    root: &Path,
    generation: &str,
    build_id: &str,
) -> Result<(), String> {
    if !generation_token(generation) || !token(build_id) {
        return Err("runtime generation publication identity is invalid".to_owned());
    }
    let generation_dir = root.join("runtime").join(generation);
    if !generation_dir.is_dir() {
        return Err("runtime generation directory is missing".to_owned());
    }
    let previous = read_runtime_generation_state(root)?;
    let previous_generation = String::from_utf8(
        previous
            .current_generation
            .iter()
            .copied()
            .take_while(|byte| *byte != 0)
            .collect(),
    )
    .unwrap_or_default();
    let text = format!(
            "{{\"format_version\":1,\"current_generation\":\"{}\",\"previous_generation\":\"{}\",\"build_id\":\"{}\"}}\n",
            generation, previous_generation, build_id
        );
    publish_text(&runtime_state_path(root), &text)
}
