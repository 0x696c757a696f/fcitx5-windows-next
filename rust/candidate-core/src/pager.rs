#![forbid(unsafe_code)]

//! The candidate window's page arrows: when they show, where they sit, and what a click sends.
//!
//! The engine sends no dedicated paging state. A page-local list reports a page above zero when
//! earlier pages exist and a total above its candidate count when later ones do; a list published
//! in bulk is paged here, so its position inside the published candidates says both.

use crate::{Rect, Size};

/// Low byte of a candidate id that asks the engine for the previous page. Real candidates use
/// their index plus one, which stays below these two values.
const PREVIOUS_PAGE_CODE: u64 = 0xfe;
/// Low byte of a candidate id that asks the engine for the next page.
const NEXT_PAGE_CODE: u64 = 0xff;
// A candidate's id ends in its index plus one, and a response carries at most this many.
const _: () = assert!(PREVIOUS_PAGE_CODE > fcitx5_protocol_core::MAX_CANDIDATES as u64);

/// One of the two page arrows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PageTurn {
    Previous,
    Next,
}

impl PageTurn {
    /// The candidate id that asks the engine to turn the page of `composition_id`.
    #[must_use]
    pub fn candidate_id(self, composition_id: u64) -> u64 {
        let code = match self {
            Self::Previous => PREVIOUS_PAGE_CODE,
            Self::Next => NEXT_PAGE_CODE,
        };
        (composition_id << 8) | code
    }
}

/// What the frame knows about the candidate list's pages.
#[derive(Clone, Copy, Debug, Default)]
pub struct PageState {
    /// The engine published the whole list and this side shows one page of it.
    pub bulk: bool,
    pub page: u32,
    pub total: u32,
    /// Candidates the engine sent.
    pub candidate_count: usize,
    /// First candidate of the shown page and the page's length.
    pub shown_start: usize,
    pub shown_count: usize,
}

impl PageState {
    /// Whether a page precedes and whether one follows.
    #[must_use]
    pub fn turns(self) -> (bool, bool) {
        if self.bulk {
            (
                self.shown_start > 0,
                self.shown_start.saturating_add(self.shown_count) < self.candidate_count,
            )
        } else {
            (self.page > 0, self.total as usize > self.candidate_count)
        }
    }
}

/// Window-local arrow buttons of one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pager {
    pub previous: Rect,
    pub next: Rect,
    pub has_previous: bool,
    pub has_next: bool,
    /// The arrows point up and down, below a one-column list; otherwise left and right.
    pub vertical: bool,
}

impl Pager {
    /// The arrow under the point, when that arrow can turn the page.
    #[must_use]
    pub fn hit(&self, x: f32, y: f32) -> Option<PageTurn> {
        let inside =
            |rect: &Rect| x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom;
        if self.has_previous && inside(&self.previous) {
            Some(PageTurn::Previous)
        } else if self.has_next && inside(&self.next) {
            Some(PageTurn::Next)
        } else {
            None
        }
    }
}

/// Side of one square arrow button for a candidate font of `font_size`.
#[must_use]
pub fn button_side(font_size: f32) -> f32 {
    (font_size * 1.25).round().max(8.0)
}

/// Size the two buttons take in the layout, as a measured item (item padding included).
#[must_use]
pub fn layout_size(font_size: f32, item_padding_x: f32, item_padding_y: f32) -> Size {
    let side = button_side(font_size);
    Size {
        width: side * 2.0 + item_padding_x.max(0.0) * 2.0,
        height: side + item_padding_y.max(0.0) * 2.0,
    }
}

/// Places the buttons in the content rect the layout gave them, centered on its height. Beside
/// a horizontal row they start where the slot does; below a list they sit at the trailing end.
#[must_use]
pub fn place(
    slot: Rect,
    window_width: f32,
    font_size: f32,
    horizontal: bool,
    turns: (bool, bool),
) -> Pager {
    let side = button_side(font_size);
    let top = ((slot.top + slot.bottom - side) * 0.5).round();
    let left = if horizontal {
        slot.left
    } else {
        // Mirror the list's leading margin, as the widened rows do.
        (window_width - slot.left - side * 2.0).max(slot.left)
    };
    let button = |left: f32| Rect {
        left,
        top,
        right: left + side,
        bottom: top + side,
    };
    Pager {
        previous: button(left),
        next: button(left + side),
        has_previous: turns.0,
        has_next: turns.1,
        vertical: !horizontal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_local_list_reads_its_turns_from_page_and_total() {
        let state = |page, total| PageState {
            page,
            total,
            candidate_count: 5,
            shown_count: 5,
            ..PageState::default()
        };
        assert_eq!(state(0, 5).turns(), (false, false));
        assert_eq!(state(0, 6).turns(), (false, true));
        assert_eq!(state(2, 6).turns(), (true, true));
        assert_eq!(state(1, 5).turns(), (true, false));
    }

    #[test]
    fn a_bulk_list_reads_its_turns_from_the_shown_page() {
        let state = |shown_start| PageState {
            bulk: true,
            total: 400,
            candidate_count: 12,
            shown_start,
            shown_count: 5,
            ..PageState::default()
        };
        assert_eq!(state(0).turns(), (false, true));
        assert_eq!(state(5).turns(), (true, true));
        assert_eq!(state(7).turns(), (true, false));
    }

    #[test]
    fn page_ids_keep_the_composition_and_stay_above_candidate_indices() {
        assert_eq!(PageTurn::Previous.candidate_id(7), (7 << 8) | 0xfe);
        assert_eq!(PageTurn::Next.candidate_id(7), (7 << 8) | 0xff);
    }

    #[test]
    fn only_an_arrow_that_can_turn_is_hit() {
        let slot = Rect {
            left: 100.0,
            top: 8.0,
            right: 140.0,
            bottom: 32.0,
        };
        let pager = place(slot, 150.0, 16.0, true, (false, true));
        assert_eq!(pager.previous.left, 100.0);
        assert_eq!(pager.next.left, 120.0);
        // Centered on the slot, which is as tall as the candidate row.
        assert_eq!(pager.previous.top, 10.0);
        assert_eq!(pager.hit(105.0, 15.0), None);
        assert_eq!(pager.hit(125.0, 15.0), Some(PageTurn::Next));
        assert_eq!(pager.hit(125.0, 35.0), None);
    }

    #[test]
    fn below_a_list_the_arrows_sit_at_the_trailing_end() {
        let slot = Rect {
            left: 8.0,
            top: 100.0,
            right: 48.0,
            bottom: 120.0,
        };
        let pager = place(slot, 200.0, 16.0, false, (true, true));
        assert!(pager.vertical);
        assert_eq!(pager.next.right, 192.0);
        assert_eq!(pager.previous.top, 100.0);
    }
}
