#![forbid(unsafe_code)]

//! Converts color schemes from other input methods into `theme.toml` text.
//!
//! Only colors are taken. Images, fonts, layout and anything executable are ignored, so a
//! converted theme is exactly as safe as a hand-written one.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::check_theme_text;

/// Largest source file accepted for conversion.
pub const MAX_THEME_IMPORT_BYTES: usize = 1024 * 1024;
/// Most schemes converted from one file.
pub const MAX_IMPORTED_THEMES: usize = 256;
const MAX_LINE_BYTES: usize = 1024;

/// A theme produced by a conversion.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportedTheme {
    /// Theme id, also the directory name to install it under.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Complete `theme.toml` text.
    pub toml: String,
    /// Readability findings from the theme check.
    pub warnings: Vec<String>,
}

/// Converts the color schemes of a Rime/Weasel file (`preset_color_schemes`), one Fcitx5
/// classic UI `theme.conf`, or one Fcitx5 macOS theme (`[LightMode]` / `[DarkMode]`).
///
/// `source_name` names a theme whose file carries no name of its own, usually the file name
/// without its extension.
///
/// # Errors
///
/// Returns why nothing could be converted.
pub fn convert_color_schemes(text: &str, source_name: &str) -> Result<Vec<ImportedTheme>, String> {
    if text.len() > MAX_THEME_IMPORT_BYTES {
        return Err("the file is larger than 1 MiB".to_owned());
    }
    let themes = if text
        .lines()
        .any(|line| line.trim().starts_with("[InputPanel"))
    {
        vec![classic_ui_theme(text)?]
    } else if text.lines().any(|line| line.trim() == "[LightMode]") {
        vec![macos_theme(text, source_name)?]
    } else {
        rime_themes(text)
    };
    if themes.is_empty() {
        return Err(
            "no color scheme was found; expected Rime preset_color_schemes, a Fcitx5 theme.conf \
             or a Fcitx5 macOS theme"
                .to_owned(),
        );
    }
    themes
        .into_iter()
        .map(|scheme| {
            let toml = scheme.to_toml();
            let check = check_theme_text(&toml, Some(&scheme.id));
            match check.errors.into_iter().next() {
                Some(error) => Err(format!("{}: {error}", scheme.id)),
                None => Ok(ImportedTheme {
                    id: scheme.id,
                    name: scheme.name,
                    toml,
                    warnings: check.warnings,
                }),
            }
        })
        .collect()
}

struct Scheme {
    id: String,
    name: String,
    author: String,
    source: &'static str,
    /// Our color name to `#RRGGBBAA`.
    colors: BTreeMap<&'static str, String>,
    /// Colors for dark mode when the source has its own; otherwise `colors` serve both modes.
    dark_colors: Option<BTreeMap<&'static str, String>>,
    /// Window corner radius, when the source sets one.
    corner_radius: Option<u8>,
}

impl Scheme {
    fn to_toml(&self) -> String {
        let mut text = String::with_capacity(1024);
        let _ = writeln!(
            text,
            "# Converted from a {} color scheme. Colors only.",
            self.source
        );
        text.push_str("format_version = 1\n\n[theme]\n");
        let _ = writeln!(text, "id = {}", toml_string(&self.id));
        let _ = writeln!(text, "name = {}", toml_string(&self.name));
        text.push_str("version = \"1.0.0\"\n");
        text.push_str("license = \"See the original color scheme\"\n");
        let _ = writeln!(
            text,
            "description = {}",
            toml_string(&format!("Converted from a {} color scheme", self.source))
        );
        if !self.author.is_empty() {
            let _ = writeln!(text, "author = {}", toml_string(&self.author));
        }
        if let Some(radius) = self.corner_radius {
            let _ = writeln!(
                text,
                "\n[common.candidate.geometry]\ncorner_radius_dip = {radius}.0"
            );
        }
        // A source with one set of colors uses it in both modes.
        for (mode, colors) in [
            ("light", &self.colors),
            ("dark", self.dark_colors.as_ref().unwrap_or(&self.colors)),
        ] {
            let _ = writeln!(text, "\n[{mode}.candidate.colors]");
            for (key, value) in colors {
                let _ = writeln!(text, "{key} = \"{value}\"");
            }
        }
        text
    }
}

fn toml_string(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for character in value
        .chars()
        .filter(|character| !character.is_control())
        .take(200)
    {
        if matches!(character, '"' | '\\') {
            quoted.push('\\');
        }
        quoted.push(character);
    }
    quoted.push('"');
    quoted
}

