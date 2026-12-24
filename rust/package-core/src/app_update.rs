#![forbid(unsafe_code)]

//! Updates of the input method itself from the project's GitHub releases.
//!
//! The release listing only says which versions exist. What gets installed is
//! decided by the release manifest: it carries the official ML-DSA-65 and
//! Ed25519 signatures and pins the SHA-256 of every release file, so the
//! installer that runs is the one the release workflow built.

use std::cmp::Ordering;
use std::fmt;

use crate::{object_get, HexDigest32, JsonParser, JsonValue};

/// The repository updates come from.
pub const RELEASE_REPOSITORY: &str = "0x696c757a696f/fcitx5-windows-next";
/// The product name every release manifest carries.
pub const RELEASE_PRODUCT: &str = "fcitx5-windows-next";
/// Longest release listing accepted: the downloader caps metadata at 1 MiB.
pub const MAX_LISTING_BYTES: usize = 1024 * 1024;
/// How long to wait between automatic checks.
pub const CHECK_INTERVAL_SECONDS: u64 = 24 * 60 * 60;
/// How long to wait before mentioning a downloaded update again.
pub const REMINDER_INTERVAL_SECONDS: u64 = 20 * 60 * 60;
/// Largest installer accepted, the downloader's own limit.
pub const MAX_INSTALLER_BYTES: u64 = 128 * 1024 * 1024;

const MAX_VERSION_BYTES: usize = 64;
const MAX_ARTIFACTS: usize = 512;
const MAX_ARTIFACT_NAME_BYTES: usize = 160;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppUpdateError {
    code: &'static str,
    message: String,
}

impl AppUpdateError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    #[must_use]
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for AppUpdateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for AppUpdateError {}

/// A release version: `MAJOR.MINOR.PATCH`, optionally followed by
/// `-PRERELEASE`, compared by Semantic Versioning precedence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseVersion {
    numbers: [u64; 3],
    prerelease: Vec<String>,
    text: String,
}

impl ReleaseVersion {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        if text.is_empty() || text.len() > MAX_VERSION_BYTES {
            return None;
        }
        let (core, prerelease) = match text.split_once('-') {
            Some((core, prerelease)) => (core, Some(prerelease)),
            None => (text, None),
        };
        let mut numbers = [0_u64; 3];
        let mut parts = core.split('.');
        for number in &mut numbers {
            let part = parts.next()?;
            if part.is_empty()
                || !part.bytes().all(|byte| byte.is_ascii_digit())
                || (part.len() > 1 && part.starts_with('0'))
            {
                return None;
            }
            *number = part.parse().ok()?;
        }
        if parts.next().is_some() {
            return None;
        }
        let prerelease = match prerelease {
            None => Vec::new(),
            Some(value) => {
                let identifiers: Vec<String> = value.split('.').map(str::to_owned).collect();
                if identifiers.iter().any(|identifier| {
                    identifier.is_empty()
                        || !identifier
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                }) {
                    return None;
                }
                identifiers
            }
        };
        Some(Self {
            numbers,
            prerelease,
            text: text.to_owned(),
        })
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl Ord for ReleaseVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        self.numbers.cmp(&other.numbers).then_with(|| {
            match (self.prerelease.is_empty(), other.prerelease.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (left, right) in self.prerelease.iter().zip(&other.prerelease) {
                        let order = match (left.parse::<u64>(), right.parse::<u64>()) {
                            (Ok(left), Ok(right)) => left.cmp(&right),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => left.cmp(right),
                        };
                        if order != Ordering::Equal {
                            return order;
                        }
                    }
                    self.prerelease.len().cmp(&other.prerelease.len())
                }
            }
        })
    }
}

impl PartialOrd for ReleaseVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// One published release from the listing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ListedRelease {
    pub version: ReleaseVersion,
    pub prerelease: bool,
}

