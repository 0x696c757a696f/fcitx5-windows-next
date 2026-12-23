#![forbid(unsafe_code)]

//! Payloads, archives, activation and the lockfile.

use super::*;

#[test]
fn payload_inventory_matches_cpp_declared_file_contract() {
    let manifest = parse_manifest(&manifest_v1("fcitx5-rime", "1.0.0", &"a".repeat(64), 12))
        .expect("manifest should parse");
    let declared = PayloadEntry::new(
        SafeRelativePackagePath::parse("bin/addon.dll").expect("path should parse"),
        12,
    );
    assert!(verify_payload_inventory(&manifest, std::slice::from_ref(&declared)).is_ok());

    let missing: [PayloadEntry; 0] = [];
    assert_payload_error(&manifest, &missing);
    let wrong_size = PayloadEntry::new(
        SafeRelativePackagePath::parse("bin/addon.dll").expect("path should parse"),
        13,
    );
    assert_payload_error(&manifest, &[wrong_size]);
    let extra = PayloadEntry::new(
        SafeRelativePackagePath::parse("bin/extra.dll").expect("path should parse"),
        12,
    );
    assert_payload_error(&manifest, &[declared.clone(), extra]);
    let case_variant = PayloadEntry::new(
        SafeRelativePackagePath::parse("BIN/ADDON.DLL").expect("path should parse"),
        12,
    );
    assert_payload_error(&manifest, &[declared, case_variant]);
}

#[test]
fn payload_digest_matching_keeps_cpp_v1_v2_hash_semantics() {
    let manifest_v1 = parse_manifest(&manifest_v1("fcitx5-rime", "1.0.0", &"a".repeat(64), 12))
        .expect("manifest should parse");
    let v1_observed = PayloadDigestEntry::new(
        SafeRelativePackagePath::parse("bin/addon.dll").expect("path should parse"),
        12,
        None,
        Some(HexDigest32::parse(&"a".repeat(64)).expect("hash should parse")),
    );
    assert!(verify_payload_digests(&manifest_v1, &[v1_observed]).is_ok());
    let v1_bad = PayloadDigestEntry::new(
        SafeRelativePackagePath::parse("bin/addon.dll").expect("path should parse"),
        12,
        None,
        Some(HexDigest32::parse(&"b".repeat(64)).expect("hash should parse")),
    );
    assert_payload_digest_error(&manifest_v1, &[v1_bad]);

    let manifest_v2 = parse_manifest(&manifest_v2(
        "fcitx5-rime",
        "2.0.0",
        &"c".repeat(64),
        12,
        "official-2026-mldsa65",
        Some(&"d".repeat(64)),
    ))
    .expect("manifest should parse");
    let v2_observed = PayloadDigestEntry::new(
        SafeRelativePackagePath::parse("bin/addon.dll").expect("path should parse"),
        12,
        Some(HexDigest32::parse(&"c".repeat(64)).expect("hash should parse")),
        Some(HexDigest32::parse(&"d".repeat(64)).expect("hash should parse")),
    );
    assert!(verify_payload_digests(&manifest_v2, &[v2_observed]).is_ok());
    let v2_bad_blake3 = PayloadDigestEntry::new(
        SafeRelativePackagePath::parse("bin/addon.dll").expect("path should parse"),
        12,
        Some(HexDigest32::parse(&"e".repeat(64)).expect("hash should parse")),
        Some(HexDigest32::parse(&"d".repeat(64)).expect("hash should parse")),
    );
    assert_payload_digest_error(&manifest_v2, &[v2_bad_blake3]);
    let v2_bad_sha = PayloadDigestEntry::new(
        SafeRelativePackagePath::parse("bin/addon.dll").expect("path should parse"),
        12,
        Some(HexDigest32::parse(&"c".repeat(64)).expect("hash should parse")),
        Some(HexDigest32::parse(&"e".repeat(64)).expect("hash should parse")),
    );
    assert_payload_digest_error(&manifest_v2, &[v2_bad_sha]);
}

