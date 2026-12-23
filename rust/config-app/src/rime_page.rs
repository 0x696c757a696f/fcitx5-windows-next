#![forbid(unsafe_code)]

//! The Rime page: which schemes the scheme switcher (Ctrl+`) offers, importing
//! scheme files, and downloading scheme repositories the way Rime's own
//! installer (plum, "东风破") does. Every change is written at once and Rime
//! redeploys right after.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use windui::core::EventCtx;
use windui::prelude::{
    signal as windui_signal, Align as WindUiAlign, App as WindUiApp, Element as WindUiElement,
    Intent as WindUiIntent, PickDialog, Role as WindUiRole, Sender as WindUiSender,
    Signal as WindUiSignal, Truncate as WindUiTruncate,
};

use super::design::{SPACE_LG, SPACE_SM, SPACE_XL, SPACE_XS, TEXT_SM, TEXT_XS};
use super::fcitx_config::{addon_uri, engine_get, engine_set, Tree};
use super::fcitx_config_page::FcitxConfigPages;
use super::rime_schemes::{
    archive_root, enabled_grammar, enabled_schemes, import_path, installed_schemes,
    latest_release_url, reapply_grammar, release_asset_url, repository_archive_url,
    save_enabled_schemes, scheme_file_target, scheme_ids_in, set_grammar, set_sync_dir, sync_dir,
    RecipeFile, Scheme, GRAMMAR_MODELS, MAXIMUM_ARCHIVE_TOTAL_BYTES, MAXIMUM_FILE_BYTES, RECIPES,
};
use super::settings_locale::LocaleCatalog;
use super::{
    save_on_change, windui_settings_card, windui_settings_page_title, windui_settings_section_title,
};

/// The Fcitx addon that runs Rime.
pub(crate) const RIME_ADDON: &str = "rime";
const RIME_PATHS_URI: &str = "fcitx://config/windows/rime";
const RIME_DEPLOY_URI: &str = "fcitx://config/windows/rime/deploy";
/// Redeploys and starts with the default scheme, not the one picked last.
const RIME_DEFAULT_URI: &str = "fcitx://config/windows/rime/default";
const RIME_SYNC_URI: &str = "fcitx://config/windows/rime/sync";
/// A repository download can be large (rime-ice is tens of megabytes).
const DOWNLOAD_TIMEOUT_MS: u32 = 30 * 60 * 1000;
const DOWNLOAD_OUTPUT_BYTES: usize = 64 * 1024;
/// Quiet time after the last switch before the list is written.
/// How many download recipes show before the "more" row.
const FEATURED_RECIPES: usize = 5;
const SAVE_DELAY: Duration = Duration::from_millis(400);

/// Rime's folders, from the engine.
#[derive(Clone, Debug, PartialEq)]
struct RimePaths {
    user: PathBuf,
    shared: PathBuf,
}

/// One scheme row: the scheme and its switch.
#[derive(Clone, Debug, PartialEq)]
struct SchemeRow {
    scheme: Scheme,
    enabled: WindUiSignal<bool>,
    /// Position in the switcher, from 0 for the default scheme.
    position: Option<usize>,
}

/// Work results sent back to the UI thread.
enum RimeMessage {
    Paths(Result<RimePaths, String>),
    /// An import or download finished: the locale-formatted outcome.
    Installed(Result<String, String>),
    /// A change that needs a redeploy only when `.1` says so (a model
    /// downloaded but not in use does not).
    Changed(Result<String, String>, bool),
    Deployed(Result<(), String>),
    Synced(Result<(), String>),
}

#[derive(Clone, Copy)]
pub(crate) struct RimePage {
    install_root: WindUiSignal<PathBuf>,
    paths: WindUiSignal<Option<RimePaths>>,
    rows: WindUiSignal<Vec<SchemeRow>>,
    /// The switch signal of every scheme seen, reused across rescans.
    switches: WindUiSignal<BTreeMap<String, WindUiSignal<bool>>>,
    /// The switcher order as last written.
    order: WindUiSignal<Vec<String>>,
    status: WindUiSignal<String>,
    busy: WindUiSignal<bool>,
    repository: WindUiSignal<String>,
    /// Which recipe data files (such as a grammar model) are in the user folder.
    present_files: WindUiSignal<BTreeSet<&'static str>>,
    /// The grammar model turned on, by file name.
    grammar_in_use: WindUiSignal<Option<&'static str>>,
    /// The folder Rime syncs user data to, for display.
    sync_folder: WindUiSignal<String>,
    sender: WindUiSignal<Option<WindUiSender<RimeMessage>>>,
}

