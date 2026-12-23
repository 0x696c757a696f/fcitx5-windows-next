#![forbid(unsafe_code)]

use super::*;

#[test]
fn toasts_start_below_the_custom_title_bar() {
    for dark in [false, true] {
        assert_eq!(
            windui_settings_shell_theme(dark).toast.top_inset(),
            TITLEBAR_HEIGHT
        );
    }
}

struct TestDirectory(std::path::PathBuf);

impl TestDirectory {
    fn new(name: &str) -> Self {
        let thread_name = std::thread::current()
            .name()
            .unwrap_or("test")
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                    character
                } else {
                    '_'
                }
            })
            .collect::<String>();
        let path = std::env::temp_dir().join(format!(
            "fcitx5-config-{name}-{}-{}",
            std::process::id(),
            thread_name
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("test directory should be created");
        Self(path)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn candidate_page_size_control_is_not_scroll_visibility_guarded() {
    let source = include_str!("../src/appearance_page.rs");
    let controls = source
        .split_once("fn windui_config_core_candidate_layout_controls(")
        .and_then(|(_, rest)| rest.split_once("\npub(super) fn "))
        .map(|(body, _)| body)
        .expect("candidate layout controls should remain a single source section");
    let page_size_label = controls
        .find("\"candidate.page_size\"")
        .expect("candidate page-size row should remain named");
    let row_start = controls[..page_size_label]
        .rfind("WindUiElement::col()")
        .expect("candidate page-size row should have a layout container");
    let page_size_row = &controls[row_start..page_size_label];

    assert!(controls.contains("settings.candidate.page_size_hint"));
    assert!(!page_size_row.contains("CandidateLayoutMode::Scroll"));
    assert!(!page_size_row.contains(".visible_when"));
}

fn ui_options(
    orientation: CandidateLayoutOrientation,
    overflow: CandidateLayoutOverflow,
    writing_mode: CandidateWritingMode,
) -> CandidateLayoutUiOptions {
    CandidateLayoutUiOptions {
        orientation,
        overflow,
        writing_mode,
        ..CandidateLayoutUiOptions::default()
    }
}

#[test]
fn two_axis_decode_matches_config_core_legacy_table() {
    assert_eq!(
        CandidateLayoutMode::Automatic.options(),
        ui_options(
            CandidateLayoutOrientation::Horizontal,
            CandidateLayoutOverflow::Paging,
            CandidateWritingMode::Horizontal
        )
    );
    assert_eq!(
        CandidateLayoutMode::Stacked.options(),
        ui_options(
            CandidateLayoutOrientation::Vertical,
            CandidateLayoutOverflow::Paging,
            CandidateWritingMode::Horizontal
        )
    );
    assert_eq!(
        CandidateLayoutMode::Flow.options(),
        ui_options(
            CandidateLayoutOrientation::Horizontal,
            CandidateLayoutOverflow::Wrapping,
            CandidateWritingMode::Horizontal
        )
    );
    assert_eq!(
        CandidateLayoutMode::Scroll.options(),
        ui_options(
            CandidateLayoutOrientation::Horizontal,
            CandidateLayoutOverflow::Scrolling,
            CandidateWritingMode::Horizontal
        )
    );
    assert_eq!(
        CandidateLayoutMode::VerticalText.options(),
        ui_options(
            CandidateLayoutOrientation::Vertical,
            CandidateLayoutOverflow::Paging,
            CandidateWritingMode::VerticalRl
        )
    );
}

#[test]
fn two_axis_encode_round_trips_to_legacy_layout_type() {
    assert_eq!(
        ui_options(
            CandidateLayoutOrientation::Horizontal,
            CandidateLayoutOverflow::Paging,
            CandidateWritingMode::Horizontal
        )
        .layout_type(),
        "automatic"
    );
    assert_eq!(
        ui_options(
            CandidateLayoutOrientation::Vertical,
            CandidateLayoutOverflow::Paging,
            CandidateWritingMode::Horizontal
        )
        .layout_type(),
        "stacked"
    );
    assert_eq!(
        ui_options(
            CandidateLayoutOrientation::Horizontal,
            CandidateLayoutOverflow::Wrapping,
            CandidateWritingMode::Horizontal
        )
        .layout_type(),
        "flow"
    );
    assert_eq!(
        ui_options(
            CandidateLayoutOrientation::Vertical,
            CandidateLayoutOverflow::Scrolling,
            CandidateWritingMode::Horizontal
        )
        .layout_type(),
        "scroll"
    );
    for writing in [
        CandidateWritingMode::VerticalRl,
        CandidateWritingMode::VerticalLr,
    ] {
        assert_eq!(
            ui_options(
                CandidateLayoutOrientation::Horizontal,
                CandidateLayoutOverflow::Scrolling,
                writing
            )
            .layout_type(),
            "vertical_text"
        );
    }
}

#[test]
fn only_relevant_direction_survives_the_typed_config_round_trip() {
    let store = FileStore::new();
    let path = Path::new("candidate-layout-directions.toml");
    let mut core = ConfigCore::compiled_defaults();
    core.execute(
        ConfigCommand::Set(ConfigEdit::CandidateLayoutType("scroll".to_owned())),
        &store,
        path,
    )
    .expect("scroll layout should set");
    core.execute(
        ConfigCommand::Set(ConfigEdit::CandidateScrollDirection(
            ScrollDirection::Vertical,
        )),
        &store,
        path,
    )
    .expect("scroll direction should set");
    assert_eq!(
        candidate_layout_ui_options(&core.preview()).scroll_direction,
        ScrollDirection::Vertical
    );

    core.execute(
        ConfigCommand::Set(ConfigEdit::CandidateLayoutType("vertical_text".to_owned())),
        &store,
        path,
    )
    .expect("vertical text layout should set");
    core.execute(
        ConfigCommand::Set(ConfigEdit::CandidateVerticalTextColumnDirection(
            VerticalTextColumnDirection::LeftToRight,
        )),
        &store,
        path,
    )
    .expect("vertical text column direction should set");
    let options = candidate_layout_ui_options(&core.preview());
    assert_eq!(options.writing_mode, CandidateWritingMode::VerticalLr);
    assert_eq!(
        options.vertical_text_column_direction,
        VerticalTextColumnDirection::LeftToRight
    );
}

#[test]
fn snapshot_layout_type_decodes_and_ui_commits_through_config_core() {
    let store = FileStore::new();
    let path = Path::new("two-axis-snapshot.toml");
    for (legacy, expected) in [
        ("automatic", CandidateLayoutMode::Automatic),
        ("stacked", CandidateLayoutMode::Stacked),
        ("flow", CandidateLayoutMode::Flow),
        ("scroll", CandidateLayoutMode::Scroll),
        ("vertical_text", CandidateLayoutMode::VerticalText),
    ] {
        let mut core = ConfigCore::compiled_defaults();
        core.execute(
            ConfigCommand::Set(ConfigEdit::CandidateLayoutType(legacy.to_owned())),
            &store,
            path,
        )
        .expect("legacy layout_type should set");
        assert_eq!(core.preview().candidate().layout_type(), legacy);
        assert_eq!(
            candidate_layout_ui_options(&core.preview()).layout_type(),
            legacy,
            "{legacy} must round-trip through the two-axis decode"
        );
        assert_eq!(
            candidate_layout_ui_options(&core.preview()),
            expected.options(),
            "{legacy} must decode to the frozen two-axis pair"
        );
    }
}

#[test]
fn windui_candidate_adapter_uses_one_draft_for_preview_cancel_reset_and_apply() {
    for layout in ["automatic", "stacked", "flow", "scroll", "vertical_text"] {
        for page_size in 1..=9 {
            let directory =
                TestDirectory::new(&format!("windui-candidate-adapter-{layout}-{page_size}"));
            let path = directory.path().join("config.toml");
            let mut adapter =
                WindUiConfigAdapter::load(path).expect("adapter should load defaults");

            adapter
                .set(ConfigEdit::CandidateLayoutType(layout.to_owned()))
                .expect("layout edit should update Draft");
            adapter
                .set(ConfigEdit::CandidatePageSize(page_size))
                .expect("page-size edit should update Draft");
            let preview = adapter.preview();
            let candidate = preview.candidate();
            assert_eq!(candidate.layout_type(), layout);
            assert_eq!(candidate.page_size(), page_size);
            assert!(
                !adapter.path().exists(),
                "editing Draft must not write Current"
            );

            adapter.cancel();
            let preview = adapter.preview();
            let candidate = preview.candidate();
            assert_eq!(candidate.layout_type(), "scroll");
            assert_eq!(candidate.page_size(), 5);
            assert!(!adapter.path().exists(), "cancel must not write Current");

            adapter
                .set(ConfigEdit::CandidateLayoutType(layout.to_owned()))
                .expect("layout edit should update Draft before reset");
            adapter
                .set(ConfigEdit::CandidatePageSize(page_size))
                .expect("page-size edit should update Draft before reset");
            adapter.reset(ConfigField::CandidatePageSize);
            let preview = adapter.preview();
            let candidate = preview.candidate();
            assert_eq!(candidate.layout_type(), layout);
            assert_eq!(candidate.page_size(), 5);
            assert!(!adapter.path().exists(), "reset must not write Current");

            adapter
                .set(ConfigEdit::CandidatePageSize(page_size))
                .expect("page-size edit should update Draft before apply");
            adapter.apply().expect("apply should commit Draft");
            assert!(adapter.path().is_file(), "apply must create Current");
            assert!(
                FileStore::last_known_good_path(adapter.path()).is_file(),
                "apply must create a usable LKG"
            );
            let persisted = WindUiConfigAdapter::load(adapter.path().to_path_buf())
                .expect("applied Current should be readable");
            let preview = persisted.preview();
            let candidate = preview.candidate();
            assert_eq!(candidate.layout_type(), layout);
            assert_eq!(candidate.page_size(), page_size);
        }
    }
}

#[test]
fn candidate_layout_controls_cover_every_reachable_button_state() {
    let directory = TestDirectory::new("candidate-layout-controls");
    let path = directory.path().join("config.toml");
    let mut adapter = WindUiConfigAdapter::load(path).expect("adapter should load defaults");

    for layout in ["automatic", "stacked", "flow"] {
        adapter
            .set(ConfigEdit::CandidateLayoutType(layout.to_owned()))
            .expect("layout button should update Draft");
        assert_eq!(adapter.preview().candidate().layout_type(), layout);
        adapter
            .apply()
            .expect("apply should persist every layout button");
    }

    for direction in [ScrollDirection::Horizontal, ScrollDirection::Vertical] {
        for page_size in 1..=9 {
            adapter
                .set(ConfigEdit::CandidateLayoutType("scroll".to_owned()))
                .expect("scroll mode should update Draft");
            adapter
                .set(ConfigEdit::CandidateScrollDirection(direction))
                .expect("scroll direction button should update Draft");
            adapter
                .set(ConfigEdit::CandidatePageSize(page_size))
                .expect("candidate-count button should update Draft");
            let preview = adapter.preview();
            let candidate = preview.candidate();
            assert_eq!(candidate.layout_type(), "scroll");
            assert_eq!(candidate.scroll_direction(), direction);
            assert_eq!(candidate.page_size(), page_size);
            adapter
                .apply()
                .expect("apply should persist every scroll button combination");
        }
    }

    for direction in [
        VerticalTextColumnDirection::RightToLeft,
        VerticalTextColumnDirection::LeftToRight,
    ] {
        adapter
            .set(ConfigEdit::CandidateLayoutType("vertical_text".to_owned()))
            .expect("vertical-text mode should update Draft");
        adapter
            .set(ConfigEdit::CandidateVerticalTextColumnDirection(direction))
            .expect("column direction button should update Draft");
        let preview = adapter.preview();
        let candidate = preview.candidate();
        assert_eq!(candidate.layout_type(), "vertical_text");
        assert_eq!(candidate.vertical_text_column_direction(), direction);
        adapter
            .apply()
            .expect("apply should persist both column-direction buttons");
    }

    adapter
        .set(ConfigEdit::CandidatePageSize(1))
        .expect("draft change should succeed before cancel");
    adapter.cancel();
    assert_eq!(adapter.preview().candidate().layout_type(), "vertical_text");
    assert_eq!(
        adapter
            .preview()
            .candidate()
            .vertical_text_column_direction(),
        VerticalTextColumnDirection::LeftToRight
    );

    adapter.reset_candidate_layout();
    let preview = adapter.preview();
    let candidate = preview.candidate();
    assert_eq!(candidate.layout_type(), "scroll");
    assert_eq!(candidate.scroll_direction(), ScrollDirection::Horizontal);
    assert_eq!(
        candidate.vertical_text_column_direction(),
        VerticalTextColumnDirection::RightToLeft
    );
    assert_eq!(candidate.page_size(), 5);
}

fn package_json(id: &str, installed: Option<&str>, state: Option<&str>) -> String {
    format!(
        r#"{{"format_version":1,"repository_available":true,"repository_error":null,"packages":[{{"id":"{id}","title":"Rime","summary":"Rime input method","type":"addon","available_version":"1.2.3","installed_version":{},"state":{},"update_available":false}}]}}"#,
        installed
            .map(|value| format!(r#""{value}""#))
            .unwrap_or_else(|| "null".to_owned()),
        state
            .map(|value| format!(r#""{value}""#))
            .unwrap_or_else(|| "null".to_owned()),
    )
}

fn package_json_with(
    id: &str,
    title: &str,
    summary: &str,
    package_type: &str,
    available: Option<&str>,
    installed: Option<&str>,
    state: Option<&str>,
    update_available: bool,
    repository_available: bool,
) -> String {
    let optional = |value: Option<&str>| {
        value
            .map(|value| format!(r#""{value}""#))
            .unwrap_or_else(|| "null".to_owned())
    };
    format!(
        r#"{{"format_version":1,"repository_available":{repository_available},"repository_error":null,"packages":[{{"id":"{id}","title":"{title}","summary":"{summary}","type":"{package_type}","available_version":{},"installed_version":{},"state":{},"update_available":{update_available}}}]}}"#,
        optional(available),
        optional(installed),
        optional(state),
    )
}

#[test]
fn plugin_control_arguments_validate_ids_without_a_catalog_whitelist() {
    assert_eq!(
        plugin_control_arguments(&PluginOperation::SetState {
            id: "fcitx5-rime".to_owned(),
            enabled: false,
        })
        .expect("supported package"),
        ["--packages-state", "fcitx5-rime", "disabled"]
            .map(OsString::from)
            .to_vec()
    );
    assert!(plugin_control_arguments(&PluginOperation::Install(
        "fcitx5-rime --packages-repair".to_owned()
    ))
    .is_err());
    assert_eq!(
        plugin_control_arguments(&PluginOperation::Install("fcitx5-mozc".to_owned()))
            .expect("valid package IDs are not restricted to the reference catalog"),
        ["--packages-install", "fcitx5-mozc"]
            .map(OsString::from)
            .to_vec()
    );
    assert!(
        plugin_control_arguments(&PluginOperation::Install("vendor.addon_1".to_owned())).is_ok()
    );
}

#[test]
fn package_list_parser_rejects_malformed_and_oversized_control_data() {
    assert!(parse_control_package_list("not json").is_err());
    let unknown = package_json("fcitx5-rime", None, None).replace(
        r#""update_available":false"#,
        r#""update_available":false,"unexpected":true"#,
    );
    assert!(parse_control_package_list(&unknown).is_err());
    assert!(parse_control_package_list(&package_json(
        "fcitx5-rime",
        Some("1.0.0"),
        Some("mystery")
    ))
    .is_err());
    assert!(parse_control_package_list(&"x".repeat(CONTROL_MAX_OUTPUT_BYTES + 1)).is_err());
}

#[test]
fn plugin_manager_internal_errors_are_localized_for_every_supported_locale() {
    for locale in [
        "en-US", "zh-CN", "zh-TW", "ja-JP", "ko-KR", "vi-VN", "th-TH", "si-LK",
    ] {
        let catalog = LocaleCatalog::new(locale, "en-US");
        for (error, key) in [
                (
                    "插件包 ID 无效：bad/id",
                    "settings.plugins.error.invalid_id",
                ),
                (
                    "Control 返回的插件目录超过大小限制",
                    "settings.plugins.error.catalog_too_large",
                ),
                (
                    "Control 插件目录版本或条目数无效",
                    "settings.plugins.error.catalog_version_invalid",
                ),
                (
                    "Control 插件目录字段无效",
                    "settings.plugins.error.catalog_fields_invalid",
                ),
                (
                    "Control 插件目录 JSON 无效：details",
                    "settings.plugins.error.control_unavailable",
                ),
                (
                    "运行 fcitx5-control.exe 失败：details",
                    "settings.plugins.error.control_unavailable",
                ),
                (
                    "fcitx5-control.exe 返回失败",
                    "settings.plugins.error.control_unavailable",
                ),
                (
                    "fcitx5-control.exe 返回失败：warning: x\ninvalid_repository: repository identity, sequence, or freshness is invalid",
                    "settings.plugins.error.repository_invalid",
                ),
            ] {
                let translated = localized_plugin_error(&catalog, error);
                let expected = if key.ends_with("invalid_id") {
                    catalog.format(key, &[("id", "bad/id")])
                } else {
                    catalog.text(key)
                };
                assert_eq!(translated, expected, "{locale} did not use {key}");
            }
        assert_eq!(
            localized_plugin_error(
                &catalog,
                "fcitx5-control.exe 返回失败：{\"partial\":1}\ndownload_failed: timed out\n"
            ),
            catalog.format(
                "settings.plugins.error.control_failed",
                &[("detail", "download_failed: timed out")]
            ),
            "{locale} did not keep the Control error detail"
        );
        for (detail, key) in [
            ("network_error: x", "settings.plugins.error.network"),
            ("privilege_boundary: x", "settings.plugins.error.elevated"),
            (
                "hash_mismatch: x",
                "settings.plugins.error.download_rejected",
            ),
        ] {
            assert_eq!(
                localized_plugin_error(&catalog, &format!("fcitx5-control.exe 返回失败：{detail}")),
                catalog.text(key),
                "{locale} did not explain {detail}"
            );
        }
    }
}

#[test]
fn plugin_operation_matrix_keeps_state_actions_available_offline() {
    let available = parse_control_package_list(&package_json_with(
        "community-addon",
        "Community",
        "Community addon",
        "addon",
        Some("1.2.3"),
        None,
        None,
        false,
        true,
    ))
    .expect("available package");
    assert_eq!(
        plugin_operation_for(&available, "community-addon", PluginAction::Install),
        Some(PluginOperation::Install("community-addon".to_owned()))
    );
    assert_eq!(
        plugin_operation_for(&available, "community-addon", PluginAction::Update),
        None
    );

    let installed = parse_control_package_list(&package_json_with(
        "community-addon",
        "Community",
        "Community addon",
        "addon",
        Some("2.0.0"),
        Some("1.0.0"),
        Some("enabled"),
        true,
        false,
    ))
    .expect("installed package");
    assert_eq!(
        plugin_operation_for(&installed, "community-addon", PluginAction::Update),
        Some(PluginOperation::Update("community-addon".to_owned()))
    );
    assert_eq!(
        plugin_operation_for(&installed, "community-addon", PluginAction::Toggle),
        Some(PluginOperation::SetState {
            id: "community-addon".to_owned(),
            enabled: false,
        })
    );
    assert_eq!(
        plugin_operation_for(&installed, "community-addon", PluginAction::Remove),
        Some(PluginOperation::Remove("community-addon".to_owned()))
    );

    let offline = PluginManagerSnapshot {
        repository_available: false,
        ..installed
    };
    assert_eq!(
        plugin_operation_for(&offline, "community-addon", PluginAction::Toggle),
        Some(PluginOperation::SetState {
            id: "community-addon".to_owned(),
            enabled: false,
        })
    );
    assert_eq!(
        plugin_operation_for(&offline, "community-addon", PluginAction::Remove),
        Some(PluginOperation::Remove("community-addon".to_owned()))
    );
}

#[test]
fn settings_shell_follows_the_appearance_mode() {
    assert!(shell_uses_dark("dark", false));
    assert!(!shell_uses_dark("light", true));
    assert!(shell_uses_dark("system", true));
    assert!(!shell_uses_dark("system", false));
}

#[test]
fn candidate_font_choice_maps_to_config_changes() {
    let snapshot = ConfigCore::compiled_defaults().preview();
    let locale = LocaleCatalog::new("en-US", "en-US");
    let configured = snapshot.fonts().candidate().families()[0].clone();
    let fonts = candidate_font_choices(
        &locale,
        vec!["Segoe UI".to_owned(), configured.to_uppercase()],
    );
    assert_eq!(fonts[0], "Follow theme");
    let loaded = candidate_font_index(&snapshot, &fonts);
    assert_eq!(
        loaded, 2,
        "matches the configured family case-insensitively"
    );
    assert_eq!(
        candidate_font_change(&fonts, loaded, loaded),
        CandidateFontChange::Keep
    );
    assert_eq!(
        candidate_font_change(&fonts, loaded, 1),
        CandidateFontChange::Use("Segoe UI".to_owned())
    );
    assert_eq!(
        candidate_font_change(&fonts, loaded, 0),
        CandidateFontChange::FollowTheme
    );
    let unknown = candidate_font_choices(&locale, vec!["Segoe UI".to_owned()]);
    assert_eq!(candidate_font_index(&snapshot, &unknown), 0);
}

#[test]
fn appearance_save_writes_only_changed_values() {
    let snapshot = ConfigCore::compiled_defaults().preview();
    let themes = theme_choices_from_json(
        r#"{"format_version":1,"themes":[{"id":"builtin:default","source":"builtin","name":"Default","version":"1","license":"MIT","description":""},{"id":"user:ink","source":"user","name":"Ink","version":"1","license":"MIT","description":""}]}"#,
    );
    assert_eq!(themes.len(), 2);
    let current = themes
        .iter()
        .position(|theme| theme.id == snapshot.appearance().theme())
        .unwrap_or(0);
    let font_size = f64::from(snapshot.fonts().candidate().size_dip());
    let opacity = slider_from_opacity(snapshot.candidate().opacity());
    assert!(appearance_edits(&snapshot, &themes, current, font_size, opacity).is_empty());

    let edits = appearance_edits(&snapshot, &themes, 1 - current, font_size + 2.0, 0.0);
    assert_eq!(
        edits,
        vec![
            ConfigEdit::Theme(themes[1 - current].id.clone()),
            ConfigEdit::CandidateFontSizeDip(font_size as f32 + 2.0),
            ConfigEdit::CandidateOpacity(CANDIDATE_OPACITY_MIN),
        ]
    );
    assert_eq!(opacity_from_slider(1.0), 1.0);
    assert_eq!(opacity_from_slider(slider_from_opacity(0.6)), 0.6);
    assert!(theme_choices_from_json("not json").is_empty());
}

#[test]
fn input_method_draft_edits_keep_a_valid_default() {
    let mut draft = InputMethodDraft {
        enabled: vec!["pinyin".to_owned(), "rime".to_owned()],
        default: "pinyin".to_owned(),
    };
    draft.add("rime");
    draft.add("mozc");
    assert_eq!(draft.enabled, ["pinyin", "rime", "mozc"]);
    draft.move_up("mozc");
    draft.move_up("pinyin");
    assert_eq!(draft.enabled, ["pinyin", "mozc", "rime"]);
    draft.make_default("unknown");
    assert_eq!(draft.default, "pinyin");
    draft.remove("pinyin");
    assert_eq!(draft.enabled, ["mozc", "rime"]);
    assert_eq!(draft.default, "mozc");
    draft.remove("rime");
    draft.remove("mozc");
    assert_eq!(draft.enabled, ["mozc"]);
}

#[test]
fn input_method_rows_name_entries_and_hide_enabled_ones_from_add() {
    let choices = vec![
        InputMethodChoice {
            id: "pinyin".to_owned(),
            name: "Pinyin".to_owned(),
        },
        InputMethodChoice {
            id: "rime".to_owned(),
            name: "Rime".to_owned(),
        },
    ];
    let draft = InputMethodDraft {
        enabled: vec!["pinyin".to_owned(), "gone".to_owned()],
        default: "gone".to_owned(),
    };
    let rows = input_method_rows(&draft, &choices);
    assert_eq!(rows[0].name, "Pinyin");
    assert!(rows[0].first && !rows[0].is_default && !rows[0].only);
    assert_eq!(rows[1].name, "gone");
    assert!(rows[1].is_default);
    assert!(rows[0].available && !rows[1].available);
    let addable = addable_input_methods(&draft, &choices);
    assert_eq!(addable.len(), 1);
    assert_eq!(addable[0].id, "rime");
}

#[test]
fn default_moves_off_an_input_method_whose_plugin_is_gone() {
    let choices = vec![InputMethodChoice {
        id: "pinyin".to_owned(),
        name: "Pinyin".to_owned(),
    }];
    let mut draft = InputMethodDraft {
        enabled: vec!["hangul".to_owned(), "pinyin".to_owned()],
        default: "hangul".to_owned(),
    };
    assert!(draft.default_to_available(&choices));
    assert_eq!(draft.default, "pinyin");
    assert_eq!(draft.enabled, ["hangul", "pinyin"]);
    assert!(!draft.default_to_available(&choices));
    // Nothing discovered (no installation found): leave the list alone.
    draft.default = "hangul".to_owned();
    assert!(!draft.default_to_available(&[]));
    assert_eq!(draft.default, "hangul");
    // No enabled input method is installed: nothing better to pick.
    let mut lone = InputMethodDraft {
        enabled: vec!["hangul".to_owned()],
        default: "hangul".to_owned(),
    };
    assert!(!lone.default_to_available(&choices));
    assert!(input_method_rows(&lone, &[])
        .iter()
        .all(|row| row.available));
}

#[test]
fn plugin_catalog_rows_merge_control_metadata_and_dynamic_addons() {
    let snapshot = parse_control_package_list(
            r#"{"format_version":1,"repository_available":true,"repository_error":null,"packages":[
                {"id":"fcitx5-rime","title":"Control Rime","summary":"Control-owned summary","type":"addon","available_version":"2.0.0","installed_version":"1.0.0","state":"enabled","update_available":true},
                {"id":"community-addon","title":"Community Addon","summary":"Dynamic addon","type":"addon","available_version":"1.0.0","installed_version":null,"state":null,"update_available":false},
                {"id":"legacy-installed","title":"Legacy Installed","summary":"Installed unknown package","type":"unknown","available_version":null,"installed_version":"0.9.0","state":"enabled","update_available":false},
                {"id":"core-package","title":"Core","summary":"Not a plugin","type":"core","available_version":null,"installed_version":"1.0.0","state":"bundled","update_available":false},
                {"id":"theme-package","title":"Theme","summary":"Not an addon","type":"theme","available_version":null,"installed_version":"1.0.0","state":"installed","update_available":false},
                {"id":"community-addon-data","title":"Data","summary":"Dependency","type":"inputmethod-data","available_version":"1.0.0","installed_version":null,"state":null,"update_available":false}
            ]}"#,
        )
        .expect("valid Control package list");
    let locale = LocaleCatalog::new("en-US", "en-US");
    let rows = plugin_catalog_rows(&snapshot, &locale);
    let ids = rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>();
    // Installed first, then add-ons before table data, each by name.
    assert_eq!(
        ids,
        [
            "fcitx5-rime",
            "legacy-installed",
            "community-addon",
            "community-addon-data"
        ]
    );
    let data = rows.last().expect("input method data row");
    assert_eq!(
        data.category,
        locale.text("packages.type.input_method_data")
    );
    assert_eq!(
        plugin_operation_for(&snapshot, "community-addon-data", PluginAction::Install),
        Some(PluginOperation::Install("community-addon-data".to_owned()))
    );
    let rime = &rows[0];
    assert_eq!(rime.title, "Control Rime");
    assert_eq!(rime.summary, "Control-owned summary");
    assert_eq!(
        plugin_operation_for(&snapshot, "fcitx5-mozc", PluginAction::Install),
        None,
        "a package Control does not list has no actions"
    );
    let chinese = plugin_catalog_rows(&snapshot, &LocaleCatalog::new("zh-CN", "en-US"));
    let chinese_rime = chinese
        .iter()
        .find(|row| row.id == "fcitx5-rime")
        .expect("Rime row");
    assert_eq!(chinese_rime.title, "中州韵（Rime）");
}

#[test]
fn reference_id_does_not_make_non_addon_package_actionable() {
    let snapshot = parse_control_package_list(
            r#"{"format_version":1,"repository_available":true,"repository_error":null,"packages":[
                {"id":"fcitx5-mozc","title":"Mozc translation","summary":"Not a plugin","type":"translation","available_version":"2.0.0","installed_version":"1.0.0","state":"installed","update_available":true}
            ]}"#,
        )
        .expect("valid non-addon reference collision");

    let locale = LocaleCatalog::new("en-US", "en-US");
    assert!(
        plugin_catalog_rows(&snapshot, &locale).is_empty(),
        "non-addon metadata is not a plugin row"
    );
    for action in [
        PluginAction::Install,
        PluginAction::Update,
        PluginAction::Toggle,
        PluginAction::Remove,
    ] {
        assert_eq!(
            plugin_operation_for(&snapshot, "fcitx5-mozc", action),
            None,
            "reference collision must not expose {action:?}"
        );
    }
}

#[test]
fn installed_plugin_actions_follow_control_state() {
    let available = parse_control_package_list(&package_json("fcitx5-rime", None, None))
        .expect("available package");
    assert!(!package_allows_installed_action(
        available.package("fcitx5-rime").expect("rime")
    ));

    let enabled =
        parse_control_package_list(&package_json("fcitx5-rime", Some("1.0.0"), Some("enabled")))
            .expect("enabled package");
    assert!(package_allows_installed_action(
        enabled.package("fcitx5-rime").expect("rime")
    ));

    let bundled =
        parse_control_package_list(&package_json("fcitx5-rime", Some("1.0.0"), Some("bundled")))
            .expect("bundled package");
    assert!(!package_allows_installed_action(
        bundled.package("fcitx5-rime").expect("rime")
    ));
}
