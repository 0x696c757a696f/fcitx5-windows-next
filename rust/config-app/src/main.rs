#![forbid(unsafe_code)]

mod app_update_card;
mod appearance_preview;
mod design;
mod fcitx_config;
mod fcitx_config_page;
mod input_methods;
mod plugin_names;
mod rime_page;
mod rime_schemes;
mod settings_locale;
use design::{
    FORM_ROW_HEIGHT, NAV_ITEM_HEIGHT, RADIUS_LG, RADIUS_MD, RADIUS_XL, SPACE_2XS, SPACE_LG,
    SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS, TEXT_2XL, TEXT_BASE, TEXT_SM, TEXT_XS, TITLEBAR_HEIGHT,
    WEIGHT_SEMIBOLD,
};
use input_methods::{
    discover_input_methods, input_method_directories, with_engine_input_methods, InputMethodChoice,
};
use settings_locale::{is_supported_locale, LocaleCatalog};

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use app_update_card::AppUpdateCard;
use fcitx5_config_core::{
    CandidateOrientation as CoreCandidateOrientation, ConfigCommand, ConfigCore, ConfigEdit,
    ConfigField, ConfigSnapshot, FileStore, OverflowBehavior as CoreOverflowBehavior,
    RecoverySource, ScrollDirection, VerticalTextColumnDirection, WritingMode as CoreWritingMode,
};
use fcitx5_control_core::{
    control_startup_query, control_startup_set, control_themes_list_json_for_paths,
};
use fcitx5_package_core::PackageId;
use fcitx5_process_execution_core::run_process_bounded;
use fcitx_config::{addon_uri, input_method_uri, AddonEntry, GLOBAL_URI};
use fcitx_config_page::FcitxConfigPages;
use rime_page::{RimePage, RIME_ADDON};
use serde::Deserialize;
use windui::core::EventCtx as WindUiEventCtx;
use windui::icon::WindowIcon as WindUiWindowIcon;
use windui::prelude::{
    signal as windui_signal, Align as WindUiAlign, App as WindUiApp, Color as WindUiColor,
    Element as WindUiElement, Fit as WindUiFit, Intent as WindUiIntent, Role as WindUiRole,
    Sender as WindUiSender, Signal as WindUiSignal, Theme as WindUiTheme,
    ThemeHandle as WindUiThemeHandle, Truncate as WindUiTruncate,
    WindowButtonKind as WindUiWindowButtonKind,
};

/// The Windows icon font: on every supported Windows, and drawn in the text
/// color, so the sidebar icons match in light, dark and high contrast.
const ICON_FONT: &str = "Segoe MDL2 Assets";
const PRODUCT_NAME: &str = "Fcitx5 for Windows Next";
const CONFIG_DEV_COMPONENT: &str = "fcitx5-config-dev";
const CONFIG_SHIPPING_COMPONENT: &str = "fcitx5-config";

fn windui_settings_shell_theme(dark: bool) -> WindUiTheme {
    let mut theme = if dark {
        WindUiTheme::dark()
    } else {
        WindUiTheme::default()
    };
    apply_wechat_green_palette(&mut theme, dark);
    theme.form.label_size = Some(TEXT_SM);
    theme.form.label_weight = Some(WEIGHT_SEMIBOLD);
    theme.form.desc_size = Some(TEXT_XS);
    theme.form.row_height = Some(FORM_ROW_HEIGHT);
    theme.form.row_pad_y = Some(0);
    // Settings draws its own title bar, so toasts start below it instead of
    // covering the title and the window buttons.
    theme.toast.top_inset = Some(TITLEBAR_HEIGHT);
    theme
}

type SettingsTick = Box<dyn FnMut(&mut WindUiEventCtx)>;

/// How often Settings checks its controls for edits to save.
const SETTINGS_TICK: Duration = Duration::from_millis(100);
/// Quiet time after the last change of a slider, stepper or text before it
/// is saved, so dragging or typing saves once.
const SETTINGS_SAVE_DELAY: Duration = Duration::from_millis(350);

thread_local! {
    /// Controls that save themselves, polled every `SETTINGS_TICK`.
    static SETTINGS_TICKS: std::cell::RefCell<Vec<SettingsTick>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// The running Settings window's theme, so every place that changes the
    /// appearance-mode draft can repaint the shell without threading a handle.
    static SHELL_THEME: std::cell::RefCell<Option<WindUiThemeHandle>> =
        const { std::cell::RefCell::new(None) };
}

/// Whether the Settings shell should be dark for an `appearance.mode` value.
fn shell_uses_dark(mode: &str, system_dark: bool) -> bool {
    match mode {
        "dark" => true,
        "light" => false,
        _ => system_dark,
    }
}

/// The accent color of the running Settings window's theme.
fn shell_accent() -> WindUiColor {
    SHELL_THEME.with(|slot| {
        slot.borrow().as_ref().map_or_else(
            || windui_settings_shell_theme(false).palette.accent,
            |handle| handle.current().palette.accent,
        )
    })
}

fn on_settings_tick(tick: impl FnMut(&mut WindUiEventCtx) + 'static) {
    SETTINGS_TICKS.with(|ticks| ticks.borrow_mut().push(Box::new(tick)));
}

