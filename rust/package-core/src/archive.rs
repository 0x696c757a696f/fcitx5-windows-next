#![forbid(unsafe_code)]

//! Package archives: inventory validation and extraction.

use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArchiveEntry {
    pub(super) name: String,
    pub(super) uncompressed_size: u64,
    pub(super) directory: bool,
    pub(super) encrypted: bool,
    pub(super) supported: bool,
    pub(super) unix_symlink: bool,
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
    pub(super) code: &'static str,
    pub(super) message: String,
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
pub(super) fn read_zip_inventory(
    archive: &miniz_archive_adapter::ZipArchive,
) -> Result<Vec<ArchiveEntry>, ArchiveError> {
    let mut entries = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        entries.push(archive.stat(index)?);
    }
    Ok(entries)
}

#[cfg(all(windows, target_pointer_width = "64"))]
pub(super) fn current_runtime_architecture() -> &'static str {
    "x64"
}

#[cfg(all(windows, not(target_pointer_width = "64")))]
pub(super) fn current_runtime_architecture() -> &'static str {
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

pub(super) fn archive_error(code: &'static str, message: impl Into<String>) -> ArchiveError {
    ArchiveError {
        code,
        message: message.into(),
    }
}

pub(super) fn staging_from_archive_error(error: ArchiveError) -> StagingError {
    staging_error(error.code, error.message)
}

pub(super) fn staging_from_manifest_error(error: ManifestError) -> StagingError {
    staging_error(error.code, error.message)
}

pub(super) fn staging_from_compatibility_error(error: CompatibilityError) -> StagingError {
    staging_error(error.code, error.message)
}

pub(super) fn manifest_error(code: &'static str, message: impl Into<String>) -> ManifestError {
    ManifestError {
        code,
        message: message.into(),
    }
}

pub(super) fn compatibility_error(message: impl Into<String>) -> CompatibilityError {
    CompatibilityError {
        code: "incompatible_package",
        message: message.into(),
    }
}
