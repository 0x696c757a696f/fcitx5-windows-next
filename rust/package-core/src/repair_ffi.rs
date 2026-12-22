#![deny(unsafe_op_in_unsafe_fn)]
#![allow(clippy::items_after_test_module)]

use super::{parse_manifest, read_installed_lockfile, PackageLifecycleState, PackageType};
use std::ffi::OsString;
use std::fs;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::slice;

#[cfg(test)]
use super::{write_installed_lockfile_atomic, HexDigest32, LockEntry, PackageId};

fn path_from_utf16(ptr: *const u16, len: usize) -> Option<PathBuf> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: the exported ABI requires a non-null UTF-16 buffer with exactly
    // `len` initialized code units.
    let slice = unsafe { slice::from_raw_parts(ptr, len) };
    Some(PathBuf::from(OsString::from_wide(slice)))
}

const ACTIVE_PACKAGE_PREFIXES: u32 = 0;
const ACTIVE_PACKAGE_LIBRARY_DIRS: u32 = 1;

fn usable_package_directory(directory: &std::path::Path) -> Option<bool> {
    if !directory.is_dir() {
        return Some(false);
    }
    if super::path_contains_reparse_component(directory).ok()?
        || directory
            .as_os_str()
            .encode_wide()
            .any(|unit| unit == b';' as u16)
    {
        return None;
    }
    Some(true)
}

pub(super) fn active_package_directories(
    install_root: &std::path::Path,
    kind: u32,
) -> Option<Vec<std::path::PathBuf>> {
    if !matches!(kind, ACTIVE_PACKAGE_PREFIXES | ACTIVE_PACKAGE_LIBRARY_DIRS) {
        return None;
    }
    let entries = read_installed_lockfile(install_root).ok()?;
    let mut directories = Vec::new();
    for entry in entries {
        if !matches!(
            entry.state(),
            PackageLifecycleState::Installed
                | PackageLifecycleState::Enabled
                | PackageLifecycleState::PendingUpdate
        ) {
            continue;
        }
        let manifest_path = install_root
            .join("manifests")
            .join(entry.id().as_str())
            .join(format!("{}.json", entry.version()));
        let manifest_text = fs::read_to_string(manifest_path).ok()?;
        let manifest = parse_manifest(&manifest_text).ok()?;
        if manifest.id() != entry.id() || manifest.version() != entry.version() {
            return None;
        }
        let package_type = manifest.package_type();
        if *package_type == PackageType::Core
            || (kind == ACTIVE_PACKAGE_LIBRARY_DIRS && *package_type != PackageType::Addon)
        {
            continue;
        }
        let prefix = install_root
            .join("versions")
            .join(entry.id().as_str())
            .join(entry.version());
        if !usable_package_directory(&prefix)? {
            return None;
        }
        if kind == ACTIVE_PACKAGE_PREFIXES {
            directories.push(prefix);
            continue;
        }
        let library = prefix.join("bin");
        if usable_package_directory(&library)? {
            directories.push(library);
        }
    }
    Some(directories)
}

fn active_package_directory_list(install_root: &std::path::Path, kind: u32) -> Option<Vec<u16>> {
    let directories = active_package_directories(install_root, kind)?;
    let mut result = Vec::new();
    for (index, directory) in directories.iter().enumerate() {
        if index != 0 {
            result.push(b';' as u16);
        }
        result.extend(directory.as_os_str().encode_wide());
    }
    Some(result)
}

