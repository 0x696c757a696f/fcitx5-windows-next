#![forbid(unsafe_code)]

//! The Appearance page's pictures of the Candidate window: the live preview
//! of the current settings and the theme tiles. Both are drawn from the same
//! resolved snapshot the Candidate window reads, so they show its colors,
//! shape, label style and font; they do not reproduce its layout engine.

use fcitx5_config_core::ConfigSnapshot;
use windui::prelude::{
    Align as WindUiAlign, Color as WindUiColor, Element as WindUiElement, Role as WindUiRole,
    Signal as WindUiSignal,
};

use super::design::{
    RADIUS_LG, SPACE_2XS, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS, TEXT_SM, TEXT_XS,
};
use super::{shell_accent, shell_uses_dark, ThemeChoice, WindUiConfigAdapter};

/// Sample candidates for the code `shurufa`, most likely first.
const SAMPLE_CANDIDATES: [&str; 9] = ["输入法", "输入", "书", "树", "数", "属", "熟", "术", "鼠"];
const CIRCLED_LABELS: [&str; 9] = ["①", "②", "③", "④", "⑤", "⑥", "⑦", "⑧", "⑨"];
/// Candidates on a theme tile: enough to show the selection and plain text.
const TILE_CANDIDATES: usize = 2;
const TILE_WIDTH: i32 = 148;
const TILE_HEIGHT: i32 = 56;
const TILE_TEXT_SIZE: f32 = 14.0;
/// Largest candidate text the preview draws, so a huge size cannot push the
/// page around; the Candidate window itself uses the chosen size.
const PREVIEW_MAX_TEXT_SIZE: f32 = 28.0;

/// Everything of a snapshot that the pictures draw. Equal looks draw the
/// same picture, so it keys the rebuild.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct CandidateLook {
    background: u32,
    border: u32,
    text: u32,
    label: u32,
    selected_background: u32,
    selected_text: u32,
    selected_label: u32,
    /// Lengths in whole DIP: finer steps do not show at preview size.
    corner_radius: i32,
    border_width: i32,
    padding_x: i32,
    padding_y: i32,
    item_padding_x: i32,
    item_padding_y: i32,
    label_style: String,
    label_visible: bool,
    font: Option<String>,
    /// Text size in half DIP.
    text_size_half_dip: i32,
    vertical: bool,
    page_size: usize,
    /// Opacity in percent.
    opacity: i32,
}

fn color_or(snapshot: &ConfigSnapshot, key: &str, fallback: u32) -> u32 {
    snapshot
        .candidate()
        .colors()
        .get(key)
        .and_then(|text| WindUiColor::from_hex_str(text))
        .map_or(fallback, |color| {
            (u32::from(color.r) << 16) | (u32::from(color.g) << 8) | u32::from(color.b)
        })
}

fn whole(value: f32) -> i32 {
    // Theme lengths are validated to small non-negative ranges.
    #[allow(clippy::cast_possible_truncation)]
    let rounded = value.round() as i32;
    rounded.max(0)
}

impl CandidateLook {
    pub(super) fn from_snapshot(snapshot: &ConfigSnapshot, dark: bool) -> Self {
        let candidate = snapshot.candidate();
        let geometry = candidate.geometry();
        let (background, border, text, muted) = if dark {
            (0x1F_1F1F, 0x3F_3F46, 0xFA_FAFA, 0xA1_A1AA)
        } else {
            (0xFF_FFFF, 0xD4_D4D8, 0x18_181B, 0x71_717A)
        };
        let font = snapshot
            .fonts()
            .candidate()
            .families()
            .iter()
            .find(|family| family.as_str() != "system")
            .cloned();
        Self {
            background: color_or(snapshot, "background", background),
            border: color_or(snapshot, "border", border),
            text: color_or(snapshot, "candidate_text", text),
            label: color_or(snapshot, "label_text", muted),
            selected_background: color_or(snapshot, "selected_background", 0x05_A050),
            selected_text: color_or(snapshot, "selected_candidate_text", 0xFF_FFFF),
            selected_label: color_or(snapshot, "selected_label_text", 0xFF_FFFF),
            corner_radius: whole(geometry.corner_radius_dip()),
            border_width: whole(geometry.border_width_dip()),
            padding_x: whole(geometry.padding_x_dip()),
            padding_y: whole(geometry.padding_y_dip()),
            item_padding_x: whole(geometry.item_padding_x_dip()),
            item_padding_y: whole(geometry.item_padding_y_dip()),
            label_style: candidate.label().style().to_owned(),
            label_visible: candidate.label().visible(),
            font,
            text_size_half_dip: whole(snapshot.fonts().candidate().size_dip() * 2.0),
            vertical: candidate.orientation() == "vertical",
            page_size: usize::from(candidate.page_size()),
            opacity: whole(candidate.opacity() * 100.0),
        }
    }

