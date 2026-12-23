#![forbid(unsafe_code)]

//! Trusted keys, signature envelopes and signature verification.

use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TrustAlgorithm {
    Rsa2048Sha256,
    Mldsa65,
    SlhdsaSha2_128s,
    Ed25519,
}

impl TrustAlgorithm {
    pub(super) fn parse_for_keyring(
        value: &str,
        format_version: u64,
    ) -> Result<Self, KeyringError> {
        match value {
            "rsa-2048-sha256" => Ok(Self::Rsa2048Sha256),
            "mldsa65" if format_version == 2 => Ok(Self::Mldsa65),
            "slhdsa-sha2-128s" if format_version == 2 => Ok(Self::SlhdsaSha2_128s),
            "ed25519" if format_version == 2 => Ok(Self::Ed25519),
            _ => Err(keyring_error("trusted key algorithm is unsupported")),
        }
    }

    pub(super) fn parse_for_signature(value: &str) -> Result<Self, SignatureEnvelopeError> {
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
    pub(super) id: PackageId,
    pub(super) algorithm: TrustAlgorithm,
    pub(super) public_key: Vec<u8>,
    pub(super) revoked: bool,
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
    pub(super) code: &'static str,
    pub(super) message: String,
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

pub(super) fn validate_keyring_policy(policy: &[(String, JsonValue)]) -> Result<(), KeyringError> {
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

pub(super) fn validate_non_empty_bounded_array(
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

pub(super) fn validate_public_key(
    algorithm: &TrustAlgorithm,
    public_key: &[u8],
) -> Result<(), KeyringError> {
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

pub(super) fn keyring_error(message: impl Into<String>) -> KeyringError {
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
    pub(super) fn parse(value: &str) -> Option<Self> {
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
    pub(super) key_id: PackageId,
    pub(super) algorithm: TrustAlgorithm,
    pub(super) signature: Vec<u8>,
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
    pub(super) format_version: u64,
    pub(super) signed_object: SignedObject,
    pub(super) canonicalization: String,
    pub(super) signatures: Vec<SignatureEnvelopeEntry>,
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
    pub(super) code: &'static str,
    pub(super) message: String,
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

pub(super) fn require_signature_string(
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

pub(super) fn signature_error(message: impl Into<String>) -> SignatureEnvelopeError {
    SignatureEnvelopeError {
        code: "invalid_signature",
        message: message.into(),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SignatureVerificationError {
    pub(super) code: &'static str,
    pub(super) message: String,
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
pub(super) fn verify_required_ed25519(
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

pub(super) fn signature_verification_error(
    code: &'static str,
    message: impl Into<String>,
) -> SignatureVerificationError {
    SignatureVerificationError {
        code,
        message: message.into(),
    }
}
