#![forbid(unsafe_code)]

//! The filesystem store: staged, atomic writes of the config file.

use super::*;

/// Filesystem implementation used by the Core transaction API.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileStore;

impl FileStore {
    /// Creates a filesystem-backed Config store.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Returns the sole last-known-good path for a Current file.
    #[must_use]
    pub fn last_known_good_path(path: &Path) -> PathBuf {
        let mut value = path.as_os_str().to_owned();
        value.push(".lkg");
        PathBuf::from(value)
    }

    pub(super) fn load(&self, path: &Path) -> Result<ConfigOverrides, ConfigError> {
        parse_overrides(&self.read(path)?)
    }

    pub(super) fn read(&self, path: &Path) -> Result<String, ConfigError> {
        let metadata = fs::metadata(path).map_err(|source| ConfigError::Io {
            operation: "inspect configuration",
            path: path.to_path_buf(),
            source,
        })?;
        if metadata.len() > MAX_CONFIG_BYTES {
            return Err(ConfigError::Validation {
                message: "config.toml exceeds the 256 KiB input limit".to_owned(),
            });
        }
        fs::read_to_string(path).map_err(|source| ConfigError::Io {
            operation: "read configuration",
            path: path.to_path_buf(),
            source,
        })
    }

    pub(super) fn stage(
        &self,
        path: &Path,
        contents: &[u8],
        fault: CommitFault,
    ) -> Result<PathBuf, ConfigError> {
        if fault == CommitFault::StagedWrite {
            return Err(ConfigError::InjectedFault {
                stage: "staged write",
            });
        }
        let parent = path.parent().ok_or_else(|| ConfigError::Validation {
            message: "configuration path has no parent directory".to_owned(),
        })?;
        fs::create_dir_all(parent).map_err(|source| ConfigError::Io {
            operation: "create configuration directory",
            path: parent.to_path_buf(),
            source,
        })?;
        let staged = stage_path(path);
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&staged)
            .map_err(|source| ConfigError::Io {
                operation: "create staged configuration",
                path: staged.clone(),
                source,
            })?;
        if let Err(error) = file.write_all(contents) {
            let _ = fs::remove_file(&staged);
            return Err(ConfigError::Io {
                operation: "write staged configuration",
                path: staged,
                source: error,
            });
        }
        if fault == CommitFault::StagedFlush {
            let _ = fs::remove_file(&staged);
            return Err(ConfigError::InjectedFault {
                stage: "staged flush",
            });
        }
        file.sync_all().map_err(|source| ConfigError::Io {
            operation: "flush staged configuration",
            path: staged.clone(),
            source,
        })?;
        Ok(staged)
    }

    pub(super) fn read_staged(
        &self,
        path: &Path,
        fault: CommitFault,
    ) -> Result<String, ConfigError> {
        if fault == CommitFault::RereadMismatch {
            return Ok("format_version = 1\n[candidate]\npage_size = 6\n".to_owned());
        }
        self.read(path)
    }

    pub(super) fn replace(&self, staged: &Path, destination: &Path) -> Result<(), ConfigError> {
        let mut delay = REPLACE_FIRST_RETRY_DELAY;
        for attempt in 0.. {
            match fs::rename(staged, destination) {
                Ok(()) => return Ok(()),
                // The engine, an editor or a virus scanner can hold the file open for a
                // moment; that should not fail a settings change.
                Err(error) if attempt < REPLACE_RETRIES && is_transient_sharing_error(&error) => {
                    std::thread::sleep(delay);
                    delay = (delay * 2).min(REPLACE_MAX_RETRY_DELAY);
                }
                Err(source) => {
                    return Err(ConfigError::Io {
                        operation: "atomically replace configuration",
                        path: destination.to_path_buf(),
                        source,
                    })
                }
            }
        }
        unreachable!("the retry loop always returns")
    }

    pub(super) fn restore_last_known_good(
        &self,
        previous_stage: Option<&Path>,
        lkg_path: &Path,
    ) -> Result<(), ConfigError> {
        if let Some(stage) = previous_stage {
            return self.replace(stage, lkg_path);
        }
        match fs::remove_file(lkg_path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(ConfigError::Io {
                operation: "restore last-known-good configuration",
                path: lkg_path.to_path_buf(),
                source,
            }),
        }
    }
}

/// Staged files of one transaction, removed when it returns.
#[derive(Default)]
pub(super) struct StagedFiles(Vec<PathBuf>);

impl StagedFiles {
    pub(super) fn keep(&mut self, path: PathBuf) -> PathBuf {
        self.0.push(path.clone());
        path
    }
}

impl Drop for StagedFiles {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}

pub(super) fn is_transient_sharing_error(error: &io::Error) -> bool {
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    const ERROR_LOCK_VIOLATION: i32 = 33;
    cfg!(windows)
        && matches!(
            error.raw_os_error(),
            Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
        )
}

/// Removes staged copies of `path` that a killed writer left behind.
///
/// Only files older than [`ABANDONED_STAGE_AGE`] are touched, so a stage another process is
/// writing right now is left alone.
pub(super) fn remove_abandoned_stages(path: &Path) {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    let mut prefix = name.to_os_string();
    prefix.push(".stage-");
    let Some(prefix) = prefix.to_str() else {
        return;
    };
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let is_stage = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(prefix));
        let abandoned = entry
            .metadata()
            .ok()
            .filter(fs::Metadata::is_file)
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age >= ABANDONED_STAGE_AGE);
        if is_stage && abandoned {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub(super) fn stage_path(path: &Path) -> PathBuf {
    let sequence = STAGE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut value = path.as_os_str().to_owned();
    value.push(format!(".stage-{}-{sequence}", std::process::id()));
    PathBuf::from(value)
}