impl RimePage {
    pub(crate) fn new(app: &mut WindUiApp, install_root: PathBuf, locale: LocaleCatalog) -> Self {
        let page = Self {
            install_root: windui_signal(install_root),
            paths: windui_signal(None),
            rows: windui_signal(Vec::new()),
            switches: windui_signal(BTreeMap::new()),
            order: windui_signal(Vec::new()),
            status: windui_signal(locale.text("rime.status.loading")),
            busy: windui_signal(false),
            repository: windui_signal(String::new()),
            present_files: windui_signal(BTreeSet::new()),
            grammar_in_use: windui_signal(None),
            sync_folder: windui_signal(String::new()),
            sender: windui_signal(None),
        };
        let receive_locale = locale.clone();
        let sender = app.channel(move |ctx, message| page.receive(ctx, message, &receive_locale));
        page.sender.set(Some(sender));
        let save_locale = locale;
        save_on_change(
            move || {
                page.switches.with(|switches| {
                    switches
                        .values()
                        .map(|signal| signal.version())
                        .fold(0_u64, u64::wrapping_add)
                })
            },
            SAVE_DELAY,
            move |ctx| page.save_switches(ctx, &save_locale),
        );
        page
    }

    fn spawn(self, work: impl FnOnce(&Path) -> RimeMessage + Send + 'static) {
        let Some(sender) = self.sender.get() else {
            return;
        };
        let root = self.install_root.get();
        thread::spawn(move || {
            let _ = sender.send(work(&root));
        });
    }

    /// Asks the engine where Rime keeps its data, then lists the schemes.
    pub(crate) fn load(self) {
        self.spawn(|root| {
            RimeMessage::Paths(engine_get(root, RIME_PATHS_URI).and_then(|json| {
                let value: serde_json::Value =
                    serde_json::from_str(&json).map_err(|_| "rime.error.engine".to_owned())?;
                let path = |key: &str| PathBuf::from(value[key].as_str().unwrap_or_default());
                Ok(RimePaths {
                    user: path("user_dir"),
                    shared: path("shared_dir"),
                })
            }))
        });
    }

    fn receive(self, ctx: &mut EventCtx, message: RimeMessage, locale: &LocaleCatalog) {
        match message {
            RimeMessage::Paths(Ok(paths)) => {
                self.paths.set(Some(paths));
                self.rescan();
                self.status.set(
                    if self.paths.with(|paths| {
                        paths
                            .as_ref()
                            .is_some_and(|paths| paths.shared.as_os_str().is_empty())
                    }) {
                        locale.text("rime.status.no_shared")
                    } else {
                        String::new()
                    },
                );
            }
            RimeMessage::Paths(Err(error)) => {
                self.status.set(locale.format(
                    "rime.status.engine_failed",
                    &[("error", &locale.text(&error))],
                ));
            }
            RimeMessage::Installed(result) => {
                self.receive(ctx, RimeMessage::Changed(result, true), locale);
            }
            RimeMessage::Changed(result, redeploy) => {
                self.busy.set(false);
                self.rescan();
                match result {
                    Ok(message) => {
                        self.status.set(message.clone());
                        ctx.toast_ok(message);
                        if redeploy {
                            self.status.set(locale.text("rime.status.deploying"));
                            self.deploy();
                        }
                    }
                    Err(message) => {
                        self.status.set(message.clone());
                        ctx.toast_err(message);
                    }
                }
            }
            RimeMessage::Synced(Ok(())) => {
                let message = locale.text("rime.status.syncing");
                self.status.set(message.clone());
                ctx.toast_ok(message);
            }
            RimeMessage::Synced(Err(error)) => {
                let message = locale.format("rime.error.sync", &[("error", &locale.text(&error))]);
                self.status.set(message.clone());
                ctx.toast_err(message);
            }
            RimeMessage::Deployed(Ok(())) => self.status.set(locale.text("rime.status.deployed")),
            RimeMessage::Deployed(Err(error)) => {
                let message = locale.format(
                    "rime.status.deploy_failed",
                    &[("error", &locale.text(&error))],
                );
                self.status.set(message.clone());
                ctx.toast_err(message);
            }
        }
    }

    /// Reads the installed schemes and the switcher list from disk again.
    fn rescan(self) {
        let Some(paths) = self.paths.get() else {
            return;
        };
        let schemes = installed_schemes(&paths.user, &paths.shared);
        let order: Vec<String> = enabled_schemes(&paths.user, &paths.shared)
            .into_iter()
            .filter(|id| schemes.iter().any(|scheme| scheme.id == *id))
            .collect();
        let mut switches = self.switches.get();
        let mut rows: Vec<SchemeRow> = schemes
            .into_iter()
            .map(|scheme| {
                let position = order.iter().position(|id| *id == scheme.id);
                let enabled = *switches
                    .entry(scheme.id.clone())
                    .or_insert_with(|| windui_signal(false));
                // Showing what is on disk is not an edit.
                if enabled.get() != position.is_some() {
                    enabled.set(position.is_some());
                }
                SchemeRow {
                    scheme,
                    enabled,
                    position,
                }
            })
            .collect();
        rows.sort_by(|left, right| {
            (left.position.is_none(), left.position, &left.scheme.name).cmp(&(
                right.position.is_none(),
                right.position,
                &right.scheme.name,
            ))
        });
        self.order.set(order);
        self.switches.set(switches);
        self.rows.set(rows);
        self.present_files.set(
            GRAMMAR_MODELS
                .into_iter()
                .filter(|file| paths.user.join(file.file_name).is_file())
                .map(|file| file.file_name)
                .collect(),
        );
        self.grammar_in_use
            .set(enabled_grammar(&paths.user).map(|model| model.file_name));
        self.sync_folder.set(
            sync_dir(&paths.user)
                .unwrap_or_else(|| paths.user.join("sync"))
                .display()
                .to_string(),
        );
    }

