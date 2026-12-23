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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HorizontalSegment {
    Label,
    Text,
    Comment,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct HorizontalColumnInput<'a> {
    pub label: &'a str,
    pub reserved_label: &'a str,
    pub text: &'a str,
    pub comment: &'a str,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct HorizontalColumnAnchors {
    pub label_x: f32,
    pub text_x: f32,
    pub comment_x: f32,
    pub label_width: f32,
    pub text_width: f32,
    pub comment_width: f32,
    /// Effective content width required to keep every non-empty segment on
    /// one row with distinct columns. A configured max width below this
    /// minimum is expanded by the owning window layout rather than turning
    /// the candidate into a vertical stack.
    pub effective_width: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct HorizontalRunLine {
    pub label: String,
    pub text: String,
    pub comment: String,
    pub width: f32,
    pub height: f32,
    pub label_x: f32,
    pub text_x: f32,
    pub comment_x: f32,
    /// Stable label-column width used before candidate text.
    pub label_slot_width: f32,
    label_width: f32,
    text_width: f32,
    comment_width: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct HorizontalRunPlan {
    pub lines: Vec<HorizontalRunLine>,
    pub width: f32,
    pub height: f32,
    pub anchors: HorizontalColumnAnchors,
}

fn line_with_anchors(anchors: HorizontalColumnAnchors) -> HorizontalRunLine {
    HorizontalRunLine {
        label_x: anchors.label_x,
        text_x: anchors.text_x,
        comment_x: anchors.comment_x,
        label_slot_width: anchors.label_width,
        ..HorizontalRunLine::default()
    }
}

/// Return the raw candidate-content budget shared by measurement and paint.
/// `horizontal_column_anchors` consumes the two inter-column gaps from this
/// value; callers must not pass an already measured item width here.
pub(crate) fn horizontal_available_width(
    max_width: f32,
    window_padding_x: f32,
    item_padding_x: f32,
    scroll_mode: bool,
) -> f32 {
    if scroll_mode || !max_width.is_finite() || max_width <= 0.0 {
        return f32::INFINITY;
    }
    (max_width.max(1.0) - window_padding_x.max(0.0) * 2.0 - item_padding_x.max(0.0) * 2.0).max(1.0)
}

/// Compute one set of columns for the entire visible candidate set.
///
/// The returned x values are relative to the candidate content origin. When
/// a finite budget is too small, `effective_width` expands to the minimum
/// viable one-row window; every segment keeps its x anchor and wrapping
/// remains grapheme-safe.
pub(crate) fn horizontal_column_anchors<F>(
    candidates: &[HorizontalColumnInput<'_>],
    reserved_label_width: f32,
    max_width: f32,
    label_gap: f32,
    label_font_size: f32,
    text_font_size: f32,
    comment_font_size: f32,
    mut measure: F,
) -> HorizontalColumnAnchors
where
    F: FnMut(&str, f32) -> (f32, f32),
{
    // Size each slot exactly as the run plan fills it: one grapheme cluster
    // at a time. Measurements are whole pixels, so a cluster sum can exceed
    // the whole-string width and would otherwise wrap the last glyph.
    let mut cluster_sum = |value: &str, font_size: f32| -> f32 {
        grapheme_clusters(value)
            .into_iter()
            .map(|cluster| measure(cluster, font_size).0.max(0.0))
            .sum()
    };
    let mut label_width = reserved_label_width.max(0.0);
    let mut text_width = 0.0_f32;
    let mut comment_width = 0.0_f32;
    for candidate in candidates {
        label_width = label_width
            .max(cluster_sum(candidate.label, label_font_size))
            .max(cluster_sum(candidate.reserved_label, label_font_size));
        text_width = text_width.max(cluster_sum(candidate.text, text_font_size));
        comment_width = comment_width.max(cluster_sum(candidate.comment, comment_font_size));
    }
    let gap = label_gap.max(0.0);
    let required_text_width = candidates
        .iter()
        .filter(|candidate| !candidate.text.is_empty())
        .flat_map(|candidate| grapheme_clusters(candidate.text))
        .map(|cluster| measure(cluster, text_font_size).0.max(0.0))
        .reduce(f32::max)
        .unwrap_or(0.0);
    let required_comment_width = candidates
        .iter()
        .filter(|candidate| !candidate.comment.is_empty())
        .flat_map(|candidate| grapheme_clusters(candidate.comment))
        .map(|cluster| measure(cluster, comment_font_size).0.max(0.0))
        .reduce(f32::max)
        .unwrap_or(0.0);
    let effective_width = if max_width.is_finite() {
        // Preserve a single-row column model. If the configured width cannot
        // fit the first grapheme of each populated column, the window must
        // grow to this minimum; stacking segments would change their shared
        // baseline and make the candidate internally inconsistent.
        max_width
            .max(1.0)
            .max(label_width + required_text_width + required_comment_width + gap * 2.0)
    } else {
        f32::INFINITY
    };
    if effective_width.is_finite() {
        let content_budget = (effective_width - gap * 2.0).max(1.0);
        label_width = label_width.min(content_budget);
        let available_after_label = (content_budget - label_width).max(0.0);
        if required_text_width > 0.0 && required_comment_width > 0.0 {
            text_width = text_width
                .min((available_after_label - required_comment_width).max(required_text_width))
                .max(required_text_width);
            comment_width = comment_width
                .min((available_after_label - text_width).max(required_comment_width))
                .max(required_comment_width);
        } else if required_text_width > 0.0 {
            text_width = text_width
                .min(available_after_label)
                .max(required_text_width);
            comment_width = 0.0;
        } else if required_comment_width > 0.0 {
            comment_width = comment_width
                .min(available_after_label)
                .max(required_comment_width);
            text_width = 0.0;
        } else {
            text_width = text_width.min(available_after_label);
            comment_width = comment_width.min((available_after_label - text_width).max(0.0));
        }
    }
    let text_x = label_width + gap;
    let comment_x = text_x + text_width + gap;
    HorizontalColumnAnchors {
        label_x: 0.0,
        text_x,
        comment_x,
        label_width,
        text_width,
        comment_width,
        effective_width,
    }
}

/// Anchors for every candidate, in candidate order. Candidates
/// `anchor_stride` positions apart share label/text/comment columns: 1 for a
/// list where every candidate sits under the previous one, the column count
/// of a matrix so cells align within their grid column only, and 0 for a
/// single row where each candidate keeps its own natural spacing.
#[allow(clippy::too_many_arguments)]
pub(crate) fn horizontal_candidate_anchors<F>(
    candidates: &[HorizontalColumnInput<'_>],
    anchor_stride: usize,
    reserved_label_width: f32,
    max_width: f32,
    label_gap: f32,
    label_font_size: f32,
    text_font_size: f32,
    comment_font_size: f32,
    mut measure: F,
) -> Vec<HorizontalColumnAnchors>
where
    F: FnMut(&str, f32) -> (f32, f32),
{
    let mut anchors_for = |group: &[HorizontalColumnInput<'_>]| {
        horizontal_column_anchors(
            group,
            reserved_label_width,
            max_width,
            label_gap,
            label_font_size,
            text_font_size,
            comment_font_size,
            &mut measure,
        )
    };
    if anchor_stride == 1 {
        return vec![anchors_for(candidates); candidates.len()];
    }
    let stride = if anchor_stride == 0 {
        candidates.len().max(1)
    } else {
        anchor_stride
    };
    let per_column: Vec<_> = (0..stride.min(candidates.len()))
        .map(|column| {
            let group: Vec<_> = candidates
                .iter()
                .skip(column)
                .step_by(stride)
                .copied()
                .collect();
            anchors_for(&group)
        })
        .collect();
    (0..candidates.len())
        .map(|index| per_column[index % stride])
        .collect()
}

/// Make the exact horizontal lines used by both measurement and painting.
/// Breaks happen only between the repository's grapheme clusters, so a long
/// candidate or comment grows vertically instead of being silently dropped.
#[cfg(test)]
pub(crate) fn horizontal_run_plan<F>(
    label: &str,
    reserved_label_width: f32,
    text: &str,
    comment: &str,
    max_width: f32,
    label_gap: f32,
    label_font_size: f32,
    text_font_size: f32,
    comment_font_size: f32,
    mut measure: F,
) -> HorizontalRunPlan
where
    F: FnMut(&str, f32) -> (f32, f32),
{
    let candidate = [HorizontalColumnInput {
        label,
        reserved_label: "",
        text,
        comment,
    }];
    let anchors = horizontal_column_anchors(
        &candidate,
        reserved_label_width,
        max_width,
        label_gap,
        label_font_size,
        text_font_size,
        comment_font_size,
        &mut measure,
    );
    horizontal_run_plan_with_anchors(
        label,
        text,
        comment,
        max_width,
        label_gap,
        label_font_size,
        text_font_size,
        comment_font_size,
        anchors,
        measure,
    )
}

pub(crate) fn horizontal_run_plan_with_anchors<F>(
    label: &str,
    text: &str,
    comment: &str,
    max_width: f32,
    _label_gap: f32,
    label_font_size: f32,
    text_font_size: f32,
    comment_font_size: f32,
    anchors: HorizontalColumnAnchors,
    mut measure: F,
) -> HorizontalRunPlan
where
    F: FnMut(&str, f32) -> (f32, f32),
{
    let budget = if anchors.effective_width.is_finite() {
        max_width.max(anchors.effective_width).max(1.0)
    } else if max_width.is_finite() {
        max_width.max(1.0)
    } else {
        f32::INFINITY
    };
    let mut lines = Vec::new();
    let mut line = line_with_anchors(anchors);

    let push_cluster = |line: &mut HorizontalRunLine,
                        segment: HorizontalSegment,
                        cluster: &str,
                        font_size: f32,
                        measure: &mut F|
     -> bool {
        let (cluster_width, cluster_height) = measure(cluster, font_size);
        let cluster_width = cluster_width.max(0.0);
        let (segment_x, segment_width, segment_capacity) = match segment {
            HorizontalSegment::Label => {
                (anchors.label_x, &mut line.label_width, anchors.label_width)
            }
            HorizontalSegment::Text => (anchors.text_x, &mut line.text_width, anchors.text_width),
            HorizontalSegment::Comment => (
                anchors.comment_x,
                &mut line.comment_width,
                anchors.comment_width,
            ),
        };
        let right = segment_x + *segment_width + cluster_width;
        let first_cluster = line.width <= f32::EPSILON && *segment_width <= f32::EPSILON;
        let fits_slot = *segment_width + cluster_width <= segment_capacity + 0.001;
        if right > budget + 0.001 {
            return false;
        }
        if !fits_slot && !(first_cluster && right <= budget) {
            return false;
        }
        let target = match segment {
            HorizontalSegment::Label => &mut line.label,
            HorizontalSegment::Text => &mut line.text,
            HorizontalSegment::Comment => &mut line.comment,
        };
        target.push_str(cluster);
        *segment_width += cluster_width;
        line.width = line.width.max(right);
        line.height = line.height.max(cluster_height);
        true
    };

    for (segment, value, font_size) in [
        (HorizontalSegment::Label, label, label_font_size),
        (HorizontalSegment::Text, text, text_font_size),
        (HorizontalSegment::Comment, comment, comment_font_size),
    ] {
        let clusters = grapheme_clusters(value);
        if clusters.is_empty() {
            continue;
        }
        for cluster in clusters {
            if !push_cluster(&mut line, segment, cluster, font_size, &mut measure) {
                if line.width > 0.0 {
                    lines.push(line);
                    line = line_with_anchors(anchors);
                }
                // The effective inline width reserves the first grapheme of
                // every populated column, so retrying on a fresh line keeps
                // the same x anchor without dropping or overflowing it.
                let pushed = push_cluster(&mut line, segment, cluster, font_size, &mut measure);
                debug_assert!(
                    pushed,
                    "inline fallback overflow: segment={segment:?} cluster={cluster:?} anchors={anchors:?} budget={budget}"
                );
            }
        }
    }
    if line.width > 0.0 {
        lines.push(line);
    }
    let width = lines.iter().map(|line| line.width).fold(0.0, f32::max);
    let height = lines.iter().map(|line| line.height).sum();
    HorizontalRunPlan {
        lines,
        width,
        height,
        anchors,
    }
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

fn draw_preedit(
    canvas: &mut SkiaCanvas<'_>,
    input: &RenderWindowInput<'_>,
    window_w: f32,
    window_h: f32,
    preedit: &str,
) {
    let geometry = input.geometry;
    let row_height = geometry.preedit_height.max(8.0).min(window_h);
    if input.high_contrast {
        canvas.fill_rect(
            0.0,
            0.0,
            window_w,
            row_height,
            &WindPaint::fill(input.theme.preedit_background.wind()),
        );
    }
    draw_text_clipped(
        canvas,
        preedit,
        Rect {
            left: geometry.item_padding_x,
            top: 0.0,
            right: window_w - geometry.item_padding_x,
            bottom: row_height,
        },
        input.theme.preedit_text.wind(),
        WindAlign::Start,
        &text_style(input.font_family, geometry.font_size),
    );
    // Divider at the bottom of the preedit row (semi-transparent border).
    let divider_y = (row_height - 1.0).max(0.0);
    let mut border = input.theme.border.wind();
    border.a = 115;
    canvas.fill_rect(0.0, divider_y, window_w, 1.0, &WindPaint::fill(border));
}

fn draw_selection(
    canvas: &mut SkiaCanvas<'_>,
    input: &RenderWindowInput<'_>,
    window_w: f32,
    window_h: f32,
    item: &AxisLayoutItem,
    y_offset: f32,
    color: RenderColor,
) {
    let origin = &input.axis_result.window;
    let inflate_x = input.theme.selection_inflate_x.max(0.0);
    let inflate_y = input.theme.selection_inflate_y.max(0.0);
    let x = (item.rect.left - origin.left - inflate_x).max(0.0);
    let y = (item.rect.top - origin.top - inflate_y + y_offset).max(0.0);
    let right = (item.rect.right - origin.left + inflate_x).min(window_w);
    let bottom = (item.rect.bottom - origin.top + inflate_y + y_offset).min(window_h);
    let w = (right - x).max(0.0);
    let h = (bottom - y).max(0.0);
    if w > 0.0 && h > 0.0 {
        canvas.fill_round_rect(
            x,
            y,
            w,
            h,
            selection_corner_radius(input, w, h),
            &WindPaint::fill(color.wind()),
        );
    }
}

/// Hover fill: the selection color at about 14% so it reads as a hint, not
/// as a second selection.
const HOVER_ALPHA: u8 = 36;

/// The selection sits inside the rounded window, so its corners stay
/// concentric with the window's: radius = window radius - the inset between
/// the window edge and the selection. Every candidate uses the same inset, so
/// all selections share one radius.
fn selection_corner_radius(input: &RenderWindowInput<'_>, width: f32, height: f32) -> f32 {
    let geometry = input.geometry;
    let theme = input.theme;
    let inset_x = geometry.window_padding_x + geometry.item_padding_x - theme.selection_inflate_x;
    let inset_y = geometry.window_padding_y + geometry.item_padding_y - theme.selection_inflate_y;
    nested_corner_radius(theme.corner_radius, inset_x.min(inset_y)).min(width.min(height) / 2.0)
}

fn draw_candidate_horizontal(
    canvas: &mut SkiaCanvas<'_>,
    input: &RenderWindowInput<'_>,
    window_w: f32,
    window_h: f32,
    item: &AxisLayoutItem,
    candidate: &CandidateRenderData,
    selected: bool,
    y_offset: f32,
    horizontal_anchors: HorizontalColumnAnchors,
    measurement_cache: &mut TextMeasurementCache,
) {
    let origin = &input.axis_result.window;
    let left = (item.rect.left - origin.left).clamp(0.0, window_w);
    let top = (item.rect.top - origin.top + y_offset).clamp(0.0, window_h);
    let right = (item.rect.right - origin.left).clamp(left, window_w);
    let bottom = (item.rect.bottom - origin.top + y_offset).clamp(top, window_h);
    let bounds = Rect {
        left,
        top,
        right,
        bottom,
    };
    let geometry = input.geometry;
    let pad_x = geometry.item_padding_x.max(0.0);
    let pad_y = geometry.item_padding_y.max(0.0);
    let label_gap = geometry.label_gap.max(0.0);
    let content_left = (bounds.left + pad_x).min(bounds.right);
    let content_right = (bounds.right - pad_x).max(content_left);
    let row_top = (bounds.top + pad_y).max(0.0);
    let row_bottom = (bounds.bottom - pad_y).max(row_top);
    let style_text = text_style(input.font_family, geometry.font_size);
    let style_label = text_style(input.font_family, geometry.label_font_size);
    let style_comment = text_style(input.font_family, geometry.comment_font_size);

    // Scrolling keeps its natural item width and viewport semantics. Paging
    // and wrapping use the visible content width, which is also the budget
    // used by measure_ffi::measure_visual_items.
    let natural_content_width = (item.rect.right - item.rect.left - pad_x * 2.0).max(1.0);
    let available_width = if geometry.scroll_mode {
        natural_content_width
    } else {
        horizontal_available_width(
            geometry.max_width,
            geometry.window_padding_x,
            geometry.item_padding_x,
            false,
        )
    };
    let plan = horizontal_run_plan_with_anchors(
        &candidate.label,
        &candidate.text,
        &candidate.comment,
        available_width,
        label_gap,
        geometry.label_font_size,
        geometry.font_size,
        geometry.comment_font_size,
        horizontal_anchors,
        |value, size| measurement_cache.measure(canvas, input.font_family, value, size),
    );
    let (text_color, label_color, comment_color) = if selected {
        (
            input.theme.selected_text.wind(),
            input.theme.selected_label.wind(),
            input.theme.selected_comment.wind(),
        )
    } else {
        (
            input.theme.text.wind(),
            input.theme.label.wind(),
            input.theme.comment_color.wind(),
        )
    };
    let mut line_top = row_top;
    for line in &plan.lines {
        if line_top >= row_bottom {
            break;
        }
        let line_height = line.height.max(1.0);
        let line_bottom = (line_top + line_height).min(row_bottom);
        let mut baseline = line_top;
        for (value, style) in [
            (&line.label, &style_label),
            (&line.text, &style_text),
            (&line.comment, &style_comment),
        ] {
            if !value.is_empty() {
                baseline = baseline.max(line_top + canvas.text_line_metrics(value, style).ascent);
            }
        }
        if line.label_slot_width > 0.0 && !line.label.is_empty() {
            let label_w = measurement_cache
                .measure(
                    canvas,
                    input.font_family,
                    &line.label,
                    geometry.label_font_size,
                )
                .0;
            let label_left = (content_left + line.label_x).min(content_right);
            let right = (label_left + label_w).min(content_right);
            if right > label_left {
                let rect = horizontal_segment_rect(
                    canvas,
                    &line.label,
                    &style_label,
                    label_left,
                    right,
                    baseline,
                    line_bottom,
                );
                draw_text_clipped(
                    canvas,
                    &line.label,
                    rect,
                    label_color,
                    WindAlign::Start,
                    &style_label,
                );
            }
        }
        if !line.text.is_empty() {
            let text_w = measurement_cache
                .measure(canvas, input.font_family, &line.text, geometry.font_size)
                .0;
            let text_left = (content_left + line.text_x).min(content_right);
            let text_right = if !line.comment.is_empty() {
                (content_left + line.comment_x - label_gap).min(content_right)
            } else {
                content_right
            };
            let right = (text_left + text_w).min(text_right.max(text_left));
            if right > text_left {
                let rect = horizontal_segment_rect(
                    canvas,
                    &line.text,
                    &style_text,
                    text_left,
                    right,
                    baseline,
                    line_bottom,
                );
                draw_text_clipped(
                    canvas,
                    &line.text,
                    rect,
                    text_color,
                    WindAlign::Start,
                    &style_text,
                );
            }
        }
        if !line.comment.is_empty() {
            let comment_left = (content_left + line.comment_x).min(content_right);
            if comment_left < content_right {
                let rect = horizontal_segment_rect(
                    canvas,
                    &line.comment,
                    &style_comment,
                    comment_left,
                    content_right,
                    baseline,
                    line_bottom,
                );
                draw_text_clipped(
                    canvas,
                    &line.comment,
                    rect,
                    comment_color,
                    WindAlign::Start,
                    &style_comment,
                );
            }
        }
        line_top += line_height;
    }
}

fn horizontal_segment_rect(
    canvas: &mut SkiaCanvas<'_>,
    text: &str,
    style: &WindTextStyle<'_>,
    left: f32,
    right: f32,
    baseline: f32,
    row_bottom: f32,
) -> Rect {
    let metrics = canvas.text_line_metrics(text, style);
    Rect {
        left,
        top: (baseline - metrics.ascent).max(0.0),
        right,
        bottom: (baseline + metrics.descent).min(row_bottom),
    }
}

fn horizontal_scroll_label_slot_width<F>(candidates: &[CandidateRenderData], mut measure: F) -> f32
where
    F: FnMut(&str) -> f32,
{
    candidates
        .iter()
        .map(|candidate| measure(&candidate.reserved_label).max(0.0))
        .fold(0.0, f32::max)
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

/// Vertical writing modes: the windui DWrite engine has no vertical text
/// flow, so each glyph is typeset horizontally, one glyph per row, top →
/// bottom, centered in the column cell (CJK reads as a vertical column of
/// upright glyphs). This mirrors the frozen `render_vertical_text`
/// interim rendering note (per-glyph vertical glyph drawing stays a later
/// renderer slice; the label draws once above the glyph stack).
fn draw_candidate_vertical(
    canvas: &mut SkiaCanvas<'_>,
    input: &RenderWindowInput<'_>,
    window_w: f32,
    window_h: f32,
    item: &AxisLayoutItem,
    candidate: &CandidateRenderData,
    selected: bool,
    y_offset: f32,
) {
    let origin = &input.axis_result.window;
    let left = (item.rect.left - origin.left).clamp(0.0, window_w);
    let top = (item.rect.top - origin.top + y_offset).clamp(0.0, window_h);
    let right = (item.rect.right - origin.left).clamp(left, window_w);
    let bottom = (item.rect.bottom - origin.top + y_offset).clamp(top, window_h);
    let geometry = input.geometry;
    let pad_x = geometry.item_padding_x.max(0.0);
    let (color, label_color) = if selected {
        (
            input.theme.selected_text.wind(),
            input.theme.selected_label.wind(),
        )
    } else {
        (input.theme.text.wind(), input.theme.label.wind())
    };
    let glyph_step = (geometry.font_size * VERTICAL_GLYPH_STEP_RATIO)
        .ceil()
        .max(1.0);
    let content_left = (left + pad_x).min(right);
    let content_right = (right - pad_x).max(content_left);
    let glyphs = grapheme_clusters(&candidate.text);
    let label_height = if candidate.label.is_empty() {
        0.0
    } else {
        geometry.font_size
    };
    let text_top = top + label_height;
    let available_text_height =
        (bottom - text_top - geometry.item_padding_y.max(0.0) * 2.0).max(glyph_step);
    let rows_per_column = (available_text_height / glyph_step).floor().max(1.0) as usize;
    let columns = glyphs.len().div_ceil(rows_per_column).max(1);
    let column_width = (content_right - content_left) / columns as f32;
    // Label draws once above the glyph stack (column head), like the frozen
    // vertical_text screenshot renderer, in the first text column.
    if !candidate.label.is_empty() {
        let first_column = if item.writing == WritingMode::VerticalRl {
            columns - 1
        } else {
            0
        };
        let label_left = content_left + first_column as f32 * column_width;
        draw_text_clipped(
            canvas,
            &candidate.label,
            Rect {
                left: label_left,
                top,
                right: if first_column + 1 == columns {
                    content_right
                } else {
                    label_left + column_width
                },
                bottom: (top + label_height).min(bottom),
            },
            label_color,
            WindAlign::Center,
            &text_style(input.font_family, geometry.label_font_size),
        );
    }
    for (index, glyph) in glyphs.into_iter().enumerate() {
        let logical_column = index / rows_per_column;
        let column = if item.writing == WritingMode::VerticalRl {
            columns - 1 - logical_column
        } else {
            logical_column
        };
        let cell_left = content_left + column as f32 * column_width;
        let cell_top = text_top + (index % rows_per_column) as f32 * glyph_step;
        draw_text_clipped(
            canvas,
            glyph,
            Rect {
                left: cell_left,
                top: cell_top,
                right: if column + 1 == columns {
                    content_right
                } else {
                    cell_left + column_width
                },
                bottom: (cell_top + glyph_step).min(bottom),
            },
            color,
            WindAlign::Center,
            &text_style(input.font_family, geometry.font_size),
        );
    }
}

/// Scrollbar: a 4px rounded bar along the scrolling axis, drawn whenever the
/// viewport is active (`viewport_offset` is set) and the content overflows
/// that axis, including at offset 0. A vertical scroll puts it on the right
/// edge, from `item_padding_y` to `height - item_padding_y`; a horizontal
/// scroll puts it on the bottom edge, from `item_padding_x` to
/// `width - item_padding_x`. Thumb length ∝ viewport extent / content extent
/// (min 18px), position ∝ the applied offset / total scrollable extent.
fn draw_scrollbar(
    canvas: &mut SkiaCanvas<'_>,
    input: &RenderWindowInput<'_>,
    window_w: f32,
    window_h: f32,
    y_offset: f32,
    axis: &AxisLayoutResult,
) {
    let geometry = input.geometry;
    let Some((dx, dy)) = axis.viewport_offset else {
        return;
    };
    // The candidates scroll below the preedit row; pick the axis the same way
    // `Host::scroll_viewport` does, so the bar shows the axis the wheel moves.
    let viewport_h = (window_h - y_offset).max(0.0);
    let vertical = axis.content_size.height > viewport_h + 0.5;
    let horizontal = !vertical && axis.content_size.width > window_w + 0.5;
    let (track_x, track_y, track_w, track_h) = if vertical {
        let pad_y = geometry.item_padding_y.max(0.0);
        (
            window_w - 6.0,
            y_offset + pad_y,
            4.0,
            (viewport_h - pad_y * 2.0).max(1.0),
        )
    } else if horizontal {
        let pad_x = geometry.item_padding_x.max(0.0);
        (
            pad_x,
            window_h - 6.0,
            (window_w - pad_x * 2.0).max(1.0),
            4.0,
        )
    } else {
        return;
    };
    let (track_len, viewport, content, offset) = if vertical {
        (track_h, viewport_h, axis.content_size.height, dy)
    } else {
        (track_w, window_w, axis.content_size.width, dx)
    };
    let scrollable = content - viewport;
    let length =
        (track_len * viewport / content.max(viewport)).clamp(18.0_f32.min(track_len), track_len);
    let thumb = (track_len - length).max(0.0) * (offset / scrollable.max(1e-3)).clamp(0.0, 1.0);
    let (thumb_x, thumb_y, thumb_w, thumb_h) = if vertical {
        (track_x, track_y + thumb, 4.0, length)
    } else {
        (track_x + thumb, track_y, length, 4.0)
    };
    let radius = 2.0;
    canvas.fill_round_rect(
        track_x,
        track_y,
        track_w,
        track_h,
        radius,
        &WindPaint::fill(input.theme.scrollbar.wind()),
    );
    canvas.fill_round_rect(
        thumb_x,
        thumb_y,
        thumb_w,
        thumb_h,
        radius,
        &WindPaint::fill(input.theme.selected_text.wind()),
    );
}

fn draw_border(
    canvas: &mut SkiaCanvas<'_>,
    input: &RenderWindowInput<'_>,
    window_w: f32,
    window_h: f32,
) {
    let width = 1.0_f32;
    if window_w > width && window_h > width {
        // The canvas insets the stroke by half its width itself, so the window
        // rectangle puts the line on the outermost pixels of all four edges.
        canvas.stroke_round_rect(
            0.0,
            0.0,
            window_w,
            window_h,
            input.theme.corner_radius.max(0.0),
            width,
            &WindPaint::fill(input.theme.border.wind()),
        );
    }
}

/// Writes the panel shape into the alpha channel of straight BGRA `pixels`:
/// opaque inside, antialiased along the rounded corners, transparent outside.
/// Colors stay as painted, so a target without alpha still gets a full frame.
fn shape_panel_alpha(pixels: &mut [u8], width: u32, height: u32, radius: f32) {
    let radius = radius.clamp(0.0, width.min(height) as f32 / 2.0);
    // Distance of a pixel center into the corner zone, 0 between the corners.
    let depth = |position: u32, extent: u32| {
        let center = position as f32 + 0.5;
        (radius - center)
            .max(center - (extent as f32 - radius))
            .max(0.0)
    };
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let index = index as u32;
        let dx = depth(index % width, width);
        let dy = depth(index / width, height);
        pixel[3] = if dx > 0.0 && dy > 0.0 {
            ((radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8
        } else {
            255
        };
    }
}

/// One clipped no-wrap text run inside `rect` (vertical centering comes from
/// the DWrite engine's block contract). `End`-aligned text is anchored so the
/// visible run ends at the rect's right edge (layout widened on the align
/// side, the frozen prototype's trick).
fn draw_text_clipped(
    canvas: &mut SkiaCanvas<'_>,
    text: &str,
    rect: Rect,
    color: WindColor,
    align: WindAlign,
    style: &WindTextStyle<'_>,
) {
    if text.is_empty() || rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    let clip = windui_text_rect(rect);
    canvas.save();
    canvas.clip_rect(clip);
    let layout = match align {
        WindAlign::End => WindRect::new(clip.right() - 8192, clip.y, 8192, clip.h),
        WindAlign::Center => WindRect::new(clip.x + clip.w / 2 - 4096, clip.y, 8192, clip.h),
        _ => WindRect::new(clip.x, clip.y, 8192, clip.h),
    };
    canvas.draw_text(text, layout, color, align, style);
    canvas.restore();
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

#[cfg(all(test, windows))]
#[path = "renderer_tests.rs"]
mod tests;
