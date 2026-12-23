#![forbid(unsafe_code)]

//! Where the columns of a horizontal candidate row start.

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum HorizontalSegment {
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
    pub(super) label_width: f32,
    pub(super) text_width: f32,
    pub(super) comment_width: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct HorizontalRunPlan {
    pub lines: Vec<HorizontalRunLine>,
    pub width: f32,
    pub height: f32,
    pub anchors: HorizontalColumnAnchors,
}

pub(super) fn line_with_anchors(anchors: HorizontalColumnAnchors) -> HorizontalRunLine {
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

pub(super) fn horizontal_scroll_label_slot_width<F>(
    candidates: &[CandidateRenderData],
    mut measure: F,
) -> f32
where
    F: FnMut(&str) -> f32,
{
    candidates
        .iter()
        .map(|candidate| measure(&candidate.reserved_label).max(0.0))
        .fold(0.0, f32::max)
}
