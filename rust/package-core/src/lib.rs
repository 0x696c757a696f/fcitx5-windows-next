#![deny(unsafe_op_in_unsafe_fn)]
// 084: per-site SAFETY documentation is enforced by clippy; keep it green.
#![warn(clippy::undocumented_unsafe_blocks)]
use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(windows)]
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

pub mod app_update;
mod catalog;
#[cfg(windows)]
pub mod data_pack;
mod lifecycle_facade;

#[cfg(windows)]
pub use catalog::{read_package_catalog, read_package_detail};
pub use catalog::{
    BundledPackage, BundledPackageProbe, PackageCatalog, PackageCatalogDependency,
    PackageCatalogEntry, PackageCatalogPackageType, PackageCatalogReadError,
    PackageCatalogReadOptions, PackageCatalogRepository, PackageCatalogRepositoryError,
    PackageCatalogRepositoryRead, PackageCatalogRepositorySource, PackageCatalogSources,
    PackageConfigSurface,
};
pub use lifecycle_facade::{
    activate_verified_staged_payload, read_trusted_keyring, resolve_repository_plan,
    stage_verified_archive, validate_https_repository_url, CoreUpdateActivation,
    DownloaderRepositoryTransport, PackageCoreFacade, PackageFacadeError, PackageInstallRequest,
    PackageInstallResult, PackageRepairAction, PackageRepairReport, PackageRepairVerification,
    PackageTransactionExecutor, RepositoryPlan, RepositoryRefreshRequest, RepositoryRefreshResult,
    RepositoryTransport,
};

const MANIFEST_FORMAT_VERSION_V1: u64 = 1;
const MANIFEST_FORMAT_VERSION_V2: u64 = 2;
const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
const MAX_PACKAGE_ID_BYTES: usize = 64;
const MAX_VERSION_BYTES: usize = 64;
const MAX_METADATA_BYTES: usize = 256;
const MAX_PACKAGE_PATH_BYTES: usize = 512;
const MAX_DEPENDENCY_COUNT: usize = 256;
const MAX_PERMISSION_COUNT: usize = 32;
const MAX_FILE_COUNT: usize = 4096;
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_PAYLOAD_BYTES: u64 = 512 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 128 * 1024 * 1024;
const SUPPORTED_CORE_API: &str = "1";
const SUPPORTED_ADDON_ABI: &str = "1";
const SUPPORTED_RUNTIME_ABI: &str = "1";
const SIGNATURE_ENVELOPE_CANONICALIZATION: &str = "fcitx5-windows-next-json-v1";
const MLDSA65_PUBLIC_KEY_BYTES: usize = 1952;
const MLDSA65_SIGNATURE_BYTES: usize = 3309;
const ED25519_PUBLIC_KEY_BYTES: usize = 32;
const ED25519_SIGNATURE_BYTES: usize = 64;
const SLHDSA_SHA2_128S_PUBLIC_KEY_BYTES: usize = 32;
const RSA_PUBLIC_MAGIC: u32 = 0x3141_5352;

#[cfg(windows)]
mod mldsa_verify_adapter {
    #![deny(unsafe_op_in_unsafe_fn)]

    use std::ffi::c_int;

    unsafe extern "C" {
        fn fcitx5_mldsa65_verify(
            signature: *const u8,
            message: *const u8,
            message_len: usize,
            context: *const u8,
            context_len: usize,
            public_key: *const u8,
        ) -> c_int;
    }

    pub fn verify(signature: &[u8], message: &[u8], public_key: &[u8]) -> bool {
        if signature.is_empty() || message.is_empty() || public_key.is_empty() {
            return false;
        }
        // SAFETY: all slice pointers are non-null for the supplied lengths; the
        // verifier reads them only for this synchronous call.
        let status = unsafe {
            fcitx5_mldsa65_verify(
                signature.as_ptr(),
                message.as_ptr(),
                message.len(),
                std::ptr::null(),
                0,
                public_key.as_ptr(),
            )
        };
        status == 0
    }
}

