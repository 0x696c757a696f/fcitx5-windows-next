//! Runtime candidate-window renderer (081A: first Rust slice of the
//! D2D→tiny-skia cutover, task CANDIDATE-RENDERER-D2D-TINY-SKIA-CUTOVER-001).
#![forbid(unsafe_code)]
//!
//! One paint path over frozen `axis_layout` geometry. The caller already ran
//! the three-axis layout and hands over window rect + per-item rects + scroll
//! offset + candidate strings + a resolved theme; this module produces a
//! complete BGRA window bitmap through the windui tiny-skia canvas and the
//! DirectWrite text engine. Draw order mirrors the legacy C++ `paintOnce`
//! (survey docs/tasks/081-ui-survey.md §paintOnce): background → preedit text
//! and divider → per-candidate label/text/comment → selection rounded rect →
//! scrollbar → outer rounded border.
//!
//! All geometry here is window-local: `axis_result.window` may sit anywhere
//! on the work area and the caller blits the returned bitmap at that origin.
//! Text rows never wrap or spill below their own row (each segment is drawn
//! through a clip of its measured rect), matching the frozen C++ contract.

use std::collections::HashMap;

use tiny_skia::Pixmap;
use windui::geometry::{Color as WindColor, Rect as WindRect};
use windui::render::{Canvas, Paint as WindPaint, SkiaCanvas};
use windui::spec::Align as WindAlign;
use windui::text::{DWriteEngine, TextEngine, TextStyle as WindTextStyle};

use crate::axis_layout::{AxisLayoutItem, AxisLayoutResult, WritingMode};
use crate::pager::{PageTurn, Pager};
use crate::theme_tokens::{
    nested_corner_radius, WECHAT_GREEN_RGB, WECHAT_WINDOW_RADIUS_DIP, WHITE_RGB,
};
use crate::Rect;

/// ARGB color resolved by the theme/config boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RenderColor {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

impl RenderColor {
    pub(crate) const fn rgba(red: u8, green: u8, blue: u8, alpha: u8) -> Self {
        Self {
            red,
            green,
            blue,
            alpha,
        }
    }

    fn wind(self) -> WindColor {
        WindColor::rgba(self.red, self.green, self.blue, self.alpha)
    }
}

/// Fully resolved colors + selection inset + outer-surface corner radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RenderTheme {
    pub background: RenderColor,
    pub text: RenderColor,
    pub selected_background: RenderColor,
    pub selected_text: RenderColor,
    pub comment_color: RenderColor,
    pub label: RenderColor,
    pub selected_label: RenderColor,
    pub selected_comment: RenderColor,
    pub border: RenderColor,
    pub scrollbar: RenderColor,
    pub preedit_background: RenderColor,
    pub preedit_text: RenderColor,
    /// Fill under the pointer; `None` derives a tint of the selection color.
    pub hover_background: Option<RenderColor>,
    /// Accent bar at the leading edge of the selected candidate, when the theme has one.
    pub selected_mark: Option<RenderColor>,
    /// Rounded-rect inflation around the selected item (logical px).
    pub selection_inflate_x: f32,
    pub selection_inflate_y: f32,
    /// Outer floating candidate-surface radius (logical px). The selected
    /// candidate is an inset pill, derived two px tighter than this surface.
    pub corner_radius: f32,
}

impl Default for RenderTheme {
    fn default() -> Self {
        Self {
            background: RenderColor::rgba(255, 255, 255, 255),
            text: RenderColor::rgba(32, 33, 36, 255),
            selected_background: RenderColor::rgba(
                WECHAT_GREEN_RGB[0],
                WECHAT_GREEN_RGB[1],
                WECHAT_GREEN_RGB[2],
                255,
            ),
            selected_text: RenderColor::rgba(WHITE_RGB[0], WHITE_RGB[1], WHITE_RGB[2], 255),
            comment_color: RenderColor::rgba(120, 120, 120, 255),
            label: RenderColor::rgba(120, 120, 120, 255),
            selected_label: RenderColor::rgba(WHITE_RGB[0], WHITE_RGB[1], WHITE_RGB[2], 255),
            selected_comment: RenderColor::rgba(WHITE_RGB[0], WHITE_RGB[1], WHITE_RGB[2], 255),
            border: RenderColor::rgba(215, 215, 215, 255),
            scrollbar: RenderColor::rgba(128, 128, 128, 180),
            preedit_background: RenderColor::rgba(255, 255, 255, 255),
            preedit_text: RenderColor::rgba(32, 33, 36, 255),
            hover_background: None,
            selected_mark: None,
            selection_inflate_x: 2.0,
            selection_inflate_y: 2.0,
            corner_radius: WECHAT_WINDOW_RADIUS_DIP,
        }
    }
}

