#![forbid(unsafe_code)]

//! What the engine tells the user while no key can be answered: Rime deploying
//! or syncing, and how it ended. The engine starts Settings with `--notice`
//! for it, without the window; the taskbar icon the notification hangs on
//! leaves with it.

use std::thread;
use std::time::Duration;

use windui::prelude::{App as WindUiApp, Tray};

use super::settings_locale::LocaleCatalog;
use super::{fcitx5_logo, windui_candidate_config_manager, windui_config_path};

const NOTICE_STAYS: Duration = Duration::from_secs(8);

enum Moment {
    Show,
    Leave,
}

/// The locale key of a notice the engine may send.
pub(crate) fn notice_key(id: &str) -> Option<&'static str> {
    Some(match id {
        "fcitx-rime-deploy-start" => "notice.rime.deploy.start",
        "fcitx-rime-deploy-success" => "notice.rime.deploy.success",
        "fcitx-rime-deploy-failure" => "notice.rime.deploy.failure",
        "fcitx-rime-sync-start" => "notice.rime.sync.start",
        "fcitx-rime-sync-success" => "notice.rime.sync.success",
        "fcitx-rime-sync-failure" => "notice.rime.sync.failure",
        _ => return None,
    })
}

pub(crate) fn run_task_notice(id: &str) -> Result<String, String> {
    let key = notice_key(id).ok_or_else(|| format!("unknown notice: {id}"))?;
    let (config, _) = windui_candidate_config_manager(windui_config_path()?)?;
    let language = config.with(|adapter| adapter.preview().ui().language().to_owned());
    let locale = LocaleCatalog::new(&language, fcitx5_control_core::current_settings_ui_locale());
    let title = locale.text(&format!("{key}.title"));
    let body = locale.text(&format!("{key}.body"));
    let mut tray = Tray::new()
        .tooltip(title.clone())
        .on_left_click(|ctx| ctx.quit())
        .on_notification_click(|ctx, _| ctx.quit());
    if let Some(icon) = fcitx5_logo() {
        tray = tray.icon_rgba(icon.width(), icon.height(), icon.rgba());
    }
    let mut app = WindUiApp::new(super::PRODUCT_NAME, 1, 1).tray(tray);
    let handle = app.tray_handle();
    let sender = app.channel(move |_ctx, moment: Moment| match moment {
        Moment::Show => handle.notify(title.clone(), body.clone()),
        Moment::Leave => handle.quit(),
    });
    thread::spawn(move || {
        let _ = sender.send(Moment::Show);
        thread::sleep(NOTICE_STAYS);
        let _ = sender.send(Moment::Leave);
    });
    app.run_resident();
    Ok("task-notice result=PASS".to_owned())
}
