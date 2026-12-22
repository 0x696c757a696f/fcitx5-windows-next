#![deny(unsafe_op_in_unsafe_fn)]

use super::*;

fn wide(value: &str) -> Vec<u16> {
    OsString::from(value).encode_wide().collect()
}

#[test]
fn startup_command_quotes_launcher_path() {
    let command = startup_command(OsString::from(r"C:\Program Files\Fcitx5\bin"));
    let mut trimmed = command;
    while trimmed.last().copied() == Some(0) {
        trimmed.pop();
    }
    assert_eq!(
        trimmed,
        wide(r#""C:\Program Files\Fcitx5\bin\fcitx5-launcher.exe" --background"#)
    );
}

#[test]
fn startup_json_preserves_control_contract() {
    assert_eq!(
        startup_json(true).as_slice(),
        br#"{"format_version":1,"enabled":true}"#
    );
    assert_eq!(
        startup_json(false).as_slice(),
        br#"{"format_version":1,"enabled":false}"#
    );
}

#[test]
fn system_locale_mapping_covers_phase_a_languages_and_falls_back_to_english() {
    let cases = [
        (0x0804, CONFIG_LOCALE_ZH_CN_FILE),
        (0x1004, CONFIG_LOCALE_ZH_CN_FILE),
        (0x0404, CONFIG_LOCALE_ZH_TW_FILE),
        (0x0c04, CONFIG_LOCALE_ZH_TW_FILE),
        (0x1404, CONFIG_LOCALE_ZH_TW_FILE),
        (0x0411, CONFIG_LOCALE_JA_JP_FILE),
        (0x0412, CONFIG_LOCALE_KO_KR_FILE),
        (0x042a, CONFIG_LOCALE_VI_VN_FILE),
        (0x041e, CONFIG_LOCALE_TH_TH_FILE),
        (0x045b, CONFIG_LOCALE_SI_LK_FILE),
    ];
    for (language, expected_file) in cases {
        assert_eq!(
            config_locale_file_for_system_language(language),
            expected_file,
            "Windows LANGID {language:#06x} should select its canonical locale file"
        );
    }
    assert_eq!(
        config_locale_file_for_system_language(0x040c),
        CONFIG_LOCALE_EN_US_FILE
    );
    assert_eq!(
        config_locale_file_for_system_language(LANG_CHINESE),
        CONFIG_LOCALE_EN_US_FILE
    );
}

#[test]
fn phase_a_locale_resources_are_utf8_complete_and_nonempty() {
    fn entries(bytes: &[u8]) -> std::collections::BTreeMap<&str, &str> {
        let document = std::str::from_utf8(bytes).expect("locale resource must be UTF-8");
        let mut lines = document.lines();
        assert_eq!(lines.next().map(str::trim), Some("{"));
        let mut result = std::collections::BTreeMap::new();
        let mut closed = false;
        for line in lines {
            let line = line.trim();
            if line == "}" {
                closed = true;
                break;
            }
            let line = line.strip_prefix(',').unwrap_or(line);
            let line = line.strip_suffix(',').unwrap_or(line);
            let (key, value) = line.split_once(':').expect("flat locale entry");
            let key = key
                .trim()
                .strip_prefix('"')
                .and_then(|key| key.strip_suffix('"'))
                .expect("quoted locale key");
            let value = value.trim();
            assert!(!value.is_empty(), "{key} must have a value");
            if key == "format_version" {
                assert_eq!(value, "1");
            } else {
                assert!(value.starts_with('"') && value.ends_with('"'));
                assert!(
                    !value[1..value.len() - 1].trim().is_empty(),
                    "{key} is blank"
                );
            }
            assert!(result.insert(key, value).is_none(), "duplicate key: {key}");
        }
        assert!(closed, "locale resource must close its JSON object");
        result
    }

    let canonical = entries(include_bytes!("../../../locales/en-US.json"));
    for (locale, bytes) in [
        (
            "zh-CN",
            include_bytes!("../../../locales/zh-CN.json") as &[u8],
        ),
        (
            "zh-TW",
            include_bytes!("../../../locales/zh-TW.json") as &[u8],
        ),
        (
            "ja-JP",
            include_bytes!("../../../locales/ja-JP.json") as &[u8],
        ),
        (
            "ko-KR",
            include_bytes!("../../../locales/ko-KR.json") as &[u8],
        ),
        (
            "vi-VN",
            include_bytes!("../../../locales/vi-VN.json") as &[u8],
        ),
        (
            "th-TH",
            include_bytes!("../../../locales/th-TH.json") as &[u8],
        ),
        (
            "si-LK",
            include_bytes!("../../../locales/si-LK.json") as &[u8],
        ),
    ] {
        let translated = entries(bytes);
        assert_eq!(
            translated.keys().collect::<Vec<_>>(),
            canonical.keys().collect::<Vec<_>>(),
            "{locale} keys must match en-US"
        );
    }
}

#[test]
fn addons_json_preserves_control_contract() {
    let id = b"pinyin";
    let name = "拼音".as_bytes();
    let category = b"InputMethod";
    let library = b"pinyin";
    let addon_type = b"SharedLibrary";
    let version = b"5.1";
    let empty_version = b"";
    let addons = [
        Fcitx5ControlAddonDescriptor {
            id: Fcitx5ControlUtf8::new(id),
            name: Fcitx5ControlUtf8::new(name),
            category: Fcitx5ControlUtf8::new(category),
            library: Fcitx5ControlUtf8::new(library),
            addon_type: Fcitx5ControlUtf8::new(addon_type),
            version: Fcitx5ControlUtf8::new(version),
            configurable: 1,
            on_demand: 0,
            library_present: 1,
        },
        Fcitx5ControlAddonDescriptor {
            id: Fcitx5ControlUtf8::new(b"test"),
            name: Fcitx5ControlUtf8::new(b"Test"),
            category: Fcitx5ControlUtf8::new(b"Module"),
            library: Fcitx5ControlUtf8::new(b""),
            addon_type: Fcitx5ControlUtf8::new(b"Static"),
            version: Fcitx5ControlUtf8::new(empty_version),
            configurable: 0,
            on_demand: 1,
            library_present: 0,
        },
    ];
    let json = addons_json(&addons).expect("addons should format");
    let text = String::from_utf8(json).expect("addons JSON should be UTF-8");
    assert!(text.starts_with(
            r#"{"format_version":1,"surface":"descriptor-inventory","typed_config":"not_available","addons":["#
        ));
    assert!(text.contains(r#""name":"拼音""#));
    assert!(text.contains(r#""version":"5.1""#));
    assert!(text.contains(r#""version":null"#));
    assert!(text.contains(r#""on_demand":true"#));
}

#[test]
fn empty_addons_json_preserves_control_contract() {
    assert_eq!(
            addons_json(&[]).as_deref(),
            Some(
                &br#"{"format_version":1,"surface":"descriptor-inventory","typed_config":"not_available","addons":[]}"#[..]
            )
        );
}

fn test_theme_record() -> Fcitx5ControlThemeRecord<'static> {
    Fcitx5ControlThemeRecord {
        id: Fcitx5ControlUtf8::new(b"builtin:default"),
        source: Fcitx5ControlUtf8::new(b"builtin"),
        name: Fcitx5ControlUtf8::new("默认".as_bytes()),
        version: Fcitx5ControlUtf8::new(b"1"),
        license: Fcitx5ControlUtf8::new(b"MIT"),
        description: Fcitx5ControlUtf8::new(b"default theme"),
    }
}

#[test]
fn themes_json_preserves_control_contract() {
    let theme = test_theme_record();
    let json = themes_json(&[theme]).expect("themes should format");
    let text = String::from_utf8(json).expect("themes JSON should be UTF-8");
    assert_eq!(
        text,
        r#"{"format_version":1,"themes":[{"id":"builtin:default","source":"builtin","name":"默认","version":"1","license":"MIT","description":"default theme"}]}"#
    );
    assert_eq!(
        themes_json(&[]).as_deref(),
        Some(&br#"{"format_version":1,"themes":[]}"#[..])
    );
}

#[test]
fn theme_detail_json_preserves_control_contract() {
    let detail = Fcitx5ControlThemeDetail {
        theme: test_theme_record(),
        has_light_branch: 1,
        has_dark_branch: 0,
    };
    let json = theme_detail_json(&detail).expect("theme detail should format");
    let text = String::from_utf8(json).expect("theme detail JSON should be UTF-8");
    assert!(text
        .starts_with(r#"{"format_version":1,"theme":{"id":"builtin:default","source":"builtin""#));
    assert!(text.contains(r#""has_light_branch":true"#));
    assert!(text.contains(r#""has_dark_branch":false"#));
    assert!(text.contains(r#""appearance.mode""#));
    assert!(text.contains(
            r#""security":{"script_allowed":false,"network_allowed":false,"unknown_fields":"reject","path_scope":"theme-directory"}"#
        ));
}

#[test]
fn packages_list_json_preserves_control_contract() {
    let id = b"fcitx5-rime";
    let title = b"Rime";
    let summary = b"Rime input method";
    let package_type = b"addon";
    let available = b"1.2.3";
    let installed = b"1.0.0";
    let state = b"enabled";
    let package = Fcitx5ControlPackageSummary {
        id: Fcitx5ControlUtf8::new(id),
        title: Fcitx5ControlUtf8::new(title),
        summary: Fcitx5ControlUtf8::new(summary),
        package_type: Fcitx5ControlUtf8::new(package_type),
        available_version: Fcitx5ControlUtf8::new(available),
        installed_version: Fcitx5ControlUtf8::new(installed),
        state: Fcitx5ControlUtf8::new(state),
        update_available: 1,
    };
    let list = Fcitx5ControlPackagesList {
        repository_available: 1,
        repository_error: Fcitx5ControlUtf8::new(b""),
        packages: std::slice::from_ref(&package),
    };
    let json = packages_list_json(&list).expect("packages list should format");
    let text = String::from_utf8(json).expect("packages list JSON should be UTF-8");
    assert_eq!(
        text,
        r#"{"format_version":1,"repository_available":true,"repository_error":null,"packages":[{"id":"fcitx5-rime","title":"Rime","summary":"Rime input method","type":"addon","available_version":"1.2.3","installed_version":"1.0.0","state":"enabled","update_available":true}]}"#
    );
}

#[test]
fn packages_list_json_preserves_null_fields() {
    let package = Fcitx5ControlPackageSummary {
        id: Fcitx5ControlUtf8::new(b"orphan"),
        title: Fcitx5ControlUtf8::new(b"orphan"),
        summary: Fcitx5ControlUtf8::new(b""),
        package_type: Fcitx5ControlUtf8::new(b"unknown"),
        available_version: Fcitx5ControlUtf8::new(b""),
        installed_version: Fcitx5ControlUtf8::new(b"1"),
        state: Fcitx5ControlUtf8::new(b""),
        update_available: 0,
    };
    let error = b"missing_key";
    let list = Fcitx5ControlPackagesList {
        repository_available: 0,
        repository_error: Fcitx5ControlUtf8::new(error),
        packages: std::slice::from_ref(&package),
    };
    let json = packages_list_json(&list).expect("packages list should format");
    let text = String::from_utf8(json).expect("packages list JSON should be UTF-8");
    assert!(text.contains(r#""repository_available":false"#));
    assert!(text.contains(r#""repository_error":"missing_key""#));
    assert!(text.contains(r#""available_version":null"#));
    assert!(text.contains(r#""state":null"#));
}

#[test]
#[allow(clippy::manual_c_str_literals)]
fn package_dependencies_json_preserves_control_contract() {
    let dependencies = [
        Fcitx5ControlPackageDependency {
            id: Fcitx5ControlUtf8::new(b"dep-one"),
            version: Fcitx5ControlUtf8::new(b"1.0"),
        },
        Fcitx5ControlPackageDependency {
            id: Fcitx5ControlUtf8::new(b"dep\"two"),
            version: Fcitx5ControlUtf8::new(b"2\\0"),
        },
    ];
    let json = package_dependencies_json(&dependencies).expect("dependencies should format");
    let text = String::from_utf8(json).expect("dependency JSON should be UTF-8");
    assert_eq!(
        text,
        r#"[{"id":"dep-one","version":"1.0"},{"id":"dep\"two","version":"2\\0"}]"#
    );
}

#[test]
fn string_array_json_preserves_control_contract() {
    let values = [
        Fcitx5ControlUtf8::new(b"input-data"),
        Fcitx5ControlUtf8::new(b"quotes\"ok"),
    ];
    let json = string_array_json(&values).expect("string array should format");
    let text = String::from_utf8(json).expect("string array JSON should be UTF-8");
    assert_eq!(text, r#"["input-data","quotes\"ok"]"#);
}

#[test]
fn config_surfaces_json_preserves_control_contract() {
    let owner = Fcitx5ControlUtf8::new(b"fcitx5-rime");
    let kinds = [
        Fcitx5ControlUtf8::new(b"fcitx-addon"),
        Fcitx5ControlUtf8::new(b"rime-data"),
    ];
    let json = config_surfaces_json(owner, &kinds).expect("surfaces should format");
    let text = String::from_utf8(json).expect("surfaces JSON should be UTF-8");
    assert_eq!(
        text,
        r#"[{"kind":"fcitx-addon","owner":"fcitx5-rime","schema":"generic-fcitx-config-v1"},{"kind":"rime-data","owner":"fcitx5-rime","schema":"generic-fcitx-config-v1"}]"#
    );
}

#[test]
fn theme_file_operations_are_rust_owned_and_scoped_to_user_theme_dir() {
    let root = std::env::temp_dir().join(format!(
        "fcitx5-control-core-theme-ops-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let install = root.join("install");
    let data = root.join("data");
    let builtin_dir = install.join("themes").join("default");
    std::fs::create_dir_all(&builtin_dir).expect("create builtin theme");
    let builtin_text = br##"
format_version = 1

[theme]
id = "builtin.default"
name = "Default"
version = "1"
license = "MIT"

[light.candidate.colors]
background = "#ffffffff"
"##;
    std::fs::write(builtin_dir.join(THEME_FILE_NAME), builtin_text).expect("write builtin theme");

    let imported = root.join("imported.toml");
    let imported_text = br##"
format_version = 1

[theme]
id = "soft-blue"
name = "Soft Blue"
version = "1"
license = "MIT"

[dark.candidate.colors]
background = "#101820ff"
"##;
    std::fs::write(&imported, imported_text).expect("write imported theme");
    let import_json = import_theme(&data, &imported).expect("import user theme");
    assert!(String::from_utf8(import_json)
        .expect("json")
        .contains(r#""operation":"import""#));
    assert!(data
        .join("themes")
        .join("soft-blue")
        .join(THEME_FILE_NAME)
        .exists());

    let exported = export_theme(&install, &data, "soft-blue").expect("export user theme");
    assert!(std::str::from_utf8(&exported)
        .expect("utf-8")
        .contains("Soft Blue"));
    let exported_file = root.join("exported-soft-blue.toml");
    let export_json = export_theme_to_file(&install, &data, "soft-blue", &exported_file)
        .expect("export user theme to file");
    assert!(String::from_utf8(export_json)
        .expect("json")
        .contains(r#""operation":"export""#));
    assert!(std::fs::read_to_string(&exported_file)
        .expect("read exported theme")
        .contains("Soft Blue"));

    duplicate_theme(&install, &data, "builtin:default", "default-copy")
        .expect("duplicate builtin theme into user scope");
    let copied = std::fs::read_to_string(
        data.join("themes")
            .join("default-copy")
            .join(THEME_FILE_NAME),
    )
    .expect("read duplicate");
    assert!(copied.contains("id = \"default-copy\""));
    assert_eq!(
        duplicate_theme(&install, &data, "builtin:default", "default-copy"),
        Err(CONTROL_THEME_OPERATION_ALREADY_EXISTS)
    );

    assert_eq!(
        delete_theme(&data, "builtin:default"),
        Err(CONTROL_THEME_OPERATION_READ_ONLY)
    );
    delete_theme(&data, "soft-blue").expect("delete user theme");
    assert!(!data.join("themes").join("soft-blue").exists());

    let unsafe_import = root.join("unsafe.toml");
    std::fs::write(
        &unsafe_import,
        br##"
format_version = 1
[theme]
id = "unsafe-theme"
name = "Unsafe"
version = "1"
license = "MIT"
script = "run-me.ps1"
"##,
    )
    .expect("write unsafe theme");
    assert_eq!(
        import_theme(&data, &unsafe_import),
        Err(CONTROL_THEME_OPERATION_UNSAFE_IMPORT)
    );

    let description_import = root.join("description.toml");
    std::fs::write(
        &description_import,
        br##"
format_version = 1
[theme]
id = "description-ok"
name = "Description OK"
version = "1"
license = "MIT"
description = "description is ordinary theme metadata"
"##,
    )
    .expect("write description theme");
    import_theme(&data, &description_import)
        .expect("description metadata must not trip executable hook checks");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn package_detail_json_preserves_control_contract() {
    let deps = br#"[{"id":"dep","version":"1"}]"#;
    let permissions = br#"["input-data"]"#;
    let surfaces =
        br#"[{"kind":"fcitx-addon","owner":"fcitx5-rime","schema":"generic-fcitx-config-v1"}]"#;
    let detail = Fcitx5ControlPackageDetail {
        repository_available: 1,
        repository_error: Fcitx5ControlUtf8::new(b""),
        id: Fcitx5ControlUtf8::new(b"fcitx5-rime"),
        title: Fcitx5ControlUtf8::new(b"Rime"),
        summary: Fcitx5ControlUtf8::new(b"Rime input method"),
        package_type: Fcitx5ControlUtf8::new(b"addon"),
        available_version: Fcitx5ControlUtf8::new(b"1.2.3"),
        installed_version: Fcitx5ControlUtf8::new(b"1.0.0"),
        state: Fcitx5ControlUtf8::new(b"enabled"),
        bundled: 0,
        update_available: 1,
        manifest_sha256: Fcitx5ControlUtf8::new(b"abc"),
        source_commit: Fcitx5ControlUtf8::new(b"def"),
        dependencies_json: Fcitx5ControlUtf8::new(deps),
        permissions_json: Fcitx5ControlUtf8::new(permissions),
        config_surface_json: Fcitx5ControlUtf8::new(surfaces),
    };
    let json = package_detail_json(&detail).expect("package detail should format");
    let text = String::from_utf8(json).expect("package detail JSON should be UTF-8");
    assert!(text.starts_with(r#"{"format_version":1,"repository_available":true"#));
    assert!(text.contains(r#""repository_error":null"#));
    assert!(text.contains(r#""update_available":true"#));
    assert!(text.contains(r#""manifest_sha256":"abc""#));
    assert!(text.contains(r#""dependencies":[{"id":"dep","version":"1"}]"#));
    assert!(text.contains(r#""permissions":["input-data"]"#));
    assert!(text.contains(r#""config_surface":[{"kind":"fcitx-addon""#));
}

#[test]
fn package_detail_json_preserves_nullable_fields() {
    let empty = Fcitx5ControlUtf8::new(b"");
    let array = Fcitx5ControlUtf8::new(b"[]");
    let detail = Fcitx5ControlPackageDetail {
        repository_available: 0,
        repository_error: Fcitx5ControlUtf8::new(b"missing_key"),
        id: Fcitx5ControlUtf8::new(b"bundled"),
        title: Fcitx5ControlUtf8::new(b"bundled"),
        summary: empty,
        package_type: Fcitx5ControlUtf8::new(b"addon"),
        available_version: empty,
        installed_version: empty,
        state: empty,
        bundled: 1,
        update_available: 0,
        manifest_sha256: empty,
        source_commit: empty,
        dependencies_json: array,
        permissions_json: array,
        config_surface_json: array,
    };
    let json = package_detail_json(&detail).expect("package detail should format");
    let text = String::from_utf8(json).expect("package detail JSON should be UTF-8");
    assert!(text.contains(r#""repository_error":"missing_key""#));
    assert!(text.contains(r#""available_version":null"#));
    assert!(text.contains(r#""manifest_sha256":null"#));
    assert!(text.contains(r#""bundled":true"#));
}

#[test]
fn schema_documents_typed_control_commands() {
    assert!(CONTROL_SCHEMA_JSON.contains(r#""format_version":1"#));
    assert!(!CONTROL_SCHEMA_JSON.contains(r#""set_presentation""#));
    assert!(CONTROL_SCHEMA_JSON.contains(r#""diagnostics_plan""#));
    assert!(CONTROL_SCHEMA_JSON.contains(r#""packages_repair""#));
    assert!(CONTROL_SCHEMA_JSON.contains(r#""package_network_owner":"fcitx5-downloader.exe""#));
    assert!(!CONTROL_SCHEMA_JSON.contains("sensitive_input\":true"));
}

#[test]
fn usage_documents_typed_control_commands() {
    assert!(CONTROL_USAGE_TEXT.starts_with("Usage: fcitx5-control "));
    assert!(CONTROL_USAGE_TEXT.contains("--diagnostics-plan"));
    assert!(CONTROL_USAGE_TEXT.contains("--packages-install ID"));
    assert!(!CONTROL_USAGE_TEXT.contains("--set-presentation"));
    assert!(CONTROL_USAGE_TEXT.ends_with("--schema|--version\n"));
}

#[test]
fn json_string_matches_control_output_contract() {
    assert_eq!(json_string(b"plain").as_deref(), Some(&b"\"plain\""[..]));
    assert_eq!(
        json_string(b"quote\"slash\\\n\t").as_deref(),
        Some(&br#""quote\"slash\\\n\t""#[..])
    );
    assert_eq!(
        json_string("企鹅".as_bytes()).as_deref(),
        Some(&b"\"\xe4\xbc\x81\xe9\xb9\x85\""[..])
    );
    assert_eq!(json_string(&[0x01]), None);
}

#[test]
fn status_json_preserves_reachable_control_contract() {
    let id = b"rime";
    let name = b"Rime";
    let native = "中州韵".as_bytes();
    let label = "中".as_bytes();
    let reason = b"manual";
    let data_root = b"C:/Users/Test/Fcitx5";
    let owner = b"builtin";
    let status = Fcitx5ControlStatus {
        launcher_reachable: 1,
        launcher_state: 2,
        engine_state: 3,
        current_input_method_id: Fcitx5ControlUtf8::new(id),
        current_input_method_name: Fcitx5ControlUtf8::new(name),
        current_input_method_native_name: Fcitx5ControlUtf8::new(native),
        current_input_method_short_label: Fcitx5ControlUtf8::new(label),
        config_valid: 1,
        tsf_guard_disabled: 1,
        tsf_guard_reason: Fcitx5ControlUtf8::new(reason),
        data_root: Fcitx5ControlUtf8::new(data_root),
        update_owner: Fcitx5ControlUtf8::new(owner),
    };
    let json = status_json(&status).expect("status should format");
    let text = String::from_utf8(json).expect("status JSON should be UTF-8");
    assert_eq!(
        text,
        r#"{"format_version":1,"launcher_reachable":true,"launcher_state":2,"engine_state":3,"current_input_method_id":"rime","current_input_method_name":"Rime","current_input_method_native_name":"中州韵","current_input_method_short_label":"中","config_valid":true,"tsf_guard_disabled":true,"tsf_guard_reason":"manual","data_root":"C:/Users/Test/Fcitx5","update_owner":"builtin"}"#
    );
}

#[test]
fn status_json_preserves_unreachable_null_fields() {
    let reason = b"";
    let data_root = br#"C:/Users/Test/Fcitx\"#;
    let owner = b"none";
    let empty = Fcitx5ControlUtf8::new(b"");
    let status = Fcitx5ControlStatus {
        launcher_reachable: 0,
        launcher_state: 9,
        engine_state: 9,
        current_input_method_id: empty,
        current_input_method_name: empty,
        current_input_method_native_name: empty,
        current_input_method_short_label: empty,
        config_valid: 0,
        tsf_guard_disabled: 0,
        tsf_guard_reason: Fcitx5ControlUtf8::new(reason),
        data_root: Fcitx5ControlUtf8::new(data_root),
        update_owner: Fcitx5ControlUtf8::new(owner),
    };
    let json = status_json(&status).expect("status should format");
    let text = String::from_utf8(json).expect("status JSON should be UTF-8");
    assert!(text.contains(r#""launcher_reachable":false"#));
    assert!(text.contains(r#""launcher_state":null"#));
    assert!(text.contains(r#""current_input_method_id":null"#));
    assert!(text.contains(r#""config_valid":false"#));
    assert!(text.contains(r#""data_root":"C:/Users/Test/Fcitx\\","#));
}

fn status_fixture(
    launcher_reachable: bool,
    config_valid: bool,
    tsf_guard_disabled: bool,
    tsf_guard_reason: &[u8],
) -> Fcitx5ControlStatus<'_> {
    let id = b"rime";
    let name = b"Rime";
    let native = "中州韵".as_bytes();
    let label = "中".as_bytes();
    let data_root = b"C:/Users/Test/Fcitx5";
    let owner = b"builtin";
    Fcitx5ControlStatus {
        launcher_reachable: launcher_reachable as u8,
        launcher_state: 2,
        engine_state: 3,
        current_input_method_id: Fcitx5ControlUtf8::new(id),
        current_input_method_name: Fcitx5ControlUtf8::new(name),
        current_input_method_native_name: Fcitx5ControlUtf8::new(native),
        current_input_method_short_label: Fcitx5ControlUtf8::new(label),
        config_valid: config_valid as u8,
        tsf_guard_disabled: tsf_guard_disabled as u8,
        tsf_guard_reason: Fcitx5ControlUtf8::new(tsf_guard_reason),
        data_root: Fcitx5ControlUtf8::new(data_root),
        update_owner: Fcitx5ControlUtf8::new(owner),
    }
}

#[test]
fn diagnostics_plan_json_preserves_good_health_contract() {
    let status = status_fixture(true, true, false, b"");
    let json = diagnostics_plan_json(&status).expect("diagnostics plan should format");
    let text = String::from_utf8(json).expect("diagnostics plan should be UTF-8");
    assert_eq!(
        text,
        r#"{"format_version":1,"surface":"diagnostics","sensitive_input":false,"overall":"ok","checks":[{"id":"launcher","state":"ok","detail":"reachable","repair_action":null},{"id":"config","state":"ok","detail":"valid","repair_action":null},{"id":"tsf_guard","state":"ok","detail":"enabled","repair_action":null}],"repair":{"mode":"dry_run","result":"not_run","actions":[]}}"#
    );
}

#[test]
fn diagnostics_plan_json_preserves_bad_health_repair_dry_run_contract() {
    let reason = b"manual \"disable\"\\line\nnext";
    let status = status_fixture(false, false, true, reason);
    let json = diagnostics_plan_json(&status).expect("diagnostics plan should format");
    let text = String::from_utf8(json).expect("diagnostics plan should be UTF-8");
    assert!(text.contains(r#""surface":"diagnostics""#));
    assert!(text.contains(r#""sensitive_input":false"#));
    assert!(text.contains(r#""overall":"error""#));
    assert!(text.contains(
            r#"{"id":"launcher","state":"error","detail":"unreachable","repair_action":"restart_engine"}"#
        ));
    assert!(text.contains(
            r#"{"id":"config","state":"error","detail":"invalid_config","repair_action":"validate_config"}"#
        ));
    assert!(text.contains(
            r#"{"id":"tsf_guard","state":"warning","detail":"manual \"disable\"\\line\nnext","repair_action":"reset_tsf_guard"}"#
        ));
    assert!(text.contains(r#""repair":{"mode":"dry_run","result":"not_run","actions":["#));
    assert!(text.contains(
            r#"{"id":"restart_engine","kind":"control","command":"--restart-engine","destructive":false}"#
        ));
    assert!(text.contains(
            r#"{"id":"validate_config","kind":"control","command":"--validate-config","destructive":false}"#
        ));
    assert!(text.contains(
            r#"{"id":"reset_tsf_guard","kind":"control","command":"--reset-tsf-guard","destructive":false}"#
        ));
    assert!(!text.contains("raw_key"));
    assert!(!text.contains("preedit"));
    assert!(!text.contains("candidate"));
    assert!(!text.contains("commit"));
    assert!(!text.contains("user_dictionary"));
}

#[test]
fn atomic_config_file_write_matches_cpp_contract() {
    let root = std::env::temp_dir().join(format!(
        "fcitx5-control-core-atomic-write-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let destination = root.join("nested").join("config.toml");

    atomic_write_utf8_file(destination.clone(), b"first = true\n").expect("initial atomic write");
    assert_eq!(
        std::fs::read(&destination).expect("read initial content"),
        b"first = true\n"
    );

    let replacement = b"second = true\n";
    atomic_write_utf8_file(destination.clone(), replacement).expect("replacing write");
    assert_eq!(
        std::fs::read(&destination).expect("read replacement content"),
        replacement
    );
    let leftovers = std::fs::read_dir(destination.parent().expect("parent exists"))
        .expect("read parent directory")
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .count();
    assert_eq!(leftovers, 0);
    assert!(atomic_write_utf8_file(PathBuf::new(), replacement).is_err());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn bounded_file_read_matches_cpp_contract() {
    let root = std::env::temp_dir().join(format!(
        "fcitx5-control-core-bounded-read-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create test root");
    let path = root.join("config.toml");
    std::fs::write(&path, b"format_version = 1\n").expect("write test file");
    assert_eq!(
        read_file_bounded(path.clone(), 256 * 1024).expect("read bounded file"),
        b"format_version = 1\n"
    );
    assert_eq!(
        read_file_bounded(path.clone(), 4).expect_err("too large should fail"),
        CONTROL_FILE_READ_INVALID_FILE
    );
    assert_eq!(
        read_file_bounded(root.join("missing.toml"), 256 * 1024).expect_err("missing should fail"),
        CONTROL_FILE_READ_INVALID_FILE
    );

    let empty_path = root.join("empty");
    std::fs::write(&empty_path, b"").expect("write empty file");
    assert_eq!(
        read_file_bounded(empty_path, 256 * 1024).expect("read empty file"),
        b""
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn theme_discovery_matches_windinput_style_contract() {
    let install_root = PathBuf::from(r"C:\Fcitx5");
    let data_root = PathBuf::from(r"C:\Users\Alice\AppData\Roaming\Fcitx5");
    let theme_dir = data_root.join("themes").join("solar");
    assert_eq!(
        fcitx5_config_core::builtin_theme_file(&install_root, "builtin:default"),
        Some(
            install_root
                .join("themes")
                .join("default")
                .join(THEME_FILE_NAME)
        )
    );
    assert_eq!(user_themes_dir(&data_root), Some(data_root.join("themes")));
    assert_eq!(
        theme_file_path(&theme_dir),
        Some(theme_dir.join(THEME_FILE_NAME))
    );
    assert!(
        fcitx5_config_core::builtin_theme_file(std::path::Path::new(""), "builtin:default")
            .is_none()
    );
    assert!(user_themes_dir(std::path::Path::new("")).is_none());
    assert!(theme_file_path(std::path::Path::new("")).is_none());

    let temp = std::env::temp_dir().join(format!(
        "fcitx5_control_theme_discovery_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(temp.join("data").join("themes").join("solar")).unwrap();
    std::fs::create_dir_all(temp.join("data").join("themes").join("Bad")).unwrap();
    let install = temp.join("install");
    std::fs::create_dir_all(&install).unwrap();

    let entries = discover_themes(&install, &temp.join("data"));
    assert_eq!(
        entries.len(),
        fcitx5_config_core::BUILTIN_THEME_NAMES.len() + 1
    );
    assert!(entries.iter().any(|entry| {
        entry.id == "builtin:default"
            && entry.source == "builtin"
            && entry.path.ends_with(r"themes\default\theme.toml")
    }));
    assert!(entries.iter().any(|entry| {
        entry.id == "solar" && entry.source == "user" && entry.path.ends_with("theme.toml")
    }));
    assert!(!entries.iter().any(|entry| entry.id == "Bad"));

    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn theme_summary_parse_matches_control_contract() {
    let text = br##"
format_version = 1

[theme]
id = "builtin.default"
name = "Default"
version = "1"
license = "LGPL-2.1-or-later"
description = "Built in"

[common.candidate.geometry]
margin = 8

[light.candidate.colors]
background = "#ffffff"

[dark.candidate.colors]
background = "#000000"
"##;
    let summary = parse_theme_summary(text).unwrap();
    assert_eq!(summary.id, "builtin.default");
    assert_eq!(summary.name, "Default");
    assert_eq!(summary.version, "1");
    assert_eq!(summary.license, "LGPL-2.1-or-later");
    assert_eq!(summary.description, "Built in");
    assert!(summary.has_light_branch);
    assert!(summary.has_dark_branch);

    assert!(parse_theme_summary(
        br##"
format_version = 2
[theme]
id = "solar"
name = "Solar"
version = "1"
license = "MIT"
"##
    )
    .is_none());
    assert!(parse_theme_summary(
        br##"
format_version = 1
unexpected = true
[theme]
id = "solar"
name = "Solar"
version = "1"
license = "MIT"
"##
    )
    .is_none());
    assert!(parse_theme_summary(
        br##"
format_version = 1
[theme]
id = "Bad ID"
name = "Solar"
version = "1"
license = "MIT"
"##
    )
    .is_none());
    assert!(parse_theme_summary(
        br##"
format_version = 1
[theme]
id = "solar"
name = "Solar"
version = "1"
[light]
"##
    )
    .is_none());
}

#[test]
fn theme_path_resolve_matches_windinput_style_contract() {
    let install = std::path::PathBuf::from(r"C:\Program Files\Fcitx5");
    let data = std::path::PathBuf::from(r"C:\Users\Alice\AppData\Local\Fcitx5");

    let builtin = resolve_theme_path(&install, &data, "builtin:default", true).unwrap();
    assert!(builtin.ends_with(r"themes\default\theme.toml"));
    assert!(resolve_theme_path(&install, &data, "solar", true).is_none());

    let user = resolve_theme_path(&install, &data, "eosphoros-night", false).unwrap();
    assert!(user.ends_with(r"themes\eosphoros-night\theme.toml"));
    assert!(resolve_theme_path(&install, &data, "Bad ID", false).is_none());
    assert!(resolve_theme_path(&install, &std::path::PathBuf::new(), "solar", false).is_none());
}

#[test]
fn addon_metadata_bool_matches_cpp_contract() {
    assert!(addon_metadata_bool(b"True"));
    assert!(addon_metadata_bool(b"true"));
    assert!(addon_metadata_bool(b"1"));
    assert!(!addon_metadata_bool(b"TRUE"));
    assert!(!addon_metadata_bool(b"false"));
    assert!(!addon_metadata_bool(b"0"));
    assert!(!addon_metadata_bool(b""));
}

#[test]
fn repository_metadata_url_matches_cpp_contract() {
    let base = wide("https://packages.example/v1/dev///");
    assert_eq!(
        String::from_utf16(&repository_metadata_url(&base, b"index.json").unwrap()).unwrap(),
        "https://packages.example/v1/dev/index.json"
    );
    assert_eq!(
        String::from_utf16(&repository_metadata_url(&base, b"index.sig.json").unwrap()).unwrap(),
        "https://packages.example/v1/dev/index.sig.json"
    );
    assert!(repository_metadata_url(&base, b"nested/index.json").is_none());
}

#[test]
fn repository_default_base_url_points_at_the_builds_own_release() {
    let expected = format!(
        "https://github.com/0x696c757a696f/fcitx5-windows-next/releases/download/v{}",
        option_env!("FCITX_WINDOWS_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(
        String::from_utf16(&repository_default_base_url(b"stable").unwrap()).unwrap(),
        expected
    );
    assert_eq!(
        String::from_utf16(&repository_default_base_url(b"").unwrap()).unwrap(),
        expected
    );
    assert!(repository_default_base_url(b"bad/channel").is_none());
}

#[test]
fn tsf_guard_json_preserves_control_contract() {
    let reason = b"manual \"disable\"";
    let marker = br#"C:/Users/Test/Fcitx5/tsf-guard.txt"#;
    let status = Fcitx5ControlTsfGuard {
        disabled: 1,
        reason: Fcitx5ControlUtf8::new(reason),
        marker_path: Fcitx5ControlUtf8::new(marker),
    };
    let json = tsf_guard_json(&status).expect("guard status should format");
    let text = String::from_utf8(json).expect("guard JSON should be UTF-8");
    assert_eq!(
        text,
        r#"{"format_version":1,"disabled":true,"reason":"manual \"disable\"","marker_path":"C:/Users/Test/Fcitx5/tsf-guard.txt"}"#
    );
}

#[test]
fn live_status_reports_the_engine_input_method() {
    let live = ControlLiveStatus {
        launcher_state: 2,
        engine_state: 3,
        input_method_id: b"hangul".to_vec(),
        input_method_name: b"Hangul".to_vec(),
        input_method_native_name: "한국어".as_bytes().to_vec(),
        input_method_short_label: "한".as_bytes().to_vec(),
    };
    let text = control_status_json("C:/data", true, Some(&live)).expect("status json");
    assert!(text.contains(r#""launcher_reachable":true,"launcher_state":2,"engine_state":3"#));
    assert!(text.contains(r#""current_input_method_id":"hangul""#));
    let offline = control_status_json("C:/data", true, None).expect("status json");
    assert!(offline.contains(r#""launcher_reachable":false"#));
    assert!(offline.contains(r#""current_input_method_id":null"#));
}
