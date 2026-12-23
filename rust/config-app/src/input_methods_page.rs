#![forbid(unsafe_code)]

//! The general page: input methods, hotkeys, sign-in start and excluded apps.

use super::*;

/// Hotkeys the engine's switch classifier recognizes.
pub(super) const INPUT_METHOD_HOTKEYS: [&str; 5] = [
    "Ctrl+Space",
    "Ctrl+Shift",
    "Ctrl+Shift+Space",
    "Alt+Shift",
    "Shift",
];

#[derive(Clone, Debug, PartialEq)]
pub(super) struct InputMethodDraft {
    pub(super) enabled: Vec<String>,
    pub(super) default: String,
}

impl InputMethodDraft {
    pub(super) fn from_snapshot(snapshot: &ConfigSnapshot) -> Self {
        Self {
            enabled: snapshot.input_methods().enabled().to_vec(),
            default: snapshot.input_methods().default_id().to_owned(),
        }
    }

    pub(super) fn add(&mut self, id: &str) {
        if !self.enabled.iter().any(|enabled| enabled == id) {
            self.enabled.push(id.to_owned());
        }
    }

    pub(super) fn remove(&mut self, id: &str) {
        if self.enabled.len() <= 1 {
            return;
        }
        self.enabled.retain(|enabled| enabled != id);
        if self.default == id {
            self.default.clone_from(&self.enabled[0]);
        }
    }

    pub(super) fn move_up(&mut self, id: &str) {
        if let Some(index) = self.enabled.iter().position(|enabled| enabled == id) {
            if index > 0 {
                self.enabled.swap(index - 1, index);
            }
        }
    }

    pub(super) fn make_default(&mut self, id: &str) {
        if self.enabled.iter().any(|enabled| enabled == id) {
            self.default = id.to_owned();
        }
    }

