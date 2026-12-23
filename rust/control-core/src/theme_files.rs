#![forbid(unsafe_code)]

//! Theme files on disk: discovery, import and the checks an imported theme must pass.

use super::*;

pub(super) const THEME_FILE_NAME: &str = "theme.toml";

pub(super) fn user_themes_dir(data_root: &std::path::Path) -> Option<PathBuf> {
    if data_root.as_os_str().is_empty() {
        return None;
    }
    Some(data_root.join("themes"))
}

pub(super) fn theme_file_path(theme_dir: &std::path::Path) -> Option<PathBuf> {
    if theme_dir.as_os_str().is_empty() {
        return None;
    }
    Some(theme_dir.join(THEME_FILE_NAME))
}

pub(super) fn user_theme_file(data_root: &std::path::Path, id: &str) -> Option<PathBuf> {
    if !theme_id_valid(id) {
        return None;
    }
    Some(user_themes_dir(data_root)?.join(id).join(THEME_FILE_NAME))
}

pub(super) fn theme_operation_ok_json(id: &str, operation: &str) -> Vec<u8> {
    format!(
        "{{\"format_version\":1,\"operation\":\"{}\",\"theme\":\"{}\",\"result\":\"ok\"}}",
        operation, id
    )
    .into_bytes()
}

pub(super) fn validate_theme_import_text(text: &[u8]) -> Result<ThemeSummary, i32> {
    let summary = parse_theme_summary(text).ok_or(CONTROL_THEME_OPERATION_UNSAFE_IMPORT)?;
    let text = std::str::from_utf8(text).map_err(|_| CONTROL_THEME_OPERATION_UNSAFE_IMPORT)?;
    let lower = text.to_ascii_lowercase();
    if lower.contains("..\\")
        || lower.contains("../")
        || lower.contains("http://")
        || lower.contains("https://")
        || lower.contains("\\\\")
        || lower.contains(".ps1")
        || lower.contains(".exe")
    {
        return Err(CONTROL_THEME_OPERATION_UNSAFE_IMPORT);
    }
    // Config Core decides what a loadable theme is; never install one it would reject.
    if !fcitx5_config_core::check_theme_text(text, None).is_usable() {
        return Err(CONTROL_THEME_OPERATION_UNSAFE_IMPORT);
    }
    Ok(summary)
}

pub(super) fn import_theme(
    data_root: &std::path::Path,
    source_path: &std::path::Path,
) -> Result<Vec<u8>, i32> {
    let text = read_file_bounded(source_path.to_path_buf(), 512 * 1024)
        .map_err(|_| CONTROL_THEME_OPERATION_IO_ERROR)?;
    let summary = validate_theme_import_text(&text)?;
    let destination =
        user_theme_file(data_root, &summary.id).ok_or(CONTROL_THEME_OPERATION_INVALID)?;
    if destination.exists() {
        return Err(CONTROL_THEME_OPERATION_ALREADY_EXISTS);
    }
    atomic_write_utf8_file(destination, &text).map_err(|_| CONTROL_THEME_OPERATION_IO_ERROR)?;
    Ok(theme_operation_ok_json(&summary.id, "import"))
}

pub(super) fn is_lower_theme_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && bytes[0].is_ascii_lowercase()
        && bytes.iter().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-' | b'_')
        })
}

pub(super) struct ThemeDiscoveryEntryOwned {
    pub(super) path: PathBuf,
    pub(super) id: String,
    pub(super) source: &'static str,
}

pub(super) fn discover_themes(
    install_root: &std::path::Path,
    data_root: &std::path::Path,
) -> Vec<ThemeDiscoveryEntryOwned> {
    let mut entries = Vec::new();
    for name in fcitx5_config_core::BUILTIN_THEME_NAMES {
        let id = format!("builtin:{name}");
        if let Some(path) = fcitx5_config_core::builtin_theme_file(install_root, &id) {
            entries.push(ThemeDiscoveryEntryOwned {
                path,
                id,
                source: "builtin",
            });
        }
    }
    let Some(user_themes) = user_themes_dir(data_root) else {
        return entries;
    };
    let Ok(directory) = std::fs::read_dir(user_themes) else {
        return entries;
    };
    for entry in directory.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().into_owned();
        if !is_lower_theme_id(&id) {
            continue;
        }
        let Some(path) = theme_file_path(&entry.path()) else {
            continue;
        };
        entries.push(ThemeDiscoveryEntryOwned {
            path,
            id,
            source: "user",
        });
    }
    entries.sort_by(|left, right| left.id.cmp(&right.id));
    entries
}

pub(super) struct ThemeSummary {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) version: String,
    pub(super) license: String,
    pub(super) description: String,
    pub(super) has_light_branch: bool,
    pub(super) has_dark_branch: bool,
}