#[cfg(windows)]
mod rsa_verify_adapter;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepositoryDependency {
    id: String,
    version: String,
}

impl RepositoryDependency {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn version(&self) -> &str {
        &self.version
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepositoryEntry {
    id: String,
    title: String,
    summary: String,
    version: String,
    release_sequence: u64,
    package_type: PackageType,
    architecture: String,
    download_url: String,
    sha256: HexDigest32,
    dependencies: Vec<RepositoryDependency>,
}

impl RepositoryEntry {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn summary(&self) -> &str {
        &self.summary
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn release_sequence(&self) -> u64 {
        self.release_sequence
    }

    pub fn package_type(&self) -> &PackageType {
        &self.package_type
    }

    pub fn architecture(&self) -> &str {
        &self.architecture
    }

    pub fn download_url(&self) -> &str {
        &self.download_url
    }

    pub fn sha256(&self) -> &HexDigest32 {
        &self.sha256
    }

    pub fn dependencies(&self) -> &[RepositoryDependency] {
        &self.dependencies
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepositoryIndex {
    format_version: u64,
    repository_id: String,
    channel: String,
    mirror_id: String,
    sequence: u64,
    generated_at: String,
    expires_at: String,
    key_id: String,
    targets_sha256: HexDigest32,
    packages: Vec<RepositoryEntry>,
}

impl RepositoryIndex {
    pub fn format_version(&self) -> u64 {
        self.format_version
    }

    pub fn repository_id(&self) -> &str {
        &self.repository_id
    }

    pub fn channel(&self) -> &str {
        &self.channel
    }

    pub fn mirror_id(&self) -> &str {
        &self.mirror_id
    }

    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    pub fn generated_at(&self) -> &str {
        &self.generated_at
    }

    pub fn expires_at(&self) -> &str {
        &self.expires_at
    }

    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    pub fn targets_sha256(&self) -> &HexDigest32 {
        &self.targets_sha256
    }

    pub fn packages(&self) -> &[RepositoryEntry] {
        &self.packages
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RepositoryVerificationPolicy<'a> {
    expected_repository_id: &'a str,
    expected_channel: &'a str,
    expected_mirror_id: &'a str,
    now_seconds: u64,
    accepted_sequence: Option<u64>,
    accepted_targets_sha256: Option<&'a str>,
    require_new_sequence: bool,
    accept_expired_refresh_reference: bool,
}

impl<'a> RepositoryVerificationPolicy<'a> {
    pub fn new(
        expected_repository_id: &'a str,
        expected_channel: &'a str,
        expected_mirror_id: &'a str,
        now_seconds: u64,
    ) -> Self {
        Self {
            expected_repository_id,
            expected_channel,
            expected_mirror_id,
            now_seconds,
            accepted_sequence: None,
            accepted_targets_sha256: None,
            require_new_sequence: false,
            accept_expired_refresh_reference: false,
        }
    }

    pub fn for_refresh_after(self, accepted_sequence: u64) -> Self {
        Self {
            accepted_sequence: Some(accepted_sequence),
            require_new_sequence: true,
            ..self
        }
    }

    pub fn for_cached(self, accepted_sequence: u64, accepted_targets_sha256: &'a str) -> Self {
        Self {
            accepted_sequence: Some(accepted_sequence),
            accepted_targets_sha256: Some(accepted_targets_sha256),
            require_new_sequence: false,
            ..self
        }
    }

    pub(crate) fn for_refresh_reference(self) -> Self {
        Self {
            accept_expired_refresh_reference: true,
            ..self
        }
    }
}

#[cfg(windows)]
mod miniz_archive_adapter;

#[cfg(windows)]
mod win32_fs_adapter;

#[cfg(windows)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepositorySequenceState {
    pub present: bool,
    pub valid: bool,
    pub maximum: u64,
}

#[cfg(windows)]
impl RepositorySequenceState {
    pub fn never_initialized() -> Self {
        Self {
            present: false,
            valid: false,
            maximum: 0,
        }
    }
}

#[cfg(windows)]
fn repository_sequence_state_path(data_root: impl AsRef<Path>, channel: &str) -> PathBuf {
    data_root
        .as_ref()
        .join("repository")
        .join(format!("sequence-{channel}.json"))
}

#[cfg(windows)]
fn parse_repository_sequence_state(bytes: &[u8], channel: &str) -> RepositorySequenceState {
    if bytes.is_empty() || bytes.len() > 1024 {
        return RepositorySequenceState {
            present: true,
            valid: false,
            maximum: 0,
        };
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return RepositorySequenceState {
            present: true,
            valid: false,
            maximum: 0,
        };
    };
    let prefix = format!("format_version=1\nchannel={channel}\nmax_release_sequence=");
    if !text.starts_with(&prefix) || !text.ends_with('\n') {
        return RepositorySequenceState {
            present: true,
            valid: false,
            maximum: 0,
        };
    }
    let maximum_line = &text[prefix.len()..text.len() - 1];
    if maximum_line.contains('\n')
        || maximum_line.contains('\r')
        || maximum_line.is_empty()
        || !maximum_line
            .chars()
            .all(|character| character.is_ascii_digit())
    {
        return RepositorySequenceState {
            present: true,
            valid: false,
            maximum: 0,
        };
    }
    let Ok(maximum) = maximum_line.parse::<u64>() else {
        return RepositorySequenceState {
            present: true,
            valid: false,
            maximum: 0,
        };
    };
    RepositorySequenceState {
        present: true,
        valid: true,
        maximum,
    }
}

#[cfg(windows)]
pub fn read_repository_sequence_state(
    data_root: impl AsRef<Path>,
    channel: &str,
) -> RepositorySequenceState {
    let path = repository_sequence_state_path(data_root, channel);
    let Ok(metadata) = fs::metadata(&path) else {
        return RepositorySequenceState::never_initialized();
    };
    let size = metadata.len();
    if size == 0 || size > 1024 {
        return RepositorySequenceState {
            present: true,
            valid: false,
            maximum: 0,
        };
    }
    let Ok(bytes) = fs::read(&path) else {
        return RepositorySequenceState {
            present: true,
            valid: false,
            maximum: 0,
        };
    };
    if bytes.len() as u64 != size {
        return RepositorySequenceState {
            present: true,
            valid: false,
            maximum: 0,
        };
    }
    parse_repository_sequence_state(&bytes, channel)
}

#[cfg(windows)]
pub fn write_repository_sequence_state(
    data_root: impl AsRef<Path>,
    channel: &str,
    maximum: u64,
) -> io::Result<()> {
    let path = repository_sequence_state_path(data_root, channel);
    fs::create_dir_all(path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "repository sequence state path is invalid",
        )
    })?)?;
    let mut temporary_name = path.as_os_str().to_owned();
    temporary_name.push(format!(
        ".{}.{}.tmp",
        win32_fs_adapter::current_process_id(),
        win32_fs_adapter::tick_count64()
    ));
    let temporary = PathBuf::from(temporary_name);
    let text = format!("format_version=1\nchannel={channel}\nmax_release_sequence={maximum}\n");
    fs::write(&temporary, text)?;
    win32_fs_adapter::replace_file(&temporary, &path).inspect_err(|_error| {
        let _ = fs::remove_file(&temporary);
    })
}

#[cfg(windows)]
mod provider_process_adapter;

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct PackageId(String);

impl PackageId {
    pub fn parse(value: &str) -> Result<Self, PackageIdError> {
        let bytes = value.as_bytes();
        if bytes.is_empty()
            || bytes.len() > MAX_PACKAGE_ID_BYTES
            || !bytes[0].is_ascii_lowercase()
            || !bytes.iter().all(|&byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'.' | b'-' | b'_')
            })
        {
            return Err(PackageIdError);
        }
        Ok(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PackageIdError;

impl fmt::Display for PackageIdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid package id")
    }
}

impl std::error::Error for PackageIdError {}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct SafeRelativePackagePath(String);

impl SafeRelativePackagePath {
    pub fn parse(value: &str) -> Result<Self, PackagePathError> {
        validate_package_path(value)?;
        Ok(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackagePathError {
    Empty,
    TooLong,
    AbsoluteOrRooted,
    BackslashSeparator,
    AlternateDataStream,
    EmptyComponent,
    DotComponent,
    ParentComponent,
    TrailingDotOrSpace,
    ControlCharacter,
    DosDeviceComponent,
}

impl fmt::Display for PackagePathError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "empty path",
            Self::TooLong => "path exceeds package path budget",
            Self::AbsoluteOrRooted => "absolute or rooted path",
            Self::BackslashSeparator => "backslash separator",
            Self::AlternateDataStream => "alternate data stream marker",
            Self::EmptyComponent => "empty path component",
            Self::DotComponent => "dot path component",
            Self::ParentComponent => "parent path component",
            Self::TrailingDotOrSpace => "component ends with dot or space",
            Self::ControlCharacter => "control character in path component",
            Self::DosDeviceComponent => "DOS device path component",
        })
    }
}