    /// The switcher list the switches ask for: the written order, then the
    /// newly switched-on schemes.
    fn switched_order(self) -> Vec<String> {
        let rows = self.rows.get();
        let is_on = |id: &str| {
            rows.iter()
                .any(|row| row.scheme.id == id && row.enabled.get())
        };
        let mut order: Vec<String> = self
            .order
            .get()
            .into_iter()
            .filter(|id| is_on(id))
            .collect();
        for row in &rows {
            if row.enabled.get() && !order.contains(&row.scheme.id) {
                order.push(row.scheme.id.clone());
            }
        }
        order
    }

    fn save_switches(self, ctx: &mut EventCtx, locale: &LocaleCatalog) {
        let next = self.switched_order();
        if next == self.order.get() {
            return;
        }
        if next.is_empty() {
            ctx.toast_err(locale.text("rime.error.keep_one"));
            self.rescan();
            return;
        }
        self.write_order(ctx, next, RIME_DEPLOY_URI, locale);
    }

    /// Saves the switcher list and applies it through `deploy_uri`.
    fn write_order(
        self,
        ctx: &mut EventCtx,
        order: Vec<String>,
        deploy_uri: &'static str,
        locale: &LocaleCatalog,
    ) {
        let Some(paths) = self.paths.get() else {
            return;
        };
        match save_enabled_schemes(&paths.user, &order) {
            Ok(()) => {
                self.order.set(order);
                self.rescan();
                self.deploy_with(deploy_uri);
            }
            Err(error) => {
                ctx.toast_err(locale.format("rime.error.save", &[("error", &error.to_string())]));
                self.rescan();
            }
        }
    }

    /// Makes `id` the scheme Rime starts with.
    fn make_default(self, ctx: &mut EventCtx, id: &str, locale: &LocaleCatalog) {
        let mut order = self.order.get();
        let Some(index) = order.iter().position(|item| item == id) else {
            return;
        };
        let item = order.remove(index);
        order.insert(0, item);
        self.write_order(ctx, order, RIME_DEFAULT_URI, locale);
    }

    fn deploy(self) {
        self.deploy_with(RIME_DEPLOY_URI);
    }

    fn deploy_with(self, uri: &'static str) {
        self.spawn(move |root| RimeMessage::Deployed(engine_set(root, uri, &Tree::default())));
    }

    /// Merges the user dictionaries with the sync folder and backs up the
    /// user's settings there; Rime does the work in the background.
    fn sync(self) {
        self.spawn(|root| RimeMessage::Synced(engine_set(root, RIME_SYNC_URI, &Tree::default())));
    }

    /// Points the sync folder at `dir`, or back at Rime's default.
    fn set_sync_folder(self, dir: Option<PathBuf>, locale: &LocaleCatalog) {
        let Some(paths) = self.paths.get() else {
            return;
        };
        let locale = locale.clone();
        self.spawn(move |_| {
            RimeMessage::Changed(
                set_sync_dir(&paths.user, dir.as_deref())
                    .map(|()| locale.text("rime.status.sync_folder"))
                    .map_err(|error| {
                        locale.format("rime.error.sync", &[("error", &error.to_string())])
                    }),
                false,
            )
        });
    }

    fn pick_sync_folder(self, ctx: &mut EventCtx, locale: &LocaleCatalog) {
        let title = locale.text("rime.sync.pick");
        let locale = locale.clone();
        ctx.request_pick_folder(PickDialog::new().title(title), move |picked| {
            if let Some(folder) = picked {
                self.set_sync_folder(Some(folder), &locale);
            }
        });
    }

    fn import(self, sources: Vec<PathBuf>, locale: &LocaleCatalog) {
        let Some(paths) = self.paths.get() else {
            return;
        };
        self.busy.set(true);
        self.status.set(locale.text("rime.status.importing"));
        let locale = locale.clone();
        self.spawn(move |_| {
            let before = scheme_ids_in(&paths.user);
            let mut copied = 0;
            for source in &sources {
                let is_zip = source
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"));
                let result = if is_zip {
                    extract_scheme_archive(&paths.user, source, None)
                } else {
                    import_path(&paths.user, source).map_err(|error| error.to_string())
                };
                match result {
                    Ok(count) => copied += count,
                    Err(error) => {
                        return RimeMessage::Installed(Err(
                            locale.format("rime.error.import", &[("error", &error)])
                        ))
                    }
                }
            }
            RimeMessage::Installed(Ok(installed_message(
                &locale,
                copied,
                scheme_ids_in(&paths.user)
                    .len()
                    .saturating_sub(before.len()),
            )))
        });
    }