fn run_settings_ticks(ctx: &mut WindUiEventCtx) {
    let mut ticks = SETTINGS_TICKS.with(|ticks| std::mem::take(&mut *ticks.borrow_mut()));
    for tick in &mut ticks {
        tick(ctx);
    }
    SETTINGS_TICKS.with(|slot| {
        let mut slot = slot.borrow_mut();
        ticks.append(&mut slot);
        *slot = ticks;
    });
}

/// Calls `save` once `version` has stayed the same for `delay` after it
/// changed: the controls behind `version` save themselves.
fn save_on_change(
    version: impl Fn() -> u64 + 'static,
    delay: Duration,
    mut save: impl FnMut(&mut WindUiEventCtx) + 'static,
) {
    let mut seen = version();
    let mut changed_at: Option<Instant> = None;
    on_settings_tick(move |ctx| {
        let current = version();
        if current != seen {
            seen = current;
            changed_at = Some(Instant::now());
        }
        if changed_at.is_some_and(|at| at.elapsed() >= delay) {
            changed_at = None;
            save(ctx);
        }
    });
}

fn sync_settings_shell_theme(adapter: WindUiSignal<WindUiConfigAdapter>) {
    let mode = adapter.with(|adapter| adapter.preview().appearance().mode().to_owned());
    let dark = shell_uses_dark(&mode, windui::event::system_prefers_dark());
    SHELL_THEME.with(|slot| {
        if let Some(handle) = slot.borrow().as_ref() {
            if handle.current().palette.bg != windui_settings_shell_theme(dark).palette.bg {
                handle.set(windui_settings_shell_theme(dark));
            }
        }
    });
}

fn apply_wechat_green_palette(theme: &mut WindUiTheme, dark: bool) {
    theme.palette.accent = WindUiColor::hex(0x05A050);
    theme.palette.accent_hover = WindUiColor::hex(0x12D070);
    theme.palette.accent_active = WindUiColor::hex(0x06AD56);
    if dark {
        theme.palette.bg = WindUiColor::hex(0x181818);
        theme.palette.surface = WindUiColor::hex(0x1F1F1F);
        theme.palette.surface_alt = WindUiColor::hex(0x272727);
        theme.palette.border = WindUiColor::hex(0x313131);
        theme.palette.track = WindUiColor::hex(0x313131);
        theme.palette.divider = WindUiColor::hex(0x2A2A2A);
    }
}

const FCITX5_LOGO_PNG: &[u8] = include_bytes!("../../../resources/icons/fcitx5-256.png");

/// The Fcitx5 logo for the window and title bar, decoded from the embedded PNG.
fn fcitx5_logo() -> Option<WindUiWindowIcon> {
    let image = windui::render::Image::from_png_bytes(FCITX5_LOGO_PNG).ok()?;
    WindUiWindowIcon::from_image(&image)
}

fn windui_brand_logo(size: i32) -> WindUiElement {
    let Some(icon) = fcitx5_logo() else {
        return WindUiElement::col().size(size, size);
    };
    WindUiElement::image_rgba(icon.width(), icon.height(), icon.rgba())
        .fit(WindUiFit::Contain)
        .size(size, size)
}

fn windui_settings_shell_wrap(title: &str, body: WindUiElement) -> WindUiElement {
    let titlebar = WindUiElement::row()
        .width_match()
        .height(TITLEBAR_HEIGHT)
        .cross(WindUiAlign::Center)
        .padding_xy(SPACE_MD, 0)
        .spacing(SPACE_SM)
        .bg_role(WindUiRole::SurfaceAlt)
        .window_drag()
        .child(windui_brand_logo(24))
        .child(
            WindUiElement::label(title)
                .font_size(TEXT_SM)
                .font_weight(WEIGHT_SEMIBOLD)
                .fg_role(WindUiRole::Text),
        )
        .child(WindUiElement::leaf().weight(1.0))
        .child(
            WindUiElement::window_button(WindUiWindowButtonKind::Minimize)
                .fg_role(WindUiRole::Text),
        )
        .child(
            WindUiElement::window_button(WindUiWindowButtonKind::Maximize)
                .fg_role(WindUiRole::Text),
        )
        .child(
            WindUiElement::window_button(WindUiWindowButtonKind::Close).fg_role(WindUiRole::Text),
        );

    WindUiElement::col()
        .fill()
        .bg_role(WindUiRole::Bg)
        .child(titlebar)
        .child(WindUiElement::divider())
        .child(body.weight(1.0))
}

fn windui_settings_section_title(title: &str) -> WindUiElement {
    WindUiElement::label(title)
        .font_size(TEXT_BASE)
        .font_weight(WEIGHT_SEMIBOLD)
        .fg_role(WindUiRole::Text)
}

fn windui_settings_card(body: WindUiElement) -> WindUiElement {
    WindUiElement::col()
        .width_match()
        .bg_role(WindUiRole::Surface)
        .corner(RADIUS_XL)
        .border_role(WindUiRole::Border, 1)
        .padding(SPACE_LG)
        .spacing(SPACE_MD)
        .child(body)
}