impl std::error::Error for PackagePathError {}

pub fn is_safe_relative_package_path(value: &str) -> bool {
    validate_package_path(value).is_ok()
}

fn validate_package_path(value: &str) -> Result<(), PackagePathError> {
    if value.is_empty() {
        return Err(PackagePathError::Empty);
    }
    if value.len() > MAX_PACKAGE_PATH_BYTES {
        return Err(PackagePathError::TooLong);
    }
    if value.starts_with('/')
        || value.starts_with('\\')
        || value.ends_with('/')
        || value.ends_with('\\')
    {
        return Err(PackagePathError::AbsoluteOrRooted);
    }
    if value.contains('\\') {
        return Err(PackagePathError::BackslashSeparator);
    }
    if value.contains(':') {
        return Err(PackagePathError::AlternateDataStream);
    }
    if value.as_bytes().contains(&0) {
        return Err(PackagePathError::ControlCharacter);
    }

    for component in value.split('/') {
        validate_component(component)?;
    }
    Ok(())
}

fn validate_component(component: &str) -> Result<(), PackagePathError> {
    if component.is_empty() {
        return Err(PackagePathError::EmptyComponent);
    }
    if component == "." {
        return Err(PackagePathError::DotComponent);
    }
    if component == ".." {
        return Err(PackagePathError::ParentComponent);
    }
    if component.ends_with('.') || component.ends_with(' ') {
        return Err(PackagePathError::TrailingDotOrSpace);
    }
    if component.bytes().any(|byte| byte < 0x20) {
        return Err(PackagePathError::ControlCharacter);
    }

    let stem = component
        .split_once('.')
        .map_or(component, |(stem, _)| stem);
    let lowered = stem.to_ascii_lowercase();
    if matches!(lowered.as_str(), "con" | "prn" | "aux" | "nul")
        || (lowered.len() == 4
            && ((lowered.starts_with("com") && matches!(lowered.as_bytes()[3], b'1'..=b'9'))
                || (lowered.starts_with("lpt") && matches!(lowered.as_bytes()[3], b'1'..=b'9'))))
    {
        return Err(PackagePathError::DosDeviceComponent);
    }
    Ok(())
}