/// Lists the install prefixes of active non-core packages (`kind` 0) or the
/// `bin` directories of active addon packages (`kind` 1), separated by `;`.
#[no_mangle]
pub unsafe extern "C" fn fcitx5_package_active_dirs_utf16(
    install_root: *const u16,
    install_root_len: usize,
    kind: u32,
    output: *mut u16,
    capacity: usize,
) -> usize {
    let Some(install_root) = path_from_utf16(install_root, install_root_len) else {
        return 0;
    };
    let Some(value) = active_package_directory_list(&install_root, kind) else {
        return 0;
    };
    if output.is_null() {
        return value.len();
    }
    if capacity != value.len() {
        return 0;
    }
    // SAFETY: the ABI requires `output` to be writable for `capacity` code
    // units, and the equality check above makes that exactly `value.len()`.
    unsafe { std::ptr::copy_nonoverlapping(value.as_ptr(), output, value.len()) };
    value.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(path: &std::path::Path) -> Vec<u16> {
        path.as_os_str().encode_wide().collect()
    }

    #[test]
    fn active_package_directories_include_only_enabled_valid_packages() {
        let root =
            std::env::temp_dir().join(format!("fcitx5-package-active-dirs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let architecture = if cfg!(target_pointer_width = "64") {
            "x64"
        } else {
            "x86"
        };
        let manifest = |id: &str, package_type: &str| {
            format!(
                    "{{\"format_version\":2,\"id\":\"{id}\",\"version\":\"1.0.0\",\"type\":\"{package_type}\",\
                     \"architecture\":\"{architecture}\",\"min_os\":\"6.1-sp1\",\"core_api\":\"1\",\
                     \"addon_abi\":\"1\",\"dependencies\":[],\"license\":\"MIT\",\
                     \"source_commit\":\"0123456789abcdef\",\"runtime_abi\":\"1\",\
                     \"runtime_build\":\"0123456789abcdef+tools/bootstrap-fcitx.ps1\",\
                     \"source\":{{\"repository\":\"https://github.com/fcitx/fcitx5-rime.git\",\"commit\":\"0123456789abcdef\",\"build_script\":\"tools/bootstrap-fcitx.ps1\"}},\
                     \"data_policy\":{{\"program\":\"versioned\",\"user_data\":\"durable\"}},\
                     \"permissions\":[\"native-code\",\"input-data\"],\
                     \"payload\":[{{\"path\":\"bin/addon.dll\",\"size\":1,\"hashes\":{{\"blake3\":\"{}\"}}}}],\
                     \"key_id\":\"official-2026-mldsa65\"}}",
                    "a".repeat(64)
                )
        };
        let packages = [
            (
                "fcitx5-rime",
                "addon",
                PackageLifecycleState::Installed,
                true,
            ),
            ("fcitx5-skk", "addon", PackageLifecycleState::Enabled, false),
            (
                "fcitx5-table-array",
                "inputmethod-data",
                PackageLifecycleState::Enabled,
                true,
            ),
            (
                "fcitx5-pinyin",
                "addon",
                PackageLifecycleState::Disabled,
                true,
            ),
        ];
        let mut lock = Vec::new();
        for (id, package_type, state, has_bin) in packages {
            let manifest_path = root.join("manifests").join(id).join("1.0.0.json");
            let prefix = root.join("versions").join(id).join("1.0.0");
            fs::create_dir_all(prefix.join("share")).expect("package prefix should create");
            if has_bin {
                fs::create_dir_all(prefix.join("bin")).expect("bin directory should create");
            }
            fs::create_dir_all(
                manifest_path
                    .parent()
                    .expect("manifest parent should exist"),
            )
            .expect("manifest directory should create");
            fs::write(manifest_path, manifest(id, package_type)).expect("manifest should write");
            lock.push(LockEntry::new(
                PackageId::parse(id).expect("package id should parse"),
                "1.0.0".to_owned(),
                HexDigest32::parse(&"a".repeat(64)).expect("digest should parse"),
                state,
            ));
        }
        write_installed_lockfile_atomic(&root, &lock).expect("lockfile should write");

        let prefix = |id: &str| root.join("versions").join(id).join("1.0.0");
        let mut expected = wide(&prefix("fcitx5-rime"));
        for id in ["fcitx5-skk", "fcitx5-table-array"] {
            expected.push(b';' as u16);
            expected.extend(wide(&prefix(id)));
        }
        assert_eq!(
            active_package_directory_list(&root, ACTIVE_PACKAGE_PREFIXES)
                .expect("valid active package prefixes should be listed"),
            expected
        );
        assert_eq!(
            active_package_directory_list(&root, ACTIVE_PACKAGE_LIBRARY_DIRS)
                .expect("valid active addon bin directories should be listed"),
            wide(&prefix("fcitx5-rime").join("bin"))
        );
        assert!(active_package_directory_list(&root, 2).is_none());

        fs::write(root.join("manifests/fcitx5-rime/1.0.0.json"), "{}")
            .expect("corrupt manifest should write");
        assert!(active_package_directory_list(&root, ACTIVE_PACKAGE_PREFIXES).is_none());
        let _ = fs::remove_dir_all(&root);
    }
}