    fn download(
        self,
        repository: &str,
        folder: Option<&'static str>,
        release_asset: Option<&'static str>,
        locale: &LocaleCatalog,
    ) {
        let Some(paths) = self.paths.get() else {
            return;
        };
        let url = match release_asset {
            // Found once the release list is downloaded.
            Some(_) => String::new(),
            None => match repository_archive_url(repository) {
                Some(url) => url,
                None => {
                    self.status.set(locale.text("rime.error.repository"));
                    return;
                }
            },
        };
        let repository_name = repository.trim().to_owned();
        self.busy.set(true);
        self.status.set(locale.format(
            "rime.status.downloading",
            &[("repository", repository.trim())],
        ));
        let locale = locale.clone();
        self.spawn(move |_| {
            let before = scheme_ids_in(&paths.user);
            RimeMessage::Installed(
                release_url(&repository_name, release_asset)
                    .map(|found| found.unwrap_or(url))
                    .and_then(|url| download_from_github(&url, "zip"))
                    .and_then(|archive| {
                        let result = extract_scheme_archive(&paths.user, &archive.0, folder);
                        drop(archive);
                        // A newly installed 白霜, 雾凇 or 万象 uses the model in use.
                        reapply_grammar(&paths.user, &paths.shared);
                        result
                    })
                    .map(|copied| {
                        installed_message(
                            &locale,
                            copied,
                            scheme_ids_in(&paths.user)
                                .len()
                                .saturating_sub(before.len()),
                        )
                    })
                    .map_err(|error| locale.format("rime.error.download", &[("error", &error)])),
            )
        });
    }

    /// Downloads a recipe's data file into the user folder, replacing an
    /// older copy only once the new one is complete.
    fn download_file(self, file: RecipeFile, locale: &LocaleCatalog) {
        let Some(paths) = self.paths.get() else {
            return;
        };
        self.busy.set(true);
        self.status.set(locale.format(
            "rime.status.downloading",
            &[("repository", &locale.text(file.name_key))],
        ));
        let locale = locale.clone();
        self.spawn(move |_| {
            // Replacing the model in use needs a redeploy; a new model waits
            // until the user turns it on.
            let in_use =
                enabled_grammar(&paths.user).is_some_and(|model| model.file_name == file.file_name);
            RimeMessage::Changed(
                download_from_github(file.url, if file.gzip { "gz" } else { "part" })
                    .and_then(|download| {
                        install_file(&download.0, &paths.user, file.file_name, file.gzip)
                    })
                    .map(|()| {
                        locale.format(
                            "rime.status.file_installed",
                            &[("name", &locale.text(file.name_key))],
                        )
                    })
                    .map_err(|error| locale.format("rime.error.download", &[("error", &error)])),
                in_use,
            )
        });
    }

    /// Turns a grammar model on (or all of them off) for 白霜, 雾凇 and 万象,
    /// then redeploys so Rime loads it.
    fn use_grammar(self, model: Option<RecipeFile>, locale: &LocaleCatalog) {
        let Some(paths) = self.paths.get() else {
            return;
        };
        self.busy.set(true);
        let locale = locale.clone();
        self.spawn(move |_| {
            let result = set_grammar(&paths.user, &paths.shared, model.as_ref())
                .map(|_| match model {
                    Some(model) => locale.format(
                        "rime.status.grammar_on",
                        &[("name", &locale.text(model.name_key))],
                    ),
                    None => locale.text("rime.status.grammar_off"),
                })
                .map_err(|error| {
                    locale.format("rime.error.grammar", &[("error", &error.to_string())])
                });
            RimeMessage::Changed(result, true)
        });
    }

    /// Deletes a downloaded model that is not in use.
    fn delete_file(self, file: RecipeFile, locale: &LocaleCatalog) {
        let Some(paths) = self.paths.get() else {
            return;
        };
        self.busy.set(true);
        let locale = locale.clone();
        self.spawn(move |_| {
            let result = std::fs::remove_file(paths.user.join(file.file_name))
                .map(|()| {
                    locale.format(
                        "rime.status.file_deleted",
                        &[("name", &locale.text(file.name_key))],
                    )
                })
                .map_err(|error| {
                    locale.format("rime.error.grammar", &[("error", &error.to_string())])
                });
            RimeMessage::Changed(result, false)
        });
    }

    fn pick(self, ctx: &mut EventCtx, folder: bool, locale: &LocaleCatalog) {
        let title = locale.text("rime.import.title");
        let filter = locale.text("rime.import.filter");
        let locale = locale.clone();
        if folder {
            ctx.request_pick_folder(PickDialog::new().title(title), move |picked| {
                if let Some(folder) = picked {
                    self.import(vec![folder], &locale);
                }
            });
        } else {
            ctx.request_pick_files(
                PickDialog::new()
                    .title(title)
                    .filter(filter, &["yaml", "txt", "zip", "lua", "gram"]),
                move |picked| {
                    if let Some(files) = picked.filter(|files| !files.is_empty()) {
                        self.import(files, &locale);
                    }
                },
            );
        }
    }

