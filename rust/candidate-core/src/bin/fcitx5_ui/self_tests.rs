#![deny(unsafe_op_in_unsafe_fn)]

//! Self-tests that drive the real window: UX stages, locale, UI-less presentation, scrolling and interaction.

use super::*;

// ---------------------------------------------------------------------------
// Synthetic preview + self-tests (mixed-binary E2E surface)
// ---------------------------------------------------------------------------
pub(super) fn synthetic_preview(host: &mut Host, scroll_demo: bool) {
    let mut response = KeyResponse::default();
    response.metadata.engine_epoch = 1;
    response.metadata.context_id = 1;
    response.metadata.composition_id = 1;
    response.metadata.revision = 1;
    response.preedit_utf8 = b"ni".to_vec();
    if scroll_demo {
        const WORDS: [&str; 42] = [
            "我", "哦", "窝", "沃", "握", "卧", "涡", "蜗", "渥", "幄", "斡", "龌", "喔", "莴",
            "倭", "硪", "挝", "肟", "偓", "涴", "踒", "猧", "婐", "捰", "瓁", "馧", "焥", "腛",
            "濣", "瞃", "擭", "雘", "臒", "檴", "嚄", "濩", "获", "惑", "豁", "霍", "藿", "镬",
        ];
        response.candidates = (0..60_usize)
            .map(|index| CandidateRecord {
                id: index as u64 + 1,
                label_utf8: if (18..24).contains(&index) {
                    (index - 18 + 1).to_string().into_bytes()
                } else {
                    Vec::new()
                },
                text_utf8: if index < WORDS.len() {
                    WORDS[index].as_bytes().to_vec()
                } else {
                    format!("候选{}", index + 1).into_bytes()
                },
                comment_utf8: Vec::new(),
            })
            .collect();
        response.selected_candidate = 18;
        response.candidate_page = 3;
        response.candidate_page_size = 6;
        response.candidate_bulk = true;
        host.visual_config.scroll_mode = true;
    } else {
        response.candidates = vec![
            CandidateRecord {
                id: 1,
                label_utf8: b"1".to_vec(),
                text_utf8: "输入法".as_bytes().to_vec(),
                comment_utf8: "shūrùfǎ".as_bytes().to_vec(),
            },
            CandidateRecord {
                id: 2,
                label_utf8: b"2".to_vec(),
                text_utf8: "输入".as_bytes().to_vec(),
                comment_utf8: "shūrù".as_bytes().to_vec(),
            },
            CandidateRecord {
                id: 3,
                label_utf8: b"3".to_vec(),
                text_utf8: "中文".as_bytes().to_vec(),
                comment_utf8: "zhōngwén".as_bytes().to_vec(),
            },
        ];
        response.selected_candidate = 0;
        response.candidate_page_size = 3;
        response.candidate_bulk = false;
    }
    response.candidate_end = true;
    // The demo list has a page after this one, as a real list does, so the page arrows show.
    response.candidate_total = response.candidates.len() as u32 + u32::from(!scroll_demo);
    response.candidate_visibility = 1;
    response.caret = CaretRect {
        valid: true,
        left: 100,
        top: 100,
        right: 102,
        bottom: 124,
        dpi: 96,
    };
    host.update(&response);
    host.paint_once();
}

pub(super) fn make_ux_response(
    composition: u64,
    revision: u64,
    locale: &str,
    candidates: Vec<CandidateRecord>,
    caret_left: i32,
) -> KeyResponse {
    let mut response = KeyResponse::default();
    response.metadata.engine_epoch = 1;
    response.metadata.context_id = 80;
    response.metadata.composition_id = composition;
    response.metadata.revision = revision;
    response.status = Status::Ok;
    response.handled = true;
    response.preedit_utf8 = b"ni".to_vec();
    response.content_locale_utf8 = locale.as_bytes().to_vec();
    response.candidate_page_size = candidates.len().max(1) as u32;
    response.candidate_total = candidates.len() as u32;
    response.candidates = candidates;
    response.selected_candidate = 0;
    response.candidate_end = true;
    response.candidate_visibility = 1;
    response.caret = CaretRect {
        valid: true,
        left: caret_left,
        top: 100,
        right: caret_left + 2,
        bottom: 124,
        dpi: 96,
    };
    response.popup_allowed = true;
    response
}