    fn label(&self, index: usize) -> String {
        let number = index + 1;
        match self.label_style.as_str() {
            "plain" => number.to_string(),
            "paren" => format!("{number})"),
            "bracket" => format!("[{number}]"),
            "circled" => CIRCLED_LABELS
                .get(index)
                .map_or_else(|| number.to_string(), |label| (*label).to_owned()),
            _ => format!("{number}."),
        }
    }

    /// The radius of the selection inside the window's corner.
    fn selection_radius(&self) -> f32 {
        let inset = self.padding_x.min(self.padding_y);
        #[allow(clippy::cast_precision_loss)]
        let radius = (self.corner_radius - inset).max(0) as f32;
        radius
    }

    fn item(&self, index: usize, word: &str, text_size: f32) -> WindUiElement {
        let selected = index == 0;
        let (text, label) = if selected {
            (self.selected_text, self.selected_label)
        } else {
            (self.text, self.label)
        };
        let mut word_label = WindUiElement::label(word)
            .font_size(text_size)
            .fg(WindUiColor::hex(text));
        if let Some(font) = &self.font {
            word_label = word_label.font_family(font.clone());
        }
        let mut item = WindUiElement::row()
            .cross(WindUiAlign::Center)
            .spacing(SPACE_XS)
            .padding_xy(self.item_padding_x, self.item_padding_y)
            .corner(self.selection_radius());
        if selected {
            item = item.bg(WindUiColor::hex(self.selected_background));
        }
        if self.label_visible {
            item = item.child(
                WindUiElement::label(self.label(index))
                    .font_size((text_size * 0.8).max(TEXT_XS))
                    .fg(WindUiColor::hex(label)),
            );
        }
        item.child(word_label)
    }

    /// The window with `count` sample candidates at `text_size`.
    fn window(&self, count: usize, text_size: f32, vertical: bool) -> WindUiElement {
        let mut items = if vertical {
            WindUiElement::col().spacing(SPACE_2XS)
        } else {
            WindUiElement::row()
                .cross(WindUiAlign::Center)
                .spacing(SPACE_XS)
        };
        for (index, word) in SAMPLE_CANDIDATES.iter().take(count.max(1)).enumerate() {
            items = items.child(self.item(index, word, text_size));
        }
        #[allow(clippy::cast_precision_loss)]
        let corner = self.corner_radius as f32;
        let mut window = WindUiElement::row()
            .padding_xy(self.padding_x, self.padding_y)
            .corner(corner)
            .bg(WindUiColor::hex(self.background))
            .child(items);
        if self.border_width > 0 {
            window = window.border(WindUiColor::hex(self.border), self.border_width);
        }
        window
    }

    /// The live preview: the window with a full page of sample candidates.
    pub(super) fn preview(&self) -> WindUiElement {
        #[allow(clippy::cast_precision_loss)]
        let text_size =
            (self.text_size_half_dip as f32 / 2.0).clamp(TEXT_XS, PREVIEW_MAX_TEXT_SIZE);
        #[allow(clippy::cast_precision_loss)]
        let opacity = self.opacity as f32 / 100.0;
        WindUiElement::stack()
            .width_match()
            .padding_xy(SPACE_LG, SPACE_XL)
            .corner(RADIUS_LG)
            .bg_role(WindUiRole::SurfaceAlt)
            .child(
                self.window(self.page_size, text_size, self.vertical)
                    .opacity(opacity)
                    .align(WindUiAlign::Center),
            )
    }