pub fn has_windows_ordinal_case_collision<'a>(
    paths: impl IntoIterator<Item = &'a SafeRelativePackagePath>,
) -> bool {
    let mut seen = BTreeSet::new();
    for path in paths {
        let key = path.as_str().to_lowercase();
        if !seen.insert(key) {
            return true;
        }
    }
    false
}

#[cfg(windows)]
pub mod update;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolutionError {
    code: &'static str,
    message: String,
}

impl ResolutionError {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for ResolutionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ResolutionError {}

pub fn resolve_exact_dependencies(
    available: &[Manifest],
    requested_ids: &[&str],
) -> Result<Vec<String>, ResolutionError> {
    let entries: Vec<_> = available
        .iter()
        .map(|manifest| DependencyResolutionEntry {
            id: manifest.id().as_str().to_owned(),
            version: manifest.version().to_owned(),
            dependencies: manifest
                .dependencies()
                .iter()
                .map(|dependency| DependencyResolutionDependency {
                    id: dependency.id().as_str().to_owned(),
                    version: dependency.version().to_owned(),
                })
                .collect(),
        })
        .collect();
    resolve_exact_dependency_entries(&entries, requested_ids)
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DependencyResolutionDependency {
    id: String,
    version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DependencyResolutionEntry {
    id: String,
    version: String,
    dependencies: Vec<DependencyResolutionDependency>,
}

fn resolve_exact_dependency_entries(
    available: &[DependencyResolutionEntry],
    requested_ids: &[&str],
) -> Result<Vec<String>, ResolutionError> {
    let mut packages = Vec::<(&str, &DependencyResolutionEntry)>::new();
    for package in available {
        if packages.iter().any(|(id, _)| *id == package.id.as_str()) {
            return Err(resolution_error("repository contains duplicate package id"));
        }
        packages.push((package.id.as_str(), package));
    }

    let mut visits = Vec::<(&str, Visit)>::new();
    let mut result = Vec::new();
    for id in requested_ids {
        visit_dependency_entry(id, &packages, &mut visits, &mut result)?;
    }
    Ok(result)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Visit {
    Visiting,
    Complete,
}

fn visit_dependency_entry<'a>(
    id: &'a str,
    packages: &[(&'a str, &'a DependencyResolutionEntry)],
    visits: &mut Vec<(&'a str, Visit)>,
    result: &mut Vec<String>,
) -> Result<(), ResolutionError> {
    if let Some((_, state)) = visits.iter().find(|(visited_id, _)| *visited_id == id) {
        return match state {
            Visit::Visiting => Err(resolution_error("dependency cycle detected")),
            Visit::Complete => Ok(()),
        };
    }
    let manifest = packages
        .iter()
        .find_map(|(package_id, package)| (*package_id == id).then_some(*package))
        .ok_or_else(|| resolution_error(format!("required package is unavailable: {id}")))?;

    visits.push((id, Visit::Visiting));
    for dependency in &manifest.dependencies {
        let target = packages
            .iter()
            .find_map(|(package_id, package)| (*package_id == dependency.id).then_some(*package))
            .ok_or_else(|| resolution_error("exact dependency version is unavailable"))?;
        if target.version != dependency.version {
            return Err(resolution_error("exact dependency version is unavailable"));
        }
        visit_dependency_entry(dependency.id.as_str(), packages, visits, result)?;
    }
    if let Some((_, state)) = visits.iter_mut().find(|(visited_id, _)| *visited_id == id) {
        *state = Visit::Complete;
    }
    result.push(id.to_owned());
    Ok(())
}

fn resolution_error(message: impl Into<String>) -> ResolutionError {
    ResolutionError {
        code: "resolution_failed",
        message: message.into(),
    }
}

#[cfg(windows)]
mod repair_ffi;

mod keyring_signature;
pub use keyring_signature::*;
mod repository_index;
pub use repository_index::*;
mod payload_staging;
pub use payload_staging::*;
mod install_state;
pub use install_state::*;
mod archive;
pub use archive::*;

mod provider;
pub use provider::*;
mod digest;
pub use digest::*;
mod manifest;
pub use manifest::*;
mod json;
use json::*;

#[cfg(test)]
mod tests;
