#![forbid(unsafe_code)]

//! The resolved settings, section by section.

use super::*;

/// Resolved UI settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiConfig {
    pub(super) language: String,
    #[serde(default = "default_mode_hint")]
    pub(super) mode_hint: bool,
}

pub(super) fn default_mode_hint() -> bool {
    true
}

impl UiConfig {
    /// Returns the configured UI language.
    #[must_use]
    pub fn language(&self) -> &str {
        &self.language
    }

    /// Returns whether a switch of input mode or scheme shows a short hint
    /// beside the caret.
    #[must_use]
    pub fn mode_hint(&self) -> bool {
        self.mode_hint
    }
}

/// Resolved appearance settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppearanceConfig {
    pub(super) mode: String,
    pub(super) theme: String,
}

impl AppearanceConfig {
    /// Returns the selected appearance mode.
    #[must_use]
    pub fn mode(&self) -> &str {
        &self.mode
    }

    /// Returns the selected theme ID.
    #[must_use]
    pub fn theme(&self) -> &str {
        &self.theme
    }
}

/// Candidate items' overall arrangement axis (orthogonal to text writing mode).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CandidateOrientation {
    /// Candidates flow left-to-right in rows.
    #[default]
    Horizontal,
    /// Candidates stack top-to-bottom, one row per candidate.
    Vertical,
}

/// What happens when candidates exceed the visible space.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum OverflowBehavior {
    /// Candidate page advances past the visible space at page capacity.
    #[default]
    Paging,
    /// A fixed grid viewport scrolls past the visible space.
    Scrolling,
    /// Real measured width breaks to the next row.
    Wrapping,
}

/// The candidate text's own direction, independent of item arrangement.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WritingMode {
    /// Horizontal glyph runs left-to-right.
    #[default]
    Horizontal,
    /// Traditional CJK vertical typesetting, columns right-to-left.
    VerticalRl,
    /// Traditional CJK vertical typesetting, columns left-to-right.
    VerticalLr,
}

/// The axis used by the `scroll` layout viewport.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrollDirection {
    /// Candidates scroll left-to-right in rows.
    #[default]
    Horizontal,
    /// Candidates scroll top-to-bottom in a column.
    Vertical,
}

/// The order used for `vertical_text` columns.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerticalTextColumnDirection {
    /// Traditional CJK columns progress right-to-left.
    #[default]
    RightToLeft,
    /// Columns progress left-to-right.
    LeftToRight,
}

/// The unified three-axis candidate layout model. The layout engine and
/// config boundary read only this model; legacy single-dimension strings
/// decode into it once at the config boundary.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CandidateLayoutOptions {
    /// Candidate items' overall arrangement.
    pub orientation: CandidateOrientation,
    /// Behavior past the visible space.
    pub overflow: OverflowBehavior,
    /// Candidate text direction.
    pub writing_mode: WritingMode,
}

/// Decodes the legacy single-dimension `layout_type` vocabulary into the
/// unified three-axis model. `automatic` keeps the default arrangement axis
/// because its direction is presentation-decided.
pub(super) fn decode_candidate_layout_options(
    layout_type: &str,
    scroll_direction: ScrollDirection,
    vertical_text_column_direction: VerticalTextColumnDirection,
) -> CandidateLayoutOptions {
    match layout_type {
        "stacked" => CandidateLayoutOptions {
            orientation: CandidateOrientation::Vertical,
            overflow: OverflowBehavior::Paging,
            writing_mode: WritingMode::Horizontal,
        },
        "flow" => CandidateLayoutOptions {
            orientation: CandidateOrientation::Horizontal,
            overflow: OverflowBehavior::Wrapping,
            writing_mode: WritingMode::Horizontal,
        },
        "scroll" => CandidateLayoutOptions {
            orientation: match scroll_direction {
                ScrollDirection::Horizontal => CandidateOrientation::Horizontal,
                ScrollDirection::Vertical => CandidateOrientation::Vertical,
            },
            overflow: OverflowBehavior::Scrolling,
            writing_mode: WritingMode::Horizontal,
        },
        "vertical_text" => CandidateLayoutOptions {
            orientation: CandidateOrientation::Vertical,
            overflow: OverflowBehavior::Paging,
            writing_mode: match vertical_text_column_direction {
                VerticalTextColumnDirection::RightToLeft => WritingMode::VerticalRl,
                VerticalTextColumnDirection::LeftToRight => WritingMode::VerticalLr,
            },
        },
        // `automatic` and any unrecognized fallback keep the default axis.
        _ => CandidateLayoutOptions {
            orientation: CandidateOrientation::Horizontal,
            overflow: OverflowBehavior::Paging,
            writing_mode: WritingMode::Horizontal,
        },
    }
}