/// The GitHub API URL that lists the newest releases. Only a few are read:
/// each lists every plugin archive, and the downloader caps metadata at 1 MiB.
/// GitHub's "latest" endpoint is not used because it never names a
/// pre-release and answers 404 while every release is one.
#[must_use]
pub fn release_listing_url() -> String {
    format!("https://api.github.com/repos/{RELEASE_REPOSITORY}/releases?per_page=3")
}

/// The download URL of one file of the release `version`.
#[must_use]
pub fn release_file_url(version: &ReleaseVersion, file_name: &str) -> String {
    format!(
        "https://github.com/{RELEASE_REPOSITORY}/releases/download/v{}/{file_name}",
        version.as_str()
    )
}

/// The file-name suffix the release workflow gives a channel's files.
#[must_use]
pub fn channel_suffix(channel: &str) -> String {
    if channel == "stable" {
        String::new()
    } else {
        format!("-{channel}")
    }
}

#[must_use]
pub fn release_manifest_name(version: &ReleaseVersion, channel: &str) -> String {
    format!(
        "release-manifest-{}{}.json",
        version.as_str(),
        channel_suffix(channel)
    )
}

#[must_use]
pub fn release_signature_name(version: &ReleaseVersion, channel: &str) -> String {
    format!(
        "release-manifest-{}{}.sig.json",
        version.as_str(),
        channel_suffix(channel)
    )
}

/// Reads a GitHub releases response: an array of releases, or one release.
/// Drafts and tags that are not `v<version>` are left out.
///
/// # Errors
///
/// Returns an error when the response is not a release object or array.
pub fn parse_release_listing(text: &str) -> Result<Vec<ListedRelease>, AppUpdateError> {
    if text.len() > MAX_LISTING_BYTES {
        return Err(AppUpdateError::new(
            "invalid_listing",
            "release listing is too large",
        ));
    }
    let document = JsonParser::new(text)
        .parse()
        .map_err(|message| AppUpdateError::new("invalid_listing", message))?;
    let releases: Vec<&JsonValue> = match &document {
        JsonValue::Array(items) => items.iter().collect(),
        JsonValue::Object(_) => vec![&document],
        _ => {
            return Err(AppUpdateError::new(
                "invalid_listing",
                "release listing is not a JSON array or object",
            ))
        }
    };
    let mut listed = Vec::new();
    for release in releases {
        let object = release.as_object().ok_or_else(|| {
            AppUpdateError::new("invalid_listing", "release entry is not an object")
        })?;
        let flag = |key: &str| matches!(object_get(object, key), Some(JsonValue::Bool(true)));
        if flag("draft") {
            continue;
        }
        let Some(version) = object_get(object, "tag_name")
            .and_then(JsonValue::as_string)
            .and_then(|tag| tag.strip_prefix('v'))
            .and_then(ReleaseVersion::parse)
        else {
            continue;
        };
        listed.push(ListedRelease {
            version,
            prerelease: flag("prerelease"),
        });
    }
    Ok(listed)
}

/// The newest listed release newer than `current`, if any.
#[must_use]
pub fn newest_update<'a>(
    current: &ReleaseVersion,
    listed: &'a [ListedRelease],
    include_prereleases: bool,
) -> Option<&'a ListedRelease> {
    listed
        .iter()
        .filter(|release| include_prereleases || !release.prerelease)
        .filter(|release| &release.version > current)
        .max_by(|left, right| left.version.cmp(&right.version))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseArtifact {
    pub name: String,
    pub size: u64,
    pub sha256: HexDigest32,
}

/// The parts of a release manifest an update needs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseManifest {
    pub version: ReleaseVersion,
    pub channel: String,
    pub artifacts: Vec<ReleaseArtifact>,
}

