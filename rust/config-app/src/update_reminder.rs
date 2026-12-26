#![forbid(unsafe_code)]

//! The notification that a downloaded update is ready. `fcitx5-control`
//! starts Settings with `--update-reminder` for it, without the window: a
//! notification needs a taskbar icon to hang on, which stays for a few minutes
//! so the update can still be picked after the notification is gone.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use windui::prelude::{App as WindUiApp, Sender as WindUiSender, Tray, TrayMenuItem};

use super::app_update_card::wait_for_installed;
use super::settings_locale::LocaleCatalog;
use super::{control_executable, fcitx5_logo, windui_candidate_config_manager, windui_config_path};

const ICON_STAYS: Duration = Duration::from_secs(10 * 60);
const FAILURE_STAYS: Duration = Duration::from_secs(8);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

enum Moment {
    Show,
    GiveUp,
    /// The installation the user started did not produce the new version.
    Failed,
    Leave,
}

/// What the taskbar icon's callbacks share with the thread that follows an
/// installation.
#[derive(Clone)]
struct Installation {
    version: Arc<str>,
    started: Arc<AtomicBool>,
    sender: Arc<OnceLock<WindUiSender<Moment>>>,
}

impl Installation {
    /// Starts the update once and stays until it is installed, so a failure
    /// is said instead of leaving the user to wonder. Setup asks for
    /// administrator rights by itself, and tells of its success itself.
    fn start(&self) {
        use std::os::windows::process::CommandExt;
        if self.started.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Ok(control) = control_executable() {
            let _ = std::process::Command::new(control)
                .arg("--app-update-install")
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
        }
        let this = self.clone();
        thread::spawn(move || {
            let installed = wait_for_installed(&this.version).is_some();
            if let Some(sender) = this.sender.get() {
                let _ = sender.send(if installed {
                    Moment::Leave
                } else {
                    Moment::Failed
                });
            }
        });
    }
}

pub(crate) fn run_update_reminder(version: &str) -> Result<String, String> {
    let (config, _) = windui_candidate_config_manager(windui_config_path()?)?;
    let language = config.with(|adapter| adapter.preview().ui().language().to_owned());
    let locale = LocaleCatalog::new(&language, fcitx5_control_core::current_settings_ui_locale());
    let title = locale.format("update.reminder.title", &[("version", version)]);
    let body = locale.text("update.reminder.body");
    let failed_title = locale.text("notice.app.update_failed.title");
    let failed_body = locale.text("notice.app.update_failed.body");
    let installation = Installation {
        version: version.into(),
        started: Arc::new(AtomicBool::new(false)),
        sender: Arc::new(OnceLock::new()),
    };
    let (on_icon, on_notice, on_menu) = (
        installation.clone(),
        installation.clone(),
        installation.clone(),
    );
    let mut tray = Tray::new()
        .tooltip(title.clone())
        .on_left_click(move |_| on_icon.start())
        .on_notification_click(move |_, _| on_notice.start())
        .menu(vec![
            TrayMenuItem::item(locale.text("update.install"), move |_| on_menu.start()),
            TrayMenuItem::item(locale.text("update.later"), |ctx| ctx.quit()),
        ]);
    if let Some(icon) = fcitx5_logo() {
        tray = tray.icon_rgba(icon.width(), icon.height(), icon.rgba());
    }
    let mut app = WindUiApp::new(super::PRODUCT_NAME, 1, 1).tray(tray);
    let handle = app.tray_handle();
    let started = installation.started.clone();
    let leave_later = installation.sender.clone();
    let sender = app.channel(move |_ctx, moment: Moment| match moment {
        Moment::Show => handle.notify(title.clone(), body.clone()),
        // The icon stays while an installation it started is running.
        Moment::GiveUp if started.load(Ordering::Acquire) => {}
        Moment::GiveUp | Moment::Leave => handle.quit(),
        Moment::Failed => {
            handle.notify(failed_title.clone(), failed_body.clone());
            if let Some(sender) = leave_later.get().cloned() {
                thread::spawn(move || {
                    thread::sleep(FAILURE_STAYS);
                    let _ = sender.send(Moment::Leave);
                });
            }
        }
    });
    let _ = installation.sender.set(sender.clone());
    thread::spawn(move || {
        let _ = sender.send(Moment::Show);
        thread::sleep(ICON_STAYS);
        let _ = sender.send(Moment::GiveUp);
    });
    app.run_resident();
    Ok("update-reminder result=PASS".to_owned())
}
