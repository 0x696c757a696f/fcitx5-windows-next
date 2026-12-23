#![forbid(unsafe_code)]

//! The appearance page: layout, theme, font and opacity controls and their Config Core edits.

use super::*;

pub(super) fn windui_candidate_config_manager(
    path: PathBuf,
) -> Result<(WindUiSignal<WindUiConfigAdapter>, WindUiSignal<String>), String> {
    Ok((
        windui_signal(WindUiConfigAdapter::load(path)?),
        windui_signal(String::new()),
    ))
}

pub(super) fn windui_config_path() -> Result<PathBuf, String> {
    fcitx5_windows_common_core::default_fcitx5_data_root_for_current_process()
        .map(|root| root.join("config.toml"))
        .ok_or_else(|| "unable to resolve the Fcitx5 user configuration path".to_owned())
}

/// Applies `edits` to config.toml at once. Settings has no draft: every
/// change is saved and reaches the engine and the Candidate window, which
/// reload the file. A failed save is discarded so the page shows the file.
pub(super) fn apply_config_edits(
    adapter: WindUiSignal<WindUiConfigAdapter>,
    edits: impl FnOnce(&mut WindUiConfigAdapter) -> Result<(), String>,
) -> Result<(), String> {
    let mut result = Ok(());
    adapter.update(|adapter| {
        result = edits(adapter).and_then(|()| adapter.apply());
        if result.is_err() {
            adapter.cancel();
        }
    });
    sync_settings_shell_theme(adapter);
    result
}

pub(super) fn update_candidate_draft(
    adapter: WindUiSignal<WindUiConfigAdapter>,
    status: WindUiSignal<String>,
    label: &str,
    edit: ConfigEdit,
    locale: &LocaleCatalog,
) -> Result<(), String> {
    apply_config_edits(adapter, |adapter| adapter.set(edit))?;
    status.set(locale.format("settings.candidate.draft_updated", &[("control", label)]));
    Ok(())
}

pub(super) fn reset_candidate_draft(
    adapter: WindUiSignal<WindUiConfigAdapter>,
    status: WindUiSignal<String>,
    locale: &LocaleCatalog,
) -> Result<(), String> {
    apply_config_edits(adapter, |adapter| {
        adapter.reset_candidate_layout();
        Ok(())
    })?;
    status.set(locale.text("settings.candidate.draft_reset"));
    Ok(())
}

/// Decodes the current snapshot into the two-axis UI state exactly as Config
/// Core decodes the legacy string (see `candidate_layout_mode` + `.options()`).
pub(super) fn candidate_layout_ui_options(snapshot: &ConfigSnapshot) -> CandidateLayoutUiOptions {
    let candidate = snapshot.candidate();
    let layout = candidate.layout_options();
    CandidateLayoutUiOptions {
        orientation: match layout.orientation {
            CoreCandidateOrientation::Horizontal => CandidateLayoutOrientation::Horizontal,
            CoreCandidateOrientation::Vertical => CandidateLayoutOrientation::Vertical,
        },
        overflow: match layout.overflow {
            CoreOverflowBehavior::Paging => CandidateLayoutOverflow::Paging,
            CoreOverflowBehavior::Scrolling => CandidateLayoutOverflow::Scrolling,
            CoreOverflowBehavior::Wrapping => CandidateLayoutOverflow::Wrapping,
        },
        writing_mode: match layout.writing_mode {
            CoreWritingMode::Horizontal => CandidateWritingMode::Horizontal,
            CoreWritingMode::VerticalRl => CandidateWritingMode::VerticalRl,
            CoreWritingMode::VerticalLr => CandidateWritingMode::VerticalLr,
        },
        scroll_direction: candidate.scroll_direction(),
        vertical_text_column_direction: candidate.vertical_text_column_direction(),
    }
}

