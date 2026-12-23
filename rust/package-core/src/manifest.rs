#![forbid(unsafe_code)]

//! The package manifest: its parts, its parser and its compatibility rules.

use super::*;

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
    pub(super) repository: String,
    pub(super) commit: String,
    pub(super) build_script: String,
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
    pub(super) program: String,
    pub(super) user_data: String,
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
    pub(super) program_root: PathBuf,
    pub(super) user_data_root: PathBuf,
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
    pub(super) id: PackageId,
    pub(super) version: String,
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
    pub(super) format_version: u64,
    pub(super) id: PackageId,
    pub(super) version: String,
    pub(super) package_type: PackageType,
    pub(super) architecture: String,
    pub(super) min_os: String,
    pub(super) core_api: String,
    pub(super) addon_abi: String,
    pub(super) dependencies: Vec<Dependency>,
    pub(super) license: String,
    pub(super) source_commit: String,
    pub(super) runtime_abi: Option<String>,
    pub(super) runtime_build: Option<String>,
    pub(super) source_provenance: Option<SourceProvenance>,
    pub(super) data_boundary: Option<DataBoundary>,
    pub(super) permissions: Vec<String>,
    pub(super) files: Vec<VerifiedArtifact>,
    pub(super) key_id: PackageId,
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
    pub(super) code: &'static str,
    pub(super) message: String,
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
    pub(super) code: &'static str,
    pub(super) message: String,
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
pub(super) fn validate_manifest_compatibility_fields(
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

pub(super) fn parse_package_type(value: &str) -> Result<PackageType, ManifestError> {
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

pub(super) fn parse_dependencies(values: &[JsonValue]) -> Result<Vec<Dependency>, ManifestError> {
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

pub(super) fn parse_permissions(values: &[JsonValue]) -> Result<Vec<String>, ManifestError> {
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

pub(super) fn parse_manifest_files(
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

pub(super) fn require_object_keys(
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

pub(super) fn require_string(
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

pub(super) fn require_ascii_token_string(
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

pub(super) fn require_ascii_hex_string(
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

pub(super) fn require_provenance_repository(
    object: &[(String, JsonValue)],
) -> Result<String, ManifestError> {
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

pub(super) fn require_runtime_build(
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

pub(super) fn require_enum_string(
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

pub(super) fn require_unsigned(
    object: &[(String, JsonValue)],
    key: &str,
    error_code: &'static str,
) -> Result<u64, ManifestError> {
    object_get(object, key)
        .and_then(JsonValue::as_number)
        .ok_or_else(|| manifest_error(error_code, format!("{key} must be an unsigned integer")))
}

pub(super) fn require_array<'a>(
    object: &'a [(String, JsonValue)],
    key: &str,
) -> Result<&'a [JsonValue], ManifestError> {
    object_get(object, key)
        .and_then(JsonValue::as_array)
        .ok_or_else(|| manifest_error("invalid_manifest", format!("{key} must be an array")))
}

pub(super) fn require_object<'a>(
    object: &'a [(String, JsonValue)],
    key: &str,
) -> Result<&'a [(String, JsonValue)], ManifestError> {
    object_get(object, key)
        .and_then(JsonValue::as_object)
        .ok_or_else(|| manifest_error("invalid_manifest", format!("{key} must be an object")))
}

pub(super) fn require_object_keys_with_code(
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

pub(super) fn require_object_for_code<'a>(
    object: &'a [(String, JsonValue)],
    key: &str,
    _code: &'static str,
) -> Result<&'a [(String, JsonValue)], KeyringError> {
    object_get(object, key)
        .and_then(JsonValue::as_object)
        .ok_or_else(|| keyring_error(format!("{key} must be an object")))
}

pub(super) fn require_string_for_code(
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

pub(super) fn object_contains(object: &[(String, JsonValue)], key: &str) -> bool {
    object.iter().any(|(candidate, _)| candidate == key)
}

pub(super) fn object_get<'a>(
    object: &'a [(String, JsonValue)],
    key: &str,
) -> Option<&'a JsonValue> {
    object
        .iter()
        .rev()
        .find_map(|(candidate, value)| (candidate == key).then_some(value))
}

pub(super) fn is_ascii_token(value: &str, extra: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || extra.as_bytes().contains(&byte))
}