    fn open_user_folder(self) {
        if let Some(paths) = self.paths.get() {
            let _ = std::fs::create_dir_all(&paths.user);
            let _ = std::process::Command::new("explorer.exe")
                .arg(&paths.user)
                .spawn();
        }
    }

    /// `fcitx_pages` opens Fcitx's own Rime options from this page, so all of
    /// Rime's settings start here.
    pub(crate) fn page(
        self,
        fcitx_pages: FcitxConfigPages,
        locale: &LocaleCatalog,
    ) -> WindUiElement {
        let options_title = locale.text("nav.rime");
        let ready = move || self.paths.with(Option::is_some);
        let idle = move || ready() && !self.busy.get();
        let folder_text = self.paths.map(|paths| {
            paths
                .as_ref()
                .map(|paths| paths.user.display().to_string())
                .unwrap_or_default()
        });
        let deploy_locale = locale.clone();
        let sync_locale = locale.clone();
        let choose_locale = locale.clone();
        let reset_locale = locale.clone();

        let status = WindUiElement::row()
            .width_match()
            .cross(WindUiAlign::Center)
            .spacing(SPACE_SM)
            .child(
                WindUiElement::label_signal(self.status)
                    .font_size(TEXT_XS)
                    .fg_role(WindUiRole::TextMuted)
                    .weight(1.0),
            )
            .child(
                WindUiElement::button(locale.text("settings.fcitx.retry"))
                    .small()
                    .outline()
                    .neutral()
                    .visible_when(move || !ready())
                    .on_click(move |_| self.load()),
            );

        let folder_card = windui_settings_card(
            WindUiElement::col()
                .width_match()
                .spacing(SPACE_SM)
                .child(windui_settings_section_title(
                    &locale.text("rime.folder.section"),
                ))
                .child(
                    WindUiElement::label_signal(folder_text)
                        .font_size(TEXT_XS)
                        .fg_role(WindUiRole::TextMuted)
                        .max_lines(2)
                        .truncate(WindUiTruncate::Middle),
                )
                .child(
                    WindUiElement::row()
                        .spacing(SPACE_SM)
                        .child(
                            WindUiElement::button(locale.text("rime.folder.open"))
                                .small()
                                .outline()
                                .enabled_when(ready)
                                .on_click(move |_| self.open_user_folder()),
                        )
                        .child(
                            WindUiElement::button(locale.text("rime.deploy"))
                                .small()
                                .outline()
                                .enabled_when(idle)
                                .on_click(move |_| {
                                    self.status.set(deploy_locale.text("rime.status.deploying"));
                                    self.deploy();
                                }),
                        )
                        .child(
                            WindUiElement::button(locale.text("rime.options"))
                                .small()
                                .outline()
                                .neutral()
                                .visible_when(move || fcitx_pages.addon_configurable(RIME_ADDON))
                                .on_click(move |_| {
                                    fcitx_pages.open(addon_uri(RIME_ADDON), options_title.clone())
                                }),
                        ),
                )
                .child(windui_settings_section_title(
                    &locale.text("rime.sync.section"),
                ))
                .child(
                    WindUiElement::label(locale.text("rime.sync.hint"))
                        .font_size(TEXT_XS)
                        .fg_role(WindUiRole::TextMuted),
                )
                .child(
                    WindUiElement::label_signal(self.sync_folder)
                        .font_size(TEXT_XS)
                        .fg_role(WindUiRole::TextMuted)
                        .max_lines(2)
                        .truncate(WindUiTruncate::Middle),
                )
                .child(
                    WindUiElement::row()
                        .spacing(SPACE_SM)
                        .child(
                            WindUiElement::button(locale.text("rime.sync.now"))
                                .small()
                                .outline()
                                .enabled_when(idle)
                                .on_click(move |_| {
                                    self.status.set(sync_locale.text("rime.status.syncing"));
                                    self.sync();
                                }),
                        )
                        .child(
                            WindUiElement::button(locale.text("rime.sync.choose"))
                                .small()
                                .outline()
                                .enabled_when(idle)
                                .on_click(move |ctx| self.pick_sync_folder(ctx, &choose_locale)),
                        )
                        .child(
                            WindUiElement::button(locale.text("rime.sync.reset"))
                                .small()
                                .outline()
                                .neutral()
                                .enabled_when(idle)
                                .on_click(move |_| self.set_sync_folder(None, &reset_locale)),
                        ),
                ),
        );

        // Schemes that are on stay in view; the rest, usually a few dozen
        // that come with a scheme pack, fold away under one row.
        let row_locale = locale.clone();
        let schemes = WindUiElement::list_signal(
            self.rows.map(|rows| {
                rows.iter()
                    .filter(|row| row.position.is_some())
                    .cloned()
                    .collect::<Vec<_>>()
            }),
            |row| row.scheme.id.clone(),
            move |row| self.scheme_row(row, &row_locale),
        )
        .width_match();
        let row_locale = locale.clone();
        let has_more = move || {
            self.rows
                .with(|rows| rows.iter().any(|row| row.position.is_none()))
        };
        let more_schemes = WindUiElement::collapsible(
            locale.text("rime.schemes.more"),
            windui_signal(false),
            WindUiElement::list_signal(
                self.rows.map(|rows| {
                    rows.iter()
                        .filter(|row| row.position.is_none())
                        .cloned()
                        .collect::<Vec<_>>()
                }),
                |row| row.scheme.id.clone(),
                move |row| self.scheme_row(row, &row_locale),
            )
            .width_match(),
        )
        .visible_when(has_more);
        let empty_text = locale.text("rime.schemes.empty");
        let schemes_card = windui_settings_card(
            WindUiElement::col()
                .width_match()
                .spacing(SPACE_SM)
                .child(windui_settings_section_title(
                    &locale.text("rime.schemes.section"),
                ))
                .child(
                    WindUiElement::label(locale.text("rime.schemes.hint"))
                        .font_size(TEXT_XS)
                        .fg_role(WindUiRole::TextMuted)
                        .width_match(),
                )
                .child(
                    WindUiElement::label(empty_text)
                        .font_size(TEXT_XS)
                        .fg_role(WindUiRole::TextMuted)
                        .visible_when(move || ready() && self.rows.with(Vec::is_empty)),
                )
                .child(schemes)
                .child(more_schemes),
        );

        let files_locale = locale.clone();
        let folder_locale = locale.clone();
        let import_section = WindUiElement::col()
            .width_match()
            .spacing(SPACE_SM)
            .child(windui_settings_section_title(
                &locale.text("rime.import.section"),
            ))
            .child(
                WindUiElement::label(locale.text("rime.import.hint"))
                    .font_size(TEXT_XS)
                    .fg_role(WindUiRole::TextMuted)
                    .width_match(),
            )
            .child(
                WindUiElement::row()
                    .spacing(SPACE_SM)
                    .child(
                        WindUiElement::button(locale.text("rime.import.files"))
                            .small()
                            .enabled_when(idle)
                            .on_click(move |ctx| self.pick(ctx, false, &files_locale)),
                    )
                    .child(
                        WindUiElement::button(locale.text("rime.import.folder"))
                            .small()
                            .outline()
                            .enabled_when(idle)
                            .on_click(move |ctx| self.pick(ctx, true, &folder_locale)),
                    ),
            );

        let mut models = WindUiElement::col()
            .width_match()
            .spacing(SPACE_SM)
            .child(windui_settings_section_title(
                &locale.text("rime.grammar.section"),
            ))
            .child(
                WindUiElement::label(locale.text("rime.grammar.hint"))
                    .font_size(TEXT_XS)
                    .fg_role(WindUiRole::TextMuted)
                    .width_match(),
            );
        for model in GRAMMAR_MODELS {
            models = models.child(self.recipe_file_row(model, locale));
        }
        let grammar_card = windui_settings_card(models);

        // The best-known schemes stay in view; the long tail opens on demand.
        let mut recipes = WindUiElement::col().width_match().spacing(SPACE_XS);
        let mut more_recipes = WindUiElement::col().width_match().spacing(SPACE_XS);
        for (index, recipe) in RECIPES.into_iter().enumerate() {
            let recipe_locale = locale.clone();
            let row = WindUiElement::row()
                .width_match()
                .cross(WindUiAlign::Center)
                .spacing(SPACE_SM)
                .padding_xy(SPACE_SM, SPACE_XS)
                .child(
                    WindUiElement::col()
                        .weight(1.0)
                        .spacing(2)
                        .child(
                            WindUiElement::label(locale.text(recipe.name_key))
                                .font_size(TEXT_SM)
                                .max_lines(1),
                        )
                        .child(
                            WindUiElement::label(format!(
                                "{} · {}",
                                locale.text(recipe.summary_key),
                                recipe.repository
                            ))
                            .font_size(TEXT_XS)
                            .fg_role(WindUiRole::TextMuted)
                            .max_lines(1)
                            .truncate(WindUiTruncate::End),
                        ),
                )
                .child(
                    WindUiElement::button(locale.text("rime.plum.install"))
                        .small()
                        .outline()
                        .enabled_when(idle)
                        .on_click(move |_| {
                            self.download(
                                recipe.repository,
                                recipe.folder,
                                recipe.release_asset,
                                &recipe_locale,
                            )
                        }),
                );
            if index < FEATURED_RECIPES {
                recipes = recipes.child(row);
            } else {
                more_recipes = more_recipes.child(row);
            }
        }
        let custom_locale = locale.clone();
        let plum_card = windui_settings_card(
            WindUiElement::col()
                .width_match()
                .spacing(SPACE_SM)
                .child(windui_settings_section_title(
                    &locale.text("rime.plum.section"),
                ))
                .child(
                    WindUiElement::label(locale.text("rime.plum.hint"))
                        .font_size(TEXT_XS)
                        .fg_role(WindUiRole::TextMuted)
                        .width_match(),
                )
                .child(recipes)
                .child(WindUiElement::collapsible(
                    locale.text("rime.plum.more"),
                    windui_signal(false),
                    more_recipes,
                ))
                .child(WindUiElement::divider())
                .child(
                    WindUiElement::row()
                        .width_match()
                        .cross(WindUiAlign::Center)
                        .spacing(SPACE_SM)
                        .child(
                            WindUiElement::text_input(
                                self.repository,
                                locale.text("rime.plum.custom_hint"),
                            )
                            .weight(1.0),
                        )
                        .child(
                            WindUiElement::button(locale.text("rime.plum.install"))
                                .small()
                                .enabled_when(move || {
                                    idle() && self.repository.with(|text| !text.trim().is_empty())
                                })
                                .on_click(move |_| {
                                    let repository = self.repository.get();
                                    self.download(&repository, None, None, &custom_locale);
                                }),
                        ),
                )
                .child(WindUiElement::divider())
                .child(import_section),
        );

        WindUiElement::scroll().fill().child(
            WindUiElement::col()
                .width_match()
                .padding(SPACE_XL)
                .spacing(SPACE_LG)
                .child(windui_settings_page_title(
                    &locale.text("nav.rime"),
                    &locale.text("rime.subtitle"),
                ))
                .child(status)
                .child(schemes_card)
                .child(plum_card)
                .child(grammar_card)
                .child(folder_card),
        )
    }

