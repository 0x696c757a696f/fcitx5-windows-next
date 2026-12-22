#![forbid(unsafe_code)]

//! Candidate themes: strict `theme.toml` data that sets colors and shape.
//!
//! A theme never executes code and never decides layout, page size or font size; those belong
//! to the user. Every failure has a message an author can act on.

use super::*;

/// Most user themes listed in Settings; further directories are ignored.
pub const MAX_USER_THEMES: usize = 64;
const MAX_METADATA_TEXT: usize = 256;
const MAX_DESCRIPTION: usize = 4096;
const MAX_PALETTE_VALUE: usize = 96;
/// WCAG AA for body text.
const MIN_TEXT_CONTRAST: f32 = 4.5;
/// WCAG AA for large text and interface parts: labels, comments and the selection.
const MIN_SECONDARY_CONTRAST: f32 = 3.0;

const COLOR_KEYS: [&str; 11] = [
    "background",
    "border",
    "candidate_text",
    "label_text",
    "comment_text",
    "preedit_text",
    "selected_background",
    "selected_candidate_text",
    "selected_label_text",
    "selected_comment_text",
    "hover_background",
];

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
    #[serde(default)]
    author: String,
    #[serde(default)]
    homepage: String,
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

/// What is wrong with a theme file, in words for its author.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ThemeCheck {
    /// Problems that stop the theme from loading.
    pub errors: Vec<String>,
    /// Things that load but are ignored, missing or hard to read.
    pub warnings: Vec<String>,
}

impl ThemeCheck {
    /// Returns whether the theme loads.
    #[must_use]
    pub fn is_usable(&self) -> bool {
        self.errors.is_empty()
    }
}

/// A theme found in the user's theme directory.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserTheme {
    /// Directory name, which is also the value of `appearance.theme`.
    pub id: String,
    /// Display name from the file, or the id when the file does not load.
    pub name: String,
    /// Whether the file loads.
    pub usable: bool,
}

/// Which identity a theme file must declare.
#[derive(Clone, Copy)]
enum Expected<'a> {
    Builtin(&'a str),
    User(&'a str),
    Any,
}

struct Analysis {
    name: String,
    light: ConfigOverrides,
    dark: ConfigOverrides,
    warnings: Vec<String>,
}

pub(super) fn load_theme_overrides(
    installation_root: &Path,
    data_root: &Path,
    selected_id: &str,
    dark: bool,
) -> Option<ConfigOverrides> {
    let builtin = builtin_theme_name(selected_id);
    let path = resolve_theme_path(installation_root, data_root, selected_id, builtin.is_some())?;
    let text = read_theme_file(&path, builtin.is_none()).ok()?;
    let expected = builtin.map_or(Expected::User(selected_id), Expected::Builtin);
    let analysis = analyze(&text, expected).ok()?;
    Some(if dark { analysis.dark } else { analysis.light })
}

/// Checks theme text the way the candidate window loads it. `expected_id` is the directory
/// name the file will be installed under, when known.
#[must_use]
pub fn check_theme_text(text: &str, expected_id: Option<&str>) -> ThemeCheck {
    let expected = match expected_id {
        Some(id) => builtin_theme_name(id).map_or(Expected::User(id), Expected::Builtin),
        None => Expected::Any,
    };
    match analyze(text, expected) {
        Ok(analysis) => ThemeCheck {
            errors: Vec::new(),
            warnings: analysis.warnings,
        },
        Err(errors) => ThemeCheck {
            errors,
            warnings: Vec::new(),
        },
    }
}

/// Returns why the selected theme does not load, or `None` when it does.
#[must_use]
pub fn theme_problem(
    installation_root: &Path,
    data_root: &Path,
    selected_id: &str,
) -> Option<String> {
    let builtin = builtin_theme_name(selected_id);
    let Some(path) =
        resolve_theme_path(installation_root, data_root, selected_id, builtin.is_some())
    else {
        return Some("the theme id is not valid".to_owned());
    };
    let text = match read_theme_file(&path, builtin.is_none()) {
        Ok(text) => text,
        Err(problem) => return Some(problem.to_owned()),
    };
    let expected = builtin.map_or(Expected::User(selected_id), Expected::Builtin);
    analyze(&text, expected)
        .err()
        .and_then(|errors| errors.into_iter().next())
}

/// Lists the themes in `<data_root>/themes`, by id, at most [`MAX_USER_THEMES`].
#[must_use]
pub fn list_user_themes(data_root: &Path) -> Vec<UserTheme> {
    if data_root.as_os_str().is_empty() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(data_root.join("themes")) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|id| valid_user_theme_id(id) && builtin_theme_name(id).is_none())
        .take(MAX_USER_THEMES * 4)
        .collect();
    ids.sort_unstable();
    ids.truncate(MAX_USER_THEMES);
    ids.into_iter()
        .filter_map(|id| {
            let path = resolve_theme_path(Path::new(""), data_root, &id, false)?;
            let text = read_theme_file(&path, true).ok()?;
            let (name, usable) = match analyze(&text, Expected::User(&id)) {
                Ok(analysis) => (analysis.name, true),
                Err(_) => (id.clone(), false),
            };
            Some(UserTheme { id, name, usable })
        })
        .collect()
}

