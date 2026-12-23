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
    script: PathBuf,
    working_directory: PathBuf,
    rime_user_directory: PathBuf,
    download_cache_directory: PathBuf,
    package_spec: String,
    trust: ProviderTrust,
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
    code: &'static str,
    message: String,
}

impl ProviderError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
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

fn provider_error(code: &'static str, message: impl Into<String>) -> ProviderError {
    ProviderError::new(code, message)
}

fn contains_cmd_metacharacters(path: &Path) -> bool {
    path.as_os_str().encode_wide().any(|character| {
        matches!(
            character,
            0x25 | 0x21 | 0x3f | 0x26 | 0x7c | 0x3c | 0x3e | 0x5e | 0x22
        )
    })
}

fn valid_provider_package_spec(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 256
        && !value.contains("..")
        && bytes.iter().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b'/' | b'@' | b':')
        })
}

fn classify_provider_source(value: &str) -> ProviderTrust {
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

enum ProviderProcessErrorKind {
    Launch,
    Timeout,
}

struct ProviderProcessError {
    kind: ProviderProcessErrorKind,
}

impl ProviderProcessError {
    fn launch() -> Self {
        Self {
            kind: ProviderProcessErrorKind::Launch,
        }
    }

    fn timeout() -> Self {
        Self {
            kind: ProviderProcessErrorKind::Timeout,
        }
    }

    fn kind(&self) -> &ProviderProcessErrorKind {
        &self.kind
    }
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HexDigest32(String);

impl HexDigest32 {
    pub fn parse(value: &str) -> Result<Self, HexDigestError> {
        if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(HexDigestError);
        }
        Ok(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HexDigestError;

impl fmt::Display for HexDigestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid 32-byte hex digest")
    }
}

impl std::error::Error for HexDigestError {}

pub fn sha256_digest(bytes: &[u8]) -> HexDigest32 {
    HexDigest32(hex_lower(&sha256_bytes(bytes)))
}

pub fn blake3_digest(bytes: &[u8]) -> HexDigest32 {
    HexDigest32(blake3::hash(bytes).to_hex().to_string())
}

fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    const INITIAL_STATE: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    const ROUND_CONSTANTS: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut state = INITIAL_STATE;
    let mut block = [0_u8; 64];
    let block_count = bytes.len() / 64;
    for index in 0..block_count {
        block.copy_from_slice(&bytes[index * 64..index * 64 + 64]);
        sha256_compress(&mut state, &block, &ROUND_CONSTANTS);
    }

    let remainder = &bytes[block_count * 64..];
    block = [0_u8; 64];
    block[..remainder.len()].copy_from_slice(remainder);
    block[remainder.len()] = 0x80;
    if remainder.len() >= 56 {
        sha256_compress(&mut state, &block, &ROUND_CONSTANTS);
        block = [0_u8; 64];
    }
    let bit_len = (bytes.len() as u64).wrapping_mul(8);
    block[56..64].copy_from_slice(&bit_len.to_be_bytes());
    sha256_compress(&mut state, &block, &ROUND_CONSTANTS);

    let mut digest = [0_u8; 32];
    for (index, word) in state.iter().enumerate() {
        digest[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

fn sha256_compress(state: &mut [u32; 8], block: &[u8; 64], round_constants: &[u32; 64]) {
    let mut schedule = [0_u32; 64];
    for index in 0..16 {
        schedule[index] = u32::from_be_bytes([
            block[index * 4],
            block[index * 4 + 1],
            block[index * 4 + 2],
            block[index * 4 + 3],
        ]);
    }
    for index in 16..64 {
        let s0 = schedule[index - 15].rotate_right(7)
            ^ schedule[index - 15].rotate_right(18)
            ^ (schedule[index - 15] >> 3);
        let s1 = schedule[index - 2].rotate_right(17)
            ^ schedule[index - 2].rotate_right(19)
            ^ (schedule[index - 2] >> 10);
        schedule[index] = schedule[index - 16]
            .wrapping_add(s0)
            .wrapping_add(schedule[index - 7])
            .wrapping_add(s1);
    }

    let mut a = state[0];
    let mut b = state[1];
    let mut c = state[2];
    let mut d = state[3];
    let mut e = state[4];
    let mut f = state[5];
    let mut g = state[6];
    let mut h = state[7];

    for index in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let choice = (e & f) ^ ((!e) & g);
        let temp1 = h
            .wrapping_add(s1)
            .wrapping_add(choice)
            .wrapping_add(round_constants[index])
            .wrapping_add(schedule[index]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let majority = (a & b) ^ (a & c) ^ (b & c);
        let temp2 = s0.wrapping_add(majority);

        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(temp1);
        d = c;
        c = b;
        b = a;
        a = temp1.wrapping_add(temp2);
    }

    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
    state[5] = state[5].wrapping_add(f);
    state[6] = state[6].wrapping_add(g);
    state[7] = state[7].wrapping_add(h);
}

fn hex_lower_bytes(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(char::from(HEX[usize::from(byte >> 4)]));
        output.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    output
}

fn hex_lower(bytes: &[u8; 32]) -> String {
    hex_lower_bytes(bytes)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayloadHashes {
    blake3: Option<HexDigest32>,
    sha256: Option<HexDigest32>,
}

impl PayloadHashes {
    pub fn v1_sha256(sha256: HexDigest32) -> Self {
        Self {
            blake3: None,
            sha256: Some(sha256),
        }
    }

    pub fn v2_blake3(blake3: HexDigest32, sha256: Option<HexDigest32>) -> Self {
        Self {
            blake3: Some(blake3),
            sha256,
        }
    }

    pub fn blake3(&self) -> Option<&HexDigest32> {
        self.blake3.as_ref()
    }

    pub fn sha256(&self) -> Option<&HexDigest32> {
        self.sha256.as_ref()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedArtifact {
    package_id: PackageId,
    path: SafeRelativePackagePath,
    size: u64,
    hashes: PayloadHashes,
}

impl VerifiedArtifact {
    pub fn new(
        package_id: PackageId,
        path: SafeRelativePackagePath,
        size: u64,
        hashes: PayloadHashes,
    ) -> Self {
        Self {
            package_id,
            path,
            size,
            hashes,
        }
    }

    pub fn package_id(&self) -> &PackageId {
        &self.package_id
    }

    pub fn path(&self) -> &SafeRelativePackagePath {
        &self.path
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn hashes(&self) -> &PayloadHashes {
        &self.hashes
    }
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PackageType {
    Core,
    Addon,
    InputMethodData,
    Theme,
    Translation,
}

impl PackageType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::Addon => "addon",
            Self::InputMethodData => "inputmethod-data",
            Self::Theme => "theme",
            Self::Translation => "translation",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceProvenance {
    repository: String,
    commit: String,
    build_script: String,
}

impl SourceProvenance {
    pub fn repository(&self) -> &str {
        &self.repository
    }

    pub fn commit(&self) -> &str {
        &self.commit
    }

    pub fn build_script(&self) -> &str {
        &self.build_script
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DataBoundary {
    program: String,
    user_data: String,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum RuntimeOs {
    Win7,
    Win10,
    Win11,
}

impl RuntimeOs {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "win7" => Some(Self::Win7),
            "win10" => Some(Self::Win10),
            "win11" => Some(Self::Win11),
            _ => None,
        }
    }
}

#[cfg(windows)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProgramDataRoots {
    program_root: PathBuf,
    user_data_root: PathBuf,
}

#[cfg(windows)]
impl ProgramDataRoots {
    pub fn new(
        program_root: impl AsRef<Path>,
        user_data_root: impl AsRef<Path>,
    ) -> Result<Self, LifecycleError> {
        let program_root = canonical_root(program_root.as_ref())?;
        let user_data_root = canonical_root(user_data_root.as_ref())?;
        if roots_overlap(&program_root, &user_data_root) {
            return Err(lifecycle_error(
                "unsafe_path",
                "program and durable data roots must be distinct and non-overlapping",
            ));
        }
        Ok(Self {
            program_root,
            user_data_root,
        })
    }

    pub fn program_root(&self) -> &Path {
        &self.program_root
    }

    pub fn user_data_root(&self) -> &Path {
        &self.user_data_root
    }
}

impl Default for DataBoundary {
    fn default() -> Self {
        Self {
            program: "versioned".to_owned(),
            user_data: "durable".to_owned(),
        }
    }
}

impl DataBoundary {
    pub fn program(&self) -> &str {
        &self.program
    }

    pub fn user_data(&self) -> &str {
        &self.user_data
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dependency {
    id: PackageId,
    version: String,
}

impl Dependency {
    pub fn id(&self) -> &PackageId {
        &self.id
    }

    pub fn version(&self) -> &str {
        &self.version
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Manifest {
    format_version: u64,
    id: PackageId,
    version: String,
    package_type: PackageType,
    architecture: String,
    min_os: String,
    core_api: String,
    addon_abi: String,
    dependencies: Vec<Dependency>,
    license: String,
    source_commit: String,
    runtime_abi: Option<String>,
    runtime_build: Option<String>,
    source_provenance: Option<SourceProvenance>,
    data_boundary: Option<DataBoundary>,
    permissions: Vec<String>,
    files: Vec<VerifiedArtifact>,
    key_id: PackageId,
}

impl Manifest {
    pub fn format_version(&self) -> u64 {
        self.format_version
    }

    pub fn id(&self) -> &PackageId {
        &self.id
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn package_type(&self) -> &PackageType {
        &self.package_type
    }

    pub fn architecture(&self) -> &str {
        &self.architecture
    }

    pub fn min_os(&self) -> &str {
        &self.min_os
    }

    pub fn core_api(&self) -> &str {
        &self.core_api
    }

    pub fn addon_abi(&self) -> &str {
        &self.addon_abi
    }

    pub fn dependencies(&self) -> &[Dependency] {
        &self.dependencies
    }

    pub fn license(&self) -> &str {
        &self.license
    }

    pub fn source_commit(&self) -> &str {
        &self.source_commit
    }

    pub fn runtime_abi(&self) -> Option<&str> {
        self.runtime_abi.as_deref()
    }

    pub fn runtime_build(&self) -> Option<&str> {
        self.runtime_build.as_deref()
    }

    pub fn source_provenance(&self) -> Option<&SourceProvenance> {
        self.source_provenance.as_ref()
    }

    pub fn data_boundary(&self) -> Option<&DataBoundary> {
        self.data_boundary.as_ref()
    }

    pub fn permissions(&self) -> &[String] {
        &self.permissions
    }

    pub fn files(&self) -> &[VerifiedArtifact] {
        &self.files
    }

    pub fn key_id(&self) -> &PackageId {
        &self.key_id
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManifestError {
    code: &'static str,
    message: String,
}

impl ManifestError {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for ManifestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ManifestError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompatibilityError {
    code: &'static str,
    message: String,
}

impl CompatibilityError {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for CompatibilityError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CompatibilityError {}

pub fn parse_manifest(bytes: &str) -> Result<Manifest, ManifestError> {
    if bytes.is_empty() || bytes.len() > MAX_MANIFEST_BYTES {
        return Err(manifest_error(
            "invalid_manifest",
            "manifest size is outside the accepted range",
        ));
    }

    let document = JsonParser::new(bytes)
        .parse()
        .map_err(|message| manifest_error("invalid_manifest", message))?;
    let object = document
        .as_object()
        .ok_or_else(|| manifest_error("invalid_manifest", "expected a JSON object"))?;
    let format_version = require_unsigned(object, "format_version", "unsupported_manifest")?;
    let mut required_keys = vec![
        "format_version",
        "id",
        "version",
        "type",
        "architecture",
        "min_os",
        "core_api",
        "addon_abi",
        "dependencies",
        "license",
        "source_commit",
        "permissions",
        "key_id",
    ];
    if format_version == MANIFEST_FORMAT_VERSION_V2 {
        required_keys.extend(["runtime_abi", "runtime_build", "source", "data_policy"]);
    }
    require_object_keys(object, &required_keys, &["files", "payload"])?;

    if format_version != MANIFEST_FORMAT_VERSION_V1 && format_version != MANIFEST_FORMAT_VERSION_V2
    {
        return Err(manifest_error(
            "unsupported_manifest",
            "format_version is unsupported",
        ));
    }
    if (format_version == MANIFEST_FORMAT_VERSION_V1
        && (!object_contains(object, "files") || object_contains(object, "payload")))
        || (format_version == MANIFEST_FORMAT_VERSION_V2
            && (!object_contains(object, "payload") || object_contains(object, "files")))
    {
        return Err(manifest_error(
            "invalid_manifest",
            "manifest payload schema does not match format version",
        ));
    }

    let id = PackageId::parse(&require_string(object, "id", MAX_PACKAGE_ID_BYTES, false)?)
        .map_err(|_| manifest_error("invalid_manifest", "package identity is invalid"))?;
    let version = require_ascii_token_string(object, "version", MAX_VERSION_BYTES, ".+-_")?;
    let package_type = parse_package_type(&require_string(object, "type", 32, false)?)?;
    let architecture = require_string(object, "architecture", 8, false)?;
    if !matches!(architecture.as_str(), "any" | "x86" | "x64") {
        return Err(manifest_error(
            "invalid_manifest",
            "package architecture is invalid",
        ));
    }
    let min_os = require_string(object, "min_os", 32, false)?;
    let core_api = require_string(object, "core_api", MAX_VERSION_BYTES, false)?;
    let addon_abi = require_string(object, "addon_abi", MAX_VERSION_BYTES, true)?;
    let license = require_string(object, "license", MAX_METADATA_BYTES, false)?;
    let source_commit = require_string(object, "source_commit", 128, false)?;
    let (runtime_abi, runtime_build, source_provenance, data_boundary) = if format_version
        == MANIFEST_FORMAT_VERSION_V2
    {
        let runtime_abi = require_ascii_token_string(object, "runtime_abi", 32, ".+-_")?;
        let source = require_object(object, "source")?;
        require_object_keys(source, &["repository", "commit", "build_script"], &[])?;
        let repository = require_provenance_repository(source)?;
        let commit = require_ascii_hex_string(source, "commit", 64)?;
        if commit != source_commit {
            return Err(manifest_error(
                "invalid_manifest",
                "source commit differs from source provenance",
            ));
        }
        let build_script = SafeRelativePackagePath::parse(&require_string(
            source,
            "build_script",
            MAX_PACKAGE_PATH_BYTES,
            false,
        )?)
        .map_err(|_| manifest_error("invalid_manifest", "source build script path is invalid"))?;
        let runtime_build = require_runtime_build(object, &commit, build_script.as_str())?;
        let data_policy = require_object(object, "data_policy")?;
        require_object_keys(data_policy, &["program", "user_data"], &[])?;
        let data_boundary = DataBoundary {
            program: require_enum_string(data_policy, "program", "versioned")?,
            user_data: require_enum_string(data_policy, "user_data", "durable")?,
        };
        (
            Some(runtime_abi),
            Some(runtime_build),
            Some(SourceProvenance {
                repository,
                commit,
                build_script: build_script.as_str().to_owned(),
            }),
            Some(data_boundary),
        )
    } else {
        (None, None, None, None)
    };
    let key_id = PackageId::parse(&require_string(
        object,
        "key_id",
        MAX_PACKAGE_ID_BYTES,
        false,
    )?)
    .map_err(|_| manifest_error("invalid_manifest", "package key id is invalid"))?;

    let dependencies = parse_dependencies(require_array(object, "dependencies")?)?;
    let permissions = parse_permissions(require_array(object, "permissions")?)?;
    let files = parse_manifest_files(format_version, &id, object)?;

    Ok(Manifest {
        format_version,
        id,
        version,
        package_type,
        architecture,
        min_os,
        core_api,
        addon_abi,
        dependencies,
        license,
        source_commit,
        runtime_abi,
        runtime_build,
        source_provenance,
        data_boundary,
        permissions,
        files,
        key_id,
    })
}

pub fn validate_manifest_compatibility(
    manifest: &Manifest,
    architecture: &str,
) -> Result<(), CompatibilityError> {
    validate_manifest_compatibility_for_runtime(manifest, architecture, RuntimeOs::Win10)
}

pub fn validate_manifest_compatibility_for_runtime(
    manifest: &Manifest,
    architecture: &str,
    runtime_os: RuntimeOs,
) -> Result<(), CompatibilityError> {
    validate_manifest_compatibility_fields(
        manifest.package_type(),
        manifest.architecture(),
        manifest.min_os(),
        manifest.runtime_abi(),
        manifest.core_api(),
        manifest.addon_abi(),
        architecture,
        runtime_os,
    )
}

#[allow(clippy::too_many_arguments)]
fn validate_manifest_compatibility_fields(
    package_type: &PackageType,
    package_architecture: &str,
    min_os: &str,
    runtime_abi: Option<&str>,
    core_api: &str,
    addon_abi: &str,
    architecture: &str,
    runtime_os: RuntimeOs,
) -> Result<(), CompatibilityError> {
    if !matches!(architecture, "x64" | "x86") {
        return Err(compatibility_error("runtime architecture is invalid"));
    }
    if package_architecture != "any" && package_architecture != architecture {
        return Err(compatibility_error(
            "package architecture does not match this runtime",
        ));
    }
    if min_os != "6.1-sp1" && min_os != "10.0" {
        return Err(compatibility_error("package minimum OS is invalid"));
    }
    let required_os = if min_os == "6.1-sp1" {
        RuntimeOs::Win7
    } else {
        RuntimeOs::Win10
    };
    if required_os > runtime_os {
        return Err(compatibility_error(
            "package requires an unsupported minimum OS",
        ));
    }
    if let Some(runtime_abi) = runtime_abi {
        if runtime_abi != SUPPORTED_RUNTIME_ABI {
            return Err(compatibility_error(
                "runtime ABI does not match this engine",
            ));
        }
    }
    if core_api != SUPPORTED_CORE_API {
        return Err(compatibility_error(
            "package requires an unsupported Core API",
        ));
    }
    if package_type == &PackageType::Addon && addon_abi != SUPPORTED_ADDON_ABI {
        return Err(compatibility_error("addon ABI does not match this engine"));
    }
    Ok(())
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

fn parse_package_type(value: &str) -> Result<PackageType, ManifestError> {
    match value {
        "core" => Ok(PackageType::Core),
        "addon" => Ok(PackageType::Addon),
        "inputmethod-data" => Ok(PackageType::InputMethodData),
        "theme" => Ok(PackageType::Theme),
        "translation" => Ok(PackageType::Translation),
        _ => Err(manifest_error(
            "invalid_manifest",
            "unsupported package type",
        )),
    }
}

fn parse_dependencies(values: &[JsonValue]) -> Result<Vec<Dependency>, ManifestError> {
    if values.len() > MAX_DEPENDENCY_COUNT {
        return Err(manifest_error(
            "invalid_manifest",
            "dependencies must be a bounded array",
        ));
    }
    let mut ids = BTreeSet::new();
    let mut result = Vec::new();
    for value in values {
        let object = value
            .as_object()
            .ok_or_else(|| manifest_error("invalid_manifest", "expected a JSON object"))?;
        require_object_keys(object, &["id", "version"], &[])?;
        let id = PackageId::parse(&require_string(object, "id", MAX_PACKAGE_ID_BYTES, false)?)
            .map_err(|_| manifest_error("invalid_manifest", "dependency identity is invalid"))?;
        if !ids.insert(id.as_str().to_owned()) {
            return Err(manifest_error(
                "invalid_manifest",
                "dependency identity is invalid or duplicated",
            ));
        }
        let version = require_ascii_token_string(object, "version", MAX_VERSION_BYTES, ".+-_")?;
        result.push(Dependency { id, version });
    }
    Ok(result)
}

fn parse_permissions(values: &[JsonValue]) -> Result<Vec<String>, ManifestError> {
    if values.len() > MAX_PERMISSION_COUNT {
        return Err(manifest_error(
            "invalid_manifest",
            "permissions must be a bounded array",
        ));
    }
    let mut names = BTreeSet::new();
    let mut result = Vec::new();
    for value in values {
        let permission = value
            .as_string()
            .ok_or_else(|| manifest_error("invalid_manifest", "permission must be a string"))?;
        if permission.len() > 64
            || !is_ascii_token(permission, "-_")
            || !names.insert(permission.to_owned())
        {
            return Err(manifest_error(
                "invalid_manifest",
                "permission is invalid or duplicated",
            ));
        }
        result.push(permission.to_owned());
    }
    Ok(result)
}

fn parse_manifest_files(
    format_version: u64,
    package_id: &PackageId,
    object: &[(String, JsonValue)],
) -> Result<Vec<VerifiedArtifact>, ManifestError> {
    let files_key = if format_version == MANIFEST_FORMAT_VERSION_V1 {
        "files"
    } else {
        "payload"
    };
    let values = require_array(object, files_key)?;
    if values.is_empty() || values.len() > MAX_FILE_COUNT {
        return Err(manifest_error(
            "invalid_manifest",
            "files must be a non-empty bounded array",
        ));
    }

    let mut exact_paths = BTreeSet::new();
    let mut windows_paths = BTreeSet::new();
    let mut total_size = 0_u64;
    let mut result = Vec::new();
    for value in values {
        let file = value
            .as_object()
            .ok_or_else(|| manifest_error("invalid_manifest", "expected a JSON object"))?;
        if format_version == MANIFEST_FORMAT_VERSION_V1 {
            require_object_keys(file, &["path", "size", "sha256"], &[])?;
        } else {
            require_object_keys(file, &["path", "size", "hashes"], &[])?;
        }

        let path = SafeRelativePackagePath::parse(&require_string(
            file,
            "path",
            MAX_PACKAGE_PATH_BYTES,
            false,
        )?)
        .map_err(|_| manifest_error("invalid_manifest", "file path is invalid"))?;
        let size = require_unsigned(file, "size", "invalid_manifest")?;
        if size > MAX_FILE_BYTES || total_size > MAX_PAYLOAD_BYTES.saturating_sub(size) {
            return Err(manifest_error(
                "invalid_manifest",
                "file entry violates path, hash or resource limits",
            ));
        }
        total_size += size;
        if !exact_paths.insert(path.as_str().to_owned())
            || !windows_paths.insert(path.as_str().to_lowercase())
        {
            return Err(manifest_error(
                "invalid_manifest",
                "file entry violates path, hash or resource limits",
            ));
        }

        let hashes = if format_version == MANIFEST_FORMAT_VERSION_V1 {
            PayloadHashes::v1_sha256(
                HexDigest32::parse(&require_string(file, "sha256", 64, false)?)
                    .map_err(|_| manifest_error("invalid_manifest", "file hash is invalid"))?,
            )
        } else {
            let hashes = require_object(file, "hashes")?;
            require_object_keys(hashes, &["blake3"], &["sha256"])?;
            let blake3 = HexDigest32::parse(&require_string(hashes, "blake3", 64, false)?)
                .map_err(|_| manifest_error("invalid_manifest", "file hash is invalid"))?;
            let sha256 = if object_contains(hashes, "sha256") {
                Some(
                    HexDigest32::parse(&require_string(hashes, "sha256", 64, false)?)
                        .map_err(|_| manifest_error("invalid_manifest", "file hash is invalid"))?,
                )
            } else {
                None
            };
            PayloadHashes::v2_blake3(blake3, sha256)
        };
        result.push(VerifiedArtifact::new(
            package_id.clone(),
            path,
            size,
            hashes,
        ));
    }
    Ok(result)
}

fn require_object_keys(
    object: &[(String, JsonValue)],
    required: &[&str],
    optional: &[&str],
) -> Result<(), ManifestError> {
    for key in required {
        if !object_contains(object, key) {
            return Err(manifest_error(
                "invalid_manifest",
                format!("missing required key: {key}"),
            ));
        }
    }
    for (key, _) in object {
        if !required
            .iter()
            .chain(optional.iter())
            .any(|allowed| *allowed == key)
        {
            return Err(manifest_error(
                "invalid_manifest",
                format!("unknown key: {key}"),
            ));
        }
    }
    Ok(())
}

fn require_string(
    object: &[(String, JsonValue)],
    key: &str,
    maximum: usize,
    allow_empty: bool,
) -> Result<String, ManifestError> {
    let value = object_get(object, key)
        .and_then(JsonValue::as_string)
        .ok_or_else(|| manifest_error("invalid_manifest", format!("{key} must be a string")))?;
    if (!allow_empty && value.is_empty()) || value.len() > maximum || value.contains('\0') {
        return Err(manifest_error(
            "invalid_manifest",
            format!("{key} has an invalid length"),
        ));
    }
    Ok(value.to_owned())
}

fn require_ascii_token_string(
    object: &[(String, JsonValue)],
    key: &str,
    maximum: usize,
    extra: &str,
) -> Result<String, ManifestError> {
    let value = require_string(object, key, maximum, false)?;
    if !is_ascii_token(&value, extra) {
        return Err(manifest_error(
            "invalid_manifest",
            format!("{key} is not an accepted token"),
        ));
    }
    Ok(value)
}

fn require_ascii_hex_string(
    object: &[(String, JsonValue)],
    key: &str,
    maximum: usize,
) -> Result<String, ManifestError> {
    let value = require_string(object, key, maximum, false)?;
    if value.len() < 8 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(manifest_error(
            "invalid_manifest",
            format!("{key} is not a bounded hexadecimal commit"),
        ));
    }
    Ok(value)
}

fn require_provenance_repository(object: &[(String, JsonValue)]) -> Result<String, ManifestError> {
    let value = require_string(object, "repository", 256, false)?;
    if !value.is_ascii()
        || !(value.starts_with("https://") || value.starts_with("http://"))
        || value.bytes().any(|byte| {
            !(byte.is_ascii_alphanumeric() || b":/?#[]@!$&'()*+,;=.-_~".contains(&byte))
        })
    {
        return Err(manifest_error(
            "invalid_manifest",
            "source repository provenance is invalid",
        ));
    }
    Ok(value)
}

fn require_runtime_build(
    object: &[(String, JsonValue)],
    commit: &str,
    build_script: &str,
) -> Result<String, ManifestError> {
    let value = require_string(object, "runtime_build", 192, false)?;
    let expected = format!("{commit}+{build_script}");
    if value != expected
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._+-/".contains(&byte))
    {
        return Err(manifest_error(
            "invalid_manifest",
            "runtime_build provenance is inconsistent",
        ));
    }
    Ok(value)
}

fn require_enum_string(
    object: &[(String, JsonValue)],
    key: &str,
    expected: &str,
) -> Result<String, ManifestError> {
    let value = require_ascii_token_string(object, key, 32, "_")?;
    if value != expected {
        return Err(manifest_error(
            "invalid_manifest",
            format!("{key} has an unsupported value"),
        ));
    }
    Ok(value)
}

fn require_unsigned(
    object: &[(String, JsonValue)],
    key: &str,
    error_code: &'static str,
) -> Result<u64, ManifestError> {
    object_get(object, key)
        .and_then(JsonValue::as_number)
        .ok_or_else(|| manifest_error(error_code, format!("{key} must be an unsigned integer")))
}

fn require_array<'a>(
    object: &'a [(String, JsonValue)],
    key: &str,
) -> Result<&'a [JsonValue], ManifestError> {
    object_get(object, key)
        .and_then(JsonValue::as_array)
        .ok_or_else(|| manifest_error("invalid_manifest", format!("{key} must be an array")))
}

fn require_object<'a>(
    object: &'a [(String, JsonValue)],
    key: &str,
) -> Result<&'a [(String, JsonValue)], ManifestError> {
    object_get(object, key)
        .and_then(JsonValue::as_object)
        .ok_or_else(|| manifest_error("invalid_manifest", format!("{key} must be an object")))
}

fn require_object_keys_with_code(
    object: &[(String, JsonValue)],
    required: &[&str],
    optional: &[&str],
    _code: &'static str,
) -> Result<(), KeyringError> {
    for key in required {
        if !object_contains(object, key) {
            return Err(keyring_error(format!("missing required key: {key}")));
        }
    }
    for (key, _) in object {
        if !required
            .iter()
            .chain(optional.iter())
            .any(|allowed| *allowed == key)
        {
            return Err(keyring_error(format!("unknown key: {key}")));
        }
    }
    Ok(())
}

fn require_object_for_code<'a>(
    object: &'a [(String, JsonValue)],
    key: &str,
    _code: &'static str,
) -> Result<&'a [(String, JsonValue)], KeyringError> {
    object_get(object, key)
        .and_then(JsonValue::as_object)
        .ok_or_else(|| keyring_error(format!("{key} must be an object")))
}

fn require_string_for_code(
    object: &[(String, JsonValue)],
    key: &str,
    maximum: usize,
    allow_empty: bool,
    _code: &'static str,
) -> Result<String, KeyringError> {
    let value = object_get(object, key)
        .and_then(JsonValue::as_string)
        .ok_or_else(|| keyring_error(format!("{key} must be a string")))?;
    if (!allow_empty && value.is_empty()) || value.len() > maximum || value.contains('\0') {
        return Err(keyring_error(format!("{key} has an invalid length")));
    }
    Ok(value.to_owned())
}

fn object_contains(object: &[(String, JsonValue)], key: &str) -> bool {
    object.iter().any(|(candidate, _)| candidate == key)
}

fn object_get<'a>(object: &'a [(String, JsonValue)], key: &str) -> Option<&'a JsonValue> {
    object
        .iter()
        .rev()
        .find_map(|(candidate, value)| (candidate == key).then_some(value))
}

fn is_ascii_token(value: &str, extra: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || extra.as_bytes().contains(&byte))
}

fn decode_base64(value: &str) -> Result<Vec<u8>, ()> {
    if value.is_empty() || !value.len().is_multiple_of(4) {
        return Err(());
    }
    let mut output = Vec::with_capacity(value.len() / 4 * 3);
    let chunk_count = value.len() / 4;
    for index in 0..chunk_count {
        let chunk = &value.as_bytes()[index * 4..index * 4 + 4];
        let last = index + 1 == chunk_count;
        let a = base64_value(chunk[0]).ok_or(())?;
        let b = base64_value(chunk[1]).ok_or(())?;
        let c = if chunk[2] == b'=' {
            if !last || chunk[3] != b'=' {
                return Err(());
            }
            None
        } else {
            Some(base64_value(chunk[2]).ok_or(())?)
        };
        let d = if chunk[3] == b'=' {
            if !last {
                return Err(());
            }
            None
        } else {
            Some(base64_value(chunk[3]).ok_or(())?)
        };
        output.push((a << 2) | (b >> 4));
        if let Some(c) = c {
            output.push((b << 4) | (c >> 2));
            if let Some(d) = d {
                output.push((c << 6) | d);
            }
        }
    }
    Ok(output)
}

fn encode_base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        output.push(ALPHABET[usize::from(first >> 2)] as char);
        output.push(ALPHABET[usize::from((first & 0x03) << 4 | second >> 4)] as char);
        output.push(if chunk.len() > 1 {
            ALPHABET[usize::from((second & 0x0f) << 2 | third >> 6)] as char
        } else {
            '='
        });
        output.push(if chunk.len() > 2 {
            ALPHABET[usize::from(third & 0x3f)] as char
        } else {
            '='
        });
    }
    output
}

fn base64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum JsonValue {
    Object(Vec<(String, JsonValue)>),
    Array(Vec<JsonValue>),
    String(String),
    Number(u64),
    Bool(bool),
    Null,
}

impl JsonValue {
    fn as_object(&self) -> Option<&[(String, JsonValue)]> {
        match self {
            Self::Object(value) => Some(value),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            Self::Array(value) => Some(value),
            _ => None,
        }
    }

    fn as_string(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    fn as_number(&self) -> Option<u64> {
        match self {
            Self::Number(value) => Some(*value),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    input: &'a str,
    index: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self { input, index: 0 }
    }

    fn parse(mut self) -> Result<JsonValue, String> {
        let value = self.parse_value()?;
        self.skip_whitespace();
        if self.index != self.input.len() {
            return Err("manifest has trailing bytes".to_owned());
        }
        Ok(value)
    }

    fn parse_value(&mut self) -> Result<JsonValue, String> {
        self.skip_whitespace();
        match self.peek_byte() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string().map(JsonValue::String),
            Some(b'0'..=b'9') => self.parse_number().map(JsonValue::Number),
            Some(b't') => self.consume_literal("true").map(|()| JsonValue::Bool(true)),
            Some(b'f') => self
                .consume_literal("false")
                .map(|()| JsonValue::Bool(false)),
            Some(b'n') => self.consume_literal("null").map(|()| JsonValue::Null),
            _ => Err("manifest is not strict JSON".to_owned()),
        }
    }

    fn parse_object(&mut self) -> Result<JsonValue, String> {
        self.expect_byte(b'{')?;
        let mut values = Vec::new();
        self.skip_whitespace();
        if self.consume_byte(b'}') {
            return Ok(JsonValue::Object(values));
        }
        loop {
            self.skip_whitespace();
            let key = self.parse_string()?;
            self.skip_whitespace();
            self.expect_byte(b':')?;
            let value = self.parse_value()?;
            values.push((key, value));
            self.skip_whitespace();
            if self.consume_byte(b'}') {
                break;
            }
            self.expect_byte(b',')?;
        }
        Ok(JsonValue::Object(values))
    }

    fn parse_array(&mut self) -> Result<JsonValue, String> {
        self.expect_byte(b'[')?;
        let mut values = Vec::new();
        self.skip_whitespace();
        if self.consume_byte(b']') {
            return Ok(JsonValue::Array(values));
        }
        loop {
            values.push(self.parse_value()?);
            self.skip_whitespace();
            if self.consume_byte(b']') {
                break;
            }
            self.expect_byte(b',')?;
        }
        Ok(JsonValue::Array(values))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect_byte(b'"')?;
        let mut output = String::new();
        while let Some(byte) = self.next_byte() {
            match byte {
                b'"' => return Ok(output),
                b'\\' => output.push(self.parse_escape()?),
                0x00..=0x1f => return Err("manifest string contains a control byte".to_owned()),
                _ => {
                    let start = self.index - 1;
                    let character = self.input[start..]
                        .chars()
                        .next()
                        .ok_or_else(|| "manifest string is truncated".to_owned())?;
                    self.index = start + character.len_utf8();
                    output.push(character);
                }
            }
        }
        Err("manifest string is unterminated".to_owned())
    }

    fn parse_escape(&mut self) -> Result<char, String> {
        match self.next_byte() {
            Some(b'"') => Ok('"'),
            Some(b'\\') => Ok('\\'),
            Some(b'/') => Ok('/'),
            Some(b'b') => Ok('\u{0008}'),
            Some(b'f') => Ok('\u{000c}'),
            Some(b'n') => Ok('\n'),
            Some(b'r') => Ok('\r'),
            Some(b't') => Ok('\t'),
            Some(b'u') => self.parse_unicode_escape(),
            _ => Err("manifest string has an invalid escape".to_owned()),
        }
    }

    fn parse_unicode_escape(&mut self) -> Result<char, String> {
        let high = self.parse_hex_quad()?;
        if (0xd800..=0xdbff).contains(&high) {
            let checkpoint = self.index;
            if self.next_byte() != Some(b'\\') || self.next_byte() != Some(b'u') {
                return Err("manifest string has an unpaired surrogate".to_owned());
            }
            let low = self.parse_hex_quad()?;
            if !(0xdc00..=0xdfff).contains(&low) {
                self.index = checkpoint;
                return Err("manifest string has an invalid surrogate pair".to_owned());
            }
            let codepoint = 0x10000 + (((high - 0xd800) << 10) | (low - 0xdc00));
            char::from_u32(codepoint).ok_or_else(|| "manifest unicode escape is invalid".to_owned())
        } else if (0xdc00..=0xdfff).contains(&high) {
            Err("manifest string has an unpaired surrogate".to_owned())
        } else {
            char::from_u32(high).ok_or_else(|| "manifest unicode escape is invalid".to_owned())
        }
    }

    fn parse_hex_quad(&mut self) -> Result<u32, String> {
        let mut value = 0_u32;
        for _ in 0..4 {
            let byte = self
                .next_byte()
                .ok_or_else(|| "manifest unicode escape is truncated".to_owned())?;
            value = value
                .checked_mul(16)
                .and_then(|prefix| byte_to_hex(byte).map(|digit| prefix + digit))
                .ok_or_else(|| "manifest unicode escape is invalid".to_owned())?;
        }
        Ok(value)
    }

    fn parse_number(&mut self) -> Result<u64, String> {
        let start = self.index;
        if self.consume_byte(b'0') {
            if matches!(self.peek_byte(), Some(b'0'..=b'9')) {
                return Err("manifest number has a leading zero".to_owned());
            }
        } else {
            self.consume_digits()?;
        }
        if matches!(self.peek_byte(), Some(b'.' | b'e' | b'E')) {
            return Err("manifest number must be an unsigned integer".to_owned());
        }
        self.input[start..self.index]
            .parse::<u64>()
            .map_err(|_| "manifest number is out of range".to_owned())
    }

    fn consume_digits(&mut self) -> Result<(), String> {
        let start = self.index;
        while matches!(self.peek_byte(), Some(b'0'..=b'9')) {
            self.index += 1;
        }
        if self.index == start {
            return Err("manifest number expected a digit".to_owned());
        }
        Ok(())
    }

    fn consume_literal(&mut self, literal: &str) -> Result<(), String> {
        if self.input[self.index..].starts_with(literal) {
            self.index += literal.len();
            Ok(())
        } else {
            Err("manifest literal is invalid".to_owned())
        }
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek_byte(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.index += 1;
        }
    }

    fn expect_byte(&mut self, expected: u8) -> Result<(), String> {
        if self.consume_byte(expected) {
            Ok(())
        } else {
            Err("manifest is not strict JSON".to_owned())
        }
    }

    fn consume_byte(&mut self, expected: u8) -> bool {
        if self.peek_byte() == Some(expected) {
            self.index += 1;
            true
        } else {
            false
        }
    }

    fn next_byte(&mut self) -> Option<u8> {
        let byte = self.peek_byte()?;
        self.index += 1;
        Some(byte)
    }

    fn peek_byte(&self) -> Option<u8> {
        self.input.as_bytes().get(self.index).copied()
    }
}

fn byte_to_hex(byte: u8) -> Option<u32> {
    match byte {
        b'0'..=b'9' => Some(u32::from(byte - b'0')),
        b'a'..=b'f' => Some(u32::from(byte - b'a') + 10),
        b'A'..=b'F' => Some(u32::from(byte - b'A') + 10),
        _ => None,
    }
}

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

#[cfg(test)]
mod tests;
