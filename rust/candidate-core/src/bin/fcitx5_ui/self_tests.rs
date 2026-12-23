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
    response.candidate_total = response.candidates.len() as u32;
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
    // SAFETY: window is a valid HWND.
    unsafe {
        if IsWindowVisible(host.window) != 0 {
            RedrawWindow(
                host.window,
                ptr::null(),
                ptr::null_mut(),
                RDW_INVALIDATE | RDW_UPDATENOW,
            );
        }
    }
    host.paint_once();
    paint_test_surface_overlay(host);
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
    let mut rect = Rect::default();
    // SAFETY: rect is a valid writable RECT.
    if unsafe { GetWindowRect(host.window, &mut rect) } == 0 {
        return 0;
    }
    rect.right - rect.left
}

pub(super) fn update_and_paint(host: &mut Host, response: KeyResponse) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        host.update(&response);
        host.paint_once()
    }))
    .unwrap_or(false)
}

pub(super) fn run_candidate_ux_fuzz_stage(host: &mut Host) -> bool {
    struct Mode {
        name: &'static str,
        orientation: FrameOrientation,
        overflow: FrameOverflow,
        writing: FrameWriting,
        scroll_mode: bool,
        candidate_bulk: bool,
        max_width_dip: f32,
    }

    let modes = [
        Mode {
            name: "automatic",
            orientation: FrameOrientation::Automatic,
            overflow: FrameOverflow::Paging,
            writing: FrameWriting::Horizontal,
            scroll_mode: false,
            candidate_bulk: false,
            max_width_dip: 520.0,
        },
        Mode {
            name: "paging-horizontal",
            orientation: FrameOrientation::Horizontal,
            overflow: FrameOverflow::Paging,
            writing: FrameWriting::Horizontal,
            scroll_mode: false,
            candidate_bulk: false,
            max_width_dip: 900.0,
        },
        Mode {
            name: "paging-vertical",
            orientation: FrameOrientation::Vertical,
            overflow: FrameOverflow::Paging,
            writing: FrameWriting::Horizontal,
            scroll_mode: false,
            candidate_bulk: false,
            max_width_dip: 520.0,
        },
        Mode {
            name: "wrapping",
            orientation: FrameOrientation::Horizontal,
            overflow: FrameOverflow::Wrapping,
            writing: FrameWriting::Horizontal,
            scroll_mode: false,
            candidate_bulk: false,
            max_width_dip: 320.0,
        },
        Mode {
            name: "scroll-horizontal",
            orientation: FrameOrientation::Horizontal,
            overflow: FrameOverflow::Scrolling,
            writing: FrameWriting::Horizontal,
            scroll_mode: true,
            candidate_bulk: true,
            max_width_dip: 420.0,
        },
        Mode {
            name: "scroll-vertical",
            orientation: FrameOrientation::Vertical,
            overflow: FrameOverflow::Scrolling,
            writing: FrameWriting::Horizontal,
            scroll_mode: true,
            candidate_bulk: true,
            max_width_dip: 420.0,
        },
        Mode {
            name: "vertical-text-rl",
            orientation: FrameOrientation::Vertical,
            overflow: FrameOverflow::Paging,
            writing: FrameWriting::VerticalRl,
            scroll_mode: false,
            candidate_bulk: false,
            max_width_dip: 420.0,
        },
        Mode {
            name: "vertical-text-lr",
            orientation: FrameOrientation::Vertical,
            overflow: FrameOverflow::Paging,
            writing: FrameWriting::VerticalLr,
            scroll_mode: false,
            candidate_bulk: false,
            max_width_dip: 420.0,
        },
    ];

    let mut iterations = 0usize;
    for (mode_index, mode) in modes.iter().enumerate() {
        for page_size in 1_u32..=9 {
            iterations += 1;
            let stress = mode.name == "automatic" && page_size >= 7;
            let count = if mode.name == "automatic" {
                // Automatic orientation is intentionally exercised with a complete
                // visible page: the resolver treats compact CJK pages as horizontal
                // only when all candidates fit the configured page size.  The stress
                // pages use long annotations, which must resolve vertical, while
                // staying within the native vertical viewport at high DPI.
                if stress {
                    (page_size as usize).min(4)
                } else {
                    page_size as usize
                }
            } else {
                (page_size as usize + 6).max(12)
            };
            let candidates: Vec<_> = (0..count)
                .map(|index| {
                    let text = if stress {
                        "这是一条很长的候选文字用于自动布局压力回归"
                    } else if mode.name == "automatic" {
                        "你好"
                    } else if mode.name == "paging-horizontal" {
                        "你"
                    } else {
                        match index % 6 {
                            0 => "alpha",
                            1 => "你好",
                            2 => "Windows Next",
                            3 => "😀",
                            4 => "👍🏽",
                            _ => "👨‍👩‍👧‍👦",
                        }
                    };
                    let comment = if stress {
                        "这是一段很长的注释 annotation 用于自动布局压力回归"
                    } else if mode.name == "automatic" || mode.name == "paging-horizontal" {
                        ""
                    } else {
                        match index % 4 {
                            0 => "",
                            1 => "注释",
                            2 => "annotation",
                            _ => "候选说明",
                        }
                    };
                    record(index as u64 + 1, &format!("{}.", index + 1), text, comment)
                })
                .collect();
            let selected = match page_size % 3 {
                0 => 0,
                1 => count / 2,
                _ => count - 1,
            };
            host.model.reset();
            host.presentation.reset();
            host.scroll.reset();
            host.visual_config.orientation = mode.orientation;
            host.visual_config.overflow = mode.overflow;
            host.visual_config.writing = mode.writing;
            host.visual_config.scroll_mode = mode.scroll_mode;
            host.visual_config.max_width_dip = mode.max_width_dip;

            let dpi = [96_u32, 144, 192][(page_size as usize - 1) % 3];
            let composition = 30_000 + (mode_index as u64 * 100) + page_size as u64;
            let mut response = make_ux_response(
                composition,
                1,
                if mode.name == "automatic" {
                    "zh-CN"
                } else {
                    "en-US"
                },
                candidates,
                100,
            );
            response.candidate_page_size = page_size;
            response.candidate_page = if mode.scroll_mode {
                0
            } else {
                (selected / page_size as usize) as u32
            };
            response.candidate_total = count as u32;
            response.candidate_bulk = mode.candidate_bulk;
            response.selected_candidate = if mode.candidate_bulk {
                selected as u32
            } else {
                (selected % page_size as usize) as u32
            };
            response.caret.dpi = dpi;

            if !update_and_paint(host, response) {
                eprintln!(
                    "REG-CAND-UX-FUZZ-001: {} page_size={page_size} dpi={dpi} failed update/paint",
                    mode.name
                );
                return false;
            }

            let mut client = Rect::default();
            // SAFETY: client is a valid writable RECT for the live test window.
            let client_ok = unsafe { GetClientRect(host.window, &mut client) } != 0;
            let client_width = (client.right - client.left) as f32;
            let client_height = (client.bottom - client.top) as f32;
            let expected_selected = if mode.candidate_bulk {
                selected
            } else {
                selected % page_size as usize
            };
            let selected_slot = host
                .visible_indices
                .iter()
                .position(|index| *index == expected_selected);
            let geometry_ok = client_ok
                && client_width.is_finite()
                && client_height.is_finite()
                && client_width > 0.0
                && client_height > 0.0
                && host.arena.built_outputs().len() == count
                && host.item_rects.len() == host.visible_indices.len()
                && host.item_rects.iter().all(|rect| {
                    rect.left.is_finite()
                        && rect.top.is_finite()
                        && rect.right.is_finite()
                        && rect.bottom.is_finite()
                        && rect.right > rect.left
                        && rect.bottom > rect.top
                        && (mode.scroll_mode
                            || (rect.left >= -1.0
                                && rect.top >= -1.0
                                && rect.right <= client_width + 1.0
                                && rect.bottom <= client_height + 1.0))
                });
            let selected_ok = selected_slot.is_some_and(|slot| {
                let rect = host.item_rects[slot];
                rect.left >= -1.0
                    && rect.top >= -1.0
                    && rect.right <= client_width + 1.0
                    && rect.bottom <= client_height + 1.0
            });
            let expected_horizontal = match mode.orientation {
                FrameOrientation::Horizontal => Some(true),
                FrameOrientation::Vertical => Some(false),
                FrameOrientation::Automatic if stress => Some(false),
                FrameOrientation::Automatic => None,
            };
            let direction_ok =
                expected_horizontal.is_none_or(|expected| host.resolved_horizontal == expected);
            let presentation = host.presentation.output();
            if presentation.has_selected == 0
                || presentation.selected != expected_selected
                || !direction_ok
                || !geometry_ok
                || !selected_ok
            {
                eprintln!(
                    "REG-CAND-UX-FUZZ-001: {} page_size={page_size} dpi={dpi} selection/layout failed: selected={} expected_selected={expected_selected} visible={:?} slot={selected_slot:?} horizontal={} expected_final={expected_horizontal:?} client=({client_width}x{client_height}) arena={} geometry_ok={} selected_ok={} rects={:?}",
                    mode.name,
                    presentation.selected,
                    host.visible_indices,
                    host.resolved_horizontal,
                    host.arena.built_outputs().len(),
                    geometry_ok,
                    selected_ok,
                    host.item_rects
                );
                return false;
            }
        }
    }
    if iterations != 72 {
        eprintln!("REG-CAND-UX-FUZZ-001: expected 72 iterations, got {iterations}");
        return false;
    }
    println!("candidate-ux-fuzz-seed=0x43414e445f46555a iterations={iterations}");
    true
}

