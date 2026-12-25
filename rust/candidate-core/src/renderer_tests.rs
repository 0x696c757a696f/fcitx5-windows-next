#![forbid(unsafe_code)]

use super::*;
use crate::axis_layout::{
    layout as axis_layout, AxisLayoutInput, CandidateLayoutOptions, OverflowBehavior,
};

const WHITE: RenderColor = RenderColor::rgba(255, 255, 255, 255);
const GREEN: RenderColor = RenderColor::rgba(255, 255, 255, 255);
const GREEN_BG: RenderColor = RenderColor::rgba(5, 160, 80, 255);

pub(super) fn vertical_input(sizes: &[(f32, f32)]) -> AxisLayoutInput {
    AxisLayoutInput {
        options: CandidateLayoutOptions {
            orientation: crate::Orientation::Vertical,
            overflow: OverflowBehavior::Paging,
            writing_mode: WritingMode::Horizontal,
        },
        items: sizes
            .iter()
            .map(|(w, h)| crate::Size {
                width: *w,
                height: *h,
            })
            .collect(),
        caret: crate::Point { x: 200.0, y: 300.0 },
        caret_height: 20.0,
        work_area: crate::Rect {
            left: 0.0,
            top: 0.0,
            right: 800.0,
            bottom: 600.0,
        },
        max_width: 0.0,
        max_height: 0.0,
        padding_x: 8.0,
        padding_y: 6.0,
        row_gap: 2.0,
        column_gap: 8.0,
        page_size: 0,
        selected: 1,
        scroll_override: None,
        placement: crate::Placement::Below,
    }
}

pub(super) fn candidates() -> Vec<CandidateRenderData> {
    vec![
        CandidateRenderData {
            label: "1".to_owned(),
            reserved_label: "1".to_owned(),
            text: "你".to_owned(),
            comment: "nǐ".to_owned(),
        },
        CandidateRenderData {
            label: "2".to_owned(),
            reserved_label: "2".to_owned(),
            text: "好".to_owned(),
            comment: "hǎo".to_owned(),
        },
        CandidateRenderData {
            label: "3".to_owned(),
            reserved_label: "3".to_owned(),
            text: "汉".to_owned(),
            comment: String::new(),
        },
    ]
}

pub(super) fn geometry() -> RenderGeometry {
    RenderGeometry {
        font_size: 18.0,
        label_font_size: 16.0,
        comment_font_size: 14.0,
        label_gap: 4.0,
        item_padding_x: 8.0,
        item_padding_y: 6.0,
        preedit_height: 30.0,
        scroll_mode: false,
        max_width: 0.0,
        window_padding_x: 0.0,
        window_padding_y: 0.0,
        anchor_stride: 1,
    }
}

pub(super) fn theme() -> RenderTheme {
    RenderTheme {
        background: WHITE,
        text: RenderColor::rgba(40, 40, 40, 255),
        selected_background: GREEN_BG,
        selected_text: GREEN,
        comment_color: RenderColor::rgba(120, 120, 120, 255),
        label: RenderColor::rgba(120, 120, 120, 255),
        selected_label: GREEN,
        selected_comment: GREEN,
        border: RenderColor::rgba(215, 215, 215, 255),
        scrollbar: RenderColor::rgba(128, 128, 128, 180),
        preedit_background: WHITE,
        preedit_text: RenderColor::rgba(40, 40, 40, 255),
        hover_background: None,
        selected_mark: None,
        selection_inflate_x: 2.0,
        selection_inflate_y: 2.0,
        corner_radius: WECHAT_WINDOW_RADIUS_DIP,
    }
}

#[test]
fn default_theme_uses_project_wechat_selection_tokens() {
    let theme = RenderTheme::default();
    assert_eq!(theme.selected_background, GREEN_BG);
    assert_eq!(theme.selected_text, GREEN);
    assert_eq!(theme.corner_radius, WECHAT_WINDOW_RADIUS_DIP);
}

fn anchor_measure(value: &str, size: f32) -> (f32, f32) {
    (grapheme_clusters(value).len() as f32 * size, size)
}

