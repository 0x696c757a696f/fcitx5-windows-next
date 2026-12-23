#![forbid(unsafe_code)]

use super::*;

pub(super) fn item(width: f32, height: f32) -> Size {
    Size { width, height }
}

pub(super) fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

/// Standard landscape work area plus a caret below-center; most tests
/// override budgets to force overflow.
pub(super) fn input(items: Vec<Size>) -> AxisLayoutInput {
    AxisLayoutInput {
        items,
        caret: Point { x: 50.0, y: 300.0 },
        caret_height: 20.0,
        work_area: Rect {
            left: 0.0,
            top: 0.0,
            right: 800.0,
            bottom: 600.0,
        },
        max_width: 0.0,
        max_height: 0.0,
        ..AxisLayoutInput::default()
    }
}

pub(super) fn options() -> CandidateLayoutOptions {
    CandidateLayoutOptions::default()
}

#[test]
fn paging_horizontal_lays_single_row_capped_at_page_size() {
    let input = input(vec![item(60.0, 20.0); 8]);
    let mut input = input;
    input.options = options();
    input.page_size = 4;
    let result = layout(&input);
    assert_eq!(result.items.len(), 4, "page cap truncates the row");
    assert!(result.viewport_offset.is_none());
    let first_top = result.items[0].rect.top;
    let window_width = result.window.right - result.window.left;
    assert!(close(window_width, 60.0 * 4.0 + 8.0 * 3.0 + 8.0 * 2.0));
    for (local, entry) in result.items.iter().enumerate() {
        assert!(entry.visible);
        assert_eq!(entry.writing, WritingMode::Horizontal);
        assert!(close(entry.rect.top, first_top), "one row only");
        assert!(close(entry.rect.right - entry.rect.left, 60.0));
        if local > 0 {
            assert!(entry.rect.left > result.items[local - 1].rect.right);
        }
    }
}

#[test]
fn paging_vertical_lays_row_per_candidate_capped_at_page_size() {
    let input = input(vec![item(100.0, 24.0); 6]);
    let mut input = input;
    input.options = options().with_overflow(OverflowBehavior::Paging);
    input.options.orientation = Orientation::Vertical;
    input.page_size = 5;
    let result = layout(&input);
    assert_eq!(result.items.len(), 5);
    assert!(result.viewport_offset.is_none());
    let first_left = result.items[0].rect.left;
    for (local, entry) in result.items.iter().enumerate() {
        assert!(close(entry.rect.left, first_left), "column-aligned list");
        assert!(close(entry.rect.right - entry.rect.left, 100.0));
        assert!(close(entry.rect.bottom - entry.rect.top, 24.0));
        if local > 0 {
            assert!(entry.rect.top > result.items[local - 1].rect.bottom);
        }
    }
}

#[test]
fn paging_vertical_keeps_selected_candidate_in_a_short_viewport() {
    let mut input = input(vec![item(100.0, 30.0); 4]);
    input.options = options();
    input.options.orientation = Orientation::Vertical;
    input.options.overflow = OverflowBehavior::Paging;
    input.max_height = 90.0;
    input.padding_y = 8.0;
    input.row_gap = 8.0;
    input.page_size = 8;
    input.selected = 3;

    let result = layout(&input);

    assert_eq!(result.first_visible, 2);
    assert_eq!(result.items.len(), 2);
    assert!(close(
        result.items[0].rect.top,
        result.window.top + input.padding_y
    ));
    assert!(close(
        result.items[1].rect.top,
        result.items[0].rect.bottom + input.row_gap
    ));
    assert!(result.items.iter().all(|item| item.visible));
    assert!(result.items[1].rect.bottom <= result.window.bottom);
}

#[test]
fn scrolling_horizontal_keeps_highlight_inside_narrow_viewport() {
    let input = input(vec![item(160.0, 24.0); 6]);
    let mut input = input;
    input.options = options().with_overflow(OverflowBehavior::Scrolling);
    input.max_width = 400.0;
    input.selected = 5;
    let result = layout(&input);
    assert_eq!(result.items.len(), 6, "scrolling lays the full row");
    let (dx, dy) = result.viewport_offset.expect("narrow viewport must scroll");
    assert!(close(dy, 0.0));
    assert!(dx > 0.0, "highlight beyond viewport must scroll");
    let highlighted = &result.items[5];
    assert!(highlighted.visible);
    assert!(highlighted.rect.left >= result.window.left);
    assert!(highlighted.rect.right <= result.window.right);
    assert!(!result.items[0].visible, "start of row scrolled out");
    assert!(close(
        result.content_size.width,
        160.0 * 6.0 + 8.0 * 5.0 + 8.0 * 2.0
    ));
}

