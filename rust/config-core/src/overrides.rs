#![forbid(unsafe_code)]

//! Sparse user overrides as stored in config.toml, and how they apply to defaults.

use super::*;

/// Sparse user overrides persisted in `config.toml`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConfigOverrides {
    pub(super) format_version: u32,
    #[serde(default, skip_serializing_if = "UiOverrides::is_empty")]
    pub(super) ui: UiOverrides,
    #[serde(default, skip_serializing_if = "AppearanceOverrides::is_empty")]
    pub(super) appearance: AppearanceOverrides,
    #[serde(default, skip_serializing_if = "CandidateOverrides::is_empty")]
    pub(super) candidate: CandidateOverrides,
    #[serde(default, skip_serializing_if = "FontsOverrides::is_empty")]
    pub(super) fonts: FontsOverrides,
    #[serde(default, skip_serializing_if = "InputMethodsOverrides::is_empty")]
    pub(super) input_methods: InputMethodsOverrides,
    #[serde(default, skip_serializing_if = "HotkeysOverrides::is_empty")]
    pub(super) hotkeys: HotkeysOverrides,
    /// Fcitx-owned and forward-compatible TOML is retained verbatim by the
    /// Windows Config transaction without becoming a second semantic owner.
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) passthrough: BTreeMap<String, toml::Value>,
}

impl ConfigOverrides {
    pub(super) fn empty() -> Self {
        Self {
            format_version: CONFIG_FORMAT_VERSION,
            ..Self::default()
        }
    }

    pub(super) fn clear_known_overrides(&mut self) {
        self.format_version = CONFIG_FORMAT_VERSION;
        self.ui.language = None;
        self.ui.mode_hint = None;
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
    pub(super) enabled: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) default: Option<String>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) passthrough: BTreeMap<String, toml::Value>,
}

impl InputMethodsOverrides {
    pub(super) fn is_empty(&self) -> bool {
        self.enabled.is_none() && self.default.is_none() && self.passthrough.is_empty()
    }
}

/// Sparse Engine hotkey overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HotkeysOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) toggle_input_method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) next_input_method: Option<String>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) passthrough: BTreeMap<String, toml::Value>,
}

impl HotkeysOverrides {
    pub(super) fn is_empty(&self) -> bool {
        self.toggle_input_method.is_none()
            && self.next_input_method.is_none()
            && self.passthrough.is_empty()
    }
}

/// Sparse UI overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UiOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) mode_hint: Option<bool>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) passthrough: BTreeMap<String, toml::Value>,
}

impl UiOverrides {
    pub(super) fn is_empty(&self) -> bool {
        self.language.is_none() && self.mode_hint.is_none() && self.passthrough.is_empty()
    }
}

/// Sparse appearance overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AppearanceOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) theme: Option<String>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) passthrough: BTreeMap<String, toml::Value>,
}

impl AppearanceOverrides {
    pub(super) fn is_empty(&self) -> bool {
        self.mode.is_none() && self.theme.is_none() && self.passthrough.is_empty()
    }
}

/// Sparse candidate overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CandidateOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) layout_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) scroll_direction: Option<ScrollDirection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) vertical_text_column_direction: Option<VerticalTextColumnDirection>,
    /// Legacy `orientation` key, accepted on read and migrated to
    /// `layout_type`; never serialized after normalization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) orientation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) page_size: Option<u8>,
    /// Legacy `scroll_mode` key, accepted on read and migrated to
    /// `layout_type`; never serialized after normalization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) scroll_mode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) max_width_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) scroll_cell_width_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) opacity: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) preedit_mode: Option<String>,
    #[serde(default, skip_serializing_if = "CandidateGeometryOverrides::is_empty")]
    pub(super) geometry: CandidateGeometryOverrides,
    #[serde(default, skip_serializing_if = "CandidateLabelOverrides::is_empty")]
    pub(super) label: CandidateLabelOverrides,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) colors: BTreeMap<String, String>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) passthrough: BTreeMap<String, toml::Value>,
}

impl CandidateOverrides {
    pub(super) fn is_empty(&self) -> bool {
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
    pub(super) fn normalize_layout_type(&mut self) {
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
    pub(super) padding_x_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) padding_y_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) item_padding_x_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) item_padding_y_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) row_gap_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) column_gap_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) border_width_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) corner_radius_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) shadow: Option<bool>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) passthrough: BTreeMap<String, toml::Value>,
}

impl CandidateGeometryOverrides {
    pub(super) fn is_empty(&self) -> bool {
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

    pub(super) fn clear_known_overrides(&mut self) {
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
    pub(super) visible: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) sequence: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) font_scale: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) gap_dip: Option<f32>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) passthrough: BTreeMap<String, toml::Value>,
}

impl CandidateLabelOverrides {
    pub(super) fn is_empty(&self) -> bool {
        self.visible.is_none()
            && self.style.is_none()
            && self.sequence.is_none()
            && self.font_scale.is_none()
            && self.gap_dip.is_none()
            && self.passthrough.is_empty()
    }

    pub(super) fn clear_known_overrides(&mut self) {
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
    pub(super) ui: FontFamiliesOverrides,
    #[serde(default, skip_serializing_if = "CandidateFontOverrides::is_empty")]
    pub(super) candidate: CandidateFontOverrides,
    #[serde(default, skip_serializing_if = "AnnotationFontOverrides::is_empty")]
    pub(super) annotation: AnnotationFontOverrides,
    #[serde(default, skip_serializing_if = "FontFamiliesOverrides::is_empty")]
    pub(super) monospace: FontFamiliesOverrides,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) passthrough: BTreeMap<String, toml::Value>,
}

impl FontsOverrides {
    pub(super) fn is_empty(&self) -> bool {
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
    pub(super) families: Option<Vec<String>>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) passthrough: BTreeMap<String, toml::Value>,
}

impl FontFamiliesOverrides {
    pub(super) fn is_empty(&self) -> bool {
        self.families.is_none() && self.passthrough.is_empty()
    }
}

/// Sparse candidate font overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CandidateFontOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) families: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) size_dip: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) weight: Option<u16>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) passthrough: BTreeMap<String, toml::Value>,
}

impl CandidateFontOverrides {
    pub(super) fn is_empty(&self) -> bool {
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
    pub(super) families: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) scale: Option<f32>,
    #[serde(default, flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) passthrough: BTreeMap<String, toml::Value>,
}

impl AnnotationFontOverrides {
    pub(super) fn is_empty(&self) -> bool {
        self.families.is_none() && self.scale.is_none() && self.passthrough.is_empty()
    }
}

pub(super) fn apply_overrides(resolved: &mut ConfigSnapshot, overrides: &ConfigOverrides) {
    if let Some(value) = &overrides.ui.language {
        resolved.ui.language.clone_from(value);
    }
    if let Some(value) = overrides.ui.mode_hint {
        resolved.ui.mode_hint = value;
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

pub(super) fn apply_geometry_overrides(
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

pub(super) fn apply_label_overrides(
    label: &mut CandidateLabel,
    overrides: &CandidateLabelOverrides,
) {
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
