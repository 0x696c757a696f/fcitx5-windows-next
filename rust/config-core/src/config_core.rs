#![forbid(unsafe_code)]

//! Typed Config state, transaction, and recovery contract.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

const CONFIG_FORMAT_VERSION: u32 = 1;
const MAX_CONFIG_BYTES: u64 = 256 * 1024;
const MAX_THEME_BYTES: u64 = 512 * 1024;
/// Themes shipped with the package, each at `<install>/themes/<name>/theme.toml`
/// and selected as `builtin:<name>` (metadata id `builtin.<name>`).
pub const BUILTIN_THEME_NAMES: &[&str] = &["default", "ink", "azure", "sakura", "nord", "amber"];

/// The `<name>` of a shipped `builtin:<name>` theme id.
#[must_use]
pub fn builtin_theme_name(id: &str) -> Option<&'static str> {
    let name = id.strip_prefix("builtin:")?;
    BUILTIN_THEME_NAMES
        .iter()
        .copied()
        .find(|builtin| *builtin == name)
}

/// Where the package stores the shipped theme `id`; `installation_root` is
/// the directory that holds `bin/`.
#[must_use]
pub fn builtin_theme_file(installation_root: &Path, id: &str) -> Option<PathBuf> {
    let name = builtin_theme_name(id)?;
    (!installation_root.as_os_str().is_empty()).then(|| {
        installation_root
            .join("themes")
            .join(name)
            .join("theme.toml")
    })
}
const COMPILED_DEFAULTS: &str = include_str!("../../../resources/config.toml");
static STAGE_COUNTER: AtomicU64 = AtomicU64::new(0);
const REPLACE_RETRIES: u32 = 6;
const REPLACE_FIRST_RETRY_DELAY: Duration = Duration::from_millis(25);
const REPLACE_MAX_RETRY_DELAY: Duration = Duration::from_millis(400);
const ABANDONED_STAGE_AGE: Duration = Duration::from_secs(10 * 60);

/// Uses the Windows display language.
pub const UI_LANGUAGE_SYSTEM: &str = "system";
/// Uses the English (United States) UI locale.
pub const UI_LANGUAGE_EN_US: &str = "en-US";
/// Uses the Simplified Chinese UI locale.
pub const UI_LANGUAGE_ZH_CN: &str = "zh-CN";
/// Uses the Traditional Chinese UI locale.
pub const UI_LANGUAGE_ZH_TW: &str = "zh-TW";
/// Uses the Japanese UI locale.
pub const UI_LANGUAGE_JA_JP: &str = "ja-JP";
/// Uses the Korean UI locale.
pub const UI_LANGUAGE_KO_KR: &str = "ko-KR";
/// Uses the Vietnamese UI locale.
pub const UI_LANGUAGE_VI_VN: &str = "vi-VN";
/// Uses the Thai UI locale.
pub const UI_LANGUAGE_TH_TH: &str = "th-TH";
/// Uses the Sinhala (Sri Lanka) UI locale.
pub const UI_LANGUAGE_SI_LK: &str = "si-LK";

/// Canonical UI language values accepted by Config Core.
pub const UI_LANGUAGE_VALUES: &[&str] = &[
    UI_LANGUAGE_SYSTEM,
    UI_LANGUAGE_EN_US,
    UI_LANGUAGE_ZH_CN,
    UI_LANGUAGE_ZH_TW,
    UI_LANGUAGE_JA_JP,
    UI_LANGUAGE_KO_KR,
    UI_LANGUAGE_VI_VN,
    UI_LANGUAGE_TH_TH,
    UI_LANGUAGE_SI_LK,
];

/// A typed, fully resolved configuration snapshot suitable for rendering.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigSnapshot {
    format_version: u32,
    ui: UiConfig,
    appearance: AppearanceConfig,
    candidate: CandidateConfig,
    fonts: FontsConfig,
    #[serde(default)]
    input_methods: InputMethodsConfig,
    #[serde(default)]
    hotkeys: HotkeysConfig,
}

impl ConfigSnapshot {
    /// Returns the exact configuration format version of this resolved snapshot.
    #[must_use]
    pub fn format_version(&self) -> u32 {
        self.format_version
    }

    /// Returns the configured UI settings.
    #[must_use]
    pub fn ui(&self) -> &UiConfig {
        &self.ui
    }

    /// Returns the configured appearance settings.
    #[must_use]
    pub fn appearance(&self) -> &AppearanceConfig {
        &self.appearance
    }

    /// Returns the configured candidate presentation.
    #[must_use]
    pub fn candidate(&self) -> &CandidateConfig {
        &self.candidate
    }

    /// Returns the configured font settings.
    #[must_use]
    pub fn fonts(&self) -> &FontsConfig {
        &self.fonts
    }

    /// Returns the Engine input-method activation policy.
    #[must_use]
    pub fn input_methods(&self) -> &InputMethodsConfig {
        &self.input_methods
    }

    /// Returns the Engine hotkey policy.
    #[must_use]
    pub fn hotkeys(&self) -> &HotkeysConfig {
        &self.hotkeys
    }
}

/// Resolved UI settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiConfig {
    language: String,
}

impl UiConfig {
    /// Returns the configured UI language.
    #[must_use]
    pub fn language(&self) -> &str {
        &self.language
    }
}

/// Resolved appearance settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppearanceConfig {
    mode: String,
    theme: String,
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
fn decode_candidate_layout_options(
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
    layout_type: String,
    #[serde(default)]
    scroll_direction: ScrollDirection,
    #[serde(default)]
    vertical_text_column_direction: VerticalTextColumnDirection,
    page_size: u8,
    max_width_dip: f32,
    scroll_cell_width_dip: f32,
    opacity: f32,
    preedit_mode: String,
    geometry: CandidateGeometry,
    label: CandidateLabel,
    #[serde(default)]
    colors: BTreeMap<String, String>,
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
    padding_x_dip: f32,
    padding_y_dip: f32,
    item_padding_x_dip: f32,
    item_padding_y_dip: f32,
    row_gap_dip: f32,
    column_gap_dip: f32,
    border_width_dip: f32,
    corner_radius_dip: f32,
    shadow: bool,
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
    visible: bool,
    style: String,
    sequence: Vec<String>,
    font_scale: f32,
    gap_dip: f32,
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
    ui: FontFamilies,
    candidate: CandidateFont,
    annotation: AnnotationFont,
    monospace: FontFamilies,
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
    families: Vec<String>,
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
    families: Vec<String>,
    size_dip: f32,
    weight: u16,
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
    families: Vec<String>,
    scale: f32,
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
    enabled: Vec<String>,
    default: String,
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
    toggle_input_method: String,
    next_input_method: String,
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

/// Sparse user overrides persisted in `config.toml`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConfigOverrides {
    format_version: u32,
    #[serde(default, skip_serializing_if = "UiOverrides::is_empty")]
    ui: UiOverrides,
    #[serde(default, skip_serializing_if = "AppearanceOverrides::is_empty")]
    appearance: AppearanceOverrides,
    #[serde(default, skip_serializing_if = "CandidateOverrides::is_empty")]
    candidate: CandidateOverrides,
    #[serde(default, skip_serializing_if = "FontsOverrides::is_empty")]
    fonts: FontsOverrides,
    #[serde(default, skip_serializing_if = "InputMethodsOverrides::is_empty")]
    input_methods: InputMethodsOverrides,
    #[serde(default, skip_serializing_if = "HotkeysOverrides::is_empty")]
    hotkeys: HotkeysOverrides,
    /// Fcitx-owned and forward-compatible TOML is retained verbatim by the
    /// Windows Config transaction without becoming a second semantic owner.
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    passthrough: BTreeMap<String, toml::Value>,
}

impl ConfigOverrides {
    fn empty() -> Self {
        Self {
            format_version: CONFIG_FORMAT_VERSION,
            ..Self::default()
        }
    }

    fn clear_known_overrides(&mut self) {
        self.format_version = CONFIG_FORMAT_VERSION;
        self.ui.language = None;
        self.appearance.mode = None;
        self.appearance.theme = None;
        self.candidate.layout_type = None;
        self.candidate.scroll_direction = None;
        self.candidate.vertical_text_column_direction = None;
        self.candidate.orientation = None;
        self.candidate.page_size = None;
        self.candidate.scroll_mode = None;
        self.candidate.max_width_dip = None;
        self.candidate.scroll_cell_width_dip = None;
        self.candidate.opacity = None;
        self.candidate.preedit_mode = None;
        self.candidate.geometry.clear_known_overrides();
        self.candidate.label.clear_known_overrides();
        self.candidate.colors.clear();
        self.fonts.ui.families = None;
        self.fonts.candidate.families = None;
        self.fonts.candidate.size_dip = None;
        self.fonts.candidate.weight = None;
        self.fonts.annotation.families = None;
        self.fonts.annotation.scale = None;
        self.fonts.monospace.families = None;
        self.input_methods.enabled = None;
        self.input_methods.default = None;
        self.hotkeys.toggle_input_method = None;
        self.hotkeys.next_input_method = None;
    }
}

/// Sparse Engine input-method activation overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InputMethodsOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    default: Option<String>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    passthrough: BTreeMap<String, toml::Value>,
}

impl InputMethodsOverrides {
    fn is_empty(&self) -> bool {
        self.enabled.is_none() && self.default.is_none() && self.passthrough.is_empty()
    }
}

/// Sparse Engine hotkey overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HotkeysOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    toggle_input_method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_input_method: Option<String>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    passthrough: BTreeMap<String, toml::Value>,
}

impl HotkeysOverrides {
    fn is_empty(&self) -> bool {
        self.toggle_input_method.is_none()
            && self.next_input_method.is_none()
            && self.passthrough.is_empty()
    }
}

/// Sparse UI overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UiOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    passthrough: BTreeMap<String, toml::Value>,
}

impl UiOverrides {
    fn is_empty(&self) -> bool {
        self.language.is_none() && self.passthrough.is_empty()
    }
}

/// Sparse appearance overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AppearanceOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    theme: Option<String>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    passthrough: BTreeMap<String, toml::Value>,
}

impl AppearanceOverrides {
    fn is_empty(&self) -> bool {
        self.mode.is_none() && self.theme.is_none() && self.passthrough.is_empty()
    }
}