#[test]
fn scrolling_vertical_keeps_highlight_inside_fixed_height_viewport() {
    let input = input(vec![item(100.0, 24.0); 20]);
    let mut input = input;
    input.options = options().with_overflow(OverflowBehavior::Scrolling);
    input.options.orientation = Orientation::Vertical;
    input.max_height = 200.0;
    input.selected = 19;
    let result = layout(&input);
    assert_eq!(result.items.len(), 20);
    let (dx, dy) = result.viewport_offset.expect("tall list must scroll");
    assert!(close(dx, 0.0));
    assert!(dy > 0.0);
    let highlighted = &result.items[19];
    assert!(highlighted.visible);
    assert!(highlighted.rect.top >= result.window.top);
    assert!(highlighted.rect.bottom <= result.window.bottom);
    assert!(close(result.window.bottom - result.window.top, 200.0));
}

#[test]
fn scrolling_horizontal_with_page_size_lays_one_page_per_row() {
    let widths = [120.0, 40.0, 40.0, 60.0, 40.0, 50.0, 40.0, 90.0, 40.0, 40.0];
    let mut input = input(widths.iter().map(|width| item(*width, 24.0)).collect());
    input.options = options().with_overflow(OverflowBehavior::Scrolling);
    input.page_size = 5;
    input.selected = 7;
    let result = layout(&input);
    assert_eq!(result.items.len(), 10);
    for column in 0..5 {
        let first = result.items[column].rect;
        let second = result.items[column + 5].rect;
        assert!(close(first.left, second.left), "column {column} aligned");
        assert!(second.top > first.bottom, "second page on its own row");
    }
    for (entry, natural) in result.items.iter().zip(widths) {
        // A cell hugs its own candidate rather than the widest one in
        // its column, so the highlight stays tight.
        assert!(close(entry.rect.right - entry.rect.left, natural));
        assert!(entry.rect.right <= result.window.right);
    }
    assert!(close(
        result.items[3].rect.left - result.items[2].rect.left,
        90.0 + input.column_gap
    ));
    assert!(result.items.iter().all(|entry| entry.visible));
    assert!(result.viewport_offset.is_none());
}

#[test]
fn anchor_stride_follows_how_candidates_line_up() {
    let horizontal = options();
    let vertical = CandidateLayoutOptions {
        orientation: Orientation::Vertical,
        ..options()
    };
    assert_eq!(horizontal_anchor_stride(horizontal, 5), 0, "one row");
    assert_eq!(
        horizontal_anchor_stride(horizontal.with_overflow(OverflowBehavior::Wrapping), 5),
        0
    );
    assert_eq!(
        horizontal_anchor_stride(horizontal.with_overflow(OverflowBehavior::Scrolling), 5),
        5,
        "matrix aligns per grid column"
    );
    assert_eq!(
        horizontal_anchor_stride(horizontal.with_overflow(OverflowBehavior::Scrolling), 0),
        0
    );
    assert_eq!(horizontal_anchor_stride(vertical, 5), 1, "list aligns all");
    assert_eq!(
        horizontal_anchor_stride(horizontal.with_writing(WritingMode::VerticalRl), 5),
        1
    );
}

#[test]
fn scrolling_horizontal_grid_keeps_highlighted_row_centred() {
    let mut input = input(vec![item(40.0, 24.0); 60]);
    input.options = options().with_overflow(OverflowBehavior::Scrolling);
    input.page_size = 5;
    input.selected = 32;
    let result = layout(&input);
    let (dx, dy) = result.viewport_offset.expect("twelve rows must scroll");
    assert!(close(dx, 0.0));
    assert!(dy > 0.0);
    let window_height = result.window.bottom - result.window.top;
    assert!(close(
        window_height,
        6.0 * 24.0 + 5.0 * input.row_gap + input.padding_y * 2.0
    ));
    let highlighted = result.items[32].rect;
    assert!(result.items[32].visible);
    // Row 6 of 12 sits in the third visible row.
    assert!(close(
        highlighted.top,
        result.window.top + input.padding_y + 2.0 * (24.0 + input.row_gap)
    ));
    assert!(result.items.iter().filter(|entry| entry.visible).count() >= 30);
}

#[test]
fn scrolling_vertical_with_page_size_lays_one_page_per_column() {
    let mut input = input(vec![item(60.0, 24.0); 12]);
    input.options = options().with_overflow(OverflowBehavior::Scrolling);
    input.options.orientation = Orientation::Vertical;
    input.page_size = 4;
    input.selected = 9;
    let result = layout(&input);
    assert_eq!(result.items.len(), 12);
    for row in 0..4 {
        let first = result.items[row].rect;
        let second = result.items[row + 4].rect;
        assert!(close(first.top, second.top), "row {row} aligned");
        assert!(second.left > first.right, "second page in its own column");
    }
    let window_height = result.window.bottom - result.window.top;
    assert!(close(
        window_height,
        4.0 * 24.0 + 3.0 * input.row_gap + input.padding_y * 2.0
    ));
    assert!(result.items[9].visible);
}