#[test]
fn grid_anchors_align_within_each_grid_column_only() {
    let candidate = |text, comment| HorizontalColumnInput {
        label: "",
        reserved_label: "1.",
        text,
        comment,
    };
    // Two grid columns: column 0 holds short words, column 1 a long word
    // with a comment.
    let candidates = [
        candidate("的", ""),
        candidate("地", "de"),
        candidate("点", ""),
        candidate("的确如此", ""),
    ];
    let anchors = |anchor_stride| {
        horizontal_candidate_anchors(
            &candidates,
            anchor_stride,
            0.0,
            f32::INFINITY,
            4.0,
            15.0,
            18.0,
            14.0,
            anchor_measure,
        )
    };
    let shared = anchors(1);
    assert!(shared.windows(2).all(|pair| pair[0] == pair[1]));
    let row = anchors(0);
    assert_eq!(row[0].text_width, 18.0, "a row keeps each word natural");
    assert_eq!(row[1].comment_x, row[1].text_x + 18.0 + 4.0);
    assert_eq!(row[3].text_width, 72.0);
    let grid = anchors(2);
    assert_eq!(grid[0], grid[2]);
    assert_eq!(grid[1], grid[3]);
    assert_eq!(grid[0].text_width, 18.0, "column 0 keeps short words");
    assert_eq!(grid[0].comment_width, 0.0);
    assert_eq!(grid[1].text_width, 72.0);
    assert_eq!(grid[0].text_x, grid[1].text_x, "label slot stays shared");
}

#[test]
fn horizontal_columns_are_stable_across_candidate_lengths() {
    let candidates = vec![
        HorizontalColumnInput {
            label: "1.",
            reserved_label: "1.",
            text: "你",
            comment: "注",
        },
        HorizontalColumnInput {
            label: "10.",
            reserved_label: "10.",
            text: "你好",
            comment: "注释",
        },
        HorizontalColumnInput {
            label: "100.",
            reserved_label: "100.",
            text: "这是一个明显更长的候选正文",
            comment: "这是一段明显更长的注释",
        },
    ];
    let anchors = horizontal_column_anchors(
        &candidates,
        0.0,
        f32::INFINITY,
        4.0,
        15.3,
        18.0,
        14.4,
        anchor_measure,
    );
    let mut reordered = candidates.clone();
    reordered.reverse();
    assert_eq!(
        anchors,
        horizontal_column_anchors(
            &reordered,
            0.0,
            f32::INFINITY,
            4.0,
            15.3,
            18.0,
            14.4,
            anchor_measure,
        )
    );
    assert!(anchors.label_x < anchors.text_x && anchors.text_x < anchors.comment_x);
}

#[test]
fn whole_pixel_cluster_widths_never_wrap_the_widest_candidate() {
    // Whole-pixel measurement: three 26.4 px glyphs measure 80 px as one
    // run but 27 px each, so the slot must hold the cluster sum.
    let measure = |value: &str, size: f32| {
        let glyphs = grapheme_clusters(value).len() as f32;
        ((glyphs * size * 1.1).ceil(), size)
    };
    let candidates: Vec<_> = ["经济的", "就觉得", "解决的"]
        .into_iter()
        .map(|text| HorizontalColumnInput {
            label: "1.",
            reserved_label: "",
            text,
            comment: "",
        })
        .collect();
    let anchors =
        horizontal_column_anchors(&candidates, 0.0, 900.0, 4.0, 20.0, 24.0, 19.0, measure);
    for candidate in &candidates {
        let plan = horizontal_run_plan_with_anchors(
            candidate.label,
            candidate.text,
            candidate.comment,
            900.0,
            4.0,
            20.0,
            24.0,
            19.0,
            anchors,
            measure,
        );
        assert_eq!(plan.lines.len(), 1, "{} wrapped", candidate.text);
        assert_eq!(plan.lines[0].text, candidate.text);
    }
}

