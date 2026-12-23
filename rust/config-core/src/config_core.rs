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
pub const BUILTIN_THEME_NAMES: &[&str] = &[
    "default", "ink", "azure", "sakura", "nord", "amber", "graphite", "jade", "cinnabar", "indigo",
    "lavender", "sunset",
];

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
    #[serde(default = "default_mode_hint")]
    mode_hint: bool,
}

fn default_mode_hint() -> bool {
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

/// The settings exposed for mutation through the shared Config Core.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfigEdit {
    /// Sets the UI display language.
    UiLanguage(String),
    /// Turns the hint beside the caret after a mode switch on or off.
    UiModeHint(bool),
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
    /// Resets the mode hint switch.
    UiModeHint,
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

    /// Returns the look of `theme_id` alone, without the Draft, for theme pickers.
    ///
    /// A theme that does not load yields the defaults, which is what the
    /// Candidate window shows for it.
    #[must_use]
    pub fn theme_visual_snapshot(
        &self,
        installation_root: &Path,
        data_root: &Path,
        theme_id: &str,
        dark: bool,
    ) -> ConfigSnapshot {
        let mut snapshot = self.defaults.clone();
        if let Some(theme) = load_theme_overrides(installation_root, data_root, theme_id, dark) {
            apply_overrides(&mut snapshot, &theme);
        }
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
            ConfigField::UiModeHint,
            current.ui.mode_hint != draft.ui.mode_hint,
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
            ConfigField::UiModeHint => self.draft.ui.mode_hint = None,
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
            ConfigEdit::UiModeHint(value) => self.draft.ui.mode_hint = Some(value),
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

#[path = "theme.rs"]
mod theme;

#[path = "theme_import.rs"]
mod theme_import;

use theme::load_theme_overrides;
pub use theme::{
    check_theme_text, list_user_themes, theme_problem, ThemeCheck, UserTheme, MAX_USER_THEMES,
};
pub use theme_import::{
    convert_color_schemes, ImportedTheme, MAX_IMPORTED_THEMES, MAX_THEME_IMPORT_BYTES,
};

impl ConfigEdit {
    /// Parses one CLI field/value pair into a typed Draft edit.
    ///
    /// # Errors
    ///
    /// Returns an error for an unsupported field or malformed value.
    pub fn from_cli(field: &str, value: &str) -> Result<Self, ConfigError> {
        match field {
            "ui.language" => Ok(Self::UiLanguage(value.to_owned())),
            "ui.mode_hint" => value
                .parse::<bool>()
                .map(Self::UiModeHint)
                .map_err(|_| ConfigError::Parse {
                    message: "ui.mode_hint must be true or false".to_owned(),
                }),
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
            "ui.mode_hint" => Ok(Self::UiModeHint),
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

#[path = "file_store.rs"]
mod file_store;
#[path = "overrides.rs"]
mod overrides;
#[path = "validation.rs"]
mod validation;
pub use file_store::*;
pub use overrides::*;
use validation::*;

#[cfg(test)]
#[path = "config_core_tests.rs"]
mod config_core_tests;