pub(super) fn candidate_layout_mode_button(
    mode: CandidateLayoutMode,
    selected: WindUiSignal<CandidateLayoutMode>,
    adapter: WindUiSignal<WindUiConfigAdapter>,
    status: WindUiSignal<String>,
    locale: &LocaleCatalog,
) -> WindUiElement {
    let label_key = match mode {
        CandidateLayoutMode::Automatic => "candidate.automatic",
        CandidateLayoutMode::Stacked => "candidate.vertical",
        CandidateLayoutMode::Flow => "candidate.horizontal",
        CandidateLayoutMode::Scroll => "candidate.scroll",
        CandidateLayoutMode::VerticalText => "settings.candidate.mode.vertical_text",
    };
    let label = locale.text(label_key);
    let tooltip = locale.text("settings.candidate.layout_hint");
    let callback_locale = (*locale).clone();
    let active = WindUiElement::button(label.clone())
        .small()
        .tooltip(tooltip.clone())
        .visible_when(move || selected.get() == mode);
    let inactive = WindUiElement::button(label)
        .small()
        .outline_soft()
        .neutral()
        .tooltip(tooltip)
        .on_click(move |ctx| {
            if let Err(error) = update_candidate_draft(
                adapter,
                status,
                &callback_locale.text("candidate.layout"),
                ConfigEdit::CandidateLayoutType(mode.options().layout_type().to_owned()),
                &callback_locale,
            ) {
                ctx.toast_err(error);
            }
        })
        .visible_when(move || selected.get() != mode);
    WindUiElement::stack().child(active).child(inactive)
}

pub(super) fn windui_appearance_mode_controls(
    adapter: WindUiSignal<WindUiConfigAdapter>,
    status: WindUiSignal<String>,
    locale: &LocaleCatalog,
) -> WindUiElement {
    let selected = adapter.map(|adapter| adapter.preview().appearance().mode().to_owned());
    let mut controls = WindUiElement::row().spacing(SPACE_SM);
    for (key, mode) in [
        ("mode.system", "system"),
        ("mode.light", "light"),
        ("mode.dark", "dark"),
    ] {
        let label = locale.text(key);
        let callback_locale = (*locale).clone();
        let active = WindUiElement::button(label.clone())
            .small()
            .visible_when(move || selected.get() == mode);
        let inactive = WindUiElement::button(label)
            .small()
            .outline_soft()
            .neutral()
            .on_click(move |ctx| {
                if let Err(error) = update_candidate_draft(
                    adapter,
                    status,
                    &callback_locale.text("appearance.mode"),
                    ConfigEdit::AppearanceMode(mode.to_owned()),
                    &callback_locale,
                ) {
                    ctx.toast_err(error);
                }
            })
            .visible_when(move || selected.get() != mode);
        controls = controls.child(WindUiElement::stack().child(active).child(inactive));
    }
    controls
}

pub(super) fn candidate_scroll_direction_button(
    direction: ScrollDirection,
    mode: WindUiSignal<CandidateLayoutMode>,
    selected: WindUiSignal<CandidateLayoutUiOptions>,
    adapter: WindUiSignal<WindUiConfigAdapter>,
    status: WindUiSignal<String>,
    locale: &LocaleCatalog,
) -> WindUiElement {
    let label = match direction {
        ScrollDirection::Horizontal => locale.text("settings.candidate.horizontal_scroll"),
        ScrollDirection::Vertical => locale.text("settings.candidate.vertical_scroll"),
    };
    let active = WindUiElement::button(label.clone())
        .small()
        .visible_when(move || {
            mode.get() == CandidateLayoutMode::Scroll
                && selected.get().scroll_direction == direction
        });
    let callback_locale = (*locale).clone();
    let inactive = WindUiElement::button(label)
        .small()
        .outline_soft()
        .neutral()
        .on_click(move |ctx| {
            if let Err(error) = update_candidate_draft(
                adapter,
                status,
                &callback_locale.text("settings.candidate.scroll_direction"),
                ConfigEdit::CandidateScrollDirection(direction),
                &callback_locale,
            ) {
                ctx.toast_err(error);
            }
        })
        .visible_when(move || {
            mode.get() == CandidateLayoutMode::Scroll
                && selected.get().scroll_direction != direction
        });
    WindUiElement::stack().child(active).child(inactive)
}