/// Resolved candidate settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateConfig {
    #[serde(default = "default_candidate_layout_type")]
    pub(super) layout_type: String,
    #[serde(default)]
    pub(super) scroll_direction: ScrollDirection,
    #[serde(default)]
    pub(super) vertical_text_column_direction: VerticalTextColumnDirection,
    pub(super) page_size: u8,
    pub(super) max_width_dip: f32,
    pub(super) scroll_cell_width_dip: f32,
    pub(super) opacity: f32,
    pub(super) preedit_mode: String,
    pub(super) geometry: CandidateGeometry,
    pub(super) label: CandidateLabel,
    #[serde(default)]
    pub(super) colors: BTreeMap<String, String>,
}

impl CandidateConfig {
    /// Returns the configured candidate layout type
    /// (`automatic`/`stacked`/`flow`/`scroll`/`vertical_text`).
    #[must_use]
    pub fn layout_type(&self) -> &str {
        &self.layout_type
    }

    /// Decodes `layout_type` into the unified three-axis candidate layout
    /// model consumed by the layout engine and config boundary.
    #[must_use]
    pub fn layout_options(&self) -> CandidateLayoutOptions {
        decode_candidate_layout_options(
            &self.layout_type,
            self.scroll_direction,
            self.vertical_text_column_direction,
        )
    }

    /// Returns the direction used when `layout_type` is `scroll`.
    #[must_use]
    pub fn scroll_direction(&self) -> ScrollDirection {
        self.scroll_direction
    }

    /// Returns the column order used when `layout_type` is `vertical_text`.
    #[must_use]
    pub fn vertical_text_column_direction(&self) -> VerticalTextColumnDirection {
        self.vertical_text_column_direction
    }

    /// Returns the configured candidate page size.
    #[must_use]
    pub fn page_size(&self) -> u8 {
        self.page_size
    }

    /// Returns whether the resolved candidate layout uses scroll
    /// presentation (legacy projection of `layout_type`).
    #[must_use]
    pub fn scroll_mode(&self) -> bool {
        self.layout_type == "scroll"
    }

    /// Returns the legacy orientation projection of `layout_type`
    /// (`automatic`/`horizontal`/`vertical`) used by ABI consumers until the
    /// renderer cutover lands. `scroll` and `vertical_text` project to
    /// `automatic` (their direction is resolved at presentation time).
    #[must_use]
    pub fn orientation(&self) -> &str {
        match self.layout_type.as_str() {
            "stacked" => "vertical",
            "flow" => "horizontal",
            _ => "automatic",
        }
    }

    /// Returns the configured maximum candidate width in DIP.
    #[must_use]
    pub fn max_width_dip(&self) -> f32 {
        self.max_width_dip
    }

    /// Returns the configured scroll cell width in DIP.
    #[must_use]
    pub fn scroll_cell_width_dip(&self) -> f32 {
        self.scroll_cell_width_dip
    }

    /// Returns the configured preedit presentation mode.
    #[must_use]
    pub fn preedit_mode(&self) -> &str {
        &self.preedit_mode
    }

    /// Returns the configured candidate opacity.
    #[must_use]
    pub fn opacity(&self) -> f32 {
        self.opacity
    }

    /// Returns the resolved candidate geometry.
    #[must_use]
    pub fn geometry(&self) -> &CandidateGeometry {
        &self.geometry
    }

    /// Returns the resolved candidate-label presentation.
    #[must_use]
    pub fn label(&self) -> &CandidateLabel {
        &self.label
    }

    /// Returns the resolved candidate colors keyed by stable color name.
    #[must_use]
    pub fn colors(&self) -> &BTreeMap<String, String> {
        &self.colors
    }
}

/// Resolved candidate geometry settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateGeometry {
    pub(super) padding_x_dip: f32,
    pub(super) padding_y_dip: f32,
    pub(super) item_padding_x_dip: f32,
    pub(super) item_padding_y_dip: f32,
    pub(super) row_gap_dip: f32,
    pub(super) column_gap_dip: f32,
    pub(super) border_width_dip: f32,
    pub(super) corner_radius_dip: f32,
    pub(super) shadow: bool,
}

impl CandidateGeometry {
    /// Returns horizontal panel padding in DIP.
    #[must_use]
    pub fn padding_x_dip(&self) -> f32 {
        self.padding_x_dip
    }

    /// Returns vertical panel padding in DIP.
    #[must_use]
    pub fn padding_y_dip(&self) -> f32 {
        self.padding_y_dip
    }

    /// Returns horizontal item padding in DIP.
    #[must_use]
    pub fn item_padding_x_dip(&self) -> f32 {
        self.item_padding_x_dip
    }

    /// Returns vertical item padding in DIP.
    #[must_use]
    pub fn item_padding_y_dip(&self) -> f32 {
        self.item_padding_y_dip
    }

    /// Returns row spacing in DIP.
    #[must_use]
    pub fn row_gap_dip(&self) -> f32 {
        self.row_gap_dip
    }

    /// Returns column spacing in DIP.
    #[must_use]
    pub fn column_gap_dip(&self) -> f32 {
        self.column_gap_dip
    }