pub(super) fn record(id: u64, label: &str, text: &str, comment: &str) -> CandidateRecord {
    CandidateRecord {
        id,
        label_utf8: label.as_bytes().to_vec(),
        text_utf8: text.as_bytes().to_vec(),
        comment_utf8: comment.as_bytes().to_vec(),
    }
}

pub(super) fn window_width(host: &Host) -> i32 {
    host.panel_bounds()
        .map_or(0, |panel| panel.right - panel.left)
}

/// The `lparam` of a mouse message at a point of the panel.
fn mouse_point(host: &Host, x: f32, y: f32) -> usize {
    let margin = host.shadow_margin() as f32;
    (((y + margin) as u16 as usize) << 16) | ((x + margin) as u16 as usize)
}

pub(super) fn update_and_paint(host: &mut Host, response: KeyResponse) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        host.update(&response);
        host.paint_once()
    }))
    .unwrap_or(false)
}

pub(super) fn run_locale_self_test(host: &mut Host) -> bool {
    let mut response = KeyResponse::default();
    response.metadata.engine_epoch = 1;
    response.metadata.context_id = 51;
    response.metadata.composition_id = 510;
    response.metadata.revision = 1;
    response.status = Status::Ok;
    response.handled = true;
    response.preedit_utf8 = "かな".as_bytes().to_vec();
    response.preedit_caret_utf8 = response.preedit_utf8.len() as u32;
    response.content_locale_utf8 = b"ja-JP".to_vec();
    response.candidates = vec![record(1, "1", "かな", "kana")];
    response.selected_candidate = 0;
    response.candidate_total = 1;
    response.candidate_visibility = 1;
    response.candidate_page_size = 1;
    response.candidate_end = true;
    response.caret = CaretRect {
        valid: true,
        left: 100,
        top: 100,
        right: 102,
        bottom: 124,
        dpi: 96,
    };
    host.update(&response);
    if !wide_eq_ordinal(&host.dwrite_locale, &wide_nul("ja-JP")) {
        eprintln!("candidate locale did not switch to ja-JP");
        return false;
    }
    reload_visual_config(host);
    if !wide_eq_ordinal(&host.dwrite_locale, &wide_nul("ja-JP")) {
        eprintln!("candidate locale was lost during config reflow");
        return false;
    }
    response.metadata.revision = 2;
    response.content_locale_utf8 = b"en-US".to_vec();
    response.candidates = vec![record(1, "1", "alpha", "latin")];
    host.update(&response);
    if !wide_eq_ordinal(&host.dwrite_locale, &wide_nul("en-US")) {
        eprintln!("candidate locale did not switch to en-US");
        return false;
    }
    response.metadata.revision = 3;
    response.content_locale_utf8 = b"../bad".to_vec();
    host.update(&response);
    if wide_eq_ordinal(&host.dwrite_locale, &wide_nul("../bad")) {
        eprintln!("invalid candidate locale was applied");
        return false;
    }
    true
}

pub(super) fn make_uiless_response(
    epoch: u64,
    context: u64,
    composition: u64,
    revision: u64,
    popup_allowed: bool,
    selected: u32,
) -> KeyResponse {
    let mut response = KeyResponse::default();
    response.metadata.engine_epoch = epoch;
    response.metadata.context_id = context;
    response.metadata.composition_id = composition;
    response.metadata.revision = revision;
    response.preedit_utf8 = b"ni".to_vec();
    response.candidates = vec![record(1, "1", "你", "nǐ"), record(2, "2", "呢", "")];
    response.selected_candidate = selected;
    response.candidate_page_size = 2;
    response.candidate_end = true;
    response.candidate_total = 2;
    response.candidate_visibility = 1;
    response.caret = CaretRect {
        valid: true,
        left: 100,
        top: 100,
        right: 102,
        bottom: 124,
        dpi: 96,
    };
    response.popup_allowed = popup_allowed;
    response
}