fn analyze(text: &str, expected: Expected<'_>) -> Result<Analysis, Vec<String>> {
    let mut theme: ThemeDocument =
        toml::from_str(text).map_err(|error| vec![error.to_string().trim_end().to_owned()])?;
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    check_metadata(&theme, expected, &mut errors);
    check_exact(&theme.common, &mut errors);
    drop_user_owned_settings(&mut theme.common, &mut warnings);

    let mut branches = Vec::with_capacity(2);
    for (mode, branch) in [("light", &theme.light), ("dark", &theme.dark)] {
        let mut candidate = theme.common.candidate.clone();
        candidate.colors.extend(branch.candidate.colors.clone());
        match resolved_palette(&theme.palette, &branch.palette) {
            Ok(palette) => {
                for (key, color) in &mut candidate.colors {
                    match resolve_theme_color(color, &palette) {
                        Some(resolved) => *color = resolved,
                        None => errors.push(format!(
                            "[{mode}.candidate.colors] {key} = \"{color}\" is not #RRGGBB, \
                             #RRGGBBAA or a ${{name}} defined in a palette"
                        )),
                    }
                }
            }
            Err(problem) => errors.push(format!("[{mode}] palette: {problem}")),
        }
        for key in candidate.colors.keys() {
            if !COLOR_KEYS.contains(&key.as_str()) {
                warnings.push(format!(
                    "[{mode}.candidate.colors] {key} is not a known color and is ignored"
                ));
            }
        }
        for key in COLOR_KEYS.iter().filter(|key| **key != "hover_background") {
            if !candidate.colors.contains_key(*key) {
                warnings.push(format!(
                    "[{mode}.candidate.colors] {key} is missing; the default theme's color is used"
                ));
            }
        }
        let overrides = ConfigOverrides {
            candidate,
            fonts: theme.common.fonts.clone(),
            ..ConfigOverrides::empty()
        };
        let mut themed = ConfigCore::compiled_defaults().defaults;
        apply_overrides(&mut themed, &overrides);
        match validate_snapshot(&themed) {
            Ok(()) => {
                if errors.is_empty() {
                    check_contrast(mode, themed.candidate().colors(), &mut warnings);
                }
            }
            Err(error) => {
                let message = error.to_string();
                if !errors.contains(&message) {
                    errors.push(message);
                }
            }
        }
        branches.push(overrides);
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let dark = branches.pop().unwrap_or_else(ConfigOverrides::empty);
    let light = branches.pop().unwrap_or_else(ConfigOverrides::empty);
    Ok(Analysis {
        name: theme.theme.name,
        light,
        dark,
        warnings,
    })
}

fn check_metadata(theme: &ThemeDocument, expected: Expected<'_>, errors: &mut Vec<String>) {
    let metadata = &theme.theme;
    if theme.format_version != CONFIG_FORMAT_VERSION {
        errors.push(format!("format_version must be {CONFIG_FORMAT_VERSION}"));
    }
    for (field, value, required) in [
        ("name", &metadata.name, true),
        ("version", &metadata.version, true),
        ("license", &metadata.license, true),
        ("author", &metadata.author, false),
        ("homepage", &metadata.homepage, false),
    ] {
        if required && value.trim().is_empty() {
            errors.push(format!("[theme] {field} must not be empty"));
        }
        if value.len() > MAX_METADATA_TEXT || value.chars().any(char::is_control) {
            errors.push(format!(
                "[theme] {field} must be at most {MAX_METADATA_TEXT} bytes of plain text"
            ));
        }
    }
    if metadata.description.len() > MAX_DESCRIPTION {
        errors.push(format!(
            "[theme] description must be at most {MAX_DESCRIPTION} bytes"
        ));
    }
    if !metadata.homepage.is_empty() && !metadata.homepage.starts_with("https://") {
        errors.push("[theme] homepage must be an https:// link".to_owned());
    }
    match expected {
        Expected::Builtin(name) => {
            if metadata.id != format!("builtin.{name}") {
                errors.push(format!("[theme] id must be \"builtin.{name}\""));
            }
        }
        Expected::User(id) => {
            if !valid_user_theme_id(id) || metadata.id != id {
                errors.push(format!(
                    "[theme] id is \"{}\" but the theme directory is \"{id}\"; they must match",
                    metadata.id
                ));
            }
        }
        Expected::Any => {
            if !valid_user_theme_id(&metadata.id) {
                errors.push(
                    "[theme] id may only use a-z, 0-9, '.', '_' and '-', at most 64 characters"
                        .to_owned(),
                );
            }
        }
    }
}

fn check_exact(common: &ThemeCommon, errors: &mut Vec<String>) {
    let candidate = &common.candidate;
    for (table, unknown) in [
        ("common.candidate", &candidate.passthrough),
        ("common.candidate.geometry", &candidate.geometry.passthrough),
        ("common.candidate.label", &candidate.label.passthrough),
        ("common.fonts", &common.fonts.passthrough),
        ("common.fonts.ui", &common.fonts.ui.passthrough),
        (
            "common.fonts.candidate",
            &common.fonts.candidate.passthrough,
        ),
        (
            "common.fonts.annotation",
            &common.fonts.annotation.passthrough,
        ),
        (
            "common.fonts.monospace",
            &common.fonts.monospace.passthrough,
        ),
    ] {
        for key in unknown.keys() {
            errors.push(format!("[{table}] {key} is not a theme setting"));
        }
    }
}

/// Layout, page size and font size are the user's choice; a theme that sets them still loads.
fn drop_user_owned_settings(common: &mut ThemeCommon, warnings: &mut Vec<String>) {
    let candidate = &mut common.candidate;
    let mut ignored = Vec::new();
    macro_rules! drop_field {
        ($owner:expr, $field:ident, $name:literal) => {
            if $owner.$field.take().is_some() {
                ignored.push($name);
            }
        };
    }
    drop_field!(candidate, layout_type, "common.candidate.layout_type");
    drop_field!(
        candidate,
        scroll_direction,
        "common.candidate.scroll_direction"
    );
    drop_field!(
        candidate,
        vertical_text_column_direction,
        "common.candidate.vertical_text_column_direction"
    );
    drop_field!(candidate, orientation, "common.candidate.orientation");
    drop_field!(candidate, page_size, "common.candidate.page_size");
    drop_field!(candidate, scroll_mode, "common.candidate.scroll_mode");
    drop_field!(candidate, max_width_dip, "common.candidate.max_width_dip");
    drop_field!(
        candidate,
        scroll_cell_width_dip,
        "common.candidate.scroll_cell_width_dip"
    );
    drop_field!(candidate, preedit_mode, "common.candidate.preedit_mode");
    drop_field!(
        common.fonts.candidate,
        size_dip,
        "common.fonts.candidate.size_dip"
    );
    for name in ignored {
        warnings.push(format!(
            "{name} is ignored: layout and text size are the user's settings, not the theme's"
        ));
    }
}

fn check_contrast(mode: &str, colors: &BTreeMap<String, String>, warnings: &mut Vec<String>) {
    for (text, surface, minimum) in [
        ("candidate_text", "background", MIN_TEXT_CONTRAST),
        ("preedit_text", "background", MIN_SECONDARY_CONTRAST),
        ("label_text", "background", MIN_SECONDARY_CONTRAST),
        ("comment_text", "background", MIN_SECONDARY_CONTRAST),
        // The selection is a filled control, held to the floor for large text and UI parts.
        (
            "selected_candidate_text",
            "selected_background",
            MIN_SECONDARY_CONTRAST,
        ),
        (
            "selected_label_text",
            "selected_background",
            MIN_SECONDARY_CONTRAST,
        ),
        (
            "selected_comment_text",
            "selected_background",
            MIN_SECONDARY_CONTRAST,
        ),
    ] {
        let (Some(foreground), Some(background)) = (
            colors.get(text).and_then(|value| parse_rgb(value)),
            colors.get(surface).and_then(|value| parse_rgb(value)),
        ) else {
            continue;
        };
        let ratio = contrast_ratio(foreground, background);
        if ratio < minimum {
            warnings.push(format!(
                "[{mode}.candidate.colors] {text} on {surface} has contrast {ratio:.1}:1; \
                 at least {minimum:.1}:1 is needed to read it comfortably"
            ));
        }
    }
}

fn parse_rgb(value: &str) -> Option<[u8; 3]> {
    if !valid_theme_color(value) {
        return None;
    }
    let channel = |index: usize| u8::from_str_radix(value.get(index..index + 2)?, 16).ok();
    Some([channel(1)?, channel(3)?, channel(5)?])
}

fn relative_luminance(color: [u8; 3]) -> f32 {
    let linear = |channel: u8| {
        let value = f32::from(channel) / 255.0;
        if value <= 0.039_28 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color[0]) + 0.7152 * linear(color[1]) + 0.0722 * linear(color[2])
}

fn contrast_ratio(left: [u8; 3], right: [u8; 3]) -> f32 {
    let (left, right) = (relative_luminance(left), relative_luminance(right));
    (left.max(right) + 0.05) / (left.min(right) + 0.05)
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

fn read_theme_file(path: &Path, user_theme: bool) -> Result<String, &'static str> {
    let metadata = fs::symlink_metadata(path).map_err(|_| "theme.toml was not found")?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err("theme.toml must be a regular file, not a link");
    }
    if metadata.len() > MAX_THEME_BYTES {
        return Err("theme.toml is larger than 512 KiB");
    }
    if user_theme {
        let directory_is_plain = path
            .parent()
            .and_then(|directory| fs::symlink_metadata(directory).ok())
            .is_some_and(|directory| directory.is_dir() && !directory.file_type().is_symlink());
        if !directory_is_plain {
            return Err("the theme directory must be a regular directory, not a link");
        }
    }
    fs::read_to_string(path).map_err(|_| "theme.toml is not readable UTF-8 text")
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
) -> Result<BTreeMap<String, String>, String> {
    let mut values = common.clone();
    values.extend(branch.clone());
    if let Some((key, _)) = values
        .iter()
        .find(|(key, value)| !valid_palette_key(key) || value.len() > MAX_PALETTE_VALUE)
    {
        return Err(format!(
            "\"{key}\" is not a valid palette entry (names use a-z, 0-9, '.', '_' and '-')"
        ));
    }
    let mut resolved = BTreeMap::new();
    for key in values.keys() {
        resolve_palette_entry(key, &values, &mut resolved, &mut BTreeSet::new()).ok_or_else(
            || {
                format!(
                    "\"{key}\" must be #RRGGBB, #RRGGBBAA or a ${{name}} that does not refer \
                     back to itself"
                )
            },
        )?;
    }
    Ok(resolved)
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

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE: &str = include_str!("../../../docs/theme-template.toml");

    fn shipped(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../resources/themes")
            .join(name)
            .join("theme.toml");
        fs::read_to_string(path).expect("shipped theme is readable")
    }

    #[test]
    fn shipped_themes_load_without_errors_or_warnings() {
        for name in BUILTIN_THEME_NAMES {
            let check = check_theme_text(&shipped(name), Some(&format!("builtin:{name}")));
            assert_eq!(check.errors, Vec::<String>::new(), "{name}");
            // The stock green keeps white text by the owner's choice; see docs/requirements.md.
            let warnings: Vec<_> = check
                .warnings
                .iter()
                .filter(|warning| !(*name == "default" && warning.contains("selected_background")))
                .collect();
            assert!(warnings.is_empty(), "{name}: {warnings:?}");
        }
    }

    #[test]
    fn the_documented_template_is_a_clean_theme() {
        let check = check_theme_text(TEMPLATE, Some("my-theme"));
        assert_eq!(check, ThemeCheck::default());
    }

    #[test]
    fn a_theme_cannot_change_layout_or_text_size() {
        let text = TEMPLATE.replace(
            "[common.candidate]\n",
            "[common.candidate]\nlayout_type = \"stacked\"\npage_size = 3\nmax_width_dip = 300.0\n",
        ) + "\n[common.fonts.ui]\nfamilies = [\"system\"]\n";
        let text = text.replace("weight = 400", "weight = 400\nsize_dip = 40.0");
        let Ok(analysis) = analyze(&text, Expected::User("my-theme")) else {
            panic!("a theme with user-owned settings still loads");
        };
        assert_eq!(analysis.warnings.len(), 4, "{:?}", analysis.warnings);
        let defaults = ConfigCore::compiled_defaults().defaults;
        let mut themed = defaults.clone();
        apply_overrides(&mut themed, &analysis.light);
        assert_eq!(
            themed.candidate().page_size(),
            defaults.candidate().page_size()
        );
        assert_eq!(
            themed.candidate().max_width_dip(),
            defaults.candidate().max_width_dip()
        );
    }

    #[test]
    fn every_failure_names_the_field() {
        for (from, to, expected) in [
            ("id = \"my-theme\"", "id = \"other\"", "theme directory"),
            (
                "license = \"MIT\"",
                "license = \"\"",
                "license must not be empty",
            ),
            ("accent = \"#16A34A\"", "accent = \"green\"", "\"accent\""),
            (
                "background = \"${surface}\"",
                "background = \"${missing}\"",
                "background",
            ),
            ("shadow = true", "shadow = true\nglow = 1", "glow"),
            ("format_version = 1", "format_version = 2", "format_version"),
            ("version = \"1.0.0\"", "version = 1", "line"),
        ] {
            let check = check_theme_text(&TEMPLATE.replace(from, to), Some("my-theme"));
            assert!(
                check.errors.iter().any(|error| error.contains(expected)),
                "{to}: {:?}",
                check.errors
            );
        }
    }

    #[test]
    fn low_contrast_and_missing_colors_are_warnings() {
        let text = TEMPLATE
            .replace("text = \"#18181B\"", "text = \"#F4F4F5\"")
            .replace("border = \"${outline}\"                    # 边框", "");
        let check = check_theme_text(&text, Some("my-theme"));
        assert!(check.is_usable());
        assert!(check
            .warnings
            .iter()
            .any(|warning| warning.contains("candidate_text on background")));
        assert!(check
            .warnings
            .iter()
            .any(|warning| warning.contains("border is missing")));
    }

    #[test]
    fn user_themes_are_listed_by_id_with_their_names() {
        let root = std::env::temp_dir().join(format!("fcitx5-theme-list-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (id, text) in [
            ("my-theme", TEMPLATE.to_owned()),
            ("broken", "format_version = 1".to_owned()),
            ("Not Valid", TEMPLATE.to_owned()),
        ] {
            let directory = root.join("themes").join(id);
            fs::create_dir_all(&directory).expect("create theme directory");
            fs::write(directory.join("theme.toml"), text).expect("write theme");
        }
        let themes = list_user_themes(&root);
        let _ = fs::remove_dir_all(&root);
        assert_eq!(
            themes,
            [
                UserTheme {
                    id: "broken".to_owned(),
                    name: "broken".to_owned(),
                    usable: false
                },
                UserTheme {
                    id: "my-theme".to_owned(),
                    name: "我的皮肤".to_owned(),
                    usable: true
                },
            ]
        );
        assert!(theme_problem(Path::new(""), &root, "my-theme").is_some());
    }
}