/// Font sizes and text-metric parameters the geometry was measured with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderGeometry {
    pub font_size: f32,
    pub label_font_size: f32,
    pub comment_font_size: f32,
    pub label_gap: f32,
    pub item_padding_x: f32,
    pub item_padding_y: f32,
    /// Height of the preedit row (incl. divider) above the candidate rows.
    pub preedit_height: f32,
    /// Whether the horizontal candidate row is a scrolling viewport.
    ///
    /// This is configuration state, not a derived overflow state: a row can
    /// fit today and still need the scroll label column reserved so its text
    /// origin does not jump when the next candidate arrives.
    pub scroll_mode: bool,
    /// Hard total window width used by the measure and paint passes.
    pub max_width: f32,
    /// Outer horizontal padding already included in `max_width`.
    pub window_padding_x: f32,
    /// Outer vertical padding between the window edge and the item rows.
    pub window_padding_y: f32,
    /// Candidates this many positions apart share label/text/comment
    /// columns; see `horizontal_candidate_anchors`.
    pub anchor_stride: usize,
}

impl Default for RenderGeometry {
    fn default() -> Self {
        Self {
            font_size: 18.0,
            label_font_size: 18.0 * 0.85,
            comment_font_size: 18.0 * 0.80,
            label_gap: 4.0,
            item_padding_x: 8.0,
            item_padding_y: 6.0,
            preedit_height: 34.0,
            scroll_mode: false,
            max_width: 0.0,
            window_padding_x: 0.0,
            window_padding_y: 0.0,
            anchor_stride: 1,
        }
    }
}

/// One candidate's visible strings (label already formatted for display).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CandidateRenderData {
    pub label: String,
    /// Label reserved by the candidate model even when it is hidden.
    pub reserved_label: String,
    pub text: String,
    pub comment: String,
}

/// Everything the renderer needs for one complete window bitmap.
#[derive(Clone, Debug)]
pub(crate) struct RenderWindowInput<'a> {
    /// Frozen three-axis geometry (window + per-item rects + scroll offset).
    pub axis_result: &'a AxisLayoutResult,
    /// Candidate strings in the same order as `axis_result.items`.
    pub candidates: &'a [CandidateRenderData],
    /// Resolved colors + selection inflate + corner radius.
    pub theme: &'a RenderTheme,
    /// Font sizes / gaps / preedit row height.
    pub geometry: &'a RenderGeometry,
    /// Candidate font family selected by the resolved Config snapshot.
    pub font_family: &'a str,
    /// Preedit text drawn above the candidate rows when present.
    pub preedit: Option<&'a str>,
    /// Logical→physical scale (1.0 at 96 DPI).
    pub dpi_scale: f32,
    /// When set, the preedit row also gets `preedit_background` (legacy
    /// high-contrast surface); otherwise only text + divider are painted.
    pub high_contrast: bool,
    /// Highlighted candidate index into `candidates`/`axis_result.items`.
    /// `None` or out of range paints no selection.
    pub selected: Option<usize>,
    /// Candidate under the mouse pointer, painted as a faint selection.
    /// Ignored in high contrast and when it is the selected candidate.
    pub hovered: Option<usize>,
    /// Page arrows in window coordinates, and the one under the mouse pointer.
    pub pager: Option<Pager>,
    pub pager_hovered: Option<PageTurn>,
}

/// A complete candidate-window bitmap in BGRA row-major order, window-local.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RenderWindowOutput {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// `width * 4` (BGRA, tightly packed rows).
    pub stride: u32,
}

thread_local! {
    static PAINT_ENGINE: std::cell::RefCell<Option<DWriteEngine>> =
        const { std::cell::RefCell::new(None) };
}

type MeasuredTexts = Vec<(String, (f32, f32))>;

#[derive(Default)]
struct TextMeasurementCache {
    // DirectWrite layout creation is the expensive part of a paint. Keep a
    // tiny per-frame cache keyed by normalized font size; the active render
    // has one family/style, so the text is the remaining key.
    by_size: HashMap<u32, MeasuredTexts>,
}

impl TextMeasurementCache {
    fn measure(
        &mut self,
        canvas: &mut SkiaCanvas<'_>,
        family: &str,
        value: &str,
        size: f32,
    ) -> (f32, f32) {
        let size = size.max(1.0);
        let bucket = self.by_size.entry(size.to_bits()).or_default();
        if let Some((_, measured)) = bucket.iter().find(|(cached, _)| cached == value) {
            return *measured;
        }
        let style = text_style(family, size);
        let measured = canvas.measure_text(value, &style);
        let measured = (measured.w.max(0) as f32, measured.h.max(0) as f32);
        bucket.push((value.to_owned(), measured));
        measured
    }
}

