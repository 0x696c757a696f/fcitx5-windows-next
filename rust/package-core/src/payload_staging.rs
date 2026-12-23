#![forbid(unsafe_code)]

//! Payload inventories and staging a verified payload tree.

use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayloadEntry {
    pub(super) path: SafeRelativePackagePath,
    pub(super) size: u64,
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
    pub(super) code: &'static str,
    pub(super) message: String,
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

pub(super) fn payload_error(message: impl Into<String>) -> PayloadError {
    PayloadError {
        code: "payload_mismatch",
        message: message.into(),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StagingError {
    pub(super) code: &'static str,
    pub(super) message: String,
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
pub(super) fn read_payload_bytes_from_root(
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
pub(super) fn reject_undeclared_payload_files(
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
pub(super) fn reject_undeclared_payload_files_in(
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

pub(super) fn join_package_path(root: &Path, relative: &SafeRelativePackagePath) -> PathBuf {
    let mut path = root.to_path_buf();
    for component in relative.as_str().split('/') {
        path.push(component);
    }
    path
}

#[cfg(windows)]
pub(super) fn relative_package_path(root: &Path, path: &Path) -> Option<String> {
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
pub(super) fn path_contains_reparse_component(path: &Path) -> io::Result<bool> {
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
pub(super) fn canonical_root(path: &Path) -> Result<PathBuf, LifecycleError> {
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
pub(super) fn roots_overlap(left: &Path, right: &Path) -> bool {
    let left = normalized_root_components(left);
    let right = normalized_root_components(right);
    path_is_prefix(&left, &right) || path_is_prefix(&right, &left)
}

#[cfg(windows)]
pub(super) fn normalized_root_components(path: &Path) -> Vec<String> {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy().to_lowercase())
        .collect()
}

#[cfg(windows)]
pub(super) fn path_is_prefix(prefix: &[String], path: &[String]) -> bool {
    prefix.len() <= path.len() && prefix.iter().zip(path).all(|(left, right)| left == right)
}

#[cfg(windows)]
pub(super) fn metadata_has_reparse_point(metadata: &fs::Metadata) -> bool {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

pub(super) fn staging_error(code: &'static str, message: impl Into<String>) -> StagingError {
    StagingError {
        code,
        message: message.into(),
    }
}

pub(super) fn staging_io_error(error: io::Error) -> StagingError {
    staging_error("io_error", error.to_string())
}

pub(super) fn staging_from_payload_error(error: PayloadError) -> StagingError {
    StagingError {
        code: error.code,
        message: error.message,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayloadDigestEntry {
    pub(super) path: SafeRelativePackagePath,
    pub(super) size: u64,
    pub(super) blake3: Option<HexDigest32>,
    pub(super) sha256: Option<HexDigest32>,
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
    pub(super) path: SafeRelativePackagePath,
    pub(super) bytes: Vec<u8>,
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