pub(super) fn run_uiless_presentation_self_test(host: &mut Host) -> bool {
    let mut context_a = make_uiless_response(1, 10, 100, 1, false, 0);
    host.update(&context_a);
    let visible =
        // SAFETY: window is a valid HWND.
        unsafe { IsWindowVisible(host.window) } != 0;
    if visible || !uiless_matches(host, Some(10), Some(0), Some(false)) {
        eprintln!("REG-UILESS-001 hidden popup lost candidate state");
        return false;
    }
    context_a.metadata.revision = 2;
    context_a.selected_candidate = 1;
    host.update(&context_a);
    // SAFETY: host owns a live HWND throughout this self-test.
    if unsafe { IsWindowVisible(host.window) } != 0
        || !uiless_matches(host, Some(10), Some(1), Some(false))
    {
        eprintln!("REG-UILESS-001 hidden selection update failed");
        return false;
    }

    host.update(&make_uiless_response(1, 20, 200, 1, true, 0));
    // SAFETY: host owns a live HWND throughout this self-test.
    if unsafe { IsWindowVisible(host.window) } == 0
        || !uiless_matches(host, Some(20), Some(0), Some(true))
    {
        eprintln!("REG-UILESS-001 policy leaked into normal context");
        return false;
    }

    context_a.metadata.revision = 3;
    host.update(&context_a);
    // SAFETY: host owns a live HWND throughout this self-test.
    if unsafe { IsWindowVisible(host.window) } != 0
        || !uiless_matches(host, Some(10), None, Some(false))
    {
        eprintln!("REG-UILESS-001 context return resurrected popup");
        return false;
    }

    let mut ended = context_a;
    ended.metadata.composition_id = 0;
    ended.metadata.revision = 4;
    ended.preedit_utf8.clear();
    ended.candidates.clear();
    ended.selected_candidate = u32::MAX;
    ended.candidate_page_size = 0;
    ended.candidate_total = 0;
    ended.candidate_visibility = 0;
    host.update(&ended);
    // SAFETY: host owns a live HWND throughout this self-test.
    if unsafe { IsWindowVisible(host.window) } != 0 || host.model.semantic_snapshot().is_some() {
        eprintln!("REG-UILESS-001 composition end retained policy state");
        return false;
    }

    let mut reconnected = make_uiless_response(2, 10, 1, 1, false, 1);
    reconnected.metadata.engine_epoch = 2;
    host.update(&reconnected);
    // SAFETY: host owns a live HWND throughout this self-test.
    if unsafe { IsWindowVisible(host.window) } != 0
        || !uiless_matches(host, Some(10), Some(1), Some(false))
    {
        eprintln!("REG-UILESS-001 reconnect ignored authoritative policy");
        return false;
    }
    true
}

/// Context/selection/policy assertions on the current semantic snapshot.
/// `None` for a field skips the check; `context` `None` value means the
/// snapshot itself must be absent.
pub(super) fn uiless_matches(
    host: &Host,
    context: Option<u64>,
    selected: Option<u32>,
    popup_allowed: Option<bool>,
) -> bool {
    let Some(current) = host.model.semantic_snapshot() else {
        return false;
    };
    if let Some(context) = context {
        if current.identity.context_id != context {
            return false;
        }
    }
    if let Some(selected) = selected {
        if current.selected != Some(selected as usize) {
            return false;
        }
    }
    if let Some(popup_allowed) = popup_allowed {
        if current.popup_allowed != popup_allowed {
            return false;
        }
    }
    true
}

