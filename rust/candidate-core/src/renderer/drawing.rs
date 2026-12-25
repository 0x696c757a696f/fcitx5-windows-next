#![forbid(unsafe_code)]

//! Draws the parts of the panel: preedit, selection, candidates, scroll bar, border and text.

use super::*;

pub(super) fn draw_preedit(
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

pub(super) fn draw_selection(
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

/// The accent bar some themes put at the leading edge of the selected candidate. It is sized
/// from the candidate font so it scales with the text, and sits on the selection's edge.
pub(super) fn draw_selection_mark(
    canvas: &mut SkiaCanvas<'_>,
    input: &RenderWindowInput<'_>,
    window_h: f32,
    item: &AxisLayoutItem,
    y_offset: f32,
    color: RenderColor,
) {
    let origin = &input.axis_result.window;
    let width = (input.geometry.font_size * SELECTION_MARK_WIDTH_RATIO).max(2.0);
    let top = item.rect.top - origin.top + y_offset;
    let bottom = (item.rect.bottom - origin.top + y_offset).min(window_h);
    let height = ((bottom - top) * SELECTION_MARK_HEIGHT_RATIO).max(width);
    let x = (item.rect.left - origin.left - input.theme.selection_inflate_x.max(0.0)).max(0.0);
    let y = top + (bottom - top - height) / 2.0;
    if height > 0.0 && y >= 0.0 {
        canvas.fill_round_rect(
            x,
            y,
            width,
            height,
            width / 2.0,
            &WindPaint::fill(color.wind()),
        );
    }
}

/// Mark width relative to the candidate font size: 3 px beside 16 px text.
const SELECTION_MARK_WIDTH_RATIO: f32 = 0.1875;
/// Mark height relative to the selected row.
const SELECTION_MARK_HEIGHT_RATIO: f32 = 0.5;

/// Hover fill: the selection color at about 14% so it reads as a hint, not
/// as a second selection.
pub(super) const HOVER_ALPHA: u8 = 36;
/// Share of the label color an arrow keeps when it has no page to turn to.
const PAGER_DISABLED_ALPHA: f32 = 0.35;

/// The selection sits inside the rounded window, so its corners stay
/// concentric with the window's: radius = window radius - the inset between
/// the window edge and the selection. Every candidate uses the same inset, so
/// all selections share one radius.
pub(super) fn selection_corner_radius(
    input: &RenderWindowInput<'_>,
    width: f32,
    height: f32,
) -> f32 {
    let geometry = input.geometry;
    let theme = input.theme;
    // An item's rect already includes its own padding, so the selection stops this far from
    // the window edge.
    let inset_x = geometry.window_padding_x - theme.selection_inflate_x;
    let inset_y = geometry.window_padding_y - theme.selection_inflate_y;
    nested_corner_radius(theme.corner_radius, inset_x.min(inset_y)).min(width.min(height) / 2.0)
}

pub(super) fn draw_candidate_horizontal(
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

pub(super) fn horizontal_segment_rect(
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

/// Vertical writing modes: the windui DWrite engine has no vertical text
/// flow, so each glyph is typeset horizontally, one glyph per row, top →
/// bottom, centered in the column cell (CJK reads as a vertical column of
/// upright glyphs). This mirrors the frozen `render_vertical_text`
/// interim rendering note (per-glyph vertical glyph drawing stays a later
/// renderer slice; the label draws once above the glyph stack).
pub(super) fn draw_candidate_vertical(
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

/// The page arrows: two chevrons in the label color. One that cannot turn the page is faint,
/// and the one under the pointer gets the hover tint a candidate gets.
pub(super) fn draw_pager(canvas: &mut SkiaCanvas<'_>, input: &RenderWindowInput<'_>) {
    let Some(pager) = input.pager else {
        return;
    };
    let buttons = [
        (PageTurn::Previous, pager.previous, pager.has_previous, -1.0),
        (PageTurn::Next, pager.next, pager.has_next, 1.0),
    ];
    for (turn, rect, enabled, direction) in buttons {
        let side = (rect.right - rect.left).min(rect.bottom - rect.top);
        if side <= 0.0 {
            continue;
        }
        if enabled && input.pager_hovered == Some(turn) && !input.high_contrast {
            let color = input.theme.hover_background.unwrap_or(RenderColor {
                alpha: HOVER_ALPHA,
                ..input.theme.selected_background
            });
            canvas.fill_round_rect(
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                (side * 0.2).min(input.theme.corner_radius.max(0.0)),
                &WindPaint::fill(color.wind()),
            );
        }
        let mut color = input.theme.label.wind();
        if !enabled {
            color.a = (f32::from(color.a) * PAGER_DISABLED_ALPHA) as u8;
        }
        let center_x = (rect.left + rect.right) * 0.5;
        let center_y = (rect.top + rect.bottom) * 0.5;
        // The chevron is twice as long as it is deep, and points along `direction`.
        let reach = side * 0.22;
        let depth = reach * 0.5 * direction;
        let points = if pager.vertical {
            [
                (center_x - reach, center_y - depth),
                (center_x, center_y + depth),
                (center_x + reach, center_y - depth),
            ]
        } else {
            [
                (center_x - depth, center_y - reach),
                (center_x + depth, center_y),
                (center_x - depth, center_y + reach),
            ]
        };
        canvas.draw_polyline(&points, (side / 12.0).max(1.0), &WindPaint::fill(color));
    }
}

/// Scrollbar: a 4px rounded bar along the scrolling axis, drawn whenever the
/// viewport is active (`viewport_offset` is set) and the content overflows
/// that axis, including at offset 0. A vertical scroll puts it on the right
/// edge, from `item_padding_y` to `height - item_padding_y`; a horizontal
/// scroll puts it on the bottom edge, from `item_padding_x` to
/// `width - item_padding_x`. Thumb length ∝ viewport extent / content extent
/// (min 18px), position ∝ the applied offset / total scrollable extent.
pub(super) fn draw_scrollbar(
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

pub(super) fn draw_border(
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
pub(super) fn shape_panel_alpha(pixels: &mut [u8], width: u32, height: u32, radius: f32) {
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
pub(super) fn draw_text_clipped(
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