/// Keeps a name free of anything the theme installer refuses (links, paths, addresses).
fn plain_text(value: &str) -> String {
    let value = value.trim().trim_matches(['"', '\'']).trim();
    if value.contains("://") || value.contains('\\') || value.contains("..") {
        return String::new();
    }
    // Drop a trailing "<mail@example.org>".
    value
        .split('<')
        .next()
        .unwrap_or_default()
        .trim()
        .chars()
        .filter(|character| !character.is_control())
        .take(120)
        .collect()
}

fn theme_id(prefix: &str, raw: &str) -> String {
    let mut id = String::from(prefix);
    for character in raw.chars() {
        let character = character.to_ascii_lowercase();
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            id.push(character);
        } else if !id.ends_with('-') {
            id.push('-');
        }
        if id.len() >= 64 {
            break;
        }
    }
    let id = id.trim_end_matches('-');
    if id.len() < prefix.len() {
        format!("{prefix}scheme")
    } else {
        id.to_owned()
    }
}

fn first<'a>(values: &'a BTreeMap<String, String>, keys: &[&str]) -> Option<&'a String> {
    keys.iter().find_map(|key| values.get(*key))
}

fn rime_themes(text: &str) -> Vec<Scheme> {
    // Blocks are found by indentation: "name:" followed by deeper "key: value" lines. This
    // reads both a full weasel.yaml and a patch file without a YAML parser.
    let mut blocks: Vec<(String, BTreeMap<String, String>)> = Vec::new();
    let mut current: Option<(usize, String, BTreeMap<String, String>)> = None;
    for line in text.lines().filter(|line| line.len() <= MAX_LINE_BYTES) {
        let content = line.split(" #").next().unwrap_or_default().trim_end();
        let trimmed = content.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = content.len() - trimmed.len();
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let (key, value) = (key.trim().trim_matches(['"', '\'']), value.trim());
        if value.is_empty() {
            if let Some((_, name, values)) = current.take() {
                blocks.push((name, values));
            }
            let name = key.rsplit('/').next().unwrap_or(key).to_owned();
            current = Some((indent, name, BTreeMap::new()));
        } else if let Some((block_indent, _, values)) = current.as_mut() {
            if indent > *block_indent {
                if values.len() < 64 {
                    values.insert(key.to_owned(), value.to_owned());
                }
            } else if let Some((_, name, values)) = current.take() {
                blocks.push((name, values));
            }
        }
    }
    if let Some((_, name, values)) = current {
        blocks.push((name, values));
    }
    blocks
        .into_iter()
        .filter_map(|(key, values)| rime_scheme(&key, &values))
        .take(MAX_IMPORTED_THEMES)
        .collect()
}

fn rime_scheme(key: &str, values: &BTreeMap<String, String>) -> Option<Scheme> {
    let format = values.get("color_format").map_or("abgr", String::as_str);
    let color = |keys: &[&str]| first(values, keys).and_then(|value| rime_color(value, format));
    let background = color(&["back_color"])?;
    let text = color(&["candidate_text_color", "text_color"])?;
    let selected_background = color(&["hilited_candidate_back_color", "hilited_back_color"])?;
    let selected_text = color(&["hilited_candidate_text_color", "hilited_text_color"])
        .unwrap_or_else(|| text.clone());
    let comment = color(&["comment_text_color"]).unwrap_or_else(|| text.clone());
    let mut colors = BTreeMap::new();
    colors.insert(
        "border",
        color(&["border_color"]).unwrap_or_else(|| background.clone()),
    );
    colors.insert(
        "preedit_text",
        color(&["text_color"]).unwrap_or_else(|| text.clone()),
    );
    colors.insert(
        "label_text",
        color(&["label_color"]).unwrap_or_else(|| comment.clone()),
    );
    colors.insert(
        "selected_label_text",
        color(&["hilited_label_color"]).unwrap_or_else(|| selected_text.clone()),
    );
    colors.insert(
        "selected_comment_text",
        color(&["hilited_comment_text_color"]).unwrap_or_else(|| selected_text.clone()),
    );
    colors.insert("comment_text", comment);
    colors.insert("background", background);
    colors.insert("candidate_text", text);
    colors.insert("selected_background", selected_background);
    colors.insert("selected_candidate_text", selected_text);
    let name = values
        .get("name")
        .map(|name| plain_text(name))
        .unwrap_or_default();
    Some(Scheme {
        id: theme_id("rime-", key),
        name: if name.is_empty() {
            key.to_owned()
        } else {
            name
        },
        author: values
            .get("author")
            .map(|author| plain_text(author))
            .unwrap_or_default(),
        source: "Rime",
        colors,
        dark_colors: None,
        corner_radius: None,
    })
}