/// Sparse candidate overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CandidateOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    layout_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scroll_direction: Option<ScrollDirection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vertical_text_column_direction: Option<VerticalTextColumnDirection>,
    /// Legacy `orientation` key, accepted on read and migrated to
    /// `layout_type`; never serialized after normalization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    orientation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    page_size: Option<u8>,
    /// Legacy `scroll_mode` key, accepted on read and migrated to
    /// `layout_type`; never serialized after normalization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scroll_mode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_width_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scroll_cell_width_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    opacity: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    preedit_mode: Option<String>,
    #[serde(default, skip_serializing_if = "CandidateGeometryOverrides::is_empty")]
    geometry: CandidateGeometryOverrides,
    #[serde(default, skip_serializing_if = "CandidateLabelOverrides::is_empty")]
    label: CandidateLabelOverrides,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    colors: BTreeMap<String, String>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    passthrough: BTreeMap<String, toml::Value>,
}

impl CandidateOverrides {
    fn is_empty(&self) -> bool {
        self.layout_type.is_none()
            && self.scroll_direction.is_none()
            && self.vertical_text_column_direction.is_none()
            && self.orientation.is_none()
            && self.page_size.is_none()
            && self.scroll_mode.is_none()
            && self.max_width_dip.is_none()
            && self.scroll_cell_width_dip.is_none()
            && self.opacity.is_none()
            && self.preedit_mode.is_none()
            && self.geometry.is_empty()
            && self.label.is_empty()
            && self.colors.is_empty()
            && self.passthrough.is_empty()
    }

    /// Migrates the legacy `orientation` + `scroll_mode` pair into
    /// `layout_type` when the new key is absent, then clears the legacy keys
    /// so persisted drafts serialize the new schema.
    fn normalize_layout_type(&mut self) {
        if self.layout_type.is_none() {
            let scroll = self.scroll_mode.unwrap_or(false);
            let direction = self.orientation.as_deref().unwrap_or("automatic");
            if self.orientation.is_some() || self.scroll_mode.is_some() {
                self.layout_type = Some(if scroll {
                    "scroll".to_owned()
                } else {
                    match direction {
                        "horizontal" => "flow".to_owned(),
                        "vertical" => "stacked".to_owned(),
                        _ => "automatic".to_owned(),
                    }
                });
            }
        }
        self.orientation = None;
        self.scroll_mode = None;
    }
}

/// Sparse candidate geometry overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CandidateGeometryOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    padding_x_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    padding_y_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    item_padding_x_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    item_padding_y_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    row_gap_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    column_gap_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    border_width_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    corner_radius_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    shadow: Option<bool>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    passthrough: BTreeMap<String, toml::Value>,
}

impl CandidateGeometryOverrides {
    fn is_empty(&self) -> bool {
        self.padding_x_dip.is_none()
            && self.padding_y_dip.is_none()
            && self.item_padding_x_dip.is_none()
            && self.item_padding_y_dip.is_none()
            && self.row_gap_dip.is_none()
            && self.column_gap_dip.is_none()
            && self.border_width_dip.is_none()
            && self.corner_radius_dip.is_none()
            && self.shadow.is_none()
            && self.passthrough.is_empty()
    }

    fn clear_known_overrides(&mut self) {
        self.padding_x_dip = None;
        self.padding_y_dip = None;
        self.item_padding_x_dip = None;
        self.item_padding_y_dip = None;
        self.row_gap_dip = None;
        self.column_gap_dip = None;
        self.border_width_dip = None;
        self.corner_radius_dip = None;
        self.shadow = None;
    }
}

/// Sparse candidate label overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CandidateLabelOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    visible: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sequence: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    font_scale: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gap_dip: Option<f32>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    passthrough: BTreeMap<String, toml::Value>,
}

impl CandidateLabelOverrides {
    fn is_empty(&self) -> bool {
        self.visible.is_none()
            && self.style.is_none()
            && self.sequence.is_none()
            && self.font_scale.is_none()
            && self.gap_dip.is_none()
            && self.passthrough.is_empty()
    }

    fn clear_known_overrides(&mut self) {
        self.visible = None;
        self.style = None;
        self.sequence = None;
        self.font_scale = None;
        self.gap_dip = None;
    }
}

/// Sparse font overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FontsOverrides {
    #[serde(default, skip_serializing_if = "FontFamiliesOverrides::is_empty")]
    ui: FontFamiliesOverrides,
    #[serde(default, skip_serializing_if = "CandidateFontOverrides::is_empty")]
    candidate: CandidateFontOverrides,
    #[serde(default, skip_serializing_if = "AnnotationFontOverrides::is_empty")]
    annotation: AnnotationFontOverrides,
    #[serde(default, skip_serializing_if = "FontFamiliesOverrides::is_empty")]
    monospace: FontFamiliesOverrides,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    passthrough: BTreeMap<String, toml::Value>,
}

impl FontsOverrides {
    fn is_empty(&self) -> bool {
        self.ui.is_empty()
            && self.candidate.is_empty()
            && self.annotation.is_empty()
            && self.monospace.is_empty()
            && self.passthrough.is_empty()
    }
}

/// Sparse generic font fallback overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FontFamiliesOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    families: Option<Vec<String>>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    passthrough: BTreeMap<String, toml::Value>,
}

impl FontFamiliesOverrides {
    fn is_empty(&self) -> bool {
        self.families.is_none() && self.passthrough.is_empty()
    }
}

/// Sparse candidate font overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CandidateFontOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    families: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    weight: Option<u16>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    passthrough: BTreeMap<String, toml::Value>,
}

impl CandidateFontOverrides {
    fn is_empty(&self) -> bool {
        self.families.is_none()
            && self.size_dip.is_none()
            && self.weight.is_none()
            && self.passthrough.is_empty()
    }
}

/// Sparse annotation font overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AnnotationFontOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    families: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<f32>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    passthrough: BTreeMap<String, toml::Value>,
}

impl AnnotationFontOverrides {
    fn is_empty(&self) -> bool {
        self.families.is_none() && self.scale.is_none() && self.passthrough.is_empty()
    }
}

/// The settings exposed for mutation through the shared Config Core.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfigEdit {
    /// Sets the UI display language.
    UiLanguage(String),
    /// Sets the appearance mode.
    AppearanceMode(String),
    /// Sets the selected theme ID.
    Theme(String),
    /// Sets the candidate layout type
    /// (`automatic`/`stacked`/`flow`/`scroll`/`vertical_text`).
    CandidateLayoutType(String),
    /// Sets the scroll viewport direction.
    CandidateScrollDirection(ScrollDirection),
    /// Sets the vertical-text column order.
    CandidateVerticalTextColumnDirection(VerticalTextColumnDirection),
    /// Sets the candidate page size.
    CandidatePageSize(u8),
    /// Sets the candidate maximum width in DIP.
    CandidateMaxWidthDip(f32),
    /// Sets the scroll candidate cell width in DIP.
    CandidateScrollCellWidthDip(f32),
    /// Sets the candidate opacity.
    CandidateOpacity(f32),
    /// Sets the candidate preedit presentation mode.
    CandidatePreeditMode(String),
    /// Sets candidate font fallbacks.
    CandidateFontFamilies(Vec<String>),
    /// Sets the candidate font size in DIP.
    CandidateFontSizeDip(f32),
    /// Sets the enabled input methods in activation order and the default one.
    InputMethods {
        /// Enabled input-method IDs in activation order.
        enabled: Vec<String>,
        /// Default input-method ID; must be one of `enabled`.
        default: String,
    },
    /// Sets the hotkey that toggles between the keyboard and the default input method.
    HotkeyToggleInputMethod(String),
    /// Sets the hotkey that switches to the next enabled input method.
    HotkeyNextInputMethod(String),
}

/// Identifies an override that can be reset to inherited defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigField {
    /// Resets every mutable override.
    All,
    /// Resets the UI language.
    UiLanguage,
    /// Resets the appearance mode.
    AppearanceMode,
    /// Resets the theme.
    Theme,
    /// Resets the candidate layout type.
    CandidateLayoutType,
    /// Resets the scroll viewport direction.
    CandidateScrollDirection,
    /// Resets the vertical-text column order.
    CandidateVerticalTextColumnDirection,
    /// Resets the candidate page size.
    CandidatePageSize,
    /// Resets the candidate maximum width.
    CandidateMaxWidthDip,
    /// Resets the scroll candidate cell width.
    CandidateScrollCellWidthDip,
    /// Resets the candidate opacity.
    CandidateOpacity,
    /// Resets the candidate preedit presentation mode.
    CandidatePreeditMode,
    /// Resets all candidate geometry overrides.
    CandidateGeometry,
    /// Resets all candidate label overrides.
    CandidateLabel,
    /// Resets UI font fallbacks.
    UiFontFamilies,
    /// Resets candidate font fallbacks.
    CandidateFontFamilies,
    /// Resets the candidate font size.
    CandidateFontSizeDip,
    /// Resets the candidate font weight.
    CandidateFontWeight,
    /// Resets annotation font overrides.
    AnnotationFont,
    /// Resets monospace font fallbacks.
    MonospaceFontFamilies,
}

/// A GUI or CLI action interpreted by the same Config Core contract.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfigCommand {
    /// Returns the resolved Draft snapshot.
    Get,
    /// Edits Draft without writing a file.
    Set(ConfigEdit),
    /// Validates the complete Draft.
    Validate,
    /// Returns the differences between Current and Draft.
    Diff,
    /// Removes an override from Draft.
    Reset(ConfigField),
    /// Parses an imported sparse configuration into Draft.
    Import(String),
    /// Serializes Draft without writing a file.
    Export,
    /// Inspects recovery state without modifying any file.
    Doctor,
}

/// The typed result of a Config command.
#[derive(Clone, Debug, PartialEq)]
pub enum CommandOutput {
    /// A resolved Draft snapshot.
    Snapshot(Box<ConfigSnapshot>),
    /// A validated command produced no data.
    Valid,
    /// The current Draft differences.
    Diff(Vec<ConfigDiff>),
    /// A sparse TOML export.
    Export(String),
    /// Read-only recovery diagnostics.
    Doctor(RecoverySource),
}

/// A user-visible field change between Current and Draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigDiff {
    /// The changed field.
    pub field: ConfigField,
}