    /// A data file that is not part of any scheme, such as the grammar model.
    fn recipe_file_row(self, file: RecipeFile, locale: &LocaleCatalog) -> WindUiElement {
        let idle = move || !self.busy.get();
        let present = move || {
            self.present_files
                .with(|files| files.contains(file.file_name))
        };
        let in_use = move || self.grammar_in_use.get() == Some(file.file_name);
        let download_locale = locale.clone();
        let update_locale = locale.clone();
        let use_locale = locale.clone();
        let stop_locale = locale.clone();
        let delete_locale = locale.clone();
        let button = |key: &str| WindUiElement::button(locale.text(key)).small().outline();
        WindUiElement::row()
            .width_match()
            .cross(WindUiAlign::Center)
            .spacing(SPACE_SM)
            .padding_xy(SPACE_SM, SPACE_XS)
            .child(
                WindUiElement::col()
                    .weight(1.0)
                    .spacing(2)
                    .child(
                        WindUiElement::label(locale.text(file.name_key))
                            .font_size(TEXT_SM)
                            .max_lines(1),
                    )
                    .child(
                        WindUiElement::label(format!(
                            "{} · {}",
                            locale.text(file.summary_key),
                            file.file_name
                        ))
                        .font_size(TEXT_XS)
                        .fg_role(WindUiRole::TextMuted)
                        .max_lines(1)
                        .truncate(WindUiTruncate::Middle),
                    ),
            )
            .child(
                WindUiElement::badge_intent(
                    locale.text("rime.grammar.in_use"),
                    WindUiIntent::Success,
                )
                .visible_when(move || in_use() && present()),
            )
            .child(
                WindUiElement::badge_intent(
                    locale.text("rime.grammar.missing"),
                    WindUiIntent::Warning,
                )
                .visible_when(move || in_use() && !present()),
            )
            .child(
                button("rime.plum.download")
                    .enabled_when(idle)
                    .visible_when(move || !present())
                    .on_click(move |_| self.download_file(file, &download_locale)),
            )
            .child(
                WindUiElement::button(locale.text("rime.grammar.use"))
                    .small()
                    .enabled_when(idle)
                    .visible_when(move || present() && !in_use())
                    .on_click(move |_| self.use_grammar(Some(file), &use_locale)),
            )
            .child(
                button("rime.grammar.stop")
                    .enabled_when(idle)
                    .visible_when(in_use)
                    .on_click(move |_| self.use_grammar(None, &stop_locale)),
            )
            .child(
                button("rime.plum.update")
                    .enabled_when(idle)
                    .visible_when(present)
                    .on_click(move |_| self.download_file(file, &update_locale)),
            )
            .child(
                button("rime.grammar.delete")
                    .enabled_when(idle)
                    .visible_when(move || present() && !in_use())
                    .on_click(move |_| self.delete_file(file, &delete_locale)),
            )
    }

