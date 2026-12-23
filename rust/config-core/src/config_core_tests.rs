#![forbid(unsafe_code)]

//! Tests of layout decoding, visual drafts and staged writes.

use super::*;

mod candidate_layout_decode_tests {
    use super::*;

    fn options(layout_type: &str) -> CandidateLayoutOptions {
        decode_candidate_layout_options(
            layout_type,
            ScrollDirection::Horizontal,
            VerticalTextColumnDirection::RightToLeft,
        )
    }

    #[test]
    fn decodes_stacked_to_vertical_paging_horizontal() {
        let decoded = options("stacked");
        assert_eq!(decoded.orientation, CandidateOrientation::Vertical);
        assert_eq!(decoded.overflow, OverflowBehavior::Paging);
        assert_eq!(decoded.writing_mode, WritingMode::Horizontal);
    }

    #[test]
    fn decodes_flow_to_horizontal_wrapping_horizontal() {
        let decoded = options("flow");
        assert_eq!(decoded.orientation, CandidateOrientation::Horizontal);
        assert_eq!(decoded.overflow, OverflowBehavior::Wrapping);
        assert_eq!(decoded.writing_mode, WritingMode::Horizontal);
    }

    #[test]
    fn decodes_scroll_to_horizontal_scrolling_horizontal() {
        let decoded = options("scroll");
        assert_eq!(decoded.orientation, CandidateOrientation::Horizontal);
        assert_eq!(decoded.overflow, OverflowBehavior::Scrolling);
        assert_eq!(decoded.writing_mode, WritingMode::Horizontal);
    }

    #[test]
    fn decodes_vertical_text_to_vertical_paging_vertical_rl() {
        let decoded = options("vertical_text");
        assert_eq!(decoded.orientation, CandidateOrientation::Vertical);
        assert_eq!(decoded.overflow, OverflowBehavior::Paging);
        assert_eq!(decoded.writing_mode, WritingMode::VerticalRl);
    }

    #[test]
    fn persisted_directions_select_the_matching_three_axis_plan() {
        let scroll = decode_candidate_layout_options(
            "scroll",
            ScrollDirection::Vertical,
            VerticalTextColumnDirection::RightToLeft,
        );
        assert_eq!(scroll.orientation, CandidateOrientation::Vertical);
        assert_eq!(scroll.overflow, OverflowBehavior::Scrolling);

        let vertical_text = decode_candidate_layout_options(
            "vertical_text",
            ScrollDirection::Horizontal,
            VerticalTextColumnDirection::LeftToRight,
        );
        assert_eq!(vertical_text.orientation, CandidateOrientation::Vertical);
        assert_eq!(vertical_text.writing_mode, WritingMode::VerticalLr);
    }

    #[test]
    fn decodes_automatic_to_defaults() {
        let decoded = options("automatic");
        assert_eq!(
            decoded,
            CandidateLayoutOptions {
                orientation: CandidateOrientation::Horizontal,
                overflow: OverflowBehavior::Paging,
                writing_mode: WritingMode::Horizontal,
            }
        );
    }

    #[test]
    fn struct_default_matches_automatic_decode() {
        assert_eq!(CandidateLayoutOptions::default(), options("automatic"));
    }

    #[test]
    fn unknown_layout_type_falls_back_to_automatic() {
        assert_eq!(
            options("sideways"),
            CandidateLayoutOptions {
                orientation: CandidateOrientation::Horizontal,
                overflow: OverflowBehavior::Paging,
                writing_mode: WritingMode::Horizontal,
            }
        );
    }
}

mod visual_draft_tests {
    use super::*;
    use std::fs;

