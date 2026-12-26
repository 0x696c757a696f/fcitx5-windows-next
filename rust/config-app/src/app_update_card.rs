#![forbid(unsafe_code)]

//! The "Updates" card on the general page: the automatic update switches,
//! the current state, and buttons to check now or install a downloaded
//! update. Control does the work (`fcitx5-control --app-update-*`).

use std::ffi::OsString;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use fcitx5_process_execution_core::run_process_bounded;
use serde::Deserialize;
use windui::prelude::{
    signal as windui_signal, Align as WindUiAlign, App as WindUiApp, Element as WindUiElement,
    Role as WindUiRole, Sender as WindUiSender, Signal as WindUiSignal,
};

use super::design::{SPACE_MD, SPACE_SM, TEXT_XS};
use super::input_methods_page::settings_installation_root;
use super::settings_locale::LocaleCatalog;
use super::{
    run_control, run_control_within, windui_settings_card, windui_settings_section_title,
    CONTROL_TRANSFER_TIMEOUT_MS,
};

/// `fcitx5-control --app-update-status`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub(crate) struct UpdateStatus {
    format_version: u32,
    supported: bool,
    reason: Option<String>,
    current: Option<String>,
    automatic: bool,
    include_prereleases: bool,
    last_check: u64,
    available: Option<String>,
    ready: bool,
    last_error: Option<String>,
}

fn parse_status(output: &str) -> Result<UpdateStatus, String> {
    let status: UpdateStatus = serde_json::from_str(output.trim()).map_err(|e| e.to_string())?;
    if status.format_version != 1 {
        return Err("unsupported update status".to_owned());
    }
    Ok(status)
}

