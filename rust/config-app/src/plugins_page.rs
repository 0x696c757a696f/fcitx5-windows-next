#![forbid(unsafe_code)]

//! The plugin page.

use super::*;

/// Control's error code when no verified repository cache exists yet.
pub(super) const REPOSITORY_NOT_DOWNLOADED: &str = "repository_unavailable";

pub(super) fn execute_plugin_operation(
    operation: &PluginOperation,
) -> Result<PluginManagerSnapshot, String> {
    if matches!(operation, PluginOperation::InitialLoad) {
        return execute_plugin_operation(&PluginOperation::List);
    }
    let arguments = plugin_control_arguments(operation)?;
    let timeout_ms = match operation {
        PluginOperation::Refresh | PluginOperation::Install(_) | PluginOperation::Update(_) => {
            CONTROL_TRANSFER_TIMEOUT_MS
        }
        _ => CONTROL_TIMEOUT_MS,
    };
    let output = run_control_within(&arguments, timeout_ms)?;
    if matches!(operation, PluginOperation::List) {
        return parse_control_package_list(&output);
    }
    let list = run_control(&plugin_control_arguments(&PluginOperation::List)?)?;
    parse_control_package_list(&list)
}

pub(super) fn needs_initial_refresh(snapshot: &PluginManagerSnapshot) -> bool {
    !snapshot.repository_available
        && snapshot.repository_error.as_deref() == Some(REPOSITORY_NOT_DOWNLOADED)
}

pub(super) fn spawn_plugin_operation(
    sender: WindUiSender<PluginResponse>,
    operation: PluginOperation,
) {
    thread::spawn(move || {
        // The page waits for this response; a panic must still end the operation.
        let result = std::panic::catch_unwind(|| execute_plugin_operation(&operation))
            .unwrap_or_else(|_| Err("fcitx5-control.exe 返回失败".to_owned()));
        let _ = sender.send(PluginResponse { operation, result });
    });
}

/// The package state worth a badge; `None` for a plain enabled or
/// installable package, which the row's buttons already tell.
pub(super) fn plugin_status(
    package: &ControlPackage,
    locale: &LocaleCatalog,
) -> Option<(String, WindUiIntent)> {
    if package.update_available {
        return Some((
            locale.text("packages.state.update_available"),
            WindUiIntent::Primary,
        ));
    }
    let (key, intent) = match package.state.as_deref() {
        Some("bundled") => ("packages.state.bundled", WindUiIntent::Neutral),
        Some("disabled") => ("packages.state.disabled", WindUiIntent::Neutral),
        Some("trust-failed") => ("packages.state.trust_failed", WindUiIntent::Danger),
        Some("incompatible") => ("packages.state.incompatible", WindUiIntent::Warning),
        Some("pending-restart") => ("packages.state.pending_restart", WindUiIntent::Warning),
        _ if package.installed_version.is_some() => {
            ("packages.state.enabled", WindUiIntent::Success)
        }
        _ if package.available_version.is_some() => return None,
        _ => ("packages.state.unavailable", WindUiIntent::Neutral),
    };
    Some((locale.text(key), intent))
}

pub(super) fn package_allows_installed_action(package: &ControlPackage) -> bool {
    package.installed_version.is_some()
        && !matches!(
            package.state.as_deref(),
            Some("bundled" | "trust-failed" | "incompatible" | "pending-restart")
        )
}

/// Everything a row action needs.
#[derive(Clone)]
pub(super) struct PluginActions {
    pub(super) snapshot: WindUiSignal<PluginManagerSnapshot>,
    pub(super) busy: WindUiSignal<bool>,
    pub(super) status: WindUiSignal<String>,
    pub(super) sender: WindUiSender<PluginResponse>,
    pub(super) locale: LocaleCatalog,
    /// The sidebar selection, for the Rime row's link to the Rime page.
    pub(super) nav: WindUiSignal<usize>,
}

impl PluginActions {
    pub(super) fn start(&self, operation: PluginOperation, title: &str) {
        self.busy.set(true);
        let operation_label = operation.label(&self.locale);
        self.status.set(self.locale.format(
            "settings.plugins.operation.running",
            &[("operation", &operation_label), ("id", title)],
        ));
        spawn_plugin_operation(self.sender.clone(), operation);
    }