impl ReleaseManifest {
    /// The installer an update runs: the online installer, which downloads
    /// the dictionaries only when they changed, or else the full one.
    #[must_use]
    pub fn installer(&self) -> Option<&ReleaseArtifact> {
        let prefix = format!(
            "fcitx5-windows-{}{}",
            self.version.as_str(),
            channel_suffix(&self.channel)
        );
        ["-online-installer.exe", "-setup.exe"]
            .iter()
            .find_map(|suffix| {
                let name = format!("{prefix}{suffix}");
                self.artifacts.iter().find(|artifact| artifact.name == name)
            })
            .filter(|artifact| artifact.size > 0 && artifact.size <= MAX_INSTALLER_BYTES)
    }
}

/// Parses a release manifest. Only call this on bytes whose signature was
/// verified, or in tests.
///
/// # Errors
///
/// Returns an error when the manifest is malformed or names another product.
pub fn parse_release_manifest(bytes: &[u8]) -> Result<ReleaseManifest, AppUpdateError> {
    let invalid = |message: &str| AppUpdateError::new("invalid_release_manifest", message);
    let text = std::str::from_utf8(bytes).map_err(|_| invalid("manifest is not UTF-8"))?;
    let document = JsonParser::new(text)
        .parse()
        .map_err(|error| invalid(&error))?;
    let object = document
        .as_object()
        .ok_or_else(|| invalid("manifest is not an object"))?;
    let string = |key: &str| object_get(object, key).and_then(JsonValue::as_string);
    if object_get(object, "format_version").and_then(JsonValue::as_number) != Some(1) {
        return Err(invalid("unsupported manifest format"));
    }
    if string("product") != Some(RELEASE_PRODUCT) {
        return Err(invalid("manifest names another product"));
    }
    let version = string("version")
        .and_then(ReleaseVersion::parse)
        .ok_or_else(|| invalid("manifest version is invalid"))?;
    let channel = string("channel")
        .filter(|channel| {
            !channel.is_empty()
                && channel.len() <= 32
                && channel.bytes().all(|byte| byte.is_ascii_lowercase())
        })
        .ok_or_else(|| invalid("manifest channel is invalid"))?
        .to_owned();
    let entries = object_get(object, "artifacts")
        .and_then(JsonValue::as_array)
        .filter(|entries| entries.len() <= MAX_ARTIFACTS)
        .ok_or_else(|| invalid("manifest artifacts are invalid"))?;
    let mut artifacts = Vec::with_capacity(entries.len());
    for entry in entries {
        let entry = entry
            .as_object()
            .ok_or_else(|| invalid("manifest artifact is not an object"))?;
        let name = object_get(entry, "name")
            .and_then(JsonValue::as_string)
            .filter(|name| is_safe_artifact_name(name))
            .ok_or_else(|| invalid("manifest artifact name is invalid"))?;
        let size = object_get(entry, "size")
            .and_then(JsonValue::as_number)
            .ok_or_else(|| invalid("manifest artifact size is invalid"))?;
        let sha256 = object_get(entry, "sha256")
            .and_then(JsonValue::as_string)
            .filter(|value| value.bytes().all(|byte| !byte.is_ascii_uppercase()))
            .and_then(|value| HexDigest32::parse(value).ok())
            .ok_or_else(|| invalid("manifest artifact hash is invalid"))?;
        artifacts.push(ReleaseArtifact {
            name: name.to_owned(),
            size,
            sha256,
        });
    }
    Ok(ReleaseManifest {
        version,
        channel,
        artifacts,
    })
}

fn is_safe_artifact_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_ARTIFACT_NAME_BYTES
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

