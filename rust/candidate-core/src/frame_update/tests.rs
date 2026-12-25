#![forbid(unsafe_code)]

use super::*;
use fcitx5_protocol_core::{CandidateRecord, Metadata, Status};

pub(super) fn config() -> FrameConfig {
    FrameConfig {
        orientation: FrameOrientation::Automatic,
        overflow: FrameOverflow::Paging,
        writing: FrameWriting::Horizontal,
        preedit_panel: true,
        label_style: 1,
        label_visible: true,
        scroll_mode: false,
        max_width_dip: 720.0,
        padding_x_dip: 10.0,
        padding_y_dip: 8.0,
        row_gap_dip: 8.0,
        column_gap_dip: 10.0,
        item_padding_x_dip: 12.0,
        item_padding_y_dip: 8.0,
        label_gap_dip: 6.0,
        font_size_dip: 14.0,
        label_font_scale: 0.8,
        annotation_font_scale: 0.8,
    }
}

pub(super) fn response() -> KeyResponse {
    KeyResponse {
        metadata: Metadata {
            request_id: 1,
            engine_epoch: 9,
            session_id: 1,
            context_id: 2,
            composition_id: 3,
            revision: 4,
            ..Metadata::default()
        },
        status: Status::Ok,
        handled: true,
        preedit_utf8: b"ni".to_vec(),
        candidates: vec![
            CandidateRecord {
                id: 1,
                label_utf8: b"1".to_vec(),
                text_utf8: "你".as_bytes().to_vec(),
                comment_utf8: "nǐ".as_bytes().to_vec(),
            },
            CandidateRecord {
                id: 2,
                label_utf8: b"2".to_vec(),
                text_utf8: "好".as_bytes().to_vec(),
                comment_utf8: Vec::new(),
            },
        ],
        selected_candidate: 0,
        candidate_total: 2,
        candidate_visibility: 1,
        candidate_page_size: 5,
        candidate_end: true,
        caret: fcitx5_protocol_core::CaretRect {
            valid: true,
            left: 100,
            top: 100,
            right: 102,
            bottom: 124,
            dpi: 96,
        },
        ..KeyResponse::default()
    }
}

pub(super) fn work_area() -> Rect {
    Rect {
        left: 0.0,
        top: 0.0,
        right: 1920.0,
        bottom: 1040.0,
    }
}

#[test]
fn frame_update_proceeds_through_the_frozen_sequence() {
    let mut model = CandidateModel::default();
    let mut presentation = CandidatePresentationState::default();
    let mut scroll = CandidateScrollState::default();
    let mut click_guard = CandidateClickGuardState::default();
    let mut focus_watch = CandidateFocusWatchState::default();
    let mut arena = CandidateVisualArena::default();
    let mut measure = MeasureEngine::new();
    let mut last_caret = FrameCaret::default();
    let configured: Vec<String> = Vec::new();
    let mut state = FrameState {
        model: &mut model,
        presentation: &mut presentation,
        scroll: &mut scroll,
        click_guard: &mut click_guard,
        focus_watch: &mut focus_watch,
        arena: &mut arena,
        measure: &mut measure,
        content_locale: "en-US",
        configured_labels: &configured,
    };
    let outcome = frame_update(
        &mut state,
        config(),
        &response(),
        &mut last_caret,
        work_area(),
        4321,
    );
    let FrameUpdateOutcome::Proceed(outputs) = outcome else {
        panic!("expected Proceed, got {outcome:?}");
    };
    assert_eq!(outputs.font_scale, 1.0);
    assert_eq!(outputs.visible_indices.len(), 2);
    assert_eq!(outputs.item_rects.len(), 2);
    assert!(outputs.window_width > 0.0 && outputs.window_height > 0.0);
    assert!(
        outputs.window_left + outputs.window_width <= work_area().right + f32::EPSILON,
        "window clamped into the work area"
    );
    assert!(outputs.preedit_panel.is_some(), "panel preedit present");
    assert_eq!(outputs.preedit_utf8, b"ni".to_vec());
    assert!(!outputs.has_scrollbar);
    // Focus watch captured the presented target.
    assert_eq!(state.focus_watch.target(), 4321);
}