/// A deterministic simulated failure point used by contract tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitFault {
    /// Performs the normal staged commit.
    None,
    /// Fails while writing the Current staging file.
    StagedWrite,
    /// Fails while flushing the Current staging file.
    StagedFlush,
    /// Simulates a changed staged file before reread validation.
    RereadMismatch,
    /// Fails while replacing the last-known-good record.
    LastKnownGoodReplace,
    /// Fails while replacing Current.
    CurrentReplace,
}

/// Where a valid startup configuration was recovered from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoverySource {
    /// The committed Current file validated successfully.
    Current,
    /// Current was unusable and the last-known-good record validated successfully.
    LastKnownGood,
    /// Neither persisted record was usable, so compiled safe defaults were selected.
    SafeDefaults,
}

/// A recovered Config Core and its source.
#[derive(Debug)]
pub struct Recovery {
    /// The usable Core state selected during recovery.
    pub core: ConfigCore,
    /// The selected recovery source.
    pub source: RecoverySource,
}

/// Inputs for one fully resolved Candidate visual snapshot.
///
/// The selected Config source is Current, then last-known-good, then compiled
/// defaults unless `safe_mode` explicitly requests the compiled defaults.
#[derive(Clone, Copy, Debug)]
pub struct VisualSnapshotRequest<'a> {
    current_path: &'a Path,
    installation_root: &'a Path,
    data_root: &'a Path,
    safe_mode: bool,
    system_dark: bool,
}

impl<'a> VisualSnapshotRequest<'a> {
    /// Creates a request for a resolved Candidate visual snapshot.
    #[must_use]
    pub const fn new(
        current_path: &'a Path,
        installation_root: &'a Path,
        data_root: &'a Path,
        safe_mode: bool,
        system_dark: bool,
    ) -> Self {
        Self {
            current_path,
            installation_root,
            data_root,
            safe_mode,
            system_dark,
        }
    }
}

/// A recovered Candidate visual snapshot and the Config source selected for it.
#[derive(Clone, Debug, PartialEq)]
pub struct VisualSnapshot {
    snapshot: ConfigSnapshot,
    recovery_source: RecoverySource,
}

impl VisualSnapshot {
    /// Returns the fully resolved visual configuration.
    #[must_use]
    pub fn snapshot(&self) -> &ConfigSnapshot {
        &self.snapshot
    }

    /// Returns the Current/LKG/default source used for this snapshot.
    #[must_use]
    pub const fn recovery_source(&self) -> RecoverySource {
        self.recovery_source
    }
}

/// Errors returned by Config Core.
#[derive(Debug)]
pub enum ConfigError {
    /// A user-provided configuration value is invalid.
    Validation { message: String },
    /// TOML input could not be parsed.
    Parse { message: String },
    /// A bounded file operation failed.
    Io {
        operation: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    /// A staged reread did not reproduce the validated Draft.
    RereadMismatch,
    /// A deterministic contract-test fault was selected.
    InjectedFault { stage: &'static str },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation { message } => write!(formatter, "invalid configuration: {message}"),
            Self::Parse { message } => write!(formatter, "invalid configuration TOML: {message}"),
            Self::Io {
                operation,
                path,
                source,
            } => write!(
                formatter,
                "failed to {operation} {}: {source}",
                path.display()
            ),
            Self::RereadMismatch => write!(formatter, "staged configuration did not match Draft"),
            Self::InjectedFault { stage } => {
                write!(formatter, "injected configuration failure at {stage}")
            }
        }
    }
}

impl Error for ConfigError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// The sole state authority for Config Current, Draft, and Defaults.
#[derive(Debug)]
pub struct ConfigCore {
    defaults: ConfigSnapshot,
    current: ConfigOverrides,
    draft: ConfigOverrides,
}

impl ConfigCore {
    /// Constructs a Core from the compiled, reviewed default config resource.
    #[must_use]
    pub fn compiled_defaults() -> Self {
        let defaults = toml::from_str(COMPILED_DEFAULTS)
            .expect("compiled resource config.toml must satisfy the Config Core schema");
        Self {
            defaults,
            current: ConfigOverrides::empty(),
            draft: ConfigOverrides::empty(),
        }
    }

    /// Loads an existing committed configuration without recovery fallback.
    ///
    /// # Errors
    ///
    /// Returns an error when the file cannot be read, parsed, or fully validated.
    pub fn load(store: &FileStore, path: &Path) -> Result<Self, ConfigError> {
        let overrides = store.load(path)?;
        let mut core = Self::compiled_defaults();
        core.current = overrides.clone();
        core.draft = overrides;
        core.validate()?;
        Ok(core)
    }

    /// Loads Current when it exists, otherwise starts from compiled Defaults.
    ///
    /// # Errors
    ///
    /// Returns an error when an existing Current file is not valid.
    pub fn load_or_defaults(store: &FileStore, path: &Path) -> Result<Self, ConfigError> {
        if path.is_file() {
            Self::load(store, path)
        } else {
            Ok(Self::compiled_defaults())
        }
    }

    /// Returns the immutable compiled Defaults snapshot.
    #[must_use]
    pub fn defaults(&self) -> &ConfigSnapshot {
        &self.defaults
    }

    /// Returns the resolved committed Current snapshot.
    #[must_use]
    pub fn current(&self) -> ConfigSnapshot {
        self.resolve(&self.current)
    }

    /// Returns the read-only resolved Draft snapshot for a preview renderer.
    #[must_use]
    pub fn preview(&self) -> ConfigSnapshot {
        self.resolve(&self.draft)
    }

    /// Returns the resolved Draft visual snapshot used by Candidate renderers.
    ///
    /// Valid theme values are applied before the Draft overrides, so Settings
    /// preview and Apply share the same precedence without duplicating parsing.
    #[must_use]
    pub fn preview_visual_snapshot(
        &self,
        installation_root: &Path,
        data_root: &Path,
        system_dark: bool,
    ) -> ConfigSnapshot {
        let selected = self.preview();
        let dark = match selected.appearance.mode.as_str() {
            "dark" => true,
            "light" => false,
            _ => system_dark,
        };
        let mut snapshot = self.defaults.clone();
        if let Some(theme) = load_theme_overrides(
            installation_root,
            data_root,
            selected.appearance.theme(),
            dark,
        ) {
            apply_overrides(&mut snapshot, &theme);
        }
        apply_overrides(&mut snapshot, &self.draft);
        debug_assert!(validate_snapshot(&snapshot).is_ok());
        snapshot
    }

    /// Validates the complete Draft before any write can occur.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::Validation`] when Draft is not valid as a complete configuration.
    pub fn validate(&self) -> Result<(), ConfigError> {
        validate_snapshot(&self.preview())
    }

    /// Computes the user-visible differences between Current and Draft.
    #[must_use]
    pub fn diff(&self) -> Vec<ConfigDiff> {
        let current = self.current();
        let draft = self.preview();
        let mut differences = Vec::new();
        compare_field(
            &mut differences,
            ConfigField::UiLanguage,
            current.ui.language != draft.ui.language,
        );
        compare_field(
            &mut differences,
            ConfigField::AppearanceMode,
            current.appearance.mode != draft.appearance.mode,
        );
        compare_field(
            &mut differences,
            ConfigField::Theme,
            current.appearance.theme != draft.appearance.theme,
        );
        compare_field(
            &mut differences,
            ConfigField::CandidateLayoutType,
            current.candidate.layout_type != draft.candidate.layout_type,
        );
        compare_field(
            &mut differences,
            ConfigField::CandidateScrollDirection,
            current.candidate.scroll_direction != draft.candidate.scroll_direction,
        );
        compare_field(
            &mut differences,
            ConfigField::CandidateVerticalTextColumnDirection,
            current.candidate.vertical_text_column_direction
                != draft.candidate.vertical_text_column_direction,
        );
        compare_field(
            &mut differences,
            ConfigField::CandidatePageSize,
            current.candidate.page_size != draft.candidate.page_size,
        );
        compare_field(
            &mut differences,
            ConfigField::CandidateMaxWidthDip,
            current.candidate.max_width_dip != draft.candidate.max_width_dip,
        );
        compare_field(
            &mut differences,
            ConfigField::CandidateScrollCellWidthDip,
            current.candidate.scroll_cell_width_dip != draft.candidate.scroll_cell_width_dip,
        );
        compare_field(
            &mut differences,
            ConfigField::CandidateOpacity,
            current.candidate.opacity != draft.candidate.opacity,
        );
        compare_field(
            &mut differences,
            ConfigField::CandidatePreeditMode,
            current.candidate.preedit_mode != draft.candidate.preedit_mode,
        );
        compare_field(
            &mut differences,
            ConfigField::CandidateGeometry,
            current.candidate.geometry != draft.candidate.geometry,
        );
        compare_field(
            &mut differences,
            ConfigField::CandidateLabel,
            current.candidate.label != draft.candidate.label,
        );
        compare_field(
            &mut differences,
            ConfigField::UiFontFamilies,
            current.fonts.ui.families != draft.fonts.ui.families,
        );
        compare_field(
            &mut differences,
            ConfigField::CandidateFontFamilies,
            current.fonts.candidate.families != draft.fonts.candidate.families,
        );
        compare_field(
            &mut differences,
            ConfigField::CandidateFontSizeDip,
            current.fonts.candidate.size_dip != draft.fonts.candidate.size_dip,
        );
        compare_field(
            &mut differences,
            ConfigField::CandidateFontWeight,
            current.fonts.candidate.weight != draft.fonts.candidate.weight,
        );
        compare_field(
            &mut differences,
            ConfigField::AnnotationFont,
            current.fonts.annotation != draft.fonts.annotation,
        );
        compare_field(
            &mut differences,
            ConfigField::MonospaceFontFamilies,
            current.fonts.monospace.families != draft.fonts.monospace.families,
        );
        differences
    }

    /// Discards every pending Draft edit and restores Draft from Current.
    pub fn cancel(&mut self) {
        self.draft.clone_from(&self.current);
    }