    /// Moves the default off an input method that is no longer installed (its
    /// plugin was removed or turned off) onto the first one that is, as the
    /// engine itself does. Returns whether the default changed.
    pub(super) fn default_to_available(&mut self, choices: &[InputMethodChoice]) -> bool {
        let available = |id: &str| choices.iter().any(|choice| choice.id == id);
        if choices.is_empty() || available(&self.default) {
            return false;
        }
        match self.enabled.iter().find(|id| available(id)) {
            Some(id) => {
                self.default.clone_from(id);
                true
            }
            None => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct InputMethodRow {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) is_default: bool,
    /// Its plugin is installed and on. An input method whose plugin was
    /// removed stays in the list, so turning the plugin back on restores it,
    /// but the engine cannot use it.
    pub(super) available: bool,
    pub(super) first: bool,
    pub(super) only: bool,
}

pub(super) fn input_method_display_name(id: &str, choices: &[InputMethodChoice]) -> String {
    choices
        .iter()
        .find(|choice| choice.id == id)
        .map_or_else(|| id.to_owned(), |choice| choice.name.clone())
}

pub(super) fn input_method_rows(
    draft: &InputMethodDraft,
    choices: &[InputMethodChoice],
) -> Vec<InputMethodRow> {
    draft
        .enabled
        .iter()
        .enumerate()
        .map(|(index, id)| InputMethodRow {
            id: id.clone(),
            name: input_method_display_name(id, choices),
            is_default: *id == draft.default,
            available: choices.is_empty() || choices.iter().any(|choice| choice.id == *id),
            first: index == 0,
            only: draft.enabled.len() == 1,
        })
        .collect()
}

pub(super) fn addable_input_methods(
    draft: &InputMethodDraft,
    choices: &[InputMethodChoice],
) -> Vec<InputMethodChoice> {
    choices
        .iter()
        .filter(|choice| !draft.enabled.contains(&choice.id))
        .cloned()
        .collect()
}

pub(super) fn installed_input_method_choices(locale: &LocaleCatalog) -> Vec<InputMethodChoice> {
    let install_root = settings_installation_root();
    let data_root = fcitx5_windows_common_core::default_fcitx5_data_root_for_current_process();
    match (install_root, data_root) {
        (Some(install_root), Some(data_root)) => discover_input_methods(
            &input_method_directories(&install_root, &data_root),
            locale.tag(),
        ),
        _ => Vec::new(),
    }
}

/// The installation Settings belongs to. A copy under `runtime\<generation>\bin`
/// belongs to the installation two levels above the generation.
pub(super) fn settings_installation_root() -> Option<PathBuf> {
    let exe = env::current_exe().ok()?;
    fcitx5_windows_common_core::engine_client::installation_root_for_module(&exe)
        .or_else(|| exe.parent()?.parent().map(Path::to_path_buf))
}

pub(super) fn windui_engine_restart_channel(
    app: &mut WindUiApp,
    fcitx_pages: FcitxConfigPages,
    locale: LocaleCatalog,
) -> WindUiSender<Result<(), String>> {
    app.channel::<Result<(), String>>(move |ctx, result| match result {
        Ok(()) => {
            // The restarted engine has loaded the new input method's addon:
            // its options and the engine's list are worth reading again.
            fcitx_pages.refresh_lists();
            ctx.toast_ok(locale.text("settings.input.applied"));
        }
        Err(error) => {
            ctx.toast_err(locale.format("settings.input.restart_failed", &[("error", &error)]))
        }
    })
}

/// The sidebar position of the Rime page.
pub(super) const PLUGINS_NAV: usize = 2;
pub(super) const RIME_NAV: usize = 3;
pub(super) const FCITX_NAV: usize = 4;
pub(super) const SYSTEM_NAV: usize = 5;

/// Rime's settings all start on the Rime page (schemes, downloads, sync and
/// a link to Fcitx's own Rime options), so every Rime "options" button
/// leads there.
pub(super) fn open_rime_page(nav: WindUiSignal<usize>, fcitx_pages: FcitxConfigPages) {
    fcitx_pages.close();
    nav.set(RIME_NAV);
}

pub(super) fn windui_input_method_row(
    row: InputMethodRow,
    draft: WindUiSignal<InputMethodDraft>,
    fcitx_pages: FcitxConfigPages,
    nav: WindUiSignal<usize>,
    locale: LocaleCatalog,
) -> WindUiElement {
    let (options_id, options_title) = (row.id.clone(), row.name.clone());
    let configurable_id = row.id.clone();
    let is_rime = row.id == RIME_ADDON && row.available;
    let options = WindUiElement::button(locale.text("settings.input.options"))
        .small()
        .outline()
        .visible_when(move || is_rime || fcitx_pages.input_method_configurable(&configurable_id))
        .on_click(move |_| {
            if is_rime {
                open_rime_page(nav, fcitx_pages);
            } else {
                fcitx_pages.open(input_method_uri(&options_id), options_title.clone());
            }
        });
    let (default_id, up_id, remove_id) = (row.id.clone(), row.id.clone(), row.id.clone());
    let default_control = if !row.available {
        WindUiElement::badge_intent(
            locale.text("settings.input.unavailable"),
            WindUiIntent::Warning,
        )
    } else if row.is_default {
        WindUiElement::badge_intent(locale.text("settings.input.default"), WindUiIntent::Success)
    } else {
        WindUiElement::button(locale.text("settings.input.make_default"))
            .small()
            .outline()
            .on_click(move |_| draft.update(|draft| draft.make_default(&default_id)))
    };
    WindUiElement::row()
        .width_match()
        .height(INPUT_METHOD_ROW_HEIGHT)
        .cross(WindUiAlign::Center)
        .spacing(SPACE_SM)
        .padding_xy(SPACE_MD, SPACE_XS)
        .bg_role(WindUiRole::SurfaceAlt)
        .child(
            WindUiElement::col()
                .weight(1.0)
                .spacing(SPACE_2XS)
                .child(
                    WindUiElement::label(row.name)
                        .font_size(TEXT_SM)
                        .font_weight(WEIGHT_SEMIBOLD)
                        .max_lines(1)
                        .truncate(WindUiTruncate::End),
                )
                .child(
                    WindUiElement::label(row.id)
                        .font_size(TEXT_XS)
                        .fg_role(WindUiRole::TextMuted)
                        .max_lines(1),
                ),
        )
        .child(options)
        .child(default_control)
        .child(
            WindUiElement::button(locale.text("settings.input.move_up"))
                .small()
                .outline()
                .neutral()
                .enabled(!row.first)
                .on_click(move |_| draft.update(|draft| draft.move_up(&up_id))),
        )
        .child(
            WindUiElement::button(locale.text("settings.input.remove"))
                .small()
                .outline()
                .neutral()
                .enabled(!row.only)
                .on_click(move |_| draft.update(|draft| draft.remove(&remove_id))),
        )
}

/// Height of one row in the enabled input method list.
pub(super) const INPUT_METHOD_ROW_HEIGHT: i32 = 48;

/// The input method list and switch hotkeys, written to config.toml through
/// Config Core as soon as they change.
pub(super) fn windui_input_method_settings(
    adapter: WindUiSignal<WindUiConfigAdapter>,
    choices: Vec<InputMethodChoice>,
    plugin_snapshot: WindUiSignal<PluginManagerSnapshot>,
    restart_sender: WindUiSender<Result<(), String>>,
    fcitx_pages: FcitxConfigPages,
    nav: WindUiSignal<usize>,
    locale: &LocaleCatalog,
) -> WindUiElement {
    let snapshot = adapter.with(|adapter| adapter.preview());
    let draft = windui_signal(InputMethodDraft::from_snapshot(&snapshot));
    let choices = windui_signal(choices);
    // A plugin installed, removed or switched while Settings is open changes
    // the input methods on offer, and so does the engine's own list once it
    // reloads: look again then, not only at startup.
    let refresh_locale = locale.clone();
    save_on_change(
        move || {
            plugin_snapshot
                .version()
                .wrapping_add(fcitx_pages.input_methods.version())
        },
        Duration::from_millis(300),
        move |_| {
            let fresh = fcitx_pages.input_methods.with(|entries| {
                with_engine_input_methods(
                    installed_input_method_choices(&refresh_locale),
                    entries
                        .iter()
                        .map(|entry| (entry.id.as_str(), entry.name.as_str())),
                )
            });
            if choices.with(|current| *current != fresh) {
                // The rows and the add list derive from the draft; touching it
                // rebuilds them with the new names and choices. A default whose
                // plugin is gone moves to one the engine can use, which saves.
                draft.update(|draft| {
                    draft.default_to_available(&fresh);
                });
                choices.set(fresh);
            }
        },
    );
    let hotkey_index = |value: &str| {
        INPUT_METHOD_HOTKEYS
            .iter()
            .position(|hotkey| *hotkey == value)
            .unwrap_or(0)
    };
    let toggle = windui_signal(hotkey_index(snapshot.hotkeys().toggle_input_method()));
    let next = windui_signal(hotkey_index(snapshot.hotkeys().next_input_method()));

    let rows = draft.map(move |draft| choices.with(|choices| input_method_rows(draft, choices)));
    let row_locale = locale.clone();
    let list = WindUiElement::list_signal(
        rows,
        |row| row.id.clone(),
        move |row| windui_input_method_row(row, draft, fcitx_pages, nav, row_locale.clone()),
    )
    .width_match()
    // As tall as its rows, all of them: the page scrolls, and a list capped
    // at a few rows hid the input methods below them with no sign they were
    // there.
    .height_wrap();

    let addable =
        draft.map(move |draft| choices.with(|choices| addable_input_methods(draft, choices)));
    let addable_names = addable.map(|choices| {
        choices
            .iter()
            .map(|choice| format!("{} ({})", choice.name, choice.id))
            .collect::<Vec<_>>()
    });
    let add_selection = windui_signal(0usize);
    let add_row = WindUiElement::row()
        .width_match()
        .cross(WindUiAlign::Center)
        .spacing(SPACE_SM)
        .child(
            WindUiElement::dropdown_signal(addable_names, add_selection)
                .weight(1.0)
                .enabled_when(move || addable.with(|choices| !choices.is_empty())),
        )
        .child(
            WindUiElement::button(locale.text("settings.input.add"))
                .small()
                .enabled_when(move || addable.with(|choices| !choices.is_empty()))
                .on_click(move |_| {
                    let choice = addable.with(|choices| {
                        choices
                            .get(add_selection.get().min(choices.len().saturating_sub(1)))
                            .cloned()
                    });
                    if let Some(choice) = choice {
                        draft.update(|draft| draft.add(&choice.id));
                        add_selection.set(0);
                    }
                }),
        );

    let hotkey_labels = INPUT_METHOD_HOTKEYS.map(str::to_owned).to_vec();
    // The engine reloads config.toml, so a change to the list or the default
    // applies at once. Only an input method the engine did not start with
    // needs a restart: its addon is loaded at startup.
    let mut applied = draft.get();
    let saved_message = locale.text("settings.fcitx.saved");
    save_on_change(
        move || draft.version(),
        Duration::ZERO,
        move |ctx| {
            let next = draft.get();
            if next == applied {
                return;
            }
            let result = apply_config_edits(adapter, |adapter| {
                adapter.set(ConfigEdit::InputMethods {
                    enabled: next.enabled.clone(),
                    default: next.default.clone(),
                })
            });
            if let Err(error) = result {
                ctx.toast_err(error);
                draft.set(applied.clone());
                return;
            }
            let added = next.enabled.iter().any(|id| !applied.enabled.contains(id));
            applied = next;
            if added {
                let sender = restart_sender.clone();
                thread::spawn(move || {
                    let _ =
                        sender.send(run_control(&[OsString::from("--restart-engine")]).map(|_| ()));
                });
            } else {
                ctx.toast_ok(saved_message.clone());
            }
        },
    );
    let same_message = locale.text("settings.shortcuts.same");
    let mut applied_hotkeys = (toggle.get(), next.get());
    save_on_change(
        move || toggle.version().wrapping_add(next.version()),
        Duration::ZERO,
        move |ctx| {
            let hotkeys = (toggle.get(), next.get());
            if hotkeys == applied_hotkeys {
                return;
            }
            if hotkeys.0 == hotkeys.1 {
                ctx.toast_err(same_message.clone());
                toggle.set(applied_hotkeys.0);
                next.set(applied_hotkeys.1);
                return;
            }
            let result = apply_config_edits(adapter, |adapter| {
                adapter
                    .set(ConfigEdit::HotkeyToggleInputMethod(
                        INPUT_METHOD_HOTKEYS[hotkeys.0.min(INPUT_METHOD_HOTKEYS.len() - 1)]
                            .to_owned(),
                    ))
                    .and_then(|()| {
                        adapter.set(ConfigEdit::HotkeyNextInputMethod(
                            INPUT_METHOD_HOTKEYS[hotkeys.1.min(INPUT_METHOD_HOTKEYS.len() - 1)]
                                .to_owned(),
                        ))
                    })
            });
            match result {
                Ok(()) => applied_hotkeys = hotkeys,
                Err(error) => {
                    ctx.toast_err(error);
                    toggle.set(applied_hotkeys.0);
                    next.set(applied_hotkeys.1);
                }
            }
        },
    );

    WindUiElement::col()
        .width_match()
        .spacing(SPACE_XL)
        .child(windui_settings_card(
            WindUiElement::col()
                .width_match()
                .spacing(SPACE_MD)
                .child(windui_settings_section_title(
                    &locale.text("settings.input.section"),
                ))
                .child(
                    WindUiElement::label(locale.text("settings.input.list_hint"))
                        .font_size(TEXT_XS)
                        .fg_role(WindUiRole::TextMuted)
                        .width_match(),
                )
                .child(list)
                .child(add_row)
                .child(
                    WindUiElement::label(locale.text("settings.input.add_hint"))
                        .font_size(TEXT_XS)
                        .fg_role(WindUiRole::TextMuted)
                        .width_match(),
                ),
        ))
        .child(windui_settings_card(
            WindUiElement::col()
                .width_match()
                .spacing(SPACE_LG)
                .child(windui_settings_section_title(
                    &locale.text("settings.shortcuts.section"),
                ))
                .child(WindUiElement::setting_row_desc(
                    locale.text("settings.shortcuts.toggle_input_method"),
                    locale.text("settings.shortcuts.toggle_input_method_hint"),
                    WindUiElement::dropdown(hotkey_labels.clone(), toggle).width(180),
                ))
                .child(WindUiElement::setting_row_desc(
                    locale.text("settings.shortcuts.next_input_method"),
                    locale.text("settings.shortcuts.next_input_method_hint"),
                    WindUiElement::dropdown(hotkey_labels, next).width(180),
                )),
        ))
}

/// Starting the launcher at sign-in lets packaged (UWP) apps, which cannot
/// start it themselves, type from the first keystroke.
pub(super) fn windui_sign_in_startup_settings(locale: &LocaleCatalog) -> WindUiElement {
    let enabled = windui_signal(control_startup_query().unwrap_or(false));
    windui_settings_card(
        WindUiElement::col()
            .width_match()
            .spacing(SPACE_MD)
            .child(windui_settings_section_title(
                &locale.text("settings.startup.section"),
            ))
            .child(WindUiElement::setting_row_desc(
                locale.text("settings.startup.sign_in"),
                locale.text("settings.startup.sign_in_hint"),
                WindUiElement::switch(enabled).on_switch_change(move |_, value| {
                    if control_startup_set(value).is_err() {
                        enabled.set(!value);
                    }
                }),
            )),
    )
}

/// The short hint beside the caret that names the mode or scheme after the
/// user switches it.
pub(super) fn windui_mode_hint_settings(
    adapter: WindUiSignal<WindUiConfigAdapter>,
    locale: &LocaleCatalog,
) -> WindUiElement {
    let enabled = windui_signal(adapter.with(|adapter| adapter.preview().ui().mode_hint()));
    windui_settings_card(
        WindUiElement::col()
            .width_match()
            .spacing(SPACE_MD)
            .child(windui_settings_section_title(
                &locale.text("settings.mode_hint.section"),
            ))
            .child(WindUiElement::setting_row_desc(
                locale.text("settings.mode_hint.show"),
                locale.text("settings.mode_hint.show_hint"),
                WindUiElement::switch(enabled).on_switch_change(move |_, value| {
                    let saved = apply_config_edits(adapter, |adapter| {
                        adapter.set(ConfigEdit::UiModeHint(value))
                    });
                    if saved.is_err() {
                        enabled.set(!value);
                    }
                }),
            )),
    )
}

/// The TSF reads this file (one executable name per line) when an app starts
/// and leaves the apps it lists without key handling.
pub(super) const EXCLUDED_APPS_FILE_NAME: &str = "tsf-excluded-apps.txt";

pub(super) fn excluded_apps_path() -> Option<PathBuf> {
    fcitx5_windows_common_core::default_fcitx5_data_root_for_current_process()
        .map(|root| root.join(EXCLUDED_APPS_FILE_NAME))
}

/// Writes the list through a temporary file so the TSF never reads half of it.
pub(super) fn save_excluded_apps(path: &Path, text: &str) -> std::io::Result<()> {
    let mut body = text.trim_end().to_owned();
    if !body.is_empty() {
        body.push('\n');
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let staged = path.with_extension("txt.new");
    fs::write(&staged, body)?;
    fs::rename(&staged, path)
}

/// Apps where keys should reach the app unchanged, such as games whose
/// anti-cheat does not get along with input methods.
pub(super) fn windui_excluded_apps_settings(locale: &LocaleCatalog) -> WindUiElement {
    let path = excluded_apps_path();
    let initial = path
        .as_deref()
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_default();
    let text = windui_signal(initial);
    let failed = locale.text("settings.excluded_apps.save_failed");
    let mut saved = text.get();
    save_on_change(
        move || text.version(),
        SETTINGS_SAVE_DELAY,
        move |ctx| {
            let next = text.get();
            if next == saved {
                return;
            }
            let result = path
                .as_deref()
                .ok_or_else(|| std::io::Error::other("no data directory"))
                .and_then(|path| save_excluded_apps(path, &next));
            match result {
                Ok(()) => saved = next,
                Err(error) => ctx.toast_err(failed.replace("{error}", &error.to_string())),
            }
        },
    );
    windui_settings_card(
        WindUiElement::col()
            .width_match()
            .spacing(SPACE_SM)
            .child(windui_settings_section_title(
                &locale.text("settings.excluded_apps.section"),
            ))
            .child(
                WindUiElement::label(locale.text("settings.excluded_apps.hint"))
                    .font_size(TEXT_XS)
                    .fg_role(WindUiRole::TextMuted)
                    .width_match(),
            )
            .child(
                WindUiElement::text_input(text, "game.exe")
                    .multiline()
                    .width_match()
                    .height(96),
            ),
    )
}