pub(super) fn table_has_only(table: &toml_edit::Table, allowed: &[&str]) -> bool {
    table.iter().all(|(key, _)| allowed.contains(&key))
}

pub(super) fn theme_id_valid(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes.iter().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-' | b'_')
        })
}

pub(super) fn theme_palette_key_valid(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes.iter().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-' | b'_')
        })
}

pub(super) fn theme_color_hex_valid(value: &str) -> bool {
    let bytes = value.as_bytes();
    matches!(bytes.len(), 7 | 9) && bytes[0] == b'#' && bytes[1..].iter().all(u8::is_ascii_hexdigit)
}

pub(super) fn theme_palette_reference(value: &str) -> Option<&str> {
    let value = value.trim();
    let name = value.strip_prefix("${")?.strip_suffix('}')?;
    theme_palette_key_valid(name).then_some(name)
}

pub(super) fn required_theme_string(table: &toml_edit::Table, key: &str) -> Option<String> {
    let value = table.get(key)?.as_str()?;
    (!value.is_empty()).then(|| value.to_owned())
}

pub(super) fn theme_common_table(root: &toml_edit::Table) -> Option<Option<&toml_edit::Table>> {
    let Some(common) = root.get("common") else {
        return Some(None);
    };
    let common = common.as_table()?;
    table_has_only(common, &["candidate", "fonts"]).then_some(Some(common))
}

pub(super) fn theme_branch_table<'a>(
    root: &'a toml_edit::Table,
    key: &str,
) -> Option<Option<&'a toml_edit::Table>> {
    let Some(branch) = root.get(key) else {
        return Some(None);
    };
    let branch = branch.as_table()?;
    if !table_has_only(branch, &["candidate", "palette"]) {
        return None;
    }
    if let Some(palette) = branch.get("palette") {
        validate_theme_palette_table(palette.as_table()?)?;
    }
    let Some(candidate) = branch.get("candidate") else {
        return Some(Some(branch));
    };
    let candidate = candidate.as_table()?;
    if !table_has_only(candidate, &["colors"]) {
        return None;
    }
    Some(Some(branch))
}

pub(super) fn theme_branch_has_colors(root: &toml_edit::Table, key: &str) -> Option<bool> {
    let Some(branch) = theme_branch_table(root, key)? else {
        return Some(false);
    };
    let Some(candidate) = branch.get("candidate") else {
        return Some(false);
    };
    let candidate = candidate.as_table()?;
    let Some(colors) = candidate.get("colors") else {
        return Some(false);
    };
    let colors = colors.as_table()?;
    Some(!colors.is_empty())
}

pub(super) fn validate_theme_palette_table(table: &toml_edit::Table) -> Option<()> {
    for (key, value) in table.iter() {
        if !theme_palette_key_valid(key) {
            return None;
        }
        let value = value.as_str()?.trim();
        if value.is_empty()
            || value.len() > 96
            || (!theme_color_hex_valid(value) && theme_palette_reference(value).is_none())
        {
            return None;
        }
    }
    Some(())
}

pub(super) fn parse_theme_document(text: &[u8]) -> Option<toml_edit::DocumentMut> {
    if text.len() > 512 * 1024 {
        return None;
    }
    let text = std::str::from_utf8(text).ok()?;
    text.parse::<toml_edit::DocumentMut>().ok()
}

pub(super) fn theme_summary_from_root(root: &toml_edit::Table) -> Option<ThemeSummary> {
    if !table_has_only(
        root,
        &[
            "format_version",
            "theme",
            "palette",
            "common",
            "light",
            "dark",
        ],
    ) {
        return None;
    }
    if root.get("format_version")?.as_integer()? != 1 {
        return None;
    }
    if let Some(palette) = root.get("palette") {
        validate_theme_palette_table(palette.as_table()?)?;
    }
    theme_common_table(root)?;
    let metadata = root.get("theme")?.as_table()?;
    if !table_has_only(
        metadata,
        &["id", "name", "version", "license", "description", "author"],
    ) {
        return None;
    }
    let id = required_theme_string(metadata, "id")?;
    if !theme_id_valid(&id) {
        return None;
    }
    Some(ThemeSummary {
        id,
        name: required_theme_string(metadata, "name")?,
        version: required_theme_string(metadata, "version")?,
        license: required_theme_string(metadata, "license")?,
        description: metadata
            .get("description")
            .and_then(toml_edit::Item::as_str)
            .unwrap_or_default()
            .to_owned(),
        has_light_branch: theme_branch_has_colors(root, "light")?,
        has_dark_branch: theme_branch_has_colors(root, "dark")?,
    })
}

pub(super) fn parse_theme_summary(text: &[u8]) -> Option<ThemeSummary> {
    let value = parse_theme_document(text)?;
    theme_summary_from_root(value.as_table())
}