    /// Removes a Draft override so it inherits from Defaults.
    pub fn reset(&mut self, field: ConfigField) {
        match field {
            ConfigField::All => self.draft.clear_known_overrides(),
            ConfigField::UiLanguage => self.draft.ui.language = None,
            ConfigField::AppearanceMode => self.draft.appearance.mode = None,
            ConfigField::Theme => self.draft.appearance.theme = None,
            ConfigField::CandidateLayoutType => {
                self.draft.candidate.layout_type = None;
                self.draft.candidate.orientation = None;
                self.draft.candidate.scroll_mode = None;
            }
            ConfigField::CandidateScrollDirection => self.draft.candidate.scroll_direction = None,
            ConfigField::CandidateVerticalTextColumnDirection => {
                self.draft.candidate.vertical_text_column_direction = None;
            }
            ConfigField::CandidatePageSize => self.draft.candidate.page_size = None,
            ConfigField::CandidateMaxWidthDip => self.draft.candidate.max_width_dip = None,
            ConfigField::CandidateScrollCellWidthDip => {
                self.draft.candidate.scroll_cell_width_dip = None;
            }
            ConfigField::CandidateOpacity => self.draft.candidate.opacity = None,
            ConfigField::CandidatePreeditMode => self.draft.candidate.preedit_mode = None,
            ConfigField::CandidateGeometry => {
                self.draft.candidate.geometry.clear_known_overrides();
            }
            ConfigField::CandidateLabel => {
                self.draft.candidate.label.clear_known_overrides();
            }
            ConfigField::UiFontFamilies => self.draft.fonts.ui.families = None,
            ConfigField::CandidateFontFamilies => {
                self.draft.fonts.candidate.families = None;
            }
            ConfigField::CandidateFontSizeDip => self.draft.fonts.candidate.size_dip = None,
            ConfigField::CandidateFontWeight => self.draft.fonts.candidate.weight = None,
            ConfigField::AnnotationFont => {
                self.draft.fonts.annotation.families = None;
                self.draft.fonts.annotation.scale = None;
            }
            ConfigField::MonospaceFontFamilies => {
                self.draft.fonts.monospace.families = None;
            }
        }
    }

    /// Applies a typed edit to Draft without writing a file.
    pub fn set(&mut self, edit: ConfigEdit) {
        match edit {
            ConfigEdit::UiLanguage(value) => self.draft.ui.language = Some(value),
            ConfigEdit::AppearanceMode(value) => self.draft.appearance.mode = Some(value),
            ConfigEdit::Theme(value) => self.draft.appearance.theme = Some(value),
            ConfigEdit::CandidateLayoutType(value) => {
                self.draft.candidate.orientation = None;
                self.draft.candidate.scroll_mode = None;
                self.draft.candidate.layout_type = Some(value)
            }
            ConfigEdit::CandidateScrollDirection(value) => {
                self.draft.candidate.scroll_direction = Some(value)
            }
            ConfigEdit::CandidateVerticalTextColumnDirection(value) => {
                self.draft.candidate.vertical_text_column_direction = Some(value)
            }
            ConfigEdit::CandidatePageSize(value) => self.draft.candidate.page_size = Some(value),
            ConfigEdit::CandidateMaxWidthDip(value) => {
                self.draft.candidate.max_width_dip = Some(value)
            }
            ConfigEdit::CandidateScrollCellWidthDip(value) => {
                self.draft.candidate.scroll_cell_width_dip = Some(value)
            }
            ConfigEdit::CandidateOpacity(value) => self.draft.candidate.opacity = Some(value),
            ConfigEdit::CandidatePreeditMode(value) => {
                self.draft.candidate.preedit_mode = Some(value)
            }
            ConfigEdit::CandidateFontFamilies(value) => {
                self.draft.fonts.candidate.families = Some(value);
            }
            ConfigEdit::CandidateFontSizeDip(value) => {
                self.draft.fonts.candidate.size_dip = Some(value);
            }
            ConfigEdit::InputMethods { enabled, default } => {
                self.draft.input_methods.enabled = Some(enabled);
                self.draft.input_methods.default = Some(default);
            }
            ConfigEdit::HotkeyToggleInputMethod(value) => {
                self.draft.hotkeys.toggle_input_method = Some(value);
            }
            ConfigEdit::HotkeyNextInputMethod(value) => {
                self.draft.hotkeys.next_input_method = Some(value);
            }
        }
    }

    /// Imports a TOML file into Draft through the shared parser and validator.
    ///
    /// # Errors
    ///
    /// Returns an error when the import cannot be read, parsed, or validated.
    pub fn import_from_path(&mut self, store: &FileStore, path: &Path) -> Result<(), ConfigError> {
        let imported = parse_overrides(&store.read(path)?)?;
        validate_snapshot(&self.resolve(&imported))?;
        self.draft = imported;
        Ok(())
    }

    /// Exports Draft through the shared serializer and staged filesystem writer.
    ///
    /// # Errors
    ///
    /// Returns an error when Draft cannot be serialized or the destination cannot be atomically replaced.
    pub fn export_to(&self, store: &FileStore, path: &Path) -> Result<(), ConfigError> {
        let text = serialize_overrides(&self.draft)?;
        let mut stages = StagedFiles::default();
        let staged = stages.keep(store.stage(path, text.as_bytes(), CommitFault::None)?);
        store.replace(&staged, path)
    }

    /// Executes a GUI or CLI command through the shared typed model.
    ///
    /// # Errors
    ///
    /// Returns parsing, validation, or recovery errors from the shared Core implementation.
    pub fn execute(
        &mut self,
        command: ConfigCommand,
        store: &FileStore,
        path: &Path,
    ) -> Result<CommandOutput, ConfigError> {
        match command {
            ConfigCommand::Get => Ok(CommandOutput::Snapshot(Box::new(self.preview()))),
            ConfigCommand::Set(edit) => {
                self.set(edit);
                Ok(CommandOutput::Snapshot(Box::new(self.preview())))
            }
            ConfigCommand::Validate => {
                self.validate()?;
                Ok(CommandOutput::Valid)
            }
            ConfigCommand::Diff => Ok(CommandOutput::Diff(self.diff())),
            ConfigCommand::Reset(field) => {
                self.reset(field);
                Ok(CommandOutput::Snapshot(Box::new(self.preview())))
            }
            ConfigCommand::Import(text) => {
                let imported = parse_overrides(&text)?;
                validate_snapshot(&self.resolve(&imported))?;
                self.draft = imported;
                Ok(CommandOutput::Snapshot(Box::new(self.preview())))
            }
            ConfigCommand::Export => Ok(CommandOutput::Export(serialize_overrides(&self.draft)?)),
            ConfigCommand::Doctor => Ok(CommandOutput::Doctor(Self::recover(store, path)?.source)),
        }
    }

    /// Validates, stages, rereads, and atomically commits Draft and last-known-good records.
    ///
    /// # Errors
    ///
    /// Returns an error before replacing Current when validation, staging, reread, or replacement fails.
    pub fn apply(
        &mut self,
        store: &FileStore,
        path: &Path,
        fault: CommitFault,
    ) -> Result<(), ConfigError> {
        self.validate()?;
        let text = serialize_overrides(&self.draft)?;
        let lkg_path = FileStore::last_known_good_path(path);
        remove_abandoned_stages(path);
        remove_abandoned_stages(&lkg_path);
        // Every staged file is removed on return; the ones already renamed into place are
        // simply gone by then.
        let mut stages = StagedFiles::default();
        let current_stage = stages.keep(store.stage(path, text.as_bytes(), fault)?);
        let reread = store.read_staged(&current_stage, fault)?;
        let reread_overrides = parse_overrides(&reread)?;
        validate_snapshot(&self.resolve(&reread_overrides))?;
        if reread_overrides != self.draft {
            return Err(ConfigError::RereadMismatch);
        }

        let previous_lkg_stage = if lkg_path.is_file() {
            let previous_lkg = store.read(&lkg_path)?;
            Some(stages.keep(store.stage(&lkg_path, previous_lkg.as_bytes(), CommitFault::None)?))
        } else {
            None
        };
        // LKG tracks the previously committed Current. The first commit uses the new
        // snapshot because there is no earlier committed file to recover.
        let lkg_text = if path.is_file() {
            serialize_overrides(&self.current)?
        } else {
            text.clone()
        };
        let lkg_stage =
            stages.keep(store.stage(&lkg_path, lkg_text.as_bytes(), CommitFault::None)?);
        if fault == CommitFault::LastKnownGoodReplace {
            return Err(ConfigError::InjectedFault {
                stage: "last-known-good replace",
            });
        }
        store.replace(&lkg_stage, &lkg_path)?;
        let current_result = if fault == CommitFault::CurrentReplace {
            Err(ConfigError::InjectedFault {
                stage: "current replace",
            })
        } else {
            store.replace(&current_stage, path)
        };
        if let Err(error) = current_result {
            store.restore_last_known_good(previous_lkg_stage.as_deref(), &lkg_path)?;
            return Err(error);
        }
        self.current.clone_from(&self.draft);
        Ok(())
    }

    /// Selects Current, then last-known-good, then compiled safe defaults without modifying files.
    ///
    /// # Errors
    ///
    /// This currently cannot fail because compiled defaults are an internal invariant.
    pub fn recover(store: &FileStore, path: &Path) -> Result<Recovery, ConfigError> {
        if let Some(core) = Self::try_load(store, path) {
            return Ok(Recovery {
                core,
                source: RecoverySource::Current,
            });
        }
        if let Some(core) = Self::try_load(store, &FileStore::last_known_good_path(path)) {
            return Ok(Recovery {
                core,
                source: RecoverySource::LastKnownGood,
            });
        }
        Ok(Recovery {
            core: Self::compiled_defaults(),
            source: RecoverySource::SafeDefaults,
        })
    }

