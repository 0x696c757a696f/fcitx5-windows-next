#![deny(unsafe_op_in_unsafe_fn)]

use super::*;

const CORPUS: &str = include_str!("../../../tests/fixtures/package_path_corpus.json");

#[cfg(windows)]
fn ascii_buffer(buffer: &[u8]) -> String {
    String::from_utf8(
        buffer
            .iter()
            .copied()
            .take_while(|byte| *byte != 0)
            .collect(),
    )
    .expect("fixture state should be ASCII")
}

#[cfg(windows)]
fn write_runtime_payload_for_test(root: &Path, marker: &str) {
    let files = [
        ("bin/fcitx5-engine.exe", marker.to_owned()),
        ("bin/fcitx5-launcher.exe", marker.to_owned()),
        ("bin/fcitx5-ui.exe", marker.to_owned()),
        ("bin/fcitx5-control.exe", marker.to_owned()),
        ("lib/fcitx5/addon.dll", marker.to_owned()),
        ("share/fcitx5/profile", marker.to_owned()),
        ("themes/default/theme.conf", marker.to_owned()),
        ("tsf/x64/fcitx5-tsf.dll", format!("{marker}-x64")),
        ("tsf/x86/fcitx5-tsf.dll", format!("{marker}-x86")),
    ];
    for (relative, contents) in files {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("runtime fixture parent"))
            .expect("runtime fixture parent should create");
        fs::write(path, contents).expect("runtime fixture file should write");
    }
}

#[cfg(windows)]
mod rsa_signing_fixture {
    #![allow(dead_code)]

    use std::ffi::{c_int, c_void};

    unsafe extern "system" {
        fn BCryptOpenAlgorithmProvider(
            ph_algorithm: *mut *mut c_void,
            psz_alg_id: *const u16,
            psz_implementation: *const u16,
            dw_flags: u32,
        ) -> c_int;
        fn BCryptCloseAlgorithmProvider(h_algorithm: *mut c_void, dw_flags: u32) -> c_int;
        fn BCryptGenerateKeyPair(
            h_algorithm: *mut c_void,
            ph_key: *mut *mut c_void,
            dw_length: u32,
            dw_flags: u32,
        ) -> c_int;
        fn BCryptFinalizeKeyPair(h_key: *mut c_void, dw_flags: u32) -> c_int;
        fn BCryptDestroyKey(h_key: *mut c_void) -> c_int;
        fn BCryptExportKey(
            h_key: *mut c_void,
            h_export_key: *mut c_void,
            psz_blob_type: *const u16,
            pb_output: *mut u8,
            cb_output: u32,
            pcb_result: *mut u32,
            dw_flags: u32,
        ) -> c_int;
        fn BCryptSignHash(
            h_key: *mut c_void,
            p_padding_info: *const c_void,
            pb_input: *const u8,
            cb_input: u32,
            pb_output: *mut u8,
            cb_output: u32,
            pcb_result: *mut u32,
            dw_flags: u32,
        ) -> c_int;
    }

    const BCRYPT_RSA_ALGORITHM: &[u16] = &[b'R' as u16, b'S' as u16, b'A' as u16, 0];
    const BCRYPT_RSAPUBLIC_BLOB: &[u16] = &[
        b'R' as u16,
        b'S' as u16,
        b'A' as u16,
        b'P' as u16,
        b'U' as u16,
        b'B' as u16,
        b'L' as u16,
        b'I' as u16,
        b'C' as u16,
        b'B' as u16,
        b'L' as u16,
        b'O' as u16,
        b'B' as u16,
        0,
    ];
    const BCRYPT_SHA256_ALGORITHM: &[u16] = &[
        b'S' as u16,
        b'H' as u16,
        b'A' as u16,
        b'2' as u16,
        b'5' as u16,
        b'6' as u16,
        0,
    ];
    const BCRYPT_PAD_PKCS1: u32 = 0x0000_0002;

    #[repr(C)]
    struct BcryptPkcs1PaddingInfo {
        psz_alg_id: *const u16,
    }

    pub struct RsaSigningFixture {
        algorithm: *mut c_void,
        key: *mut c_void,
    }

    impl RsaSigningFixture {
        pub fn new() -> Self {
            let mut algorithm = std::ptr::null_mut();
            // SAFETY: `algorithm` is writable output storage and the static UTF-16
            // algorithm/provider names remain valid for BCrypt's synchronous call.
            let opened = unsafe {
                BCryptOpenAlgorithmProvider(
                    &mut algorithm,
                    BCRYPT_RSA_ALGORITHM.as_ptr(),
                    std::ptr::null(),
                    0,
                )
            };
            assert_eq!(opened, 0, "RSA algorithm provider should open");
            let mut key = std::ptr::null_mut();
            // SAFETY: `algorithm` is live and `key` is writable output storage for
            // BCryptGenerateKeyPair's synchronous call.
            let generated = unsafe { BCryptGenerateKeyPair(algorithm, &mut key, 2048, 0) };
            assert_eq!(generated, 0, "RSA key pair should generate");
            // SAFETY: `key` is the live handle returned by BCryptGenerateKeyPair.
            let finalized = unsafe { BCryptFinalizeKeyPair(key, 0) };
            assert_eq!(finalized, 0, "RSA key pair should finalize");
            Self { algorithm, key }
        }