#[test]
fn horizontal_wrapping_preserves_segment_column_anchors() {
    let candidate = HorizontalColumnInput {
        label: "100.",
        reserved_label: "100.",
        text: "候选文字候选文字😀👨‍👩‍👧‍👦",
        comment: "注释信息注释信息这是一个很长的注释",
    };
    let anchors = horizontal_column_anchors(
        &[candidate],
        0.0,
        160.0,
        4.0,
        15.3,
        18.0,
        14.4,
        anchor_measure,
    );
    let plan = horizontal_run_plan_with_anchors(
        candidate.label,
        candidate.text,
        candidate.comment,
        160.0,
        4.0,
        15.3,
        18.0,
        14.4,
        anchors,
        anchor_measure,
    );
    assert!(plan.lines.len() > 1, "fixture must wrap: {plan:?}");
    assert_eq!(
        plan.lines
            .iter()
            .map(|line| line.label.as_str())
            .collect::<String>(),
        candidate.label
    );
    assert_eq!(
        plan.lines
            .iter()
            .map(|line| line.text.as_str())
            .collect::<String>(),
        candidate.text
    );
    assert_eq!(
        plan.lines
            .iter()
            .map(|line| line.comment.as_str())
            .collect::<String>(),
        candidate.comment
    );
    for line in &plan.lines {
        if !line.label.is_empty() {
            assert_eq!(line.label_x, anchors.label_x);
        }
        if !line.text.is_empty() {
            assert_eq!(line.text_x, anchors.text_x);
        }
        if !line.comment.is_empty() {
            assert_eq!(line.comment_x, anchors.comment_x);
        }
    }
}

#[test]
fn tiny_width_expands_inline_columns_without_dropping_candidate_text() {
    let candidate = HorizontalColumnInput {
        label: "100.",
        reserved_label: "100.",
        text: "你好",
        comment: "这是一个非常非常长的候选注释 annotation",
    };
    let assert_case = |budget: f32| {
        let anchors = horizontal_column_anchors(
            &[candidate],
            0.0,
            budget,
            4.0,
            15.3,
            18.0,
            14.4,
            anchor_measure,
        );
        let plan = horizontal_run_plan_with_anchors(
            candidate.label,
            candidate.text,
            candidate.comment,
            budget,
            4.0,
            15.3,
            18.0,
            14.4,
            anchors,
            anchor_measure,
        );
        assert!(
            anchors.text_width > 0.0,
            "text needs a drawable slot: {anchors:?}"
        );
        assert!(
            anchors.effective_width >= budget,
            "effective width must not shrink the requested budget: {anchors:?}"
        );
        assert!(anchors.text_x > anchors.label_x);
        assert!(anchors.comment_x > anchors.text_x);
        assert_eq!(
            plan.lines
                .iter()
                .map(|line| line.text.as_str())
                .collect::<String>(),
            candidate.text
        );
        assert_eq!(
            plan.lines
                .iter()
                .map(|line| line.comment.as_str())
                .collect::<String>(),
            candidate.comment
        );
        for line in &plan.lines {
            assert!(
                line.width <= anchors.effective_width + 0.001,
                "line exceeds budget: {line:?}"
            );
            if !line.text.is_empty() {
                assert!(line.text_width > 0.0);
            }
            if !line.comment.is_empty() {
                assert!(line.comment_width > 0.0);
            }
            if !line.text.is_empty() && !line.comment.is_empty() {
                assert!(line.text_x + line.text_width <= line.comment_x + 0.001);
            }
        }
    };

    // Positive text slot: normal inline columns remain unchanged.
    assert_case(140.0);
    // Former zero-slot input: expand the minimum viable one-row window
    // instead of stacking segments or allowing a grapheme to overflow.
    assert_case(80.0);
}

fn first_dark_pixel(
    output: &RenderWindowOutput,
    x_start: u32,
    x_end: u32,
    y_start: u32,
    y_end: u32,
) -> Option<u32> {
    (x_start..x_end.min(output.width)).find(|x| {
        (y_start..y_end.min(output.height)).any(|y| {
            let Some([blue, green, red, _]) = output.pixel(*x, y) else {
                return false;
            };
            red < 180 && green < 180 && blue < 180
        })
    })
}

fn last_dark_pixel_y(
    output: &RenderWindowOutput,
    x_start: u32,
    x_end: u32,
    y_start: u32,
    y_end: u32,
) -> Option<u32> {
    (y_start..y_end.min(output.height)).rev().find(|y| {
        (x_start..x_end.min(output.width)).any(|x| {
            let Some([blue, green, red, _]) = output.pixel(x, *y) else {
                return false;
            };
            red < 180 && green < 180 && blue < 180
        })
    })
}