fn windui_settings_nav_item(
    name: String,
    glyph: &'static str,
    i: usize,
    selected: WindUiSignal<usize>,
    fcitx_pages: FcitxConfigPages,
) -> WindUiElement {
    let chip = |active: bool| {
        WindUiElement::stack()
            .size(24, 24)
            .corner(RADIUS_MD)
            .bg_role(if active {
                WindUiRole::Accent
            } else {
                WindUiRole::Surface
            })
            .child(
                WindUiElement::label(glyph)
                    .font_family(ICON_FONT)
                    .font_size(TEXT_SM)
                    .fg_role(if active {
                        WindUiRole::OnAccent
                    } else {
                        WindUiRole::TextMuted
                    })
                    .align(WindUiAlign::Center),
            )
    };

    let on = WindUiElement::row()
        .width_match()
        .height(NAV_ITEM_HEIGHT)
        .corner(RADIUS_LG)
        .cross(WindUiAlign::Center)
        .spacing(SPACE_SM)
        .padding_xy(SPACE_MD, 0)
        .bg_role_alpha(WindUiRole::Accent, 0.12)
        .clickable()
        .on_click(move |_| fcitx_pages.close())
        .child(chip(true))
        .child(
            WindUiElement::label(&name)
                .font_size(TEXT_SM)
                .font_weight(WEIGHT_SEMIBOLD)
                .fg_role(WindUiRole::Accent)
                .weight(1.0)
                .max_lines(1),
        )
        .visible_when(move || selected.get() == i);

    let off = WindUiElement::row()
        .clickable()
        .on_click(move |_| {
            fcitx_pages.close();
            // Plugins page and Advanced show which addons have options; a
            // plugin installed or enabled since may have added some.
            if i >= 2 {
                fcitx_pages.refresh_lists();
            }
            selected.set(i);
        })
        .width_match()
        .height(NAV_ITEM_HEIGHT)
        .corner(RADIUS_LG)
        .cross(WindUiAlign::Center)
        .spacing(SPACE_SM)
        .padding_xy(SPACE_MD, 0)
        .child(chip(false))
        .child(
            WindUiElement::label(&name)
                .font_size(TEXT_SM)
                .font_weight(500)
                .fg_role(WindUiRole::TextMuted)
                .weight(1.0)
                .max_lines(1),
        )
        .visible_when(move || selected.get() != i);

    let indicator = WindUiElement::row()
        .width_match()
        .height(NAV_ITEM_HEIGHT)
        .cross(WindUiAlign::Center)
        .child(
            WindUiElement::leaf()
                .width(3)
                .height(16)
                .corner(1.5)
                .bg_role(WindUiRole::Accent),
        )
        .visible_when(move || selected.get() == i);

    WindUiElement::stack()
        .width_match()
        .height(NAV_ITEM_HEIGHT)
        .child(on)
        .child(off)
        .child(indicator)
}

fn windui_settings_page_title(title: &str, subtitle: &str) -> WindUiElement {
    WindUiElement::row()
        .width_match()
        .cross(WindUiAlign::Center)
        .spacing(SPACE_SM)
        .child(
            WindUiElement::label(title)
                .font_size(TEXT_2XL)
                .font_weight(WEIGHT_SEMIBOLD)
                .fg_role(WindUiRole::Text),
        )
        .child(
            WindUiElement::label(subtitle)
                .font_size(TEXT_SM)
                .fg_role(WindUiRole::TextMuted)
                .weight(1.0),
        )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// UI-side mirror of the legacy single `layout_type` string Config Core still
/// persists. Decoded once from the snapshot and re-encoded on every change.
enum CandidateLayoutMode {
    Automatic,
    Stacked,
    Flow,
    Scroll,
    VerticalText,
}

/// UI-side mirror of `fcitx5_config_core::CandidateOrientation`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum CandidateLayoutOrientation {
    #[default]
    Horizontal,
    Vertical,
}

/// UI-side mirror of `fcitx5_config_core::OverflowBehavior`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum CandidateLayoutOverflow {
    #[default]
    Paging,
    Scrolling,
    Wrapping,
}

/// UI-side mirror of `fcitx5_config_core::WritingMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum CandidateWritingMode {
    #[default]
    Horizontal,
    VerticalRl,
    VerticalLr,
}

/// The two-axis UI state decoded from the legacy `layout_type` string exactly
/// as `fcitx5_config_core::decode_candidate_layout_options` decodes it, plus
/// the explicit writing-mode axis that legacy maps onto `vertical_text`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CandidateLayoutUiOptions {
    orientation: CandidateLayoutOrientation,
    overflow: CandidateLayoutOverflow,
    writing_mode: CandidateWritingMode,
    scroll_direction: ScrollDirection,
    vertical_text_column_direction: VerticalTextColumnDirection,
}