/// Checks the dual official signature on a release manifest and returns it.
///
/// # Errors
///
/// Returns an error when either signature is missing or wrong, or the
/// manifest is malformed.
#[cfg(windows)]
pub fn verify_release_manifest(
    manifest_bytes: &[u8],
    signature_text: &str,
    trusted_keys: &[crate::TrustedKey],
) -> Result<ReleaseManifest, AppUpdateError> {
    use crate::{
        parse_signature_envelope, verify_signature_envelope, SignedObject, TrustAlgorithm,
    };
    let envelope = parse_signature_envelope(signature_text, SignedObject::ReleaseManifest)
        .map_err(|error| AppUpdateError::new("invalid_signature", error.to_string()))?;
    let key_id = envelope
        .signatures()
        .iter()
        .find(|entry| entry.algorithm() == &TrustAlgorithm::Mldsa65)
        .map(|entry| entry.key_id().clone())
        .ok_or_else(|| AppUpdateError::new("invalid_signature", "no ML-DSA-65 signature"))?;
    verify_signature_envelope(
        manifest_bytes,
        &envelope,
        trusted_keys,
        SignedObject::ReleaseManifest,
        &key_id,
    )
    .map_err(|error| AppUpdateError::new("invalid_signature", error.to_string()))?;
    parse_release_manifest(manifest_bytes)
}

/// The user's update choices, kept in `app-update.txt` in the data folder.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppUpdateSettings {
    /// Check daily, download in the background and install at sign-in.
    pub automatic: bool,
    /// Also take releases GitHub marks as pre-releases.
    pub include_prereleases: bool,
}

impl Default for AppUpdateSettings {
    fn default() -> Self {
        // Every release so far is a pre-release, so a stable-only default
        // would never update anyone.
        Self {
            automatic: true,
            include_prereleases: true,
        }
    }
}

/// What the last check found, kept in `app-update-state.txt`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AppUpdateState {
    /// Unix seconds of the last completed check.
    pub last_check: u64,
    /// The newest version the last check found, when newer than this one.
    pub available: Option<String>,
    /// Installer file name in the update folder, verified and ready.
    pub ready_file: Option<String>,
    /// Its SHA-256 from the signed manifest.
    pub ready_sha256: Option<String>,
    /// The last error, for display.
    pub last_error: Option<String>,
    /// Unix seconds of the last time an installer was started.
    pub last_install_attempt: u64,
    /// Unix seconds of the last notification about `available`.
    pub last_reminder: u64,
}

fn parse_lines(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim(), value.trim()))
}

fn parse_switch(value: &str) -> Option<bool> {
    match value {
        "on" | "true" | "1" => Some(true),
        "off" | "false" | "0" => Some(false),
        _ => None,
    }
}

fn switch_text(value: bool) -> &'static str {
    if value {
        "on"
    } else {
        "off"
    }
}

impl AppUpdateSettings {
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for (key, value) in parse_lines(text) {
            match (key, parse_switch(value)) {
                ("automatic", Some(value)) => settings.automatic = value,
                ("include_prereleases", Some(value)) => settings.include_prereleases = value,
                _ => {}
            }
        }
        settings
    }

    #[must_use]
    pub fn format(&self) -> String {
        format!(
            "automatic={}\ninclude_prereleases={}\n",
            switch_text(self.automatic),
            switch_text(self.include_prereleases)
        )
    }
}

fn clean_value(value: &str) -> Option<String> {
    let value: String = value
        .chars()
        .filter(|character| !character.is_control())
        .take(300)
        .collect();
    (!value.is_empty()).then_some(value)
}