        pub fn public_blob(&self) -> Vec<u8> {
            let mut size = 0_u32;
            // SAFETY: `self.key` is live; the static blob type and `size` output stay
            // valid for BCryptExportKey's synchronous sizing call.
            let exported_size = unsafe {
                BCryptExportKey(
                    self.key,
                    std::ptr::null_mut(),
                    BCRYPT_RSAPUBLIC_BLOB.as_ptr(),
                    std::ptr::null_mut(),
                    0,
                    &mut size,
                    0,
                )
            };
            assert_eq!(exported_size, 0, "RSA public key sizing should succeed");
            let mut blob = vec![0_u8; size as usize];
            // SAFETY: `self.key` is live and `blob` provides the exact writable size
            // returned by the preceding BCryptExportKey sizing call.
            let exported = unsafe {
                BCryptExportKey(
                    self.key,
                    std::ptr::null_mut(),
                    BCRYPT_RSAPUBLIC_BLOB.as_ptr(),
                    blob.as_mut_ptr(),
                    blob.len() as u32,
                    &mut size,
                    0,
                )
            };
            assert_eq!(exported, 0, "RSA public key export should succeed");
            blob.truncate(size as usize);
            blob
        }

        pub fn sign(&self, message: &[u8]) -> Vec<u8> {
            let hash = super::sha256_bytes(message);
            let padding = BcryptPkcs1PaddingInfo {
                psz_alg_id: BCRYPT_SHA256_ALGORITHM.as_ptr(),
            };
            let mut size = 0_u32;
            // SAFETY: `self.key` is live; the hash/padding inputs and `size` output
            // remain valid for BCryptSignHash's synchronous sizing call.
            let sized = unsafe {
                BCryptSignHash(
                    self.key,
                    &padding as *const _ as *const c_void,
                    hash.as_ptr(),
                    hash.len() as u32,
                    std::ptr::null_mut(),
                    0,
                    &mut size,
                    BCRYPT_PAD_PKCS1,
                )
            };
            assert_eq!(sized, 0, "RSA signature sizing should succeed");
            let mut signature = vec![0_u8; size as usize];
            // SAFETY: `self.key` is live and `signature` provides the exact writable
            // size returned by the preceding BCryptSignHash sizing call.
            let signed = unsafe {
                BCryptSignHash(
                    self.key,
                    &padding as *const _ as *const c_void,
                    hash.as_ptr(),
                    hash.len() as u32,
                    signature.as_mut_ptr(),
                    signature.len() as u32,
                    &mut size,
                    BCRYPT_PAD_PKCS1,
                )
            };
            assert_eq!(signed, 0, "RSA signature generation should succeed");
            signature.truncate(size as usize);
            signature
        }
    }

    impl Drop for RsaSigningFixture {
        fn drop(&mut self) {
            // SAFETY: this fixture uniquely owns both live BCrypt handles and Drop runs once.
            unsafe {
                if !self.key.is_null() {
                    let _ = BCryptDestroyKey(self.key);
                }
                if !self.algorithm.is_null() {
                    let _ = BCryptCloseAlgorithmProvider(self.algorithm, 0);
                }
            }
        }
    }
}

#[test]
fn package_path_corpus_matches_frozen_cpp_policy() {
    let cases = parse_path_cases(CORPUS);
    assert!(cases.len() >= 20, "path corpus is unexpectedly small");
    for (path, accepted) in cases {
        assert_eq!(
            is_safe_relative_package_path(&path),
            accepted,
            "package path corpus mismatch for {path:?}"
        );
    }
}

#[cfg(windows)]
#[test]
fn fuzz_smoke_consumes_deterministic_random_package_bytes() {
    let root = std::env::temp_dir().join(format!(
        "fcitx5-package-core-fuzz-smoke-{}",
        std::process::id()
    ));
    let archive_path = root.join("random.fcpkg");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("fuzz fixture directory should create");

    let mut state = 0x0050_4143_4b41_4745_u64;
    for iteration in 0..20_000_u32 {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let size = (state.wrapping_mul(0x2545_f491_4f6c_dd1d) % 4096) as usize;
        let mut bytes = vec![0_u8; size];
        for byte in &mut bytes {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            *byte = state.wrapping_mul(0x2545_f491_4f6c_dd1d) as u8;
        }
        let text = String::from_utf8_lossy(&bytes);
        let _ = is_safe_relative_package_path(&text);
        let _ = parse_manifest(&text);

        // Keep archive probing deterministic without doing 20,000 filesystem writes.
        if iteration % 256 == 0 {
            fs::write(&archive_path, &bytes).expect("random archive fixture should write");
            if let Ok(archive) = super::miniz_archive_adapter::ZipArchive::open(&archive_path) {
                let count = archive.len();
                if count <= MAX_FILE_COUNT + 2 {
                    for index in 0..count {
                        if archive.stat(index).is_ok() {
                            let _ = archive.validate(index);
                        }
                    }
                }
            }
        }
    }
    let _ = fs::remove_dir_all(root);
}