impl CandidateLayoutUiOptions {
    /// Encodes back to the single legacy `layout_type` string Config Core
    /// accepts, mirroring the decode table: V+Paging→stacked, H+Wrapping→flow,
    /// (H|V)+Scrolling→scroll, VerticalRl/Lr→vertical_text, H+Paging→automatic.
    fn layout_type(self) -> &'static str {
        match self.writing_mode {
            CandidateWritingMode::Horizontal => match (self.orientation, self.overflow) {
                (CandidateLayoutOrientation::Horizontal, CandidateLayoutOverflow::Paging) => {
                    "automatic"
                }
                (CandidateLayoutOrientation::Vertical, CandidateLayoutOverflow::Paging) => {
                    "stacked"
                }
                (_, CandidateLayoutOverflow::Scrolling) => "scroll",
                (CandidateLayoutOrientation::Horizontal, CandidateLayoutOverflow::Wrapping) => {
                    "flow"
                }
                // Vertical + Wrapping is not selectable; Vertical + Scrolling
                // above covers every other reachable pair.
                (CandidateLayoutOrientation::Vertical, CandidateLayoutOverflow::Wrapping) => {
                    "stacked"
                }
            },
            CandidateWritingMode::VerticalRl | CandidateWritingMode::VerticalLr => "vertical_text",
        }
    }
}

impl CandidateLayoutMode {
    /// Decodes the legacy mode into the two-axis model exactly as Config Core
    /// does (`layout_type` → orientation/overflow, writing→`vertical_text`).
    fn options(self) -> CandidateLayoutUiOptions {
        match self {
            Self::Automatic => CandidateLayoutUiOptions {
                orientation: CandidateLayoutOrientation::Horizontal,
                overflow: CandidateLayoutOverflow::Paging,
                writing_mode: CandidateWritingMode::Horizontal,
                scroll_direction: ScrollDirection::Horizontal,
                vertical_text_column_direction: VerticalTextColumnDirection::RightToLeft,
            },
            Self::Stacked => CandidateLayoutUiOptions {
                orientation: CandidateLayoutOrientation::Vertical,
                overflow: CandidateLayoutOverflow::Paging,
                writing_mode: CandidateWritingMode::Horizontal,
                scroll_direction: ScrollDirection::Horizontal,
                vertical_text_column_direction: VerticalTextColumnDirection::RightToLeft,
            },
            Self::Flow => CandidateLayoutUiOptions {
                orientation: CandidateLayoutOrientation::Horizontal,
                overflow: CandidateLayoutOverflow::Wrapping,
                writing_mode: CandidateWritingMode::Horizontal,
                scroll_direction: ScrollDirection::Horizontal,
                vertical_text_column_direction: VerticalTextColumnDirection::RightToLeft,
            },
            Self::Scroll => CandidateLayoutUiOptions {
                orientation: CandidateLayoutOrientation::Horizontal,
                overflow: CandidateLayoutOverflow::Scrolling,
                writing_mode: CandidateWritingMode::Horizontal,
                scroll_direction: ScrollDirection::Horizontal,
                vertical_text_column_direction: VerticalTextColumnDirection::RightToLeft,
            },
            Self::VerticalText => CandidateLayoutUiOptions {
                orientation: CandidateLayoutOrientation::Vertical,
                overflow: CandidateLayoutOverflow::Paging,
                writing_mode: CandidateWritingMode::VerticalRl,
                scroll_direction: ScrollDirection::Horizontal,
                vertical_text_column_direction: VerticalTextColumnDirection::RightToLeft,
            },
        }
    }
}

impl CandidateLayoutUiOptions {}

