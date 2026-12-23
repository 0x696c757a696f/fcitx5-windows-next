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

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TrustAlgorithm {
    Rsa2048Sha256,
    Mldsa65,
    SlhdsaSha2_128s,
    Ed25519,
}

impl TrustAlgorithm {
    fn parse_for_keyring(value: &str, format_version: u64) -> Result<Self, KeyringError> {
        match value {
            "rsa-2048-sha256" => Ok(Self::Rsa2048Sha256),
            "mldsa65" if format_version == 2 => Ok(Self::Mldsa65),
            "slhdsa-sha2-128s" if format_version == 2 => Ok(Self::SlhdsaSha2_128s),
            "ed25519" if format_version == 2 => Ok(Self::Ed25519),
            _ => Err(keyring_error("trusted key algorithm is unsupported")),
        }
    }

    fn parse_for_signature(value: &str) -> Result<Self, SignatureEnvelopeError> {
        match value {
            "mldsa65" => Ok(Self::Mldsa65),
            "slhdsa-sha2-128s" => Ok(Self::SlhdsaSha2_128s),
            "ed25519" => Ok(Self::Ed25519),
            _ => Err(signature_error(
                "signature envelope requires an unsupported algorithm",
            )),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Rsa2048Sha256 => "rsa-2048-sha256",
            Self::Mldsa65 => "mldsa65",
            Self::SlhdsaSha2_128s => "slhdsa-sha2-128s",
            Self::Ed25519 => "ed25519",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrustedKey {
    id: PackageId,
    algorithm: TrustAlgorithm,
    public_key: Vec<u8>,
    revoked: bool,
}

impl TrustedKey {
    pub fn id(&self) -> &PackageId {
        &self.id
    }

    pub fn algorithm(&self) -> &TrustAlgorithm {
        &self.algorithm
    }

    pub fn public_key(&self) -> &[u8] {
        &self.public_key
    }

    pub fn revoked(&self) -> bool {
        self.revoked
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KeyringError {
    code: &'static str,
    message: String,
}

impl KeyringError {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for KeyringError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for KeyringError {}

pub fn parse_trusted_keys(bytes: &str) -> Result<Vec<TrustedKey>, KeyringError> {
    let document = JsonParser::new(bytes)
        .parse()
        .map_err(|_| keyring_error("trusted key file is not strict JSON"))?;
    let object = document
        .as_object()
        .ok_or_else(|| keyring_error("trusted key file schema is invalid"))?;
    if !object_contains(object, "format_version") {
        return Err(keyring_error("trusted key file schema is invalid"));
    }
    let format_version = object_get(object, "format_version")
        .and_then(JsonValue::as_number)
        .ok_or_else(|| keyring_error("trusted key file schema is invalid"))?;

    match format_version {
        1 => require_object_keys_with_code(
            object,
            &["format_version", "keys"],
            &[],
            "invalid_keyring",
        )?,
        2 => {
            require_object_keys_with_code(
                object,
                &["format_version", "policy", "keys"],
                &[],
                "invalid_keyring",
            )?;
            validate_keyring_policy(require_object_for_code(
                object,
                "policy",
                "invalid_keyring",
            )?)?;
        }
        _ => return Err(keyring_error("trusted key format version is unsupported")),
    }

    let keys = object_get(object, "keys")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| keyring_error("trusted key file schema is invalid"))?;
    if keys.len() > 64 {
        return Err(keyring_error("trusted key file schema is invalid"));
    }

    let required_algorithms = if format_version == 2 {
        object_get(object, "policy")
            .and_then(JsonValue::as_object)
            .and_then(|policy| object_get(policy, "official_required_signatures"))
            .and_then(JsonValue::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(JsonValue::as_string)
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut ids = BTreeSet::new();
    let mut result = Vec::new();
    for value in keys {
        let key = value
            .as_object()
            .ok_or_else(|| keyring_error("trusted key file schema is invalid"))?;
        if format_version == 1 {
            require_object_keys_with_code(
                key,
                &["key_id", "algorithm", "status", "public_key_base64"],
                &[],
                "invalid_keyring",
            )?;
        } else {
            require_object_keys_with_code(
                key,
                &[
                    "key_id",
                    "algorithm",
                    "status",
                    "public_key_base64",
                    "scope",
                    "channels",
                ],
                &[],
                "invalid_keyring",
            )?;
            validate_non_empty_bounded_array(key, "scope", 8)?;
            validate_non_empty_bounded_array(key, "channels", 16)?;
        }

        let id = PackageId::parse(&require_string_for_code(
            key,
            "key_id",
            MAX_PACKAGE_ID_BYTES,
            false,
            "invalid_keyring",
        )?)
        .map_err(|_| keyring_error("trusted key record is invalid"))?;
        let algorithm = TrustAlgorithm::parse_for_keyring(
            &require_string_for_code(key, "algorithm", 32, false, "invalid_keyring")?,
            format_version,
        )?;
        let status = require_string_for_code(key, "status", 16, false, "invalid_keyring")?;
        let public_key = decode_base64(&require_string_for_code(
            key,
            "public_key_base64",
            16384,
            false,
            "invalid_keyring",
        )?)
        .map_err(|_| keyring_error("base64 decoding failed"))?;

        if !matches!(status.as_str(), "trusted" | "revoked") || !ids.insert(id.as_str().to_owned())
        {
            return Err(keyring_error("trusted key record is invalid"));
        }
        validate_public_key(&algorithm, &public_key)?;
        result.push(TrustedKey {
            id,
            algorithm,
            public_key,
            revoked: status == "revoked",
        });
    }
    // Envelope verification demands an Ed25519 signature only when the keyring
    // carries an Ed25519 key, so a policy that requires one without a key would
    // silently fall back to a single signature.
    if required_algorithms.iter().any(|value| value == "ed25519")
        && !result
            .iter()
            .any(|key| key.algorithm == TrustAlgorithm::Ed25519 && !key.revoked)
    {
        return Err(keyring_error(
            "trusted key policy requires Ed25519 but no trusted Ed25519 key is present",
        ));
    }

    Ok(result)
}

fn validate_keyring_policy(policy: &[(String, JsonValue)]) -> Result<(), KeyringError> {
    require_object_keys_with_code(
        policy,
        &[
            "official_required_signatures",
            "compatibility_hashes",
            "default_payload_hash",
        ],
        &[],
        "invalid_keyring",
    )?;
    let official = object_get(policy, "official_required_signatures")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| keyring_error("trusted key policy is invalid"))?;
    let compatibility = object_get(policy, "compatibility_hashes")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| keyring_error("trusted key policy is invalid"))?;
    if official.len() > 8
        || compatibility.len() > 8
        || require_string_for_code(policy, "default_payload_hash", 32, false, "invalid_keyring")?
            != "blake3"
    {
        return Err(keyring_error("trusted key policy is invalid"));
    }
    for algorithm in official {
        let Some(value) = algorithm.as_string() else {
            return Err(keyring_error("trusted key policy algorithm is invalid"));
        };
        if !matches!(value, "mldsa65" | "slhdsa-sha2-128s" | "ed25519") {
            return Err(keyring_error(
                "trusted key policy requires unsupported algorithm",
            ));
        }
    }
    Ok(())
}

fn validate_non_empty_bounded_array(
    object: &[(String, JsonValue)],
    key: &str,
    maximum: usize,
) -> Result<(), KeyringError> {
    let array = object_get(object, key)
        .and_then(JsonValue::as_array)
        .ok_or_else(|| keyring_error("trusted key scope/channel policy is invalid"))?;
    if array.is_empty() || array.len() > maximum {
        return Err(keyring_error("trusted key scope/channel policy is invalid"));
    }
    Ok(())
}

fn validate_public_key(algorithm: &TrustAlgorithm, public_key: &[u8]) -> Result<(), KeyringError> {
    match algorithm {
        TrustAlgorithm::Rsa2048Sha256 => {
            if public_key.len() < 8 {
                return Err(keyring_error("RSA public key blob is truncated"));
            }
            let magic =
                u32::from_le_bytes([public_key[0], public_key[1], public_key[2], public_key[3]]);
            let bit_length =
                u32::from_le_bytes([public_key[4], public_key[5], public_key[6], public_key[7]]);
            if magic != RSA_PUBLIC_MAGIC || !(2048..=4096).contains(&bit_length) {
                return Err(keyring_error(
                    "RSA public key strength or representation is invalid",
                ));
            }
            Ok(())
        }
        TrustAlgorithm::Mldsa65 if public_key.len() == MLDSA65_PUBLIC_KEY_BYTES => Ok(()),
        TrustAlgorithm::Mldsa65 => Err(keyring_error("ML-DSA-65 public key length is invalid")),
        TrustAlgorithm::SlhdsaSha2_128s
            if public_key.len() == SLHDSA_SHA2_128S_PUBLIC_KEY_BYTES =>
        {
            Ok(())
        }
        TrustAlgorithm::SlhdsaSha2_128s => {
            Err(keyring_error("SLH-DSA public key length is invalid"))
        }
        TrustAlgorithm::Ed25519
            if public_key.len() == ED25519_PUBLIC_KEY_BYTES
                && ed25519_compact::PublicKey::from_slice(public_key).is_ok() =>
        {
            Ok(())
        }
        TrustAlgorithm::Ed25519 => Err(keyring_error("Ed25519 public key is invalid")),
    }
}

fn keyring_error(message: impl Into<String>) -> KeyringError {
    KeyringError {
        code: "invalid_keyring",
        message: message.into(),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SignedObject {
    RepositoryIndex,
    PackageManifest,
    ReleaseManifest,
}

impl SignedObject {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "repository-index" => Some(Self::RepositoryIndex),
            "package-manifest" => Some(Self::PackageManifest),
            "release-manifest" => Some(Self::ReleaseManifest),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::RepositoryIndex => "repository-index",
            Self::PackageManifest => "package-manifest",
            Self::ReleaseManifest => "release-manifest",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SignatureEnvelopeEntry {
    key_id: PackageId,
    algorithm: TrustAlgorithm,
    signature: Vec<u8>,
}

impl SignatureEnvelopeEntry {
    pub fn key_id(&self) -> &PackageId {
        &self.key_id
    }

    pub fn algorithm(&self) -> &TrustAlgorithm {
        &self.algorithm
    }

    pub fn signature(&self) -> &[u8] {
        &self.signature
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SignatureEnvelope {
    format_version: u64,
    signed_object: SignedObject,
    canonicalization: String,
    signatures: Vec<SignatureEnvelopeEntry>,
}

impl SignatureEnvelope {
    pub fn format_version(&self) -> u64 {
        self.format_version
    }

    pub fn signed_object(&self) -> &SignedObject {
        &self.signed_object
    }

    pub fn canonicalization(&self) -> &str {
        &self.canonicalization
    }

    pub fn signatures(&self) -> &[SignatureEnvelopeEntry] {
        &self.signatures
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SignatureEnvelopeError {
    code: &'static str,
    message: String,
}

impl SignatureEnvelopeError {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for SignatureEnvelopeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for SignatureEnvelopeError {}

pub fn parse_signature_envelope(
    bytes: &str,
    expected_object: SignedObject,
) -> Result<SignatureEnvelope, SignatureEnvelopeError> {
    if bytes.is_empty() || bytes.len() > MAX_MANIFEST_BYTES {
        return Err(signature_error("signature envelope identity is invalid"));
    }
    let document = JsonParser::new(bytes)
        .parse()
        .map_err(|_| signature_error("signature envelope is not strict JSON"))?;
    let object = document
        .as_object()
        .ok_or_else(|| signature_error("signature envelope entry must be a JSON object"))?;
    require_object_keys_with_code(
        object,
        &[
            "format_version",
            "signed_object",
            "canonicalization",
            "signatures",
        ],
        &[],
        "invalid_signature",
    )
    .map_err(|error| signature_error(error.message))?;

    let format_version = object_get(object, "format_version")
        .and_then(JsonValue::as_number)
        .ok_or_else(|| signature_error("signature envelope format version is unsupported"))?;
    if format_version != 2 {
        return Err(signature_error(
            "signature envelope format version is unsupported",
        ));
    }

    let signed_object_name =
        require_signature_string(object, "signed_object", 64).map_err(signature_error)?;
    let signed_object = SignedObject::parse(&signed_object_name)
        .ok_or_else(|| signature_error("signature envelope object binding is invalid"))?;
    let canonicalization =
        require_signature_string(object, "canonicalization", 64).map_err(signature_error)?;
    if signed_object != expected_object || canonicalization != SIGNATURE_ENVELOPE_CANONICALIZATION {
        return Err(signature_error(
            "signature envelope object binding is invalid",
        ));
    }

    let signatures = object_get(object, "signatures")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| signature_error("signature envelope signatures array is invalid"))?;
    if signatures.is_empty() || signatures.len() > 16 {
        return Err(signature_error(
            "signature envelope signatures array is invalid",
        ));
    }

    let mut key_ids = BTreeSet::new();
    let mut has_required_mldsa65 = false;
    let mut parsed = Vec::new();
    for value in signatures {
        let entry = value
            .as_object()
            .ok_or_else(|| signature_error("signature envelope entry must be a JSON object"))?;
        require_object_keys_with_code(
            entry,
            &["key_id", "algorithm", "signature_base64"],
            &[],
            "invalid_signature",
        )
        .map_err(|error| signature_error(error.message))?;
        let key_id = PackageId::parse(
            &require_signature_string(entry, "key_id", MAX_PACKAGE_ID_BYTES)
                .map_err(signature_error)?,
        )
        .map_err(|_| signature_error("signature envelope key id is invalid or duplicated"))?;
        if !key_ids.insert(key_id.as_str().to_owned()) {
            return Err(signature_error(
                "signature envelope key id is invalid or duplicated",
            ));
        }
        let algorithm = TrustAlgorithm::parse_for_signature(
            &require_signature_string(entry, "algorithm", 32).map_err(signature_error)?,
        )?;
        if algorithm == TrustAlgorithm::Mldsa65 {
            has_required_mldsa65 = true;
        }
        let signature = decode_base64(
            &require_signature_string(entry, "signature_base64", 16384).map_err(signature_error)?,
        )
        .map_err(|_| signature_error("base64 decoding failed"))?;
        parsed.push(SignatureEnvelopeEntry {
            key_id,
            algorithm,
            signature,
        });
    }
    if !has_required_mldsa65 {
        return Err(signature_error(
            "signature envelope is missing required ML-DSA-65 signature",
        ));
    }

    Ok(SignatureEnvelope {
        format_version,
        signed_object,
        canonicalization,
        signatures: parsed,
    })
}

pub fn format_signature_envelope_v2(
    signed_object: SignedObject,
    entries: &[(&str, TrustAlgorithm, &[u8])],
) -> Result<String, SignatureEnvelopeError> {
    let mut mldsa65 = 0;
    let mut ed25519 = 0;
    let mut formatted = Vec::with_capacity(entries.len());
    for (key_id, algorithm, signature) in entries {
        let key_id = PackageId::parse(key_id)
            .map_err(|_| signature_error("signature envelope key id is invalid"))?;
        let complete = match algorithm {
            TrustAlgorithm::Mldsa65 => {
                mldsa65 += 1;
                signature.len() == MLDSA65_SIGNATURE_BYTES
            }
            TrustAlgorithm::Ed25519 => {
                ed25519 += 1;
                signature.len() == ED25519_SIGNATURE_BYTES
            }
            _ => false,
        };
        if !complete {
            return Err(signature_error(
                "signature envelope entry is not a complete ML-DSA-65 or Ed25519 signature",
            ));
        }
        formatted.push(format!(
            "{{\"key_id\":\"{}\",\"algorithm\":\"{}\",\"signature_base64\":\"{}\"}}",
            key_id.as_str(),
            algorithm.as_str(),
            encode_base64(signature),
        ));
    }
    if mldsa65 != 1 || ed25519 > 1 {
        return Err(signature_error(
            "signature envelope requires one ML-DSA-65 signature and at most one Ed25519 signature",
        ));
    }
    let envelope = format!(
        "{{\"format_version\":2,\"signed_object\":\"{}\",\"canonicalization\":\"{}\",\"signatures\":[{}]}}\n",
        signed_object.as_str(),
        SIGNATURE_ENVELOPE_CANONICALIZATION,
        formatted.join(","),
    );
    parse_signature_envelope(&envelope, signed_object)?;
    Ok(envelope)
}

fn require_signature_string(
    object: &[(String, JsonValue)],
    key: &str,
    maximum: usize,
) -> Result<String, String> {
    let value = object_get(object, key)
        .and_then(JsonValue::as_string)
        .ok_or_else(|| format!("{key} must be a string"))?;
    if value.is_empty() || value.len() > maximum || value.contains('\0') {
        return Err(format!("{key} has an invalid length"));
    }
    Ok(value.to_owned())
}

fn signature_error(message: impl Into<String>) -> SignatureEnvelopeError {
    SignatureEnvelopeError {
        code: "invalid_signature",
        message: message.into(),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SignatureVerificationError {
    code: &'static str,
    message: String,
}

impl SignatureVerificationError {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for SignatureVerificationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for SignatureVerificationError {}

#[cfg(windows)]
pub fn verify_mldsa65_signature(
    object_bytes: &[u8],
    signature: &[u8],
    key: &TrustedKey,
) -> Result<(), SignatureVerificationError> {
    if key.revoked() {
        return Err(signature_verification_error(
            "revoked_key",
            "ML-DSA key is revoked",
        ));
    }
    if key.algorithm() != &TrustAlgorithm::Mldsa65
        || key.public_key().len() != MLDSA65_PUBLIC_KEY_BYTES
        || signature.len() != MLDSA65_SIGNATURE_BYTES
        || object_bytes.is_empty()
    {
        return Err(signature_verification_error(
            "invalid_signature",
            "ML-DSA signature identity is incomplete",
        ));
    }
    if !mldsa_verify_adapter::verify(signature, object_bytes, key.public_key()) {
        return Err(signature_verification_error(
            "invalid_signature",
            "ML-DSA-65 signature verification failed",
        ));
    }
    Ok(())
}

pub fn verify_ed25519_signature(
    object_bytes: &[u8],
    signature: &[u8],
    key: &TrustedKey,
) -> Result<(), SignatureVerificationError> {
    if key.revoked() {
        return Err(signature_verification_error(
            "revoked_key",
            "Ed25519 key is revoked",
        ));
    }
    if key.algorithm() != &TrustAlgorithm::Ed25519 || object_bytes.is_empty() {
        return Err(signature_verification_error(
            "invalid_signature",
            "Ed25519 signature identity is incomplete",
        ));
    }
    let verified = ed25519_compact::PublicKey::from_slice(key.public_key())
        .and_then(|public_key| {
            let signature = ed25519_compact::Signature::from_slice(signature)?;
            public_key.verify(object_bytes, &signature)
        })
        .is_ok();
    if !verified {
        return Err(signature_verification_error(
            "invalid_signature",
            "Ed25519 signature verification failed",
        ));
    }
    Ok(())
}

// A keyring that carries any Ed25519 key, trusted or revoked, makes the
// Ed25519 signature mandatory next to ML-DSA-65; revoking the only key then
// fails closed instead of dropping back to a single signature.
#[cfg(windows)]
fn verify_required_ed25519(
    object_bytes: &[u8],
    envelope: &SignatureEnvelope,
    trusted_keys: &[TrustedKey],
) -> Result<(), SignatureVerificationError> {
    if !trusted_keys
        .iter()
        .any(|key| key.algorithm() == &TrustAlgorithm::Ed25519)
    {
        return Ok(());
    }
    for entry in envelope.signatures() {
        if entry.algorithm() != &TrustAlgorithm::Ed25519 {
            continue;
        }
        let trusted_key = trusted_keys
            .iter()
            .find(|candidate| {
                candidate.id() == entry.key_id()
                    && candidate.algorithm() == &TrustAlgorithm::Ed25519
            })
            .ok_or_else(|| {
                signature_verification_error(
                    "untrusted_key",
                    "Ed25519 signature key is not trusted",
                )
            })?;
        return verify_ed25519_signature(object_bytes, entry.signature(), trusted_key);
    }
    Err(signature_verification_error(
        "invalid_signature",
        "signature envelope has no required Ed25519 signature",
    ))
}

#[cfg(windows)]
pub fn verify_manifest_signature(
    object_bytes: &[u8],
    signature: &[u8],
    key: &TrustedKey,
) -> Result<(), SignatureVerificationError> {
    if key.revoked() {
        return Err(signature_verification_error(
            "revoked_key",
            "manifest key is revoked",
        ));
    }
    if key.algorithm() != &TrustAlgorithm::Rsa2048Sha256
        || key.public_key().is_empty()
        || signature.is_empty()
    {
        return Err(signature_verification_error(
            "invalid_signature",
            "signature identity is incomplete",
        ));
    }
    if !rsa_verify_adapter::verify(signature, object_bytes, key.public_key()) {
        return Err(signature_verification_error(
            "invalid_signature",
            "manifest signature verification failed",
        ));
    }
    Ok(())
}

#[cfg(windows)]
pub fn verify_signature_envelope(
    object_bytes: &[u8],
    envelope: &SignatureEnvelope,
    trusted_keys: &[TrustedKey],
    expected_object: SignedObject,
    expected_key_id: &PackageId,
) -> Result<(), SignatureVerificationError> {
    if envelope.format_version() != 2
        || envelope.signed_object() != &expected_object
        || envelope.canonicalization() != SIGNATURE_ENVELOPE_CANONICALIZATION
    {
        return Err(signature_verification_error(
            "invalid_signature",
            "signature envelope binding is invalid",
        ));
    }
    for entry in envelope.signatures() {
        if entry.algorithm() != &TrustAlgorithm::Mldsa65 {
            continue;
        }
        if entry.key_id() != expected_key_id {
            return Err(signature_verification_error(
                "untrusted_key",
                "ML-DSA signature key id does not match signed metadata",
            ));
        }
        let trusted_key = trusted_keys
            .iter()
            .find(|candidate| candidate.id() == entry.key_id())
            .ok_or_else(|| {
                signature_verification_error("untrusted_key", "ML-DSA signature key is not trusted")
            })?;
        verify_mldsa65_signature(object_bytes, entry.signature(), trusted_key)?;
        return verify_required_ed25519(object_bytes, envelope, trusted_keys);
    }
    Err(signature_verification_error(
        "invalid_signature",
        "signature envelope has no required ML-DSA signature",
    ))
}

fn signature_verification_error(
    code: &'static str,
    message: impl Into<String>,
) -> SignatureVerificationError {
    SignatureVerificationError {
        code,
        message: message.into(),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepositoryError {
    code: &'static str,
    message: String,
}

impl RepositoryError {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for RepositoryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for RepositoryError {}

fn repository_error(message: impl Into<String>) -> RepositoryError {
    RepositoryError {
        code: "invalid_repository",
        message: message.into(),
    }
}

fn repository_verify_error(code: &'static str, message: impl Into<String>) -> RepositoryError {
    RepositoryError {
        code,
        message: message.into(),
    }
}

fn is_https_repository_url(value: &str) -> bool {
    value.starts_with("https://")
        && value.len() <= 2048
        && !value.contains('@')
        && !value.contains('#')
        && !value.contains('\\')
        && value.bytes().all(|byte| (0x21..=0x7e).contains(&byte))
}

fn parse_repository_package_type(value: &str) -> Result<PackageType, RepositoryError> {
    match value {
        "core" => Ok(PackageType::Core),
        "addon" => Ok(PackageType::Addon),
        "inputmethod-data" => Ok(PackageType::InputMethodData),
        "theme" => Ok(PackageType::Theme),
        "translation" => Ok(PackageType::Translation),
        _ => Err(repository_error("repository package type is unsupported")),
    }
}

fn repository_require_object_keys(
    object: &[(String, JsonValue)],
    required: &[&str],
) -> Result<(), RepositoryError> {
    for key in required {
        if !object_contains(object, key) {
            return Err(repository_error(format!("missing required key: {key}")));
        }
    }
    for (key, _) in object {
        if !required.iter().any(|allowed| *allowed == key) {
            return Err(repository_error(format!("unknown key: {key}")));
        }
    }
    Ok(())
}

fn repository_require_string(
    object: &[(String, JsonValue)],
    key: &str,
    maximum: usize,
    allow_empty: bool,
) -> Result<String, RepositoryError> {
    let value = object_get(object, key)
        .and_then(JsonValue::as_string)
        .ok_or_else(|| repository_error(format!("{key} must be a string")))?;
    if (!allow_empty && value.is_empty()) || value.len() > maximum || value.contains('\0') {
        return Err(repository_error(format!("{key} has an invalid length")));
    }
    Ok(value.to_owned())
}

fn repository_require_unsigned(
    object: &[(String, JsonValue)],
    key: &str,
) -> Result<u64, RepositoryError> {
    object_get(object, key)
        .and_then(JsonValue::as_number)
        .ok_or_else(|| repository_error(format!("{key} must be an unsigned integer")))
}

fn repository_require_array<'a>(
    object: &'a [(String, JsonValue)],
    key: &str,
) -> Result<&'a [JsonValue], RepositoryError> {
    object_get(object, key)
        .and_then(JsonValue::as_array)
        .ok_or_else(|| repository_error(format!("{key} must be an array")))
}

fn parse_repository_dependencies(
    values: &[JsonValue],
) -> Result<Vec<RepositoryDependency>, RepositoryError> {
    if values.len() > MAX_DEPENDENCY_COUNT {
        return Err(repository_error("repository dependency list is invalid"));
    }
    let mut ids = BTreeSet::new();
    let mut result = Vec::new();
    for value in values {
        let object = value
            .as_object()
            .ok_or_else(|| repository_error("expected a JSON object"))?;
        repository_require_object_keys(object, &["id", "version"])?;
        let id = repository_require_string(object, "id", MAX_PACKAGE_ID_BYTES, false)?;
        let version = repository_require_string(object, "version", MAX_VERSION_BYTES, false)?;
        if !is_ascii_token(&id, "-_.")
            || !is_ascii_token(&version, ".+-_")
            || !ids.insert(id.clone())
        {
            return Err(repository_error(
                "repository dependency is invalid or duplicated",
            ));
        }
        result.push(RepositoryDependency { id, version });
    }
    Ok(result)
}

fn repository_targets_sha256(packages: &[RepositoryEntry]) -> HexDigest32 {
    let mut targets: Vec<_> = packages.iter().collect();
    targets.sort_by(|left, right| {
        left.id
            .cmp(&right.id)
            .then(left.architecture.cmp(&right.architecture))
    });
    let mut canonical = String::new();
    for entry in targets {
        canonical.push_str(&entry.id);
        canonical.push('\t');
        canonical.push_str(&entry.version);
        canonical.push('\t');
        canonical.push_str(&entry.release_sequence.to_string());
        canonical.push('\t');
        canonical.push_str(&entry.architecture);
        canonical.push('\t');
        canonical.push_str(entry.sha256.as_str());
        canonical.push('\n');
    }
    sha256_digest(canonical.as_bytes())
}

fn repository_now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn parse_repository_time(value: &str) -> Option<u64> {
    let bytes = value.as_bytes();
    if bytes.len() != 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || bytes[19] != b'Z'
        || !bytes.iter().enumerate().all(|(index, byte)| {
            matches!(index, 4 | 7 | 10 | 13 | 16 | 19) || byte.is_ascii_digit()
        })
    {
        return None;
    }
    let number = |start: usize, end: usize| value[start..end].parse::<u32>().ok();
    let year = number(0, 4)?;
    let month = number(5, 7)?;
    let day = number(8, 10)?;
    let hour = number(11, 13)?;
    let minute = number(14, 16)?;
    let second = number(17, 19)?;
    let leap_year = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let maximum_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap_year => 29,
        2 => 28,
        _ => 0,
    };
    if year < 1970
        || !(1..=12).contains(&month)
        || !(1..=maximum_day).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let (year, month) = if month <= 2 {
        (i64::from(year) - 1, i64::from(month + 12))
    } else {
        (i64::from(year), i64::from(month))
    };
    let era = year / 400;
    let year_of_era = year % 400;
    let day_of_year = (153 * (month - 3) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146097 + day_of_era - 719468;
    u64::try_from(days).ok().map(|days| {
        days * 86_400 + u64::from(hour) * 3_600 + u64::from(minute) * 60 + u64::from(second)
    })
}

pub fn parse_repository_index_with_policy(
    bytes: &str,
    policy: &RepositoryVerificationPolicy<'_>,
) -> Result<RepositoryIndex, RepositoryError> {
    if bytes.is_empty() || bytes.len() > MAX_MANIFEST_BYTES {
        return Err(repository_error(
            "repository index exceeds its resource budget",
        ));
    }
    let document = JsonParser::new(bytes)
        .parse()
        .map_err(|_| repository_error("repository index is not strict JSON"))?;
    let object = document
        .as_object()
        .ok_or_else(|| repository_error("expected a JSON object"))?;
    repository_require_object_keys(
        object,
        &[
            "format_version",
            "repository_id",
            "channel",
            "mirror_id",
            "sequence",
            "generated_at",
            "expires_at",
            "key_id",
            "targets",
            "packages",
        ],
    )?;
    let format_version = repository_require_unsigned(object, "format_version")?;
    if format_version != 1 {
        return Err(repository_error(
            "repository format_version must be exactly 1",
        ));
    }
    let repository_id =
        repository_require_string(object, "repository_id", MAX_PACKAGE_ID_BYTES, false)?;
    let channel = repository_require_string(object, "channel", 16, false)?;
    let mirror_id = repository_require_string(object, "mirror_id", MAX_PACKAGE_ID_BYTES, false)?;
    let sequence = repository_require_unsigned(object, "sequence")?;
    let generated_at = repository_require_string(object, "generated_at", 20, false)?;
    let expires_at = repository_require_string(object, "expires_at", 20, false)?;
    let generated_seconds = parse_repository_time(&generated_at)
        .ok_or_else(|| repository_error("repository generated_at is invalid"))?;
    let expires_seconds = parse_repository_time(&expires_at)
        .ok_or_else(|| repository_error("repository expires_at is invalid"))?;
    let key_id = repository_require_string(object, "key_id", MAX_PACKAGE_ID_BYTES, false)?;
    if !is_ascii_token(&repository_id, "-_.")
        || !is_ascii_token(&channel, "-_.")
        || !is_ascii_token(&mirror_id, "-_.")
        || !is_ascii_token(&key_id, "-_.")
        || repository_id != policy.expected_repository_id
        || channel != policy.expected_channel
        || mirror_id != policy.expected_mirror_id
        || sequence == 0
        || generated_seconds > policy.now_seconds
        || (!policy.accept_expired_refresh_reference && expires_seconds <= policy.now_seconds)
        || expires_seconds <= generated_seconds
        || expires_seconds - generated_seconds > 14 * 24 * 60 * 60
    {
        return Err(repository_error(
            "repository identity, sequence, or freshness is invalid",
        ));
    }
    let targets = object_get(object, "targets")
        .and_then(JsonValue::as_object)
        .ok_or_else(|| repository_error("targets must be an object"))?;
    repository_require_object_keys(targets, &["count", "sha256"])?;
    let target_count = repository_require_unsigned(targets, "count")?;
    let targets_sha256 =
        HexDigest32::parse(&repository_require_string(targets, "sha256", 64, false)?)
            .map_err(|_| repository_error("repository targets digest is invalid"))?;

    let packages = repository_require_array(object, "packages")?;
    if packages.len() > MAX_FILE_COUNT {
        return Err(repository_error("package catalog is invalid"));
    }
    let mut identities = BTreeSet::new();
    let mut parsed = Vec::new();
    for value in packages {
        let item = value
            .as_object()
            .ok_or_else(|| repository_error("expected a JSON object"))?;
        repository_require_object_keys(
            item,
            &[
                "id",
                "title",
                "summary",
                "version",
                "release_sequence",
                "type",
                "architecture",
                "download_url",
                "sha256",
                "dependencies",
            ],
        )?;
        let id = repository_require_string(item, "id", MAX_PACKAGE_ID_BYTES, false)?;
        let title = repository_require_string(item, "title", 128, false)?;
        let summary = repository_require_string(item, "summary", 512, true)?;
        let version = repository_require_string(item, "version", MAX_VERSION_BYTES, false)?;
        let release_sequence = repository_require_unsigned(item, "release_sequence")?;
        let package_type =
            parse_repository_package_type(&repository_require_string(item, "type", 32, false)?)?;
        let architecture = repository_require_string(item, "architecture", 8, false)?;
        let download_url = repository_require_string(item, "download_url", 2048, false)?;
        let sha256 = HexDigest32::parse(&repository_require_string(item, "sha256", 64, false)?)
            .map_err(|_| repository_error("repository sha256 digest is invalid"))?;
        let dependencies =
            parse_repository_dependencies(repository_require_array(item, "dependencies")?)?;
        if !is_ascii_token(&id, "-_.")
            || !is_ascii_token(&version, ".+-_")
            || !matches!(architecture.as_str(), "any" | "x86" | "x64")
            || !is_https_repository_url(&download_url)
            || release_sequence == 0
            || !identities.insert((id.clone(), architecture.clone()))
        {
            return Err(repository_error(
                "repository package record is invalid or duplicated",
            ));
        }
        parsed.push(RepositoryEntry {
            id,
            title,
            summary,
            version,
            release_sequence,
            package_type,
            architecture,
            download_url,
            sha256,
            dependencies,
        });
    }
    parsed.sort_by(|left, right| {
        left.id
            .cmp(&right.id)
            .then(left.architecture.cmp(&right.architecture))
    });
    if target_count != u64::try_from(parsed.len()).unwrap_or(u64::MAX)
        || repository_targets_sha256(&parsed) != targets_sha256
    {
        return Err(repository_error(
            "repository targets are incomplete or do not match package metadata",
        ));
    }
    if let Some(accepted_sequence) = policy.accepted_sequence {
        if (policy.require_new_sequence && sequence <= accepted_sequence)
            || (!policy.require_new_sequence && sequence != accepted_sequence)
        {
            return Err(repository_error(
                "repository sequence is stale, frozen, or inconsistent",
            ));
        }
    }
    if let Some(accepted_targets_sha256) = policy.accepted_targets_sha256 {
        if targets_sha256.as_str() != accepted_targets_sha256 {
            return Err(repository_error(
                "repository targets do not match the accepted repository state",
            ));
        }
    }
    Ok(RepositoryIndex {
        format_version,
        repository_id,
        channel,
        mirror_id,
        sequence,
        generated_at,
        expires_at,
        key_id,
        targets_sha256,
        packages: parsed,
    })
}

pub fn parse_repository_index(
    bytes: &str,
    expected_channel: &str,
) -> Result<RepositoryIndex, RepositoryError> {
    let policy = RepositoryVerificationPolicy::new(
        "fcitx5-windows-next",
        expected_channel,
        "official",
        repository_now_seconds(),
    );
    parse_repository_index_with_policy(bytes, &policy)
}

pub fn verify_repository_index(
    index_bytes: &[u8],
    signature: &[u8],
    trusted_keys: &[TrustedKey],
    expected_channel: &str,
) -> Result<RepositoryIndex, RepositoryError> {
    let policy = RepositoryVerificationPolicy::new(
        "fcitx5-windows-next",
        expected_channel,
        "official",
        repository_now_seconds(),
    );
    verify_repository_index_with_policy(index_bytes, signature, trusted_keys, &policy)
}

pub fn verify_repository_index_with_policy(
    index_bytes: &[u8],
    signature: &[u8],
    trusted_keys: &[TrustedKey],
    policy: &RepositoryVerificationPolicy<'_>,
) -> Result<RepositoryIndex, RepositoryError> {
    let index_text = std::str::from_utf8(index_bytes)
        .map_err(|_| repository_error("repository index is not strict JSON"))?;
    let result = parse_repository_index_with_policy(index_text, policy)?;
    let trusted_key = trusted_keys
        .iter()
        .find(|candidate| candidate.id().as_str() == result.key_id())
        .ok_or_else(|| repository_verify_error("untrusted_key", "repository key is not trusted"))?;
    verify_manifest_signature(index_bytes, signature, trusted_key)
        .map_err(|error| repository_verify_error(error.code(), error.to_string()))?;
    Ok(result)
}

pub fn verify_repository_index_envelope(
    index_bytes: &[u8],
    envelope: &SignatureEnvelope,
    trusted_keys: &[TrustedKey],
    expected_channel: &str,
) -> Result<RepositoryIndex, RepositoryError> {
    let policy = RepositoryVerificationPolicy::new(
        "fcitx5-windows-next",
        expected_channel,
        "official",
        repository_now_seconds(),
    );
    verify_repository_index_envelope_with_policy(index_bytes, envelope, trusted_keys, &policy)
}

pub fn verify_repository_index_envelope_with_policy(
    index_bytes: &[u8],
    envelope: &SignatureEnvelope,
    trusted_keys: &[TrustedKey],
    policy: &RepositoryVerificationPolicy<'_>,
) -> Result<RepositoryIndex, RepositoryError> {
    let index_text = std::str::from_utf8(index_bytes)
        .map_err(|_| repository_error("repository index is not strict JSON"))?;
    let result = parse_repository_index_with_policy(index_text, policy)?;
    let key_id = PackageId::parse(result.key_id()).map_err(|_| {
        repository_verify_error("invalid_signature", "signature envelope binding is invalid")
    })?;
    verify_signature_envelope(
        index_bytes,
        envelope,
        trusted_keys,
        SignedObject::RepositoryIndex,
        &key_id,
    )
    .map_err(|error| repository_verify_error(error.code(), error.to_string()))?;
    Ok(result)
}

pub fn find_repository_package<'a>(
    index: &'a RepositoryIndex,
    package_id: &str,
    architecture: &str,
) -> Option<&'a RepositoryEntry> {
    index.packages.iter().find(|entry| {
        entry.id == package_id
            && (entry.architecture == "any" || entry.architecture == architecture)
    })
}

#[must_use]
pub fn repository_sequence_is_acceptable(
    sequence: u64,
    accepted_sequence: u64,
    require_new: bool,
) -> bool {
    sequence != 0
        && if require_new {
            sequence > accepted_sequence
        } else {
            sequence >= accepted_sequence
        }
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayloadEntry {
    path: SafeRelativePackagePath,
    size: u64,
}

impl PayloadEntry {
    pub fn new(path: SafeRelativePackagePath, size: u64) -> Self {
        Self { path, size }
    }

    pub fn path(&self) -> &SafeRelativePackagePath {
        &self.path
    }

    pub fn size(&self) -> u64 {
        self.size
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayloadError {
    code: &'static str,
    message: String,
}

impl PayloadError {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for PayloadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for PayloadError {}

pub fn verify_payload_inventory(
    manifest: &Manifest,
    observed: &[PayloadEntry],
) -> Result<(), PayloadError> {
    let mut declared = Vec::<(&str, u64, bool)>::new();
    for file in manifest.files() {
        declared.push((file.path().as_str(), file.size(), false));
    }
    let mut observed_exact = BTreeSet::new();
    let mut observed_windows = BTreeSet::new();
    for entry in observed {
        if !observed_exact.insert(entry.path().as_str().to_owned())
            || !observed_windows.insert(entry.path().as_str().to_lowercase())
        {
            return Err(payload_error(
                "payload contains duplicate or colliding files",
            ));
        }
        let Some((_, declared_size, seen)) = declared
            .iter_mut()
            .find(|(path, _, _)| *path == entry.path().as_str())
        else {
            return Err(payload_error("payload contains an undeclared file"));
        };
        if *declared_size != entry.size() {
            return Err(payload_error("payload file does not match manifest"));
        }
        *seen = true;
    }
    if declared.iter().any(|(_, _, seen)| !*seen) {
        return Err(payload_error("payload file does not match manifest"));
    }
    Ok(())
}

fn payload_error(message: impl Into<String>) -> PayloadError {
    PayloadError {
        code: "payload_mismatch",
        message: message.into(),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StagingError {
    code: &'static str,
    message: String,
}

impl StagingError {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for StagingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for StagingError {}

#[cfg(windows)]
pub fn verify_payload_root(
    manifest: &Manifest,
    payload_root: impl AsRef<Path>,
) -> Result<(), StagingError> {
    let payload_root = payload_root.as_ref();
    let observed = read_payload_bytes_from_root(manifest, payload_root)?;
    verify_payload_bytes(manifest, &observed).map_err(staging_from_payload_error)?;
    reject_undeclared_payload_files(manifest, payload_root)?;
    Ok(())
}

#[cfg(windows)]
pub fn stage_verified_payload_tree(
    manifest: &Manifest,
    manifest_bytes: &[u8],
    payload_root: impl AsRef<Path>,
    install_root: impl AsRef<Path>,
    transaction_id: &str,
    signature_file_name: &str,
    signature: &[u8],
) -> Result<PathBuf, StagingError> {
    PackageId::parse(transaction_id)
        .map_err(|_| staging_error("unsafe_path", "transaction id or install root is unsafe"))?;
    let payload_root = payload_root.as_ref();
    let install_root = install_root.as_ref();
    if path_contains_reparse_component(install_root).map_err(staging_io_error)? {
        return Err(staging_error(
            "unsafe_path",
            "transaction id or install root is unsafe",
        ));
    }
    verify_payload_root(manifest, payload_root)?;

    let staging_root = install_root.join("staging");
    fs::create_dir_all(&staging_root).map_err(staging_io_error)?;
    let staged = staging_root.join(transaction_id);
    if staged.exists() {
        return Err(staging_error(
            "transaction_exists",
            "staging transaction already exists",
        ));
    }

    let result = (|| {
        fs::create_dir_all(staged.join("payload")).map_err(staging_io_error)?;
        for file in manifest.files() {
            let source = join_package_path(payload_root, file.path());
            let destination = join_package_path(&staged.join("payload"), file.path());
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent).map_err(staging_io_error)?;
            }
            fs::copy(source, destination).map_err(staging_io_error)?;
        }
        fs::write(staged.join("manifest.json"), manifest_bytes).map_err(staging_io_error)?;
        fs::write(staged.join(signature_file_name), signature).map_err(staging_io_error)?;
        verify_payload_root(manifest, staged.join("payload"))?;
        Ok(staged.clone())
    })();

    if result.is_err() {
        let _ = fs::remove_dir_all(&staged);
    }
    result
}

#[cfg(windows)]
fn read_payload_bytes_from_root(
    manifest: &Manifest,
    payload_root: &Path,
) -> Result<Vec<PayloadBytesEntry>, StagingError> {
    if !payload_root.is_dir()
        || path_contains_reparse_component(payload_root).map_err(staging_io_error)?
    {
        return Err(staging_error(
            "unsafe_payload",
            "payload root is missing or contains a reparse point",
        ));
    }

    let mut observed = Vec::with_capacity(manifest.files().len());
    for file in manifest.files() {
        let path = join_package_path(payload_root, file.path());
        if path_contains_reparse_component(&path).map_err(staging_io_error)? {
            return Err(staging_error(
                "unsafe_payload",
                "payload contains a reparse point",
            ));
        }
        let metadata = fs::metadata(&path).map_err(|_| {
            staging_error("payload_mismatch", "payload file does not match manifest")
        })?;
        if !metadata.is_file() || metadata.len() != file.size() {
            return Err(staging_error(
                "payload_mismatch",
                "payload file does not match manifest",
            ));
        }
        let bytes = fs::read(&path).map_err(staging_io_error)?;
        observed.push(PayloadBytesEntry::new(file.path().clone(), bytes));
    }
    Ok(observed)
}

#[cfg(windows)]
fn reject_undeclared_payload_files(
    manifest: &Manifest,
    payload_root: &Path,
) -> Result<(), StagingError> {
    let expected = manifest
        .files()
        .iter()
        .map(|file| file.path().as_str().to_owned())
        .collect::<BTreeSet<_>>();
    reject_undeclared_payload_files_in(payload_root, payload_root, &expected)
}

#[cfg(windows)]
fn reject_undeclared_payload_files_in(
    payload_root: &Path,
    directory: &Path,
    expected: &BTreeSet<String>,
) -> Result<(), StagingError> {
    for entry in fs::read_dir(directory).map_err(|_| {
        staging_error(
            "unsafe_payload",
            "payload directory cannot be enumerated safely",
        )
    })? {
        let entry = entry.map_err(|_| {
            staging_error(
                "unsafe_payload",
                "payload directory cannot be enumerated safely",
            )
        })?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).map_err(staging_io_error)?;
        if metadata_has_reparse_point(&metadata) {
            return Err(staging_error(
                "unsafe_payload",
                "payload contains a reparse point",
            ));
        }
        if metadata.is_dir() {
            reject_undeclared_payload_files_in(payload_root, &path, expected)?;
        } else if metadata.is_file() {
            let relative = relative_package_path(payload_root, &path).ok_or_else(|| {
                staging_error("payload_mismatch", "payload contains an undeclared file")
            })?;
            if !expected.contains(&relative) {
                return Err(staging_error(
                    "payload_mismatch",
                    "payload contains an undeclared file",
                ));
            }
        }
    }
    Ok(())
}

fn join_package_path(root: &Path, relative: &SafeRelativePackagePath) -> PathBuf {
    let mut path = root.to_path_buf();
    for component in relative.as_str().split('/') {
        path.push(component);
    }
    path
}

#[cfg(windows)]
fn relative_package_path(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let mut components = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(value) => components.push(value.to_str()?),
            _ => return None,
        }
    }
    let joined = components.join("/");
    is_safe_relative_package_path(&joined).then_some(joined)
}

#[cfg(windows)]
fn path_contains_reparse_component(path: &Path) -> io::Result<bool> {
    for ancestor in path.ancestors() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        match fs::symlink_metadata(ancestor) {
            Ok(metadata) if metadata_has_reparse_point(&metadata) => return Ok(true),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(false)
}

#[cfg(windows)]
pub fn validate_program_install_root(path: impl AsRef<Path>) -> Result<(), LifecycleError> {
    let path = path.as_ref();
    if !path.is_absolute()
        || !path.is_dir()
        || path_contains_reparse_component(path).map_err(|error| {
            lifecycle_error(
                "unsafe_path",
                format!("program root inspection failed: {error}"),
            )
        })?
    {
        return Err(lifecycle_error(
            "unsafe_path",
            "program root must be an absolute directory without reparse points",
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn canonical_root(path: &Path) -> Result<PathBuf, LifecycleError> {
    if !path.is_absolute() || !path.is_dir() {
        return Err(lifecycle_error(
            "unsafe_path",
            "program and durable data roots must be absolute directories",
        ));
    }
    if path_contains_reparse_component(path).map_err(|error| {
        lifecycle_error("unsafe_path", format!("root inspection failed: {error}"))
    })? {
        return Err(lifecycle_error(
            "unsafe_path",
            "program and durable data roots cannot contain reparse points",
        ));
    }
    fs::canonicalize(path).map_err(|error| {
        lifecycle_error(
            "unsafe_path",
            format!("root canonicalization failed: {error}"),
        )
    })
}

#[cfg(windows)]
fn roots_overlap(left: &Path, right: &Path) -> bool {
    let left = normalized_root_components(left);
    let right = normalized_root_components(right);
    path_is_prefix(&left, &right) || path_is_prefix(&right, &left)
}

#[cfg(windows)]
fn normalized_root_components(path: &Path) -> Vec<String> {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy().to_lowercase())
        .collect()
}

#[cfg(windows)]
fn path_is_prefix(prefix: &[String], path: &[String]) -> bool {
    prefix.len() <= path.len() && prefix.iter().zip(path).all(|(left, right)| left == right)
}

#[cfg(windows)]
fn metadata_has_reparse_point(metadata: &fs::Metadata) -> bool {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

fn staging_error(code: &'static str, message: impl Into<String>) -> StagingError {
    StagingError {
        code,
        message: message.into(),
    }
}

fn staging_io_error(error: io::Error) -> StagingError {
    staging_error("io_error", error.to_string())
}

fn staging_from_payload_error(error: PayloadError) -> StagingError {
    StagingError {
        code: error.code,
        message: error.message,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayloadDigestEntry {
    path: SafeRelativePackagePath,
    size: u64,
    blake3: Option<HexDigest32>,
    sha256: Option<HexDigest32>,
}

impl PayloadDigestEntry {
    pub fn new(
        path: SafeRelativePackagePath,
        size: u64,
        blake3: Option<HexDigest32>,
        sha256: Option<HexDigest32>,
    ) -> Self {
        Self {
            path,
            size,
            blake3,
            sha256,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayloadBytesEntry {
    path: SafeRelativePackagePath,
    bytes: Vec<u8>,
}

impl PayloadBytesEntry {
    pub fn new(path: SafeRelativePackagePath, bytes: Vec<u8>) -> Self {
        Self { path, bytes }
    }
}

pub fn verify_payload_bytes(
    manifest: &Manifest,
    observed: &[PayloadBytesEntry],
) -> Result<(), PayloadError> {
    let mut digests = Vec::with_capacity(observed.len());
    for entry in observed {
        digests.push(PayloadDigestEntry::new(
            entry.path.clone(),
            u64::try_from(entry.bytes.len())
                .map_err(|_| payload_error("payload file does not match manifest"))?,
            Some(blake3_digest(&entry.bytes)),
            Some(sha256_digest(&entry.bytes)),
        ));
    }
    verify_payload_digests(manifest, &digests)
}

pub fn verify_payload_digests(
    manifest: &Manifest,
    observed: &[PayloadDigestEntry],
) -> Result<(), PayloadError> {
    let inventory: Vec<_> = observed
        .iter()
        .map(|entry| PayloadEntry::new(entry.path.clone(), entry.size))
        .collect();
    verify_payload_inventory(manifest, &inventory)?;

    for file in manifest.files() {
        let observed_file = observed
            .iter()
            .find(|entry| entry.path.as_str() == file.path().as_str())
            .ok_or_else(|| payload_error("payload file does not match manifest"))?;
        if manifest.format_version() == MANIFEST_FORMAT_VERSION_V1 {
            if file.hashes().sha256() != observed_file.sha256.as_ref() {
                return Err(payload_error("payload file does not match manifest"));
            }
        } else if manifest.format_version() == MANIFEST_FORMAT_VERSION_V2 {
            if file.hashes().blake3() != observed_file.blake3.as_ref()
                || (file.hashes().sha256().is_some()
                    && file.hashes().sha256() != observed_file.sha256.as_ref())
            {
                return Err(payload_error("payload file does not match manifest"));
            }
        } else {
            return Err(payload_error(
                "payload verifier does not support manifest version",
            ));
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PackageLifecycleState {
    Installed,
    Enabled,
    Disabled,
    PendingUpdate,
    PendingRemove,
    Broken,
    Quarantined,
}

impl PackageLifecycleState {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "installed" => Some(Self::Installed),
            "enabled" => Some(Self::Enabled),
            "disabled" => Some(Self::Disabled),
            "pending_update" => Some(Self::PendingUpdate),
            "pending_remove" => Some(Self::PendingRemove),
            "broken" => Some(Self::Broken),
            "quarantined" => Some(Self::Quarantined),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::Enabled => "enabled",
            Self::Disabled => "disabled",
            Self::PendingUpdate => "pending_update",
            Self::PendingRemove => "pending_remove",
            Self::Broken => "broken",
            Self::Quarantined => "quarantined",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LockEntry {
    id: PackageId,
    version: String,
    manifest_sha256: HexDigest32,
    state: PackageLifecycleState,
}

impl LockEntry {
    pub fn new(
        id: PackageId,
        version: String,
        manifest_sha256: HexDigest32,
        state: PackageLifecycleState,
    ) -> Self {
        Self {
            id,
            version,
            manifest_sha256,
            state,
        }
    }

    pub fn id(&self) -> &PackageId {
        &self.id
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn manifest_sha256(&self) -> &HexDigest32 {
        &self.manifest_sha256
    }

    pub fn state(&self) -> &PackageLifecycleState {
        &self.state
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LockfileError {
    code: &'static str,
    message: String,
}

impl LockfileError {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for LockfileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for LockfileError {}

pub fn parse_lockfile(bytes: &str) -> Result<Vec<LockEntry>, LockfileError> {
    let document = JsonParser::new(bytes)
        .parse()
        .map_err(|_| lockfile_error("packages.lock is not strict JSON"))?;
    let object = document
        .as_object()
        .ok_or_else(|| lockfile_error("packages.lock schema is invalid"))?;
    require_object_keys_for_lockfile(object, &["format_version", "packages"], &[])?;
    let format_version = object_get(object, "format_version")
        .and_then(JsonValue::as_number)
        .ok_or_else(|| lockfile_error("packages.lock schema is invalid"))?;
    let packages = object_get(object, "packages")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| lockfile_error("packages.lock schema is invalid"))?;
    if format_version != 1 || packages.len() > MAX_FILE_COUNT {
        return Err(lockfile_error("packages.lock schema is invalid"));
    }

    let mut ids = BTreeSet::new();
    let mut result = Vec::new();
    for value in packages {
        let entry = value
            .as_object()
            .ok_or_else(|| lockfile_error("packages.lock entry is invalid"))?;
        require_object_keys_for_lockfile(
            entry,
            &["id", "version", "manifest_sha256", "state"],
            &[],
        )?;
        let id = PackageId::parse(&require_lockfile_string(
            entry,
            "id",
            MAX_PACKAGE_ID_BYTES,
            false,
        )?)
        .map_err(|_| lockfile_error("packages.lock entry is invalid"))?;
        if !ids.insert(id.as_str().to_owned()) {
            return Err(lockfile_error("packages.lock entry is invalid"));
        }
        let version = require_lockfile_string(entry, "version", MAX_VERSION_BYTES, false)?;
        let manifest_sha256 = HexDigest32::parse(&require_lockfile_string(
            entry,
            "manifest_sha256",
            64,
            false,
        )?)
        .map_err(|_| lockfile_error("packages.lock entry is invalid"))?;
        let state =
            PackageLifecycleState::parse(&require_lockfile_string(entry, "state", 32, false)?)
                .ok_or_else(|| lockfile_error("packages.lock entry is invalid"))?;
        if !is_ascii_token(&version, ".+-_") {
            return Err(lockfile_error("packages.lock entry is invalid"));
        }
        result.push(LockEntry {
            id,
            version,
            manifest_sha256,
            state,
        });
    }
    Ok(result)
}

fn require_object_keys_for_lockfile(
    object: &[(String, JsonValue)],
    required: &[&str],
    optional: &[&str],
) -> Result<(), LockfileError> {
    for key in required {
        if !object_contains(object, key) {
            return Err(lockfile_error(format!("missing required key: {key}")));
        }
    }
    for (key, _) in object {
        if !required
            .iter()
            .chain(optional.iter())
            .any(|allowed| *allowed == key)
        {
            return Err(lockfile_error(format!("unknown key: {key}")));
        }
    }
    Ok(())
}

fn require_lockfile_string(
    object: &[(String, JsonValue)],
    key: &str,
    maximum: usize,
    allow_empty: bool,
) -> Result<String, LockfileError> {
    let value = object_get(object, key)
        .and_then(JsonValue::as_string)
        .ok_or_else(|| lockfile_error(format!("{key} must be a string")))?;
    if (!allow_empty && value.is_empty()) || value.len() > maximum || value.contains('\0') {
        return Err(lockfile_error(format!("{key} has an invalid length")));
    }
    Ok(value.to_owned())
}

fn lockfile_error(message: impl Into<String>) -> LockfileError {
    LockfileError {
        code: "invalid_lockfile",
        message: message.into(),
    }
}

#[cfg(windows)]
pub fn read_installed_lockfile(
    install_root: impl AsRef<Path>,
) -> Result<Vec<LockEntry>, LockfileError> {
    let lock_path = install_root.as_ref().join("packages.lock");
    if !lock_path.exists() {
        return Ok(Vec::new());
    }
    let bytes = fs::read_to_string(lock_path)
        .map_err(|_| lockfile_error("packages.lock is not strict JSON"))?;
    parse_lockfile(&bytes)
}

/// Extension prefix of the temporary files [`write_file_replacing`] renames into place.
const TEMPORARY_EXTENSION_PREFIX: &str = "tmp-";

/// Replaces `path` with `bytes` so that a crash leaves either the old or the new content.
///
/// The temporary name is unique per process and call, so a file left by a killed writer never
/// blocks a later write, and the data reaches the disk before the rename publishes it.
#[cfg(windows)]
fn write_file_replacing(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);
    let file_name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "replaced file has no name"))?;
    let mut temporary_name = file_name.to_os_string();
    temporary_name.push(format!(
        ".{TEMPORARY_EXTENSION_PREFIX}{}-{}",
        std::process::id(),
        NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed)
    ));
    let temporary = path.with_file_name(temporary_name);
    let written = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()
    })();
    let published = written.and_then(|()| win32_fs_adapter::replace_file(&temporary, path));
    if published.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    published
}

/// Removes temporary files a killed [`write_file_replacing`] left directly inside `directory`.
#[cfg(windows)]
fn remove_abandoned_temporary_files(directory: &Path) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let abandoned = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.starts_with(TEMPORARY_EXTENSION_PREFIX));
        if abandoned && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(windows)]
pub fn write_installed_lockfile_atomic(
    install_root: impl AsRef<Path>,
    entries: &[LockEntry],
) -> Result<(), StagingError> {
    let install_root = install_root.as_ref();
    fs::create_dir_all(install_root).map_err(staging_io_error)?;
    let lock_path = install_root.join("packages.lock");
    write_file_replacing(&lock_path, lockfile_to_json(entries).as_bytes()).map_err(|error| {
        staging_error(
            "activation_failed",
            format!("unable to atomically publish packages.lock: {error}"),
        )
    })
}

#[cfg(windows)]
pub fn activate_staged_payload_tree(
    staged_root: impl AsRef<Path>,
    install_root: impl AsRef<Path>,
    trusted_keys: &[TrustedKey],
) -> Result<(), StagingError> {
    let staged_root = staged_root.as_ref();
    let install_root = install_root.as_ref();
    if !install_root.exists() {
        fs::create_dir_all(install_root).map_err(staging_io_error)?;
    }
    validate_program_install_root(install_root)
        .map_err(|error| staging_error(error.code(), error.to_string()))?;
    if path_contains_reparse_component(staged_root).map_err(staging_io_error)?
        || path_contains_reparse_component(install_root).map_err(staging_io_error)?
    {
        return Err(staging_error(
            "unsafe_path",
            "activation path contains a reparse point",
        ));
    }
    let manifest_bytes = fs::read(staged_root.join("manifest.json")).map_err(staging_io_error)?;
    if manifest_bytes.len() > MAX_MANIFEST_BYTES {
        return Err(staging_error(
            "invalid_manifest",
            "manifest size is outside the accepted range",
        ));
    }
    let manifest_text = std::str::from_utf8(&manifest_bytes)
        .map_err(|_| staging_error("invalid_manifest", "manifest is not valid UTF-8"))?;
    let manifest = parse_manifest(manifest_text).map_err(staging_from_manifest_error)?;
    let signature_file_name = if manifest.format_version() == 2 {
        "manifest.sig.json"
    } else {
        "manifest.sig"
    };
    if fs::metadata(staged_root.join(signature_file_name))
        .map_err(staging_io_error)?
        .len()
        > MAX_MANIFEST_BYTES as u64
    {
        return Err(staging_error(
            "invalid_signature",
            "manifest signature is outside its resource budget",
        ));
    }
    let signature = fs::read(staged_root.join(signature_file_name)).map_err(staging_io_error)?;
    if manifest.format_version() == 2 {
        let envelope_text = std::str::from_utf8(&signature).map_err(|_| {
            staging_error("invalid_signature", "manifest signature is not valid UTF-8")
        })?;
        let envelope = parse_signature_envelope(envelope_text, SignedObject::PackageManifest)
            .map_err(|error| staging_error(error.code(), error.to_string()))?;
        verify_signature_envelope(
            &manifest_bytes,
            &envelope,
            trusted_keys,
            SignedObject::PackageManifest,
            manifest.key_id(),
        )
        .map_err(|error| staging_error(error.code, error.message))?;
    } else {
        let trusted_key = trusted_keys
            .iter()
            .find(|candidate| candidate.id() == manifest.key_id())
            .ok_or_else(|| staging_error("untrusted_key", "manifest key is not trusted"))?;
        verify_manifest_signature(&manifest_bytes, &signature, trusted_key)
            .map_err(|error| staging_error(error.code, error.message))?;
    }
    verify_payload_root(&manifest, staged_root.join("payload"))?;
    let active_before = read_installed_lockfile(install_root)
        .map_err(|error| staging_error(error.code, error.message))?;
    for dependency in manifest.dependencies() {
        let installed = active_before.iter().any(|entry| {
            entry.id() == dependency.id()
                && entry.version() == dependency.version()
                && !matches!(
                    entry.state(),
                    PackageLifecycleState::Disabled
                        | PackageLifecycleState::PendingRemove
                        | PackageLifecycleState::Broken
                        | PackageLifecycleState::Quarantined
                )
        });
        if !installed {
            return Err(staging_error(
                "resolution_failed",
                "an exact active dependency is unavailable at activation time",
            ));
        }
    }

    let versions = install_root.join("versions").join(manifest.id().as_str());
    fs::create_dir_all(&versions).map_err(staging_io_error)?;
    let destination = versions.join(manifest.version());
    // A version directory can survive an interrupted removal with some files already gone.
    // Reuse it only when it still matches the manifest; otherwise publish it again.
    if destination.exists() && verify_payload_root(&manifest, &destination).is_err() {
        fs::remove_dir_all(&destination).map_err(staging_io_error)?;
    }
    if !destination.exists() {
        win32_fs_adapter::publish_directory(&staged_root.join("payload"), &destination).map_err(
            |_| staging_error("activation_failed", "unable to publish version directory"),
        )?;
    }

    let metadata = install_root.join("manifests").join(manifest.id().as_str());
    fs::create_dir_all(&metadata).map_err(staging_io_error)?;
    fs::write(
        metadata.join(format!("{}.json", manifest.version())),
        &manifest_bytes,
    )
    .map_err(staging_io_error)?;
    let installed_signature_name = signature_file_name
        .strip_prefix("manifest.")
        .ok_or_else(|| staging_error("invalid_signature", "manifest signature name is invalid"))?;
    fs::write(
        metadata.join(format!(
            "{}.{}",
            manifest.version(),
            installed_signature_name
        )),
        &signature,
    )
    .map_err(staging_io_error)?;

    let mut lock = active_before;
    upsert_installed_lock_entry(
        &mut lock,
        manifest.id().clone(),
        manifest.version().to_owned(),
        sha256_digest(&manifest_bytes),
    )
    .map_err(|error| staging_error(error.code, error.message))?;
    write_installed_lockfile_atomic(install_root, &lock)?;
    let _ = fs::remove_dir_all(staged_root);
    Ok(())
}

#[cfg(windows)]
pub fn stage_validated_archive_zip_in_roots(
    archive_path: impl AsRef<Path>,
    roots: &ProgramDataRoots,
    transaction_id: &str,
    trusted_keys: &[TrustedKey],
) -> Result<PathBuf, StagingError> {
    stage_validated_archive_zip(
        archive_path,
        roots.program_root(),
        transaction_id,
        trusted_keys,
    )
}

#[cfg(windows)]
pub fn activate_staged_payload_tree_in_roots(
    staged_root: impl AsRef<Path>,
    roots: &ProgramDataRoots,
    trusted_keys: &[TrustedKey],
) -> Result<(), StagingError> {
    activate_staged_payload_tree(staged_root, roots.program_root(), trusted_keys)
}

#[cfg(windows)]
pub fn set_installed_package_state(
    install_root: impl AsRef<Path>,
    package_id: &str,
    state: PackageLifecycleState,
) -> Result<(), LifecycleError> {
    let install_root = install_root.as_ref();
    validate_program_install_root(install_root)
        .map_err(|error| lifecycle_error(error.code, error.message))?;
    let mut lock = read_installed_lockfile(install_root)
        .map_err(|error| lifecycle_error(error.code, error.message))?;
    let manifests = read_installed_manifests(install_root, &lock)?;
    set_package_state_entries_checked(&mut lock, &manifests, package_id, state)?;
    write_installed_lockfile_atomic(install_root, &lock)
        .map_err(|error| lifecycle_error(error.code, error.message))
}

#[cfg(windows)]
pub fn mark_installed_package_for_removal(
    install_root: impl AsRef<Path>,
    package_id: &str,
) -> Result<(), LifecycleError> {
    let install_root = install_root.as_ref();
    validate_program_install_root(install_root)
        .map_err(|error| lifecycle_error(error.code, error.message))?;
    let mut lock = read_installed_lockfile(install_root)
        .map_err(|error| lifecycle_error(error.code, error.message))?;
    let manifests = read_installed_manifests(install_root, &lock)?;
    mark_package_for_removal_entries(&mut lock, &manifests, package_id)?;
    write_installed_lockfile_atomic(install_root, &lock)
        .map_err(|error| lifecycle_error(error.code, error.message))
}

#[cfg(windows)]
pub fn finalize_installed_package_removal(
    install_root: impl AsRef<Path>,
    package_id: &str,
) -> Result<(), LifecycleError> {
    let install_root = install_root.as_ref();
    validate_program_install_root(install_root)
        .map_err(|error| lifecycle_error(error.code, error.message))?;
    let mut lock = read_installed_lockfile(install_root)
        .map_err(|error| lifecycle_error(error.code, error.message))?;
    finalize_package_removal_entries(&mut lock, package_id)?;
    write_installed_lockfile_atomic(install_root, &lock)
        .map_err(|error| lifecycle_error(error.code, error.message))?;
    let package_id = PackageId::parse(package_id).map_err(|_| {
        lifecycle_error("invalid_state", "package id or lifecycle state is invalid")
    })?;
    fs::remove_dir_all(install_root.join("versions").join(package_id.as_str())).map_err(|_| {
        lifecycle_error(
            "remove_pending",
            "package deactivated but payload cleanup must be retried",
        )
    })?;
    fs::remove_dir_all(install_root.join("manifests").join(package_id.as_str())).map_err(|_| {
        lifecycle_error(
            "remove_pending",
            "package deactivated but metadata cleanup must be retried",
        )
    })?;
    Ok(())
}

/// Removes the version directories and manifests of `package_id` that the lockfile no longer
/// points at. A directory a running process still holds files in is left for the next update.
#[cfg(windows)]
pub fn prune_inactive_package_versions(
    install_root: impl AsRef<Path>,
    package_id: &str,
) -> Result<(), LifecycleError> {
    let install_root = install_root.as_ref();
    validate_program_install_root(install_root)
        .map_err(|error| lifecycle_error(error.code, error.message))?;
    let package_id = PackageId::parse(package_id)
        .map_err(|_| lifecycle_error("invalid_identity", "package id is invalid"))?;
    let lock = read_installed_lockfile(install_root)
        .map_err(|error| lifecycle_error(error.code, error.message))?;
    let Some(active) = lock.iter().find(|entry| entry.id() == &package_id) else {
        return Ok(());
    };
    let active = active.version();
    let versions = install_root.join("versions").join(package_id.as_str());
    if let Ok(entries) = fs::read_dir(&versions) {
        for entry in entries.flatten() {
            let is_directory = entry.file_type().is_ok_and(|kind| kind.is_dir());
            if is_directory && entry.file_name() != active {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
    let keep = [
        format!("{active}.json"),
        format!("{active}.sig"),
        format!("{active}.sig.json"),
    ];
    let manifests = install_root.join("manifests").join(package_id.as_str());
    if let Ok(entries) = fs::read_dir(&manifests) {
        for entry in entries.flatten() {
            let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
            if is_file && !keep.iter().any(|name| entry.file_name() == name.as_str()) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
pub fn finalize_installed_package_removal_in_roots(
    roots: &ProgramDataRoots,
    package_id: &str,
) -> Result<(), LifecycleError> {
    finalize_installed_package_removal(roots.program_root(), package_id)
}

#[cfg(windows)]
fn read_installed_manifests(
    install_root: &Path,
    lock: &[LockEntry],
) -> Result<Vec<Manifest>, LifecycleError> {
    let mut manifests = Vec::new();
    for entry in lock {
        let path = install_root
            .join("manifests")
            .join(entry.id().as_str())
            .join(format!("{}.json", entry.version()));
        let bytes = fs::read_to_string(path)
            .map_err(|_| lifecycle_error("package_not_found", "package manifest is unavailable"))?;
        let manifest = parse_manifest(&bytes)
            .map_err(|_| lifecycle_error("package_not_found", "package manifest is unavailable"))?;
        if manifest.id() != entry.id() || manifest.version() != entry.version() {
            return Err(lifecycle_error(
                "package_not_found",
                "package manifest is unavailable",
            ));
        }
        manifests.push(manifest);
    }
    Ok(manifests)
}

fn lockfile_to_json(entries: &[LockEntry]) -> String {
    let mut output = String::from("{\n  \"format_version\": 1,\n  \"packages\": [");
    for (index, entry) in entries.iter().enumerate() {
        if index != 0 {
            output.push(',');
        }
        output.push_str("\n    {\"id\": \"");
        output.push_str(entry.id().as_str());
        output.push_str("\", \"version\": \"");
        output.push_str(&json_escape(entry.version()));
        output.push_str("\", \"manifest_sha256\": \"");
        output.push_str(entry.manifest_sha256().as_str());
        output.push_str("\", \"state\": \"");
        output.push_str(entry.state().as_str());
        output.push_str("\"}");
    }
    output.push_str("\n  ]\n}\n");
    output
}

fn json_escape(value: &str) -> String {
    let mut output = String::new();
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            c if c < ' ' => output.push_str(&format!("\\u{:04x}", c as u32)),
            c => output.push(c),
        }
    }
    output
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LifecycleError {
    code: &'static str,
    message: String,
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

fn package_state_is_active(state: &PackageLifecycleState) -> bool {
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

fn lifecycle_error(code: &'static str, message: impl Into<String>) -> LifecycleError {
    LifecycleError {
        code,
        message: message.into(),
    }
}

#[cfg(windows)]
fn read_repair_file_bounded(path: &Path, maximum: u64) -> Result<Vec<u8>, LifecycleError> {
    let size = fs::metadata(path)
        .map_err(|_| {
            lifecycle_error(
                "invalid_file",
                "file is missing or exceeds its resource budget",
            )
        })?
        .len();
    if size > maximum {
        return Err(lifecycle_error(
            "invalid_file",
            "file is missing or exceeds its resource budget",
        ));
    }
    let bytes =
        fs::read(path).map_err(|_| lifecycle_error("io_error", "unable to read complete file"))?;
    if bytes.len() as u64 != size {
        return Err(lifecycle_error("io_error", "unable to read complete file"));
    }
    Ok(bytes)
}

#[cfg(windows)]
pub fn verify_installed_packages_for_repair(
    install_root: impl AsRef<Path>,
    trusted_keys: &[TrustedKey],
) -> Result<(), LifecycleError> {
    let install_root = install_root.as_ref();
    validate_program_install_root(install_root)
        .map_err(|error| lifecycle_error(error.code, error.message))?;
    for entry in read_installed_lockfile(install_root)
        .map_err(|error| lifecycle_error(error.code(), error.to_string()))?
    {
        let metadata = install_root.join("manifests").join(entry.id().as_str());
        let manifest_path = metadata.join(format!("{}.json", entry.version()));
        let manifest_bytes = read_repair_file_bounded(&manifest_path, MAX_MANIFEST_BYTES as u64)?;
        if sha256_digest(&manifest_bytes) != *entry.manifest_sha256() {
            return Err(lifecycle_error(
                "repair_failed",
                "installed manifest hash differs from packages.lock",
            ));
        }
        let manifest_text = std::str::from_utf8(&manifest_bytes)
            .map_err(|_| lifecycle_error("invalid_manifest", "manifest is not valid UTF-8"))?;
        let manifest = parse_manifest(manifest_text)
            .map_err(|error| lifecycle_error(error.code(), error.to_string()))?;
        if manifest.id() != entry.id() || manifest.version() != entry.version() {
            return Err(lifecycle_error(
                "repair_failed",
                "installed manifest identity differs from packages.lock",
            ));
        }
        let signature_path = metadata.join(format!(
            "{}.{}",
            entry.version(),
            if manifest.format_version() == 2 {
                "sig.json"
            } else {
                "sig"
            }
        ));
        let signature = read_repair_file_bounded(&signature_path, MAX_MANIFEST_BYTES as u64)?;
        if manifest.format_version() == 2 {
            let envelope_text = std::str::from_utf8(&signature).map_err(|_| {
                lifecycle_error("invalid_signature", "manifest signature is not valid UTF-8")
            })?;
            let envelope = parse_signature_envelope(envelope_text, SignedObject::PackageManifest)
                .map_err(|error| lifecycle_error(error.code(), error.to_string()))?;
            verify_signature_envelope(
                &manifest_bytes,
                &envelope,
                trusted_keys,
                SignedObject::PackageManifest,
                manifest.key_id(),
            )
            .map_err(|error| lifecycle_error(error.code(), error.to_string()))?;
        } else {
            let trusted_key = trusted_keys
                .iter()
                .find(|candidate| candidate.id() == manifest.key_id())
                .ok_or_else(|| {
                    lifecycle_error(
                        "untrusted_key",
                        "installed manifest key is no longer trusted",
                    )
                })?;
            verify_manifest_signature(&manifest_bytes, &signature, trusted_key)
                .map_err(|error| lifecycle_error(error.code(), error.to_string()))?;
        }
        verify_payload_root(
            &manifest,
            install_root
                .join("versions")
                .join(entry.id().as_str())
                .join(entry.version()),
        )
        .map_err(|error| lifecycle_error(error.code(), error.to_string()))?;
    }
    Ok(())
}

#[cfg(windows)]
pub fn activate_installed_version_for_rollback(
    install_root: impl AsRef<Path>,
    package_id: &str,
    version: &str,
    trusted_keys: &[TrustedKey],
) -> Result<(), LifecycleError> {
    let install_root = install_root.as_ref();
    validate_program_install_root(install_root)
        .map_err(|error| lifecycle_error(error.code, error.message))?;
    let package_id = PackageId::parse(package_id).map_err(|_| {
        lifecycle_error("invalid_identity", "known-good package identity is invalid")
    })?;
    if !is_ascii_token(version, ".+-_") {
        return Err(lifecycle_error(
            "invalid_identity",
            "known-good package identity is invalid",
        ));
    }
    let metadata = install_root.join("manifests").join(package_id.as_str());
    let manifest_path = metadata.join(format!("{version}.json"));
    let manifest_bytes = read_repair_file_bounded(&manifest_path, MAX_MANIFEST_BYTES as u64)?;
    let manifest_text = std::str::from_utf8(&manifest_bytes)
        .map_err(|_| lifecycle_error("invalid_manifest", "manifest is not valid UTF-8"))?;
    let manifest = parse_manifest(manifest_text)
        .map_err(|error| lifecycle_error(error.code(), error.to_string()))?;
    if manifest.id() != &package_id || manifest.version() != version {
        return Err(lifecycle_error(
            "rollback_failed",
            "known-good manifest identity differs",
        ));
    }
    let signature_path = metadata.join(format!(
        "{version}.{}",
        if manifest.format_version() == 2 {
            "sig.json"
        } else {
            "sig"
        }
    ));
    let signature = read_repair_file_bounded(&signature_path, MAX_MANIFEST_BYTES as u64)?;
    if manifest.format_version() == 2 {
        let envelope_text = std::str::from_utf8(&signature).map_err(|_| {
            lifecycle_error("invalid_signature", "manifest signature is not valid UTF-8")
        })?;
        let envelope = parse_signature_envelope(envelope_text, SignedObject::PackageManifest)
            .map_err(|error| lifecycle_error(error.code(), error.to_string()))?;
        verify_signature_envelope(
            &manifest_bytes,
            &envelope,
            trusted_keys,
            SignedObject::PackageManifest,
            manifest.key_id(),
        )
        .map_err(|error| lifecycle_error(error.code(), error.to_string()))?;
    } else {
        let trusted_key = trusted_keys
            .iter()
            .find(|candidate| candidate.id() == manifest.key_id())
            .ok_or_else(|| {
                lifecycle_error("untrusted_key", "known-good key is no longer trusted")
            })?;
        verify_manifest_signature(&manifest_bytes, &signature, trusted_key)
            .map_err(|error| lifecycle_error(error.code(), error.to_string()))?;
    }
    verify_payload_root(
        &manifest,
        install_root
            .join("versions")
            .join(package_id.as_str())
            .join(version),
    )
    .map_err(|error| lifecycle_error(error.code(), error.to_string()))?;

    let mut lock = read_installed_lockfile(install_root)
        .map_err(|error| lifecycle_error(error.code(), error.to_string()))?;
    upsert_installed_lock_entry(
        &mut lock,
        package_id,
        version.to_owned(),
        sha256_digest(&manifest_bytes),
    )
    .map_err(|error| lifecycle_error(error.code, error.message))?;
    write_installed_lockfile_atomic(install_root, &lock)
        .map_err(|error| lifecycle_error(error.code, error.message))
}

#[cfg(windows)]
pub fn activate_installed_version_for_rollback_in_roots(
    roots: &ProgramDataRoots,
    package_id: &str,
    version: &str,
    trusted_keys: &[TrustedKey],
) -> Result<(), LifecycleError> {
    activate_installed_version_for_rollback(roots.program_root(), package_id, version, trusted_keys)
}

#[cfg(windows)]
pub fn repair_repository_sequence_state_for_repair(
    data_root: impl AsRef<Path>,
    index_path: impl AsRef<Path>,
    signature_path: impl AsRef<Path>,
    trusted_keys: &[TrustedKey],
    channel: &str,
) -> &'static str {
    let data_root = data_root.as_ref();
    let index_path = index_path.as_ref();
    let signature_path = signature_path.as_ref();
    let sequence_path = repository_sequence_state_path(data_root, channel);
    let reset = || {
        let _ = fs::remove_file(index_path);
        let _ = fs::remove_file(signature_path);
        let _ = fs::remove_file(&sequence_path);
        "reset"
    };
    if !index_path.exists() && !signature_path.exists() {
        let _ = fs::remove_file(&sequence_path);
        return "reset";
    }
    let Ok(index) = read_repair_file_bounded(index_path, MAX_MANIFEST_BYTES as u64) else {
        return reset();
    };
    let Ok(signature) = read_repair_file_bounded(signature_path, MAX_MANIFEST_BYTES as u64) else {
        return reset();
    };
    let Ok(envelope_text) = std::str::from_utf8(&signature) else {
        return reset();
    };
    let Ok(envelope) = parse_signature_envelope(envelope_text, SignedObject::RepositoryIndex)
    else {
        return reset();
    };
    let policy = RepositoryVerificationPolicy::new(
        "fcitx5-windows-next",
        channel,
        "official",
        repository_now_seconds(),
    );
    let Ok(repository) =
        verify_repository_index_envelope_with_policy(&index, &envelope, trusted_keys, &policy)
    else {
        return reset();
    };
    let maximum = repository
        .packages()
        .iter()
        .map(|entry| entry.release_sequence())
        .max()
        .unwrap_or(0);
    if write_repository_sequence_state(data_root, repository.channel(), maximum).is_err() {
        return reset();
    }
    "repaired"
}

/// Returns the install prefixes of the active non-core packages under
/// `package_root`, the same set the engine adds to its search paths.
#[cfg(windows)]
#[must_use]
pub fn active_package_prefixes(package_root: &Path) -> Vec<PathBuf> {
    repair_ffi::active_package_directories(package_root, 0).unwrap_or_default()
}

#[cfg(windows)]
mod repair_ffi;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArchiveEntry {
    name: String,
    uncompressed_size: u64,
    directory: bool,
    encrypted: bool,
    supported: bool,
    unix_symlink: bool,
}

impl ArchiveEntry {
    pub fn file(name: &str, uncompressed_size: u64) -> Self {
        Self {
            name: name.to_owned(),
            uncompressed_size,
            directory: false,
            encrypted: false,
            supported: true,
            unix_symlink: false,
        }
    }

    pub fn directory(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            uncompressed_size: 0,
            directory: true,
            encrypted: false,
            supported: true,
            unix_symlink: false,
        }
    }

    pub fn with_unix_symlink(mut self) -> Self {
        self.unix_symlink = true;
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArchiveError {
    code: &'static str,
    message: String,
}

impl ArchiveError {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for ArchiveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ArchiveError {}

pub fn validate_archive_inventory(
    manifest: &Manifest,
    entries: &[ArchiveEntry],
) -> Result<(), ArchiveError> {
    if entries.len() < 3 || entries.len() > MAX_FILE_COUNT + 2 {
        return Err(archive_error(
            "invalid_archive",
            "archive entry count is outside its budget",
        ));
    }
    let mut expected_casefold =
        BTreeSet::from(["manifest.json".to_owned(), "manifest.sig.json".to_owned()]);
    let mut expected_files = Vec::<(String, u64)>::new();
    for file in manifest.files() {
        let archive_name = format!("payload/{}", file.path().as_str());
        if !expected_casefold.insert(archive_name.to_lowercase()) {
            return Err(archive_error(
                "unsafe_archive_path",
                "manifest paths collide on Windows",
            ));
        }
        expected_files.push((archive_name, file.size()));
    }

    let mut seen = BTreeSet::new();
    let mut total_uncompressed = 0_u64;
    for entry in entries {
        if entry.name.is_empty() || entry.encrypted || !entry.supported || entry.unix_symlink {
            return Err(archive_error(
                "invalid_archive",
                "archive contains an unsupported or executable link entry",
            ));
        }
        let mut logical_name = entry.name.as_str();
        let trimmed;
        if entry.directory && logical_name.ends_with('/') {
            trimmed = logical_name.trim_end_matches('/').to_owned();
            logical_name = &trimmed;
        }
        if logical_name != "manifest.json" && logical_name != "manifest.sig.json" {
            let Some(payload_path) = logical_name.strip_prefix("payload/") else {
                return Err(archive_error(
                    "unsafe_archive_path",
                    "archive path is outside payload/",
                ));
            };
            if !is_safe_relative_package_path(payload_path) {
                return Err(archive_error(
                    "unsafe_archive_path",
                    "archive path is outside payload/",
                ));
            }
        }
        if !seen.insert(logical_name.to_lowercase()) {
            return Err(archive_error(
                "unsafe_archive_path",
                "archive contains a case-insensitive duplicate path",
            ));
        }
        if entry.directory {
            continue;
        }
        if !expected_casefold.contains(&logical_name.to_lowercase()) {
            return Err(archive_error(
                "invalid_archive",
                "archive contains an undeclared file",
            ));
        }
        if let Some((_, expected_size)) =
            expected_files.iter().find(|(name, _)| name == logical_name)
        {
            if *expected_size != entry.uncompressed_size {
                return Err(archive_error(
                    "payload_mismatch",
                    "archive file size differs from manifest",
                ));
            }
        }
        if entry.uncompressed_size > MAX_FILE_BYTES
            || total_uncompressed > MAX_PAYLOAD_BYTES.saturating_sub(entry.uncompressed_size)
        {
            return Err(archive_error(
                "invalid_archive",
                "archive expands beyond its resource budget",
            ));
        }
        total_uncompressed += entry.uncompressed_size;
    }
    if seen.len() < expected_casefold.len() {
        return Err(archive_error(
            "invalid_archive",
            "archive is missing a declared payload file",
        ));
    }
    Ok(())
}

#[cfg(windows)]
pub fn stage_validated_archive_zip(
    archive_path: impl AsRef<Path>,
    install_root: impl AsRef<Path>,
    transaction_id: &str,
    trusted_keys: &[TrustedKey],
) -> Result<PathBuf, StagingError> {
    PackageId::parse(transaction_id)
        .map_err(|_| staging_error("unsafe_path", "transaction id or install root is unsafe"))?;
    let archive_path = archive_path.as_ref();
    let install_root = install_root.as_ref();
    if path_contains_reparse_component(archive_path).map_err(staging_io_error)?
        || path_contains_reparse_component(install_root).map_err(staging_io_error)?
    {
        return Err(staging_error(
            "unsafe_path",
            "transaction id or install root is unsafe",
        ));
    }

    let archive = miniz_archive_adapter::ZipArchive::open(archive_path)
        .map_err(staging_from_archive_error)?;
    let entries = read_zip_inventory(&archive).map_err(staging_from_archive_error)?;
    let manifest_bytes = archive
        .extract(
            archive
                .locate("manifest.json")
                .map_err(staging_from_archive_error)?,
            MAX_MANIFEST_BYTES as u64,
        )
        .map_err(staging_from_archive_error)?;
    let signature = archive
        .extract(
            archive
                .locate("manifest.sig.json")
                .map_err(staging_from_archive_error)?,
            MAX_MANIFEST_BYTES as u64,
        )
        .map_err(staging_from_archive_error)?;
    let manifest_text = std::str::from_utf8(&manifest_bytes)
        .map_err(|_| staging_error("invalid_manifest", "manifest is not valid UTF-8"))?;
    let manifest = parse_manifest(manifest_text).map_err(staging_from_manifest_error)?;
    if manifest.format_version() != 2 {
        return Err(staging_error(
            "invalid_manifest",
            "official package archives require a v2 manifest",
        ));
    }
    let envelope_text = std::str::from_utf8(&signature)
        .map_err(|_| staging_error("invalid_signature", "manifest signature is not valid UTF-8"))?;
    let envelope = parse_signature_envelope(envelope_text, SignedObject::PackageManifest)
        .map_err(|error| staging_error(error.code(), error.to_string()))?;
    verify_signature_envelope(
        &manifest_bytes,
        &envelope,
        trusted_keys,
        SignedObject::PackageManifest,
        manifest.key_id(),
    )
    .map_err(|error| staging_error(error.code, error.message))?;
    validate_manifest_compatibility(&manifest, current_runtime_architecture())
        .map_err(staging_from_compatibility_error)?;
    validate_archive_inventory(&manifest, &entries).map_err(staging_from_archive_error)?;
    for index in 0..archive.len() {
        archive
            .validate(index)
            .map_err(staging_from_archive_error)?;
    }

    let staging_root = install_root.join("staging");
    fs::create_dir_all(&staging_root).map_err(staging_io_error)?;
    let extraction = staging_root.join(format!("{transaction_id}.extract"));
    let staged = staging_root.join(transaction_id);
    if extraction.exists() || staged.exists() {
        return Err(staging_error(
            "transaction_exists",
            "staging transaction already exists",
        ));
    }

    let result = (|| {
        fs::create_dir_all(extraction.join("payload")).map_err(staging_io_error)?;
        fs::write(extraction.join("manifest.json"), &manifest_bytes).map_err(staging_io_error)?;
        fs::write(extraction.join("manifest.sig.json"), &signature).map_err(staging_io_error)?;
        for file in manifest.files() {
            let archive_name = format!("payload/{}", file.path().as_str());
            let contents = archive
                .extract(
                    archive
                        .locate(&archive_name)
                        .map_err(staging_from_archive_error)?,
                    file.size(),
                )
                .map_err(staging_from_archive_error)?;
            let destination = join_package_path(&extraction.join("payload"), file.path());
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent).map_err(staging_io_error)?;
            }
            fs::write(destination, contents).map_err(staging_io_error)?;
        }
        verify_payload_root(&manifest, extraction.join("payload"))?;
        fs::rename(&extraction, &staged).map_err(staging_io_error)?;
        Ok(staged.clone())
    })();

    if result.is_err() {
        let _ = fs::remove_dir_all(&extraction);
        let _ = fs::remove_dir_all(&staged);
    }
    result
}

#[cfg(windows)]
fn read_zip_inventory(
    archive: &miniz_archive_adapter::ZipArchive,
) -> Result<Vec<ArchiveEntry>, ArchiveError> {
    let mut entries = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        entries.push(archive.stat(index)?);
    }
    Ok(entries)
}

#[cfg(all(windows, target_pointer_width = "64"))]
fn current_runtime_architecture() -> &'static str {
    "x64"
}

#[cfg(all(windows, not(target_pointer_width = "64")))]
fn current_runtime_architecture() -> &'static str {
    "x86"
}

/// Extracts the regular files of a ZIP archive that are not package
/// payloads, such as a Rime scheme repository. `destination_for` maps each
/// entry name to where it goes, or skips it with `None`; it owns path safety.
/// Directories, links and encrypted entries are skipped. Returns how many
/// files were written.
///
/// # Errors
///
/// Returns an error when the archive cannot be read, an entry exceeds
/// `maximum_entry_bytes`, the files together exceed `maximum_total_bytes`, or
/// a file cannot be written.
#[cfg(windows)]
pub fn extract_zip_files(
    archive_path: &Path,
    mut destination_for: impl FnMut(&str) -> Option<PathBuf>,
    maximum_entry_bytes: u64,
    maximum_total_bytes: u64,
) -> Result<usize, ArchiveError> {
    let archive = miniz_archive_adapter::ZipArchive::open(archive_path)?;
    let mut total = 0_u64;
    let mut written = 0;
    for index in 0..archive.len() {
        let entry = archive.stat(index)?;
        if entry.directory || entry.unix_symlink || entry.encrypted || !entry.supported {
            continue;
        }
        let Some(target) = destination_for(&entry.name) else {
            continue;
        };
        total = total.saturating_add(entry.uncompressed_size);
        if total > maximum_total_bytes {
            return Err(archive_error(
                "archive_too_large",
                "archive files exceed the size budget",
            ));
        }
        let bytes = archive.extract(index, maximum_entry_bytes)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|_| archive_error("io_error", "unable to create a directory"))?;
        }
        fs::write(&target, bytes)
            .map_err(|_| archive_error("io_error", "unable to write an extracted file"))?;
        written += 1;
    }
    Ok(written)
}

/// See the Windows version; archives are only read on Windows.
///
/// # Errors
///
/// Always.
#[cfg(not(windows))]
pub fn extract_zip_files(
    _archive_path: &Path,
    _destination_for: impl FnMut(&str) -> Option<PathBuf>,
    _maximum_entry_bytes: u64,
    _maximum_total_bytes: u64,
) -> Result<usize, ArchiveError> {
    Err(archive_error(
        "unsupported_platform",
        "ZIP archives are read on Windows only",
    ))
}

fn archive_error(code: &'static str, message: impl Into<String>) -> ArchiveError {
    ArchiveError {
        code,
        message: message.into(),
    }
}

fn staging_from_archive_error(error: ArchiveError) -> StagingError {
    staging_error(error.code, error.message)
}

fn staging_from_manifest_error(error: ManifestError) -> StagingError {
    staging_error(error.code, error.message)
}

fn staging_from_compatibility_error(error: CompatibilityError) -> StagingError {
    staging_error(error.code, error.message)
}

fn manifest_error(code: &'static str, message: impl Into<String>) -> ManifestError {
    ManifestError {
        code,
        message: message.into(),
    }
}

fn compatibility_error(message: impl Into<String>) -> CompatibilityError {
    CompatibilityError {
        code: "incompatible_package",
        message: message.into(),
    }
}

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

#[cfg(test)]
mod tests;
