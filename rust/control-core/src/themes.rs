#![forbid(unsafe_code)]

//! Lists, checks, converts and imports themes.

use super::*;

pub(super) fn theme_records_for_paths(
    install_root: &std::path::Path,
    data_root: &std::path::Path,
) -> Vec<ThemeRecordOwned> {
    discover_themes(install_root, data_root)
        .into_iter()
        .filter_map(|entry| {
            let text = read_file_bounded(entry.path, 512 * 1024).ok()?;
            let summary = parse_theme_summary(&text)?;
            (summary.id == entry.id || entry.source == "builtin").then_some((
                entry.id,
                entry.source.to_owned(),
                summary.name,
                summary.version,
                summary.license,
                summary.description,
                summary.has_light_branch,
                summary.has_dark_branch,
            ))
        })
        .collect()
}

pub(super) fn theme_records(data_root: &std::path::Path) -> Vec<ThemeRecordOwned> {
    control_install_root()
        .map(|install_root| theme_records_for_paths(&install_root, data_root))
        .unwrap_or_default()
}

pub fn control_themes_list_json(data_root: &std::path::Path) -> Result<String, &'static str> {
    let records = theme_records(data_root);
    let views: Vec<_> = records
        .iter()
        .map(|record| Fcitx5ControlThemeRecord {
            id: view(&record.0),
            source: view(&record.1),
            name: view(&record.2),
            version: view(&record.3),
            license: view(&record.4),
            description: view(&record.5),
        })
        .collect();
    let json = themes_json(&views).ok_or("unable to format themes")?;
    String::from_utf8(json).map_err(|_| "unable to format themes")
}

pub fn control_themes_list_json_for_paths(
    install_root: &std::path::Path,
    data_root: &std::path::Path,
) -> Result<String, &'static str> {
    let records = theme_records_for_paths(install_root, data_root);
    let views: Vec<_> = records
        .iter()
        .map(|record| Fcitx5ControlThemeRecord {
            id: view(&record.0),
            source: view(&record.1),
            name: view(&record.2),
            version: view(&record.3),
            license: view(&record.4),
            description: view(&record.5),
        })
        .collect();
    String::from_utf8(themes_json(&views).ok_or("unable to format themes")?)
        .map_err(|_| "unable to format themes")
}

pub fn control_theme_detail_json(
    data_root: &std::path::Path,
    requested_id: &str,
) -> Result<String, &'static str> {
    let record = theme_records(data_root)
        .into_iter()
        .find(|record| record.0 == requested_id)
        .ok_or("theme is unknown")?;
    let detail = Fcitx5ControlThemeDetail {
        theme: Fcitx5ControlThemeRecord {
            id: view(&record.0),
            source: view(&record.1),
            name: view(&record.2),
            version: view(&record.3),
            license: view(&record.4),
            description: view(&record.5),
        },
        has_light_branch: u8::from(record.6),
        has_dark_branch: u8::from(record.7),
    };
    String::from_utf8(theme_detail_json(&detail).ok_or("unable to format theme")?)
        .map_err(|_| "unable to format theme")
}

pub fn control_theme_detail_json_for_paths(
    install_root: &std::path::Path,
    data_root: &std::path::Path,
    requested_id: &str,
) -> Result<String, &'static str> {
    let record = theme_records_for_paths(install_root, data_root)
        .into_iter()
        .find(|record| record.0 == requested_id)
        .ok_or("theme is unknown")?;
    let detail = Fcitx5ControlThemeDetail {
        theme: Fcitx5ControlThemeRecord {
            id: view(&record.0),
            source: view(&record.1),
            name: view(&record.2),
            version: view(&record.3),
            license: view(&record.4),
            description: view(&record.5),
        },
        has_light_branch: u8::from(record.6),
        has_dark_branch: u8::from(record.7),
    };
    String::from_utf8(theme_detail_json(&detail).ok_or("unable to format theme")?)
        .map_err(|_| "unable to format theme")
}