#[test]
fn payload_sha256_bytes_are_hashed_before_matching_manifest() {
    let hello_sha256 = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    let manifest_v1 = parse_manifest(&manifest_v1("fcitx5-rime", "1.0.0", hello_sha256, 5))
        .expect("manifest should parse");
    let observed = PayloadBytesEntry::new(
        SafeRelativePackagePath::parse("bin/addon.dll").expect("path should parse"),
        b"hello".to_vec(),
    );
    verify_payload_bytes(&manifest_v1, &[observed])
        .expect("v1 payload bytes should hash to manifest SHA-256");

    let hello_blake3 = blake3_digest(b"hello").as_str().to_owned();
    let manifest_v2_with_sha = parse_manifest(&manifest_v2(
        "fcitx5-rime",
        "1.0.0",
        &hello_blake3,
        5,
        "official-2026-mldsa65",
        Some(hello_sha256),
    ))
    .expect("manifest should parse");
    let observed = PayloadBytesEntry::new(
        SafeRelativePackagePath::parse("bin/addon.dll").expect("path should parse"),
        b"hello".to_vec(),
    );
    verify_payload_bytes(&manifest_v2_with_sha, std::slice::from_ref(&observed))
        .expect("v2 payload bytes should hash to manifest BLAKE3 and SHA-256");
    let manifest_v2_without_sha = parse_manifest(&manifest_v2(
        "fcitx5-rime",
        "1.0.0",
        &hello_blake3,
        5,
        "official-2026-mldsa65",
        None,
    ))
    .expect("manifest should parse");
    verify_payload_bytes(&manifest_v2_without_sha, &[observed])
        .expect("v2 payload bytes should accept required BLAKE3 without optional SHA-256");

    let wrong = PayloadBytesEntry::new(
        SafeRelativePackagePath::parse("bin/addon.dll").expect("path should parse"),
        b"HELLO".to_vec(),
    );
    assert_payload_digest_error_for_bytes(&manifest_v1, &[wrong]);
}

#[test]
fn lockfile_parser_matches_cpp_lifecycle_schema() {
    let lockfile = format!(
        "{{\"format_version\":1,\"packages\":[\
             {{\"id\":\"fcitx5-rime\",\"version\":\"1.0.0\",\
             \"manifest_sha256\":\"{}\",\"state\":\"installed\"}},\
             {{\"id\":\"rime-schema-luna\",\"version\":\"1.0.0\",\
             \"manifest_sha256\":\"{}\",\"state\":\"pending_remove\"}}]}}",
        "a".repeat(64),
        "b".repeat(64)
    );
    let entries = parse_lockfile(&lockfile).expect("valid lockfile should parse");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].id().as_str(), "fcitx5-rime");
    assert_eq!(entries[0].version(), "1.0.0");
    assert_eq!(entries[0].manifest_sha256().as_str(), &"a".repeat(64));
    assert_eq!(entries[0].state(), &PackageLifecycleState::Installed);
    assert_eq!(entries[1].state().as_str(), "pending_remove");

    assert_lockfile_error(&lockfile.replace("\"format_version\":1", "\"format_version\":2"));
    assert_lockfile_error(&lockfile.replace("\"installed\"", "\"unknown\""));
    assert_lockfile_error(&lockfile.replace(&"a".repeat(64), "not-a-digest"));
    assert_lockfile_error(&lockfile.replace("rime-schema-luna", "fcitx5-rime"));
    assert_lockfile_error(
        &lockfile.replace("\"version\":\"1.0.0\"", "\"version\":\"bad version\""),
    );
}