fn windui_settings_root(
    plugin_snapshot: WindUiSignal<PluginManagerSnapshot>,
    plugin_busy: WindUiSignal<bool>,
    plugin_status: WindUiSignal<String>,
    plugin_sender: WindUiSender<PluginResponse>,
    candidate_adapter: WindUiSignal<WindUiConfigAdapter>,
    candidate_status: WindUiSignal<String>,
    input_method_choices: Vec<InputMethodChoice>,
    engine_restart_sender: WindUiSender<Result<(), String>>,
    (fcitx_pages, rime_page, update_card): (FcitxConfigPages, RimePage, AppUpdateCard),
    locale: LocaleCatalog,
) -> WindUiElement {
    candidate_status.set(locale.text("settings.candidate.draft_loaded"));
    let nav = windui_signal(0usize);
    let input_method_settings = windui_input_method_settings(
        candidate_adapter,
        input_method_choices,
        plugin_snapshot,
        engine_restart_sender,
        fcitx_pages,
        nav,
        &locale,
    );
    let themes = candidate_adapter.with(WindUiConfigAdapter::theme_choices);
    let fonts = candidate_font_choices(&locale, fcitx5_windows_common_core::system_font_families());
    let appearance = AppearanceControls::new();
    appearance.sync(candidate_adapter, &themes, &fonts);
    let theme_problem = windui_signal(candidate_adapter.with(WindUiConfigAdapter::theme_problem));
    {
        let (themes, fonts, locale) = (themes.clone(), fonts.clone(), locale.clone());
        save_on_change(
            move || appearance.version(),
            SETTINGS_SAVE_DELAY,
            move |ctx| match appearance.save(candidate_adapter, &themes, &fonts) {
                Ok(true) => {
                    theme_problem.set(candidate_adapter.with(WindUiConfigAdapter::theme_problem));
                    candidate_status.set(locale.text("settings.saved"));
                }
                Ok(false) => {}
                Err(error) => {
                    appearance.sync(candidate_adapter, &themes, &fonts);
                    ctx.toast_err(error);
                }
            },
        );
    }
    let theme_names: Vec<String> = themes
        .iter()
        .map(|theme| {
            if theme.id == DEFAULT_THEME_ID {
                return locale.text("theme.default");
            }
            let builtin = theme
                .id
                .strip_prefix("builtin:")
                .map(|name| format!("theme.builtin.{name}"))
                .map(|key| (locale.text(&key), key));
            match builtin {
                Some((text, key)) if text != key => text,
                _ => theme.name.clone(),
            }
        })
        .collect();
    let language_controls =
        windui_settings_language_controls(candidate_adapter, candidate_status, &locale);
    let plugin_locale = locale.clone();

    // Segoe MDL2 Assets: Keyboard, Color, Puzzle, Characters, Settings, Repair.
    const NAV_GLYPHS: [&str; 6] = [
        "\u{E765}", "\u{E790}", "\u{EA86}", "\u{E8C1}", "\u{E713}", "\u{E90F}",
    ];
    // Shown from what people change most to least; page numbers stay stable
    // for the code that jumps to a page.
    const NAV_ORDER: [usize; 6] = [0, 1, RIME_NAV, PLUGINS_NAV, SYSTEM_NAV, FCITX_NAV];
    let nav_labels = locale.navigation_labels();
    let mut nav_col = WindUiElement::col().width_match().spacing(SPACE_XS);
    for page in NAV_ORDER {
        nav_col = nav_col.child(windui_settings_nav_item(
            nav_labels[page].clone(),
            NAV_GLYPHS[page],
            page,
            nav,
            fcitx_pages,
        ));
    }

    let sidebar = WindUiElement::col()
        .width(196)
        .height_match()
        .bg_role(WindUiRole::Bg)
        .padding_xy(SPACE_MD, SPACE_MD)
        .spacing(SPACE_MD)
        .child(WindUiElement::scroll().weight(1.0).child(nav_col));

    let input_page = WindUiElement::scroll().fill().child(
        WindUiElement::col()
            .width_match()
            .padding(SPACE_XL)
            .spacing(SPACE_XL)
            .child(windui_settings_page_title(
                &locale.text("nav.general"),
                &locale.text("settings.input.subtitle"),
            ))
            .child(input_method_settings),
    );

    let system_page = WindUiElement::scroll().fill().child(
        WindUiElement::col()
            .width_match()
            .padding(SPACE_XL)
            .spacing(SPACE_XL)
            .child(windui_settings_page_title(
                &locale.text("nav.system"),
                &locale.text("settings.system.subtitle"),
            ))
            .child(windui_settings_card(language_controls))
            .child(windui_mode_hint_settings(candidate_adapter, &locale))
            .child(windui_sign_in_startup_settings(&locale))
            .child(windui_excluded_apps_settings(&locale))
            .child(update_card.element(&locale)),
    );

    let appearance_page = WindUiElement::scroll().fill().child(
        WindUiElement::col()
            .width_match()
            .padding(SPACE_XL)
            .spacing(SPACE_XL)
            .child(windui_settings_page_title(
                &locale.text("nav.appearance"),
                &locale.text("settings.appearance.subtitle"),
            ))
            .child(windui_settings_card(
                WindUiElement::col()
                    .width_match()
                    .spacing(SPACE_MD)
                    .child(windui_settings_section_title(
                        &locale.text("settings.preview.section"),
                    ))
                    .child(appearance_preview::windui_candidate_preview(
                        candidate_adapter,
                    )),
            ))
            .child(windui_settings_card(
                WindUiElement::col()
                    .width_match()
                    .spacing(SPACE_LG)
                    .child(windui_settings_section_title(
                        &locale.text("settings.theme.section"),
                    ))
                    .child(WindUiElement::setting_row_desc(
                        locale.text("appearance.mode"),
                        locale.text("settings.appearance.mode_hint"),
                        windui_appearance_mode_controls(
                            candidate_adapter,
                            candidate_status,
                            &locale,
                        ),
                    ))
                    .child(windui_settings_control_group(
                        locale.text("settings.theme.choice"),
                        locale.text("settings.theme.choice_hint"),
                        appearance_preview::windui_theme_tiles(
                            candidate_adapter,
                            themes.clone(),
                            theme_names,
                            appearance.theme,
                        ),
                    ))
                    .child(
                        WindUiElement::col()
                            .width_match()
                            .spacing(SPACE_XS)
                            .child(
                                WindUiElement::label(locale.text("settings.theme.invalid"))
                                    .font_size(TEXT_SM)
                                    .fg_role(WindUiRole::Danger),
                            )
                            .child(
                                WindUiElement::label_signal(theme_problem)
                                    .font_size(TEXT_SM)
                                    .fg_role(WindUiRole::TextMuted),
                            )
                            .visible_when(move || !theme_problem.with(String::is_empty)),
                    ),
            ))
            .child(windui_settings_card(
                windui_config_core_candidate_layout_controls(
                    candidate_adapter,
                    candidate_status,
                    locale.clone(),
                ),
            ))
            .child(windui_settings_card(
                WindUiElement::col()
                    .width_match()
                    .spacing(SPACE_LG)
                    .child(windui_settings_section_title(
                        &locale.text("settings.candidate.text_section"),
                    ))
                    .child(WindUiElement::setting_row_desc(
                        locale.text("settings.candidate.font"),
                        locale.text("settings.candidate.font_hint"),
                        WindUiElement::dropdown(fonts.clone(), appearance.font).width(220),
                    ))
                    .child(WindUiElement::setting_row_desc(
                        locale.text("settings.candidate.font_size"),
                        locale.text("settings.candidate.font_size_hint"),
                        WindUiElement::stepper(
                            appearance.font_size,
                            CANDIDATE_FONT_SIZE_RANGE.0,
                            CANDIDATE_FONT_SIZE_RANGE.1,
                            1.0,
                        ),
                    ))
                    .child(WindUiElement::setting_row_desc(
                        locale.text("settings.candidate.opacity"),
                        locale.text("settings.candidate.opacity_hint"),
                        WindUiElement::slider(appearance.opacity).width(180),
                    )),
            )),
    );

    let shows = move |page: usize| nav.get() == page && !fcitx_pages.is_open();
    let content = WindUiElement::stack()
        .height_match()
        .weight(1.0)
        .child(input_page.visible_when(move || shows(0)))
        .child(appearance_page.visible_when(move || shows(1)))
        .child(
            windui_plugins_page(
                plugin_snapshot,
                plugin_busy,
                plugin_status,
                plugin_sender,
                fcitx_pages,
                nav,
                plugin_locale,
            )
            .visible_when(move || shows(PLUGINS_NAV)),
        )
        .child(
            rime_page
                .page(fcitx_pages, &locale)
                .visible_when(move || shows(RIME_NAV)),
        )
        .child(windui_fcitx_page(fcitx_pages, &locale).visible_when(move || shows(FCITX_NAV)))
        .child(system_page.visible_when(move || shows(SYSTEM_NAV)))
        .child(
            fcitx_pages
                .page(&locale)
                .visible_when(move || fcitx_pages.is_open()),
        );

    let footer = WindUiElement::row()
        .width_match()
        .height(54)
        .cross(WindUiAlign::Center)
        .padding_xy(SPACE_LG, 0)
        .spacing(SPACE_SM)
        .bg_role(WindUiRole::SurfaceAlt)
        .child(
            WindUiElement::stack()
                .size(14, 14)
                .corner(7.0)
                .bg_role_alpha(WindUiRole::Success, 0.22)
                .child(
                    WindUiElement::leaf()
                        .size(8, 8)
                        .corner(4.0)
                        .bg_role(WindUiRole::Success)
                        .align(WindUiAlign::Center),
                ),
        )
        .child(
            WindUiElement::label_signal(candidate_status)
                .font_size(TEXT_XS)
                .fg_role(WindUiRole::TextMuted),
        );

    let body = WindUiElement::col()
        .fill()
        .child(
            WindUiElement::row()
                .fill()
                .weight(1.0)
                .child(sidebar)
                .child(
                    WindUiElement::leaf()
                        .width(1)
                        .height_match()
                        .bg_role(WindUiRole::Divider),
                )
                .child(content),
        )
        .child(WindUiElement::divider())
        .child(footer);

    WindUiElement::stack()
        .fill()
        .bg_role(WindUiRole::Bg)
        .child(windui_settings_shell_wrap(&locale.text("app.title"), body))
}

