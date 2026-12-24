#![forbid(unsafe_code)]

use super::*;

pub(super) struct TempDir(PathBuf);

impl TempDir {
    pub(super) fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("fcitx5-rime-schemes-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) const LUNA: &str = "# Rime schema\n# encoding: utf-8\n\nschema:\n  schema_id: luna_pinyin\n  name: 朙月拼音\n  version: \"0.26\"\n  author:\n    - name: x\n\nswitches:\n  - name: ascii_mode\n";

#[test]
fn reads_the_scheme_id_and_name() {
    assert_eq!(
        parse_scheme(LUNA),
        Some(("luna_pinyin".to_owned(), "朙月拼音".to_owned()))
    );
    assert_eq!(
        parse_scheme("schema:\n    schema_id: 'wubi86'   \n    name: \"五笔 86\" # x\n"),
        Some(("wubi86".to_owned(), "五笔 86".to_owned()))
    );
    assert_eq!(parse_scheme("switches:\n  - name: x\n"), None);
    // `name` of a nested author does not count.
    assert_eq!(
        parse_scheme("schema:\n  author:\n    name: a\n  schema_id: t\n"),
        Some(("t".to_owned(), "t".to_owned()))
    );
}

#[test]
fn reads_schema_lists() {
    let default = "config_version: \"0.40\"\n\nschema_list:\n  - schema: luna_pinyin\n  - {schema: cangjie5}\n  # - schema: wubi86\n  - schema: terra_pinyin  # 地球\n\nswitcher:\n  caption: x\n";
    assert_eq!(
        default_schema_list(default).unwrap(),
        ["luna_pinyin", "cangjie5", "terra_pinyin"]
    );
    let indentless = "schema_list:\n- schema: a\n- schema: b\nmenu:\n  page_size: 5\n";
    assert_eq!(default_schema_list(indentless).unwrap(), ["a", "b"]);
    assert_eq!(default_schema_list("menu:\n  page_size: 5\n"), None);
}

#[test]
fn writes_the_list_into_a_new_file() {
    let text = with_schema_list("", &["rime_ice".to_owned(), "wubi86".to_owned()]).unwrap();
    assert_eq!(
        text,
        "patch:\n  schema_list:\n    - schema: rime_ice\n    - schema: wubi86\n"
    );
    assert_eq!(custom_schema_list(&text).unwrap(), ["rime_ice", "wubi86"]);
}

#[test]
fn replaces_only_the_list_and_keeps_other_patches() {
    let existing = "# my patches\npatch:\n    \"menu/page_size\": 7\n    schema_list:\n      - schema: a\n      - schema: b\n    # keep me\n    switcher/hotkeys:\n      - F4\nother: 1\n";
    let text = with_schema_list(existing, &["c".to_owned()]).unwrap();
    assert_eq!(
        text,
        "# my patches\npatch:\n    \"menu/page_size\": 7\n    schema_list:\n      - schema: c\n    # keep me\n    switcher/hotkeys:\n      - F4\nother: 1\n"
    );
    let added = with_schema_list("patch:\n  key_binder/bindings: []\n", &["a".to_owned()]).unwrap();
    assert_eq!(
        added,
        "patch:\n  schema_list:\n    - schema: a\n  key_binder/bindings: []\n"
    );
    let appended = with_schema_list("customization:\n  version: 1\n", &["a".to_owned()]).unwrap();
    assert_eq!(
        appended,
        "customization:\n  version: 1\n\npatch:\n  schema_list:\n    - schema: a\n"
    );
    assert_eq!(with_schema_list("patch: {schema_list: []}\n", &[]), None);
}

#[test]
fn finds_installed_and_enabled_schemes() {
    let user = TempDir::new("user");
    let shared = TempDir::new("shared");
    fs::write(shared.0.join("luna_pinyin.schema.yaml"), LUNA).unwrap();
    fs::write(
        shared.0.join("cangjie5.schema.yaml"),
        "schema:\n  schema_id: cangjie5\n  name: 倉頡五代\n",
    )
    .unwrap();
    fs::write(
        shared.0.join("default.yaml"),
        "schema_list:\n  - schema: luna_pinyin\n",
    )
    .unwrap();
    fs::write(
        user.0.join("luna_pinyin.schema.yaml"),
        "schema:\n  schema_id: luna_pinyin\n  name: 我的明月\n",
    )
    .unwrap();
    let schemes = installed_schemes(&user.0, &shared.0);
    assert_eq!(
        schemes,
        [
            Scheme {
                id: "luna_pinyin".to_owned(),
                name: "我的明月".to_owned(),
                user: true
            },
            Scheme {
                id: "cangjie5".to_owned(),
                name: "倉頡五代".to_owned(),
                user: false
            },
        ]
    );
    assert_eq!(enabled_schemes(&user.0, &shared.0), ["luna_pinyin"]);
    save_enabled_schemes(&user.0, &["cangjie5".to_owned(), "luna_pinyin".to_owned()]).unwrap();
    assert_eq!(
        enabled_schemes(&user.0, &shared.0),
        ["cangjie5", "luna_pinyin"]
    );
}

#[test]
fn keeps_an_unreadable_patch_file_as_a_backup() {
    let user = TempDir::new("backup");
    fs::write(user.0.join(DEFAULT_CUSTOM), "patch: {a: 1}\n").unwrap();
    save_enabled_schemes(&user.0, &["a".to_owned()]).unwrap();
    assert_eq!(
        fs::read_to_string(user.0.join("default.custom.yaml.bak")).unwrap(),
        "patch: {a: 1}\n"
    );
    assert_eq!(enabled_schemes(&user.0, Path::new("")), ["a"]);
}

#[test]
fn picks_the_scheme_files_of_a_repository() {
    let user = TempDir::new("targets");
    let target = |relative: &str| scheme_file_target(&user.0, relative);
    assert_eq!(
        target("rime_ice.schema.yaml"),
        Some(user.0.join("rime_ice.schema.yaml"))
    );
    assert_eq!(
        target("cn_dicts/8105.dict.yaml"),
        Some(user.0.join("cn_dicts").join("8105.dict.yaml"))
    );
    assert_eq!(
        target("lua/date.lua"),
        Some(user.0.join("lua").join("date.lua"))
    );
    assert_eq!(
        target("opencc/emoji.json"),
        Some(user.0.join("opencc").join("emoji.json"))
    );
    assert_eq!(target("zh.ico"), Some(user.0.join("zh.ico")));
    assert_eq!(
        target("icons/en.ICO"),
        Some(user.0.join("icons").join("en.ICO"))
    );
    for skipped in [
        "README.md",
        "LICENSE",
        "LICENSE.txt",
        ".github/workflows/x.yaml",
        "others/recipes/full.recipe.yaml",
        "recipe.yaml",
        "demo.png",
        "../escape.yaml",
        "a/../../escape.yaml",
        "C:/x.yaml",
        "",
    ] {
        assert_eq!(target(skipped), None, "{skipped}");
    }
    assert!(target("default.custom.yaml").is_some());
    fs::write(user.0.join("default.custom.yaml"), "patch:\n").unwrap();
    assert_eq!(target("default.custom.yaml"), None);
}

#[test]
fn adds_and_removes_the_grammar_patch() {
    let settings = ["grammar/rear_penalty: -18"];
    let qwen = Some("qwen14b-zh-hans");
    let fresh = grammar_patch(None, qwen, &settings).expect("new file");
    assert_eq!(
        fresh,
        "patch:\n  grammar/language: qwen14b-zh-hans\n  grammar/rear_penalty: -18\n"
    );
    let mine = "# mine\npatch:\n  menu/page_size: 9\n";
    let merged = grammar_patch(Some(mine), qwen, &settings).unwrap();
    assert_eq!(
        merged,
        format!(
            "# mine\npatch:\n{}  menu/page_size: 9\n",
            &fresh["patch:\n".len()..]
        )
    );
    // Turning it off leaves the user's own lines.
    assert_eq!(
        grammar_patch(Some(&merged), None, &settings).as_deref(),
        Some(mine)
    );
    assert_eq!(grammar_patch(Some(mine), None, &settings), None);
    // Another model replaces the one this page set.
    let wanxiang = grammar_patch(None, Some("wanxiang-lts-zh-hans"), &settings).unwrap();
    assert_eq!(
        grammar_patch(Some(&wanxiang), qwen, &settings).as_deref(),
        Some(fresh.as_str())
    );
    assert_eq!(grammar_patch(Some(&fresh), qwen, &settings), None);
    // The user's own grammar and inline patches are left alone.
    assert_eq!(
        grammar_patch(Some("patch:\n  grammar/language: mine\n"), qwen, &settings),
        None
    );
    assert_eq!(
        grammar_patch(Some("patch: {menu/page_size: 9}\n"), qwen, &settings),
        None
    );
    assert_eq!(
        grammar_patch(Some("# only a comment"), qwen, &settings).unwrap(),
        format!("# only a comment\n{fresh}")
    );
}

#[test]
fn switches_the_grammar_model_for_installed_schemes() {
    let user = TempDir::new("grammar-user");
    let shared = TempDir::new("grammar-shared");
    // 白霜 shipped, 雾凇 downloaded, and a double_pinyin that is not 雾凇's.
    fs::write(
        shared.0.join("rime_frost.schema.yaml"),
        "translator:\n  dictionary: rime_frost\n",
    )
    .unwrap();
    fs::write(
        user.0.join("rime_ice.schema.yaml"),
        "translator:\n  dictionary: rime_ice\n",
    )
    .unwrap();
    fs::write(
        user.0.join("double_pinyin.schema.yaml"),
        "translator:\n  dictionary: other\n",
    )
    .unwrap();
    fs::write(
        user.0.join("rime_ice.custom.yaml"),
        "patch:\n  menu/page_size: 9\n",
    )
    .unwrap();
    fs::write(user.0.join(QWEN_GRAMMAR.file_name), "model").unwrap();

    assert_eq!(
        set_grammar(&user.0, &shared.0, Some(&QWEN_GRAMMAR)).unwrap(),
        2
    );
    assert_eq!(
        enabled_grammar(&user.0).map(|m| m.file_name),
        Some(QWEN_GRAMMAR.file_name)
    );
    let ice = fs::read_to_string(user.0.join("rime_ice.custom.yaml")).unwrap();
    assert!(ice.contains("  grammar/language: qwen14b-zh-hans\n"));
    assert!(ice.contains("  menu/page_size: 9\n"));
    let frost = fs::read_to_string(user.0.join("rime_frost.custom.yaml")).unwrap();
    assert!(frost.contains("  grammar/collocation_max_length: 5\n"));
    assert!(!user.0.join("double_pinyin.custom.yaml").exists());

    set_grammar(&user.0, &shared.0, Some(&WANXIANG_GRAMMAR)).unwrap();
    let ice = fs::read_to_string(user.0.join("rime_ice.custom.yaml")).unwrap();
    assert!(ice.contains("  grammar/language: wanxiang-lts-zh-hans\n"));
    assert!(!ice.contains("qwen"));

    set_grammar(&user.0, &shared.0, None).unwrap();
    assert_eq!(enabled_grammar(&user.0).map(|m| m.file_name), None);
    assert_eq!(
        fs::read_to_string(user.0.join("rime_ice.custom.yaml")).unwrap(),
        "patch:\n  menu/page_size: 9\n"
    );
    assert_eq!(
        fs::read_to_string(user.0.join("rime_frost.custom.yaml")).unwrap(),
        "patch:\n"
    );
}

#[test]
fn picks_the_release_zip_by_name() {
    let release = r#"{"tag_name":"v3.13.0","assets":[
        {"name":"guanghua_v3.13.0.zip","browser_download_url":"https://github.com/forfudan/yuhao-ime-release/releases/download/v3.13.0/guanghua_v3.13.0.zip"},
        {"name":"xingchen_v3.13.0.zip","browser_download_url":"https://github.com/forfudan/yuhao-ime-release/releases/download/v3.13.0/xingchen_v3.13.0.zip"}
    ]}"#;
    assert_eq!(
        release_asset_url(release, "xingchen_v").as_deref(),
        Some("https://github.com/forfudan/yuhao-ime-release/releases/download/v3.13.0/xingchen_v3.13.0.zip")
    );
    assert_eq!(release_asset_url(release, "riyue_v"), None);
    assert_eq!(release_asset_url("not json", "xingchen_v"), None);
}