#[test]
fn archive_inventory_matches_cpp_payload_entry_policy() {
    let manifest = parse_manifest(&manifest_v2(
        "fcitx5-rime",
        "1.0.0",
        &"a".repeat(64),
        12,
        "official-test-2026-mldsa65",
        None,
    ))
    .expect("manifest should parse");
    let valid = [
        ArchiveEntry::file("manifest.json", 100),
        ArchiveEntry::file("manifest.sig.json", 64),
        ArchiveEntry::file("payload/bin/addon.dll", 12),
    ];
    assert!(validate_archive_inventory(&manifest, &valid).is_ok());

    assert_archive_error(
        "invalid_archive",
        &manifest,
        &[
            ArchiveEntry::file("manifest.json", 100),
            ArchiveEntry::file("manifest.sig.json", 64),
        ],
    );
    assert_archive_error(
        "unsafe_archive_path",
        &manifest,
        &[
            ArchiveEntry::file("manifest.json", 100),
            ArchiveEntry::file("manifest.sig.json", 64),
            ArchiveEntry::file("payload/bin/addon.dll", 12),
            ArchiveEntry::file("payload/../escape.dll", 6),
        ],
    );
    assert_archive_error(
        "unsafe_archive_path",
        &manifest,
        &[
            ArchiveEntry::file("manifest.json", 100),
            ArchiveEntry::file("manifest.sig.json", 64),
            ArchiveEntry::file("payload/bin/addon.dll", 12),
            ArchiveEntry::file("payload/BIN/ADDON.DLL", 12),
        ],
    );
    assert_archive_error(
        "invalid_archive",
        &manifest,
        &[
            ArchiveEntry::file("manifest.json", 100),
            ArchiveEntry::file("manifest.sig.json", 64),
            ArchiveEntry::file("payload/bin/addon.dll", 12),
            ArchiveEntry::file("payload/bin/extra.dll", 12),
        ],
    );
    assert_archive_error(
        "payload_mismatch",
        &manifest,
        &[
            ArchiveEntry::file("manifest.json", 100),
            ArchiveEntry::file("manifest.sig.json", 64),
            ArchiveEntry::file("payload/bin/addon.dll", 13),
        ],
    );
    assert_archive_error(
        "invalid_archive",
        &manifest,
        &[
            ArchiveEntry::file("manifest.json", 100),
            ArchiveEntry::file("manifest.sig.json", 64),
            ArchiveEntry::file("payload/bin/addon.dll", 12).with_unix_symlink(),
        ],
    );
}