pub(super) fn candidate_vertical_text_column_button(
    direction: VerticalTextColumnDirection,
    mode: WindUiSignal<CandidateLayoutMode>,
    selected: WindUiSignal<CandidateLayoutUiOptions>,
    adapter: WindUiSignal<WindUiConfigAdapter>,
    status: WindUiSignal<String>,
    locale: &LocaleCatalog,
) -> WindUiElement {
    let label = match direction {
        VerticalTextColumnDirection::RightToLeft => locale.text("settings.candidate.right_to_left"),
        VerticalTextColumnDirection::LeftToRight => locale.text("settings.candidate.left_to_right"),
    };
    let active = WindUiElement::button(label.clone())
        .small()
        .visible_when(move || {
            mode.get() == CandidateLayoutMode::VerticalText
                && selected.get().vertical_text_column_direction == direction
        });
    let callback_locale = (*locale).clone();
    let inactive = WindUiElement::button(label)
        .small()
        .outline_soft()
        .neutral()
        .on_click(move |ctx| {
            if let Err(error) = update_candidate_draft(
                adapter,
                status,
                &callback_locale.text("settings.candidate.column_direction"),
                ConfigEdit::CandidateVerticalTextColumnDirection(direction),
                &callback_locale,
            ) {
                ctx.toast_err(error);
            }
        })
        .visible_when(move || {
            mode.get() == CandidateLayoutMode::VerticalText
                && selected.get().vertical_text_column_direction != direction
        });
    WindUiElement::stack().child(active).child(inactive)
}

pub(super) fn config_core_candidate_page_size_button(
    value: u8,
    selected: WindUiSignal<u8>,
    adapter: WindUiSignal<WindUiConfigAdapter>,
    status: WindUiSignal<String>,
    locale: &LocaleCatalog,
) -> WindUiElement {
    let hint = locale.text("settings.candidate.page_size_hint");
    let control = locale.text("candidate.page_size");
    let active_locale = (*locale).clone();
    let inactive_locale = active_locale.clone();
    let inactive_control = control.clone();
    let active = WindUiElement::button(value.to_string())
        .small()
        .tooltip(hint.clone())
        .on_click(move |ctx| {
            if let Err(error) = update_candidate_draft(
                adapter,
                status,
                &control,
                ConfigEdit::CandidatePageSize(value),
                &active_locale,
            ) {
                ctx.toast_err(error);
            }
        })
        .visible_when(move || selected.get() == value);
    let inactive = WindUiElement::button(value.to_string())
        .small()
        .outline_soft()
        .neutral()
        .tooltip(hint)
        .on_click(move |ctx| {
            if let Err(error) = update_candidate_draft(
                adapter,
                status,
                &inactive_control,
                ConfigEdit::CandidatePageSize(value),
                &inactive_locale,
            ) {
                ctx.toast_err(error);
            }
        })
        .visible_when(move || selected.get() != value);
    WindUiElement::stack().child(active).child(inactive)
}

pub(super) fn windui_settings_control_group(
    label: String,
    description: String,
    controls: WindUiElement,
) -> WindUiElement {
    WindUiElement::col()
        .width_match()
        .spacing(SPACE_XS)
        .child(
            WindUiElement::label(label)
                .font_size(TEXT_SM)
                .font_weight(WEIGHT_SEMIBOLD),
        )
        .child(
            WindUiElement::label(description)
                .font_size(TEXT_XS)
                .fg_role(WindUiRole::TextMuted),
        )
        .child(controls)
}

