#![forbid(unsafe_code)]

//! The package manifest and its compatibility rules.

use super::*;

#[test]
fn manifest_v1_matches_cpp_golden_shape() {
    let manifest = parse_manifest(&manifest_v1("fcitx5-rime", "1.0.0", &"a".repeat(64), 12))
        .expect("valid v1 manifest should parse");

    assert_eq!(manifest.format_version(), MANIFEST_FORMAT_VERSION_V1);
    assert_eq!(manifest.id().as_str(), "fcitx5-rime");
    assert_eq!(manifest.version(), "1.0.0");
    assert_eq!(manifest.package_type(), &PackageType::Addon);
    assert_eq!(manifest.architecture(), ARCHITECTURE);
    assert_eq!(manifest.core_api(), "1");
    assert_eq!(manifest.addon_abi(), "1");
    assert_eq!(manifest.files().len(), 1);
    assert_eq!(manifest.files()[0].path().as_str(), "bin/addon.dll");
    assert_eq!(manifest.files()[0].size(), 12);
    assert!(manifest.files()[0].hashes().blake3().is_none());
    assert_eq!(
        manifest.files()[0].hashes().sha256().unwrap().as_str(),
        &"a".repeat(64)
    );
}

#[test]
fn manifest_compatibility_matches_cpp_runtime_policy() {
    let manifest = parse_manifest(&manifest_v1("fcitx5-rime", "1.0.0", &"a".repeat(64), 12))
        .expect("valid manifest should parse");
    validate_manifest_compatibility(&manifest, ARCHITECTURE)
        .expect("matching architecture should be compatible");

    let any_arch = parse_manifest(
        &manifest_v1("fcitx5-rime", "1.0.0", &"a".repeat(64), 12).replace(
            &format!("\"architecture\":\"{ARCHITECTURE}\""),
            "\"architecture\":\"any\"",
        ),
    )
    .expect("any architecture manifest should parse");
    validate_manifest_compatibility(&any_arch, ARCHITECTURE)
        .expect("any architecture should be compatible");

    let opposite_architecture = if ARCHITECTURE == "x64" { "x86" } else { "x64" };
    assert_compatibility_error(&manifest, opposite_architecture);
    assert_compatibility_error(&manifest, "arm64");

    let unsupported_core_api = parse_manifest(
        &manifest_v1("fcitx5-rime", "1.0.0", &"a".repeat(64), 12)
            .replace("\"core_api\":\"1\"", "\"core_api\":\"2\""),
    )
    .expect("manifest with unsupported API should still parse");
    assert_compatibility_error(&unsupported_core_api, ARCHITECTURE);

    let unsupported_addon_abi = parse_manifest(
        &manifest_v1("fcitx5-rime", "1.0.0", &"a".repeat(64), 12)
            .replace("\"addon_abi\":\"1\"", "\"addon_abi\":\"2\""),
    )
    .expect("manifest with unsupported ABI should still parse");
    assert_compatibility_error(&unsupported_addon_abi, ARCHITECTURE);

    let core_without_addon_abi = parse_manifest(
        &manifest_v1("fcitx5-core", "1.0.0", &"c".repeat(64), 12)
            .replace("\"type\":\"addon\"", "\"type\":\"core\"")
            .replace("\"addon_abi\":\"1\"", "\"addon_abi\":\"\""),
    )
    .expect("core manifest should parse");
    validate_manifest_compatibility(&core_without_addon_abi, ARCHITECTURE)
        .expect("core package should not require addon ABI");
}

#[test]
fn manifest_v2_requires_blake3_and_accepts_optional_sha256() {
    let manifest = parse_manifest(&manifest_v2(
        "fcitx5-rime",
        "1.0.0",
        &"b".repeat(64),
        12,
        "official-2026-mldsa65",
        Some(&"a".repeat(64)),
    ))
    .expect("valid v2 manifest should parse");

    assert_eq!(manifest.format_version(), MANIFEST_FORMAT_VERSION_V2);
    assert_eq!(manifest.key_id().as_str(), "official-2026-mldsa65");
    assert_eq!(
        manifest.files()[0].hashes().blake3().unwrap().as_str(),
        &"b".repeat(64)
    );
    assert_eq!(
        manifest.files()[0].hashes().sha256().unwrap().as_str(),
        &"a".repeat(64)
    );

    let missing_blake3 = manifest_v2(
        "fcitx5-rime",
        "1.0.0",
        &"b".repeat(64),
        12,
        "official-2026-mldsa65",
        None,
    )
    .replace("\"blake3\":\"", "\"not_blake3\":\"");
    assert_manifest_error("invalid_manifest", &missing_blake3);
}

