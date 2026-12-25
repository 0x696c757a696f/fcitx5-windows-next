#![forbid(unsafe_code)]

//! Colours and the visual configuration the candidate window reads.

use super::*;

// ---------------------------------------------------------------------------
// Visual config (Config Core owns parsing/validation; this only projects the
// resolved values the host consumes)
// ---------------------------------------------------------------------------
#[derive(Clone, Copy, Debug)]
pub(super) struct Rgba {
    pub(super) r: f32,
    pub(super) g: f32,
    pub(super) b: f32,
    pub(super) a: f32,
}

pub(super) fn parse_color(value: &str) -> Option<Rgba> {
    let bytes = value.as_bytes();
    if (bytes.len() != 7 && bytes.len() != 9) || bytes[0] != b'#' {
        return None;
    }
    let nibble = |b: u8| -> Option<f32> {
        match b {
            b'0'..=b'9' => Some((b - b'0') as f32),
            b'a'..=b'f' => Some((b - b'a' + 10) as f32),
            b'A'..=b'F' => Some((b - b'A' + 10) as f32),
            _ => None,
        }
    };
    let byte = |i: usize| -> Option<f32> {
        let high = nibble(bytes[i])?;
        let low = nibble(bytes[i + 1])?;
        Some((high * 16.0 + low) / 255.0)
    };
    Some(Rgba {
        r: byte(1)?,
        g: byte(3)?,
        b: byte(5)?,
        a: if bytes.len() == 9 { byte(7)? } else { 1.0 },
    })
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PaintColors {
    pub(super) background: Rgba,
    pub(super) candidate_text: Rgba,
    pub(super) selected_background: Rgba,
    pub(super) selected_candidate_text: Rgba,
    pub(super) comment_text: Rgba,
    pub(super) label_text: Rgba,
    pub(super) selected_label_text: Rgba,
    pub(super) selected_comment_text: Rgba,
    pub(super) border: Rgba,
    pub(super) preedit_text: Rgba,
    pub(super) hover_background: Option<Rgba>,
    pub(super) selected_mark: Option<Rgba>,
}

impl PaintColors {
    pub(super) fn from_map(map: &BTreeMap<String, String>) -> Self {
        let default_text = Rgba {
            r: 0.13,
            g: 0.13,
            b: 0.14,
            a: 1.0,
        };
        let named = |name: &str| map.get(name).and_then(|value| parse_color(value));
        let candidate_text = named("candidate_text").unwrap_or(default_text);
        let background = named("background").unwrap_or(Rgba {
            r: 0.97,
            g: 0.98,
            b: 0.98,
            a: 1.0,
        });
        // These fallbacks must mirror resources/themes/default/theme.toml so a
        // missing key can never produce an invisible selection (green on green).
        let selected_candidate_text = named("selected_candidate_text").unwrap_or(Rgba {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        });
        let comment_text = named("comment_text").unwrap_or(candidate_text);
        PaintColors {
            background,
            candidate_text,
            selected_background: named("selected_background").unwrap_or(Rgba {
                r: 0.020,
                g: 0.627,
                b: 0.314,
                a: 1.0,
            }),
            selected_candidate_text,
            comment_text,
            label_text: named("label_text").unwrap_or(comment_text),
            selected_label_text: named("selected_label_text").unwrap_or(selected_candidate_text),
            selected_comment_text: named("selected_comment_text")
                .unwrap_or(selected_candidate_text),
            // A custom theme can request an inner border. The stock popup is
            // already rounded by its native shell, so its fallback remains a
            // single surface rather than an accidental second outline.
            border: named("border").unwrap_or(background),
            preedit_text: named("preedit_text").unwrap_or(candidate_text),
            hover_background: named("hover_background"),
            selected_mark: named("selected_mark"),
        }
    }

    pub(super) fn to_config_color(color: Rgba) -> Fcitx5CandidateConfigColor {
        Fcitx5CandidateConfigColor {
            r: color.r,
            g: color.g,
            b: color.b,
            a: color.a,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct VisualConfig {
    pub(super) orientation: FrameOrientation,
    pub(super) overflow: FrameOverflow,
    pub(super) writing: FrameWriting,
    pub(super) preedit_panel: bool,
    pub(super) label_style: u32,
    pub(super) label_visible: bool,
    pub(super) scroll_mode: bool,
    pub(super) max_width_dip: f32,
    pub(super) padding_x_dip: f32,
    pub(super) padding_y_dip: f32,
    pub(super) row_gap_dip: f32,
    pub(super) column_gap_dip: f32,
    pub(super) item_padding_x_dip: f32,
    pub(super) item_padding_y_dip: f32,
    pub(super) label_gap_dip: f32,
    pub(super) font_size_dip: f32,
    pub(super) label_font_scale: f32,
    pub(super) annotation_font_scale: f32,
    pub(super) opacity: f32,
    pub(super) corner_radius_dip: f32,
    pub(super) shadow: bool,
    pub(super) colors: PaintColors,
    pub(super) labels: Vec<String>,
    pub(super) font_family: String,
}

pub(super) fn load_visual_config(safe_mode: bool) -> Option<VisualConfig> {
    let data_root = local_data_directory()?;
    let identity = CurrentUserRuntimeIdentity::current()?;
    // Shipped themes live beside bin/, at <install>/themes/<name>.
    let installation = identity.executable_path().parent()?.parent()?.to_path_buf();
    let current_path = data_root.join("config.toml");
    let store = FileStore::new();
    let request = VisualSnapshotRequest::new(
        &current_path,
        &installation,
        &data_root,
        safe_mode,
        system_uses_dark_appearance(),
    );
    let snapshot = ConfigCore::load_visual_snapshot(&store, request);
    let candidate = snapshot.snapshot().candidate();
    // Config Core is the only legacy-string decoder. The renderer consumes
    // its resolved three-axis model, including the two persisted directions.
    let layout = candidate.layout_options();
    let orientation = match (candidate.layout_type(), layout.orientation) {
        ("automatic", _) => FrameOrientation::Automatic,
        (_, CandidateOrientation::Horizontal) => FrameOrientation::Horizontal,
        (_, CandidateOrientation::Vertical) => FrameOrientation::Vertical,
    };
    let overflow = match layout.overflow {
        OverflowBehavior::Paging => FrameOverflow::Paging,
        OverflowBehavior::Scrolling => FrameOverflow::Scrolling,
        OverflowBehavior::Wrapping => FrameOverflow::Wrapping,
    };
    let writing = match layout.writing_mode {
        WritingMode::Horizontal => FrameWriting::Horizontal,
        WritingMode::VerticalRl => FrameWriting::VerticalRl,
        WritingMode::VerticalLr => FrameWriting::VerticalLr,
    };
    let label_style = match candidate.label().style() {
        "plain" => 0,
        "dot" => 1,
        "paren" => 2,
        "bracket" => 3,
        "circled" => 4,
        _ => 1,
    };
    let geometry = candidate.geometry();
    Some(VisualConfig {
        orientation,
        overflow,
        writing,
        preedit_panel: candidate.preedit_mode() == "panel",
        label_style,
        label_visible: candidate.label().visible(),
        scroll_mode: candidate.scroll_mode(),
        max_width_dip: candidate.max_width_dip(),
        padding_x_dip: geometry.padding_x_dip(),
        padding_y_dip: geometry.padding_y_dip(),
        row_gap_dip: geometry.row_gap_dip(),
        column_gap_dip: geometry.column_gap_dip(),
        item_padding_x_dip: geometry.item_padding_x_dip(),
        item_padding_y_dip: geometry.item_padding_y_dip(),
        label_gap_dip: candidate.label().gap_dip(),
        font_size_dip: snapshot.snapshot().fonts().candidate().size_dip(),
        label_font_scale: candidate.label().font_scale(),
        annotation_font_scale: snapshot.snapshot().fonts().annotation().scale(),
        opacity: candidate.opacity(),
        corner_radius_dip: geometry.corner_radius_dip(),
        shadow: geometry.shadow(),
        colors: PaintColors::from_map(candidate.colors()),
        labels: candidate.label().sequence().to_vec(),
        font_family: resolve_candidate_family(snapshot.snapshot().fonts().candidate().families()),
    })
}