#[test]
fn scrolling_vertical_grid_caps_window_to_six_columns() {
    let mut input = input(vec![item(40.0, 24.0); 60]);
    input.options = options().with_overflow(OverflowBehavior::Scrolling);
    input.options.orientation = Orientation::Vertical;
    input.page_size = 6;
    input.max_width = 2000.0;
    input.selected = 18;
    let result = layout(&input);
    let (dx, dy) = result.viewport_offset.expect("ten columns must scroll");
    assert!(close(dx, 0.0), "column 3 sits in the first group");
    assert!(close(dy, 0.0));
    let window_width = result.window.right - result.window.left;
    assert!(close(
        window_width,
        6.0 * 40.0 + 5.0 * input.column_gap + input.padding_x * 2.0
    ));
    assert!(result.content_size.width > window_width);
    assert!(result.items[18].visible);
    assert!(!result.items[59].visible);

    input.selected = 45;
    let result = layout(&input);
    let (dx, _) = result.viewport_offset.expect("ten columns must scroll");
    assert!(dx > 0.0, "column 7 scrolls the second group in");
    assert!(result.items[45].visible);
    assert!(!result.items[0].visible);
}

#[test]
fn wrapping_uses_real_widths_then_pages_past_height_budget() {
    // 2 per row at the width budget; row budget allows two rows => 4 shown.
    let input = input(vec![item(190.0, 30.0); 7]);
    let mut input = input;
    input.options = options().with_overflow(OverflowBehavior::Wrapping);
    input.max_width = 500.0;
    input.max_height = 90.0;
    let result = layout(&input);
    assert_eq!(result.items.len(), 4, "rest pages past the height budget");
    assert!(result.viewport_offset.is_none());
    assert!(close(result.items[0].rect.top, result.items[1].rect.top));
    assert!(result.items[2].rect.top > result.items[1].rect.bottom);
    assert!(close(result.items[2].rect.top, result.items[3].rect.top));
    for entry in &result.items {
        assert!(entry.visible);
    }
    // Real measured widths drive the wrap: no fixed-cell squeeze.
    assert!(close(
        result.items[0].rect.right - result.items[0].rect.left,
        190.0
    ));
}

#[test]
fn vertical_writing_columns_order_left_to_right() {
    let input = input(vec![item(40.0, 80.0); 3]);
    let mut input = input;
    input.options = options().with_writing(WritingMode::VerticalLr);
    let result = layout(&input);
    assert_eq!(result.items.len(), 3);
    assert!(result.viewport_offset.is_none());
    assert!(result.items[0].rect.left < result.items[1].rect.left);
    assert!(result.items[1].rect.left < result.items[2].rect.left);
    for entry in &result.items {
        assert_eq!(entry.writing, WritingMode::VerticalLr);
        assert!(close(entry.rect.right - entry.rect.left, 40.0));
    }
}

#[test]
fn vertical_writing_columns_order_right_to_left() {
    let input = input(vec![item(40.0, 80.0); 3]);
    let mut input = input;
    input.options = options().with_writing(WritingMode::VerticalRl);
    let result = layout(&input);
    assert_eq!(result.items.len(), 3);
    assert!(result.items[0].rect.left > result.items[1].rect.left);
    assert!(result.items[1].rect.left > result.items[2].rect.left);
    for entry in &result.items {
        assert_eq!(entry.writing, WritingMode::VerticalRl);
    }
}

#[test]
fn vertical_writing_pages_at_page_size() {
    let input = input(vec![item(40.0, 80.0); 8]);
    let mut input = input;
    input.options = options().with_writing(WritingMode::VerticalRl);
    input.page_size = 5;
    let result = layout(&input);
    assert_eq!(result.items.len(), 5);
    assert_eq!(result.items[4].writing, WritingMode::VerticalRl);
}

#[test]
fn vertical_wrapping_has_no_displayed_semantics() {
    let input = input(vec![item(40.0, 30.0); 3]);
    let mut input = input;
    input.options = CandidateLayoutOptions {
        orientation: Orientation::Vertical,
        overflow: OverflowBehavior::Wrapping,
        writing_mode: WritingMode::Horizontal,
    };
    let result = layout(&input);
    assert!(result.items.is_empty(), "Vertical+Wrapping is never shown");
}
