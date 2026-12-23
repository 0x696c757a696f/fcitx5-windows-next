#![forbid(unsafe_code)]

//! Keyrings, signatures and the repository index.

use super::*;

#[test]
fn trusted_keyring_v2_matches_cpp_pqc_schema() {
    let mldsa = vec![0x41; MLDSA65_PUBLIC_KEY_BYTES];
    let slhdsa = vec![0x42; SLHDSA_SHA2_128S_PUBLIC_KEY_BYTES];
    let keyring = keyring_v2(&mldsa, &slhdsa);
    let keys = parse_trusted_keys(&keyring).expect("valid PQC keyring should parse");

    assert_eq!(keys.len(), 3);
    assert_eq!(keys[0].id().as_str(), "official-2026-mldsa65");
    assert_eq!(keys[0].algorithm(), &TrustAlgorithm::Mldsa65);
    assert_eq!(keys[0].public_key().len(), MLDSA65_PUBLIC_KEY_BYTES);
    assert!(!keys[0].revoked());
    assert!(keys[1].revoked());
    assert_eq!(keys[2].algorithm(), &TrustAlgorithm::SlhdsaSha2_128s);

    let bad_mldsa_length = keyring.replacen(&base64_for_test(&mldsa), &base64_for_test(&slhdsa), 1);
    assert_keyring_error(&bad_mldsa_length);

    let duplicate = keyring.replace("official-2026-mldsa65-revoked", "official-2026-mldsa65");
    assert_keyring_error(&duplicate);

    let unsupported_required = keyring.replacen("\"mldsa65\"", "\"x25519\"", 1);
    assert_keyring_error(&unsupported_required);

    let ed25519 = ed25519_test_key_pair();
    let dual = keyring
        .replacen("[\"mldsa65\"]", "[\"mldsa65\",\"ed25519\"]", 1)
        .replacen(
            "\"keys\":[",
            &format!("\"keys\":[{},", ed25519_key_json(&ed25519)),
            1,
        );
    let keys = parse_trusted_keys(&dual).expect("dual-signature keyring should parse");
    assert_eq!(keys[0].id().as_str(), "official-2026-ed25519");
    assert_eq!(keys[0].algorithm(), &TrustAlgorithm::Ed25519);

    let policy_without_key = keyring.replacen("[\"mldsa65\"]", "[\"mldsa65\",\"ed25519\"]", 1);
    assert_keyring_error(&policy_without_key);

    let bad_ed25519 = dual.replacen(
        &base64_for_test(ed25519.pk.as_slice()),
        &base64_for_test(&[0x41; 31]),
        1,
    );
    assert_keyring_error(&bad_ed25519);
}

#[test]
fn ed25519_signature_verifies_only_the_signed_bytes() {
    let pair = ed25519_test_key_pair();
    let key = TrustedKey {
        id: PackageId::parse("official-2026-ed25519").expect("key id should parse"),
        algorithm: TrustAlgorithm::Ed25519,
        public_key: pair.pk.to_vec(),
        revoked: false,
    };
    let signature = pair.sk.sign(b"index", None);
    verify_ed25519_signature(b"index", signature.as_slice(), &key)
        .expect("Ed25519 signature should verify");
    assert_eq!(
        verify_ed25519_signature(b"indeX", signature.as_slice(), &key)
            .expect_err("tampered bytes should fail")
            .code(),
        "invalid_signature"
    );
    assert_eq!(
        verify_ed25519_signature(b"index", &signature.as_slice()[1..], &key)
            .expect_err("truncated signature should fail")
            .code(),
        "invalid_signature"
    );
    let revoked = TrustedKey {
        revoked: true,
        ..key.clone()
    };
    assert_eq!(
        verify_ed25519_signature(b"index", signature.as_slice(), &revoked)
            .expect_err("revoked key should fail")
            .code(),
        "revoked_key"
    );
}

