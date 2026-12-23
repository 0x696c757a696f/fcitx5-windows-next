#![forbid(unsafe_code)]

//! Replaces the registered TSF DLL while applications still have the old one loaded.

use super::*;

/// What tsf/arm64 holds, in install order: one DLL per architecture an ARM64
/// Windows app can have, then the registered DLL that forwards to them.
pub(super) const ARM64_TSF_DLLS: [&str; 3] = [
    "fcitx5-tsf-arm64.dll",
    "fcitx5-tsf-x64.dll",
    "fcitx5-tsf.dll",
];

pub(super) fn old_tsf_name(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    name.len() > "fcitx5-tsf.old.".len() + ".dll".len()
        && name.starts_with("fcitx5-tsf.old.")
        && name.ends_with(".dll")
}

pub(super) fn validate_tsf_update_inputs(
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

pub(super) fn unique_old_tsf_path(
    registered_dll_path: &Path,
    generation: &str,
) -> Result<PathBuf, String> {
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

pub(super) fn cleanup_old_tsf_dll(path: &Path) -> Result<(bool, bool), String> {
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

pub(super) fn restore_renamed_tsf(registered_dll_path: &Path, renamed_old_path: &Path) {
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

pub(super) fn install_tsf_dll_generation_summary(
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