    #[test]
    fn every_shipped_theme_resolves_distinct_light_and_dark_colors() {
        let root = std::env::temp_dir().join(format!(
            "fcitx5-config-builtin-themes-{}",
            std::process::id()
        ));
        let sources =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/themes");
        let store = FileStore::new();
        let path = root.join("config.toml");
        for name in BUILTIN_THEME_NAMES {
            let theme = root.join("themes").join(name).join("theme.toml");
            fs::create_dir_all(theme.parent().expect("theme parent")).expect("create theme dir");
            fs::copy(sources.join(name).join("theme.toml"), &theme).expect("copy shipped theme");
            let mut backgrounds = Vec::new();
            for mode in ["light", "dark"] {
                let mut core = ConfigCore::compiled_defaults();
                for edit in [
                    ConfigEdit::Theme(format!("builtin:{name}")),
                    ConfigEdit::AppearanceMode(mode.to_owned()),
                ] {
                    core.execute(ConfigCommand::Set(edit), &store, &path)
                        .expect("valid theme draft");
                }
                let snapshot = core.preview_visual_snapshot(&root, Path::new(""), false);
                let colors = snapshot.candidate().colors();
                let background = colors.get("background").cloned();
                assert!(background.is_some(), "{name}/{mode} has a background");
                assert_ne!(
                    colors.get("selected_background"),
                    colors.get("selected_candidate_text"),
                    "{name}/{mode} selection text stays readable"
                );
                backgrounds.push(background);
            }
            assert_ne!(
                backgrounds[0], backgrounds[1],
                "{name} has distinct light and dark"
            );
        }
        let mut core = ConfigCore::compiled_defaults();
        core.execute(
            ConfigCommand::Set(ConfigEdit::Theme("builtin:nord".to_owned())),
            &store,
            &path,
        )
        .expect("valid theme draft");
        core.execute(
            ConfigCommand::Set(ConfigEdit::AppearanceMode("dark".to_owned())),
            &store,
            &path,
        )
        .expect("valid mode draft");
        let snapshot = core.preview_visual_snapshot(&root, Path::new(""), false);
        assert_eq!(
            snapshot.candidate().colors().get("background"),
            Some(&"#2E3440FF".to_owned())
        );
        assert_eq!(builtin_theme_name("builtin:nord"), Some("nord"));
        assert_eq!(builtin_theme_name("builtin:../x"), None);
        assert_eq!(builtin_theme_name("nord"), None);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn draft_visual_snapshot_applies_theme_then_draft_overrides() {
        let root =
            std::env::temp_dir().join(format!("fcitx5-config-visual-draft-{}", std::process::id()));
        let theme = root.join("themes/default/theme.toml");
        fs::create_dir_all(theme.parent().expect("theme parent")).expect("create theme parent");
        fs::write(
            &theme,
            include_str!("../../../resources/themes/default/theme.toml"),
        )
        .expect("write builtin theme");

        let store = FileStore::new();
        let path = root.join("config.toml");
        let mut core = ConfigCore::compiled_defaults();
        for edit in [
            ConfigEdit::AppearanceMode("dark".to_owned()),
            ConfigEdit::CandidateFontSizeDip(22.0),
        ] {
            core.execute(ConfigCommand::Set(edit), &store, &path)
                .expect("valid visual draft");
        }
        let snapshot = core.preview_visual_snapshot(&root, Path::new(""), false);
        assert_eq!(
            snapshot.candidate().colors().get("background"),
            Some(&"#1F1F1FFF".to_owned())
        );
        assert_eq!(snapshot.fonts().candidate().size_dip(), 22.0);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn selected_ui_language_survives_settings_close_and_reopen() {
        let root = std::env::temp_dir().join(format!(
            "fcitx5-config-language-reopen-{}-{}",
            std::process::id(),
            STAGE_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).expect("create temporary config directory");
        let path = root.join("config.toml");
        let store = FileStore::new();
        let mut core = ConfigCore::compiled_defaults();
        core.execute(
            ConfigCommand::Set(ConfigEdit::UiLanguage("ja-JP".to_owned())),
            &store,
            &path,
        )
        .expect("select supported UI language");
        core.apply(&store, &path, CommitFault::None)
            .expect("persist selected UI language");

        let reopened = ConfigCore::load(&store, &path).expect("reopen persisted config");
        assert_eq!(reopened.current().ui().language(), "ja-JP");
        let _ = fs::remove_dir_all(root);
    }
}

mod staged_write_tests {
    use super::*;
    use std::fs;

    fn temporary_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "fcitx5-config-{name}-{}-{}",
            std::process::id(),
            STAGE_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).expect("create temporary config directory");
        root
    }

    fn stage_files(root: &Path) -> Vec<String> {
        fs::read_dir(root)
            .expect("list config directory")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".stage-"))
            .collect()
    }

    #[test]
    fn a_failed_apply_leaves_no_staged_files() {
        let root = temporary_root("failed-apply");
        let path = root.join("config.toml");
        let lkg_path = FileStore::last_known_good_path(&path);
        fs::write(&lkg_path, vec![b'#'; MAX_CONFIG_BYTES as usize + 1])
            .expect("write oversized last-known-good");
        let store = FileStore::new();
        let mut core = ConfigCore::compiled_defaults();
        core.apply(&store, &path, CommitFault::None)
            .expect_err("an unreadable last-known-good stops the commit");
        assert_eq!(stage_files(&root), Vec::<String>::new());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn apply_removes_stages_a_killed_writer_left_behind() {
        let root = temporary_root("abandoned-stage");
        let path = root.join("config.toml");
        let abandoned = root.join("config.toml.stage-1-0");
        let recent = root.join("config.toml.lkg.stage-2-0");
        fs::write(&abandoned, b"partial").expect("write abandoned stage");
        fs::write(&recent, b"in progress").expect("write recent stage");
        fs::File::options()
            .write(true)
            .open(&abandoned)
            .and_then(|file| {
                file.set_modified(std::time::SystemTime::now() - ABANDONED_STAGE_AGE * 2)
            })
            .expect("age abandoned stage");

        let store = FileStore::new();
        let mut core = ConfigCore::compiled_defaults();
        core.apply(&store, &path, CommitFault::None)
            .expect("apply after an abandoned stage");
        assert!(!abandoned.exists());
        assert!(recent.exists(), "a stage still being written is kept");
        let _ = fs::remove_dir_all(root);
    }
}