pub(super) fn windui_config_core_candidate_layout_controls(
    adapter: WindUiSignal<WindUiConfigAdapter>,
    status: WindUiSignal<String>,
    locale: LocaleCatalog,
) -> WindUiElement {
    let options = adapter.map(|adapter| candidate_layout_ui_options(&adapter.preview()));
    let mode = adapter.map(|adapter| {
        candidate_layout_mode(&adapter.preview()).unwrap_or(CandidateLayoutMode::Automatic)
    });
    let page_size = adapter.map(|adapter| adapter.preview().candidate().page_size());
    let mut modes = WindUiElement::row().spacing(SPACE_XS);
    for layout_mode in [
        CandidateLayoutMode::Automatic,
        CandidateLayoutMode::Stacked,
        CandidateLayoutMode::Flow,
        CandidateLayoutMode::Scroll,
        CandidateLayoutMode::VerticalText,
    ] {
        modes = modes.child(candidate_layout_mode_button(
            layout_mode,
            mode,
            adapter,
            status,
            &locale,
        ));
    }

    let scroll_directions = WindUiElement::row()
        .spacing(SPACE_XS)
        .child(candidate_scroll_direction_button(
            ScrollDirection::Horizontal,
            mode,
            options,
            adapter,
            status,
            &locale,
        ))
        .child(candidate_scroll_direction_button(
            ScrollDirection::Vertical,
            mode,
            options,
            adapter,
            status,
            &locale,
        ));

    let vertical_text_columns = WindUiElement::row()
        .spacing(SPACE_XS)
        .child(candidate_vertical_text_column_button(
            VerticalTextColumnDirection::RightToLeft,
            mode,
            options,
            adapter,
            status,
            &locale,
        ))
        .child(candidate_vertical_text_column_button(
            VerticalTextColumnDirection::LeftToRight,
            mode,
            options,
            adapter,
            status,
            &locale,
        ));

    let mut page_sizes = WindUiElement::row().spacing(SPACE_XS);
    // Pinyin, shuangpin and the tables page 3 to 10 candidates.
    for value in 3..=9 {
        page_sizes = page_sizes.child(config_core_candidate_page_size_button(
            value, page_size, adapter, status, &locale,
        ));
    }

    let reset = WindUiElement::button(locale.text("settings.candidate.reset"))
        .small()
        .outline_soft()
        .neutral()
        .on_click({
            let locale = locale.clone();
            move |ctx| {
                if let Err(error) = reset_candidate_draft(adapter, status, &locale) {
                    ctx.toast_err(error);
                }
            }
        });
    WindUiElement::col()
        .width_match()
        .spacing(SPACE_LG)
        .child(
            WindUiElement::row()
                .width_match()
                .cross(WindUiAlign::Center)
                .child(
                    windui_settings_section_title(&locale.text("settings.candidate.section"))
                        .weight(1.0),
                )
                .child(reset),
        )
        .child(WindUiElement::setting_row_desc(
            locale.text("candidate.layout"),
            locale.text("settings.candidate.layout_hint"),
            modes,
        ))
        .child(
            WindUiElement::col()
                .width_match()
                .visible_when(move || mode.get() == CandidateLayoutMode::Scroll)
                .child(WindUiElement::setting_row_desc(
                    locale.text("settings.candidate.scroll_direction"),
                    locale.text("settings.candidate.scroll_direction_hint"),
                    scroll_directions,
                )),
        )
        .child(
            WindUiElement::col()
                .width_match()
                .visible_when(move || mode.get() == CandidateLayoutMode::VerticalText)
                .child(WindUiElement::setting_row_desc(
                    locale.text("settings.candidate.column_direction"),
                    locale.text("settings.candidate.column_direction_hint"),
                    vertical_text_columns,
                )),
        )
        .child(
            WindUiElement::col()
                .width_match()
                .child(WindUiElement::setting_row_desc(
                    locale.text("candidate.page_size"),
                    locale.text("settings.candidate.page_size_hint"),
                    page_sizes,
                )),
        )
}

/// Thin WindUI adapter over the sole Config Core state and transaction authority.
#[derive(Debug)]
pub(super) struct WindUiConfigAdapter {
    pub(super) path: PathBuf,
    pub(super) installation_root: PathBuf,
    pub(super) data_root: PathBuf,
    pub(super) store: FileStore,
    pub(super) core: ConfigCore,
}

impl WindUiConfigAdapter {
    pub(super) fn load(path: PathBuf) -> Result<Self, String> {
        let store = FileStore::new();
        let core = ConfigCore::recover(&store, &path)
            .map_err(|error| error.to_string())?
            .core;
        let data_root = path.parent().unwrap_or_else(|| Path::new("")).to_path_buf();
        let installation_root = settings_installation_root().unwrap_or_default();
        Ok(Self {
            path,
            installation_root,
            data_root,
            store,
            core,
        })
    }

    #[cfg(test)]
    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn preview(&self) -> ConfigSnapshot {
        self.core
            .preview_visual_snapshot(&self.installation_root, &self.data_root, false)
    }