    /// Loads one Candidate visual snapshot without exposing Config parsing to native adapters.
    ///
    /// The resolved precedence is compiled defaults, the selected valid theme,
    /// and finally the recovered user overrides. Missing, malformed, unsafe, or
    /// invalid themes are ignored so rendering keeps a usable safe snapshot.
    #[must_use]
    pub fn load_visual_snapshot(
        store: &FileStore,
        request: VisualSnapshotRequest<'_>,
    ) -> VisualSnapshot {
        let recovery = if request.safe_mode {
            Recovery {
                core: Self::compiled_defaults(),
                source: RecoverySource::SafeDefaults,
            }
        } else {
            Self::recover(store, request.current_path)
                .expect("compiled Config defaults make recovery infallible")
        };
        let selected = recovery.core.resolve(&recovery.core.current);
        let dark = match selected.appearance.mode.as_str() {
            "dark" => true,
            "light" => false,
            _ => request.system_dark,
        };
        let mut snapshot = recovery.core.defaults.clone();
        if let Some(theme) = load_theme_overrides(
            request.installation_root,
            request.data_root,
            selected.appearance.theme(),
            dark,
        ) {
            apply_overrides(&mut snapshot, &theme);
        }
        apply_overrides(&mut snapshot, &recovery.core.current);
        debug_assert!(validate_snapshot(&snapshot).is_ok());
        VisualSnapshot {
            snapshot,
            recovery_source: recovery.source,
        }
    }

    fn try_load(store: &FileStore, path: &Path) -> Option<Self> {
        Self::load(store, path).ok()
    }

    fn resolve(&self, overrides: &ConfigOverrides) -> ConfigSnapshot {
        let mut resolved = self.defaults.clone();
        apply_overrides(&mut resolved, overrides);
        resolved
    }
}

fn apply_overrides(resolved: &mut ConfigSnapshot, overrides: &ConfigOverrides) {
    if let Some(value) = &overrides.ui.language {
        resolved.ui.language.clone_from(value);
    }
    if let Some(value) = &overrides.appearance.mode {
        resolved.appearance.mode.clone_from(value);
    }
    if let Some(value) = &overrides.appearance.theme {
        resolved.appearance.theme.clone_from(value);
    }
    if overrides.candidate.layout_type.is_some()
        || overrides.candidate.orientation.is_some()
        || overrides.candidate.scroll_mode.is_some()
    {
        let mut candidate = overrides.candidate.clone();
        candidate.normalize_layout_type();
        if let Some(value) = candidate.layout_type {
            resolved.candidate.layout_type = value;
        }
    }
    if let Some(value) = overrides.candidate.page_size {
        resolved.candidate.page_size = value;
    }
    if let Some(value) = overrides.candidate.scroll_direction {
        resolved.candidate.scroll_direction = value;
    }
    if let Some(value) = overrides.candidate.vertical_text_column_direction {
        resolved.candidate.vertical_text_column_direction = value;
    }
    if let Some(value) = overrides.candidate.max_width_dip {
        resolved.candidate.max_width_dip = value;
    }
    if let Some(value) = overrides.candidate.scroll_cell_width_dip {
        resolved.candidate.scroll_cell_width_dip = value;
    }
    if let Some(value) = overrides.candidate.opacity {
        resolved.candidate.opacity = value;
    }
    if let Some(value) = &overrides.candidate.preedit_mode {
        resolved.candidate.preedit_mode.clone_from(value);
    }
    apply_geometry_overrides(
        &mut resolved.candidate.geometry,
        &overrides.candidate.geometry,
    );
    apply_label_overrides(&mut resolved.candidate.label, &overrides.candidate.label);
    resolved
        .candidate
        .colors
        .extend(overrides.candidate.colors.clone());
    if let Some(value) = &overrides.fonts.ui.families {
        resolved.fonts.ui.families.clone_from(value);
    }
    if let Some(value) = &overrides.fonts.candidate.families {
        resolved.fonts.candidate.families.clone_from(value);
    }
    if let Some(value) = overrides.fonts.candidate.size_dip {
        resolved.fonts.candidate.size_dip = value;
    }
    if let Some(value) = overrides.fonts.candidate.weight {
        resolved.fonts.candidate.weight = value;
    }
    if let Some(value) = &overrides.fonts.annotation.families {
        resolved.fonts.annotation.families.clone_from(value);
    }
    if let Some(value) = overrides.fonts.annotation.scale {
        resolved.fonts.annotation.scale = value;
    }
    if let Some(value) = &overrides.fonts.monospace.families {
        resolved.fonts.monospace.families.clone_from(value);
    }
    if let Some(values) = &overrides.input_methods.enabled {
        resolved.input_methods.enabled.clear();
        for value in values {
            if !resolved.input_methods.enabled.contains(value) {
                resolved.input_methods.enabled.push(value.clone());
            }
        }
    }
    if let Some(value) = &overrides.input_methods.default {
        resolved.input_methods.default.clone_from(value);
    }
    if let Some(value) = &overrides.hotkeys.toggle_input_method {
        resolved.hotkeys.toggle_input_method.clone_from(value);
    }
    if let Some(value) = &overrides.hotkeys.next_input_method {
        resolved.hotkeys.next_input_method.clone_from(value);
    }
}

fn apply_geometry_overrides(
    geometry: &mut CandidateGeometry,
    overrides: &CandidateGeometryOverrides,
) {
    if let Some(value) = overrides.padding_x_dip {
        geometry.padding_x_dip = value;
    }
    if let Some(value) = overrides.padding_y_dip {
        geometry.padding_y_dip = value;
    }
    if let Some(value) = overrides.item_padding_x_dip {
        geometry.item_padding_x_dip = value;
    }
    if let Some(value) = overrides.item_padding_y_dip {
        geometry.item_padding_y_dip = value;
    }
    if let Some(value) = overrides.row_gap_dip {
        geometry.row_gap_dip = value;
    }
    if let Some(value) = overrides.column_gap_dip {
        geometry.column_gap_dip = value;
    }
    if let Some(value) = overrides.border_width_dip {
        geometry.border_width_dip = value;
    }
    if let Some(value) = overrides.corner_radius_dip {
        geometry.corner_radius_dip = value;
    }
    if let Some(value) = overrides.shadow {
        geometry.shadow = value;
    }
}