impl AppUpdateState {
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut state = Self::default();
        for (key, value) in parse_lines(text) {
            match key {
                "last_check" => state.last_check = value.parse().unwrap_or(0),
                "last_install_attempt" => state.last_install_attempt = value.parse().unwrap_or(0),
                "last_reminder" => state.last_reminder = value.parse().unwrap_or(0),
                "available" => state.available = ReleaseVersion::parse(value).map(|_| value.into()),
                "ready_file" => {
                    state.ready_file = is_safe_artifact_name(value).then(|| value.to_owned())
                }
                "ready_sha256" => {
                    state.ready_sha256 = HexDigest32::parse(value).ok().map(|_| value.to_owned())
                }
                "last_error" => state.last_error = clean_value(value),
                _ => {}
            }
        }
        state
    }

    #[must_use]
    pub fn format(&self) -> String {
        let mut text = format!(
            "last_check={}\nlast_install_attempt={}\nlast_reminder={}\n",
            self.last_check, self.last_install_attempt, self.last_reminder
        );
        for (key, value) in [
            ("available", &self.available),
            ("ready_file", &self.ready_file),
            ("ready_sha256", &self.ready_sha256),
            ("last_error", &self.last_error),
        ] {
            if let Some(value) = value.as_deref().and_then(clean_value) {
                text.push_str(&format!("{key}={value}\n"));
            }
        }
        text
    }

    /// Whether an automatic run should check again at `now`.
    #[must_use]
    pub fn check_due(&self, now: u64) -> bool {
        // A clock set back must not stop checks for good.
        now < self.last_check || now - self.last_check >= CHECK_INTERVAL_SECONDS
    }

    /// Whether it is time to mention the downloaded update. Not soon after
    /// the user saw it or tried to install it.
    pub fn reminder_due(&self, now: u64) -> bool {
        let last = self.last_reminder.max(self.last_install_attempt);
        now < last || now - last >= REMINDER_INTERVAL_SECONDS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> ReleaseVersion {
        ReleaseVersion::parse(text).expect(text)
    }

    #[test]
    fn versions_follow_semantic_versioning_precedence() {
        let ordered = [
            "0.1.6",
            "0.1.7-alpha",
            "0.1.7-alpha.1",
            "0.1.7-alpha.beta",
            "0.1.7-beta.2",
            "0.1.7-beta.11",
            "0.1.7-rc.1",
            "0.1.7",
            "0.2.0",
            "1.0.0",
            "10.0.0",
        ];
        for pair in ordered.windows(2) {
            assert!(version(pair[0]) < version(pair[1]), "{pair:?}");
        }
        for invalid in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.2.x",
            "1.2.3-",
            "1.2.3-a..b",
        ] {
            assert!(ReleaseVersion::parse(invalid).is_none(), "{invalid}");
        }
    }

    const LISTING: &str = r#"[
      {"tag_name":"v0.1.8","draft":true,"prerelease":false,"assets":[]},
      {"tag_name":"v0.1.7","draft":false,"prerelease":true,"body":"修复 😀","assets":[{"id":1,"size":2}]},
      {"tag_name":"windows-20261201-1","draft":false,"prerelease":false},
      {"tag_name":"v0.1.6","draft":false,"prerelease":false,"author":null}
    ]"#;

    #[test]
    fn listing_skips_drafts_and_foreign_tags() {
        let listed = parse_release_listing(LISTING).unwrap();
        assert_eq!(
            listed,
            vec![
                ListedRelease {
                    version: version("0.1.7"),
                    prerelease: true
                },
                ListedRelease {
                    version: version("0.1.6"),
                    prerelease: false
                },
            ]
        );
        let single = parse_release_listing(r#"{"tag_name":"v0.2.0","prerelease":false}"#).unwrap();
        assert_eq!(single[0].version, version("0.2.0"));
        assert!(parse_release_listing("\"v0.1.0\"").is_err());
        assert!(parse_release_listing("[").is_err());
    }

    #[test]
    fn newest_update_respects_the_prerelease_choice() {
        let listed = parse_release_listing(LISTING).unwrap();
        let current = version("0.1.5");
        assert_eq!(
            newest_update(&current, &listed, true).map(|r| r.version.as_str()),
            Some("0.1.7")
        );
        assert_eq!(
            newest_update(&current, &listed, false).map(|r| r.version.as_str()),
            Some("0.1.6")
        );
        assert!(newest_update(&version("0.1.7"), &listed, true).is_none());
        assert!(newest_update(&version("0.2.0"), &listed, true).is_none());
    }

    fn manifest(channel: &str, names: &[&str]) -> String {
        let artifacts: Vec<String> = names
            .iter()
            .map(|name| {
                format!(
                    r#"{{"name":"{name}","size":11,"sha256":"{}"}}"#,
                    "ab".repeat(32)
                )
            })
            .collect();
        format!(
            r#"{{"format_version":1,"product":"fcitx5-windows-next","version":"0.1.7","channel":"{channel}","source_commit":"x","artifacts":[{}]}}"#,
            artifacts.join(",")
        )
    }

    #[test]
    fn installer_prefers_the_online_installer_of_the_channel() {
        let both = manifest(
            "stable",
            &[
                "fcitx5-windows-0.1.7-setup.exe",
                "fcitx5-windows-0.1.7-online-installer.exe",
            ],
        );
        let parsed = parse_release_manifest(both.as_bytes()).unwrap();
        assert_eq!(
            parsed.installer().unwrap().name,
            "fcitx5-windows-0.1.7-online-installer.exe"
        );
        let full = manifest("stable", &["fcitx5-windows-0.1.7-setup.exe"]);
        let parsed = parse_release_manifest(full.as_bytes()).unwrap();
        assert_eq!(
            parsed.installer().unwrap().name,
            "fcitx5-windows-0.1.7-setup.exe"
        );
        let beta = manifest("beta", &["fcitx5-windows-0.1.7-setup.exe"]);
        assert!(parse_release_manifest(beta.as_bytes())
            .unwrap()
            .installer()
            .is_none());
        let unsafe_name = manifest("stable", &["..\\\\x.exe"]);
        assert!(parse_release_manifest(unsafe_name.as_bytes()).is_err());
        let other = manifest("stable", &[]).replace("fcitx5-windows-next", "other");
        assert!(parse_release_manifest(other.as_bytes()).is_err());
    }

    #[test]
    fn settings_and_state_round_trip() {
        assert_eq!(AppUpdateSettings::parse(""), AppUpdateSettings::default());
        let settings = AppUpdateSettings {
            automatic: false,
            include_prereleases: false,
        };
        assert_eq!(AppUpdateSettings::parse(&settings.format()), settings);
        let state = AppUpdateState {
            last_check: 42,
            available: Some("0.1.7".into()),
            ready_file: Some("fcitx5-windows-0.1.7-online-installer.exe".into()),
            ready_sha256: Some("ab".repeat(32)),
            last_error: Some("network_error: offline".into()),
            last_install_attempt: 7,
            last_reminder: 8,
        };
        assert_eq!(AppUpdateState::parse(&state.format()), state);
        let hostile = AppUpdateState::parse("ready_file=..\\evil.exe\navailable=latest\n");
        assert_eq!(hostile.ready_file, None);
        assert_eq!(hostile.available, None);
        assert!(state.check_due(42 + CHECK_INTERVAL_SECONDS));
        assert!(!state.check_due(43));
        assert!(state.check_due(41));
        assert!(!state.reminder_due(9));
        assert!(state.reminder_due(8 + REMINDER_INTERVAL_SECONDS));
        let declined = AppUpdateState {
            last_install_attempt: 100,
            ..state
        };
        assert!(!declined.reminder_due(8 + REMINDER_INTERVAL_SECONDS));
    }

    #[cfg(windows)]
    #[test]
    fn the_published_v0_1_6_release_manifest_verifies_against_the_shipped_keyring() {
        let keyring = include_str!("../../../security/trusted-keys.template.json");
        let keys = crate::parse_trusted_keys(keyring).unwrap();
        let manifest = include_bytes!("../tests/fixtures/release-manifest-0.1.6.json.bin");
        let signature = include_str!("../tests/fixtures/release-manifest-0.1.6.sig.json.bin");
        let verified = verify_release_manifest(manifest, signature, &keys).unwrap();
        assert_eq!(verified.version.as_str(), "0.1.6");
        assert_eq!(verified.channel, "stable");
        assert_eq!(
            verified.installer().unwrap().name,
            "fcitx5-windows-0.1.6-setup.exe"
        );
        let mut tampered = manifest.to_vec();
        let position = tampered.iter().position(|byte| *byte == b'6').unwrap();
        tampered[position] = b'7';
        assert!(verify_release_manifest(&tampered, signature, &keys).is_err());
    }
}