#[test]
fn finds_the_archive_root() {
    let names = [
        "rime-ice-main/".to_owned(),
        "rime-ice-main/rime_ice.schema.yaml".to_owned(),
        "rime-ice-main/cn_dicts/base.dict.yaml".to_owned(),
    ];
    assert_eq!(archive_root(&names).as_deref(), Some("rime-ice-main/"));
    // Schemes kept in a subfolder, next to build files.
    let names = [
        "Onion_Rime_Files-main/README.md".to_owned(),
        "Onion_Rime_Files-main/squirrel_compile_files/a.yaml".to_owned(),
        "Onion_Rime_Files-main/rimefiles/bopomo_onion.schema.yaml".to_owned(),
        "Onion_Rime_Files-main/rimefiles/lua/x.lua".to_owned(),
        "Onion_Rime_Files-main/rimefiles/extra/old.schema.yaml".to_owned(),
    ];
    assert_eq!(
        archive_root(&names).as_deref(),
        Some("Onion_Rime_Files-main/rimefiles/")
    );
    assert_eq!(
        archive_root(&["a.schema.yaml".to_owned(), "b/c.schema.yaml".to_owned()]).as_deref(),
        Some("")
    );
    assert_eq!(
        archive_root(&["a.yaml".to_owned(), "b/c.yaml".to_owned()]),
        None
    );
}