fn apply_label_overrides(label: &mut CandidateLabel, overrides: &CandidateLabelOverrides) {
    if let Some(value) = overrides.visible {
        label.visible = value;
    }
    if let Some(value) = &overrides.style {
        label.style.clone_from(value);
    }
    if let Some(value) = &overrides.sequence {
        label.sequence.clone_from(value);
    }
    if let Some(value) = overrides.font_scale {
        label.font_scale = value;
    }
    if let Some(value) = overrides.gap_dip {
        label.gap_dip = value;
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeDocument {
    format_version: u32,
    theme: ThemeMetadata,
    #[serde(default)]
    palette: BTreeMap<String, String>,
    #[serde(default)]
    common: ThemeCommon,
    #[serde(default)]
    light: ThemeBranch,
    #[serde(default)]
    dark: ThemeBranch,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeMetadata {
    id: String,
    name: String,
    version: String,
    license: String,
    #[serde(default)]
    description: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeCommon {
    #[serde(default)]
    candidate: CandidateOverrides,
    #[serde(default)]
    fonts: FontsOverrides,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeBranch {
    #[serde(default)]
    palette: BTreeMap<String, String>,
    #[serde(default)]
    candidate: ThemeColors,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeColors {
    #[serde(default)]
    colors: BTreeMap<String, String>,
}

fn load_theme_overrides(
    installation_root: &Path,
    data_root: &Path,
    selected_id: &str,
    dark: bool,
) -> Option<ConfigOverrides> {
    let builtin = builtin_theme_name(selected_id).is_some();
    let path = resolve_theme_path(installation_root, data_root, selected_id, builtin)?;
    let text = read_theme_file(&path, !builtin)?;
    let theme: ThemeDocument = toml::from_str(&text).ok()?;
    if !theme_is_valid(&theme, selected_id, builtin) {
        return None;
    }
    let branch = if dark { &theme.dark } else { &theme.light };
    let palette = resolved_palette(&theme.palette, &branch.palette)?;
    let mut candidate = theme.common.candidate;
    candidate.colors.extend(branch.candidate.colors.clone());
    for color in candidate.colors.values_mut() {
        *color = resolve_theme_color(color, &palette)?;
    }
    let overrides = ConfigOverrides {
        candidate,
        fonts: theme.common.fonts,
        ..ConfigOverrides::empty()
    };
    let mut themed = ConfigCore::compiled_defaults().defaults;
    apply_overrides(&mut themed, &overrides);
    validate_snapshot(&themed).ok()?;
    Some(overrides)
}

fn resolve_theme_path(
    installation_root: &Path,
    data_root: &Path,
    selected_id: &str,
    builtin: bool,
) -> Option<PathBuf> {
    if builtin {
        return builtin_theme_file(installation_root, selected_id);
    }
    valid_user_theme_id(selected_id)
        .then_some(())
        .filter(|()| !data_root.as_os_str().is_empty())
        .map(|()| {
            data_root
                .join("themes")
                .join(selected_id)
                .join("theme.toml")
        })
}

fn read_theme_file(path: &Path, user_theme: bool) -> Option<String> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > MAX_THEME_BYTES
    {
        return None;
    }
    if user_theme {
        let directory = path.parent()?;
        let directory_metadata = fs::symlink_metadata(directory).ok()?;
        if !directory_metadata.is_dir() || directory_metadata.file_type().is_symlink() {
            return None;
        }
    }
    fs::read_to_string(path).ok()
}

fn theme_is_valid(theme: &ThemeDocument, selected_id: &str, builtin: bool) -> bool {
    theme.format_version == CONFIG_FORMAT_VERSION
        && !theme.theme.name.is_empty()
        && !theme.theme.version.is_empty()
        && !theme.theme.license.is_empty()
        && theme.theme.description.len() <= 4096
        && theme_common_is_exact(&theme.common)
        && (if builtin {
            builtin_theme_name(selected_id)
                .is_some_and(|name| theme.theme.id == format!("builtin.{name}"))
        } else {
            valid_user_theme_id(selected_id) && theme.theme.id == selected_id
        })
}

fn theme_common_is_exact(common: &ThemeCommon) -> bool {
    let candidate = &common.candidate;
    candidate.passthrough.is_empty()
        && candidate.geometry.passthrough.is_empty()
        && candidate.label.passthrough.is_empty()
        && common.fonts.ui.passthrough.is_empty()
        && common.fonts.candidate.passthrough.is_empty()
        && common.fonts.annotation.passthrough.is_empty()
        && common.fonts.monospace.passthrough.is_empty()
        && common.fonts.passthrough.is_empty()
}

fn valid_user_theme_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'_' | b'-')
        })
}

fn valid_palette_key(value: &str) -> bool {
    valid_user_theme_id(value)
}

fn valid_theme_color(value: &str) -> bool {
    let bytes = value.as_bytes();
    matches!(bytes.len(), 7 | 9)
        && bytes.first() == Some(&b'#')
        && bytes[1..].iter().all(u8::is_ascii_hexdigit)
}

fn palette_reference(value: &str) -> Option<&str> {
    let reference = value.trim().strip_prefix("${")?.strip_suffix('}')?;
    valid_palette_key(reference).then_some(reference)
}

fn resolved_palette(
    common: &BTreeMap<String, String>,
    branch: &BTreeMap<String, String>,
) -> Option<BTreeMap<String, String>> {
    let mut values = common.clone();
    values.extend(branch.clone());
    if values
        .iter()
        .any(|(key, value)| !valid_palette_key(key) || value.len() > 96)
    {
        return None;
    }
    let mut resolved = BTreeMap::new();
    for key in values.keys() {
        resolve_palette_entry(key, &values, &mut resolved, &mut BTreeSet::new())?;
    }
    Some(resolved)
}

fn resolve_palette_entry(
    key: &str,
    values: &BTreeMap<String, String>,
    resolved: &mut BTreeMap<String, String>,
    visiting: &mut BTreeSet<String>,
) -> Option<()> {
    if resolved.contains_key(key) {
        return Some(());
    }
    if !visiting.insert(key.to_owned()) {
        return None;
    }
    let raw = values.get(key)?.trim();
    let value = if let Some(reference) = palette_reference(raw) {
        resolve_palette_entry(reference, values, resolved, visiting)?;
        resolved.get(reference)?.clone()
    } else if valid_theme_color(raw) {
        raw.to_owned()
    } else {
        return None;
    };
    visiting.remove(key);
    resolved.insert(key.to_owned(), value);
    Some(())
}

fn resolve_theme_color(value: &str, palette: &BTreeMap<String, String>) -> Option<String> {
    let value = value.trim();
    let resolved = if let Some(reference) = palette_reference(value) {
        palette.get(reference)?.clone()
    } else {
        value.to_owned()
    };
    valid_theme_color(&resolved).then_some(resolved)
}

impl ConfigEdit {
    /// Parses one CLI field/value pair into a typed Draft edit.
    ///
    /// # Errors
    ///
    /// Returns an error for an unsupported field or malformed value.
    pub fn from_cli(field: &str, value: &str) -> Result<Self, ConfigError> {
        match field {
            "ui.language" => Ok(Self::UiLanguage(value.to_owned())),
            "appearance.mode" => Ok(Self::AppearanceMode(value.to_owned())),
            "appearance.theme" => Ok(Self::Theme(value.to_owned())),
            "candidate.layout_type" => Ok(Self::CandidateLayoutType(value.to_owned())),
            "candidate.scroll_direction" => match value {
                "horizontal" => Ok(Self::CandidateScrollDirection(ScrollDirection::Horizontal)),
                "vertical" => Ok(Self::CandidateScrollDirection(ScrollDirection::Vertical)),
                _ => Err(ConfigError::Parse {
                    message: "candidate.scroll_direction must be horizontal or vertical".to_owned(),
                }),
            },
            "candidate.vertical_text_column_direction" => match value {
                "right_to_left" => Ok(Self::CandidateVerticalTextColumnDirection(
                    VerticalTextColumnDirection::RightToLeft,
                )),
                "left_to_right" => Ok(Self::CandidateVerticalTextColumnDirection(
                    VerticalTextColumnDirection::LeftToRight,
                )),
                _ => Err(ConfigError::Parse {
                    message: "candidate.vertical_text_column_direction must be right_to_left or left_to_right".to_owned(),
                }),
            },
            "candidate.page_size" => {
                value
                    .parse::<u8>()
                    .map(Self::CandidatePageSize)
                    .map_err(|_| ConfigError::Parse {
                        message: "candidate.page_size must be an unsigned integer".to_owned(),
                    })
            }
            // Legacy single-key CLI compatibility: directional values migrate
            // to the layout type; the scroll flag alone cannot recover the old
            // direction, so true maps to `scroll` and false is rejected with a
            // pointer to the layout-type key.
            "candidate.orientation" => Ok(Self::CandidateLayoutType(match value {
                "horizontal" | "flow" => "flow".to_owned(),
                "vertical" | "stacked" => "stacked".to_owned(),
                "scroll" | "vertical_text" => value.to_owned(),
                _ => "automatic".to_owned(),
            })),
            "candidate.scroll_mode" => {
                if value.parse::<bool>().unwrap_or(false) {
                    Ok(Self::CandidateLayoutType("scroll".to_owned()))
                } else {
                    Err(ConfigError::Parse {
                        message: "candidate.scroll_mode=false has no layout-type equivalent; set candidate.layout_type explicitly (automatic/stacked/flow/scroll/vertical_text)".to_owned(),
                    })
                }
            }
            "candidate.max_width_dip" => value
                .parse::<f32>()
                .map(Self::CandidateMaxWidthDip)
                .map_err(|_| ConfigError::Parse {
                    message: "candidate.max_width_dip must be a number".to_owned(),
                }),
            "candidate.scroll_cell_width_dip" => value
                .parse::<f32>()
                .map(Self::CandidateScrollCellWidthDip)
                .map_err(|_| ConfigError::Parse {
                    message: "candidate.scroll_cell_width_dip must be a number".to_owned(),
                }),
            "candidate.opacity" => value
                .parse::<f32>()
                .map(Self::CandidateOpacity)
                .map_err(|_| ConfigError::Parse {
                    message: "candidate.opacity must be a number".to_owned(),
                }),
            "candidate.preedit_mode" => Ok(Self::CandidatePreeditMode(value.to_owned())),
            "fonts.candidate.families" => Ok(Self::CandidateFontFamilies(
                value.split(',').map(str::to_owned).collect(),
            )),
            "fonts.candidate.size_dip" => value
                .parse::<f32>()
                .map(Self::CandidateFontSizeDip)
                .map_err(|_| ConfigError::Parse {
                    message: "fonts.candidate.size_dip must be a number".to_owned(),
                }),
            _ => Err(ConfigError::Parse {
                message: format!("unsupported config field {field}"),
            }),
        }
    }
}

impl ConfigField {
    /// Parses a CLI reset field into the same typed reset target used by GUI controls.
    ///
    /// # Errors
    ///
    /// Returns an error for an unsupported reset field.
    pub fn from_cli(field: &str) -> Result<Self, ConfigError> {
        match field {
            "all" => Ok(Self::All),
            "ui.language" => Ok(Self::UiLanguage),
            "appearance.mode" => Ok(Self::AppearanceMode),
            "appearance.theme" => Ok(Self::Theme),
            "candidate.layout_type" => Ok(Self::CandidateLayoutType),
            "candidate.scroll_direction" => Ok(Self::CandidateScrollDirection),
            "candidate.vertical_text_column_direction" => {
                Ok(Self::CandidateVerticalTextColumnDirection)
            }
            "candidate.orientation" | "candidate.scroll_mode" => Ok(Self::CandidateLayoutType),
            "candidate.page_size" => Ok(Self::CandidatePageSize),
            "candidate.max_width_dip" => Ok(Self::CandidateMaxWidthDip),
            "candidate.scroll_cell_width_dip" => Ok(Self::CandidateScrollCellWidthDip),
            "candidate.opacity" => Ok(Self::CandidateOpacity),
            "candidate.preedit_mode" => Ok(Self::CandidatePreeditMode),
            "fonts.candidate.families" => Ok(Self::CandidateFontFamilies),
            "fonts.candidate.size_dip" => Ok(Self::CandidateFontSizeDip),
            _ => Err(ConfigError::Parse {
                message: format!("unsupported config field {field}"),
            }),
        }
    }
}

/// Filesystem implementation used by the Core transaction API.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileStore;

impl FileStore {
    /// Creates a filesystem-backed Config store.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Returns the sole last-known-good path for a Current file.
    #[must_use]
    pub fn last_known_good_path(path: &Path) -> PathBuf {
        let mut value = path.as_os_str().to_owned();
        value.push(".lkg");
        PathBuf::from(value)
    }

    fn load(&self, path: &Path) -> Result<ConfigOverrides, ConfigError> {
        parse_overrides(&self.read(path)?)
    }

    fn read(&self, path: &Path) -> Result<String, ConfigError> {
        let metadata = fs::metadata(path).map_err(|source| ConfigError::Io {
            operation: "inspect configuration",
            path: path.to_path_buf(),
            source,
        })?;
        if metadata.len() > MAX_CONFIG_BYTES {
            return Err(ConfigError::Validation {
                message: "config.toml exceeds the 256 KiB input limit".to_owned(),
            });
        }
        fs::read_to_string(path).map_err(|source| ConfigError::Io {
            operation: "read configuration",
            path: path.to_path_buf(),
            source,
        })
    }

    fn stage(
        &self,
        path: &Path,
        contents: &[u8],
        fault: CommitFault,
    ) -> Result<PathBuf, ConfigError> {
        if fault == CommitFault::StagedWrite {
            return Err(ConfigError::InjectedFault {
                stage: "staged write",
            });
        }
        let parent = path.parent().ok_or_else(|| ConfigError::Validation {
            message: "configuration path has no parent directory".to_owned(),
        })?;
        fs::create_dir_all(parent).map_err(|source| ConfigError::Io {
            operation: "create configuration directory",
            path: parent.to_path_buf(),
            source,
        })?;
        let staged = stage_path(path);
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&staged)
            .map_err(|source| ConfigError::Io {
                operation: "create staged configuration",
                path: staged.clone(),
                source,
            })?;
        if let Err(error) = file.write_all(contents) {
            let _ = fs::remove_file(&staged);
            return Err(ConfigError::Io {
                operation: "write staged configuration",
                path: staged,
                source: error,
            });
        }
        if fault == CommitFault::StagedFlush {
            let _ = fs::remove_file(&staged);
            return Err(ConfigError::InjectedFault {
                stage: "staged flush",
            });
        }
        file.sync_all().map_err(|source| ConfigError::Io {
            operation: "flush staged configuration",
            path: staged.clone(),
            source,
        })?;
        Ok(staged)
    }

    fn read_staged(&self, path: &Path, fault: CommitFault) -> Result<String, ConfigError> {
        if fault == CommitFault::RereadMismatch {
            return Ok("format_version = 1\n[candidate]\npage_size = 6\n".to_owned());
        }
        self.read(path)
    }

    fn replace(&self, staged: &Path, destination: &Path) -> Result<(), ConfigError> {
        let mut delay = REPLACE_FIRST_RETRY_DELAY;
        for attempt in 0.. {
            match fs::rename(staged, destination) {
                Ok(()) => return Ok(()),
                // The engine, an editor or a virus scanner can hold the file open for a
                // moment; that should not fail a settings change.
                Err(error) if attempt < REPLACE_RETRIES && is_transient_sharing_error(&error) => {
                    std::thread::sleep(delay);
                    delay = (delay * 2).min(REPLACE_MAX_RETRY_DELAY);
                }
                Err(source) => {
                    return Err(ConfigError::Io {
                        operation: "atomically replace configuration",
                        path: destination.to_path_buf(),
                        source,
                    })
                }
            }
        }
        unreachable!("the retry loop always returns")
    }

    fn restore_last_known_good(
        &self,
        previous_stage: Option<&Path>,
        lkg_path: &Path,
    ) -> Result<(), ConfigError> {
        if let Some(stage) = previous_stage {
            return self.replace(stage, lkg_path);
        }
        match fs::remove_file(lkg_path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(ConfigError::Io {
                operation: "restore last-known-good configuration",
                path: lkg_path.to_path_buf(),
                source,
            }),
        }
    }
}