#[test]
fn long_vertical_candidate_draws_every_wrapped_text_column() {
    let mut axis_input = vertical_input(&[(96.0, 128.0)]);
    axis_input.options = CandidateLayoutOptions {
        orientation: crate::Orientation::Vertical,
        overflow: OverflowBehavior::Paging,
        writing_mode: WritingMode::VerticalRl,
    };
    let axis = axis_layout(&axis_input);
    let candidate = CandidateRenderData {
        label: "3.".to_owned(),
        reserved_label: "3.".to_owned(),
        text: "Windows Next".to_owned(),
        comment: String::new(),
    };
    let mut geometry = geometry();
    geometry.font_size = 20.0;
    geometry.label_font_size = 17.0;
    geometry.item_padding_y = 6.0;
    let output = render_candidate_window(&RenderWindowInput {
        axis_result: &axis,
        candidates: std::slice::from_ref(&candidate),
        theme: &theme(),
        geometry: &geometry,
        font_family: "Microsoft YaHei UI",
        preedit: None,
        dpi_scale: 1.0,
        high_contrast: false,
        selected: None,
        hovered: None,
        pager: None,
        pager_hovered: None,
    });
    let item = axis.items.first().expect("one vertical candidate");
    let left = (item.rect.left - axis.window.left) as u32 + geometry.item_padding_x as u32;
    let right = (item.rect.right - axis.window.left) as u32 - geometry.item_padding_x as u32;
    let top = (item.rect.top - axis.window.top) as u32 + 30;
    let bottom = (item.rect.bottom - axis.window.top) as u32;
    let columns = grapheme_clusters(&candidate.text).len().div_ceil(3);
    let column_width = (right - left) / columns as u32;
    for column in 0..columns {
        let physical_column = columns - 1 - column;
        let column_left = left + physical_column as u32 * column_width;
        assert!(
            first_dark_pixel(
                &output,
                column_left,
                if physical_column + 1 == columns {
                    right
                } else {
                    column_left + column_width
                },
                top,
                bottom,
            )
            .is_some(),
            "vertical text column {column} must contain visible glyph pixels"
        );
    }
}

#[test]
fn rendered_horizontal_columns_do_not_drift() {
    let axis = axis_layout(&vertical_input(&[(420.0, 120.0); 3]));
    let candidates = vec![
        CandidateRenderData {
            label: "1.".to_owned(),
            reserved_label: "1.".to_owned(),
            text: "A".to_owned(),
            comment: "C".to_owned(),
        },
        CandidateRenderData {
            label: "10.".to_owned(),
            reserved_label: "10.".to_owned(),
            text: "AB".to_owned(),
            comment: "CC".to_owned(),
        },
        CandidateRenderData {
            label: "100.".to_owned(),
            reserved_label: "100.".to_owned(),
            text: "A long candidate".to_owned(),
            comment: "C long annotation".to_owned(),
        },
    ];
    let geometry = geometry();
    let output = render_candidate_window(&RenderWindowInput {
        axis_result: &axis,
        candidates: &candidates,
        theme: &theme(),
        geometry: &geometry,
        font_family: "Microsoft YaHei UI",
        preedit: None,
        dpi_scale: 1.0,
        high_contrast: false,
        selected: None,
        hovered: None,
        pager: None,
        pager_hovered: None,
    });
    let mut measure_pixmap = Pixmap::new(1, 1).expect("measurement pixmap");
    let mut measure_engine = DWriteEngine::new();
    let mut measure_canvas = SkiaCanvas::with_text(&mut measure_pixmap, &mut measure_engine, 1.0);
    let mut measurement_cache = TextMeasurementCache::default();
    let anchor_inputs: Vec<_> = candidates
        .iter()
        .map(|candidate| HorizontalColumnInput {
            label: &candidate.label,
            reserved_label: &candidate.reserved_label,
            text: &candidate.text,
            comment: &candidate.comment,
        })
        .collect();
    let anchors = horizontal_column_anchors(
        &anchor_inputs,
        0.0,
        404.0,
        geometry.label_gap,
        geometry.label_font_size,
        geometry.font_size,
        geometry.comment_font_size,
        |value, size| {
            measurement_cache.measure(&mut measure_canvas, "Microsoft YaHei UI", value, size)
        },
    );
    let mut columns = [Vec::new(), Vec::new(), Vec::new()];
    for item in &axis.items {
        let content_left =
            (item.rect.left - axis.window.left) as u32 + geometry.item_padding_x as u32;
        let top = (item.rect.top - axis.window.top) as u32 + geometry.item_padding_y as u32;
        let bottom = (item.rect.bottom - axis.window.top) as u32;
        let expected = [
            content_left + anchors.label_x as u32,
            content_left + anchors.text_x as u32,
            content_left + anchors.comment_x as u32,
        ];
        columns[0].push(
            first_dark_pixel(
                &output,
                expected[0].saturating_sub(2),
                expected[0] + 30,
                top,
                bottom,
            )
            .expect("label glyph must be visible"),
        );
        columns[1].push(
            first_dark_pixel(
                &output,
                expected[1].saturating_sub(2),
                expected[1] + 30,
                top,
                bottom,
            )
            .expect("text glyph must be visible"),
        );
        columns[2].push(
            first_dark_pixel(
                &output,
                expected[2].saturating_sub(2),
                expected[2] + 30,
                top,
                bottom,
            )
            .expect("comment glyph must be visible"),
        );
    }
    for column in columns {
        let min = *column.iter().min().unwrap();
        let max = *column.iter().max().unwrap();
        assert!(max - min <= 2, "column drifted: {column:?}");
    }
}

