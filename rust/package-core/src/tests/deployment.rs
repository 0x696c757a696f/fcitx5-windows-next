#![forbid(unsafe_code)]

//! Deployment state, runtime generations and cleanup.

use super::*;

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
