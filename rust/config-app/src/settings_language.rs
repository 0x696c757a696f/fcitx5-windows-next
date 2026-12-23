#![forbid(unsafe_code)]

//! The display language control.

use super::*;

pub(super) fn windui_settings_language_controls(
    adapter: WindUiSignal<WindUiConfigAdapter>,
    status: WindUiSignal<String>,
    locale: &LocaleCatalog,
) -> WindUiElement {
    const LANGUAGES: [(&str, &str); 9] = [
        ("system", "language.option.system"),
        ("en-US", "language.option.en-US"),
        ("zh-CN", "language.option.zh-CN"),
        ("zh-TW", "zh-TW"),
        ("ja-JP", "ja-JP"),
        ("ko-KR", "ko-KR"),
        ("vi-VN", "vi-VN"),
        ("th-TH", "th-TH"),
        ("si-LK", "si-LK"),
    ];
    const LANGUAGE_NAMES: [&str; 6] = ["繁體中文", "日本語", "한국어", "Tiếng Việt", "ไทย", "සිංහල"];
    let selected_language = adapter.with(|adapter| adapter.preview().ui().language().to_owned());
    let selected_index = LANGUAGES
        .iter()
        .position(|(language, _)| *language == selected_language)
        .unwrap_or(0);
    let selection = windui_signal(selected_index);
    let labels = LANGUAGES
        .iter()
        .enumerate()
        .map(|(index, (_, key))| match index {
            0..=2 => locale.text(key),
            other => LANGUAGE_NAMES[other - 3].to_owned(),
        })
        .collect::<Vec<_>>();
    let restart_message = locale.text("language.restart_required");
    let ids = LANGUAGES.map(|(id, _)| id);
    let control = windui_settings_language_control(
        adapter,
        status,
        (ids, labels, selection),
        locale.text("language.relaunch_failed"),
    );
    WindUiElement::col()
        .width_match()
        .spacing(SPACE_SM)
        .child(WindUiElement::setting_row_desc(
            locale.text("language.selector"),
            &restart_message,
            control.width(230),
        ))
}

/// Opens a new Settings window, which reads the saved language.
pub(super) fn relaunch_settings() -> bool {
    env::current_exe()
        .and_then(|exe| std::process::Command::new(exe).spawn())
        .is_ok()
}

/// The language dropdown. A choice is saved at once; Settings reopens in it,
/// and the engine restarts so Fcitx's own texts (option pages, addon names)
/// follow too.
pub(super) fn windui_settings_language_control<const N: usize>(
    adapter: WindUiSignal<WindUiConfigAdapter>,
    status: WindUiSignal<String>,
    (ids, labels, selection): ([&'static str; N], Vec<String>, WindUiSignal<usize>),
    relaunch_failed: String,
) -> WindUiElement {
    let mut applied = selection.get();
    // Set while the engine restarts for a new language; Settings reopens
    // once it is done, because closing earlier would end the restart with it.
    let restarting: std::rc::Rc<std::cell::RefCell<Option<std::sync::mpsc::Receiver<()>>>> =
        Default::default();
    let pending = restarting.clone();
    on_settings_tick(move |ctx| {
        let done = pending
            .borrow()
            .as_ref()
            .is_some_and(|receiver| receiver.try_recv().is_ok());
        if !done {
            return;
        }
        pending.borrow_mut().take();
        if relaunch_settings() {
            ctx.request_close();
        } else {
            status.set(relaunch_failed.clone());
            ctx.toast_ok(relaunch_failed.clone());
        }
    });
    save_on_change(
        move || selection.version(),
        Duration::ZERO,
        move |ctx| {
            let index = selection.get().min(N - 1);
            if index == applied {
                return;
            }
            let language = ids[index].to_owned();
            match apply_config_edits(adapter, |adapter| {
                adapter.set(ConfigEdit::UiLanguage(language))
            }) {
                Ok(()) => {
                    applied = index;
                    let (done, receiver) = std::sync::mpsc::channel();
                    *restarting.borrow_mut() = Some(receiver);
                    thread::spawn(move || {
                        let _ = run_control(&[OsString::from("--restart-engine")]);
                        let _ = done.send(());
                    });
                }
                Err(error) => {
                    selection.set(applied);
                    ctx.toast_err(error);
                }
            }
        },
    );
    WindUiElement::dropdown(labels, selection)
}
