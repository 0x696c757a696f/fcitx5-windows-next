#![forbid(unsafe_code)]

//! What the Rime page shows.

use super::*;

impl RimePage {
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
    pub(super) fn recipe_file_row(self, file: RecipeFile, locale: &LocaleCatalog) -> WindUiElement {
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

    pub(super) fn scheme_row(self, row: SchemeRow, locale: &LocaleCatalog) -> WindUiElement {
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
