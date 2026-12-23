#![forbid(unsafe_code)]

//! Which package state changes are allowed.

use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LifecycleError {
    pub(crate) code: &'static str,
    pub(crate) message: String,
}

impl LifecycleError {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for LifecycleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for LifecycleError {}

pub fn set_package_state_entries(
    lock: &mut [LockEntry],
    package_id: &str,
    state: PackageLifecycleState,
) -> Result<(), LifecycleError> {
    let package_id = PackageId::parse(package_id).map_err(|_| {
        lifecycle_error("invalid_state", "package id or lifecycle state is invalid")
    })?;
    let entry = lock
        .iter_mut()
        .find(|entry| entry.id() == &package_id)
        .ok_or_else(|| lifecycle_error("package_not_found", "package is not installed"))?;
    entry.state = state;
    Ok(())
}

pub(crate) fn package_state_is_active(state: &PackageLifecycleState) -> bool {
    matches!(
        state,
        PackageLifecycleState::Installed
            | PackageLifecycleState::Enabled
            | PackageLifecycleState::PendingUpdate
    )
}

pub fn set_package_state_entries_checked(
    lock: &mut [LockEntry],
    installed_manifests: &[Manifest],
    package_id: &str,
    state: PackageLifecycleState,
) -> Result<(), LifecycleError> {
    let package_id = PackageId::parse(package_id).map_err(|_| {
        lifecycle_error("invalid_state", "package id or lifecycle state is invalid")
    })?;
    let target = lock
        .iter()
        .find(|entry| entry.id() == &package_id)
        .ok_or_else(|| lifecycle_error("package_not_found", "package is not installed"))?;

    if state == PackageLifecycleState::Disabled {
        for dependent in lock
            .iter()
            .filter(|entry| entry.id() != &package_id && package_state_is_active(entry.state()))
        {
            let Some(manifest) = installed_manifests.iter().find(|manifest| {
                manifest.id() == dependent.id() && manifest.version() == dependent.version()
            }) else {
                return Err(lifecycle_error(
                    "package_not_found",
                    "package manifest is unavailable",
                ));
            };
            if manifest.dependencies().iter().any(|dependency| {
                dependency.id() == &package_id && dependency.version() == target.version()
            }) {
                return Err(lifecycle_error(
                    "package_in_use",
                    "another enabled package depends on this package",
                ));
            }
        }
    }

    if state == PackageLifecycleState::Enabled {
        let manifest = installed_manifests
            .iter()
            .find(|manifest| manifest.id() == target.id() && manifest.version() == target.version())
            .ok_or_else(|| {
                lifecycle_error("package_not_found", "package manifest is unavailable")
            })?;
        for dependency in manifest.dependencies() {
            let Some(entry) = lock.iter().find(|entry| {
                entry.id() == dependency.id() && entry.version() == dependency.version()
            }) else {
                return Err(lifecycle_error(
                    "dependency_unavailable",
                    "required package is not installed",
                ));
            };
            if !package_state_is_active(entry.state()) {
                return Err(lifecycle_error(
                    "dependency_unavailable",
                    "required package is not enabled",
                ));
            }
        }
    }

    let entry = lock
        .iter_mut()
        .find(|entry| entry.id() == &package_id)
        .ok_or_else(|| lifecycle_error("package_not_found", "package is not installed"))?;
    entry.state = state;
    Ok(())
}

pub fn mark_package_for_removal_entries(
    lock: &mut [LockEntry],
    installed_manifests: &[Manifest],
    package_id: &str,
) -> Result<(), LifecycleError> {
    let package_id = PackageId::parse(package_id).map_err(|_| {
        lifecycle_error("invalid_state", "package id or lifecycle state is invalid")
    })?;
    let target = lock
        .iter()
        .find(|entry| entry.id() == &package_id)
        .ok_or_else(|| lifecycle_error("package_not_found", "package is not installed"))?;
    let target_manifest = installed_manifests
        .iter()
        .find(|manifest| manifest.id() == target.id() && manifest.version() == target.version())
        .ok_or_else(|| lifecycle_error("package_not_found", "package manifest is unavailable"))?;
    if target_manifest.package_type() == &PackageType::Core {
        return Err(lifecycle_error(
            "protected_package",
            "core packages cannot be removed",
        ));
    }
    for entry in lock.iter() {
        if entry.id() == &package_id || entry.state() == &PackageLifecycleState::PendingRemove {
            continue;
        }
        let Some(dependent) = installed_manifests
            .iter()
            .find(|manifest| manifest.id() == entry.id() && manifest.version() == entry.version())
        else {
            continue;
        };
        if dependent
            .dependencies()
            .iter()
            .any(|dependency| dependency.id() == &package_id)
        {
            return Err(lifecycle_error(
                "package_in_use",
                "another installed package depends on this package",
            ));
        }
    }
    let entry = lock
        .iter_mut()
        .find(|entry| entry.id() == &package_id)
        .ok_or_else(|| lifecycle_error("package_not_found", "package is not installed"))?;
    entry.state = PackageLifecycleState::PendingRemove;
    Ok(())
}

pub fn finalize_package_removal_entries(
    lock: &mut Vec<LockEntry>,
    package_id: &str,
) -> Result<(), LifecycleError> {
    let package_id = PackageId::parse(package_id).map_err(|_| {
        lifecycle_error("invalid_state", "package id or lifecycle state is invalid")
    })?;
    let Some(index) = lock.iter().position(|entry| entry.id() == &package_id) else {
        return Err(lifecycle_error(
            "invalid_state",
            "package is not pending removal",
        ));
    };
    if lock[index].state() != &PackageLifecycleState::PendingRemove {
        return Err(lifecycle_error(
            "invalid_state",
            "package is not pending removal",
        ));
    }
    lock.remove(index);
    Ok(())
}

pub fn upsert_installed_lock_entry(
    lock: &mut Vec<LockEntry>,
    package_id: PackageId,
    version: String,
    manifest_sha256: HexDigest32,
) -> Result<(), LifecycleError> {
    if version.is_empty() || version.len() > MAX_VERSION_BYTES || !is_ascii_token(&version, ".+-_")
    {
        return Err(lifecycle_error(
            "invalid_state",
            "package id or lifecycle state is invalid",
        ));
    }
    // Updating a package the user disabled must not turn it back on.
    let state = match lock.iter().find(|entry| entry.id() == &package_id) {
        Some(entry) if entry.state() == &PackageLifecycleState::Disabled => {
            PackageLifecycleState::Disabled
        }
        _ => PackageLifecycleState::Installed,
    };
    let updated = LockEntry {
        id: package_id,
        version,
        manifest_sha256,
        state,
    };
    if let Some(entry) = lock.iter_mut().find(|entry| entry.id() == updated.id()) {
        *entry = updated;
    } else {
        lock.push(updated);
    }
    lock.sort_by(|left, right| left.id().cmp(right.id()));
    Ok(())
}

pub(crate) fn lifecycle_error(code: &'static str, message: impl Into<String>) -> LifecycleError {
    LifecycleError {
        code,
        message: message.into(),
    }
}