/// Staged files of one transaction, removed when it returns.
#[derive(Default)]
struct StagedFiles(Vec<PathBuf>);

impl StagedFiles {
    fn keep(&mut self, path: PathBuf) -> PathBuf {
        self.0.push(path.clone());
        path
    }
}

impl Drop for StagedFiles {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = fs::remove_file(path);
        }
    }
}

fn is_transient_sharing_error(error: &io::Error) -> bool {
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    const ERROR_LOCK_VIOLATION: i32 = 33;
    cfg!(windows)
        && matches!(
            error.raw_os_error(),
            Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
        )
}

/// Removes staged copies of `path` that a killed writer left behind.
///
/// Only files older than [`ABANDONED_STAGE_AGE`] are touched, so a stage another process is
/// writing right now is left alone.
fn remove_abandoned_stages(path: &Path) {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    let mut prefix = name.to_os_string();
    prefix.push(".stage-");
    let Some(prefix) = prefix.to_str() else {
        return;
    };
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let is_stage = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(prefix));
        let abandoned = entry
            .metadata()
            .ok()
            .filter(fs::Metadata::is_file)
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age >= ABANDONED_STAGE_AGE);
        if is_stage && abandoned {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn stage_path(path: &Path) -> PathBuf {
    let sequence = STAGE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut value = path.as_os_str().to_owned();
    value.push(format!(".stage-{}-{sequence}", std::process::id()));
    PathBuf::from(value)
}

fn parse_overrides(text: &str) -> Result<ConfigOverrides, ConfigError> {
    let mut parsed: ConfigOverrides = toml::from_str(text).map_err(|error| ConfigError::Parse {
        message: error.to_string(),
    })?;
    parsed.candidate.normalize_layout_type();
    Ok(parsed)
}

/// Serde fallback for a missing `[candidate] layout_type` key.
fn default_candidate_layout_type() -> String {
    "automatic".to_owned()
}

fn serialize_overrides(overrides: &ConfigOverrides) -> Result<String, ConfigError> {
    toml::to_string(overrides).map_err(|error| ConfigError::Parse {
        message: error.to_string(),
    })
}

fn compare_field(differences: &mut Vec<ConfigDiff>, field: ConfigField, changed: bool) {
    if changed {
        differences.push(ConfigDiff { field });
    }
}

fn validate_snapshot(snapshot: &ConfigSnapshot) -> Result<(), ConfigError> {
    if snapshot.format_version != CONFIG_FORMAT_VERSION {
        return invalid("format_version must be 1");
    }
    validate_one_of("ui.language", &snapshot.ui.language, UI_LANGUAGE_VALUES)?;
    validate_one_of(
        "appearance.mode",
        &snapshot.appearance.mode,
        &["system", "light", "dark"],
    )?;
    validate_id("appearance.theme", &snapshot.appearance.theme, true)?;
    validate_one_of(
        "candidate.layout_type",
        &snapshot.candidate.layout_type,
        &["automatic", "stacked", "flow", "scroll", "vertical_text"],
    )?;
    if !(1..=9).contains(&snapshot.candidate.page_size) {
        return invalid("candidate.page_size must be between 1 and 9");
    }
    validate_finite_range(
        "candidate.max_width_dip",
        snapshot.candidate.max_width_dip,
        160.0,
        2048.0,
    )?;
    validate_finite_range(
        "candidate.scroll_cell_width_dip",
        snapshot.candidate.scroll_cell_width_dip,
        40.0,
        160.0,
    )?;
    validate_finite_range("candidate.opacity", snapshot.candidate.opacity, 0.2, 1.0)?;
    validate_finite_range(
        "candidate.geometry.padding_x_dip",
        snapshot.candidate.geometry.padding_x_dip,
        0.0,
        64.0,
    )?;
    validate_finite_range(
        "candidate.geometry.padding_y_dip",
        snapshot.candidate.geometry.padding_y_dip,
        0.0,
        64.0,
    )?;
    validate_finite_range(
        "candidate.geometry.item_padding_x_dip",
        snapshot.candidate.geometry.item_padding_x_dip,
        0.0,
        64.0,
    )?;
    validate_finite_range(
        "candidate.geometry.item_padding_y_dip",
        snapshot.candidate.geometry.item_padding_y_dip,
        0.0,
        64.0,
    )?;
    validate_finite_range(
        "candidate.geometry.row_gap_dip",
        snapshot.candidate.geometry.row_gap_dip,
        0.0,
        64.0,
    )?;
    validate_finite_range(
        "candidate.geometry.column_gap_dip",
        snapshot.candidate.geometry.column_gap_dip,
        0.0,
        64.0,
    )?;
    validate_finite_range(
        "candidate.geometry.border_width_dip",
        snapshot.candidate.geometry.border_width_dip,
        0.0,
        8.0,
    )?;
    validate_finite_range(
        "candidate.geometry.corner_radius_dip",
        snapshot.candidate.geometry.corner_radius_dip,
        0.0,
        64.0,
    )?;
    validate_one_of(
        "candidate.label.style",
        &snapshot.candidate.label.style,
        &["plain", "dot", "paren", "bracket", "circled"],
    )?;
    validate_finite_range(
        "candidate.label.font_scale",
        snapshot.candidate.label.font_scale,
        0.5,
        1.5,
    )?;
    validate_finite_range(
        "candidate.label.gap_dip",
        snapshot.candidate.label.gap_dip,
        0.0,
        64.0,
    )?;
    validate_label_sequence(&snapshot.candidate.label.sequence)?;
    validate_one_of(
        "candidate.preedit_mode",
        &snapshot.candidate.preedit_mode,
        &["inline", "panel"],
    )?;
    for (name, color) in &snapshot.candidate.colors {
        validate_color(name, color)?;
    }
    validate_font_families("fonts.ui.families", &snapshot.fonts.ui.families)?;
    validate_font_families(
        "fonts.candidate.families",
        &snapshot.fonts.candidate.families,
    )?;
    validate_finite_range(
        "fonts.candidate.size_dip",
        snapshot.fonts.candidate.size_dip,
        8.0,
        72.0,
    )?;
    if !(100..=900).contains(&snapshot.fonts.candidate.weight) {
        return invalid("fonts.candidate.weight must be between 100 and 900");
    }
    validate_font_families(
        "fonts.annotation.families",
        &snapshot.fonts.annotation.families,
    )?;
    validate_finite_range(
        "fonts.annotation.scale",
        snapshot.fonts.annotation.scale,
        0.5,
        2.0,
    )?;
    validate_font_families(
        "fonts.monospace.families",
        &snapshot.fonts.monospace.families,
    )?;
    if snapshot.input_methods.enabled.is_empty() {
        return invalid("input_methods.enabled must not be empty");
    }
    for id in &snapshot.input_methods.enabled {
        if !valid_stable_id(id, false) {
            return invalid("input_methods.enabled must contain stable non-empty IDs");
        }
    }
    if !snapshot
        .input_methods
        .enabled
        .contains(&snapshot.input_methods.default)
    {
        return invalid("input_methods.default must be in input_methods.enabled");
    }
    Ok(())
}

fn validate_one_of(field: &str, value: &str, values: &[&str]) -> Result<(), ConfigError> {
    if values.contains(&value) {
        Ok(())
    } else {
        invalid(&format!("{field} has an unsupported value"))
    }
}

fn validate_id(field: &str, value: &str, allow_builtin: bool) -> Result<(), ConfigError> {
    if valid_stable_id(value, allow_builtin) {
        Ok(())
    } else {
        invalid(&format!("{field} must be a stable theme ID"))
    }
}

fn valid_stable_id(value: &str, allow_builtin: bool) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'.' | b'_' | b'-' | b':')
        })
        && (allow_builtin || !value.starts_with("builtin:"))
}

fn validate_finite_range(
    field: &str,
    value: f32,
    minimum: f32,
    maximum: f32,
) -> Result<(), ConfigError> {
    if value.is_finite() && (minimum..=maximum).contains(&value) {
        Ok(())
    } else {
        invalid(&format!("{field} must be between {minimum} and {maximum}"))
    }
}

fn validate_label_sequence(values: &[String]) -> Result<(), ConfigError> {
    if values.is_empty()
        || values.len() > 9
        || values
            .iter()
            .any(|value| value.is_empty() || value.len() > 16)
    {
        return invalid(
            "candidate.label.sequence must contain 1 through 9 labels of at most 16 bytes",
        );
    }
    Ok(())
}

fn validate_color(name: &str, color: &str) -> Result<(), ConfigError> {
    let bytes = color.as_bytes();
    if matches!(bytes.len(), 7 | 9)
        && bytes.first() == Some(&b'#')
        && bytes[1..].iter().all(u8::is_ascii_hexdigit)
    {
        Ok(())
    } else {
        invalid(&format!(
            "candidate.colors.{name} must be #RRGGBB or #RRGGBBAA"
        ))
    }
}