#[test]
fn frame_update_ignores_stale_revisions() {
    let mut model = CandidateModel::default();
    // Seed a newer revision.
    let seed = response();
    let newer = KeyResponse {
        metadata: Metadata {
            revision: 9,
            ..seed.metadata
        },
        ..seed.clone()
    };
    let mut presentation = CandidatePresentationState::default();
    let mut scroll = CandidateScrollState::default();
    let mut click_guard = CandidateClickGuardState::default();
    let mut focus_watch = CandidateFocusWatchState::default();
    let mut arena = CandidateVisualArena::default();
    let mut measure = MeasureEngine::new();
    let mut last_caret = FrameCaret::default();
    let configured: Vec<String> = Vec::new();
    {
        let mut state = FrameState {
            model: &mut model,
            presentation: &mut presentation,
            scroll: &mut scroll,
            click_guard: &mut click_guard,
            focus_watch: &mut focus_watch,
            arena: &mut arena,
            measure: &mut measure,
            content_locale: "en-US",
            configured_labels: &configured,
        };
        assert!(matches!(
            frame_update(
                &mut state,
                config(),
                &newer,
                &mut last_caret,
                work_area(),
                1
            ),
            FrameUpdateOutcome::Proceed(_)
        ));
    }
    // Now the older revision (4 < 9) must be ignored.
    let mut state = FrameState {
        model: &mut model,
        presentation: &mut presentation,
        scroll: &mut scroll,
        click_guard: &mut click_guard,
        focus_watch: &mut focus_watch,
        arena: &mut arena,
        measure: &mut measure,
        content_locale: "en-US",
        configured_labels: &configured,
    };
    assert!(matches!(
        frame_update(&mut state, config(), &seed, &mut last_caret, work_area(), 1),
        FrameUpdateOutcome::Ignored
    ));
}

#[test]
fn frame_update_hides_when_popup_blocked() {
    let blocked = KeyResponse {
        popup_allowed: false,
        ..response()
    };
    let mut model = CandidateModel::default();
    let mut presentation = CandidatePresentationState::default();
    let mut scroll = CandidateScrollState::default();
    let mut click_guard = CandidateClickGuardState::default();
    let mut focus_watch = CandidateFocusWatchState::default();
    let mut arena = CandidateVisualArena::default();
    let mut measure = MeasureEngine::new();
    let mut last_caret = FrameCaret::default();
    let configured: Vec<String> = Vec::new();
    let mut state = FrameState {
        model: &mut model,
        presentation: &mut presentation,
        scroll: &mut scroll,
        click_guard: &mut click_guard,
        focus_watch: &mut focus_watch,
        arena: &mut arena,
        measure: &mut measure,
        content_locale: "en-US",
        configured_labels: &configured,
    };
    assert!(matches!(
        frame_update(
            &mut state,
            config(),
            &blocked,
            &mut last_caret,
            work_area(),
            1
        ),
        FrameUpdateOutcome::HidePopup
    ));
}

#[test]
fn frame_update_dismisses_hidden_visibility() {
    // Frozen model contract: a Hidden snapshot carries no candidates.
    let hidden = KeyResponse {
        candidate_visibility: 0,
        candidates: Vec::new(),
        selected_candidate: u32::MAX,
        ..response()
    };
    let mut model = CandidateModel::default();
    let mut presentation = CandidatePresentationState::default();
    let mut scroll = CandidateScrollState::default();
    let mut click_guard = CandidateClickGuardState::default();
    let mut focus_watch = CandidateFocusWatchState::default();
    let mut arena = CandidateVisualArena::default();
    let mut measure = MeasureEngine::new();
    let mut last_caret = FrameCaret::default();
    let configured: Vec<String> = Vec::new();
    let mut state = FrameState {
        model: &mut model,
        presentation: &mut presentation,
        scroll: &mut scroll,
        click_guard: &mut click_guard,
        focus_watch: &mut focus_watch,
        arena: &mut arena,
        measure: &mut measure,
        content_locale: "en-US",
        configured_labels: &configured,
    };
    let outcome = frame_update(
        &mut state,
        config(),
        &hidden,
        &mut last_caret,
        work_area(),
        1,
    );
    assert!(
        matches!(outcome, FrameUpdateOutcome::Dismiss),
        "expected Dismiss, got {outcome:?}"
    );
}