/// Rime writes colors as `0xBBGGRR` or `0xAABBGGRR` unless `color_format` says otherwise.
fn rime_color(value: &str, format: &str) -> Option<String> {
    let digits = value
        .trim()
        .strip_prefix("0x")
        .or_else(|| value.trim().strip_prefix("0X"))?;
    if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let number = u32::from_str_radix(digits, 16).ok()?;
    let byte = |shift: u32| (number >> shift) & 0xff;
    let opaque = digits.len() == 6;
    let (red, green, blue, alpha) = match format {
        "argb" => (
            byte(16),
            byte(8),
            byte(0),
            if opaque { 0xff } else { byte(24) },
        ),
        "rgba" if opaque => (byte(16), byte(8), byte(0), 0xff),
        "rgba" => (byte(24), byte(16), byte(8), byte(0)),
        _ => (
            byte(0),
            byte(8),
            byte(16),
            if opaque { 0xff } else { byte(24) },
        ),
    };
    Some(format!("#{red:02X}{green:02X}{blue:02X}{alpha:02X}"))
}

/// Reads `[Section]` / `Key=Value` text into `Section/Key` entries.
fn ini_values(text: &str) -> BTreeMap<String, String> {
    let mut values: BTreeMap<String, String> = BTreeMap::new();
    let mut section = String::new();
    for line in text.lines().filter(|line| line.len() <= MAX_LINE_BYTES) {
        let line = line.trim();
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            section = name.to_owned();
        } else if let Some((key, value)) = line.split_once('=') {
            if !line.starts_with('#') && values.len() < 512 {
                values.insert(format!("{section}/{}", key.trim()), value.trim().to_owned());
            }
        }
    }
    values
}

fn macos_colors(
    values: &BTreeMap<String, String>,
    section: &str,
) -> Result<BTreeMap<&'static str, String>, String> {
    let color = |key: &str| {
        values
            .get(&format!("{section}/{key}"))
            .and_then(|value| css_color(value))
    };
    let missing = |key: &str| format!("the theme has no [{section}] {key}");
    let background = color("PanelColor").ok_or_else(|| missing("PanelColor"))?;
    let text = color("TextColor").ok_or_else(|| missing("TextColor"))?;
    let selected_background = color("HighlightColor").ok_or_else(|| missing("HighlightColor"))?;
    let selected_text = color("HighlightTextColor").unwrap_or_else(|| text.clone());
    let mut colors = BTreeMap::new();
    // A fully transparent border is how these themes say "no border".
    colors.insert(
        "border",
        color("BorderColor")
            .filter(|border| !border.ends_with("00"))
            .unwrap_or_else(|| background.clone()),
    );
    colors.insert(
        "label_text",
        color("LabelColor").unwrap_or_else(|| text.clone()),
    );
    colors.insert(
        "comment_text",
        color("CommentColor").unwrap_or_else(|| text.clone()),
    );
    colors.insert(
        "preedit_text",
        color("PreeditColorPreCaret").unwrap_or_else(|| text.clone()),
    );
    colors.insert(
        "selected_label_text",
        color("HighlightLabelColor").unwrap_or_else(|| selected_text.clone()),
    );
    colors.insert(
        "selected_comment_text",
        color("HighlightCommentColor").unwrap_or_else(|| selected_text.clone()),
    );
    // The mark is drawn only when the theme turns it on.
    let marked = values
        .get("Highlight/MarkStyle")
        .is_some_and(|style| !style.eq_ignore_ascii_case("none"));
    if let Some(mark) = color("HighlightMarkColor").filter(|_| marked) {
        colors.insert("selected_mark", mark);
    }
    colors.insert("background", background);
    colors.insert("candidate_text", text);
    colors.insert("selected_background", selected_background);
    colors.insert("selected_candidate_text", selected_text);
    Ok(colors)
}