#[cfg(test)]
impl RenderWindowOutput {
    /// BGRA pixel at `(x, y)` or `None` when out of bounds.
    pub(crate) fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let start = (y * self.stride + x * 4) as usize;
        self.pixels
            .get(start..start + 4)
            .map(|p| [p[0], p[1], p[2], p[3]])
    }
}

/// Render the complete candidate-window bitmap described by `input`.
///
/// The bitmap covers `axis_result.window` with a window-local origin (the
/// caller blits it at the window's work-area position). Items whose rect does
/// not intersect the window are skipped. Degenerate (zero-area) windows yield
/// an empty output so callers treat "nothing to paint" uniformly.
#[must_use]
pub(crate) fn render_candidate_window(input: &RenderWindowInput<'_>) -> RenderWindowOutput {
    let axis = input.axis_result;
    let (window_w, window_h, width, height) = render_pixel_extent(
        axis,
        input.preedit,
        input.geometry.preedit_height,
        input.dpi_scale,
    );
    if width == 0 || height == 0 {
        return RenderWindowOutput {
            pixels: Vec::new(),
            width,
            height,
            stride: 0,
        };
    }
    let stride = width.saturating_mul(4);
    let Some(mut pixmap) = Pixmap::new(width, height) else {
        return RenderWindowOutput {
            pixels: Vec::new(),
            width,
            height,
            stride,
        };
    };
    let scale = input.dpi_scale.clamp(0.25, 8.0);
    // Reuse one engine per thread so its font and measurement caches survive
    // from one paint to the next.
    let mut engine = PAINT_ENGINE
        .with(|slot| slot.borrow_mut().take())
        .unwrap_or_default();
    engine.set_scale(scale);
    let mut canvas = SkiaCanvas::with_text(&mut pixmap, &mut engine, scale);
    let mut measurement_cache = TextMeasurementCache::default();

    // 1. Background.
    canvas.fill_rect(
        0.0,
        0.0,
        window_w,
        window_h,
        &WindPaint::fill(input.theme.background.wind()),
    );

    // 2. Preedit row (text + divider; high-contrast fills the row background).
    let preedit_offset = if let Some(preedit) = input.preedit.filter(|text| !text.is_empty()) {
        let row_height = input.geometry.preedit_height.max(8.0).min(window_h);
        draw_preedit(&mut canvas, input, window_w, window_h, preedit);
        row_height
    } else {
        0.0
    };

    // 3. Selection rect under the selected row's text.
    // When preedit is present, offset all candidate rows below the preedit panel.
    let y_offset = preedit_offset;
    let scroll_label_slot_width = if input.geometry.scroll_mode {
        horizontal_scroll_label_slot_width(input.candidates, |value| {
            measurement_cache
                .measure(
                    &mut canvas,
                    input.font_family,
                    value,
                    input.geometry.label_font_size,
                )
                .0
        })
    } else {
        0.0
    };
    let horizontal_inputs: Vec<_> = input
        .candidates
        .iter()
        .map(|candidate| HorizontalColumnInput {
            label: &candidate.label,
            reserved_label: &candidate.reserved_label,
            text: &candidate.text,
            comment: &candidate.comment,
        })
        .collect();
    let horizontal_budget = horizontal_available_width(
        input.geometry.max_width,
        input.geometry.window_padding_x,
        input.geometry.item_padding_x,
        input.geometry.scroll_mode,
    );
    let horizontal_anchors = horizontal_candidate_anchors(
        &horizontal_inputs,
        input.geometry.anchor_stride,
        scroll_label_slot_width,
        horizontal_budget,
        input.geometry.label_gap,
        input.geometry.label_font_size,
        input.geometry.font_size,
        input.geometry.comment_font_size,
        |value, size| measurement_cache.measure(&mut canvas, input.font_family, value, size),
    );
    if let Some(hovered) = input
        .hovered
        .filter(|hovered| !input.high_contrast && input.selected != Some(*hovered))
    {
        if let Some(item) = axis.items.get(hovered).filter(|item| item.visible) {
            let color = input.theme.hover_background.unwrap_or(RenderColor {
                alpha: HOVER_ALPHA,
                ..input.theme.selected_background
            });
            draw_selection(
                &mut canvas,
                input,
                window_w,
                window_h,
                item,
                y_offset,
                color,
            );
        }
    }
    if let Some(selected) = input.selected {
        if let Some(item) = axis.items.get(selected).filter(|item| item.visible) {
            let color = input.theme.selected_background;
            draw_selection(
                &mut canvas,
                input,
                window_w,
                window_h,
                item,
                y_offset,
                color,
            );
            if let Some(mark) = input.theme.selected_mark {
                draw_selection_mark(&mut canvas, input, window_h, item, y_offset, mark);
            }
        }
    }

    // 4. Candidate rows.
    for (index, item) in axis.items.iter().enumerate() {
        if !item.visible {
            continue;
        }
        let item_left = item.rect.left - axis.window.left;
        let item_top = item.rect.top - axis.window.top + y_offset;
        let item_right = item.rect.right - axis.window.left;
        let item_bottom = item.rect.bottom - axis.window.top + y_offset;
        if item_right <= 0.0 || item_left >= window_w || item_bottom <= 0.0 || item_top >= window_h
        {
            continue;
        }
        let Some(candidate) = input.candidates.get(index) else {
            continue;
        };
        let selected = input.selected == Some(index);
        if item.writing == WritingMode::Horizontal {
            draw_candidate_horizontal(
                &mut canvas,
                input,
                window_w,
                window_h,
                item,
                candidate,
                selected,
                y_offset,
                horizontal_anchors[index],
                &mut measurement_cache,
            );
        } else {
            draw_candidate_vertical(
                &mut canvas,
                input,
                window_w,
                window_h,
                item,
                candidate,
                selected,
                y_offset,
            );
        }
    }

    draw_pager(&mut canvas, input);

    // 5. Scrollbar (right edge) when the content overflows its viewport.
    draw_scrollbar(&mut canvas, input, window_w, window_h, y_offset, axis);

    // 6. Outer rounded border.
    draw_border(&mut canvas, input, window_w, window_h);

    drop(canvas);
    PAINT_ENGINE.with(|slot| *slot.borrow_mut() = Some(engine));
    let mut pixels = pixmap_to_bgra(&pixmap);
    shape_panel_alpha(
        &mut pixels,
        width,
        height,
        input.theme.corner_radius * scale,
    );
    RenderWindowOutput {
        pixels,
        width,
        height,
        stride,
    }
}