enum Operation {
    Status,
    Set(&'static str, bool),
    Check,
    Install,
}

impl Operation {
    fn arguments(&self) -> Vec<OsString> {
        let on_off = |value: bool| if value { "on" } else { "off" };
        match self {
            Self::Status => vec!["--app-update-status".into()],
            Self::Set(name, value) => vec![
                "--app-update-set".into(),
                (*name).into(),
                on_off(*value).into(),
            ],
            Self::Check => vec!["--app-update-check".into()],
            Self::Install => vec!["--app-update-install".into()],
        }
    }
}

struct Response {
    installing: bool,
    /// The installer has finished: Settings starts again as the new version.
    installed: bool,
    result: Result<UpdateStatus, String>,
}

/// How often and how long Settings looks for the end of an installation it
/// started. Only then; nothing is polled otherwise.
const INSTALL_POLL: Duration = Duration::from_secs(3);
const INSTALL_POLLS: u32 = 300;

/// Whether the installed program is the version that was being installed.
fn installed_version_is(status: &UpdateStatus, target: &str) -> bool {
    !target.is_empty() && status.current.as_deref() == Some(target)
}

/// The installer was started and the new version never appeared.
const NOT_INSTALLED: &str = "not-installed";
const INSTALL_STATUS_TIMEOUT_MS: u32 = 30_000;
const INSTALL_STATUS_MAX_BYTES: usize = 64 * 1024;

/// A program in the installation's own `bin`, which the installer replaces.
/// Settings itself may run from `runtime\<generation>\bin`, where the
/// programs beside it stay the old version after an update.
fn installed_program(name: &str) -> Option<PathBuf> {
    Some(settings_installation_root()?.join("bin").join(name))
}

/// Waits until the installation's Control reports `target` as the installed
/// version. Control is missing or busy for moments during the installation,
/// so a failed call only means "not yet".
pub(crate) fn wait_for_installed(target: &str) -> Option<UpdateStatus> {
    for _ in 0..INSTALL_POLLS {
        thread::sleep(INSTALL_POLL);
        let status = installed_program("fcitx5-control.exe")
            .and_then(|control| {
                run_process_bounded(
                    &control,
                    &Operation::Status.arguments(),
                    INSTALL_STATUS_TIMEOUT_MS,
                    INSTALL_STATUS_MAX_BYTES,
                )
                .ok()
            })
            .filter(|result| result.success)
            .and_then(|result| parse_status(&result.output).ok());
        if let Some(status) = status.filter(|status| installed_version_is(status, target)) {
            return Some(status);
        }
    }
    None
}

/// Opens the installation's Settings, which is the new version now. This
/// process still runs the old one.
fn reopen_settings() -> bool {
    installed_program("fcitx5-config.exe")
        .is_some_and(|path| std::process::Command::new(path).spawn().is_ok())
}

fn execute(operation: &Operation) -> Result<UpdateStatus, String> {
    let output = match operation {
        Operation::Check | Operation::Install => {
            run_control_within(&operation.arguments(), CONTROL_TRANSFER_TIMEOUT_MS)
        }
        _ => run_control(&operation.arguments()),
    };
    match output {
        Ok(output) => parse_status(&output),
        // The failure is in the state too; show the state when it can be read.
        Err(error) => match run_control(&Operation::Status.arguments()) {
            Ok(output) => parse_status(&output).and_then(|status| {
                if status.last_error.is_some() {
                    Ok(status)
                } else {
                    Err(error)
                }
            }),
            Err(_) => Err(error),
        },
    }
}

/// The text under the switches.
fn status_text(status: &UpdateStatus, locale: &LocaleCatalog, installing: bool) -> String {
    if !status.supported {
        let key = match status.reason.as_deref() {
            Some("portable") => "update.unsupported.portable",
            Some("managed") => "update.unsupported.managed",
            _ => "update.unsupported.channel",
        };
        return locale.text(key);
    }
    let current = status.current.as_deref().unwrap_or_default();
    let version = status.available.as_deref().unwrap_or_default();
    let mut text = if installing {
        locale.text("update.status.installing")
    } else if status.ready {
        locale.format("update.status.ready", &[("version", version)])
    } else if status.available.is_some() {
        locale.format("update.status.available", &[("version", version)])
    } else if status.last_check == 0 {
        locale.format("update.status.unchecked", &[("current", current)])
    } else {
        locale.format("update.status.current", &[("current", current)])
    };
    if let Some(error) = status.last_error.as_deref().filter(|_| !installing) {
        text.push('\n');
        text.push_str(&locale.format("update.status.error", &[("error", error)]));
    }
    text
}

#[derive(Clone, Copy)]
pub(crate) struct AppUpdateCard {
    status: WindUiSignal<Option<UpdateStatus>>,
    text: WindUiSignal<String>,
    busy: WindUiSignal<bool>,
    automatic: WindUiSignal<bool>,
    prereleases: WindUiSignal<bool>,
    sender: WindUiSignal<Option<WindUiSender<Response>>>,
}

impl AppUpdateCard {
    pub(crate) fn new(app: &mut WindUiApp, locale: LocaleCatalog) -> Self {
        let card = Self {
            status: windui_signal(None),
            text: windui_signal(locale.text("update.status.loading")),
            busy: windui_signal(false),
            automatic: windui_signal(true),
            prereleases: windui_signal(true),
            sender: windui_signal(None),
        };
        let sender = app.channel(move |ctx, response: Response| {
            if response.installed {
                if let Ok(status) = &response.result {
                    let version = status.current.as_deref().unwrap_or_default();
                    card.text
                        .set(locale.format("update.status.installed", &[("version", version)]));
                }
                if reopen_settings() {
                    ctx.force_close();
                }
                return;
            }
            // The switches and buttons stay off while an installation runs.
            card.busy.set(response.installing);
            match response.result {
                Ok(status) => {
                    card.text
                        .set(status_text(&status, &locale, response.installing));
                    card.automatic.set(status.automatic);
                    card.prereleases.set(status.include_prereleases);
                    card.status.set(Some(status));
                }
                Err(error) if error == NOT_INSTALLED => {
                    card.text.set(locale.text("notice.app.update_failed.body"))
                }
                Err(error) => card
                    .text
                    .set(locale.format("update.status.error", &[("error", &error)])),
            }
        });
        card.sender.set(Some(sender));
        card
    }

    pub(crate) fn load(self) {
        self.start(Operation::Status, None);
    }

    fn start(self, operation: Operation, message: Option<String>) {
        let Some(sender) = self.sender.get() else {
            return;
        };
        if let Some(message) = message {
            self.text.set(message);
        }
        self.busy.set(true);
        thread::spawn(move || {
            let installing = matches!(operation, Operation::Install);
            let result = std::panic::catch_unwind(|| execute(&operation))
                .unwrap_or_else(|_| Err("fcitx5-control.exe".to_owned()));
            let installing = installing && result.as_ref().is_ok_and(|s| s.last_error.is_none());
            let target = result
                .as_ref()
                .ok()
                .and_then(|status| status.available.clone())
                .filter(|_| installing);
            let _ = sender.send(Response {
                installing,
                installed: false,
                result,
            });
            let Some(target) = target else {
                return;
            };
            let finished = wait_for_installed(&target);
            let _ = sender.send(Response {
                installing: false,
                installed: finished.is_some(),
                result: finished.ok_or_else(|| NOT_INSTALLED.to_owned()),
            });
        });
    }

