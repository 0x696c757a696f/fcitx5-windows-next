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

mod deployment;
mod installation;
mod manifests;
mod repositories;