#[test]
fn manifest_v2_requires_signed_provenance_and_data_boundary() {
    let manifest = manifest_v2(
        "fcitx5-rime",
        "1.0.0",
        &"b".repeat(64),
        12,
        "official-2026-mldsa65",
        None,
    )
    .replace(
        "\"key_id\":\"official-2026-mldsa65\"",
        "\"runtime_abi\":\"1\",\"runtime_build\":\"0123456789abcdef+tools/bootstrap-fcitx.ps1\",\
             \"source\":{\"repository\":\"https://github.com/fcitx/fcitx5-rime.git\",\
             \"commit\":\"0123456789abcdef\",\"build_script\":\"tools/bootstrap-fcitx.ps1\"},\
             \"data_policy\":{\"program\":\"versioned\",\"user_data\":\"durable\"},\
             \"key_id\":\"official-2026-mldsa65\"",
    );
    let parsed = parse_manifest(&manifest).expect("v2 provenance manifest should parse");
    assert_eq!(parsed.runtime_abi(), Some("1"));
    assert_eq!(
        parsed.runtime_build(),
        Some("0123456789abcdef+tools/bootstrap-fcitx.ps1")
    );
    assert_eq!(
        parsed.source_provenance().expect("source provenance"),
        &SourceProvenance {
            repository: "https://github.com/fcitx/fcitx5-rime.git".to_owned(),
            commit: "0123456789abcdef".to_owned(),
            build_script: "tools/bootstrap-fcitx.ps1".to_owned(),
        }
    );
    assert_eq!(parsed.data_boundary(), Some(&DataBoundary::default()));

    let missing_runtime_build = manifest.replace(
        "\"runtime_build\":\"0123456789abcdef+tools/bootstrap-fcitx.ps1\",",
        "",
    );
    assert_manifest_error("invalid_manifest", &missing_runtime_build);
    let inconsistent_runtime_build = manifest.replace(
        "0123456789abcdef+tools/bootstrap-fcitx.ps1",
        "fedcba9876543210+tools/bootstrap-fcitx.ps1",
    );
    assert_manifest_error("invalid_manifest", &inconsistent_runtime_build);
}

#[test]
fn manifest_v2_compatibility_uses_abi_fields_but_not_runtime_build() {
    let base = manifest_v2(
        "fcitx5-rime",
        "1.0.0",
        &"b".repeat(64),
        12,
        "official-2026-mldsa65",
        None,
    )
    .replace(
        "\"key_id\":\"official-2026-mldsa65\"",
        "\"runtime_abi\":\"1\",\"runtime_build\":\"0123456789abcdef+tools/bootstrap-fcitx.ps1\",\
             \"source\":{\"repository\":\"https://github.com/fcitx/fcitx5-rime.git\",\
             \"commit\":\"0123456789abcdef\",\"build_script\":\"tools/bootstrap-fcitx.ps1\"},\
             \"data_policy\":{\"program\":\"versioned\",\"user_data\":\"durable\"},\
             \"key_id\":\"official-2026-mldsa65\"",
    );
    let compatible = parse_manifest(&base).expect("valid v2 manifest");
    validate_manifest_compatibility(&compatible, ARCHITECTURE)
        .expect("matching v2 ABI fields should be compatible");
    validate_manifest_compatibility_for_runtime(&compatible, ARCHITECTURE, RuntimeOs::Win7)
        .expect("Windows 7 accepts a Windows 7 minimum OS");
    validate_manifest_compatibility_for_runtime(&compatible, ARCHITECTURE, RuntimeOs::Win10)
        .expect("Windows 10 accepts a Windows 7 minimum OS");
    let alternate_build = base
        .replace(
            "tools/bootstrap-fcitx.ps1",
            "tools/bootstrap-fcitx-release.ps1",
        )
        .replace(
            "0123456789abcdef+tools/bootstrap-fcitx.ps1",
            "0123456789abcdef+tools/bootstrap-fcitx-release.ps1",
        );
    let alternate = parse_manifest(&alternate_build)
        .expect("a provenance-consistent diagnostic build label should parse");
    validate_manifest_compatibility(&alternate, ARCHITECTURE)
        .expect("runtime build must not be an ABI equality gate");
    let bad_runtime_abi =
        parse_manifest(&base.replace("\"runtime_abi\":\"1\"", "\"runtime_abi\":\"2\""))
            .expect("runtime ABI remains syntactically valid");
    assert_compatibility_error(&bad_runtime_abi, ARCHITECTURE);
    let bad_min_os = parse_manifest(&base.replace("\"min_os\":\"6.1-sp1\"", "\"min_os\":\"10.0\""))
        .expect("min_os remains syntactically valid");
    validate_manifest_compatibility_for_runtime(&bad_min_os, ARCHITECTURE, RuntimeOs::Win10)
        .expect("Windows 10 accepts a Windows 10 minimum OS");
    validate_manifest_compatibility_for_runtime(&bad_min_os, ARCHITECTURE, RuntimeOs::Win11)
        .expect("Windows 11 accepts a Windows 10 minimum OS");
    assert!(validate_manifest_compatibility_for_runtime(
        &bad_min_os,
        ARCHITECTURE,
        RuntimeOs::Win7
    )
    .is_err());
}