#[test]
fn signature_envelope_v2_matches_cpp_schema() {
    let mldsa_signature = vec![0x43; 3309];
    let slhdsa_signature = vec![0x44; 7856];
    let index = signature_envelope(
        "repository-index",
        &[
            (
                "official-2026-mldsa65",
                "mldsa65",
                mldsa_signature.as_slice(),
            ),
            (
                "official-2026-slh-dsa-recovery",
                "slhdsa-sha2-128s",
                slhdsa_signature.as_slice(),
            ),
        ],
    );
    let parsed = parse_signature_envelope(&index, SignedObject::RepositoryIndex)
        .expect("repository index envelope should parse");
    assert_eq!(parsed.format_version(), 2);
    assert_eq!(parsed.signed_object(), &SignedObject::RepositoryIndex);
    assert_eq!(
        parsed.canonicalization(),
        SIGNATURE_ENVELOPE_CANONICALIZATION
    );
    assert_eq!(parsed.signatures().len(), 2);
    assert_eq!(parsed.signatures()[0].algorithm(), &TrustAlgorithm::Mldsa65);
    assert_eq!(parsed.signatures()[0].signature().len(), 3309);

    assert_signature_error(&index, SignedObject::PackageManifest);

    let manifest = signature_envelope(
        "package-manifest",
        &[(
            "official-2026-mldsa65",
            "mldsa65",
            mldsa_signature.as_slice(),
        )],
    );
    assert!(
        parse_signature_envelope(&manifest, SignedObject::PackageManifest).is_ok(),
        "package manifest envelope should parse"
    );

    let missing_mldsa = signature_envelope(
        "package-manifest",
        &[(
            "official-2026-slh-dsa-recovery",
            "slhdsa-sha2-128s",
            slhdsa_signature.as_slice(),
        )],
    );
    assert_signature_error(&missing_mldsa, SignedObject::PackageManifest);

    let unsupported = manifest.replacen("\"mldsa65\"", "\"x25519\"", 1);
    assert_signature_error(&unsupported, SignedObject::PackageManifest);

    let duplicate = index.replace("official-2026-slh-dsa-recovery", "official-2026-mldsa65");
    assert_signature_error(&duplicate, SignedObject::RepositoryIndex);

    let malformed = manifest.replace(&base64_for_test(&mldsa_signature), "not base64!");
    assert_signature_error(&malformed, SignedObject::PackageManifest);
}

#[test]
fn signature_envelope_v2_formatter_owns_canonical_release_shape() {
    let signature = vec![0x43; MLDSA65_SIGNATURE_BYTES];
    let formatted = format_signature_envelope_v2(
        SignedObject::RepositoryIndex,
        &[("official-2026-mldsa65", TrustAlgorithm::Mldsa65, &signature)],
    )
    .expect("release envelope should format");
    assert_eq!(
        formatted,
        format!(
            "{}\n",
            signature_envelope(
                "repository-index",
                &[("official-2026-mldsa65", "mldsa65", signature.as_slice())],
            )
        )
    );
    assert!(format_signature_envelope_v2(
        SignedObject::PackageManifest,
        &[(
            "official-2026-mldsa65",
            TrustAlgorithm::Mldsa65,
            &signature[..signature.len() - 1],
        )],
    )
    .is_err());

    let ed25519 = vec![0x45; ED25519_SIGNATURE_BYTES];
    let dual = format_signature_envelope_v2(
        SignedObject::ReleaseManifest,
        &[
            ("official-2026-mldsa65", TrustAlgorithm::Mldsa65, &signature),
            ("official-2026-ed25519", TrustAlgorithm::Ed25519, &ed25519),
        ],
    )
    .expect("dual envelope should format");
    let parsed = parse_signature_envelope(&dual, SignedObject::ReleaseManifest)
        .expect("dual envelope should parse");
    assert_eq!(parsed.signatures()[1].algorithm(), &TrustAlgorithm::Ed25519);
    assert!(format_signature_envelope_v2(
        SignedObject::ReleaseManifest,
        &[("official-2026-ed25519", TrustAlgorithm::Ed25519, &ed25519)],
    )
    .is_err());
    assert!(format_signature_envelope_v2(
        SignedObject::ReleaseManifest,
        &[
            ("official-2026-mldsa65", TrustAlgorithm::Mldsa65, &signature),
            (
                "official-2026-ed25519",
                TrustAlgorithm::Ed25519,
                &ed25519[1..]
            ),
        ],
    )
    .is_err());
}

