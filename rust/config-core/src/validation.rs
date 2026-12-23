#![forbid(unsafe_code)]

//! Checks a resolved snapshot must pass before it is committed.

use super::*;

pub(super) fn validate_snapshot(snapshot: &ConfigSnapshot) -> Result<(), ConfigError> {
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

pub(super) fn validate_one_of(
    field: &str,
    value: &str,
    values: &[&str],
) -> Result<(), ConfigError> {
    if values.contains(&value) {
        Ok(())
    } else {
        invalid(&format!("{field} has an unsupported value"))
    }
}

pub(super) fn validate_id(
    field: &str,
    value: &str,
    allow_builtin: bool,
) -> Result<(), ConfigError> {
    if valid_stable_id(value, allow_builtin) {
        Ok(())
    } else {
        invalid(&format!("{field} must be a stable theme ID"))
    }
}

pub(super) fn valid_stable_id(value: &str, allow_builtin: bool) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'.' | b'_' | b'-' | b':')
        })
        && (allow_builtin || !value.starts_with("builtin:"))
}

pub(super) fn validate_finite_range(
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

pub(super) fn validate_label_sequence(values: &[String]) -> Result<(), ConfigError> {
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

pub(super) fn validate_color(name: &str, color: &str) -> Result<(), ConfigError> {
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

pub(super) fn validate_font_families(field: &str, values: &[String]) -> Result<(), ConfigError> {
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

pub(super) fn invalid(message: &str) -> Result<(), ConfigError> {
    Err(ConfigError::Validation {
        message: message.to_owned(),
    })
}