pub(super) fn theme_operation_error(status: i32) -> &'static str {
    match status {
        CONTROL_THEME_OPERATION_INVALID => "invalid_theme",
        CONTROL_THEME_OPERATION_NOT_FOUND => "theme_not_found",
        CONTROL_THEME_OPERATION_ALREADY_EXISTS => "theme_already_exists",
        CONTROL_THEME_OPERATION_UNSAFE_IMPORT => "unsafe_theme",
        CONTROL_THEME_OPERATION_READ_ONLY => "theme_read_only",
        _ => "theme_operation_failed",
    }
}

/// Checks a theme file the way the candidate window loads it and returns a line-per-finding
/// report with whether the theme is usable.
///
/// # Errors
///
/// Returns an error when the file cannot be read as a theme-sized UTF-8 text.
pub fn control_theme_check(source: &std::path::Path) -> Result<(String, bool), &'static str> {
    const MAX_THEME_BYTES: u64 = 512 * 1024;
    let metadata = std::fs::metadata(source).map_err(|_| "theme file was not found")?;
    if !metadata.is_file() || metadata.len() > MAX_THEME_BYTES {
        return Err("theme file must be a regular file of at most 512 KiB");
    }
    let text = std::fs::read_to_string(source).map_err(|_| "theme file is not UTF-8 text")?;
    let check = fcitx5_config_core::check_theme_text(&text, None);
    let mut report = String::new();
    for error in &check.errors {
        report.push_str("error: ");
        report.push_str(error);
        report.push('\n');
    }
    for warning in &check.warnings {
        report.push_str("warning: ");
        report.push_str(warning);
        report.push('\n');
    }
    if check.errors.is_empty() && check.warnings.is_empty() {
        report.push_str("ok: the theme loads and every color is readable\n");
    }
    Ok((report, check.is_usable()))
}

/// Converts the color schemes in a Rime/Weasel file, a Fcitx5 classic UI `theme.conf` or a
/// Fcitx5 macOS theme and installs each as a user theme. Returns one line per scheme.
///
/// # Errors
///
/// Returns an error when the file cannot be read or holds no color scheme.
pub fn control_theme_convert(
    data_root: &std::path::Path,
    source: &std::path::Path,
) -> Result<String, &'static str> {
    let bytes = read_file_bounded(
        source.to_path_buf(),
        fcitx5_config_core::MAX_THEME_IMPORT_BYTES as u64,
    )
    .map_err(|_| "color scheme file must be a readable file of at most 1 MiB")?;
    let text = String::from_utf8(bytes).map_err(|_| "color scheme file is not UTF-8 text")?;
    let source_name = source
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let themes = match fcitx5_config_core::convert_color_schemes(&text, source_name) {
        Ok(themes) => themes,
        Err(reason) => return Ok(format!("error: {reason}\n")),
    };
    let mut report = String::new();
    for theme in themes {
        let outcome = match user_theme_file(data_root, &theme.id) {
            None => "skipped (invalid id)",
            Some(destination) if destination.exists() => "skipped (already installed)",
            Some(destination) => {
                if validate_theme_import_text(theme.toml.as_bytes()).is_err() {
                    "skipped (rejected by the theme check)"
                } else if atomic_write_utf8_file(destination, theme.toml.as_bytes()).is_err() {
                    "failed (could not write)"
                } else {
                    "installed"
                }
            }
        };
        report.push_str(&format!(
            "{outcome}: {} ({}), {} readability warning(s)\n",
            theme.id,
            theme.name,
            theme.warnings.len()
        ));
    }
    Ok(report)
}

pub fn control_theme_import(
    data_root: &std::path::Path,
    source: &std::path::Path,
) -> Result<String, &'static str> {
    control_theme_import_for_paths(data_root, source)
}

pub fn control_theme_import_for_paths(
    data_root: &std::path::Path,
    source: &std::path::Path,
) -> Result<String, &'static str> {
    let bytes = import_theme(data_root, source).map_err(theme_operation_error)?;
    String::from_utf8(bytes).map_err(|_| "unable to format theme operation")
}