#[test]
fn frame_update_hides_stale_composition_candidates_after_backspace() {
    let stale = KeyResponse {
        preedit_utf8: Vec::new(),
        candidate_visibility: 1,
        ..response()
    };
    let mut model = CandidateModel::default();
    let mut presentation = CandidatePresentationState::default();
    let mut scroll = CandidateScrollState::default();
    let mut click_guard = CandidateClickGuardState::default();
    let mut focus_watch = CandidateFocusWatchState::default();
    let mut arena = CandidateVisualArena::default();
    let mut measure = MeasureEngine::new();
    let mut last_caret = FrameCaret::default();
    let configured = Vec::new();
    let mut state = FrameState {
        model: &mut model,
        presentation: &mut presentation,
        scroll: &mut scroll,
        click_guard: &mut click_guard,
        focus_watch: &mut focus_watch,
        arena: &mut arena,
        measure: &mut measure,
        content_locale: "en-US",
        configured_labels: &configured,
    };
    assert!(matches!(
        frame_update(
            &mut state,
            config(),
            &stale,
            &mut last_caret,
            work_area(),
            1,
        ),
        FrameUpdateOutcome::HidePopup
    ));
}

#[test]
fn horizontal_measurement_stays_inside_narrow_work_area_at_high_dpi() {
    let mut long_response = response();
    long_response.metadata.revision = 10;
    long_response.candidate_page_size = 2;
    long_response.candidate_total = 2;
    long_response.caret.dpi = 144;
    long_response.candidates = vec![
        CandidateRecord {
            id: 1,
            label_utf8: b"1".to_vec(),
            text_utf8: b"candidate with a deliberately long text value".to_vec(),
            comment_utf8: b"annotation that remains inside the candidate cell".to_vec(),
        },
        CandidateRecord {
            id: 2,
            label_utf8: b"2".to_vec(),
            text_utf8: b"short".to_vec(),
            comment_utf8: Vec::new(),
        },
    ];

    let mut narrow_config = config();
    narrow_config.orientation = FrameOrientation::Horizontal;
    narrow_config.max_width_dip = 720.0;
    narrow_config.scroll_mode = false;
    narrow_config.font_size_dip = 27.0;
    let narrow_work_area = Rect {
        left: 0.0,
        top: 0.0,
        right: 1024.0,
        bottom: 4000.0,
    };

    let mut model = CandidateModel::default();
    let mut presentation = CandidatePresentationState::default();
    let mut scroll = CandidateScrollState::default();
    let mut click_guard = CandidateClickGuardState::default();
    let mut focus_watch = CandidateFocusWatchState::default();
    let mut arena = CandidateVisualArena::default();
    let mut measure = MeasureEngine::new();
    let mut last_caret = FrameCaret::default();
    let configured: Vec<String> = Vec::new();
    let mut state = FrameState {
        model: &mut model,
        presentation: &mut presentation,
        scroll: &mut scroll,
        click_guard: &mut click_guard,
        focus_watch: &mut focus_watch,
        arena: &mut arena,
        measure: &mut measure,
        content_locale: "en-US",
        configured_labels: &configured,
    };

    let FrameUpdateOutcome::Proceed(outputs) = frame_update(
        &mut state,
        narrow_config,
        &long_response,
        &mut last_caret,
        narrow_work_area,
        4321,
    ) else {
        panic!("expected Proceed for long candidate geometry regression");
    };
    assert!(outputs.window_width <= narrow_work_area.right + f32::EPSILON);
    assert!(
        outputs.visible_indices.contains(&0),
        "selected candidate must remain visible: {:?}",
        outputs.visible_indices
    );
    for rect in &outputs.item_rects {
        assert!(
            rect.left >= -f32::EPSILON
                && rect.top >= -f32::EPSILON
                && rect.right <= outputs.window_width + f32::EPSILON
                && rect.bottom <= outputs.window_height + f32::EPSILON,
            "item rect must stay inside client window: rect={rect:?}, window={}x{}",
            outputs.window_width,
            outputs.window_height
        );
        assert!(
            rect.right >= rect.left && rect.bottom >= rect.top,
            "item rect must have non-negative area: {rect:?}"
        );
    }
}