#[cfg(windows)]
#[test]
fn repository_v2_rejects_stale_identity_freeze_and_mixed_targets() {
    const PACKAGE_SHA256: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let target_line = format!("fcitx5-rime\t1.0.0\t7\tx64\t{PACKAGE_SHA256}\n");
    let targets_sha256 = sha256_digest(target_line.as_bytes()).as_str().to_owned();
    let repository = |repository_id: &str,
                      channel: &str,
                      mirror_id: &str,
                      sequence: u64,
                      expires_at: &str,
                      target_count: u64,
                      target_digest: &str| {
        format!(
            "{{\"format_version\":1,\"repository_id\":\"{repository_id}\",\
                 \"channel\":\"{channel}\",\"mirror_id\":\"{mirror_id}\",\
                 \"sequence\":{sequence},\"generated_at\":\"2023-11-14T22:13:20Z\",\
                 \"expires_at\":\"{expires_at}\",\"key_id\":\"official-2026-mldsa65\",\
                 \"targets\":{{\"count\":{target_count},\"sha256\":\"{target_digest}\"}},\
                 \"packages\":[{{\"id\":\"fcitx5-rime\",\"title\":\"Rime\",\
                 \"summary\":\"Rime input engine\",\"version\":\"1.0.0\",\
                 \"release_sequence\":7,\"type\":\"addon\",\"architecture\":\"x64\",\
                 \"download_url\":\"https://packages.example.invalid/fcitx5-rime.fcpkg\",\
                 \"sha256\":\"{PACKAGE_SHA256}\",\"dependencies\":[]}}]}}"
        )
    };
    let policy = RepositoryVerificationPolicy::new(
        "fcitx5-windows-next",
        "stable",
        "official",
        1_700_000_100,
    );
    let valid = repository(
        "fcitx5-windows-next",
        "stable",
        "official",
        13,
        "2023-11-14T22:16:40Z",
        1,
        &targets_sha256,
    );
    let parsed = parse_repository_index_with_policy(&valid, &policy.for_refresh_after(12))
        .expect("fresh repository metadata should parse");
    assert_eq!(parsed.sequence(), 13);
    assert_eq!(parsed.targets_sha256().as_str(), targets_sha256);
    let cached =
        parse_repository_index_with_policy(&valid, &policy.for_cached(13, &targets_sha256))
            .expect("accepted cached metadata should parse");
    assert_eq!(cached.sequence(), 13);
    let expired_reference = repository(
        "fcitx5-windows-next",
        "stable",
        "official",
        13,
        "2023-11-14T22:14:59Z",
        1,
        &targets_sha256,
    );
    assert!(parse_repository_index_with_policy(&expired_reference, &policy).is_err());
    let refresh_reference =
        parse_repository_index_with_policy(&expired_reference, &policy.for_refresh_reference())
            .expect(
                "a signed expired cache must remain usable only as a refresh sequence reference",
            );
    assert_eq!(refresh_reference.sequence(), 13);
    let wrong_cached_targets = "b".repeat(64);
    assert_eq!(
        parse_repository_index_with_policy(&valid, &policy.for_cached(13, &wrong_cached_targets),)
            .expect_err("cached target mix-and-match must fail")
            .code(),
        "invalid_repository"
    );

    let cases = [
        (
            repository(
                "other-repository",
                "stable",
                "official",
                13,
                "2023-11-14T22:16:40Z",
                1,
                &targets_sha256,
            ),
            policy.for_refresh_after(12),
            "repository identity mismatch",
        ),
        (
            repository(
                "fcitx5-windows-next",
                "beta",
                "official",
                13,
                "2023-11-14T22:16:40Z",
                1,
                &targets_sha256,
            ),
            policy.for_refresh_after(12),
            "channel mismatch",
        ),
        (
            repository(
                "fcitx5-windows-next",
                "stable",
                "untrusted-mirror",
                13,
                "2023-11-14T22:16:40Z",
                1,
                &targets_sha256,
            ),
            policy.for_refresh_after(12),
            "mirror identity mismatch",
        ),
        (
            repository(
                "fcitx5-windows-next",
                "stable",
                "official",
                13,
                "2023-11-14T22:14:59Z",
                1,
                &targets_sha256,
            ),
            policy.for_refresh_after(12),
            "expired metadata",
        ),
        (
            repository(
                "fcitx5-windows-next",
                "stable",
                "official",
                13,
                "2023-11-29T22:13:20Z",
                1,
                &targets_sha256,
            ),
            policy.for_refresh_after(12),
            "metadata validity window too long",
        ),
        (
            repository(
                "fcitx5-windows-next",
                "stable",
                "official",
                13,
                "2023-11-14T22:15:00Z",
                1,
                &targets_sha256,
            ),
            policy.for_refresh_after(12),
            "metadata expiry boundary",
        ),
        (
            repository(
                "fcitx5-windows-next",
                "stable",
                "official",
                13,
                "2023-11-14T22:16:40Z",
                1,
                &targets_sha256,
            )
            .replacen("2023-11-14T22:13:20Z", "2023-11-14T22:15:01Z", 1),
            policy.for_refresh_after(12),
            "future generated metadata",
        ),
        (
            repository(
                "fcitx5-windows-next",
                "stable",
                "official",
                12,
                "2023-11-14T22:16:40Z",
                1,
                &targets_sha256,
            ),
            policy.for_refresh_after(12),
            "frozen metadata",
        ),
        (
            repository(
                "fcitx5-windows-next",
                "stable",
                "official",
                11,
                "2023-11-14T22:16:40Z",
                1,
                &targets_sha256,
            ),
            policy.for_refresh_after(12),
            "rollback metadata",
        ),
        (
            repository(
                "fcitx5-windows-next",
                "stable",
                "official",
                13,
                "2023-11-14T22:16:40Z",
                2,
                &targets_sha256,
            ),
            policy.for_refresh_after(12),
            "incomplete targets",
        ),
        (
            repository(
                "fcitx5-windows-next",
                "stable",
                "official",
                13,
                "2023-11-14T22:16:40Z",
                1,
                &"b".repeat(64),
            ),
            policy.for_refresh_after(12),
            "mixed targets",
        ),
    ];
    for (index, context, name) in cases {
        assert_eq!(
            parse_repository_index_with_policy(&index, &context)
                .expect_err(name)
                .code(),
            "invalid_repository",
            "{name} must fail closed"
        );
    }
}