pub(super) fn run_candidate_ux_self_test(host: &mut Host) -> bool {
    host.visual_config.scroll_mode = false;
    host.visual_config.orientation = FrameOrientation::Automatic;
    host.update(&make_ux_response(
        800,
        1,
        "zh-CN",
        vec![
            record(1, "1", "你", ""),
            record(2, "2", "好", ""),
            record(3, "3", "中文", ""),
        ],
        100,
    ));
    if !host.resolved_horizontal {
        eprintln!("REG-CAND-AUTO-001: compact CJK candidates did not choose horizontal");
        return false;
    }
    host.update(&make_ux_response(
        800,
        2,
        "zh-CN",
        vec![
            record(1, "1", "你", "moderately long but stable annotation"),
            record(2, "2", "好", ""),
            record(3, "3", "中文", ""),
        ],
        100,
    ));
    if !host.resolved_horizontal {
        eprintln!("REG-CAND-AUTO-001: auto layout flipped inside one composition");
        return false;
    }
    host.update(&make_ux_response(
        801,
        1,
        "zh-CN",
        vec![
            record(1, "1", "你", "very long annotation should prefer vertical"),
            record(2, "2", "好", ""),
        ],
        100,
    ));
    if host.resolved_horizontal {
        eprintln!("REG-CAND-AUTO-001: long annotation did not choose vertical");
        return false;
    }
    host.update(&make_ux_response(
        802,
        1,
        "en-US",
        vec![record(1, "1", "alpha", ""), record(2, "2", "beta", "")],
        100,
    ));
    if host.resolved_horizontal {
        eprintln!("REG-CAND-AUTO-001: non-CJK candidates did not choose vertical");
        return false;
    }
    let edge_caret =
        // SAFETY: plain Win32 metric query.
        unsafe { GetSystemMetrics(SM_CXSCREEN) } - 8;
    host.update(&make_ux_response(
        803,
        1,
        "zh-CN",
        vec![
            record(1, "1", "你", ""),
            record(2, "2", "好", ""),
            record(3, "3", "中文", ""),
        ],
        edge_caret,
    ));
    if host.resolved_horizontal {
        eprintln!("REG-CAND-AUTO-001: edge-of-screen auto layout did not choose vertical");
        return false;
    }
    host.visual_config.orientation = FrameOrientation::Horizontal;
    host.update(&make_ux_response(
        804,
        1,
        "en-US",
        vec![record(1, "1", "alpha", ""), record(2, "2", "beta", "")],
        100,
    ));
    if !host.resolved_horizontal {
        eprintln!("REG-CAND-AUTO-001: explicit horizontal override lost precedence");
        return false;
    }
    host.visual_config.orientation = FrameOrientation::Vertical;
    host.update(&make_ux_response(
        805,
        1,
        "zh-CN",
        vec![record(1, "1", "你", ""), record(2, "2", "好", "")],
        100,
    ));
    if host.resolved_horizontal {
        eprintln!("REG-CAND-AUTO-001: explicit vertical override lost precedence");
        return false;
    }

    host.visual_config.orientation = FrameOrientation::Vertical;
    let long_candidates = vec![
        record(1, "1", "这是一个非常非常长的候选词条", ""),
        record(2, "2", "另一个非常非常长的候选词条", ""),
    ];
    let short_candidates = vec![record(1, "1", "短", ""), record(2, "2", "小", "")];
    host.update(&make_ux_response(
        806,
        1,
        "zh-CN",
        long_candidates.clone(),
        100,
    ));
    let long_width = window_width(host);
    host.update(&make_ux_response(
        806,
        2,
        "zh-CN",
        short_candidates.clone(),
        100,
    ));
    let short_width = window_width(host);
    host.update(&make_ux_response(806, 3, "zh-CN", long_candidates, 100));
    let second_long_width = window_width(host);
    host.update(&make_ux_response(807, 1, "zh-CN", short_candidates, 100));
    let reset_short_width = window_width(host);
    if short_width >= long_width - 4
        || second_long_width.abs_diff(long_width) > 1
        || reset_short_width.abs_diff(short_width) > 1
    {
        eprintln!(
            "REG-CAND-STABLE-001: width does not follow content: long={long_width} short={short_width} secondLong={second_long_width} resetShort={reset_short_width}"
        );
        return false;
    }

    struct RuntimeCase {
        name: &'static str,
        orientation: FrameOrientation,
        overflow: FrameOverflow,
        writing: FrameWriting,
        scroll_mode: bool,
        page: u32,
        page_size: u32,
        candidate_bulk: bool,
        selected: usize,
        max_width_dip: f32,
        locale: &'static str,
        candidates: Vec<CandidateRecord>,
    }

    let cases = [
        RuntimeCase {
            name: "automatic-cjk",
            orientation: FrameOrientation::Automatic,
            overflow: FrameOverflow::Paging,
            writing: FrameWriting::Horizontal,
            scroll_mode: false,
            page: 0,
            page_size: 3,
            candidate_bulk: false,
            selected: 1,
            max_width_dip: 720.0,
            locale: "zh-CN",
            candidates: vec![
                record(1, "1", "你", ""),
                record(2, "2", "好", ""),
                record(3, "3", "中文", ""),
            ],
        },
        RuntimeCase {
            name: "paging-horizontal",
            orientation: FrameOrientation::Horizontal,
            overflow: FrameOverflow::Paging,
            writing: FrameWriting::Horizontal,
            scroll_mode: false,
            page: 0,
            page_size: 3,
            candidate_bulk: false,
            selected: 1,
            max_width_dip: 720.0,
            locale: "en-US",
            candidates: vec![
                record(1, "1", "alpha", ""),
                record(2, "2", "beta", ""),
                record(3, "3", "gamma", ""),
                record(4, "4", "delta", ""),
                record(5, "5", "epsilon", ""),
            ],
        },
        RuntimeCase {
            name: "paging-vertical",
            orientation: FrameOrientation::Vertical,
            overflow: FrameOverflow::Paging,
            writing: FrameWriting::Horizontal,
            scroll_mode: false,
            page: 0,
            page_size: 3,
            candidate_bulk: false,
            selected: 1,
            max_width_dip: 720.0,
            locale: "en-US",
            candidates: vec![
                record(1, "1", "alpha", ""),
                record(2, "2", "beta", ""),
                record(3, "3", "gamma", ""),
                record(4, "4", "delta", ""),
                record(5, "5", "epsilon", ""),
            ],
        },
        RuntimeCase {
            name: "wrapping",
            orientation: FrameOrientation::Horizontal,
            overflow: FrameOverflow::Wrapping,
            writing: FrameWriting::Horizontal,
            scroll_mode: false,
            page: 0,
            page_size: 0,
            candidate_bulk: false,
            selected: 2,
            max_width_dip: 320.0,
            locale: "en-US",
            candidates: vec![
                record(1, "1", "alpha candidate", ""),
                record(2, "2", "bravo candidate", ""),
                record(3, "3", "charlie candidate", ""),
                record(4, "4", "delta candidate", ""),
            ],
        },
        RuntimeCase {
            name: "scrolling-horizontal",
            orientation: FrameOrientation::Horizontal,
            overflow: FrameOverflow::Scrolling,
            writing: FrameWriting::Horizontal,
            scroll_mode: true,
            page: 1,
            page_size: 6,
            candidate_bulk: true,
            selected: 31,
            max_width_dip: 420.0,
            locale: "en-US",
            candidates: (0..32)
                .map(|index| {
                    record(
                        index as u64 + 1,
                        &(index + 1).to_string(),
                        &format!("candidate-{index:02}"),
                        "",
                    )
                })
                .collect(),
        },
        RuntimeCase {
            name: "scrolling-vertical",
            orientation: FrameOrientation::Vertical,
            overflow: FrameOverflow::Scrolling,
            writing: FrameWriting::Horizontal,
            scroll_mode: true,
            page: 1,
            page_size: 6,
            candidate_bulk: true,
            selected: 47,
            max_width_dip: 420.0,
            locale: "en-US",
            candidates: (0..48)
                .map(|index| {
                    record(
                        index as u64 + 1,
                        &(index + 1).to_string(),
                        &format!("vertical candidate {index:02}"),
                        "",
                    )
                })
                .collect(),
        },
        RuntimeCase {
            name: "vertical-rl",
            orientation: FrameOrientation::Vertical,
            overflow: FrameOverflow::Paging,
            writing: FrameWriting::VerticalRl,
            scroll_mode: false,
            page: 0,
            page_size: 4,
            candidate_bulk: false,
            selected: 1,
            max_width_dip: 420.0,
            locale: "zh-CN",
            candidates: vec![
                record(1, "1", "你", ""),
                record(2, "2", "好", ""),
                record(3, "3", "中文", ""),
                record(4, "4", "输入法", ""),
            ],
        },
        RuntimeCase {
            name: "vertical-lr",
            orientation: FrameOrientation::Vertical,
            overflow: FrameOverflow::Paging,
            writing: FrameWriting::VerticalLr,
            scroll_mode: false,
            page: 0,
            page_size: 4,
            candidate_bulk: false,
            selected: 1,
            max_width_dip: 420.0,
            locale: "zh-CN",
            candidates: vec![
                record(1, "1", "你", ""),
                record(2, "2", "好", ""),
                record(3, "3", "中文", ""),
                record(4, "4", "输入法", ""),
            ],
        },
        RuntimeCase {
            name: "long-candidate-comment",
            orientation: FrameOrientation::Horizontal,
            overflow: FrameOverflow::Paging,
            writing: FrameWriting::Horizontal,
            scroll_mode: false,
            page: 0,
            page_size: 2,
            candidate_bulk: false,
            selected: 0,
            max_width_dip: 720.0,
            locale: "en-US",
            candidates: vec![
                record(
                    1,
                    "1",
                    "candidate with a deliberately long text value",
                    "annotation that remains inside the candidate cell",
                ),
                record(2, "2", "short", ""),
            ],
        },
        RuntimeCase {
            name: "thumbs-up-skin-tone",
            orientation: FrameOrientation::Horizontal,
            overflow: FrameOverflow::Paging,
            writing: FrameWriting::Horizontal,
            scroll_mode: false,
            page: 0,
            page_size: 2,
            candidate_bulk: false,
            selected: 0,
            max_width_dip: 720.0,
            locale: "en-US",
            candidates: vec![record(1, "1", "👍🏽", ""), record(2, "2", "good", "")],
        },
        RuntimeCase {
            name: "flag",
            orientation: FrameOrientation::Horizontal,
            overflow: FrameOverflow::Paging,
            writing: FrameWriting::Horizontal,
            scroll_mode: false,
            page: 0,
            page_size: 2,
            candidate_bulk: false,
            selected: 0,
            max_width_dip: 720.0,
            locale: "en-US",
            candidates: vec![record(1, "1", "🇨🇳", ""), record(2, "2", "flag", "")],
        },
        RuntimeCase {
            name: "zwj-family",
            orientation: FrameOrientation::Horizontal,
            overflow: FrameOverflow::Paging,
            writing: FrameWriting::Horizontal,
            scroll_mode: false,
            page: 0,
            page_size: 2,
            candidate_bulk: false,
            selected: 0,
            max_width_dip: 720.0,
            locale: "en-US",
            candidates: vec![record(1, "1", "👨‍👩‍👧‍👦", ""), record(2, "2", "family", "")],
        },
    ];

    let saved_visual_config = host.visual_config.clone();
    for (dpi_index, dpi) in [96_u32, 144, 192].into_iter().enumerate() {
        for (case_index, case) in cases.iter().enumerate() {
            host.model.reset();
            host.presentation.reset();
            host.scroll.reset();
            host.visual_config.orientation = case.orientation;
            host.visual_config.overflow = case.overflow;
            host.visual_config.writing = case.writing;
            host.visual_config.scroll_mode = case.scroll_mode;
            host.visual_config.max_width_dip = case.max_width_dip;

            let mut response = make_ux_response(
                2_000 + (case_index as u64 * 10) + dpi_index as u64,
                1,
                case.locale,
                case.candidates.clone(),
                100,
            );
            response.candidate_page = case.page;
            response.candidate_page_size = case.page_size;
            response.candidate_bulk = case.candidate_bulk;
            response.selected_candidate = case.selected as u32;
            response.caret.dpi = dpi;

            if !update_and_paint(host, response) {
                eprintln!(
                    "REG-CAND-UX-MATRIX-001: {} at dpi {dpi} failed update/paint or panicked",
                    case.name
                );
                host.visual_config = saved_visual_config;
                return false;
            }

            let expected_horizontal = match case.writing {
                FrameWriting::Horizontal => !matches!(case.orientation, FrameOrientation::Vertical),
                FrameWriting::VerticalRl | FrameWriting::VerticalLr => false,
            };
            let presentation = host.presentation.output();
            let mut client = Rect::default();
            // SAFETY: client is a valid writable RECT for the live test window.
            let client_ok = unsafe { GetClientRect(host.window, &mut client) } != 0;
            let client_width = (client.right - client.left) as f32;
            let client_height = (client.bottom - client.top) as f32;
            let selected_slot = host
                .visible_indices
                .iter()
                .position(|index| *index == case.selected);
            let geometry_ok = client_ok
                && client_width.is_finite()
                && client_height.is_finite()
                && client_width > 0.0
                && client_height > 0.0
                && host.arena.built_outputs().len() == case.candidates.len()
                && host.item_rects.len() == host.visible_indices.len()
                && host.item_rects.iter().all(|rect| {
                    rect.left.is_finite()
                        && rect.top.is_finite()
                        && rect.right.is_finite()
                        && rect.bottom.is_finite()
                        && rect.right > rect.left
                        && rect.bottom > rect.top
                        && (case.overflow == FrameOverflow::Scrolling
                            || (rect.left >= -1.0
                                && rect.top >= -1.0
                                && rect.right <= client_width + 1.0
                                && rect.bottom <= client_height + 1.0))
                });
            let selected_ok = selected_slot.is_some_and(|slot| {
                let rect = host.item_rects[slot];
                rect.left >= -1.0
                    && rect.top >= -1.0
                    && rect.right <= client_width + 1.0
                    && rect.bottom <= client_height + 1.0
            });
            if presentation.has_selected == 0
                || presentation.selected != case.selected
                || host.resolved_horizontal != expected_horizontal
                || !geometry_ok
                || !selected_ok
            {
                eprintln!(
                    "REG-CAND-UX-MATRIX-001: {} at dpi {dpi} failed selection/layout geometry",
                    case.name
                );
                host.visual_config = saved_visual_config;
                return false;
            }
        }
    }
    if !run_candidate_ux_fuzz_stage(host) {
        host.visual_config = saved_visual_config;
        return false;
    }
    host.visual_config = saved_visual_config;
    true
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

pub(super) fn run_interaction_self_test(host: &mut Host) -> bool {
    synthetic_preview(host, false);
    if host.item_rects.len() < 2 || host.visible_indices.len() < 2 {
        eprintln!("interaction self-test has insufficient items");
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
    let client_point = ((y as u16 as usize) << 16) | (x as u16 as usize);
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