    fn scheme_row(self, row: SchemeRow, locale: &LocaleCatalog) -> WindUiElement {
        let id = row.scheme.id.clone();
        let detail = if row.scheme.user {
            format!("{} · {}", row.scheme.id, locale.text("rime.schemes.user"))
        } else {
            row.scheme.id.clone()
        };
        let badge = match row.position {
            Some(0) => Some(locale.text("rime.schemes.default")),
            _ => None,
        };
        let default_locale = locale.clone();
        let can_promote = row.position.is_some_and(|position| position > 0);
        let mut line = WindUiElement::row()
            .width_match()
            .cross(WindUiAlign::Center)
            .spacing(SPACE_SM)
            .padding_xy(SPACE_SM, SPACE_XS)
            .child(
                WindUiElement::col()
                    .weight(1.0)
                    .spacing(2)
                    .child(
                        WindUiElement::label(row.scheme.name.clone())
                            .font_size(TEXT_SM)
                            .max_lines(1)
                            .truncate(WindUiTruncate::End),
                    )
                    .child(
                        WindUiElement::label(detail)
                            .font_size(TEXT_XS)
                            .fg_role(WindUiRole::TextMuted)
                            .max_lines(1),
                    ),
            );
        if let Some(badge) = badge {
            line = line.child(WindUiElement::badge_intent(badge, WindUiIntent::Success));
        }
        if can_promote {
            line = line.child(
                WindUiElement::button(locale.text("rime.schemes.make_default"))
                    .small()
                    .outline()
                    .neutral()
                    .on_click(move |ctx| self.make_default(ctx, &id, &default_locale)),
            );
        }
        line.child(WindUiElement::switch(row.enabled))
    }
}