#[cfg(windows)]
#[test]
fn payload_staging_matches_cpp_filesystem_adapter_policy() {
    let hello_blake3 = blake3_digest(b"hello");
    let hello_sha256 = sha256_digest(b"hello");
    let manifest = parse_manifest(&manifest_v2(
        "fcitx5-rime",
        "1.0.0",
        hello_blake3.as_str(),
        5,
        "official-2026-mldsa65",
        Some(hello_sha256.as_str()),
    ))
    .expect("manifest should parse");
    let temp =
        std::env::temp_dir().join(format!("fcitx5-package-core-stage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(temp.join("payload/bin")).expect("payload root should create");
    std::fs::write(temp.join("payload/bin/addon.dll"), b"hello")
        .expect("payload file should write");
    verify_payload_root(&manifest, temp.join("payload")).expect("payload root should verify");
    let install_root = temp.join("install");
    let staged = stage_verified_payload_tree(
        &manifest,
        br#"{"format_version":2,"id":"fcitx5-rime"}"#,
        temp.join("payload"),
        &install_root,
        "tx-one",
        "manifest.sig.json",
        b"signature",
    )
    .expect("payload should stage");
    assert!(staged.join("payload/bin/addon.dll").exists());
    assert!(staged.join("manifest.json").exists());
    assert!(staged.join("manifest.sig.json").exists());
    std::fs::write(temp.join("payload/bin/undeclared.dll"), b"oops")
        .expect("undeclared file should write");
    assert_eq!(
        verify_payload_root(&manifest, temp.join("payload"))
            .expect_err("undeclared file should fail")
            .code(),
        "payload_mismatch"
    );
    let _ = std::fs::remove_dir_all(&temp);
}

#[cfg(windows)]
#[test]
fn archive_zip_staging_matches_cpp_extraction_policy() {
    let hello_blake3 = blake3_digest(b"hello");
    let hello_sha256 = sha256_digest(b"hello");
    let manifest_text = manifest_v2(
        "fcitx5-rime",
        "1.0.0",
        hello_blake3.as_str(),
        5,
        "official-test-2026-mldsa65",
        Some(hello_sha256.as_str()),
    );
    let temp = std::env::temp_dir().join(format!("fcitx5-package-core-zip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).expect("temp should create");
    let Some((trusted, signature)) =
        signed_package_manifest_fixture(&temp, "valid", &manifest_text)
    else {
        eprintln!("skipping v2 archive staging fixture: signer binary not built");
        return;
    };
    let valid_archive = temp.join("valid.fcpkg");
    write_store_zip_for_test(
        &valid_archive,
        &[
            ("manifest.json", manifest_text.as_bytes()),
            ("manifest.sig.json", &signature),
            ("payload/bin/addon.dll", b"hello"),
        ],
    );
    let install_root = temp.join("install");
    let staged = stage_validated_archive_zip(&valid_archive, &install_root, "tx-zip", &trusted)
        .expect("ZIP archive should stage");
    assert_eq!(
        std::fs::read(staged.join("payload/bin/addon.dll")).expect("payload should read"),
        b"hello"
    );
    assert!(staged.join("manifest.json").exists());
    assert!(staged.join("manifest.sig.json").exists());

    let traversal_archive = temp.join("traversal.fcpkg");
    write_store_zip_for_test(
        &traversal_archive,
        &[
            ("manifest.json", manifest_text.as_bytes()),
            ("manifest.sig.json", &signature),
            ("payload/bin/addon.dll", b"hello"),
            ("payload/../escape.dll", b"escape"),
        ],
    );
    assert_eq!(
        stage_validated_archive_zip(&traversal_archive, &install_root, "tx-traversal", &trusted,)
            .expect_err("traversal archive should fail")
            .code(),
        "unsafe_archive_path"
    );

    let collision_archive = temp.join("collision.fcpkg");
    write_store_zip_for_test(
        &collision_archive,
        &[
            ("manifest.json", manifest_text.as_bytes()),
            ("manifest.sig.json", &signature),
            ("payload/bin/addon.dll", b"hello"),
            ("payload/BIN/ADDON.DLL", b"hello"),
        ],
    );
    assert_eq!(
        stage_validated_archive_zip(&collision_archive, &install_root, "tx-collision", &trusted,)
            .expect_err("case-collision archive should fail")
            .code(),
        "unsafe_archive_path"
    );

    let missing_archive = temp.join("missing.fcpkg");
    write_store_zip_for_test(
        &missing_archive,
        &[
            ("manifest.json", manifest_text.as_bytes()),
            ("manifest.sig.json", &signature),
        ],
    );
    assert_eq!(
        stage_validated_archive_zip(&missing_archive, &install_root, "tx-missing", &trusted,)
            .expect_err("missing payload archive should fail")
            .code(),
        "invalid_archive"
    );
    let _ = std::fs::remove_dir_all(&temp);
}

#[cfg(windows)]
#[test]
fn activation_publishes_payload_metadata_and_lockfile_like_cpp() {
    let hello_blake3 = blake3_digest(b"hello");
    let hello_sha256 = sha256_digest(b"hello");
    let manifest_text = manifest_v2(
        "fcitx5-rime",
        "1.0.0",
        hello_blake3.as_str(),
        5,
        "official-test-2026-mldsa65",
        Some(hello_sha256.as_str()),
    );
    let temp = std::env::temp_dir().join(format!(
        "fcitx5-package-core-activate-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).expect("temp should create");
    let Some((trusted, signature)) =
        signed_package_manifest_fixture(&temp, "valid", &manifest_text)
    else {
        eprintln!("skipping v2 activation fixture: signer binary not built");
        return;
    };
    let archive = temp.join("valid.fcpkg");
    write_store_zip_for_test(
        &archive,
        &[
            ("manifest.json", manifest_text.as_bytes()),
            ("manifest.sig.json", &signature),
            ("payload/bin/addon.dll", b"hello"),
        ],
    );
    let install_root = temp.join("install");
    let user_data_root = temp.join("user-data");
    std::fs::create_dir_all(&install_root).expect("program root should create");
    std::fs::create_dir_all(user_data_root.join("rime")).expect("user data should create");
    std::fs::write(user_data_root.join("rime/user.dict.yaml"), b"keep")
        .expect("dictionary should write");
    std::fs::write(user_data_root.join("config.toml"), b"keep").expect("config should write");
    let roots = ProgramDataRoots::new(&install_root, &user_data_root)
        .expect("program and user data roots should be distinct");
    let staged = stage_validated_archive_zip_in_roots(&archive, &roots, "tx-activate", &trusted)
        .expect("archive should stage");
    activate_staged_payload_tree_in_roots(&staged, &roots, &trusted)
        .expect("staged payload should activate");
    assert!(install_root
        .join("versions/fcitx5-rime/1.0.0/bin/addon.dll")
        .exists());
    assert!(install_root
        .join("manifests/fcitx5-rime/1.0.0.json")
        .exists());
    assert!(install_root
        .join("manifests/fcitx5-rime/1.0.0.sig.json")
        .exists());
    let lock = read_installed_lockfile(&install_root).expect("lockfile should parse");
    assert_eq!(lock.len(), 1);
    assert_eq!(lock[0].id().as_str(), "fcitx5-rime");
    assert_eq!(lock[0].version(), "1.0.0");
    assert_eq!(lock[0].state(), &PackageLifecycleState::Installed);

    let bad_manifest = manifest_v2(
        "fcitx5-rime",
        "1.1.0",
        hello_blake3.as_str(),
        5,
        "official-test-2026-mldsa65",
        Some(hello_sha256.as_str()),
    );
    let Some((bad_trusted, bad_signature)) =
        signed_package_manifest_fixture(&temp, "bad", &bad_manifest)
    else {
        eprintln!("skipping v2 activation fixture: signer binary not built");
        return;
    };
    let bad_archive = temp.join("bad.fcpkg");
    write_store_zip_for_test(
        &bad_archive,
        &[
            ("manifest.json", bad_manifest.as_bytes()),
            ("manifest.sig.json", &bad_signature),
            ("payload/bin/addon.dll", b"hello"),
        ],
    );
    let bad_staged =
        stage_validated_archive_zip_in_roots(&bad_archive, &roots, "tx-bad", &bad_trusted)
            .expect("bad archive should stage before tamper");
    std::fs::write(bad_staged.join("payload/bin/addon.dll"), b"tampered")
        .expect("tamper should write");
    assert_eq!(
        activate_staged_payload_tree(&bad_staged, &install_root, &trusted,)
            .expect_err("tampered staged payload should fail")
            .code(),
        "payload_mismatch"
    );
    let lock_after_failure =
        read_installed_lockfile(&install_root).expect("lockfile should still parse");
    assert_eq!(lock_after_failure.len(), 1);
    assert_eq!(lock_after_failure[0].version(), "1.0.0");
    let update_manifest = manifest_v2(
        "fcitx5-rime",
        "1.1.0",
        hello_blake3.as_str(),
        5,
        "official-test-2026-mldsa65",
        Some(hello_sha256.as_str()),
    );
    let Some((update_trusted, update_signature)) =
        signed_package_manifest_fixture(&temp, "update", &update_manifest)
    else {
        eprintln!("skipping v2 update fixture: signer binary not built");
        return;
    };
    let update_archive = temp.join("update.fcpkg");
    write_store_zip_for_test(
        &update_archive,
        &[
            ("manifest.json", update_manifest.as_bytes()),
            ("manifest.sig.json", &update_signature),
            ("payload/bin/addon.dll", b"hello"),
        ],
    );
    let update_staged =
        stage_validated_archive_zip_in_roots(&update_archive, &roots, "tx-update", &update_trusted)
            .expect("update archive should stage");
    activate_staged_payload_tree_in_roots(&update_staged, &roots, &update_trusted)
        .expect("update should activate");
    activate_installed_version_for_rollback_in_roots(&roots, "fcitx5-rime", "1.0.0", &trusted)
        .expect("rollback should activate the known-good version");
    assert_eq!(
        read_installed_lockfile(&install_root).expect("lock should parse")[0].version(),
        "1.0.0"
    );
    mark_installed_package_for_removal(&install_root, "fcitx5-rime")
        .expect("package should enter pending removal");
    finalize_installed_package_removal_in_roots(&roots, "fcitx5-rime")
        .expect("package removal should delete only program versions");
    assert!(!install_root.join("versions/fcitx5-rime").exists());
    assert!(user_data_root.join("rime/user.dict.yaml").exists());
    assert!(user_data_root.join("config.toml").exists());
    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn lifecycle_state_machine_matches_cpp_lock_rules() {
    let rime = parse_manifest(&manifest_v1("fcitx5-rime", "1.0.0", &"a".repeat(64), 12))
        .expect("manifest should parse");
    let schema = parse_manifest(&manifest_v1_with_dependencies_for(
        "rime-schema-luna",
        "1.0.0",
        &"b".repeat(64),
        12,
        "[{\"id\":\"fcitx5-rime\",\"version\":\"1.0.0\"}]",
    ))
    .expect("manifest should parse");
    let mut lock = vec![
        lock_entry("fcitx5-rime", PackageLifecycleState::Installed),
        lock_entry("rime-schema-luna", PackageLifecycleState::Installed),
    ];

    set_package_state_entries(&mut lock, "fcitx5-rime", PackageLifecycleState::Disabled)
        .expect("state update should succeed");
    assert_eq!(lock[0].state(), &PackageLifecycleState::Disabled);
    assert_lifecycle_error(
        "package_not_found",
        set_package_state_entries(
            &mut lock,
            "missing-package",
            PackageLifecycleState::Disabled,
        ),
    );

    assert_lifecycle_error(
        "package_in_use",
        mark_package_for_removal_entries(&mut lock, &[rime.clone(), schema.clone()], "fcitx5-rime"),
    );
    mark_package_for_removal_entries(&mut lock, &[rime, schema], "rime-schema-luna")
        .expect("leaf package removal should be marked");
    assert_eq!(lock[1].state(), &PackageLifecycleState::PendingRemove);
    assert_lifecycle_error(
        "invalid_state",
        finalize_package_removal_entries(&mut lock.clone(), "fcitx5-rime"),
    );
    finalize_package_removal_entries(&mut lock, "rime-schema-luna")
        .expect("pending removal should finalize");
    assert_eq!(lock.len(), 1);

    let core = parse_manifest(
        &manifest_v1("fcitx5-core", "1.0.0", &"c".repeat(64), 12)
            .replace("\"type\":\"addon\"", "\"type\":\"core\""),
    )
    .expect("core manifest should parse");
    let mut core_lock = vec![lock_entry("fcitx5-core", PackageLifecycleState::Installed)];
    assert_lifecycle_error(
        "protected_package",
        mark_package_for_removal_entries(&mut core_lock, &[core], "fcitx5-core"),
    );
}

#[test]
fn package_state_change_preserves_dependency_activation() {
    let base = parse_manifest(&manifest_v1("fcitx5-rime", "1.0.0", &"a".repeat(64), 12))
        .expect("base manifest should parse");
    let dependent = parse_manifest(&manifest_v1_with_dependencies_for(
        "rime-schema-luna",
        "1.0.0",
        &"b".repeat(64),
        12,
        "[{\"id\":\"fcitx5-rime\",\"version\":\"1.0.0\"}]",
    ))
    .expect("dependent manifest should parse");
    let manifests = vec![base, dependent];
    let mut lock = vec![
        lock_entry("fcitx5-rime", PackageLifecycleState::Enabled),
        lock_entry("rime-schema-luna", PackageLifecycleState::Enabled),
    ];
    let unchanged = lock.clone();
    assert_lifecycle_error(
        "package_in_use",
        set_package_state_entries_checked(
            &mut lock,
            &manifests,
            "fcitx5-rime",
            PackageLifecycleState::Disabled,
        ),
    );
    assert_eq!(lock, unchanged);
    lock[1].state = PackageLifecycleState::Disabled;
    set_package_state_entries_checked(
        &mut lock,
        &manifests,
        "fcitx5-rime",
        PackageLifecycleState::Disabled,
    )
    .expect("dependency may be disabled after dependent is disabled");
    assert_lifecycle_error(
        "dependency_unavailable",
        set_package_state_entries_checked(
            &mut lock,
            &manifests,
            "rime-schema-luna",
            PackageLifecycleState::Enabled,
        ),
    );
}

#[test]
fn installed_lock_upsert_matches_cpp_activation_sorting() {
    let mut lock = vec![
        lock_entry("fcitx5-rime", PackageLifecycleState::Disabled),
        lock_entry("rime-schema-luna", PackageLifecycleState::Installed),
    ];
    upsert_installed_lock_entry(
        &mut lock,
        PackageId::parse("fcitx5-rime").expect("package id should parse"),
        "2.0.0".to_owned(),
        HexDigest32::parse(&"b".repeat(64)).expect("digest should parse"),
    )
    .expect("existing package should be replaced");

    assert_eq!(lock.len(), 2);
    assert_eq!(lock[0].id().as_str(), "fcitx5-rime");
    assert_eq!(lock[0].version(), "2.0.0");
    assert_eq!(
        lock[0].state(),
        &PackageLifecycleState::Disabled,
        "an update keeps a disabled package disabled"
    );
    assert_eq!(lock[0].manifest_sha256().as_str(), &"b".repeat(64));

    upsert_installed_lock_entry(
        &mut lock,
        PackageId::parse("anthy").expect("package id should parse"),
        "1.0.0".to_owned(),
        HexDigest32::parse(&"c".repeat(64)).expect("digest should parse"),
    )
    .expect("new package should be inserted");
    assert_eq!(
        lock.iter()
            .map(|entry| entry.id().as_str())
            .collect::<Vec<_>>(),
        vec!["anthy", "fcitx5-rime", "rime-schema-luna"]
    );

    assert_lifecycle_error(
        "invalid_state",
        upsert_installed_lock_entry(
            &mut lock,
            PackageId::parse("bad-version").expect("package id should parse"),
            "bad version".to_owned(),
            HexDigest32::parse(&"d".repeat(64)).expect("digest should parse"),
        ),
    );
}

#[cfg(windows)]
#[test]
fn pruning_keeps_only_the_active_version_of_a_package() {
    let root = std::env::temp_dir().join(format!(
        "fcitx5-package-prune-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock should be after epoch")
            .as_nanos()
    ));
    let versions = root.join("versions");
    let manifests = root.join("manifests");
    for (id, version) in [
        ("fcitx5-rime", "1.0.0"),
        ("fcitx5-rime", "0.9.0"),
        ("fcitx5-rime", "1.0.0.1"),
        ("fcitx5-skk", "0.9.0"),
    ] {
        fs::create_dir_all(versions.join(id).join(version).join("bin"))
            .expect("version directory should create");
        fs::create_dir_all(manifests.join(id)).expect("manifest directory should create");
        fs::write(manifests.join(id).join(format!("{version}.json")), "{}")
            .expect("manifest should write");
        fs::write(manifests.join(id).join(format!("{version}.sig.json")), "{}")
            .expect("signature should write");
    }
    write_installed_lockfile_atomic(
        &root,
        &[lock_entry("fcitx5-rime", PackageLifecycleState::Enabled)],
    )
    .expect("lockfile should write");

    prune_inactive_package_versions(&root, "fcitx5-rime").expect("pruning should succeed");
    prune_inactive_package_versions(&root, "fcitx5-skk")
        .expect("a package missing from the lockfile is left alone");

    let names = |path: PathBuf| {
        let mut names = fs::read_dir(path)
            .expect("directory should read")
            .map(|entry| {
                entry
                    .expect("entry should read")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect::<Vec<_>>();
        names.sort();
        names
    };
    assert_eq!(names(versions.join("fcitx5-rime")), ["1.0.0"]);
    assert_eq!(
        names(manifests.join("fcitx5-rime")),
        ["1.0.0.json", "1.0.0.sig.json"]
    );
    assert_eq!(names(versions.join("fcitx5-skk")), ["0.9.0"]);
    let _ = fs::remove_dir_all(&root);
}

pub(super) fn lock_entry(id: &str, state: PackageLifecycleState) -> LockEntry {
    LockEntry::new(
        PackageId::parse(id).expect("id should parse"),
        "1.0.0".to_owned(),
        HexDigest32::parse(&"a".repeat(64)).expect("hash should parse"),
        state,
    )
}