fn validate_font_families(field: &str, values: &[String]) -> Result<(), ConfigError> {
    if values.is_empty()
        || values.len() > 8
        || values
            .iter()
            .any(|value| value.is_empty() || value.len() > 128)
    {
        return invalid(&format!(
            "{field} must contain 1 through 8 non-empty family names"
        ));
    }
    Ok(())
}

fn invalid(message: &str) -> Result<(), ConfigError> {
    Err(ConfigError::Validation {
        message: message.to_owned(),
    })
}

#[cfg(test)]
mod candidate_layout_decode_tests {
    use super::*;

    fn options(layout_type: &str) -> CandidateLayoutOptions {
        decode_candidate_layout_options(
            layout_type,
            ScrollDirection::Horizontal,
            VerticalTextColumnDirection::RightToLeft,
        )
    }

    #[test]
    fn decodes_stacked_to_vertical_paging_horizontal() {
        let decoded = options("stacked");
        assert_eq!(decoded.orientation, CandidateOrientation::Vertical);
        assert_eq!(decoded.overflow, OverflowBehavior::Paging);
        assert_eq!(decoded.writing_mode, WritingMode::Horizontal);
    }

    #[test]
    fn decodes_flow_to_horizontal_wrapping_horizontal() {
        let decoded = options("flow");
        assert_eq!(decoded.orientation, CandidateOrientation::Horizontal);
        assert_eq!(decoded.overflow, OverflowBehavior::Wrapping);
        assert_eq!(decoded.writing_mode, WritingMode::Horizontal);
    }

    #[test]
    fn decodes_scroll_to_horizontal_scrolling_horizontal() {
        let decoded = options("scroll");
        assert_eq!(decoded.orientation, CandidateOrientation::Horizontal);
        assert_eq!(decoded.overflow, OverflowBehavior::Scrolling);
        assert_eq!(decoded.writing_mode, WritingMode::Horizontal);
    }

    #[test]
    fn decodes_vertical_text_to_vertical_paging_vertical_rl() {
        let decoded = options("vertical_text");
        assert_eq!(decoded.orientation, CandidateOrientation::Vertical);
        assert_eq!(decoded.overflow, OverflowBehavior::Paging);
        assert_eq!(decoded.writing_mode, WritingMode::VerticalRl);
    }

    #[test]
    fn persisted_directions_select_the_matching_three_axis_plan() {
        let scroll = decode_candidate_layout_options(
            "scroll",
            ScrollDirection::Vertical,
            VerticalTextColumnDirection::RightToLeft,
        );
        assert_eq!(scroll.orientation, CandidateOrientation::Vertical);
        assert_eq!(scroll.overflow, OverflowBehavior::Scrolling);

        let vertical_text = decode_candidate_layout_options(
            "vertical_text",
            ScrollDirection::Horizontal,
            VerticalTextColumnDirection::LeftToRight,
        );
        assert_eq!(vertical_text.orientation, CandidateOrientation::Vertical);
        assert_eq!(vertical_text.writing_mode, WritingMode::VerticalLr);
    }

    #[test]
    fn decodes_automatic_to_defaults() {
        let decoded = options("automatic");
        assert_eq!(
            decoded,
            CandidateLayoutOptions {
                orientation: CandidateOrientation::Horizontal,
                overflow: OverflowBehavior::Paging,
                writing_mode: WritingMode::Horizontal,
            }
        );
    }

    #[test]
    fn struct_default_matches_automatic_decode() {
        assert_eq!(CandidateLayoutOptions::default(), options("automatic"));
    }

    #[test]
    fn unknown_layout_type_falls_back_to_automatic() {
        assert_eq!(
            options("sideways"),
            CandidateLayoutOptions {
                orientation: CandidateOrientation::Horizontal,
                overflow: OverflowBehavior::Paging,
                writing_mode: WritingMode::Horizontal,
            }
        );
    }
}

#[cfg(test)]
mod visual_draft_tests {
    use super::*;
    use std::fs;

    #[test]
    fn every_shipped_theme_resolves_distinct_light_and_dark_colors() {
        let root = std::env::temp_dir().join(format!(
            "fcitx5-config-builtin-themes-{}",
            std::process::id()
        ));
        let sources =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../resources/themes");
        let store = FileStore::new();
        let path = root.join("config.toml");
        for name in BUILTIN_THEME_NAMES {
            let theme = root.join("themes").join(name).join("theme.toml");
            fs::create_dir_all(theme.parent().expect("theme parent")).expect("create theme dir");
            fs::copy(sources.join(name).join("theme.toml"), &theme).expect("copy shipped theme");
            let mut backgrounds = Vec::new();
            for mode in ["light", "dark"] {
                let mut core = ConfigCore::compiled_defaults();
                for edit in [
                    ConfigEdit::Theme(format!("builtin:{name}")),
                    ConfigEdit::AppearanceMode(mode.to_owned()),
                ] {
                    core.execute(ConfigCommand::Set(edit), &store, &path)
                        .expect("valid theme draft");
                }
                let snapshot = core.preview_visual_snapshot(&root, Path::new(""), false);
                let colors = snapshot.candidate().colors();
                let background = colors.get("background").cloned();
                assert!(background.is_some(), "{name}/{mode} has a background");
                assert_ne!(
                    colors.get("selected_background"),
                    colors.get("selected_candidate_text"),
                    "{name}/{mode} selection text stays readable"
                );
                backgrounds.push(background);
            }
            assert_ne!(
                backgrounds[0], backgrounds[1],
                "{name} has distinct light and dark"
            );
        }
        let mut core = ConfigCore::compiled_defaults();
        core.execute(
            ConfigCommand::Set(ConfigEdit::Theme("builtin:nord".to_owned())),
            &store,
            &path,
        )
        .expect("valid theme draft");
        core.execute(
            ConfigCommand::Set(ConfigEdit::AppearanceMode("dark".to_owned())),
            &store,
            &path,
        )
        .expect("valid mode draft");
        let snapshot = core.preview_visual_snapshot(&root, Path::new(""), false);
        assert_eq!(
            snapshot.candidate().colors().get("background"),
            Some(&"#2E3440FF".to_owned())
        );
        assert_eq!(builtin_theme_name("builtin:nord"), Some("nord"));
        assert_eq!(builtin_theme_name("builtin:../x"), None);
        assert_eq!(builtin_theme_name("nord"), None);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn draft_visual_snapshot_applies_theme_then_draft_overrides() {
        let root =
            std::env::temp_dir().join(format!("fcitx5-config-visual-draft-{}", std::process::id()));
        let theme = root.join("themes/default/theme.toml");
        fs::create_dir_all(theme.parent().expect("theme parent")).expect("create theme parent");
        fs::write(
            &theme,
            include_str!("../../../resources/themes/default/theme.toml"),
        )
        .expect("write builtin theme");

        let store = FileStore::new();
        let path = root.join("config.toml");
        let mut core = ConfigCore::compiled_defaults();
        for edit in [
            ConfigEdit::AppearanceMode("dark".to_owned()),
            ConfigEdit::CandidateFontSizeDip(22.0),
        ] {
            core.execute(ConfigCommand::Set(edit), &store, &path)
                .expect("valid visual draft");
        }
        let snapshot = core.preview_visual_snapshot(&root, Path::new(""), false);
        assert_eq!(
            snapshot.candidate().colors().get("background"),
            Some(&"#1F1F1FFF".to_owned())
        );
        assert_eq!(snapshot.fonts().candidate().size_dip(), 22.0);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn selected_ui_language_survives_settings_close_and_reopen() {
        let root = std::env::temp_dir().join(format!(
            "fcitx5-config-language-reopen-{}-{}",
            std::process::id(),
            STAGE_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).expect("create temporary config directory");
        let path = root.join("config.toml");
        let store = FileStore::new();
        let mut core = ConfigCore::compiled_defaults();
        core.execute(
            ConfigCommand::Set(ConfigEdit::UiLanguage("ja-JP".to_owned())),
            &store,
            &path,
        )
        .expect("select supported UI language");
        core.apply(&store, &path, CommitFault::None)
            .expect("persist selected UI language");

        let reopened = ConfigCore::load(&store, &path).expect("reopen persisted config");
        assert_eq!(reopened.current().ui().language(), "ja-JP");
        let _ = fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod staged_write_tests {
    use super::*;
    use std::fs;

    fn temporary_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "fcitx5-config-{name}-{}-{}",
            std::process::id(),
            STAGE_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).expect("create temporary config directory");
        root
    }

    fn stage_files(root: &Path) -> Vec<String> {
        fs::read_dir(root)
            .expect("list config directory")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".stage-"))
            .collect()
    }

    #[test]
    fn a_failed_apply_leaves_no_staged_files() {
        let root = temporary_root("failed-apply");
        let path = root.join("config.toml");
        let lkg_path = FileStore::last_known_good_path(&path);
        fs::write(&lkg_path, vec![b'#'; MAX_CONFIG_BYTES as usize + 1])
            .expect("write oversized last-known-good");
        let store = FileStore::new();
        let mut core = ConfigCore::compiled_defaults();
        core.apply(&store, &path, CommitFault::None)
            .expect_err("an unreadable last-known-good stops the commit");
        assert_eq!(stage_files(&root), Vec::<String>::new());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn apply_removes_stages_a_killed_writer_left_behind() {
        let root = temporary_root("abandoned-stage");
        let path = root.join("config.toml");
        let abandoned = root.join("config.toml.stage-1-0");
        let recent = root.join("config.toml.lkg.stage-2-0");
        fs::write(&abandoned, b"partial").expect("write abandoned stage");
        fs::write(&recent, b"in progress").expect("write recent stage");
        fs::File::options()
            .write(true)
            .open(&abandoned)
            .and_then(|file| {
                file.set_modified(std::time::SystemTime::now() - ABANDONED_STAGE_AGE * 2)
            })
            .expect("age abandoned stage");

        let store = FileStore::new();
        let mut core = ConfigCore::compiled_defaults();
        core.apply(&store, &path, CommitFault::None)
            .expect("apply after an abandoned stage");
        assert!(!abandoned.exists());
        assert!(recent.exists(), "a stage still being written is kept");
        let _ = fs::remove_dir_all(root);
    }
}
