#![forbid(unsafe_code)]

//! Copies a verified payload into its own runtime generation directory.

use super::*;

pub(super) fn empty_runtime_generation_install_result(
    status: i32,
) -> Fcitx5RuntimeGenerationInstallResult {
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

pub(super) fn runtime_payload_complete(root: &Path) -> bool {
    root.join("bin").join("fcitx5-engine.exe").is_file()
        && root.join("bin").join("fcitx5-launcher.exe").is_file()
        && root.join("bin").join("fcitx5-ui.exe").is_file()
        && root.join("lib").is_dir()
        && root.join("share").is_dir()
}

/// Copies `source`, or with `link_data` gives files other than programs and
/// libraries a second name instead of a second copy. Links keep the access
/// rights of the source, so only an installation's own files may be linked.
pub(super) fn copy_directory_tree(
    source: &Path,
    destination: &Path,
    link_data: bool,
) -> Result<(), String> {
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

pub(super) fn copy_optional_file(source: &Path, destination: &Path) -> Result<(), String> {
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
pub(super) fn stage_runtime_payload(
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

pub(super) fn validate_runtime_generation_payload(
    verified_payload_root: &Path,
) -> Result<(), String> {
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

pub(super) fn is_transient_publish_error(error: &std::io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
    )
}

pub(super) fn publish_runtime_directory(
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