/// The mark at the end of a row that opens another page.
fn windui_settings_chevron() -> WindUiElement {
    WindUiElement::label("\u{203A}")
        .font_size(TEXT_BASE)
        .fg_role(WindUiRole::TextMuted)
}

/// A row that opens an option page when clicked anywhere.
fn windui_fcitx_addon_row(addon: AddonEntry, fcitx_pages: FcitxConfigPages) -> WindUiElement {
    let (uri, title) = (addon_uri(&addon.id), addon.name.clone());
    WindUiElement::row()
        .width_match()
        .height(44)
        .cross(WindUiAlign::Center)
        .spacing(SPACE_SM)
        .padding_xy(SPACE_MD, SPACE_XS)
        .corner(RADIUS_MD)
        .clickable()
        .on_click(move |_| fcitx_pages.open(uri.clone(), title.clone()))
        .child(
            WindUiElement::label(addon.name)
                .font_size(TEXT_SM)
                .weight(1.0)
                .max_lines(1)
                .truncate(WindUiTruncate::End)
                .tooltip(addon.id),
        )
        .child(windui_settings_chevron())
}

/// Addon categories in the order the page shows them, with their titles.
const FCITX_ADDON_GROUPS: [(&[&str], &str); 3] = [
    (&["InputMethod"], "settings.fcitx.group.input_methods"),
    (&["Module"], "settings.fcitx.group.modules"),
    (&["Frontend", "UI", "Loader"], "settings.fcitx.group.system"),
];