#[cfg(windows)]
#[test]
fn deployment_and_tsf_generation_match_frozen_cpp_contract() {
    let root = std::env::temp_dir().join(format!(
        "fcitx5-package-core-deployment-contract-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("deployment fixture directory should create");

    update::write_update_owner(&root, update::Fcitx5UpdateOwner::Builtin)
        .expect("builtin owner should publish");
    update::begin_activation(&root, "stable", "1.0.0", update::Fcitx5UpdateOwner::Builtin)
        .expect("first activation should begin");
    update::mark_current_healthy(&root, "stable").expect("first activation should be healthy");
    update::begin_activation(&root, "stable", "1.1.0", update::Fcitx5UpdateOwner::Builtin)
        .expect("second activation should begin");
    let state = update::read_deployment_state(&root, "stable").expect("state should read");
    assert_eq!(ascii_buffer(&state.current), "1.1.0");
    assert_eq!(ascii_buffer(&state.previous), "1.0.0");
    assert_eq!(state.healthy, 0);
    assert_eq!(
        update::rollback_target(&root, "stable").expect("rollback target"),
        "1.0.0"
    );
    update::finish_rollback(&root, "stable").expect("rollback should finish");
    let state = update::read_deployment_state(&root, "stable").expect("state should read");
    assert_eq!(ascii_buffer(&state.current), "1.0.0");
    assert!(ascii_buffer(&state.previous).is_empty());
    assert_eq!(state.healthy, 1);
    update::write_update_owner(&root, update::Fcitx5UpdateOwner::Winget)
        .expect("external owner should publish");
    assert!(
        update::begin_activation(&root, "stable", "2.0.0", update::Fcitx5UpdateOwner::Builtin,)
            .is_err()
    );

    let tsf_root = root.join("tsf");
    let registered = tsf_root.join("x64/fcitx5-tsf.dll");
    let incoming = root.join("staging/fcitx5-tsf.dll");
    fs::create_dir_all(registered.parent().expect("registered parent"))
        .expect("registered parent should create");
    fs::create_dir_all(incoming.parent().expect("incoming parent"))
        .expect("incoming parent should create");
    fs::write(&registered, b"old-generation").expect("old TSF should write");
    fs::write(&incoming, b"new-generation").expect("new TSF should write");
    let result = update::install_tsf_dll_generation(&registered, &incoming, "00000042")
        .expect("TSF generation should install");
    assert_eq!(result.old_dll_renamed, 1);
    assert_eq!(result.new_dll_installed, 1);
    assert_eq!(
        fs::read(&registered).expect("installed TSF should read"),
        b"new-generation"
    );
    assert_eq!(
        fs::read_to_string(registered.parent().unwrap().join("fcitx5-tsf.generation"))
            .expect("generation marker should read"),
        "00000042\n"
    );
    assert!(
        update::install_tsf_dll_generation(&root.join("evil.dll"), &incoming, "00000042",).is_err()
    );

    let _ = fs::remove_dir_all(root);
}

#[cfg(windows)]
#[test]
fn install_cleanup_removes_only_idle_old_generations() {
    let root = std::env::temp_dir().join(format!(
        "fcitx5-package-core-install-cleanup-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    let generation_file = |generation: &str, relative: &str| {
        let path = root.join("runtime").join(generation).join(relative);
        fs::create_dir_all(path.parent().unwrap()).expect("generation directory");
        fs::write(&path, generation).expect("generation file");
        path
    };
    generation_file("aaaaaaaaaaaa", "bin/fcitx5-engine.exe");
    generation_file("aaaaaaaaaaaa", "share/fcitx5/data.txt");
    let busy = generation_file("bbbbbbbbbbbb", "lib/fcitx5/addon.dll");
    generation_file("cccccccccccc", "bin/fcitx5-engine.exe");
    fs::create_dir_all(root.join("runtime").join("Not-A-Generation")).unwrap();
    let moved = root.join("pending-delete/1/bin/fcitx5-config.exe");
    fs::create_dir_all(moved.parent().unwrap()).unwrap();
    fs::write(&moved, b"old").unwrap();
    let old_tsf = root.join("tsf/x64/fcitx5-tsf.old.aaaaaaaaaaaa.1.dll");
    fs::create_dir_all(old_tsf.parent().unwrap()).unwrap();
    fs::write(&old_tsf, b"old").unwrap();

    // Without a published current generation nothing under runtime is removed.
    let summary = update::cleanup_install_leftovers(&root).expect("cleanup");
    assert!(summary.generations_removed.is_empty());
    assert!(root.join("runtime/aaaaaaaaaaaa").is_dir());
    assert!(!root.join("pending-delete").exists());
    assert!(!old_tsf.exists());

    update::publish_runtime_generation(&root, "cccccccccccc", "build")
        .expect("current generation publishes");
    // An exclusive handle stands in for a loaded module of a running engine.
    let held = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&busy)
            .expect("busy module opens")
    };
    let summary = update::cleanup_install_leftovers(&root).expect("cleanup");
    assert_eq!(summary.generations_removed, vec!["aaaaaaaaaaaa".to_owned()]);
    assert_eq!(summary.generations_in_use, vec!["bbbbbbbbbbbb".to_owned()]);
    assert_eq!(summary.failed, 0);
    assert!(!root.join("runtime/aaaaaaaaaaaa").exists());
    assert!(busy.is_file());
    assert!(root
        .join("runtime/cccccccccccc/bin/fcitx5-engine.exe")
        .is_file());
    assert!(root.join("runtime/Not-A-Generation").is_dir());
    drop(held);

    let summary = update::cleanup_install_leftovers(&root).expect("cleanup");
    assert_eq!(summary.generations_removed, vec!["bbbbbbbbbbbb".to_owned()]);
    assert!(summary.generations_in_use.is_empty());
    assert!(!root.join("runtime/bbbbbbbbbbbb").exists());
    assert!(update::cleanup_install_leftovers(Path::new("relative")).is_err());
    let _ = fs::remove_dir_all(root);
}

#[cfg(windows)]
#[test]
fn runtime_generation_install_rejects_incomplete_payloads() {
    let root = std::env::temp_dir().join(format!(
        "fcitx5-package-core-runtime-contract-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("runtime fixture directory should create");
    let payload = root.join("payload-41");
    write_runtime_payload_for_test(&payload, "payload-41");
    let arm64 = [
        "fcitx5-tsf-arm64.dll",
        "fcitx5-tsf-x64.dll",
        "fcitx5-tsf.dll",
    ];
    fs::create_dir_all(payload.join("tsf/arm64")).expect("ARM64 fixture directory");
    for name in arm64 {
        fs::write(payload.join("tsf/arm64").join(name), name).expect("ARM64 fixture file");
    }
    let installed = update::install_runtime_generation(&root, &payload, "00000041", "build-41")
        .expect("complete runtime should install");
    assert_eq!(installed.runtime_installed, 1);
    assert_eq!(installed.tsf_x64_installed, 1);
    assert_eq!(installed.tsf_x86_installed, 1);
    assert_eq!(installed.current_published, 1);
    for name in arm64 {
        assert_eq!(
            fs::read_to_string(root.join("tsf/arm64").join(name)).expect("ARM64 TSF DLL"),
            name
        );
    }
    assert_eq!(
        fs::read_to_string(root.join("runtime/00000041/bin/fcitx5-engine.exe"))
            .expect("engine should be copied"),
        "payload-41"
    );
    let state = update::read_runtime_generation_state(&root).expect("runtime state should read");
    assert_eq!(ascii_buffer(&state.current_generation), "00000041");
    assert!(ascii_buffer(&state.previous_generation).is_empty());

    let incomplete = root.join("payload-42");
    write_runtime_payload_for_test(&incomplete, "payload-42");
    fs::remove_file(incomplete.join("tsf/x86/fcitx5-tsf.dll"))
        .expect("incomplete TSF should remove");
    assert!(
        update::install_runtime_generation(&root, &incomplete, "00000042", "build-42").is_err()
    );
    let state = update::read_runtime_generation_state(&root).expect("runtime state should read");
    assert_eq!(ascii_buffer(&state.current_generation), "00000041");
    assert!(!root.join("runtime/00000042").exists());

    let _ = fs::remove_dir_all(root);
}

#[test]
fn case_collision_corpus_matches_frozen_cpp_policy() {
    let sets = parse_collision_sets(CORPUS);
    assert!(
        sets.len() >= 2,
        "case collision corpus is unexpectedly small"
    );
    for paths in sets {
        let parsed: Vec<_> = paths
            .iter()
            .map(|path| {
                SafeRelativePackagePath::parse(path).expect("collision fixture path is valid")
            })
            .collect();
        assert!(
            has_windows_ordinal_case_collision(parsed.iter()),
            "case collision fixture did not collide: {paths:?}"
        );
    }
}

#[test]
fn strong_types_reject_invalid_identity_and_hashes() {
    assert!(PackageId::parse("fcitx5-rime").is_ok());
    assert!(PackageId::parse("Fcitx5-Rime").is_err());
    assert!(SafeRelativePackagePath::parse("bin/addon.dll").is_ok());
    assert!(SafeRelativePackagePath::parse("bin/CON").is_err());
    assert!(HexDigest32::parse(&"a".repeat(64)).is_ok());
    assert!(HexDigest32::parse("not-a-digest").is_err());
}

#[test]
fn provider_plum_policy_matches_frozen_cpp_boundary() {
    let root = std::env::temp_dir().join(format!("fcitx5-provider-policy-{}", std::process::id()));
    let provider = root.join("plum");
    let user = root.join("rime-user");
    let cache = root.join("cache");
    fs::create_dir_all(&provider).expect("provider fixture directory");
    fs::create_dir_all(&user).expect("user fixture directory");
    fs::create_dir_all(&cache).expect("cache fixture directory");
    fs::write(provider.join("rime-install.bat"), b"@exit /b 0\r\n")
        .expect("provider script fixture");

    let official = make_plum_plan(&provider, &user, &cache, ":preset")
        .expect("official preset should be accepted");
    assert_eq!(official.trust(), ProviderTrust::Official);
    assert_eq!(official.rime_user_directory(), user);
    assert_eq!(official.download_cache_directory(), cache);

    let community = make_plum_plan(&provider, &user, &cache, "someone/schema")
        .expect("community source shape should parse");
    assert_eq!(community.trust(), ProviderTrust::Unverified);

    assert!(make_plum_plan(&provider, Path::new(""), &cache, ":preset").is_err());
    assert!(make_plum_plan(&provider, &user, &cache, "repo & calc.exe").is_err());
    assert!(make_plum_plan(&provider, &user, &cache, "../evil").is_err());

    fs::remove_file(provider.join("rime-install.bat")).expect("remove script fixture");
    assert!(make_plum_plan(&provider, &user, &cache, ":preset").is_err());
    let _ = fs::remove_dir_all(root);
}

#[cfg(windows)]
#[test]
fn provider_runner_propagates_nonzero_and_times_out_without_live_input_data() {
    if provider_process_adapter::is_current_process_elevated() {
        return;
    }
    let root = std::env::temp_dir().join(format!("fcitx5-provider-runner-{}", std::process::id()));
    let provider = root.join("plum");
    let user = root.join("rime-user");
    let cache = root.join("cache");
    fs::create_dir_all(&provider).expect("provider fixture directory");
    fs::create_dir_all(&user).expect("user fixture directory");
    fs::create_dir_all(&cache).expect("cache fixture directory");

    fs::write(provider.join("rime-install.bat"), b"@exit /b 7\r\n")
        .expect("provider script fixture");
    let plan = make_plum_plan(&provider, &user, &cache, ":preset")
        .expect("nonzero provider plan should parse");
    let exit = run_plum_provider(&plan, false, std::time::Duration::from_secs(10))
        .expect("nonzero provider exit should propagate");
    assert_eq!(exit, 7);

    fs::write(
        provider.join("rime-install.bat"),
        b"@ping -n 6 127.0.0.1 >NUL\r\n@exit /b 0\r\n",
    )
    .expect("hung provider script fixture");
    let plan = make_plum_plan(&provider, &user, &cache, ":preset")
        .expect("timeout provider plan should parse");
    let error = run_plum_provider(&plan, false, std::time::Duration::from_millis(100))
        .expect_err("hung provider should time out");
    assert_eq!(error.code(), "provider_failed");
    assert!(error.to_string().contains("timed out"));

    let _ = fs::remove_dir_all(root);
}

#[test]
fn sha256_digest_matches_known_answers() {
    assert_eq!(
        sha256_digest(b"").as_str(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_digest(b"abc").as_str(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn blake3_digest_matches_known_answers() {
    assert_eq!(
        blake3_digest(b"").as_str(),
        "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
    );
    assert_eq!(
        blake3_digest(b"abc").as_str(),
        "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
    );
}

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

#[cfg(target_pointer_width = "64")]
const ARCHITECTURE: &str = "x64";
#[cfg(not(target_pointer_width = "64"))]
const ARCHITECTURE: &str = "x86";

fn manifest_v1(id: &str, version: &str, sha256: &str, size: u64) -> String {
    manifest_v1_with_dependencies_for(id, version, sha256, size, "[]")
}

fn manifest_v1_with_dependencies(dependencies: &str) -> String {
    manifest_v1_with_dependencies_for("fcitx5-rime", "1.0.0", &"a".repeat(64), 12, dependencies)
}

fn manifest_v1_with_dependencies_for(
    id: &str,
    version: &str,
    sha256: &str,
    size: u64,
    dependencies: &str,
) -> String {
    format!(
            "{{\"format_version\": 1,\"id\":\"{id}\",\"version\":\"{version}\",\"type\":\"addon\",\
             \"architecture\":\"{ARCHITECTURE}\",\"min_os\":\"6.1-sp1\",\"core_api\":\"1\",\
             \"addon_abi\":\"1\",\"dependencies\":{dependencies},\"license\":\"MIT\",\
             \"source_commit\":\"0123456789abcdef\",\"permissions\":[\"native-code\",\"input-data\"],\
             \"files\":[{{\"path\":\"bin/addon.dll\",\"size\":{size},\"sha256\":\"{sha256}\"}}],\
             \"key_id\":\"release-2026\"}}"
        )
}

fn manifest_v2(
    id: &str,
    version: &str,
    blake3: &str,
    size: u64,
    key_id: &str,
    sha256: Option<&str>,
) -> String {
    let sha256 = sha256.map_or(String::new(), |value| format!(",\"sha256\":\"{value}\""));
    format!(
        "{{\"format_version\": 2,\"id\":\"{id}\",\"version\":\"{version}\",\"type\":\"addon\",\
             \"architecture\":\"{ARCHITECTURE}\",\"min_os\":\"6.1-sp1\",\"core_api\":\"1\",\
             \"addon_abi\":\"1\",\"dependencies\":[],\"license\":\"MIT\",\
             \"source_commit\":\"0123456789abcdef\",\"runtime_abi\":\"1\",\
             \"runtime_build\":\"0123456789abcdef+tools/bootstrap-fcitx.ps1\",\
             \"source\":{{\"repository\":\"https://github.com/fcitx/fcitx5-rime.git\",\
             \"commit\":\"0123456789abcdef\",\"build_script\":\"tools/bootstrap-fcitx.ps1\"}},\
             \"data_policy\":{{\"program\":\"versioned\",\"user_data\":\"durable\"}},\
             \"permissions\":[\"native-code\",\"input-data\"],\
             \"payload\":[{{\"path\":\"bin/addon.dll\",\"size\":{size},\
             \"hashes\":{{\"blake3\":\"{blake3}\"{sha256}}}}}],\"key_id\":\"{key_id}\"}}"
    )
}

fn assert_manifest_error(code: &str, manifest: &str) {
    let error = parse_manifest(manifest).expect_err("manifest should be rejected");
    assert_eq!(error.code(), code);
}

fn assert_compatibility_error(manifest: &Manifest, architecture: &str) {
    assert_eq!(
        validate_manifest_compatibility(manifest, architecture)
            .expect_err("manifest should be incompatible")
            .code(),
        "incompatible_package"
    );
}

fn keyring_v2(mldsa: &[u8], slhdsa: &[u8]) -> String {
    format!(
        "{{\"format_version\":2,\
             \"policy\":{{\"official_required_signatures\":[\"mldsa65\"],\
             \"compatibility_hashes\":[\"sha256\"],\"default_payload_hash\":\"blake3\"}},\
             \"keys\":[\
             {{\"key_id\":\"official-2026-mldsa65\",\"algorithm\":\"mldsa65\",\
             \"status\":\"trusted\",\"public_key_base64\":\"{}\",\
             \"scope\":[\"repository\",\"package\"],\"channels\":[\"stable\"]}},\
             {{\"key_id\":\"official-2026-mldsa65-revoked\",\"algorithm\":\"mldsa65\",\
             \"status\":\"revoked\",\"public_key_base64\":\"{}\",\
             \"scope\":[\"repository\",\"package\"],\"channels\":[\"stable\"]}},\
             {{\"key_id\":\"official-2026-slh-dsa-recovery\",\
             \"algorithm\":\"slhdsa-sha2-128s\",\"status\":\"trusted\",\
             \"public_key_base64\":\"{}\",\"scope\":[\"repository\"],\
             \"channels\":[\"stable\"]}}]}}",
        base64_for_test(mldsa),
        base64_for_test(mldsa),
        base64_for_test(slhdsa)
    )
}

fn ed25519_test_key_pair() -> ed25519_compact::KeyPair {
    ed25519_compact::KeyPair::from_seed(ed25519_compact::Seed::new([7; 32]))
}

fn ed25519_key_json(pair: &ed25519_compact::KeyPair) -> String {
    format!(
        "{{\"key_id\":\"official-2026-ed25519\",\"algorithm\":\"ed25519\",\
             \"status\":\"trusted\",\"public_key_base64\":\"{}\",\
             \"scope\":[\"repository\",\"package\"],\"channels\":[\"stable\"]}}",
        base64_for_test(pair.pk.as_slice())
    )
}

fn signature_envelope(signed_object: &str, signatures: &[(&str, &str, &[u8])]) -> String {
    let entries: Vec<_> = signatures
        .iter()
        .map(|(key_id, algorithm, signature)| {
            format!(
                "{{\"key_id\":\"{key_id}\",\"algorithm\":\"{algorithm}\",\
                     \"signature_base64\":\"{}\"}}",
                base64_for_test(signature)
            )
        })
        .collect();
    format!(
        "{{\"format_version\":2,\"signed_object\":\"{signed_object}\",\
             \"canonicalization\":\"{SIGNATURE_ENVELOPE_CANONICALIZATION}\",\
             \"signatures\":[{}]}}",
        entries.join(",")
    )
}

fn repository_v2(
    repository_id: &str,
    channel: &str,
    mirror_id: &str,
    sequence: u64,
    expires_at: &str,
) -> String {
    let sha256 = "a".repeat(64);
    let targets_sha256 =
        sha256_digest(format!("fcitx5-rime\t1.0.0\t1\tx64\t{sha256}\n").as_bytes());
    format!(
            "{{\"format_version\":1,\"repository_id\":\"{repository_id}\",\
             \"channel\":\"{channel}\",\"mirror_id\":\"{mirror_id}\",\
             \"sequence\":{sequence},\"generated_at\":\"2026-08-17T00:00:00Z\",\
             \"expires_at\":\"{expires_at}\",\"key_id\":\"official-2026-mldsa65\",\
             \"targets\":{{\"count\":1,\"sha256\":\"{}\"}},\"packages\":[{{\
             \"id\":\"fcitx5-rime\",\"title\":\"Rime\",\"summary\":\"Rime input engine\",\
             \"version\":\"1.0.0\",\"release_sequence\":1,\"type\":\"addon\",\
             \"architecture\":\"x64\",\"download_url\":\"https://packages.example.invalid/fcitx5-rime.fcpkg\",\
             \"sha256\":\"{sha256}\",\"dependencies\":[]}}]}}",
            targets_sha256.as_str()
        )
}

#[cfg(windows)]
fn pqc_fixture_signer_path() -> Option<std::path::PathBuf> {
    std::env::var_os("FCITX_PQC_FIXTURE_SIGNER")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_file())
        .or_else(|| {
            [
                "out/build/windows-x64-dev/Debug/fcitx5-pqc-fixture-signer.exe",
                "out/build/windows-x86-dev/Debug/fcitx5-pqc-fixture-signer.exe",
                "out/build/windows-x64-release/Release/fcitx5-pqc-fixture-signer.exe",
                "out/build/windows-x86-release/Release/fcitx5-pqc-fixture-signer.exe",
            ]
            .iter()
            .map(std::path::PathBuf::from)
            .find(|path| path.is_file())
        })
}

#[cfg(windows)]
fn signed_package_manifest_fixture(
    directory: &std::path::Path,
    name: &str,
    manifest: &str,
) -> Option<(Vec<TrustedKey>, Vec<u8>)> {
    let signer = pqc_fixture_signer_path()?;
    let manifest_path = directory.join(format!("{name}.manifest.json"));
    let signature_path = directory.join(format!("{name}.manifest.sig.json"));
    let keyring_path = directory.join(format!("{name}.trusted-keys.json"));
    std::fs::write(&manifest_path, manifest).expect("fixture manifest should write");
    let output = std::process::Command::new(signer)
        .arg("--sign")
        .arg("package-manifest")
        .arg(&manifest_path)
        .arg(&signature_path)
        .arg(&keyring_path)
        .arg("official-test-2026-mldsa65")
        .output()
        .expect("fixture signer should run");
    assert!(
        output.status.success(),
        "fixture signer failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let keyring = std::fs::read_to_string(keyring_path).expect("fixture keyring should read");
    let keys = parse_trusted_keys(&keyring).expect("fixture keyring should parse");
    let signature = std::fs::read(signature_path).expect("fixture signature should read");
    Some((keys, signature))
}

fn assert_keyring_error(keyring: &str) {
    assert_eq!(
        parse_trusted_keys(keyring)
            .expect_err("keyring should be rejected")
            .code(),
        "invalid_keyring"
    );
}

fn assert_signature_error(envelope: &str, expected: SignedObject) {
    assert_eq!(
        parse_signature_envelope(envelope, expected)
            .expect_err("signature envelope should be rejected")
            .code(),
        "invalid_signature"
    );
}

fn assert_resolution_error(available: &[Manifest], requested_ids: &[&str]) {
    assert_eq!(
        resolve_exact_dependencies(available, requested_ids)
            .expect_err("resolution should fail")
            .code(),
        "resolution_failed"
    );
}

fn assert_payload_error(manifest: &Manifest, observed: &[PayloadEntry]) {
    assert_eq!(
        verify_payload_inventory(manifest, observed)
            .expect_err("payload inventory should be rejected")
            .code(),
        "payload_mismatch"
    );
}

fn assert_payload_digest_error(manifest: &Manifest, observed: &[PayloadDigestEntry]) {
    assert_eq!(
        verify_payload_digests(manifest, observed)
            .expect_err("payload digest should be rejected")
            .code(),
        "payload_mismatch"
    );
}

fn assert_payload_digest_error_for_bytes(manifest: &Manifest, observed: &[PayloadBytesEntry]) {
    assert_eq!(
        verify_payload_bytes(manifest, observed)
            .expect_err("payload bytes should be rejected")
            .code(),
        "payload_mismatch"
    );
}

fn assert_lockfile_error(lockfile: &str) {
    assert_eq!(
        parse_lockfile(lockfile)
            .expect_err("lockfile should be rejected")
            .code(),
        "invalid_lockfile"
    );
}

fn assert_archive_error(code: &str, manifest: &Manifest, entries: &[ArchiveEntry]) {
    assert_eq!(
        validate_archive_inventory(manifest, entries)
            .expect_err("archive inventory should be rejected")
            .code(),
        code
    );
}

fn assert_lifecycle_error(result_code: &str, result: Result<(), LifecycleError>) {
    assert_eq!(
        result.expect_err("lifecycle transition should fail").code(),
        result_code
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

fn lock_entry(id: &str, state: PackageLifecycleState) -> LockEntry {
    LockEntry::new(
        PackageId::parse(id).expect("id should parse"),
        "1.0.0".to_owned(),
        HexDigest32::parse(&"a".repeat(64)).expect("hash should parse"),
        state,
    )
}

fn base64_for_test(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        output.push(ALPHABET[(b0 >> 2) as usize] as char);
        output.push(ALPHABET[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            output.push(ALPHABET[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            output.push('=');
        }
        if chunk.len() > 2 {
            output.push(ALPHABET[(b2 & 0x3f) as usize] as char);
        } else {
            output.push('=');
        }
    }
    output
}

#[cfg(windows)]
fn write_store_zip_for_test(path: &std::path::Path, entries: &[(&str, &[u8])]) {
    let mut archive = Vec::new();
    let mut central_directory = Vec::new();
    for (name, contents) in entries {
        let offset = archive.len() as u32;
        let name_bytes = name.as_bytes();
        let crc = crc32_for_test(contents);
        push_u32_le(&mut archive, 0x0403_4b50);
        push_u16_le(&mut archive, 20);
        push_u16_le(&mut archive, 0);
        push_u16_le(&mut archive, 0);
        push_u16_le(&mut archive, 0);
        push_u16_le(&mut archive, 0);
        push_u32_le(&mut archive, crc);
        push_u32_le(&mut archive, contents.len() as u32);
        push_u32_le(&mut archive, contents.len() as u32);
        push_u16_le(&mut archive, name_bytes.len() as u16);
        push_u16_le(&mut archive, 0);
        archive.extend_from_slice(name_bytes);
        archive.extend_from_slice(contents);

        push_u32_le(&mut central_directory, 0x0201_4b50);
        push_u16_le(&mut central_directory, 20);
        push_u16_le(&mut central_directory, 20);
        push_u16_le(&mut central_directory, 0);
        push_u16_le(&mut central_directory, 0);
        push_u16_le(&mut central_directory, 0);
        push_u16_le(&mut central_directory, 0);
        push_u32_le(&mut central_directory, crc);
        push_u32_le(&mut central_directory, contents.len() as u32);
        push_u32_le(&mut central_directory, contents.len() as u32);
        push_u16_le(&mut central_directory, name_bytes.len() as u16);
        push_u16_le(&mut central_directory, 0);
        push_u16_le(&mut central_directory, 0);
        push_u16_le(&mut central_directory, 0);
        push_u16_le(&mut central_directory, 0);
        push_u32_le(&mut central_directory, 0);
        push_u32_le(&mut central_directory, offset);
        central_directory.extend_from_slice(name_bytes);
    }
    let central_offset = archive.len() as u32;
    let central_size = central_directory.len() as u32;
    archive.extend_from_slice(&central_directory);
    push_u32_le(&mut archive, 0x0605_4b50);
    push_u16_le(&mut archive, 0);
    push_u16_le(&mut archive, 0);
    push_u16_le(&mut archive, entries.len() as u16);
    push_u16_le(&mut archive, entries.len() as u16);
    push_u32_le(&mut archive, central_size);
    push_u32_le(&mut archive, central_offset);
    push_u16_le(&mut archive, 0);
    std::fs::write(path, archive).expect("ZIP fixture should write");
}

#[cfg(windows)]
fn crc32_for_test(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffff_u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = 0_u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

#[cfg(windows)]
fn push_u16_le(output: &mut Vec<u8>, value: u16) {
    output.extend_from_slice(&value.to_le_bytes());
}

#[cfg(windows)]
fn push_u32_le(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_le_bytes());
}

fn parse_path_cases(corpus: &str) -> Vec<(String, bool)> {
    corpus
        .lines()
        .filter_map(|line| {
            let path_start = line.find("\"path\": \"")? + "\"path\": \"".len();
            let path_end = find_json_string_end(line, path_start);
            let accepted_start = line.find("\"accepted\": ")? + "\"accepted\": ".len();
            let accepted = line[accepted_start..].starts_with("true");
            Some((unescape_json_string(&line[path_start..path_end]), accepted))
        })
        .collect()
}

fn parse_collision_sets(corpus: &str) -> Vec<Vec<String>> {
    corpus
        .lines()
        .filter_map(|line| {
            let paths_start = line.find("\"paths\": [")? + "\"paths\": [".len();
            let paths_end = line[paths_start..].find(']')? + paths_start;
            let inner = &line[paths_start..paths_end];
            let mut paths = Vec::new();
            let mut rest = inner;
            while let Some(start) = rest.find('"') {
                let value_start = start + 1;
                let value_end = find_json_string_end(rest, value_start);
                paths.push(unescape_json_string(&rest[value_start..value_end]));
                rest = &rest[value_end + 1..];
            }
            Some(paths)
        })
        .collect()
}

fn find_json_string_end(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let mut index = start;
    let mut escaped = false;
    while index < bytes.len() {
        let byte = bytes[index];
        if escaped {
            escaped = false;
        } else if byte == b'\\' {
            escaped = true;
        } else if byte == b'"' {
            return index;
        }
        index += 1;
    }
    panic!("unterminated JSON string in test corpus");
}

fn unescape_json_string(value: &str) -> String {
    let mut output = String::new();
    let mut chars = value.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            output.push(character);
            continue;
        }
        match chars.next().expect("dangling JSON escape") {
            '"' => output.push('"'),
            '\\' => output.push('\\'),
            '/' => output.push('/'),
            'b' => output.push('\u{0008}'),
            'f' => output.push('\u{000c}'),
            'n' => output.push('\n'),
            'r' => output.push('\r'),
            't' => output.push('\t'),
            'u' => {
                let mut hex = String::new();
                for _ in 0..4 {
                    hex.push(chars.next().expect("short JSON unicode escape"));
                }
                let codepoint = u32::from_str_radix(&hex, 16).expect("invalid JSON unicode escape");
                output.push(char::from_u32(codepoint).expect("invalid JSON unicode codepoint"));
            }
            other => panic!("unsupported JSON escape: {other}"),
        }
    }
    output
}