    pub(crate) fn element(self, locale: &LocaleCatalog) -> WindUiElement {
        let supported = move || {
            self.status
                .with(|s| s.as_ref().is_some_and(|s| s.supported))
        };
        let idle = move || supported() && !self.busy.get();
        let ready = move || self.status.with(|s| s.as_ref().is_some_and(|s| s.ready));
        let check_text = locale.text("update.status.checking");
        let start_text = locale.text("update.status.starting");
        windui_settings_card(
            WindUiElement::col()
                .width_match()
                .spacing(SPACE_MD)
                .child(windui_settings_section_title(
                    &locale.text("update.section"),
                ))
                .child(WindUiElement::setting_row_desc(
                    locale.text("update.automatic"),
                    locale.text("update.automatic_hint"),
                    WindUiElement::switch(self.automatic)
                        .enabled_when(idle)
                        .on_switch_change(move |_, value| {
                            self.start(Operation::Set("automatic", value), None)
                        }),
                ))
                .child(WindUiElement::setting_row_desc(
                    locale.text("update.prereleases"),
                    locale.text("update.prereleases_hint"),
                    WindUiElement::switch(self.prereleases)
                        .enabled_when(idle)
                        .on_switch_change(move |_, value| {
                            self.start(Operation::Set("prereleases", value), None)
                        }),
                ))
                .child(
                    WindUiElement::row()
                        .width_match()
                        .cross(WindUiAlign::Center)
                        .spacing(SPACE_SM)
                        .child(
                            WindUiElement::label_signal(self.text)
                                .font_size(TEXT_XS)
                                .fg_role(WindUiRole::TextMuted)
                                .weight(1.0),
                        )
                        .child(
                            WindUiElement::button(locale.text("update.check"))
                                .small()
                                .outline()
                                .enabled_when(idle)
                                .on_click(move |_| {
                                    self.start(Operation::Check, Some(check_text.clone()))
                                }),
                        )
                        .child(
                            WindUiElement::button(locale.text("update.install"))
                                .small()
                                .enabled_when(idle)
                                .visible_when(ready)
                                .on_click(move |_| {
                                    self.start(Operation::Install, Some(start_text.clone()))
                                }),
                        ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS: &str = r#"{"format_version":1,"supported":true,"reason":null,"current":"0.1.6","automatic":true,"include_prereleases":true,"last_check":5,"available":"0.1.7","ready":true,"last_error":null}"#;

    #[test]
    fn status_text_follows_control_state() {
        let locale = LocaleCatalog::new("en-US", "en-US");
        let mut status = parse_status(STATUS).unwrap();
        assert!(status_text(&status, &locale, false).contains("0.1.7"));
        assert_eq!(
            status_text(&status, &locale, true),
            locale.text("update.status.installing")
        );
        status.ready = false;
        status.available = None;
        assert!(status_text(&status, &locale, false).contains("0.1.6"));
        status.last_error = Some("network_error: offline".into());
        assert!(status_text(&status, &locale, false).contains("offline"));
        status.supported = false;
        status.reason = Some("portable".into());
        assert_eq!(
            status_text(&status, &locale, false),
            locale.text("update.unsupported.portable")
        );
        assert!(parse_status("{}").is_err());
    }

    #[test]
    fn an_installation_ends_when_the_installed_version_is_the_new_one() {
        let mut status = parse_status(STATUS).unwrap();
        assert!(!installed_version_is(&status, "0.1.7"));
        status.current = Some("0.1.7".into());
        assert!(installed_version_is(&status, "0.1.7"));
        assert!(!installed_version_is(&status, ""));
    }

    #[test]
    fn every_locale_names_the_update_texts() {
        for tag in [
            "zh-CN", "zh-TW", "en-US", "ja-JP", "ko-KR", "vi-VN", "th-TH", "si-LK",
        ] {
            let locale = LocaleCatalog::new(tag, tag);
            for key in [
                "update.section",
                "update.automatic_hint",
                "update.status.ready",
                "update.status.starting",
                "update.status.installed",
                "update.later",
                "update.reminder.title",
                "update.reminder.body",
                "update.unsupported.managed",
            ] {
                assert_ne!(locale.text(key), key, "{tag} {key}");
            }
        }
    }
}