/// Fcitx's own options: the global configuration and every addon that has
/// options, including the ones plugins install, grouped by kind.
fn windui_fcitx_page(fcitx_pages: FcitxConfigPages, locale: &LocaleCatalog) -> WindUiElement {
    let global_title = locale.text("settings.fcitx.global");
    let configurable = fcitx_pages.addons.map(|addons| {
        let mut addons: Vec<AddonEntry> = addons
            .iter()
            // An addon that is not running cannot show its options.
            .filter(|addon| addon.configurable && addon.loaded)
            .cloned()
            .collect();
        addons.sort_by(|left, right| left.name.cmp(&right.name));
        addons
    });
    let empty = fcitx_pages.lists_error_or_empty(locale.text("settings.fcitx.empty"));
    let mut page = WindUiElement::col()
        .width_match()
        .padding(SPACE_XL)
        .spacing(SPACE_LG)
        .child(windui_settings_page_title(
            &locale.text("nav.fcitx"),
            &locale.text("settings.fcitx.subtitle"),
        ))
        .child(
            WindUiElement::row()
                .width_match()
                .bg_role(WindUiRole::Surface)
                .corner(RADIUS_XL)
                .border_role(WindUiRole::Border, 1)
                .padding_xy(SPACE_LG, SPACE_MD)
                .cross(WindUiAlign::Center)
                .spacing(SPACE_MD)
                .clickable()
                .on_click({
                    let global_title = global_title.clone();
                    move |_| fcitx_pages.open(GLOBAL_URI.to_owned(), global_title.clone())
                })
                .child(
                    WindUiElement::col()
                        .weight(1.0)
                        .spacing(SPACE_2XS)
                        .child(
                            WindUiElement::label(global_title.clone())
                                .font_size(TEXT_SM)
                                .font_weight(WEIGHT_SEMIBOLD)
                                .fg_role(WindUiRole::Text),
                        )
                        .child(
                            WindUiElement::label(locale.text("settings.fcitx.global_hint"))
                                .font_size(TEXT_XS)
                                .fg_role(WindUiRole::TextMuted),
                        ),
                )
                .child(windui_settings_chevron()),
        )
        .child(
            WindUiElement::row()
                .width_match()
                .cross(WindUiAlign::Center)
                .spacing(SPACE_SM)
                .child(
                    WindUiElement::label(locale.text("settings.fcitx.addons_hint"))
                        .font_size(TEXT_XS)
                        .fg_role(WindUiRole::TextMuted)
                        .weight(1.0),
                )
                .child(
                    WindUiElement::button(locale.text("settings.fcitx.retry"))
                        .small()
                        .outline()
                        .neutral()
                        .on_click(move |_| fcitx_pages.refresh_lists()),
                ),
        )
        .child(
            WindUiElement::label_signal(empty)
                .font_size(TEXT_XS)
                .fg_role(WindUiRole::TextMuted)
                .visible_when(move || configurable.with(Vec::is_empty)),
        );
    for (categories, title_key) in FCITX_ADDON_GROUPS {
        let group = configurable.map(move |addons| {
            addons
                .iter()
                .filter(|addon| categories.contains(&addon.category.as_str()))
                .cloned()
                .collect::<Vec<_>>()
        });
        let list = WindUiElement::col().width_match().child(
            WindUiElement::list_signal(
                group,
                |addon| addon.id.clone(),
                move |addon| windui_fcitx_addon_row(addon, fcitx_pages),
            )
            .width_match(),
        );
        page = page.child(
            WindUiElement::col()
                .width_match()
                .spacing(SPACE_SM)
                .visible_when(move || group.with(|addons| !addons.is_empty()))
                .child(windui_settings_section_title(&locale.text(title_key)))
                .child(windui_settings_card(list)),
        );
    }
    WindUiElement::scroll().fill().child(page)
}