/// Return the exact logical and physical bitmap extent used by the renderer.
/// The ABI uses this for its size query so a query never performs a paint.
pub(crate) fn render_pixel_extent(
    axis: &AxisLayoutResult,
    preedit: Option<&str>,
    preedit_height: f32,
    dpi_scale: f32,
) -> (f32, f32, u32, u32) {
    let window_w = (axis.window.right - axis.window.left).ceil().max(0.0);
    let mut window_h = (axis.window.bottom - axis.window.top).ceil().max(0.0);
    if preedit.is_some_and(|text| !text.is_empty()) {
        window_h += preedit_height.max(8.0);
    }
    if window_w < 1.0 || window_h < 1.0 {
        return (window_w, window_h, window_w as u32, window_h as u32);
    }
    let scale = dpi_scale.clamp(0.25, 8.0);
    (
        window_w,
        window_h,
        (window_w * scale).ceil() as u32,
        (window_h * scale).ceil() as u32,
    )
}

/// tiny-skia stores premultiplied RGBA; the C++ blit / GDI
/// `SetDIBitsToDevice` / tests consume straight BGRA.
fn pixmap_to_bgra(pixmap: &Pixmap) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixmap.data().len());
    for pixel in pixmap.data().as_chunks::<4>().0 {
        let alpha = pixel[3];
        let un = |channel: u8| {
            if alpha == 0 {
                0
            } else {
                ((channel as u32 * 255) / alpha as u32).min(255) as u8
            }
        };
        out.extend_from_slice(&[un(pixel[2]), un(pixel[1]), un(pixel[0]), alpha]);
    }
    out
}

/// Shared vertical glyph-row advance, expressed as a ratio of the candidate
/// font size. The measure loop and the vertical renderer must use this exact
/// step so the measured column height always covers every drawn glyph.
pub(crate) const VERTICAL_GLYPH_STEP_RATIO: f32 = 1.6;