    pub(super) fn set(&mut self, edit: ConfigEdit) -> Result<(), String> {
        self.core
            .execute(ConfigCommand::Set(edit), &self.store, &self.path)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    pub(super) fn cancel(&mut self) {
        self.core.cancel();
    }

    pub(super) fn reset(&mut self, field: ConfigField) {
        self.core.reset(field);
    }

    pub(super) fn reset_candidate_layout(&mut self) {
        for field in [
            ConfigField::CandidateLayoutType,
            ConfigField::CandidateScrollDirection,
            ConfigField::CandidateVerticalTextColumnDirection,
            ConfigField::CandidatePageSize,
        ] {
            self.reset(field);
        }
    }

    pub(super) fn apply(&mut self) -> Result<(), String> {
        self.core
            .apply(
                &self.store,
                &self.path,
                fcitx5_config_core::CommitFault::None,
            )
            .map_err(|error| error.to_string())?;
        fcitx5_windows_common_core::broadcast_visual_config_changed();
        Ok(())
    }

    /// Why the selected theme does not load, in the author's terms; empty when it does.
    pub(super) fn theme_problem(&self) -> String {
        fcitx5_config_core::theme_problem(
            &self.installation_root,
            &self.data_root,
            self.preview().appearance().theme(),
        )
        .unwrap_or_default()
    }

    pub(super) fn theme_choices(&self) -> Vec<ThemeChoice> {
        control_themes_list_json_for_paths(&self.installation_root, &self.data_root)
            .ok()
            .map(|json| theme_choices_from_json(&json))
            .unwrap_or_default()
    }
}

pub(super) const DEFAULT_THEME_ID: &str = "builtin:default";
pub(super) const CANDIDATE_FONT_SIZE_RANGE: (f64, f64) = (8.0, 48.0);
pub(super) const CANDIDATE_OPACITY_MIN: f32 = 0.2;

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(super) struct ThemeChoice {
    pub(super) id: String,
    pub(super) name: String,
}

pub(super) fn theme_choices_from_json(json: &str) -> Vec<ThemeChoice> {
    #[derive(Deserialize)]
    struct ThemeList {
        themes: Vec<ThemeChoice>,
    }
    serde_json::from_str::<ThemeList>(json)
        .map(|list| list.themes)
        .unwrap_or_default()
}

/// Maps the 0..1 slider position to the candidate opacity range Config Core accepts.
pub(super) fn opacity_from_slider(position: f32) -> f32 {
    let opacity = CANDIDATE_OPACITY_MIN + (1.0 - CANDIDATE_OPACITY_MIN) * position.clamp(0.0, 1.0);
    (opacity * 100.0).round() / 100.0
}

pub(super) fn slider_from_opacity(opacity: f32) -> f32 {
    ((opacity - CANDIDATE_OPACITY_MIN) / (1.0 - CANDIDATE_OPACITY_MIN)).clamp(0.0, 1.0)
}

/// Appearance values edited on the page; each change is saved to Config Core.
#[derive(Clone, Copy)]
pub(super) struct AppearanceControls {
    pub(super) theme: WindUiSignal<usize>,
    /// Index into the font choices; 0 follows the theme's font.
    pub(super) font: WindUiSignal<usize>,
    pub(super) font_loaded: WindUiSignal<usize>,
    pub(super) font_size: WindUiSignal<f64>,
    pub(super) opacity: WindUiSignal<f32>,
}

/// What saving does with the candidate font choice.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum CandidateFontChange {
    Keep,
    FollowTheme,
    Use(String),
}

/// Font dropdown entries: the follow-theme entry, then installed families.
pub(super) fn candidate_font_choices(
    locale: &LocaleCatalog,
    installed: Vec<String>,
) -> Vec<String> {
    std::iter::once(locale.text("settings.candidate.font_theme"))
        .chain(installed)
        .collect()
}

/// The dropdown index of the font the snapshot draws candidates with.
pub(super) fn candidate_font_index(snapshot: &ConfigSnapshot, choices: &[String]) -> usize {
    snapshot
        .fonts()
        .candidate()
        .families()
        .iter()
        .filter(|family| {
            !family.eq_ignore_ascii_case("system") && !family.eq_ignore_ascii_case("inherit")
        })
        .find_map(|family| {
            choices
                .iter()
                .skip(1)
                .position(|choice| choice.eq_ignore_ascii_case(family))
                .map(|index| index + 1)
        })
        .unwrap_or(0)
}

pub(super) fn candidate_font_change(
    choices: &[String],
    loaded: usize,
    selected: usize,
) -> CandidateFontChange {
    if selected == loaded {
        CandidateFontChange::Keep
    } else if selected == 0 {
        CandidateFontChange::FollowTheme
    } else {
        choices
            .get(selected)
            .map_or(CandidateFontChange::Keep, |font| {
                CandidateFontChange::Use(font.clone())
            })
    }
}

impl AppearanceControls {
    pub(super) fn new() -> Self {
        Self {
            theme: windui_signal(0usize),
            font: windui_signal(0usize),
            font_loaded: windui_signal(0usize),
            font_size: windui_signal(16.0f64),
            opacity: windui_signal(1.0f32),
        }
    }