    /// A button for `action` on package `id`, shown only when Control allows it.
    pub(super) fn button(
        &self,
        id: &str,
        title: &str,
        action: PluginAction,
        primary: bool,
    ) -> Option<WindUiElement> {
        let operation = plugin_operation_for(&self.snapshot.get(), id, action)?;
        let label = operation.label(&self.locale);
        let actions = self.clone();
        let title = title.to_owned();
        let busy = self.busy;
        let button = WindUiElement::button(label).small();
        let button = if primary { button } else { button.outline() };
        Some(
            button
                .enabled_when(move || !busy.get())
                .on_click(move |_| actions.start(operation.clone(), &title)),
        )
    }
}

pub(super) fn windui_plugin_row(
    row: PluginCatalogRow,
    actions: &PluginActions,
    fcitx_pages: FcitxConfigPages,
) -> WindUiElement {
    let locale = &actions.locale;
    // A plugin package "fcitx5-<addon>" carries the Fcitx addon "<addon>";
    // its options open here once the engine runs it.
    let addon = row.id.strip_prefix("fcitx5-").unwrap_or(&row.id).to_owned();
    let configurable_addon = addon.clone();
    let options_title = row.title.clone();
    let nav = actions.nav;
    let mut buttons = WindUiElement::row()
        .cross(WindUiAlign::Center)
        .spacing(SPACE_SM)
        .child(
            WindUiElement::button(locale.text("settings.fcitx.open"))
                .small()
                .outline()
                .neutral()
                .visible_when(move || fcitx_pages.addon_configurable(&configurable_addon))
                .on_click(move |_| {
                    if addon == RIME_ADDON {
                        open_rime_page(nav, fcitx_pages);
                    } else {
                        fcitx_pages.open(addon_uri(&addon), options_title.clone());
                    }
                }),
        );
    for (action, primary) in [
        (PluginAction::Install, true),
        (PluginAction::Update, true),
        (PluginAction::Toggle, false),
        (PluginAction::Remove, false),
    ] {
        if let Some(button) = actions.button(&row.id, &row.title, action, primary) {
            buttons = buttons.child(button);
        }
    }
    let mut heading = WindUiElement::row()
        .cross(WindUiAlign::Center)
        .spacing(SPACE_SM)
        .child(
            WindUiElement::label(row.title.clone())
                .font_size(TEXT_SM)
                .font_weight(WEIGHT_SEMIBOLD)
                .max_lines(1)
                .truncate(WindUiTruncate::End),
        )
        .child(
            WindUiElement::label(row.category.clone())
                .font_size(TEXT_XS)
                .fg_role(WindUiRole::TextMuted),
        );
    if let Some((status, intent)) = plugin_status(&row.package, locale) {
        heading = heading.child(WindUiElement::badge_intent(status, intent));
    }
    let version = row
        .package
        .installed_version
        .clone()
        .or_else(|| row.package.available_version.clone())
        .map(|version| format!(" · {version}"))
        .unwrap_or_default();
    WindUiElement::row()
        .width_match()
        .cross(WindUiAlign::Center)
        .spacing(SPACE_MD)
        .padding_xy(SPACE_SM, SPACE_SM)
        .child(
            WindUiElement::col()
                .weight(1.0)
                .spacing(SPACE_2XS)
                .child(heading)
                .child(
                    WindUiElement::label(format!("{}{version}", row.summary))
                        .font_size(TEXT_XS)
                        .fg_role(WindUiRole::TextMuted)
                        .max_lines(1)
                        .truncate(WindUiTruncate::End),
                ),
        )
        .child(buttons)
}

/// One group of plugin rows in a card, hidden while it is empty.
pub(super) fn windui_plugin_section(
    title: String,
    rows: WindUiSignal<Vec<PluginCatalogRow>>,
    actions: PluginActions,
    fcitx_pages: FcitxConfigPages,
) -> WindUiElement {
    let list = WindUiElement::list_signal(
        rows,
        // A row is rebuilt when what its buttons depend on changes.
        |row| {
            format!(
                "{}|{:?}|{:?}|{:?}|{}",
                row.id,
                row.package.state,
                row.package.installed_version,
                row.package.available_version,
                row.package.update_available
            )
        },
        move |row| windui_plugin_row(row, &actions, fcitx_pages),
    )
    .width_match();
    let count = rows.map(Vec::len);
    WindUiElement::col()
        .width_match()
        .spacing(SPACE_SM)
        .visible_when(move || count.get() > 0)
        .child(windui_settings_section_title(&title))
        .child(windui_settings_card(list))
}