fn proceed(config: FrameConfig, response: &KeyResponse) -> FrameUpdateOutputs {
    let mut model = CandidateModel::default();
    let mut presentation = CandidatePresentationState::default();
    let mut scroll = CandidateScrollState::default();
    let mut click_guard = CandidateClickGuardState::default();
    let mut focus_watch = CandidateFocusWatchState::default();
    let mut arena = CandidateVisualArena::default();
    let mut measure = MeasureEngine::new();
    let mut last_caret = FrameCaret::default();
    let configured: Vec<String> = Vec::new();
    let mut state = FrameState {
        model: &mut model,
        presentation: &mut presentation,
        scroll: &mut scroll,
        click_guard: &mut click_guard,
        focus_watch: &mut focus_watch,
        arena: &mut arena,
        measure: &mut measure,
        content_locale: "en-US",
        configured_labels: &configured,
    };
    match frame_update(
        &mut state,
        config,
        response,
        &mut last_caret,
        work_area(),
        7,
    ) {
        FrameUpdateOutcome::Proceed(outputs) => outputs,
        other => panic!("the frame should proceed, got {other:?}"),
    }
}

#[test]
fn a_row_with_more_pages_gets_arrows_at_its_end() {
    let config = FrameConfig {
        orientation: FrameOrientation::Horizontal,
        ..config()
    };
    let single = proceed(config, &response());
    assert_eq!(single.pager, None, "one page needs no arrows");

    let paged = proceed(
        config,
        &KeyResponse {
            candidate_total: 3,
            ..response()
        },
    );
    let pager = paged.pager.expect("a list with a later page shows arrows");
    assert!(!pager.has_previous && pager.has_next && !pager.vertical);
    assert_eq!(paged.item_rects.len(), 2);
    assert_eq!(paged.visible_indices, vec![0, 1]);
    assert!(pager.previous.left >= paged.item_rects[1].right);
    assert!(pager.next.left >= pager.previous.right);
    assert!(pager.next.right <= paged.window_width);
    assert!(paged.window_width > single.window_width);
    assert_eq!(
        paged.window_height, single.window_height,
        "the arrows do not change the row's height"
    );
    assert_eq!(paged.item_rects[0], single.item_rects[0]);
}

#[test]
fn a_list_with_more_pages_gets_arrows_below_it() {
    let config = FrameConfig {
        orientation: FrameOrientation::Vertical,
        ..config()
    };
    let single = proceed(config, &response());
    let paged = proceed(
        config,
        &KeyResponse {
            candidate_page: 1,
            ..response()
        },
    );
    let pager = paged
        .pager
        .expect("a list with an earlier page shows arrows");
    assert!(pager.has_previous && !pager.has_next && pager.vertical);
    assert_eq!(paged.item_rects, single.item_rects);
    assert!(pager.previous.top >= paged.item_rects[1].bottom);
    assert!(pager.next.bottom <= paged.window_height);
    assert!(pager.next.right <= paged.window_width);
    assert!(paged.window_height > single.window_height);
}

#[test]
fn the_scrolling_grid_has_no_arrows() {
    let outputs = proceed(
        FrameConfig {
            scroll_mode: true,
            overflow: FrameOverflow::Scrolling,
            ..config()
        },
        &KeyResponse {
            candidate_total: 3,
            ..response()
        },
    );
    assert_eq!(outputs.pager, None);
}