    pub(super) fn sync(
        self,
        adapter: WindUiSignal<WindUiConfigAdapter>,
        themes: &[ThemeChoice],
        fonts: &[String],
    ) {
        let snapshot = adapter.with(WindUiConfigAdapter::preview);
        let font = candidate_font_index(&snapshot, fonts);
        self.font.set(font);
        self.font_loaded.set(font);
        self.theme.set(
            themes
                .iter()
                .position(|theme| theme.id == snapshot.appearance().theme())
                .unwrap_or(0),
        );
        self.font_size
            .set(f64::from(snapshot.fonts().candidate().size_dip()));
        self.opacity
            .set(slider_from_opacity(snapshot.candidate().opacity()));
    }

    pub(super) fn pending_edits(
        self,
        snapshot: &ConfigSnapshot,
        themes: &[ThemeChoice],
    ) -> Vec<ConfigEdit> {
        appearance_edits(
            snapshot,
            themes,
            self.theme.get(),
            self.font_size.get(),
            self.opacity.get(),
        )
    }

    pub(super) fn font_change(self, fonts: &[String]) -> CandidateFontChange {
        candidate_font_change(fonts, self.font_loaded.get(), self.font.get())
    }

    pub(super) fn version(self) -> u64 {
        [
            self.theme.version(),
            self.font.version(),
            self.font_size.version(),
            self.opacity.version(),
        ]
        .into_iter()
        .fold(0, u64::wrapping_add)
    }

    /// Saves what differs from config.toml; `Ok(false)` when nothing did.
    pub(super) fn save(
        self,
        adapter: WindUiSignal<WindUiConfigAdapter>,
        themes: &[ThemeChoice],
        fonts: &[String],
    ) -> Result<bool, String> {
        let mut edits = adapter.with(|adapter| self.pending_edits(&adapter.preview(), themes));
        let font_change = self.font_change(fonts);
        if let CandidateFontChange::Use(font) = &font_change {
            edits.push(ConfigEdit::CandidateFontFamilies(vec![
                font.clone(),
                "system".to_owned(),
            ]));
        }
        if edits.is_empty() && font_change == CandidateFontChange::Keep {
            return Ok(false);
        }
        apply_config_edits(adapter, |adapter| {
            if font_change == CandidateFontChange::FollowTheme {
                adapter.reset(ConfigField::CandidateFontFamilies);
            }
            edits.into_iter().try_for_each(|edit| adapter.set(edit))
        })?;
        self.font_loaded.set(self.font.get());
        Ok(true)
    }
}

pub(super) fn appearance_edits(
    snapshot: &ConfigSnapshot,
    themes: &[ThemeChoice],
    theme: usize,
    font_size: f64,
    opacity_position: f32,
) -> Vec<ConfigEdit> {
    let mut edits = Vec::new();
    if let Some(theme) = themes.get(theme) {
        if theme.id != snapshot.appearance().theme() {
            edits.push(ConfigEdit::Theme(theme.id.clone()));
        }
    }
    let font_size =
        font_size.clamp(CANDIDATE_FONT_SIZE_RANGE.0, CANDIDATE_FONT_SIZE_RANGE.1) as f32;
    if (font_size - snapshot.fonts().candidate().size_dip()).abs() >= 0.5 {
        edits.push(ConfigEdit::CandidateFontSizeDip(font_size));
    }
    let opacity = opacity_from_slider(opacity_position);
    if (opacity - snapshot.candidate().opacity()).abs() >= 0.005 {
        edits.push(ConfigEdit::CandidateOpacity(opacity));
    }
    edits
}

pub(super) fn candidate_layout_mode(
    snapshot: &ConfigSnapshot,
) -> Result<CandidateLayoutMode, String> {
    match snapshot.candidate().layout_type() {
        "automatic" => Ok(CandidateLayoutMode::Automatic),
        "stacked" => Ok(CandidateLayoutMode::Stacked),
        "flow" => Ok(CandidateLayoutMode::Flow),
        "scroll" => Ok(CandidateLayoutMode::Scroll),
        "vertical_text" => Ok(CandidateLayoutMode::VerticalText),
        other => Err(format!(
            "Config Core returned an invalid candidate layout_type {other}"
        )),
    }
}