#[test]
fn rendered_horizontal_segments_share_visual_baseline() {
    let axis = axis_layout(&vertical_input(&[(420.0, 120.0)]));
    let candidates = vec![CandidateRenderData {
        label: "g".to_owned(),
        reserved_label: "g".to_owned(),
        text: "g".to_owned(),
        comment: "g".to_owned(),
    }];
    let geometry = RenderGeometry {
        font_size: 24.0,
        label_font_size: 18.0,
        comment_font_size: 15.0,
        ..geometry()
    };
    let output = render_candidate_window(&RenderWindowInput {
        axis_result: &axis,
        candidates: &candidates,
        theme: &theme(),
        geometry: &geometry,
        font_family: "Microsoft YaHei UI",
        preedit: None,
        dpi_scale: 1.0,
        high_contrast: false,
        selected: None,
        hovered: None,
        pager: None,
        pager_hovered: None,
    });
    let mut measure_pixmap = Pixmap::new(1, 1).expect("measurement pixmap");
    let mut measure_engine = DWriteEngine::new();
    let mut measure_canvas = SkiaCanvas::with_text(&mut measure_pixmap, &mut measure_engine, 1.0);
    let mut measurement_cache = TextMeasurementCache::default();
    let anchors = horizontal_column_anchors(
        &[HorizontalColumnInput {
            label: "g",
            reserved_label: "g",
            text: "g",
            comment: "g",
        }],
        0.0,
        f32::INFINITY,
        geometry.label_gap,
        geometry.label_font_size,
        geometry.font_size,
        geometry.comment_font_size,
        |value, size| {
            measurement_cache.measure(&mut measure_canvas, "Microsoft YaHei UI", value, size)
        },
    );
    let item = &axis.items[0];
    let content_left = (item.rect.left - axis.window.left) as u32 + geometry.item_padding_x as u32;
    let top = (item.rect.top - axis.window.top) as u32 + geometry.item_padding_y as u32;
    let bottom = (item.rect.bottom - axis.window.top) as u32;
    let styles = [
        text_style("Microsoft YaHei UI", geometry.label_font_size),
        text_style("Microsoft YaHei UI", geometry.font_size),
        text_style("Microsoft YaHei UI", geometry.comment_font_size),
    ];
    let expected_baseline = top as f32
        + styles
            .iter()
            .map(|style| measure_canvas.text_line_metrics("g", style).ascent)
            .fold(0.0, f32::max);
    let bottoms = [anchors.label_x, anchors.text_x, anchors.comment_x].map(|x| {
        last_dark_pixel_y(
            &output,
            content_left + x as u32,
            content_left + x as u32 + 30,
            top,
            bottom,
        )
        .expect("baseline glyph must be visible")
    });
    let min = *bottoms.iter().min().expect("three segment pixels");
    let max = *bottoms.iter().max().expect("three segment pixels");
    assert!(expected_baseline > top as f32);
    assert!(
            bottoms
                .iter()
                .all(|bottom| (*bottom as f32 - expected_baseline).abs() <= 8.0),
            "glyph pixels disagree with DWrite baseline metrics: {bottoms:?}, expected={expected_baseline}"
        );
    assert!(max - min <= 2, "visual baselines drifted: {bottoms:?}");
}