#[cfg(windows)]
#[test]
fn repository_v1_index_is_not_an_accepted_protocol_path() {
    let policy = RepositoryVerificationPolicy::new(
        "fcitx5-windows-next",
        "stable",
        "official",
        1_700_000_100,
    );
    let repository = r#"{"format_version":1,"channel":"stable","generated_at":"2023-11-14T22:13:20Z","key_id":"release-2026","packages":[]}"#;
    assert_eq!(
        parse_repository_index_with_policy(repository, &policy)
            .expect_err("legacy repository index must fail closed")
            .code(),
        "invalid_repository"
    );
}

#[cfg(windows)]
#[test]
fn repository_sequence_state_matches_cpp_semantics() {
    let temp = std::env::temp_dir().join(format!(
        "fcitx5-package-core-sequence-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).expect("fixture temp should create");

    let missing = read_repository_sequence_state(&temp, "stable");
    assert!(!missing.present && !missing.valid && missing.maximum == 0);

    let sequence_path = temp.join("repository/sequence-stable.json");
    std::fs::create_dir_all(
        sequence_path
            .parent()
            .expect("sequence parent should exist"),
    )
    .expect("sequence parent should create");
    std::fs::write(
        &sequence_path,
        b"format_version=1\nchannel=stable\nmax_release_sequence=8",
    )
    .expect("truncated sequence should write");
    let truncated = read_repository_sequence_state(&temp, "stable");
    assert!(truncated.present && !truncated.valid && truncated.maximum == 0);

    std::fs::write(
        &sequence_path,
        b"format_version=1\nchannel=stable\nmax_release_sequence=not-a-number\n",
    )
    .expect("corrupt sequence should write");
    let corrupt = read_repository_sequence_state(&temp, "stable");
    assert!(corrupt.present && !corrupt.valid && corrupt.maximum == 0);

    write_repository_sequence_state(&temp, "stable", 9)
        .expect("sequence state should publish atomically");
    let repaired = read_repository_sequence_state(&temp, "stable");
    assert!(repaired.present && repaired.valid && repaired.maximum == 9);
    assert_eq!(
        std::fs::read_to_string(&sequence_path).expect("sequence file should read"),
        "format_version=1\nchannel=stable\nmax_release_sequence=9\n"
    );

    let _ = std::fs::remove_dir_all(&temp);
}

#[cfg(windows)]
#[test]
fn repository_index_v2_matches_cpp_schema() {
    let Some(signer) = pqc_fixture_signer_path() else {
        eprintln!("skipping repository v2 Rust verification fixture: signer binary not built");
        return;
    };
    let temp = std::env::temp_dir().join(format!(
        "fcitx5-package-core-repository-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).expect("fixture temp should create");
    let repository = repository_v2(
        "fcitx5-windows-next",
        "stable",
        "official",
        1,
        "2026-08-31T00:00:00Z",
    );
    let repository_path = temp.join("repository.json");
    let signature_path = temp.join("repository.sig.json");
    let keyring_path = temp.join("trusted-keys.json");
    std::fs::write(&repository_path, &repository).expect("repository should write");
    let output = std::process::Command::new(&signer)
        .arg("--sign")
        .arg("repository-index")
        .arg(&repository_path)
        .arg(&signature_path)
        .arg(&keyring_path)
        .arg("official-2026-mldsa65")
        .output()
        .expect("fixture signer should run");
    assert!(
        output.status.success(),
        "fixture signer failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let keyring = std::fs::read_to_string(&keyring_path).expect("keyring should read");
    let keys = parse_trusted_keys(&keyring).expect("fixture keyring should parse");
    let envelope_text =
        std::fs::read_to_string(&signature_path).expect("signature envelope should read");
    let envelope = parse_signature_envelope(&envelope_text, SignedObject::RepositoryIndex)
        .expect("fixture repository envelope should parse");
    let policy = RepositoryVerificationPolicy::new(
        "fcitx5-windows-next",
        "stable",
        "official",
        1_787_616_000,
    );
    let parsed = verify_repository_index_envelope_with_policy(
        repository.as_bytes(),
        &envelope,
        &keys,
        &policy,
    )
    .expect("repository v2 should verify");
    assert_eq!(parsed.repository_id(), "fcitx5-windows-next");
    assert_eq!(parsed.mirror_id(), "official");
    assert_eq!(parsed.sequence(), 1);
    assert_eq!(parsed.expires_at(), "2026-08-31T00:00:00Z");
    assert_eq!(parsed.key_id(), "official-2026-mldsa65");
    assert!(find_repository_package(&parsed, "fcitx5-rime", "x64").is_some());

    let tampered = repository.replace("\"Rime\"", "\"Rime X\"");
    assert_eq!(
        verify_repository_index_envelope_with_policy(
            tampered.as_bytes(),
            &envelope,
            &keys,
            &policy
        )
        .expect_err("tampered repository should fail")
        .code(),
        "invalid_signature"
    );
    let mut revoked_keys = keys.clone();
    revoked_keys[0].revoked = true;
    assert_eq!(
        verify_repository_index_envelope_with_policy(
            repository.as_bytes(),
            &envelope,
            &revoked_keys,
            &policy
        )
        .expect_err("revoked repository key should fail")
        .code(),
        "revoked_key"
    );
    assert_eq!(
        verify_repository_index_envelope_with_policy(
            repository.as_bytes(),
            &envelope,
            &[],
            &policy
        )
        .expect_err("untrusted repository key should fail")
        .code(),
        "untrusted_key"
    );

    let ed25519 = ed25519_test_key_pair();
    let mut dual_keys = keys.clone();
    dual_keys.push(TrustedKey {
        id: PackageId::parse("official-2026-ed25519").expect("key id should parse"),
        algorithm: TrustAlgorithm::Ed25519,
        public_key: ed25519.pk.to_vec(),
        revoked: false,
    });
    assert_eq!(
        verify_repository_index_envelope_with_policy(
            repository.as_bytes(),
            &envelope,
            &dual_keys,
            &policy
        )
        .expect_err("a keyring with an Ed25519 key should require its signature")
        .code(),
        "invalid_signature"
    );
    let mldsa_signature = envelope.signatures()[0].signature().to_vec();
    let dual_envelope = |signed: &[u8]| {
        let ed25519_signature = ed25519.sk.sign(signed, None);
        let text = format_signature_envelope_v2(
            SignedObject::RepositoryIndex,
            &[
                (
                    "official-2026-mldsa65",
                    TrustAlgorithm::Mldsa65,
                    &mldsa_signature,
                ),
                (
                    "official-2026-ed25519",
                    TrustAlgorithm::Ed25519,
                    ed25519_signature.as_slice(),
                ),
            ],
        )
        .expect("dual envelope should format");
        parse_signature_envelope(&text, SignedObject::RepositoryIndex)
            .expect("dual envelope should parse")
    };
    verify_repository_index_envelope_with_policy(
        repository.as_bytes(),
        &dual_envelope(repository.as_bytes()),
        &dual_keys,
        &policy,
    )
    .expect("dual-signed repository should verify");
    assert_eq!(
        verify_repository_index_envelope_with_policy(
            repository.as_bytes(),
            &dual_envelope(b"other bytes"),
            &dual_keys,
            &policy
        )
        .expect_err("an Ed25519 signature over other bytes should fail")
        .code(),
        "invalid_signature"
    );
    let mut revoked_ed25519 = dual_keys.clone();
    revoked_ed25519.last_mut().expect("Ed25519 key").revoked = true;
    assert_eq!(
        verify_repository_index_envelope_with_policy(
            repository.as_bytes(),
            &dual_envelope(repository.as_bytes()),
            &revoked_ed25519,
            &policy
        )
        .expect_err("a revoked Ed25519 key should fail closed")
        .code(),
        "revoked_key"
    );
    let mut beta_text = repository.clone();
    beta_text = beta_text.replace("\"channel\":\"stable\"", "\"channel\":\"beta\"");
    let beta_path = temp.join("repository-beta.json");
    std::fs::write(&beta_path, beta_text.as_bytes()).expect("beta repository should write");
    let beta_signature = std::process::Command::new(&signer)
        .arg("--sign")
        .arg("repository-index")
        .arg(&beta_path)
        .arg(&signature_path)
        .arg(&keyring_path)
        .arg("official-2026-mldsa65")
        .output()
        .expect("fixture signer should run");
    assert!(beta_signature.status.success(), "fixture signer failed");
    let beta_envelope_text =
        std::fs::read_to_string(&signature_path).expect("signature envelope should read");
    let beta_envelope =
        parse_signature_envelope(&beta_envelope_text, SignedObject::RepositoryIndex)
            .expect("fixture repository envelope should parse");
    assert_eq!(
        verify_repository_index_envelope_with_policy(
            beta_text.as_bytes(),
            &beta_envelope,
            &keys,
            &policy
        )
        .expect_err("wrong channel should fail")
        .code(),
        "invalid_repository"
    );
    let _ = std::fs::remove_dir_all(&temp);
}

#[cfg(windows)]
#[test]
fn mldsa65_signature_verification_matches_cpp_fixture() {
    let Some(signer) = pqc_fixture_signer_path() else {
        eprintln!("skipping ML-DSA Rust verification fixture: signer binary not built");
        return;
    };
    let key_id =
        PackageId::parse("official-test-2026-mldsa65").expect("fixture key id should parse");
    let temp =
        std::env::temp_dir().join(format!("fcitx5-package-core-mldsa-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).expect("fixture temp should create");
    let object_path = temp.join("manifest.json");
    let signature_path = temp.join("manifest.sig.json");
    let keyring_path = temp.join("trusted-keys.json");
    let object =
        br#"{"format_version":2,"id":"fcitx5-rime","key_id":"official-test-2026-mldsa65"}"#;
    std::fs::write(&object_path, object).expect("fixture object should write");
    let output = std::process::Command::new(&signer)
        .arg("--sign")
        .arg("package-manifest")
        .arg(&object_path)
        .arg(&signature_path)
        .arg(&keyring_path)
        .arg(key_id.as_str())
        .output()
        .expect("fixture signer should run");
    assert!(
        output.status.success(),
        "fixture signer failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let keyring = std::fs::read_to_string(&keyring_path).expect("keyring should read");
    let mut keys = parse_trusted_keys(&keyring).expect("fixture keyring should parse");
    let envelope_text =
        std::fs::read_to_string(&signature_path).expect("signature envelope should read");
    let envelope = parse_signature_envelope(&envelope_text, SignedObject::PackageManifest)
        .expect("fixture envelope should parse");
    verify_signature_envelope(
        object,
        &envelope,
        &keys,
        SignedObject::PackageManifest,
        &key_id,
    )
    .expect("fixture ML-DSA signature should verify");
    assert_eq!(
        verify_signature_envelope(
            b"tampered",
            &envelope,
            &keys,
            SignedObject::PackageManifest,
            &key_id,
        )
        .expect_err("tampered object should fail")
        .code(),
        "invalid_signature"
    );
    keys[0].revoked = true;
    assert_eq!(
        verify_signature_envelope(
            object,
            &envelope,
            &keys,
            SignedObject::PackageManifest,
            &key_id,
        )
        .expect_err("revoked key should fail")
        .code(),
        "revoked_key"
    );
    assert_eq!(
        verify_signature_envelope(
            object,
            &envelope,
            &[],
            SignedObject::PackageManifest,
            &key_id,
        )
        .expect_err("untrusted key should fail")
        .code(),
        "untrusted_key"
    );
    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn dependency_resolution_matches_cpp_exact_ordering() {
    let rime = parse_manifest(&manifest_v1("fcitx5-rime", "1.0.0", &"a".repeat(64), 12))
        .expect("rime manifest should parse");
    let schema = parse_manifest(&manifest_v1_with_dependencies_for(
        "rime-schema-luna",
        "1.0.0",
        &"b".repeat(64),
        12,
        "[{\"id\":\"fcitx5-rime\",\"version\":\"1.0.0\"}]",
    ))
    .expect("schema manifest should parse");
    let order = resolve_exact_dependencies(&[schema.clone(), rime.clone()], &["rime-schema-luna"])
        .expect("dependency resolution should succeed");
    assert_eq!(order, vec!["fcitx5-rime", "rime-schema-luna"]);

    let missing_version = parse_manifest(&manifest_v1_with_dependencies_for(
        "rime-schema-luna",
        "1.0.0",
        &"b".repeat(64),
        12,
        "[{\"id\":\"fcitx5-rime\",\"version\":\"2.0.0\"}]",
    ))
    .expect("schema manifest should parse");
    assert_resolution_error(&[missing_version, rime.clone()], &["rime-schema-luna"]);
    assert_resolution_error(&[rime.clone(), rime.clone()], &["fcitx5-rime"]);

    let cycle_a = parse_manifest(&manifest_v1_with_dependencies_for(
        "cycle-a",
        "1.0.0",
        &"c".repeat(64),
        12,
        "[{\"id\":\"cycle-b\",\"version\":\"1.0.0\"}]",
    ))
    .expect("cycle manifest should parse");
    let cycle_b = parse_manifest(&manifest_v1_with_dependencies_for(
        "cycle-b",
        "1.0.0",
        &"d".repeat(64),
        12,
        "[{\"id\":\"cycle-a\",\"version\":\"1.0.0\"}]",
    ))
    .expect("cycle manifest should parse");
    assert_resolution_error(&[cycle_a, cycle_b], &["cycle-a"]);
}
