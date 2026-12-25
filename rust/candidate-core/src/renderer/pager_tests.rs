#![forbid(unsafe_code)]

use super::tests::{candidates, geometry, theme, vertical_input};
use super::*;
use crate::axis_layout::layout as axis_layout;

fn button(left: f32) -> Rect {
    Rect {
        left,
        top: 30.0,
        right: left + 20.0,
        bottom: 50.0,
    }
}

/// Darkest green channel inside a button, where the chevron is.
fn darkest(output: &RenderWindowOutput, rect: &Rect) -> u8 {
    let mut darkest = u8::MAX;
    for y in rect.top as u32..rect.bottom as u32 {
        for x in rect.left as u32..rect.right as u32 {
            darkest = darkest.min(output.pixel(x, y).unwrap()[1]);
        }
    }
    darkest
}

#[test]
fn page_arrows_show_which_way_the_list_turns() {
    let axis = axis_layout(&vertical_input(&[(200.0, 24.0); 3]));
    let pager = Pager {
        previous: button(150.0),
        next: button(170.0),
        has_previous: false,
        has_next: true,
        vertical: false,
    };
    let render = |pager_hovered| {
        render_candidate_window(&RenderWindowInput {
            axis_result: &axis,
            candidates: &candidates(),
            theme: &theme(),
            geometry: &geometry(),
            font_family: "Microsoft YaHei UI",
            preedit: None,
            dpi_scale: 1.0,
            high_contrast: false,
            selected: None,
            hovered: None,
            pager: Some(pager),
            pager_hovered,
        })
    };
    let output = render(None);
    let enabled = darkest(&output, &pager.next);
    let disabled = darkest(&output, &pager.previous);
    assert!(
        enabled < 190,
        "the arrow that can turn is drawn in the label color (got {enabled})"
    );
    assert!(
        disabled > enabled + 30 && disabled < 250,
        "the arrow that cannot turn is faint but there (got {disabled}, enabled {enabled})"
    );
    let corner = |output: &RenderWindowOutput, rect: &Rect| {
        output
            .pixel(rect.left as u32 + 4, rect.top as u32 + 4)
            .unwrap()
    };
    assert!(corner(&output, &pager.next)[2] >= 250, "no tint at rest");
    let hovered = render(Some(PageTurn::Next));
    let tint = corner(&hovered, &pager.next);
    assert!(
        tint[2] < 250 && tint[1] > tint[2],
        "the arrow under the pointer gets the hover tint (got BGRA {tint:?})"
    );
    let disabled_hover = render(Some(PageTurn::Previous));
    assert!(
        corner(&disabled_hover, &pager.previous)[2] >= 250,
        "an arrow that cannot turn does not react to the pointer"
    );
}