fn macos_theme(text: &str, source_name: &str) -> Result<Scheme, String> {
    let values = ini_values(text);
    let colors = macos_colors(&values, "LightMode")?;
    let same = values
        .get("DarkMode/SameWithLightMode")
        .is_some_and(|value| value.eq_ignore_ascii_case("true"));
    let dark_colors = if same {
        None
    } else {
        // A dark section that only keeps the defaults has no colors of its own.
        macos_colors(&values, "DarkMode").ok()
    };
    let corner_radius = values
        .get("Size/BorderRadius")
        .and_then(|value| value.parse::<u8>().ok())
        .map(|radius| radius.min(24));
    let name = plain_text(source_name);
    Ok(Scheme {
        id: theme_id("macos-", if name.is_empty() { "theme" } else { &name }),
        name: if name.is_empty() {
            "Fcitx5 macOS theme".to_owned()
        } else {
            name
        },
        author: String::new(),
        source: "Fcitx5 macOS",
        colors,
        dark_colors,
        corner_radius,
    })
}

fn classic_ui_theme(text: &str) -> Result<Scheme, String> {
    let values = ini_values(text);
    let color = |keys: &[&str]| first(&values, keys).and_then(|value| css_color(value));
    let Some(background) = color(&["InputPanel/Background/Color"]) else {
        return Err(
            "this theme draws its background from an image; only color-based themes can be \
             converted"
                .to_owned(),
        );
    };
    let text_color =
        color(&["InputPanel/NormalColor"]).ok_or("the theme has no [InputPanel] NormalColor")?;
    let selected_background = color(&[
        "InputPanel/Highlight/Color",
        "InputPanel/HighlightBackgroundColor",
    ])
    .ok_or("the theme has no highlight color")?;
    let selected_text =
        color(&["InputPanel/HighlightCandidateColor"]).unwrap_or_else(|| text_color.clone());
    let mut colors = BTreeMap::new();
    colors.insert(
        "border",
        color(&["InputPanel/Background/BorderColor"]).unwrap_or_else(|| background.clone()),
    );
    for key in [
        "candidate_text",
        "label_text",
        "comment_text",
        "preedit_text",
    ] {
        colors.insert(key, text_color.clone());
    }
    for key in [
        "selected_candidate_text",
        "selected_label_text",
        "selected_comment_text",
    ] {
        colors.insert(key, selected_text.clone());
    }
    colors.insert("background", background);
    colors.insert("selected_background", selected_background);
    let name = values
        .get("Metadata/Name")
        .map(|name| plain_text(name))
        .unwrap_or_default();
    Ok(Scheme {
        id: theme_id("fcitx-", if name.is_empty() { "classic" } else { &name }),
        name: if name.is_empty() {
            "Fcitx5 theme".to_owned()
        } else {
            name
        },
        author: values
            .get("Metadata/Author")
            .map(|author| plain_text(author))
            .unwrap_or_default(),
        source: "Fcitx5 classic UI",
        colors,
        dark_colors: None,
        corner_radius: None,
    })
}

