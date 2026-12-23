#![deny(unsafe_op_in_unsafe_fn)]

//! Runs a Rime scheme provider (plum) in a child process.

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProviderTrust {
    Official,
    Unverified,
}

impl ProviderTrust {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Official => "official",
            Self::Unverified => "unverified",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlumPlan {
    pub(super) script: PathBuf,
    pub(super) working_directory: PathBuf,
    pub(super) rime_user_directory: PathBuf,
    pub(super) download_cache_directory: PathBuf,
    pub(super) package_spec: String,
    pub(super) trust: ProviderTrust,
}

impl PlumPlan {
    pub fn script(&self) -> &Path {
        &self.script
    }

    pub fn working_directory(&self) -> &Path {
        &self.working_directory
    }

    pub fn rime_user_directory(&self) -> &Path {
        &self.rime_user_directory
    }

    pub fn download_cache_directory(&self) -> &Path {
        &self.download_cache_directory
    }

    pub fn package_spec(&self) -> &str {
        &self.package_spec
    }

    pub fn trust(&self) -> ProviderTrust {
        self.trust
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderError {
    pub(super) code: &'static str,
    pub(super) message: String,
}

impl ProviderError {
    pub(super) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for ProviderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ProviderError {}

pub(super) fn provider_error(code: &'static str, message: impl Into<String>) -> ProviderError {
    ProviderError::new(code, message)
}

pub(super) fn contains_cmd_metacharacters(path: &Path) -> bool {
    path.as_os_str().encode_wide().any(|character| {
        matches!(
            character,
            0x25 | 0x21 | 0x3f | 0x26 | 0x7c | 0x3c | 0x3e | 0x5e | 0x22
        )
    })
}

pub(super) fn valid_provider_package_spec(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 256
        && !value.contains("..")
        && bytes.iter().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b'/' | b'@' | b':')
        })
}

pub(super) fn classify_provider_source(value: &str) -> ProviderTrust {
    if matches!(value, ":preset" | ":extra" | ":all")
        || !value.contains('/')
        || value.starts_with("rime/")
    {
        ProviderTrust::Official
    } else {
        ProviderTrust::Unverified
    }
}

pub fn make_plum_plan(
    provider_root: impl AsRef<Path>,
    rime_user_directory: impl AsRef<Path>,
    download_cache_directory: impl AsRef<Path>,
    package_spec: &str,
) -> Result<PlumPlan, ProviderError> {
    let provider_root = provider_root.as_ref();
    let rime_user_directory = rime_user_directory.as_ref();
    let download_cache_directory = download_cache_directory.as_ref();
    if !provider_root.is_absolute()
        || !rime_user_directory.is_absolute()
        || !download_cache_directory.is_absolute()
        || provider_root.parent().is_none()
        || rime_user_directory.parent().is_none()
        || download_cache_directory.parent().is_none()
        || contains_cmd_metacharacters(provider_root)
        || contains_cmd_metacharacters(rime_user_directory)
        || contains_cmd_metacharacters(download_cache_directory)
        || path_contains_reparse_component(provider_root).map_err(|_| {
            provider_error(
                "invalid_provider_request",
                "Plum requires explicit safe provider, Rime user and cache paths",
            )
        })?
        || path_contains_reparse_component(rime_user_directory).map_err(|_| {
            provider_error(
                "invalid_provider_request",
                "Plum requires explicit safe provider, Rime user and cache paths",
            )
        })?
        || path_contains_reparse_component(download_cache_directory).map_err(|_| {
            provider_error(
                "invalid_provider_request",
                "Plum requires explicit safe provider, Rime user and cache paths",
            )
        })?
        || !valid_provider_package_spec(package_spec)
    {
        return Err(provider_error(
            "invalid_provider_request",
            "Plum requires explicit safe provider, Rime user and cache paths",
        ));
    }
    let script = provider_root.join("rime-install.bat");
    if !script.is_file()
        || path_contains_reparse_component(&script).map_err(|_| {
            provider_error(
                "invalid_provider_request",
                "pinned Plum entry point is missing or unsafe",
            )
        })?
    {
        return Err(provider_error(
            "invalid_provider_request",
            "pinned Plum entry point is missing or unsafe",
        ));
    }
    Ok(PlumPlan {
        script,
        working_directory: provider_root.to_path_buf(),
        rime_user_directory: rime_user_directory.to_path_buf(),
        download_cache_directory: download_cache_directory.to_path_buf(),
        package_spec: package_spec.to_owned(),
        trust: classify_provider_source(package_spec),
    })
}

#[cfg(windows)]
pub fn run_plum_provider(
    plan: &PlumPlan,
    allow_unverified: bool,
    timeout: std::time::Duration,
) -> Result<i32, ProviderError> {
    if provider_process_adapter::is_current_process_elevated() {
        return Err(provider_error(
            "privilege_boundary",
            "Plum provider refuses elevation",
        ));
    }
    if plan.trust == ProviderTrust::Unverified && !allow_unverified {
        return Err(provider_error(
            "trust_confirmation_required",
            "third-party Rime source requires explicit confirmation",
        ));
    }
    let command_processor = provider_process_adapter::system_cmd_exe()
        .map_err(|_| provider_error("provider_failed", "System32 path is unavailable"))?;
    provider_process_adapter::run_pinned_cmd(
        &command_processor,
        &plan.script,
        &plan.working_directory,
        &plan.rime_user_directory,
        &plan.download_cache_directory,
        &plan.package_spec,
        timeout,
    )
    .map_err(|error| match error.kind() {
        ProviderProcessErrorKind::Timeout => provider_error("provider_failed", "Plum timed out"),
        ProviderProcessErrorKind::Launch => {
            provider_error("provider_failed", "Plum process launch failed")
        }
    })
}

pub(super) enum ProviderProcessErrorKind {
    Launch,
    Timeout,
}

pub(super) struct ProviderProcessError {
    pub(super) kind: ProviderProcessErrorKind,
}

impl ProviderProcessError {
    pub(super) fn launch() -> Self {
        Self {
            kind: ProviderProcessErrorKind::Launch,
        }
    }

    pub(super) fn timeout() -> Self {
        Self {
            kind: ProviderProcessErrorKind::Timeout,
        }
    }

    pub(super) fn kind(&self) -> &ProviderProcessErrorKind {
        &self.kind
    }
}