/// Splits `text` into the clusters the vertical renderer stacks one per row.
/// A new cluster starts at every char that is not a continuation: combining
/// marks, variation selectors, skin-tone modifiers, the keycap, ZWJ (and the
/// char right after it) all attach to the previous cluster; regional-indicator
/// flags pair two at a time. This keeps an emoji or flag on one row without a
/// Unicode segmentation dependency.
pub(crate) fn grapheme_clusters(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    fn is_extend(ch: char) -> bool {
        matches!(
            ch,
            '\u{20E3}' // keycap (also inside the combining range below)
                | '\u{0300}'..='\u{036F}'
                | '\u{1AB0}'..='\u{1AFF}'
                | '\u{20D0}'..='\u{20FF}'
                | '\u{FE20}'..='\u{FE2F}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{E0100}'..='\u{E01EF}'
                | '\u{1F3FB}'..='\u{1F3FF}'
        )
    }
    fn is_regional(ch: char) -> bool {
        ('\u{1F1E6}'..='\u{1F1FF}').contains(&ch)
    }

    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut clusters = Vec::new();
    let mut start = 0usize;
    let mut regional_run = 0usize;
    for i in 0..chars.len() {
        let (byte, ch) = chars[i];
        let new_cluster = i != 0
            && !(is_extend(ch)
                || ch == '\u{200D}'
                || chars[i - 1].1 == '\u{200D}'
                || (is_regional(chars[i - 1].1) && is_regional(ch) && regional_run % 2 == 1));
        if is_regional(ch) {
            regional_run = if i > 0 && is_regional(chars[i - 1].1) {
                regional_run + 1
            } else {
                1
            };
        } else {
            regional_run = 0;
        }
        if new_cluster {
            clusters.push(&text[start..byte]);
            start = byte;
        }
    }
    clusters.push(&text[start..]);
    clusters
}

fn text_style<'a>(family: &'a str, size: f32) -> WindTextStyle<'a> {
    WindTextStyle {
        family: (!family.trim().is_empty()).then_some(family),
        size: size.max(1.0),
        weight: 400,
        italic: false,
        line_height: None,
    }
}

/// Font family used when the configured candidate families name nothing
/// installed on this machine.
pub(crate) const DEFAULT_CANDIDATE_FAMILY: &str = "Microsoft YaHei UI";

/// Picks the candidate font from a configured family list: the first entry
/// installed here, skipping the `system` / `inherit` keywords, else the
/// default family. Measurement and paint must both use the result.
#[must_use]
pub fn resolve_candidate_family(families: &[String]) -> String {
    families
        .iter()
        .map(|family| family.trim())
        .filter(|family| {
            !family.is_empty()
                && !family.eq_ignore_ascii_case("system")
                && !family.eq_ignore_ascii_case("inherit")
        })
        .find(|family| windui::text::family_available(family))
        .unwrap_or(DEFAULT_CANDIDATE_FAMILY)
        .to_owned()
}

/// Owns the windui DirectWrite engine for host-side text measurement.
pub struct MeasureEngine {
    // DWriteEngine keeps its own bounded measurement cache.
    engine: DWriteEngine,
    family: String,
}

impl MeasureEngine {
    #[must_use]
    pub fn new() -> Self {
        Self {
            engine: DWriteEngine::new(),
            family: DEFAULT_CANDIDATE_FAMILY.to_owned(),
        }
    }

    /// Sets the family `measure` uses; paint must draw with the same one.
    pub fn set_family(&mut self, family: &str) {
        if self.family != family {
            family.clone_into(&mut self.family);
        }
    }

    #[must_use]
    pub fn family(&self) -> &str {
        &self.family
    }

    /// Logical-DIP width/height of a single-line UTF-8 run.
    #[must_use]
    pub(crate) fn measure(&mut self, text: &str, font_size: f32, dpi_scale: f32) -> (f32, f32) {
        self.engine.set_scale(dpi_scale);
        let style = text_style(&self.family, font_size.max(1.0));
        let size = TextEngine::measure(&mut self.engine, text, &style, None);
        (size.w as f32, size.h as f32)
    }
}

impl Default for MeasureEngine {
    fn default() -> Self {
        Self::new()
    }
}

/// Logical float rect → windui i32 rect (floor/ceil so the clip fully covers).
fn windui_text_rect(rect: Rect) -> WindRect {
    let x = rect.left.floor() as i32;
    let y = rect.top.floor() as i32;
    let right = rect.right.ceil() as i32;
    let bottom = rect.bottom.ceil() as i32;
    WindRect::new(x, y, (right - x).max(1), (bottom - y).max(1))
}

mod horizontal_layout;
pub(crate) use horizontal_layout::*;
mod drawing;
use drawing::*;

#[cfg(all(test, windows))]
#[path = "renderer_tests.rs"]
mod tests;

#[cfg(all(test, windows))]
#[path = "renderer/pager_tests.rs"]
mod pager_tests;