#[test]
fn long_horizontal_candidate_and_comment_wrap_without_loss() {
    let label = "1.";
    let text = "候选文字候选文字";
    let comment = "注释信息注释信息";
    let plan = horizontal_run_plan(
        label,
        0.0,
        text,
        comment,
        240.0,
        4.0,
        14.0,
        18.0,
        14.0,
        |value, size| (grapheme_clusters(value).len() as f32 * size, size),
    );
    assert!(plan.lines.len() > 1, "long runs must grow vertically");
    assert!(plan.width <= 240.0, "bounded plan: {plan:?}");
    assert_eq!(
        plan.lines
            .iter()
            .map(|line| line.label.as_str())
            .collect::<String>(),
        label
    );
    assert_eq!(
        plan.lines
            .iter()
            .map(|line| line.text.as_str())
            .collect::<String>(),
        text
    );
    assert_eq!(
        plan.lines
            .iter()
            .map(|line| line.comment.as_str())
            .collect::<String>(),
        comment
    );
    assert!(plan.height > 18.0, "wrapped item must grow: {plan:?}");
}

#[test]
fn hidden_scroll_label_reservation_keeps_text_origin_stable() {
    let measure = |value: &str, _size: f32| (grapheme_clusters(value).len() as f32 * 10.0, 18.0);
    let shown = horizontal_run_plan(
        "1.",
        30.0,
        "候选",
        "",
        f32::INFINITY,
        4.0,
        14.0,
        18.0,
        14.0,
        measure,
    );
    let hidden = horizontal_run_plan(
        "",
        30.0,
        "候选",
        "",
        f32::INFINITY,
        4.0,
        14.0,
        18.0,
        14.0,
        measure,
    );
    assert_eq!(shown.lines[0].label_slot_width, 30.0);
    assert_eq!(hidden.lines[0].label_slot_width, 30.0);
    assert_eq!(shown.width, hidden.width);
    assert!(hidden.lines[0].label.is_empty());
}

#[test]
fn fitted_horizontal_scroll_row_uses_configured_label_reservation() {
    let mut input = vertical_input(&[(120.0, 30.0); 2]);
    input.options.orientation = crate::Orientation::Horizontal;
    input.options.overflow = OverflowBehavior::Scrolling;
    input.max_width = 400.0;
    let axis = axis_layout(&input);
    assert!(
        axis.viewport_offset.is_none(),
        "the regression case must fit without a derived viewport offset"
    );

    let mut geometry = geometry();
    geometry.scroll_mode = true;
    let output = render_candidate_window(&RenderWindowInput {
        axis_result: &axis,
        candidates: &candidates()[..2],
        theme: &theme(),
        geometry: &geometry,
        font_family: "Microsoft YaHei UI",
        preedit: None,
        dpi_scale: 1.0,
        high_contrast: false,
        selected: None,
        hovered: None,
        pager: None,
        pager_hovered: None,
    });
    assert!(!output.pixels.is_empty());
    assert_eq!(
        horizontal_scroll_label_slot_width(&candidates(), |value| {
            grapheme_clusters(value).len() as f32 * 16.0
        }),
        16.0
    );
}