    /// Returns border width in DIP.
    #[must_use]
    pub fn border_width_dip(&self) -> f32 {
        self.border_width_dip
    }

    /// Returns corner radius in DIP.
    #[must_use]
    pub fn corner_radius_dip(&self) -> f32 {
        self.corner_radius_dip
    }

    /// Returns whether the candidate panel uses a shadow.
    #[must_use]
    pub fn shadow(&self) -> bool {
        self.shadow
    }
}

/// Resolved candidate label settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateLabel {
    pub(super) visible: bool,
    pub(super) style: String,
    pub(super) sequence: Vec<String>,
    pub(super) font_scale: f32,
    pub(super) gap_dip: f32,
}

impl CandidateLabel {
    /// Returns whether labels are visible.
    #[must_use]
    pub fn visible(&self) -> bool {
        self.visible
    }

    /// Returns the label style.
    #[must_use]
    pub fn style(&self) -> &str {
        &self.style
    }

    /// Returns labels in slot order.
    #[must_use]
    pub fn sequence(&self) -> &[String] {
        &self.sequence
    }

    /// Returns the label font scale.
    #[must_use]
    pub fn font_scale(&self) -> f32 {
        self.font_scale
    }

    /// Returns the label gap in DIP.
    #[must_use]
    pub fn gap_dip(&self) -> f32 {
        self.gap_dip
    }
}

/// Resolved font settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FontsConfig {
    pub(super) ui: FontFamilies,
    pub(super) candidate: CandidateFont,
    pub(super) annotation: AnnotationFont,
    pub(super) monospace: FontFamilies,
}

impl FontsConfig {
    /// Returns UI font fallback settings.
    #[must_use]
    pub fn ui(&self) -> &FontFamilies {
        &self.ui
    }

    /// Returns the candidate font settings.
    #[must_use]
    pub fn candidate(&self) -> &CandidateFont {
        &self.candidate
    }

    /// Returns annotation font settings.
    #[must_use]
    pub fn annotation(&self) -> &AnnotationFont {
        &self.annotation
    }

    /// Returns monospace font fallback settings.
    #[must_use]
    pub fn monospace(&self) -> &FontFamilies {
        &self.monospace
    }
}

/// A font family fallback list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FontFamilies {
    pub(super) families: Vec<String>,
}

impl FontFamilies {
    /// Returns font fallbacks in priority order.
    #[must_use]
    pub fn families(&self) -> &[String] {
        &self.families
    }
}

/// Candidate font settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateFont {
    pub(super) families: Vec<String>,
    pub(super) size_dip: f32,
    pub(super) weight: u16,
}

impl CandidateFont {
    /// Returns candidate font fallbacks in priority order.
    #[must_use]
    pub fn families(&self) -> &[String] {
        &self.families
    }

    /// Returns the candidate font size in DIP.
    #[must_use]
    pub fn size_dip(&self) -> f32 {
        self.size_dip
    }

    /// Returns the candidate font weight.
    #[must_use]
    pub fn weight(&self) -> u16 {
        self.weight
    }
}

/// Annotation font settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnnotationFont {
    pub(super) families: Vec<String>,
    pub(super) scale: f32,
}

impl AnnotationFont {
    /// Returns annotation font fallbacks in priority order.
    #[must_use]
    pub fn families(&self) -> &[String] {
        &self.families
    }

    /// Returns annotation size relative to the candidate font.
    #[must_use]
    pub fn scale(&self) -> f32 {
        self.scale
    }
}

/// Resolved Engine input-method activation policy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputMethodsConfig {
    pub(super) enabled: Vec<String>,
    pub(super) default: String,
}

impl Default for InputMethodsConfig {
    fn default() -> Self {
        Self {
            enabled: vec!["pinyin".to_owned()],
            default: "pinyin".to_owned(),
        }
    }
}

impl InputMethodsConfig {
    /// Returns enabled input-method IDs in activation order.
    #[must_use]
    pub fn enabled(&self) -> &[String] {
        &self.enabled
    }

    /// Returns the default input-method ID.
    #[must_use]
    pub fn default_id(&self) -> &str {
        &self.default
    }
}

/// Resolved Engine hotkey policy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HotkeysConfig {
    pub(super) toggle_input_method: String,
    pub(super) next_input_method: String,
}

impl Default for HotkeysConfig {
    fn default() -> Self {
        Self {
            // A lone Shift tap, as in most Chinese input methods; the switch
            // commits the code typed so far.
            toggle_input_method: "Shift".to_owned(),
            next_input_method: "Ctrl+Shift".to_owned(),
        }
    }
}

impl HotkeysConfig {
    /// Returns the input-method toggle hotkey.
    #[must_use]
    pub fn toggle_input_method(&self) -> &str {
        &self.toggle_input_method
    }

    /// Returns the next-input-method hotkey.
    #[must_use]
    pub fn next_input_method(&self) -> &str {
        &self.next_input_method
    }
}
