#![forbid(unsafe_code)]

//! The notification that a downloaded update is ready. `fcitx5-control`
//! starts Settings with `--update-reminder` for it, without the window: a
//! notification needs a taskbar icon to hang on, which stays for a few minutes
//! so the update can still be picked after the notification is gone.

use std::thread;
use std::time::Duration;

use windui::prelude::{App as WindUiApp, Tray, TrayMenuItem};

use super::settings_locale::LocaleCatalog;
use super::{control_executable, fcitx5_logo, windui_candidate_config_manager, windui_config_path};

const ICON_STAYS: Duration = Duration::from_secs(10 * 60);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

enum Moment {
    Show,
    GiveUp,
}

/// Starts the update. Setup asks for administrator rights by itself, and a
/// failure is kept for the update card in Settings.
fn install() {
    use std::os::windows::process::CommandExt;
    if let Ok(control) = control_executable() {
        let _ = std::process::Command::new(control)
            .arg("--app-update-install")
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}

pub(crate) fn run_update_reminder(version: &str) -> Result<String, String> {
    let (config, _) = windui_candidate_config_manager(windui_config_path()?)?;
    let language = config.with(|adapter| adapter.preview().ui().language().to_owned());
    let locale = LocaleCatalog::new(&language, fcitx5_control_core::current_settings_ui_locale());
    let title = locale.format("update.reminder.title", &[("version", version)]);
    let body = locale.text("update.reminder.body");
    let mut tray = Tray::new()
        .tooltip(title.clone())
        .on_left_click(|ctx| {
            install();
            ctx.quit();
        })
        .on_notification_click(|ctx, _| {
            install();
            ctx.quit();
        })
        .menu(vec![
            TrayMenuItem::item(locale.text("update.install"), |ctx| {
                install();
                ctx.quit();
            }),
            TrayMenuItem::item(locale.text("update.later"), |ctx| ctx.quit()),
        ]);
    if let Some(icon) = fcitx5_logo() {
        tray = tray.icon_rgba(icon.width(), icon.height(), icon.rgba());
    }
    let mut app = WindUiApp::new(super::PRODUCT_NAME, 1, 1).tray(tray);
    let handle = app.tray_handle();
    let sender = app.channel(move |_ctx, moment: Moment| match moment {
        Moment::Show => handle.notify(title.clone(), body.clone()),
        Moment::GiveUp => handle.quit(),
    });
    thread::spawn(move || {
        let _ = sender.send(Moment::Show);
        thread::sleep(ICON_STAYS);
        let _ = sender.send(Moment::GiveUp);
    });
    app.run_resident();
    Ok("update-reminder result=PASS".to_owned())
}