#[test]
fn turns_plum_names_into_archive_urls() {
    assert_eq!(
        repository_archive_url("iDvel/rime-ice").as_deref(),
        Some("https://github.com/iDvel/rime-ice/archive/HEAD.zip")
    );
    assert_eq!(
        repository_archive_url(" https://github.com/rime/rime-wubi.git ").as_deref(),
        Some("https://github.com/rime/rime-wubi/archive/HEAD.zip")
    );
    assert_eq!(
        repository_archive_url("rime/rime-cangjie@dev").as_deref(),
        Some("https://github.com/rime/rime-cangjie/archive/refs/heads/dev.zip")
    );
    for invalid in ["", "rime", "a/b/c", "../x/y", "a/b@", "a b/c", "a/b@x?y"] {
        assert_eq!(repository_archive_url(invalid), None, "{invalid}");
    }
}

#[test]
fn sets_and_clears_the_sync_folder() {
    let dir = std::env::temp_dir().join(format!("rime-sync-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join(INSTALLATION_FILE),
        "distribution_code_name: fcitx-rime\ninstallation_id: abc\nsync_dir: old\n",
    )
    .unwrap();
    assert_eq!(sync_dir(&dir), Some(PathBuf::from("old")));
    let target = Path::new(r"D:\OneDrive\Rime's sync");
    set_sync_dir(&dir, Some(target)).unwrap();
    let text = fs::read_to_string(dir.join(INSTALLATION_FILE)).unwrap();
    assert_eq!(
        text,
        "distribution_code_name: fcitx-rime\ninstallation_id: abc\nsync_dir: 'D:\\OneDrive\\Rime''s sync'\n"
    );
    assert_eq!(sync_dir(&dir).as_deref(), Some(target));
    set_sync_dir(&dir, None).unwrap();
    assert_eq!(sync_dir(&dir), None);
    assert!(fs::read_to_string(dir.join(INSTALLATION_FILE))
        .unwrap()
        .contains("installation_id: abc"));
    let _ = fs::remove_dir_all(&dir);
}