pub(super) fn windui_plugins_page(
    snapshot: WindUiSignal<PluginManagerSnapshot>,
    busy: WindUiSignal<bool>,
    operation_status: WindUiSignal<String>,
    sender: WindUiSender<PluginResponse>,
    fcitx_pages: FcitxConfigPages,
    nav: WindUiSignal<usize>,
    locale: LocaleCatalog,
) -> WindUiElement {
    // Installing, removing or switching a plugin changes what the engine runs.
    save_on_change(
        move || snapshot.version(),
        Duration::from_millis(1500),
        move |_| fcitx_pages.refresh_lists(),
    );
    let rows_locale = locale.clone();
    let rows = snapshot.map(move |state| plugin_catalog_rows(state, &rows_locale));
    let installed = rows.map(|rows| rows.iter().filter(|row| row.installed()).cloned().collect());
    let available = rows.map(|rows| {
        rows.iter()
            .filter(|row| !row.installed())
            .cloned()
            .collect()
    });
    let repository_locale = locale.clone();
    let repository = snapshot.map(move |state| {
        if !state.loaded {
            repository_locale.text("settings.plugins.repository.loading")
        } else if state.repository_available {
            repository_locale.text("settings.plugins.repository.ready")
        } else if state.repository_error.as_deref() == Some(REPOSITORY_NOT_DOWNLOADED) {
            repository_locale.text("settings.plugins.repository.not_downloaded")
        } else {
            let detail = state
                .repository_error
                .as_deref()
                .map(|error| format!(": {}", localized_plugin_error(&repository_locale, error)))
                .unwrap_or_default();
            repository_locale.format(
                "settings.plugins.repository.unavailable",
                &[("detail", &detail)],
            )
        }
    });
    let actions = PluginActions {
        snapshot,
        busy,
        status: operation_status,
        sender: sender.clone(),
        locale: locale.clone(),
        nav,
    };
    let refresh_sender = sender.clone();
    let refresh_locale = locale.clone();
    let repair_locale = locale.clone();
    // The repository's state reads as a heading; what the last action did
    // sits under it and is hidden while there is nothing to say.
    let header = WindUiElement::row()
        .width_match()
        .bg_role(WindUiRole::Surface)
        .corner(RADIUS_XL)
        .border_role(WindUiRole::Border, 1)
        .padding_xy(SPACE_LG, SPACE_MD)
        .cross(WindUiAlign::Center)
        .spacing(SPACE_SM)
        .child(
            WindUiElement::col()
                .weight(1.0)
                .spacing(SPACE_2XS)
                .child(
                    WindUiElement::label_signal(repository)
                        .font_size(TEXT_SM)
                        .font_weight(WEIGHT_SEMIBOLD)
                        .fg_role(WindUiRole::Text)
                        .width_match(),
                )
                .child(
                    WindUiElement::label_signal(operation_status)
                        .font_size(TEXT_XS)
                        .fg_role(WindUiRole::TextMuted)
                        .width_match()
                        .visible_when(move || operation_status.with(|text| !text.is_empty())),
                ),
        )
        .child(
            WindUiElement::button(locale.text("packages.refresh"))
                .small()
                .outline()
                .enabled_when(move || !busy.get())
                .on_click(move |_| {
                    busy.set(true);
                    operation_status.set(refresh_locale.text("settings.plugins.refresh_signed"));
                    spawn_plugin_operation(refresh_sender.clone(), PluginOperation::Refresh);
                }),
        )
        .child(
            WindUiElement::button(locale.text("settings.plugins.operation.repair"))
                .small()
                .outline()
                .neutral()
                .tooltip(locale.text("settings.plugins.repair_hint"))
                .enabled_when(move || !busy.get())
                .on_click(move |_| {
                    busy.set(true);
                    operation_status
                        .set(repair_locale.text("settings.plugins.operation.repairing"));
                    spawn_plugin_operation(sender.clone(), PluginOperation::Repair);
                }),
        );
    WindUiElement::scroll().fill().child(
        WindUiElement::col()
            .width_match()
            .padding(SPACE_XL)
            .spacing(SPACE_LG)
            .child(windui_settings_page_title(
                &locale.text("nav.packages"),
                &locale.text("settings.plugins.subtitle"),
            ))
            .child(header)
            .child(windui_plugin_section(
                locale.text("settings.plugins.installed"),
                installed,
                actions.clone(),
                fcitx_pages,
            ))
            .child(windui_plugin_section(
                locale.text("settings.plugins.available"),
                available,
                actions,
                fcitx_pages,
            )),
    )
}