#[cfg(windows)]
#[test]
fn lifecycle_rejects_relative_or_reparse_program_roots_and_preserves_durable_data() {
    assert!(validate_program_install_root("relative-root").is_err());
    let program =
        std::env::temp_dir().join(format!("fcitx5-package-program-{}", std::process::id()));
    let data = std::env::temp_dir().join(format!("fcitx5-package-data-{}", std::process::id()));
    let _ = fs::remove_dir_all(&program);
    let _ = fs::remove_dir_all(&data);
    fs::create_dir_all(&program).expect("program root should create");
    fs::create_dir_all(data.join("rime")).expect("data root should create");
    fs::write(data.join("rime/user.dict.yaml"), b"keep").expect("dictionary should write");
    fs::write(data.join("config.toml"), b"keep").expect("config should write");
    let roots = ProgramDataRoots::new(&program, &data).expect("roots should be distinct");
    assert_eq!(
        roots.program_root(),
        fs::canonicalize(&program).expect("program canonical")
    );
    assert_eq!(
        roots.user_data_root(),
        fs::canonicalize(&data).expect("data canonical")
    );
    assert!(ProgramDataRoots::new(&program, &program).is_err());
    let nested = program.join("nested");
    fs::create_dir_all(&nested).expect("nested program directory should create");
    assert!(ProgramDataRoots::new(&program, &nested).is_err());
    let data_alias = PathBuf::from(data.to_string_lossy().to_uppercase());
    ProgramDataRoots::new(&program, &data_alias)
        .expect("case aliases for distinct roots should remain valid");
    let program_alias = PathBuf::from(program.to_string_lossy().to_uppercase());
    assert!(ProgramDataRoots::new(&program, &program_alias).is_err());

    let relative_data = PathBuf::from("relative-user-data");
    assert!(ProgramDataRoots::new(&program, &relative_data).is_err());

    let symlink =
        std::env::temp_dir().join(format!("fcitx5-package-data-link-{}", std::process::id()));
    let _ = fs::remove_dir_all(&symlink);
    if std::os::windows::fs::symlink_dir(&data, &symlink).is_ok() {
        assert!(ProgramDataRoots::new(&program, &symlink).is_err());
        let _ = fs::remove_dir(&symlink);
    }
    let _ = fs::remove_dir_all(&program);
    let _ = fs::remove_dir_all(&data);
}

#[test]
fn manifest_rejects_cpp_invalid_cases() {
    let unsupported = manifest_v1("fcitx5-rime", "1.0.0", &"a".repeat(64), 12)
        .replace("\"format_version\": 1", "\"format_version\": 99");
    assert_manifest_error("unsupported_manifest", &unsupported);

    let bad_hash = manifest_v1("fcitx5-rime", "1.0.0", "not-a-digest", 12);
    assert_manifest_error("invalid_manifest", &bad_hash);

    let traversal = manifest_v1("fcitx5-rime", "1.0.0", &"a".repeat(64), 12)
        .replace("bin/addon.dll", "../escape.dll");
    assert_manifest_error("invalid_manifest", &traversal);

    let duplicate_dependency = manifest_v1_with_dependencies(
        "[{\"id\":\"fcitx5-rime\",\"version\":\"1\"},{\"id\":\"fcitx5-rime\",\"version\":\"1\"}]",
    );
    assert_manifest_error("invalid_manifest", &duplicate_dependency);

    let case_collision = manifest_v1("fcitx5-rime", "1.0.0", &"a".repeat(64), 12).replace(
            "{\"path\":\"bin/addon.dll\",\"size\":12,\"sha256\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"}",
            "{\"path\":\"bin/addon.dll\",\"size\":12,\"sha256\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"},{\"path\":\"BIN/ADDON.DLL\",\"size\":12,\"sha256\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"}",
        );
    assert_manifest_error("invalid_manifest", &case_collision);
}