fn windui_settings_language_controls(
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
fn relaunch_settings() -> bool {
    env::current_exe()
        .and_then(|exe| std::process::Command::new(exe).spawn())
        .is_ok()
}

/// The language dropdown. A choice is saved at once; Settings reopens in it,
/// and the engine restarts so Fcitx's own texts (option pages, addon names)
/// follow too.
fn windui_settings_language_control<const N: usize>(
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

fn windui_plugin_manager(
    app: &mut WindUiApp,
    initial_load: bool,
    locale: LocaleCatalog,
) -> (
    WindUiSignal<PluginManagerSnapshot>,
    WindUiSignal<bool>,
    WindUiSignal<String>,
    WindUiSender<PluginResponse>,
) {
    let snapshot = windui_signal(PluginManagerSnapshot::default());
    let busy = windui_signal(initial_load);
    let status = windui_signal(if initial_load {
        locale.text("settings.plugins.control_reading")
    } else {
        locale.text("settings.plugins.choose_operation")
    });
    let response_locale = locale.clone();
    let follow_up = windui_signal(None::<WindUiSender<PluginResponse>>);
    let sender = app.channel::<PluginResponse>(move |ctx, response| {
        busy.set(false);
        match response.result {
            Ok(next)
                if response.operation == PluginOperation::InitialLoad
                    && needs_initial_refresh(&next) =>
            {
                // A fresh install has no verified catalog yet. Show the local
                // list right away and download the catalog once, so the page
                // does not stay with every plugin unavailable; a failure is
                // reported like any Refresh.
                snapshot.set(next);
                if let Some(sender) = follow_up.get() {
                    busy.set(true);
                    status.set(response_locale.text("settings.plugins.refresh_signed"));
                    spawn_plugin_operation(sender, PluginOperation::Refresh);
                }
            }
            Ok(next) => {
                let count = next.packages.len();
                let operation_label = response.operation.label(&response_locale);
                status.set(response_locale.format(
                    "settings.plugins.completed",
                    &[
                        ("operation", &operation_label),
                        ("count", &count.to_string()),
                    ],
                ));
                snapshot.set(next);
                ctx.toast_ok(operation_label);
            }
            Err(error) => {
                let operation_label = response.operation.label(&response_locale);
                let message = response_locale.format(
                    "settings.plugins.operation_failed",
                    &[("operation", &operation_label)],
                );
                let detail = localized_plugin_error(&response_locale, &error);
                status.set(format!("{message}: {detail}"));
                ctx.toast_err(format!("{message}: {detail}"));
            }
        }
    });
    follow_up.set(Some(sender.clone()));
    if initial_load {
        spawn_plugin_operation(sender.clone(), PluginOperation::InitialLoad);
    }
    (snapshot, busy, status, sender)
}

#[cfg(windows)]
fn run_default_interactive_window() -> Result<String, String> {
    run_windui_settings_window(false, None)
}

#[cfg(not(windows))]
fn run_default_interactive_window() -> Result<String, String> {
    Err("Rust Config interactive window requires Windows".to_owned())
}

#[cfg(windows)]
fn run_windui_settings_window(
    screenshot_from_args: bool,
    locale_preview: Option<&str>,
) -> Result<String, String> {
    let (candidate_adapter, candidate_status) =
        windui_candidate_config_manager(windui_config_path()?)?;
    let mode = candidate_adapter.with(|adapter| adapter.preview().appearance().mode().to_owned());
    let dark = shell_uses_dark(&mode, windui::event::system_prefers_dark());
    let mut app = WindUiApp::new(PRODUCT_NAME, 1040, 700);
    if let Some(icon) = fcitx5_logo() {
        app = app.icon(icon);
    }
    let mut app = app
        .frameless()
        .min_size(900, 620)
        .theme(windui_settings_shell_theme(dark));
    if screenshot_from_args {
        app = app.screenshot_from_args();
    }
    let shell_theme = app.theme_handle();
    SHELL_THEME.with(|slot| *slot.borrow_mut() = Some(shell_theme));
    app = app.on_system_theme_changed(move |_ctx, _dark| {
        sync_settings_shell_theme(candidate_adapter);
    });
    let configured_locale =
        candidate_adapter.with(|adapter| adapter.preview().ui().language().to_owned());
    let locale = LocaleCatalog::new(
        locale_preview.unwrap_or(&configured_locale),
        fcitx5_control_core::current_settings_ui_locale(),
    );
    let (snapshot, busy, status, sender) =
        windui_plugin_manager(&mut app, !screenshot_from_args, locale.clone());
    let fcitx_pages = FcitxConfigPages::new(
        &mut app,
        settings_installation_root().unwrap_or_default(),
        locale.clone(),
    );
    let restart_sender = windui_engine_restart_channel(&mut app, fcitx_pages, locale.clone());
    let rime_page = RimePage::new(
        &mut app,
        settings_installation_root().unwrap_or_default(),
        locale.clone(),
    );
    let update_card = AppUpdateCard::new(&mut app, locale.clone());
    if !screenshot_from_args {
        fcitx_pages.refresh_lists();
        rime_page.load();
        update_card.load();
    }
    app = app.on_interval(SETTINGS_TICK, run_settings_ticks);
    let input_method_choices = installed_input_method_choices(&locale);
    app.content(windui_settings_root(
        snapshot,
        busy,
        status,
        sender,
        candidate_adapter,
        candidate_status,
        input_method_choices,
        restart_sender,
        (fcitx_pages, rime_page, update_card),
        locale,
    ))
    .run();
    Ok(format!(
        "{{\n  \"component\":\"{}\",\n  \"kind\":\"rust-config-windui-settings-shell\",\n  \"real_window\":true,\n  \"no_arg_launch\":{},\n  \"windui_app_default_interactive\":true,\n  \"settings_input_visual_baseline\":true,\n  \"legacy_win32_preview_host_deleted\":true,\n  \"stage\":\"Rust wind-ui Settings Shell\",\n  \"rust_config_cutover_complete\":false,\n  \"result\":\"PASS\"\n}}",
        current_component_name(),
        !screenshot_from_args,
    ))
}

#[cfg(not(windows))]
fn run_windui_settings_window(
    _screenshot_from_args: bool,
    _locale_preview: Option<&str>,
) -> Result<String, String> {
    Err("Rust wind-ui Settings Shell requires Windows".to_owned())
}

mod plugin_control;
use plugin_control::*;
mod plugins_page;
use plugins_page::*;
mod input_methods_page;
use input_methods_page::*;
mod appearance_page;
use appearance_page::*;
mod config_cli;
pub(crate) use config_cli::*;

#[cfg(test)]
mod tests;
