#![forbid(unsafe_code)]

//! The candidate layout choices of the Appearance page.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// UI-side mirror of the legacy single `layout_type` string Config Core still
/// persists. Decoded once from the snapshot and re-encoded on every change.
pub(super) enum CandidateLayoutMode {
    Automatic,
    Stacked,
    Flow,
    Scroll,
    VerticalText,
}

/// UI-side mirror of `fcitx5_config_core::CandidateOrientation`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum CandidateLayoutOrientation {
    #[default]
    Horizontal,
    Vertical,
}

/// UI-side mirror of `fcitx5_config_core::OverflowBehavior`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum CandidateLayoutOverflow {
    #[default]
    Paging,
    Scrolling,
    Wrapping,
}

/// UI-side mirror of `fcitx5_config_core::WritingMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum CandidateWritingMode {
    #[default]
    Horizontal,
    VerticalRl,
    VerticalLr,
}

/// The two-axis UI state decoded from the legacy `layout_type` string exactly
/// as `fcitx5_config_core::decode_candidate_layout_options` decodes it, plus
/// the explicit writing-mode axis that legacy maps onto `vertical_text`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct CandidateLayoutUiOptions {
    pub(super) orientation: CandidateLayoutOrientation,
    pub(super) overflow: CandidateLayoutOverflow,
    pub(super) writing_mode: CandidateWritingMode,
    pub(super) scroll_direction: ScrollDirection,
    pub(super) vertical_text_column_direction: VerticalTextColumnDirection,
}

impl CandidateLayoutUiOptions {
    /// Encodes back to the single legacy `layout_type` string Config Core
    /// accepts, mirroring the decode table: V+Paging→stacked, H+Wrapping→flow,
    /// (H|V)+Scrolling→scroll, VerticalRl/Lr→vertical_text, H+Paging→automatic.
    pub(super) fn layout_type(self) -> &'static str {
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
    pub(super) fn options(self) -> CandidateLayoutUiOptions {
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
