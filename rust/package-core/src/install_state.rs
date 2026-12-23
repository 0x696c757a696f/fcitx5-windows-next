#![forbid(unsafe_code)]

//! The lock file and the installed-package lifecycle: activate, disable, remove, repair, roll back.

use super::*;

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
    pub(super) fn parse(value: &str) -> Option<Self> {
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
    pub(super) id: PackageId,
    pub(super) version: String,
    pub(super) manifest_sha256: HexDigest32,
    pub(super) state: PackageLifecycleState,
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
    pub(super) code: &'static str,
    pub(super) message: String,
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

pub(super) fn require_object_keys_for_lockfile(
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

pub(super) fn require_lockfile_string(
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

pub(super) fn lockfile_error(message: impl Into<String>) -> LockfileError {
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
pub(super) const TEMPORARY_EXTENSION_PREFIX: &str = "tmp-";

/// Replaces `path` with `bytes` so that a crash leaves either the old or the new content.
///
/// The temporary name is unique per process and call, so a file left by a killed writer never
/// blocks a later write, and the data reaches the disk before the rename publishes it.
#[cfg(windows)]
pub(super) fn write_file_replacing(path: &Path, bytes: &[u8]) -> io::Result<()> {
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
pub(super) fn remove_abandoned_temporary_files(directory: &Path) {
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
pub(super) fn read_installed_manifests(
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

pub(super) fn lockfile_to_json(entries: &[LockEntry]) -> String {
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

pub(super) fn json_escape(value: &str) -> String {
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
    pub(super) code: &'static str,
    pub(super) message: String,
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

pub(super) fn package_state_is_active(state: &PackageLifecycleState) -> bool {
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

pub(super) fn lifecycle_error(code: &'static str, message: impl Into<String>) -> LifecycleError {
    LifecycleError {
        code,
        message: message.into(),
    }
}

#[cfg(windows)]
pub(super) fn read_repair_file_bounded(
    path: &Path,
    maximum: u64,
) -> Result<Vec<u8>, LifecycleError> {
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