pub(super) fn run_scroll_expansion_self_test(host: &mut Host) -> bool {
    for orientation in [FrameOrientation::Horizontal, FrameOrientation::Vertical] {
        host.dismiss_presentation();
        host.visual_config.scroll_mode = true;
        host.visual_config.orientation = orientation;
        let horizontal = orientation == FrameOrientation::Horizontal;
        let mut response = KeyResponse::default();
        response.metadata.engine_epoch = 1;
        response.metadata.context_id = if horizontal { 41 } else { 42 };
        response.metadata.composition_id = if horizontal { 410 } else { 420 };
        response.metadata.revision = 1;
        response.selected_candidate = 0;
        response.candidate_page = 0;
        response.candidate_page_size = 5;
        response.candidate_bulk = true;
        response.candidate_end = true;
        response.candidate_visibility = 1;
        response.preedit_utf8 = b"ni".to_vec();
        response.caret = CaretRect {
            valid: true,
            left: 100,
            top: 100,
            right: 102,
            bottom: 124,
            dpi: 96,
        };
        response.candidates = (0..30_usize)
            .map(|index| CandidateRecord {
                id: index as u64 + 1,
                label_utf8: if index < 5 {
                    (index + 1).to_string().into_bytes()
                } else {
                    Vec::new()
                },
                text_utf8: format!("候选{}", index + 1).into_bytes(),
                comment_utf8: Vec::new(),
            })
            .collect();
        response.candidate_total = response.candidates.len() as u32;
        host.update(&response);
        let scroll_mode = host.presentation.output().scroll_mode != 0;
        if scroll_mode
            || host.item_rects.len() != response.candidate_page_size as usize
            || host.visible_indices.len() != response.candidate_page_size as usize
        {
            eprintln!(
                "bulk first page expanded before scroll navigation: orientation={} scroll={scroll_mode} rects={} visible={}",
                if horizontal { "horizontal" } else { "vertical" },
                host.item_rects.len(),
                host.visible_indices.len()
            );
            return false;
        }
        response.metadata.revision = 2;
        response.selected_candidate = response.candidate_page_size;
        response.candidate_page = 1;
        for (index, candidate) in response.candidates.iter_mut().enumerate() {
            candidate.label_utf8 = if index >= response.candidate_page_size as usize
                && index < (response.candidate_page_size as usize) * 2
            {
                (index - response.candidate_page_size as usize + 1)
                    .to_string()
                    .into_bytes()
            } else {
                Vec::new()
            };
        }
        host.update(&response);
        let scroll_mode = host.presentation.output().scroll_mode != 0;
        if !scroll_mode
            || host.item_rects.len() <= response.candidate_page_size as usize
            || host.visible_indices.len() <= response.candidate_page_size as usize
        {
            eprintln!(
                "bulk scroll navigation did not expand viewport: orientation={} scroll={scroll_mode} rects={} visible={}",
                if horizontal { "horizontal" } else { "vertical" },
                host.item_rects.len(),
                host.visible_indices.len()
            );
            return false;
        }
    }
    true
}

/// A frame already fits the DPI at the caret, so a move to a monitor with
/// another DPI must not resize the window under it.
fn keeps_frame_on_dpi_change(host: &Host) -> bool {
    const WM_DPICHANGED: u32 = 0x02E0;
    let width = window_width(host);
    let suggested = Rect {
        left: 0,
        top: 0,
        right: width / 2,
        bottom: 20,
    };
    // SAFETY: window is a valid HWND, and `suggested` outlives the call.
    unsafe {
        SendMessageW(
            host.window,
            WM_DPICHANGED,
            (120 << 16) | 120,
            &raw const suggested as isize,
        );
    }
    width > 0 && window_width(host) == width
}

fn click(host: &mut Host, x: f32, y: f32) -> Option<Fcitx5CandidateSelectionIntent> {
    host.click_guard.clear();
    let client_point = mouse_point(host, x, y);
    // SAFETY: window is a valid HWND.
    unsafe {
        KillTimer(host.window, K_CLICK_GUARD_TIMER);
        SendMessageW(
            host.window,
            WM_LBUTTONDOWN,
            MK_LBUTTON,
            client_point as isize,
        );
        SendMessageW(host.window, WM_LBUTTONUP, 0, client_point as isize);
    }
    host.captured_test_intent.take()
}

/// The demo list is on its first page with one more behind it: the next arrow sends the page
/// turn for this composition, and the previous arrow sends nothing.
fn page_arrows_turn_only_where_a_page_is(host: &mut Host) -> Result<(), String> {
    // The scrolling layout expands instead of turning pages; the arrows belong to the others.
    host.visual_config.scroll_mode = false;
    host.visual_config.overflow = FrameOverflow::Paging;
    reflow_current_model(host);
    let pager = host.pager.ok_or("the demo list shows no page arrows")?;
    let composition_id = host
        .model
        .semantic_snapshot()
        .map(|current| current.identity.composition_id)
        .ok_or("the candidate model is gone")?;
    if pager.has_previous || !pager.has_next {
        return Err(format!("the first of two pages shows {pager:?}"));
    }
    let center = |rect: &FRect| {
        (
            (rect.left + rect.right) / 2.0,
            (rect.top + rect.bottom) / 2.0,
        )
    };
    let (x, y) = center(&pager.previous);
    if let Some(intent) = click(host, x, y) {
        return Err(format!(
            "the previous arrow at {x},{y} sent candidate {:#x}",
            intent.candidate_id
        ));
    }
    let (x, y) = center(&pager.next);
    let hit = host.hit_test(x, y);
    if hit != Some(host.item_rects.len() + 1) {
        return Err(format!("the next arrow at {x},{y} hit {hit:?}"));
    }
    // As for a candidate, a session that delivers no mouse messages still proves the dispatch.
    let sent = click(host, x, y)
        .or_else(|| {
            host.click_guard.clear();
            host.dispatch_candidate(hit?);
            host.captured_test_intent.take()
        })
        .map(|intent| intent.candidate_id);
    if sent != Some(PageTurn::Next.candidate_id(composition_id)) {
        return Err(format!(
            "the next arrow at {x},{y} sent {sent:x?}; arrows {pager:?}, candidates {:?}",
            host.item_rects
        ));
    }
    Ok(())
}