#[test]
fn render_three_candidates_dimensions_bg_and_selection() {
    let axis = axis_layout(&vertical_input(&[(80.0, 24.0); 3]));
    assert_eq!(axis.items.len(), 3);
    let output = render_candidate_window(&RenderWindowInput {
        axis_result: &axis,
        candidates: &candidates(),
        theme: &theme(),
        geometry: &geometry(),
        font_family: "Microsoft YaHei UI",
        preedit: None,
        dpi_scale: 1.0,
        high_contrast: false,
        selected: Some(1),
        hovered: None,
        pager: None,
        pager_hovered: None,
    });
    assert!(!output.pixels.is_empty());
    assert_eq!(
        output.width,
        (axis.window.right - axis.window.left).ceil() as u32
    );
    assert_eq!(
        output.height,
        (axis.window.bottom - axis.window.top).ceil() as u32
    );
    assert_eq!(output.stride, output.width * 4);
    assert_eq!(
        output.pixels.len(),
        (output.stride * output.height) as usize
    );

    // The 1px border covers the outermost pixels of all four edges, and the
    // background starts right behind it.
    let (right, bottom) = (output.width - 1, output.height - 1);
    let (middle_x, middle_y) = (output.width / 2, output.height / 2);
    for (x, y) in [
        (0, middle_y),
        (right, middle_y),
        (middle_x, 0),
        (middle_x, bottom),
    ] {
        assert_eq!(output.pixel(x, y), Some([215, 215, 215, 255]), "({x}, {y})");
    }
    assert_eq!(output.pixel(1, middle_y), Some([255, 255, 255, 255]));
    assert_eq!(output.pixel(middle_x, 1), Some([255, 255, 255, 255]));
    // The corners are cut out with a soft edge, the same on every corner.
    let alpha = |x, y| output.pixel(x, y).unwrap()[3];
    let mut soft = 0;
    for y in 0..WECHAT_WINDOW_RADIUS_DIP as u32 {
        for x in 0..WECHAT_WINDOW_RADIUS_DIP as u32 {
            let value = alpha(x, y);
            soft += u32::from(value > 0 && value < 255);
            assert_eq!(value, alpha(right - x, y));
            assert_eq!(value, alpha(x, bottom - y));
            assert_eq!(value, alpha(right - x, bottom - y));
        }
    }
    assert_eq!(alpha(0, 0), 0);
    assert!(soft >= 8, "only {soft} antialiased corner pixels");
    // Selection fill interior, clear of the glyph runs (text starts at
    // item.left + item_padding_x = window-local 16): sample just inside the
    // inflated rounded rect's left edge at row center.
    let rect = &axis.items[1].rect;
    let sel_left = ((rect.left - axis.window.left) - 2.0).max(0.0) as u32 + 1;
    let cy = ((rect.top - axis.window.top + rect.bottom - axis.window.top) / 2.0) as u32;
    let sel = output.pixel(sel_left, cy).unwrap();
    assert!(
        (sel[2] as i16 - GREEN_BG.red as i16).abs() <= 2
            && (sel[1] as i16 - GREEN_BG.green as i16).abs() <= 2
            && (sel[0] as i16 - GREEN_BG.blue as i16).abs() <= 2,
        "selection interior is the WeChat-green tint (got BGRA {sel:?})"
    );
    let selection_top = ((rect.top - axis.window.top) - 2.0).max(0.0) as u32;
    let selection_left = ((rect.left - axis.window.left) - 2.0).max(0.0) as u32;
    let selection_corner = output.pixel(selection_left, selection_top).unwrap();
    assert!(
            selection_corner[0] >= 245
                && selection_corner[1] >= 245
                && selection_corner[2] >= 245,
            "the selected candidate has a rounded pill corner, not a square fill (got BGRA {selection_corner:?})"
        );
    // Interior of an unselected row (left of its text start) stays white.
    let rect0 = &axis.items[0].rect;
    let x0 = ((rect0.left - axis.window.left) + 2.0) as u32;
    let y0 = ((rect0.top - axis.window.top + rect0.bottom - axis.window.top) / 2.0) as u32;
    let unsel = output
        .pixel(x0.min(output.width - 1), y0.min(output.height - 1))
        .unwrap();
    assert!(
        unsel[0] >= 250 && unsel[1] >= 250 && unsel[2] >= 250,
        "unselected row background stays white (got {unsel:?})"
    );
}

#[test]
fn hovered_candidate_gets_a_faint_tint_not_a_selection() {
    let axis = axis_layout(&vertical_input(&[(80.0, 24.0); 3]));
    let render = |high_contrast: bool| {
        render_candidate_window(&RenderWindowInput {
            axis_result: &axis,
            candidates: &candidates(),
            theme: &theme(),
            geometry: &geometry(),
            font_family: "Microsoft YaHei UI",
            preedit: None,
            dpi_scale: 1.0,
            high_contrast,
            selected: Some(1),
            hovered: Some(0),
            pager: None,
            pager_hovered: None,
        })
    };
    let rect = &axis.items[0].rect;
    let x = ((rect.left - axis.window.left) + 2.0) as u32;
    let y = ((rect.top - axis.window.top + rect.bottom - axis.window.top) / 2.0) as u32;
    let output = render(false);
    let hover = output.pixel(x, y).unwrap();
    assert!(
        hover[1] < 250 && hover[1] > 200 && hover[1] > hover[2] && hover[1] > hover[0],
        "hovered row is a light green tint (got BGRA {hover:?})"
    );
    let contrast = render(true);
    let plain = contrast.pixel(x, y).unwrap();
    assert!(
        plain[0] >= 250 && plain[1] >= 250 && plain[2] >= 250,
        "high contrast paints no hover tint (got BGRA {plain:?})"
    );
}

