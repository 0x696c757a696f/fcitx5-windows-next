#![forbid(unsafe_code)]

//! Bounded reads, atomic writes and tree copies.

use super::*;

pub(super) fn ensure_bound(
    bytes: &[u8],
    maximum: u64,
    label: &str,
) -> Result<(), PackageFacadeError> {
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > maximum {
        return Err(PackageFacadeError::new(
            "resource_limit",
            format!("{label} exceeds its resource budget"),
        ));
    }
    Ok(())
}

pub(super) fn copy_optional_tree(source: &Path, destination: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(source) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "package transaction tree contains a non-directory reparse entry",
                ));
            }
            copy_tree(source, destination)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub(super) fn copy_tree(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        let metadata = fs::symlink_metadata(&source_path)?;
        if metadata.file_type().is_symlink() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "package transaction tree contains a reparse entry",
            ));
        }
        if metadata.is_dir() {
            copy_tree(&source_path, &destination_path)?;
        } else if metadata.is_file() {
            fs::copy(&source_path, &destination_path)?;
        } else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "package transaction tree contains an unsupported entry",
            ));
        }
    }
    Ok(())
}

pub(super) fn copy_optional_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(source) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "package transaction lock is not a regular file",
                ));
            }
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(source, destination)?;
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub(super) fn remove_path_if_present(path: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
            fs::remove_dir_all(path)
        }
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub(super) fn read_bounded_file(
    path: impl AsRef<Path>,
    maximum: u64,
) -> Result<Vec<u8>, PackageFacadeError> {
    let path = path.as_ref();
    let metadata = fs::metadata(path).map_err(|_| {
        PackageFacadeError::new("io_error", "required package file is missing or unreadable")
    })?;
    if metadata.len() > maximum {
        return Err(PackageFacadeError::new(
            "resource_limit",
            "required package file exceeds its resource budget",
        ));
    }
    let bytes = fs::read(path)
        .map_err(|_| PackageFacadeError::new("io_error", "required package file is unreadable"))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) != metadata.len() {
        return Err(PackageFacadeError::new(
            "io_error",
            "required package file changed while it was read",
        ));
    }
    Ok(bytes)
}

pub(super) fn write_new_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "package cache path is invalid",
        )
    })?;
    fs::create_dir_all(parent)?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.flush()
}

pub(super) fn write_atomic_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "package state path is invalid",
        )
    })?;
    fs::create_dir_all(parent)?;
    crate::write_file_replacing(path, bytes)
}

pub(super) const VERSION_LISTING: &str = "versions.list";

/// Lists `<package>` and `<package>/<version>` entries under `versions`, one per line.
pub(super) fn list_version_directories(versions: &Path) -> std::io::Result<String> {
    let mut listing = String::new();
    let packages = match fs::read_dir(versions) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(listing),
        Err(error) => return Err(error),
    };
    for package in packages {
        let package = package?;
        let Some(package_name) = listed_name(&package.file_name()) else {
            continue;
        };
        listing.push_str(&package_name);
        listing.push('\n');
        if !package.file_type()?.is_dir() {
            continue;
        }
        for version in fs::read_dir(package.path())? {
            let version = version?;
            if let Some(version_name) = listed_name(&version.file_name()) {
                listing.push_str(&format!("{package_name}/{version_name}\n"));
            }
        }
    }
    Ok(listing)
}

/// Removes what activation added under `versions` since `listing` was taken.
pub(super) fn remove_unlisted_version_directories(
    versions: &Path,
    listing: &str,
) -> std::io::Result<()> {
    let listed = listing.lines().collect::<BTreeSet<_>>();
    let packages = match fs::read_dir(versions) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for package in packages {
        let package = package?;
        // Activation only creates names it can list, so anything else predates it.
        let Some(package_name) = listed_name(&package.file_name()) else {
            continue;
        };
        if !listed.contains(package_name.as_str()) {
            remove_path_if_present(&package.path())?;
            continue;
        }
        if !package.file_type()?.is_dir() {
            continue;
        }
        for version in fs::read_dir(package.path())? {
            let version = version?;
            let Some(version_name) = listed_name(&version.file_name()) else {
                continue;
            };
            if !listed.contains(format!("{package_name}/{version_name}").as_str()) {
                remove_path_if_present(&version.path())?;
            }
        }
    }
    Ok(())
}

pub(super) fn listed_name(name: &std::ffi::OsStr) -> Option<String> {
    name.to_str()
        .filter(|name| !name.contains(['\n', '\r', '/']))
        .map(str::to_owned)
}

pub(super) fn restore_repository_sequence(
    data_root: &Path,
    channel: &str,
    previous: &RepositorySequenceState,
) -> Result<(), PackageFacadeError> {
    let path = data_root
        .join("repository")
        .join(format!("sequence-{channel}.json"));
    if !previous.present {
        fs::remove_file(path)
            .or_else(|error| {
                (error.kind() == std::io::ErrorKind::NotFound)
                    .then_some(())
                    .ok_or(error)
            })
            .map_err(|error| {
                PackageFacadeError::new(
                    "recovery_required",
                    format!("repository sequence rollback failed: {error}"),
                )
            })
    } else if previous.valid {
        write_repository_sequence_state(data_root, channel, previous.maximum).map_err(|error| {
            PackageFacadeError::new(
                "recovery_required",
                format!("repository sequence rollback failed: {error}"),
            )
        })
    } else {
        Err(PackageFacadeError::new(
            "recovery_required",
            "repository sequence was already corrupt",
        ))
    }
}