fn css_color(value: &str) -> Option<String> {
    let digits = value.trim().strip_prefix('#')?;
    if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut color = format!("#{}", digits.to_ascii_uppercase());
    if digits.len() == 6 {
        color.push_str("FF");
    }
    Some(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEASEL: &str = r#"
style:
  color_scheme: aqua
preset_color_schemes:
  aqua:
    name: 碧水／Aqua
    author: 佛振 <someone@example.org>
    text_color: 0x606060
    back_color: 0xeeeceeee
    candidate_text_color: 0x000000
    hilited_text_color: 0x000000
    hilited_back_color: 0xfae3ad
    hilited_candidate_text_color: 0xffffff
    hilited_candidate_back_color: 0xeb6b16
    comment_text_color: 0x5a5a5a
    hilited_comment_text_color: 0xfcac9d
  modern_argb:
    name: "Modern"
    color_format: argb
    back_color: 0xff202020
    text_color: 0xfff0f0f0
    hilited_candidate_back_color: 0xff3366cc
"#;

    #[test]
    fn rime_schemes_become_loadable_themes() {
        let themes = convert_color_schemes(WEASEL, "").expect("two schemes convert");
        assert_eq!(themes.len(), 2);
        let aqua = &themes[0];
        assert_eq!(
            (aqua.id.as_str(), aqua.name.as_str()),
            ("rime-aqua", "碧水／Aqua")
        );
        // 0xBBGGRR: back_color 0xeeeceeee is alpha ee, blue ec, green ee, red ee.
        assert!(aqua.toml.contains("background = \"#EEEEECEE\""));
        assert!(aqua.toml.contains("selected_background = \"#166BEBFF\""));
        assert!(aqua.toml.contains("author = \"佛振\""));
        assert!(!aqua.toml.contains('@'));
        let modern = &themes[1];
        assert_eq!(modern.id, "rime-modern-argb");
        assert!(modern.toml.contains("background = \"#202020FF\""));
        assert!(modern.toml.contains("selected_background = \"#3366CCFF\""));
        for theme in &themes {
            assert!(check_theme_text(&theme.toml, Some(&theme.id)).is_usable());
        }
    }

    #[test]
    fn rime_patch_files_are_read_too() {
        let patch = "patch:\n  \"preset_color_schemes/my_dark\":\n    back_color: 0x000000\n    \
                     text_color: 0xffffff\n    hilited_candidate_back_color: 0x808080\n";
        let themes = convert_color_schemes(patch, "").expect("patch scheme converts");
        assert_eq!(themes[0].id, "rime-my-dark");
    }

    #[test]
    fn a_classic_ui_theme_converts_its_colors() {
        let conf = "[Metadata]\nName=Plasma Dark\nAuthor=Someone\n\n[InputPanel]\n\
                    NormalColor=#ffffff\nHighlightCandidateColor=#000000\n\n\
                    [InputPanel/Background]\nColor=#202020\nBorderColor=#404040\n\n\
                    [InputPanel/Highlight]\nColor=#3daee9\n";
        let themes = convert_color_schemes(conf, "").expect("theme converts");
        assert_eq!(themes[0].id, "fcitx-plasma-dark");
        assert!(themes[0].toml.contains("background = \"#202020FF\""));
        assert!(themes[0]
            .toml
            .contains("selected_background = \"#3DAEE9FF\""));
    }

    #[test]
    fn a_macos_theme_converts_both_modes() {
        let conf = "[LightMode]\nOverrideDefault=True\nHighlightColor=#ebe8e3\n\
                    HighlightTextColor=#000000\nHighlightLabelColor=#c0392b\n\
                    HighlightMarkColor=#c0392b\n\
                    PanelColor=#fbf9f4\nTextColor=#2b2b2b\nLabelColor=#999999\n\
                    BorderColor=#e8e6e1\n\n[DarkMode]\nSameWithLightMode=False\n\
                    HighlightColor=#333333\nHighlightTextColor=#d4af37\n\
                    PanelColor=#1a1a1a\nTextColor=#cccccc\nBorderColor=#00000000\n\n\
                    [Background]\nImageUrl=https://example.org/a.png\n\n\
                    [Highlight]\nMarkStyle=Bar\n\n\
                    [Size]\nBorderRadius=10\n";
        let themes = convert_color_schemes(conf, "Ink").expect("theme converts");
        let theme = &themes[0];
        assert_eq!(
            (theme.id.as_str(), theme.name.as_str()),
            ("macos-ink", "Ink")
        );
        let (light, dark) = theme
            .toml
            .split_once("[dark.candidate.colors]")
            .expect("both modes are written");
        assert!(light.contains("corner_radius_dip = 10.0"));
        assert!(light.contains("background = \"#FBF9F4FF\""));
        assert!(light.contains("selected_label_text = \"#C0392BFF\""));
        assert!(light.contains("selected_mark = \"#C0392BFF\""));
        // The dark section names no mark color.
        assert!(!dark.contains("selected_mark"));
        assert!(dark.contains("background = \"#1A1A1AFF\""));
        // The transparent border becomes the panel color.
        assert!(dark.contains("border = \"#1A1A1AFF\""));
        assert!(!theme.toml.contains("example.org"));
        assert!(check_theme_text(&theme.toml, Some(&theme.id)).is_usable());

        let single = "[LightMode]\nHighlightColor=#89b4fa\nPanelColor=#313244\n\
                      TextColor=#cdd6f4\n\n[DarkMode]\nSameWithLightMode=True\n";
        let themes = convert_color_schemes(single, "").expect("theme converts");
        assert_eq!(themes[0].id, "macos-theme");
        let (light, dark) = themes[0]
            .toml
            .split_once("[dark.candidate.colors]")
            .expect("both modes are written");
        assert!(light.contains("background = \"#313244FF\""));
        assert!(dark.contains("background = \"#313244FF\""));
    }

    #[test]
    fn unusable_sources_say_why() {
        for (source, expected) in [
            ("hello: world\n", "no color scheme"),
            (
                "[InputPanel]\nNormalColor=#000000\n[InputPanel/Background]\nImage=panel.png\n",
                "image",
            ),
        ] {
            let error = convert_color_schemes(source, "").expect_err("must not convert");
            assert!(error.contains(expected), "{error}");
        }
        assert!(convert_color_schemes(&"x".repeat(MAX_THEME_IMPORT_BYTES + 1), "").is_err());
    }
}