    /// A small fixed-size picture of the window for a theme tile.
    fn tile_picture(&self) -> WindUiElement {
        WindUiElement::stack()
            .size(TILE_WIDTH, TILE_HEIGHT)
            .corner(RADIUS_LG)
            .bg_role(WindUiRole::SurfaceAlt)
            .child(
                self.window(TILE_CANDIDATES, TILE_TEXT_SIZE, false)
                    .align(WindUiAlign::Center),
            )
    }
}

/// Whether the Candidate window is dark for the adapter's appearance mode.
pub(super) fn candidate_uses_dark(adapter: &WindUiConfigAdapter) -> bool {
    shell_uses_dark(
        adapter.core.preview().appearance().mode(),
        windui::event::system_prefers_dark(),
    )
}

impl WindUiConfigAdapter {
    /// The look of the current settings, theme included.
    pub(super) fn candidate_look(&self) -> CandidateLook {
        let dark = candidate_uses_dark(self);
        let snapshot =
            self.core
                .preview_visual_snapshot(&self.installation_root, &self.data_root, dark);
        CandidateLook::from_snapshot(&snapshot, dark)
    }

    /// The look of each of `themes` by itself, in the current light or dark mode.
    pub(super) fn theme_looks(&self, themes: &[ThemeChoice]) -> Vec<CandidateLook> {
        let dark = candidate_uses_dark(self);
        themes
            .iter()
            .map(|theme| {
                let snapshot = self.core.theme_visual_snapshot(
                    &self.installation_root,
                    &self.data_root,
                    &theme.id,
                    dark,
                );
                CandidateLook::from_snapshot(&snapshot, dark)
            })
            .collect()
    }
}

/// The preview card's body, rebuilt whenever the look changes.
pub(super) fn windui_candidate_preview(
    adapter: WindUiSignal<WindUiConfigAdapter>,
) -> WindUiElement {
    let look = adapter.map(WindUiConfigAdapter::candidate_look);
    WindUiElement::switcher(look, |look: CandidateLook| look.preview()).width_match()
}

/// One tile per theme: a picture and the name. The chosen tile is ringed in
/// the accent color; clicking a tile chooses it.
pub(super) fn windui_theme_tiles(
    adapter: WindUiSignal<WindUiConfigAdapter>,
    themes: Vec<ThemeChoice>,
    names: Vec<String>,
    chosen: WindUiSignal<usize>,
) -> WindUiElement {
    // Tiles follow light and dark, which changes every look at once.
    let dark = adapter.map(candidate_uses_dark);
    WindUiElement::switcher(dark, move |_dark: bool| {
        let looks = adapter.with(|adapter| adapter.theme_looks(&themes));
        let mut tiles = WindUiElement::flow()
            .width_match()
            .spacing(SPACE_SM)
            .run_spacing(SPACE_MD);
        for (index, (look, name)) in looks.iter().zip(&names).enumerate() {
            let ring = WindUiElement::col()
                .padding(SPACE_2XS)
                .corner(RADIUS_LG + 2.0)
                .bg_when(move || {
                    if chosen.get() == index {
                        shell_accent()
                    } else {
                        WindUiColor::rgba(0, 0, 0, 0)
                    }
                })
                .child(look.tile_picture());
            tiles = tiles.child(
                WindUiElement::col()
                    .spacing(SPACE_XS)
                    .cross(WindUiAlign::Center)
                    .child(ring)
                    .child(
                        WindUiElement::label(name.clone())
                            .font_size(TEXT_SM)
                            .max_lines(1),
                    )
                    .clickable()
                    .on_click(move |_| chosen.set(index)),
            );
        }
        tiles
    })
    .width_match()
}