fn installed_message(locale: &LocaleCatalog, files: usize, schemes: usize) -> String {
    if files == 0 {
        return locale.text("rime.status.nothing_imported");
    }
    locale.format(
        "rime.status.installed",
        &[
            ("files", &files.to_string()),
            ("schemes", &schemes.to_string()),
        ],
    )
}

/// Unpacks the scheme files of a ZIP archive into the user folder: the
/// folder holding the schemes becomes the user folder; files outside it
/// (documentation, build tools) are left out.
fn extract_scheme_archive(
    user_dir: &Path,
    archive: &Path,
    folder: Option<&str>,
) -> Result<usize, String> {
    let mut names = Vec::new();
    fcitx5_package_core::extract_zip_files(
        archive,
        |name| {
            names.push(name.to_owned());
            None
        },
        MAXIMUM_FILE_BYTES,
        MAXIMUM_ARCHIVE_TOTAL_BYTES,
    )
    .map_err(|error| error.to_string())?;
    let root = match folder {
        // A named folder of the repository, under GitHub's top folder.
        Some(folder) => {
            let top = names
                .first()
                .and_then(|name| name.split_once('/'))
                .map_or("", |(top, _)| top);
            format!("{top}/{folder}/")
        }
        None => archive_root(&names).unwrap_or_default(),
    };
    fcitx5_package_core::extract_zip_files(
        archive,
        |name| {
            name.strip_prefix(root.as_str())
                .and_then(|relative| scheme_file_target(user_dir, relative))
        },
        MAXIMUM_FILE_BYTES,
        MAXIMUM_ARCHIVE_TOTAL_BYTES,
    )
    .map_err(|error| error.to_string())
}

/// For a release-asset recipe, the download address of its ZIP in the
/// repository's latest release; `None` for a repository download.
fn release_url(repository: &str, prefix: Option<&str>) -> Result<Option<String>, String> {
    let Some(prefix) = prefix else {
        return Ok(None);
    };
    let listing = download_from_github(&latest_release_url(repository), "json")?;
    let json = std::fs::read_to_string(&listing.0).map_err(|error| error.to_string())?;
    release_asset_url(&json, prefix)
        .map(Some)
        .ok_or_else(|| format!("{prefix}*.zip"))
}

/// A downloaded archive, removed when dropped.
struct DownloadedArchive(PathBuf);

impl Drop for DownloadedArchive {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Copies a downloaded file (unpacking it when `gzip`) into `directory` as
/// `name`: it is written next to its final place first, so Rime never reads
/// half a file.
fn install_file(source: &Path, directory: &Path, name: &str, gzip: bool) -> Result<(), String> {
    std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let partial = directory.join(format!("{name}.part"));
    let copied = if gzip {
        std::fs::File::open(source).and_then(|input| {
            let mut output = std::fs::File::create(&partial)?;
            std::io::copy(&mut flate2::read::GzDecoder::new(input), &mut output)?;
            output.sync_all()
        })
    } else {
        std::fs::copy(source, &partial).map(|_| ())
    };
    let result = copied.and_then(|()| std::fs::rename(&partial, directory.join(name)));
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result.map_err(|error| error.to_string())
}

/// Downloads a GitHub repository archive or release file with the package
/// downloader, into a temporary file with the given extension.
fn download_from_github(url: &str, extension: &str) -> Result<DownloadedArchive, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let downloader = std::env::current_exe()
        .map_err(|error| error.to_string())?
        .with_file_name("fcitx5-downloader.exe");
    let destination = std::env::temp_dir().join(format!(
        "fcitx5-rime-download-{}-{}.{extension}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_file(&destination);
    let archive = DownloadedArchive(destination.clone());
    let result = fcitx5_process_execution_core::run_process_bounded(
        &downloader,
        &[
            OsString::from("--download-scheme-archive"),
            OsString::from(url),
            destination.into_os_string(),
        ],
        DOWNLOAD_TIMEOUT_MS,
        DOWNLOAD_OUTPUT_BYTES,
    )
    .map_err(|error| error.to_string())?;
    if !result.success {
        let detail = result.output.trim();
        return Err(if detail.is_empty() {
            "fcitx5-downloader".to_owned()
        } else {
            detail.to_owned()
        });
    }
    Ok(archive)
}
