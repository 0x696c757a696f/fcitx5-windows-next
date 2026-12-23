#![forbid(unsafe_code)]

//! The signed repository index: parsing, verification and rollback protection.

use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RepositoryError {
    pub(super) code: &'static str,
    pub(super) message: String,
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

pub(super) fn repository_error(message: impl Into<String>) -> RepositoryError {
    RepositoryError {
        code: "invalid_repository",
        message: message.into(),
    }
}

pub(super) fn repository_verify_error(
    code: &'static str,
    message: impl Into<String>,
) -> RepositoryError {
    RepositoryError {
        code,
        message: message.into(),
    }
}

pub(super) fn is_https_repository_url(value: &str) -> bool {
    value.starts_with("https://")
        && value.len() <= 2048
        && !value.contains('@')
        && !value.contains('#')
        && !value.contains('\\')
        && value.bytes().all(|byte| (0x21..=0x7e).contains(&byte))
}

pub(super) fn parse_repository_package_type(value: &str) -> Result<PackageType, RepositoryError> {
    match value {
        "core" => Ok(PackageType::Core),
        "addon" => Ok(PackageType::Addon),
        "inputmethod-data" => Ok(PackageType::InputMethodData),
        "theme" => Ok(PackageType::Theme),
        "translation" => Ok(PackageType::Translation),
        _ => Err(repository_error("repository package type is unsupported")),
    }
}

pub(super) fn repository_require_object_keys(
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

pub(super) fn repository_require_string(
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

pub(super) fn repository_require_unsigned(
    object: &[(String, JsonValue)],
    key: &str,
) -> Result<u64, RepositoryError> {
    object_get(object, key)
        .and_then(JsonValue::as_number)
        .ok_or_else(|| repository_error(format!("{key} must be an unsigned integer")))
}

pub(super) fn repository_require_array<'a>(
    object: &'a [(String, JsonValue)],
    key: &str,
) -> Result<&'a [JsonValue], RepositoryError> {
    object_get(object, key)
        .and_then(JsonValue::as_array)
        .ok_or_else(|| repository_error(format!("{key} must be an array")))
}

pub(super) fn parse_repository_dependencies(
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

pub(super) fn repository_targets_sha256(packages: &[RepositoryEntry]) -> HexDigest32 {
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

pub(super) fn repository_now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub(super) fn parse_repository_time(value: &str) -> Option<u64> {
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