#[test]
fn a_theme_mark_is_drawn_at_the_leading_edge_of_the_selection() {
    let axis = axis_layout(&vertical_input(&[(80.0, 24.0); 3]));
    let render = |selected_mark: Option<RenderColor>| {
        render_candidate_window(&RenderWindowInput {
            axis_result: &axis,
            candidates: &candidates(),
            theme: &RenderTheme {
                selected_mark,
                ..theme()
            },
            geometry: &geometry(),
            font_family: "Microsoft YaHei UI",
            preedit: None,
            dpi_scale: 1.0,
            high_contrast: false,
            selected: Some(1),
            hovered: None,
            pager: None,
            pager_hovered: None,
        })
    };
    let rect = &axis.items[1].rect;
    // The selection reaches two pixels left of the item, and the mark starts at its edge.
    let x = ((rect.left - axis.window.left) - 1.0) as u32;
    let middle = ((rect.top - axis.window.top + rect.bottom - axis.window.top) / 2.0) as u32;
    let top = (rect.top - axis.window.top + 1.0) as u32;
    let marked = render(Some(RenderColor::rgba(0, 120, 212, 255)));
    let mark = marked.pixel(x, middle).unwrap();
    assert!(
        mark[0] > 180 && mark[2] < 60,
        "the mark is blue at the row's middle (got BGRA {mark:?})"
    );
    assert_eq!(
        marked.pixel(x, top),
        render(None).pixel(x, top),
        "the mark is shorter than the row"
    );
    assert_ne!(Some(mark), render(None).pixel(x, middle));
}

#[test]
fn out_of_range_selection_renders_no_selection() {
    let axis = axis_layout(&vertical_input(&[(80.0, 24.0); 2]));
    let output = render_candidate_window(&RenderWindowInput {
        axis_result: &axis,
        candidates: &candidates()[..2],
        theme: &theme(),
        geometry: &geometry(),
        font_family: "Microsoft YaHei UI",
        preedit: None,
        dpi_scale: 1.0,
        high_contrast: false,
        selected: Some(99),
        hovered: None,
        pager: None,
        pager_hovered: None,
    });
    assert!(!output.pixels.is_empty());
    let rect = &axis.items[0].rect;
    let x = ((rect.left - axis.window.left) + 2.0) as u32;
    let y = ((rect.top - axis.window.top + rect.bottom - axis.window.top) / 2.0) as u32;
    let p = output
        .pixel(x.min(output.width - 1), y.min(output.height - 1))
        .unwrap();
    assert!(
        p[0] >= 250 && p[1] >= 250 && p[2] >= 250,
        "no selection painted when selected index out of range (got {p:?})"
    );
}

#[test]
fn empty_items_yield_empty_output() {
    let axis = AxisLayoutResult::default();
    let output = render_candidate_window(&RenderWindowInput {
        axis_result: &axis,
        candidates: &[],
        theme: &theme(),
        geometry: &geometry(),
        font_family: "Microsoft YaHei UI",
        preedit: None,
        dpi_scale: 1.0,
        high_contrast: false,
        selected: None,
        hovered: None,
        pager: None,
        pager_hovered: None,
    });
    assert!(output.pixels.is_empty());
    assert_eq!(output.width, 0);
    assert_eq!(output.stride, 0);
}

#[test]
fn measure_engine_reports_nonzero_cjk_metrics() {
    let mut engine = MeasureEngine::new();
    let (width, height) = engine.measure("\u{4f60}\u{597d}\u{5417}", 14.0, 1.0);
    assert!(
        width > 0.0 && height > 0.0,
        "CJK run must measure {width}x{height}"
    );
    let scaled = {
        let (w, h) = engine.measure("\u{4f60}\u{597d}\u{5417}", 14.0, 2.0);
        (w, h)
    };
    assert!(
        scaled.0 >= width && scaled.1 >= height,
        "higher DPI scale must not shrink CJK metrics"
    );
}

#[test]
fn zwj_family_is_one_vertical_grapheme_cluster() {
    assert_eq!(grapheme_clusters("👨‍👩‍👧‍👦"), vec!["👨‍👩‍👧‍👦"]);
}