pub(super) fn run_interaction_self_test(host: &mut Host) -> bool {
    synthetic_preview(host, false);
    if host.item_rects.len() < 2 || host.visible_indices.len() < 2 {
        eprintln!("interaction self-test has insufficient items");
        return false;
    }
    if !keeps_frame_on_dpi_change(host) {
        eprintln!("a DPI change cut the candidate frame on screen");
        return false;
    }
    let rectangle = host.item_rects[1];
    let x = ((rectangle.left + rectangle.right) / 2.0) as i32;
    let y = ((rectangle.top + rectangle.bottom) / 2.0) as i32;
    let mut screen = Point { x, y };
    // SAFETY: screen is a valid writable POINT.
    if unsafe { ClientToScreen(host.window, &mut screen) } == 0 {
        eprintln!("interaction self-test could not map client point");
        return false;
    }
    // HIT-TEST + activation contracts stay structural (window_host WndProc);
    // this test drives the semantic click path directly.
    let client_point = mouse_point(host, x as f32, y as f32);
    // SAFETY: window is a valid HWND.
    unsafe {
        SendMessageW(
            host.window,
            WM_LBUTTONDOWN,
            MK_LBUTTON,
            client_point as isize,
        );
        SendMessageW(host.window, WM_LBUTTONUP, 0, client_point as isize);
    }
    let captured = host
        .captured_test_intent
        .take()
        .filter(|intent| selection_intent_valid(*intent) && intent.candidate_id == 2);
    if captured.is_none() {
        host.click_guard.clear();
        // SAFETY: window is a valid HWND.
        unsafe { KillTimer(host.window, K_CLICK_GUARD_TIMER) };
        if !host.dispatch_candidate(1)
            || !host
                .captured_test_intent
                .is_some_and(|intent| selection_intent_valid(intent) && intent.candidate_id == 2)
        {
            eprintln!("interaction self-test did not capture candidate 2");
            return false;
        }
        host.captured_test_intent = None;
    }
    if let Err(error) = page_arrows_turn_only_where_a_page_is(host) {
        eprintln!("interaction self-test: {error}");
        return false;
    }
    let Some(current) = host.model.semantic_snapshot() else {
        eprintln!("interaction self-test lost candidate model");
        return false;
    };
    let dismiss = candidate_dismiss_message();
    // SAFETY: window is a valid HWND.
    unsafe {
        SendMessageW(
            host.window,
            dismiss,
            host.focus_target_process_id() as usize,
            (current.identity.context_id + 1) as isize,
        );
    }
    // SAFETY: host owns a live HWND throughout this self-test.
    if unsafe { IsWindowVisible(host.window) } == 0 {
        eprintln!("interaction self-test dismissed the wrong context");
        return false;
    }
    // SAFETY: window is a valid HWND.
    unsafe {
        SendMessageW(
            host.window,
            dismiss,
            host.focus_target_process_id() as usize,
            current.identity.context_id as isize,
        );
    }
    // SAFETY: host owns a live HWND throughout this self-test.
    if unsafe { IsWindowVisible(host.window) } != 0 {
        eprintln!("interaction self-test did not dismiss the matching context");
        return false;
    }
    true
}

#[path = "self_tests/candidate_ux.rs"]
mod candidate_ux;
pub(crate) use candidate_ux::*;
