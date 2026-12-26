#![forbid(unsafe_code)]

//! Rime's schemes on disk, for the Rime page: which schemes are installed,
//! which ones the scheme switcher offers (`schema_list`), importing scheme
//! files, and installing scheme repositories the way Rime's own installer
//! (plum, "东风破") does.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// Settings' own patch of Rime's `default.yaml`.
pub(crate) const DEFAULT_CUSTOM: &str = "default.custom.yaml";
const SCHEMA_SUFFIX: &str = ".schema.yaml";
/// Files Rime keeps for the user; importing never replaces them.
const USER_STATE_FILES: [&str; 3] = [DEFAULT_CUSTOM, "user.yaml", "installation.yaml"];
/// Kinds of file a scheme repository ships that Rime reads, and the icons a
/// scheme names for the taskbar.
const SCHEME_FILE_EXTENSIONS: [&str; 8] =
    ["yaml", "txt", "gram", "lua", "json", "ocd", "ocd2", "ico"];
/// Repository folders that hold documentation, recipes or CI files.
const SKIPPED_FOLDERS: [&str; 4] = ["others", "docs", "doc", "screenshots"];
/// Per file and in all, what an imported archive may unpack.
pub(crate) const MAXIMUM_FILE_BYTES: u64 = 96 * 1024 * 1024;
pub(crate) const MAXIMUM_ARCHIVE_TOTAL_BYTES: u64 = 512 * 1024 * 1024;

/// One installed scheme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Scheme {
    pub id: String,
    pub name: String,
    /// In the user folder (imported or downloaded) rather than shipped.
    pub user: bool,
}

/// A well-known scheme repository, as plum names it (`owner/repo`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Recipe {
    pub repository: &'static str,
    /// Locale key of the display name.
    pub name_key: &'static str,
    /// Locale key of the one-line description.
    pub summary_key: &'static str,
    /// The repository folder whose contents go into the Rime folder, when
    /// it is not the one `archive_root` would find.
    pub folder: Option<&'static str>,
    /// Install the latest release's ZIP whose name starts with this, rather
    /// than the repository itself (for schemes whose dictionaries are only
    /// published in releases).
    pub release_asset: Option<&'static str>,
}

/// A single data file published apart from the schemes (a release asset),
/// installed into the user folder under `file_name`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RecipeFile {
    pub url: &'static str,
    pub file_name: &'static str,
    pub name_key: &'static str,
    pub summary_key: &'static str,
    /// Published gzip-compressed.
    pub gzip: bool,
}

/// A grammar model distilled from Qwen3-14B (11 MB).
pub(crate) const QWEN_GRAMMAR: RecipeFile = RecipeFile {
    url: "https://github.com/mizorewww/rime-qwen-freq/releases/latest/download/qwen14b-zh-hans.gram.gz",
    file_name: "qwen14b-zh-hans.gram",
    name_key: "rime.recipe.qwen_grammar",
    summary_key: "rime.recipe.qwen_grammar_hint",
    gzip: true,
};

/// 万象's grammar model (about 400 MB).
pub(crate) const WANXIANG_GRAMMAR: RecipeFile = RecipeFile {
    url: "https://github.com/amzxyz/RIME-LMDG/releases/download/LTS/wanxiang-lts-zh-hans.gram",
    file_name: "wanxiang-lts-zh-hans.gram",
    name_key: "rime.recipe.wanxiang_grammar",
    summary_key: "rime.recipe.wanxiang_grammar_hint",
    gzip: false,
};

/// The grammar models offered for download. Settings enables one of them
/// for 白霜, 雾凇 and 万象 at the user's choice (`set_grammar`).
pub(crate) const GRAMMAR_MODELS: [RecipeFile; 2] = [QWEN_GRAMMAR, WANXIANG_GRAMMAR];

/// The `grammar/language` of a model file.
fn grammar_language(file: &RecipeFile) -> &'static str {
    file.file_name
        .strip_suffix(".gram")
        .unwrap_or(file.file_name)
}

/// 雾凇's schemes, which use a grammar model only through a patch.
const ICE_SCHEMAS: [&str; 8] = [
    "rime_ice",
    "double_pinyin",
    "double_pinyin_abc",
    "double_pinyin_flypy",
    "double_pinyin_jiajia",
    "double_pinyin_mspy",
    "double_pinyin_sogou",
    "double_pinyin_ziguang",
];

/// The settings 雾凇's own grammar recipe (others/recipes/grammar) writes.
const ICE_GRAMMAR_SETTINGS: [&str; 8] = [
    "grammar/collocation_max_length: 6",
    "grammar/collocation_min_length: 2",
    "grammar/collocation_penalty: -14",
    "grammar/non_collocation_penalty: -6",
    "grammar/weak_collocation_penalty: -100",
    "grammar/rear_penalty: -18",
    "translator/contextual_suggestions: false",
    "translator/max_homophones: 8",
];

/// 白霜's schemes that name a grammar model.
const FROST_SCHEMAS: [&str; 7] = [
    "rime_frost",
    "rime_frost_double_pinyin",
    "rime_frost_double_pinyin_abc",
    "rime_frost_double_pinyin_flypy",
    "rime_frost_double_pinyin_mspy",
    "rime_frost_double_pinyin_sogou",
    "rime_frost_double_pinyin_ziguang",
];

/// The settings 白霜's README gives for a grammar model.
const FROST_GRAMMAR_SETTINGS: [&str; 4] = [
    "grammar/collocation_max_length: 5",
    "grammar/collocation_min_length: 2",
    "grammar/collocation_penalty: -14",
    "grammar/non_collocation_penalty: -4",
];

/// 万象's schemes that name a grammar model. They keep their own settings
/// and only change the model.
const WANXIANG_SCHEMAS: [&str; 3] = ["wanxiang", "wanxiang_t9", "wanxiang_t9i"];

/// The file in the user folder that records which grammar model Settings
/// enabled (its `grammar/language`).
const GRAMMAR_CHOICE_FILE: &str = ".fcitx5-grammar";

/// The grammar model enabled in Settings, if any.
pub(crate) fn enabled_grammar(user_dir: &Path) -> Option<&'static RecipeFile> {
    let language = read_text(&user_dir.join(GRAMMAR_CHOICE_FILE))?;
    GRAMMAR_MODELS
        .iter()
        .find(|model| grammar_language(model) == language.trim())
}

/// Whether `line` is one this page writes into a `.custom.yaml`.
fn is_grammar_line(line: &str) -> bool {
    let Some(setting) = line.strip_prefix("  ") else {
        return false;
    };
    GRAMMAR_MODELS
        .iter()
        .any(|model| setting == format!("grammar/language: {}", grammar_language(model)))
        || ICE_GRAMMAR_SETTINGS.contains(&setting)
        || FROST_GRAMMAR_SETTINGS.contains(&setting)
}

/// `custom` (a `<schema>.custom.yaml`, or `None` when there is none) set to
/// use the grammar model `language` with `settings`, or with the lines this
/// page wrote removed when `language` is `None`. `None` when nothing
/// changes, also when the user set a grammar of their own or `patch` is not
/// a block to add to.
pub(crate) fn grammar_patch(
    custom: Option<&str>,
    language: Option<&str>,
    settings: &[&str],
) -> Option<String> {
    let original = custom.unwrap_or_default();
    let stripped: String = original
        .split_inclusive('\n')
        .filter(|line| !is_grammar_line(line.trim_end_matches(['\r', '\n'])))
        .collect();
    let Some(language) = language else {
        return (stripped != original).then_some(stripped);
    };
    if stripped.contains("grammar") {
        return None;
    }
    let lines: String = std::iter::once(format!("grammar/language: {language}"))
        .chain(settings.iter().map(|line| (*line).to_owned()))
        .map(|line| format!("  {line}\n"))
        .collect();
    let mut out = String::with_capacity(stripped.len() + lines.len());
    let mut added = false;
    for line in stripped.split_inclusive('\n') {
        out.push_str(line);
        if !added && line.trim_end() == "patch:" {
            if !line.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&lines);
            added = true;
        }
    }
    if !added {
        if stripped.lines().any(|line| line.starts_with("patch")) {
            return None;
        }
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str("patch:\n");
        out.push_str(&lines);
    }
    (out != original).then_some(out)
}

/// Enables `model` (or none) for every installed 白霜, 雾凇 and 万象
/// scheme, through their `.custom.yaml`, as 雾凇's own grammar recipe does,
/// and remembers the choice. Returns how many schemes changed.
pub(crate) fn set_grammar(
    user_dir: &Path,
    shared_dir: &Path,
    model: Option<&RecipeFile>,
) -> io::Result<usize> {
    let language = model.map(grammar_language);
    let choice = user_dir.join(GRAMMAR_CHOICE_FILE);
    match language {
        Some(language) => write_atomically(&choice, language)?,
        None => match fs::remove_file(&choice) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        },
    }
    let mut changed = 0;
    let families: [(&[&str], &str, &[&str]); 3] = [
        (&ICE_SCHEMAS, "dictionary: rime_ice", &ICE_GRAMMAR_SETTINGS),
        (
            &FROST_SCHEMAS,
            "dictionary: rime_frost",
            &FROST_GRAMMAR_SETTINGS,
        ),
        // 万象 keeps its own settings and only changes the model.
        (&WANXIANG_SCHEMAS, "dictionary: wanxiang", &[]),
    ];
    for (ids, dictionary, settings) in families {
        for id in ids {
            let file = format!("{id}{SCHEMA_SUFFIX}");
            let schema =
                read_text(&user_dir.join(&file)).or_else(|| read_text(&shared_dir.join(&file)));
            // Only their own: other schemes use the double_pinyin names too.
            if !schema.is_some_and(|text| text.contains(dictionary)) {
                continue;
            }
            let path = user_dir.join(format!("{id}.custom.yaml"));
            let existing = read_text(&path);
            if let Some(text) = grammar_patch(existing.as_deref(), language, settings) {
                write_atomically(&path, &text)?;
                changed += 1;
            }
        }
    }
    Ok(changed)
}

/// Applies the enabled grammar model again, for schemes installed since.
pub(crate) fn reapply_grammar(user_dir: &Path, shared_dir: &Path) {
    if let Some(model) = enabled_grammar(user_dir) {
        let _ = set_grammar(user_dir, shared_dir, Some(model));
    }
}

/// Repositories the download list offers: complete community schemes, each
/// with its own dictionaries. Nothing here ships with the program; a scheme
/// is downloaded only when the user installs it.
/// 白霜 is not listed: the installer ships it, and app updates bring newer
/// versions.
pub(crate) const RECIPES: [Recipe; 16] = [
    Recipe {
        repository: "iDvel/rime-ice",
        name_key: "rime.recipe.ice",
        summary_key: "rime.recipe.ice_hint",
        folder: None,
        release_asset: None,
    },
    Recipe {
        repository: "amzxyz/rime_wanxiang",
        name_key: "rime.recipe.wanxiang",
        summary_key: "rime.recipe.wanxiang_hint",
        folder: None,
        release_asset: None,
    },
    Recipe {
        // The `simp` branch is the built simplified-character edition; the
        // default branch must be built with `make` first.
        repository: "rimeinn/rime-moran@simp",
        name_key: "rime.recipe.moran",
        summary_key: "rime.recipe.moran_hint",
        folder: None,
        release_asset: None,
    },
    Recipe {
        // Its schemes live in `rimefiles/`; see `archive_root`.
        repository: "oniondelta/Onion_Rime_Files",
        name_key: "rime.recipe.onion",
        summary_key: "rime.recipe.onion_hint",
        folder: None,
        release_asset: None,
    },
    Recipe {
        // Its own installer copies `rime/` into the Rime folder.
        repository: "xkinput/KeyTao",
        name_key: "rime.recipe.keytao",
        summary_key: "rime.recipe.keytao_hint",
        folder: Some("rime"),
        release_asset: None,
    },
    Recipe {
        repository: "CNMan/rime-data",
        name_key: "rime.recipe.wubi06",
        summary_key: "rime.recipe.wubi06_hint",
        folder: None,
        release_asset: None,
    },
    Recipe {
        repository: "mrshiqiqi/rime-wubi",
        name_key: "rime.recipe.wubi",
        summary_key: "rime.recipe.wubi_hint",
        folder: None,
        release_asset: None,
    },
    Recipe {
        repository: "KyleBing/rime-wubi86-jidian",
        name_key: "rime.recipe.wubi86_jidian",
        summary_key: "rime.recipe.wubi86_jidian_hint",
        folder: None,
        release_asset: None,
    },
    Recipe {
        // 冰雪拼音: 冰雪四拼, 冰雪双拼 and the other snow schemes in one ZIP.
        repository: "rimeinn/rime-snow-pinyin",
        name_key: "rime.recipe.snow",
        summary_key: "rime.recipe.snow_hint",
        folder: None,
        release_asset: Some("snow-pinyin."),
    },
    Recipe {
        repository: "0x696c757a696f/eosphoros-keytao",
        name_key: "rime.recipe.eosphoros",
        summary_key: "rime.recipe.eosphoros_hint",
        folder: None,
        release_asset: Some("eosphoros-rime-full."),
    },
    Recipe {
        repository: "hugh7007/xmjd6-rere",
        name_key: "rime.recipe.xmjd6",
        summary_key: "rime.recipe.xmjd6_hint",
        folder: None,
        // The desktop Rime package; the other ZIPs are for other programs.
        release_asset: Some("xmjd6."),
    },
    // 宇浩: each edition is one release ZIP; the repository has no dictionaries.
    Recipe {
        repository: "forfudan/yuhao-ime-release",
        name_key: "rime.recipe.yuhao_xingchen",
        summary_key: "rime.recipe.yuhao_xingchen_hint",
        folder: None,
        release_asset: Some("xingchen_v"),
    },
    Recipe {
        repository: "forfudan/yuhao-ime-release",
        name_key: "rime.recipe.yuhao_guanghua",
        summary_key: "rime.recipe.yuhao_guanghua_hint",
        folder: None,
        release_asset: Some("guanghua_v"),
    },
    Recipe {
        repository: "forfudan/yuhao-ime-release",
        name_key: "rime.recipe.yuhao_qingyun",
        summary_key: "rime.recipe.yuhao_qingyun_hint",
        folder: None,
        release_asset: Some("qingyun_v"),
    },
    Recipe {
        repository: "forfudan/yuhao-ime-release",
        name_key: "rime.recipe.yuhao_riyue",
        summary_key: "rime.recipe.yuhao_riyue_hint",
        folder: None,
        release_asset: Some("riyue_v"),
    },
    Recipe {
        repository: "forfudan/yuhao-ime-release",
        name_key: "rime.recipe.yuhao_lingming",
        summary_key: "rime.recipe.yuhao_lingming_hint",
        folder: None,
        release_asset: Some("lingming_v"),
    },
];

/// Leading spaces of a line.
fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// `value` without a trailing comment and quotes.
fn scalar(value: &str) -> String {
    let value = value.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = value.strip_prefix(quote) {
            if let Some(end) = inner.find(quote) {
                return inner[..end].to_owned();
            }
        }
    }
    let value = match value.find(" #") {
        Some(comment) => &value[..comment],
        None => value,
    };
    value.trim().to_owned()
}

fn is_ignorable(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.is_empty() || trimmed.starts_with('#')
}

/// The value of `key` directly under the top-level `section` mapping, such
/// as `schema/name` in a scheme file.
pub(crate) fn section_value(text: &str, section: &str, key: &str) -> Option<String> {
    let mut inside = false;
    let mut child_indent = None;
    for line in text.lines() {
        if is_ignorable(line) {
            continue;
        }
        let depth = indent(line);
        let trimmed = line.trim();
        if depth == 0 {
            inside = trimmed
                .strip_prefix(section)
                .and_then(|rest| rest.strip_prefix(':'))
                .is_some_and(|rest| scalar(rest).is_empty());
            child_indent = None;
            continue;
        }
        if !inside {
            continue;
        }
        let child = *child_indent.get_or_insert(depth);
        if depth != child {
            continue;
        }
        if let Some(value) = trimmed
            .strip_prefix(key)
            .and_then(|rest| rest.strip_prefix(':'))
        {
            let value = scalar(value);
            return (!value.is_empty()).then_some(value);
        }
    }
    None
}

/// The scheme a `*.schema.yaml` file declares.
pub(crate) fn parse_scheme(text: &str) -> Option<(String, String)> {
    let id = section_value(text, "schema", "schema_id")?;
    let name = section_value(text, "schema", "name").unwrap_or_else(|| id.clone());
    Some((id, name))
}

fn valid_scheme_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

/// The scheme ids of one `schema_list` entry line, such as `- schema: luna`
/// or `- {schema: luna}`.
fn list_entry_scheme(line: &str) -> Option<String> {
    let entry = line.trim().strip_prefix('-')?.trim();
    let entry = entry
        .strip_prefix('{')
        .and_then(|inner| inner.strip_suffix('}'))
        .unwrap_or(entry);
    entry.split(',').find_map(|part| {
        let value = part.trim().strip_prefix("schema")?.trim_start();
        let id = scalar(value.strip_prefix(':')?);
        valid_scheme_id(&id).then_some(id)
    })
}

/// The scheme ids of a `schema_list:` key found at `key_line`.
fn list_after(lines: &[&str], key_line: usize) -> Vec<String> {
    let key_indent = indent(lines[key_line]);
    let mut ids = Vec::new();
    for line in &lines[key_line + 1..] {
        if is_ignorable(line) {
            continue;
        }
        let depth = indent(line);
        let item = line.trim_start().starts_with('-');
        if depth < key_indent || (depth == key_indent && !item) {
            break;
        }
        if item {
            if let Some(id) = list_entry_scheme(line) {
                ids.push(id);
            }
        }
    }
    ids
}

fn is_schema_list_key(line: &str) -> bool {
    let trimmed = line.trim();
    let key = trimmed
        .strip_prefix('"')
        .and_then(|rest| rest.strip_prefix("schema_list\""))
        .or_else(|| trimmed.strip_prefix("schema_list"));
    key.and_then(|rest| rest.trim_start().strip_prefix(':'))
        .is_some_and(|rest| scalar(rest).is_empty())
}

/// The top-level `schema_list` of a `default.yaml`.
pub(crate) fn default_schema_list(text: &str) -> Option<Vec<String>> {
    let lines: Vec<&str> = text.lines().collect();
    let line = lines
        .iter()
        .position(|line| indent(line) == 0 && is_schema_list_key(line))?;
    Some(list_after(&lines, line))
}

/// Where `patch:` and the `schema_list` under it are in a
/// `default.custom.yaml`.
struct PatchLayout {
    patch: Option<usize>,
    /// The `schema_list:` key line and the first line after its items.
    list: Option<(usize, usize)>,
    /// Indentation of the keys under `patch:`.
    child_indent: usize,
}

fn patch_layout(lines: &[&str]) -> Result<PatchLayout, ()> {
    let mut layout = PatchLayout {
        patch: None,
        list: None,
        child_indent: 2,
    };
    let Some(patch) = lines.iter().position(|line| {
        indent(line) == 0
            && line
                .trim()
                .strip_prefix("patch")
                .is_some_and(|rest| rest.trim_start().starts_with(':'))
    }) else {
        return Ok(layout);
    };
    // `patch: {...}` written inline is left to the backup-and-rewrite path.
    let after_colon = lines[patch].split_once(':').map_or("", |(_, rest)| rest);
    if !scalar(after_colon).is_empty() {
        return Err(());
    }
    layout.patch = Some(patch);
    let mut child = None;
    let mut index = patch + 1;
    while index < lines.len() {
        let line = lines[index];
        if is_ignorable(line) {
            index += 1;
            continue;
        }
        let depth = indent(line);
        if depth == 0 {
            break;
        }
        let child_indent = *child.get_or_insert(depth);
        if depth == child_indent && is_schema_list_key(line) {
            let mut end = index + 1;
            while end < lines.len() {
                let next = lines[end];
                if !is_ignorable(next) {
                    let next_depth = indent(next);
                    let item = next.trim_start().starts_with('-');
                    if next_depth < depth || (next_depth == depth && !item) {
                        break;
                    }
                }
                end += 1;
            }
            // Comments and blank lines after the list stay where they are.
            while end > index + 1 && is_ignorable(lines[end - 1]) {
                end -= 1;
            }
            layout.list = Some((index, end));
            index = end;
            continue;
        }
        index += 1;
    }
    layout.child_indent = child.unwrap_or(2);
    Ok(layout)
}

/// The `schema_list` Settings set in `default.custom.yaml`, if any.
pub(crate) fn custom_schema_list(text: &str) -> Option<Vec<String>> {
    let lines: Vec<&str> = text.lines().collect();
    let (key, _) = patch_layout(&lines).ok()?.list?;
    Some(list_after(&lines, key))
}

fn list_lines(ids: &[String], key_indent: usize) -> Vec<String> {
    let pad = " ".repeat(key_indent);
    let mut lines = vec![format!("{pad}schema_list:")];
    lines.extend(ids.iter().map(|id| format!("{pad}  - schema: {id}")));
    lines
}

/// `default.custom.yaml` with its `schema_list` set to `ids`, keeping every
/// other patch the user wrote. `None` when the existing file is written in a
/// form this cannot edit in place.
pub(crate) fn with_schema_list(existing: &str, ids: &[String]) -> Option<String> {
    let lines: Vec<&str> = existing.lines().collect();
    let layout = patch_layout(&lines).ok()?;
    let mut output: Vec<String> = Vec::with_capacity(lines.len() + ids.len() + 2);
    match (layout.patch, layout.list) {
        (_, Some((start, end))) => {
            output.extend(lines[..start].iter().map(|line| (*line).to_owned()));
            output.extend(list_lines(ids, indent(lines[start])));
            output.extend(lines[end..].iter().map(|line| (*line).to_owned()));
        }
        (Some(patch), None) => {
            output.extend(lines[..=patch].iter().map(|line| (*line).to_owned()));
            output.extend(list_lines(ids, layout.child_indent));
            output.extend(lines[patch + 1..].iter().map(|line| (*line).to_owned()));
        }
        (None, None) => {
            output.extend(lines.iter().map(|line| (*line).to_owned()));
            if output.last().is_some_and(|line| !line.trim().is_empty()) {
                output.push(String::new());
            }
            output.push("patch:".to_owned());
            output.extend(list_lines(ids, 2));
        }
    }
    let mut text = output.join("\n");
    text.push('\n');
    Some(text)
}

pub(crate) fn read_text(path: &Path) -> Option<String> {
    fs::read(path).ok().map(|bytes| {
        String::from_utf8_lossy(&bytes)
            .trim_start_matches('\u{feff}')
            .to_owned()
    })
}

/// Every scheme in the user and shared folders; the user's copy of a scheme
/// wins over the shipped one.
pub(crate) fn installed_schemes(user_dir: &Path, shared_dir: &Path) -> Vec<Scheme> {
    let mut schemes: Vec<Scheme> = Vec::new();
    for (dir, user) in [(user_dir, true), (shared_dir, false)] {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(SCHEMA_SUFFIX))
            })
            .collect();
        files.sort();
        for file in files {
            let Some((id, name)) = read_text(&file).as_deref().and_then(parse_scheme) else {
                continue;
            };
            if valid_scheme_id(&id) && !schemes.iter().any(|scheme| scheme.id == id) {
                schemes.push(Scheme { id, name, user });
            }
        }
    }
    schemes
}

/// The schemes the switcher offers now, in order: Settings' patch, else the
/// user's `default.yaml`, else the shipped one.
pub(crate) fn enabled_schemes(user_dir: &Path, shared_dir: &Path) -> Vec<String> {
    if let Some(ids) =
        read_text(&user_dir.join(DEFAULT_CUSTOM)).and_then(|text| custom_schema_list(&text))
    {
        return ids;
    }
    for dir in [user_dir, shared_dir] {
        if let Some(ids) =
            read_text(&dir.join("default.yaml")).and_then(|text| default_schema_list(&text))
        {
            return ids;
        }
    }
    Vec::new()
}

fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".settings.tmp");
    let temporary = PathBuf::from(temporary);
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path).inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })
}

/// Where Rime keeps its own install settings, the sync folder among them.
const INSTALLATION_FILE: &str = "installation.yaml";
const SYNC_DIR_KEY: &str = "sync_dir:";

/// The sync folder set in `installation.yaml`, if any. Without one Rime
/// syncs to `sync` in the user folder.
pub(crate) fn sync_dir(user_dir: &Path) -> Option<PathBuf> {
    let text = read_text(&user_dir.join(INSTALLATION_FILE))?;
    let value = text
        .lines()
        .find_map(|line| line.strip_prefix(SYNC_DIR_KEY))?
        .trim();
    let value = match value
        .strip_prefix('\'')
        .and_then(|inner| inner.strip_suffix('\''))
    {
        Some(inner) => inner.replace("''", "'"),
        None => scalar(value),
    };
    (!value.is_empty()).then(|| PathBuf::from(value))
}

/// `installation.yaml` with the sync folder set to `dir`, or removed.
pub(crate) fn with_sync_dir(existing: &str, dir: Option<&Path>) -> String {
    let mut lines: Vec<String> = existing
        .lines()
        .filter(|line| !line.starts_with(SYNC_DIR_KEY))
        .map(str::to_owned)
        .collect();
    if let Some(dir) = dir {
        lines.push(format!(
            "{SYNC_DIR_KEY} '{}'",
            dir.to_string_lossy().replace('\'', "''")
        ));
    }
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

/// Sets the sync folder, or goes back to Rime's default with `None`.
pub(crate) fn set_sync_dir(user_dir: &Path, dir: Option<&Path>) -> io::Result<()> {
    let path = user_dir.join(INSTALLATION_FILE);
    let existing = read_text(&path).unwrap_or_default();
    if dir.is_none() && sync_dir(user_dir).is_none() {
        return Ok(());
    }
    fs::create_dir_all(user_dir)?;
    write_atomically(&path, &with_sync_dir(&existing, dir))
}

/// Sets the schemes the switcher offers. A `default.custom.yaml` this cannot
/// edit in place is kept next to the new one as `.bak`.
pub(crate) fn save_enabled_schemes(user_dir: &Path, ids: &[String]) -> io::Result<()> {
    fs::create_dir_all(user_dir)?;
    let path = user_dir.join(DEFAULT_CUSTOM);
    let existing = read_text(&path).unwrap_or_default();
    let text = match with_schema_list(&existing, ids) {
        Some(text) => text,
        None => {
            fs::copy(&path, user_dir.join(format!("{DEFAULT_CUSTOM}.bak")))?;
            with_schema_list("", ids).unwrap_or_default()
        }
    };
    write_atomically(&path, &text)
}

/// Where a file of a scheme repository or import goes under the user
/// folder, by its path relative to the repository root; `None` to skip it.
pub(crate) fn scheme_file_target(user_dir: &Path, relative: &str) -> Option<PathBuf> {
    let relative = relative.replace('\\', "/");
    let mut target = user_dir.to_path_buf();
    let parts: Vec<&str> = relative
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    let (file, folders) = parts.split_last()?;
    for folder in folders {
        if folder.starts_with('.')
            || SKIPPED_FOLDERS.contains(&folder.to_ascii_lowercase().as_str())
        {
            return None;
        }
    }
    let lower = file.to_ascii_lowercase();
    let extension = Path::new(&lower).extension()?.to_str()?;
    if file.starts_with('.')
        || !SCHEME_FILE_EXTENSIONS.contains(&extension)
        || lower.ends_with(".recipe.yaml")
        || lower == "recipe.yaml"
        || (folders.is_empty() && lower.starts_with("license"))
    {
        return None;
    }
    for part in &parts {
        match Path::new(part).components().next() {
            Some(Component::Normal(name)) if Path::new(name) == Path::new(part) => {}
            _ => return None,
        }
        if part.contains(':') {
            return None;
        }
        target.push(part);
    }
    // The user's own files: kept once they exist, so updating a scheme
    // never loses words the user added.
    let user_file = USER_STATE_FILES.contains(&lower.as_str())
        || lower.ends_with(".user.dict.yaml")
        || lower.ends_with(".extended.dict.yaml");
    if folders.is_empty() && user_file && target.exists() {
        return None;
    }
    Some(target)
}

/// The latest-release API address of a GitHub repository (`owner/repo`).
pub(crate) fn latest_release_url(repository: &str) -> String {
    format!("https://api.github.com/repos/{repository}/releases/latest")
}

/// From a GitHub release (its API JSON), the download address of the ZIP
/// whose name starts with `prefix`.
pub(crate) fn release_asset_url(release_json: &str, prefix: &str) -> Option<String> {
    let release: serde_json::Value = serde_json::from_str(release_json).ok()?;
    release["assets"].as_array()?.iter().find_map(|asset| {
        let name = asset["name"].as_str()?;
        let url = asset["browser_download_url"].as_str()?;
        (name.starts_with(prefix)
            && name.to_ascii_lowercase().ends_with(".zip")
            && url.starts_with("https://github.com/"))
        .then(|| url.to_owned())
    })
}

/// The folder inside an archive whose files go into the user folder: the
/// shallowest folder holding `.schema.yaml` files (the one with the most of
/// them when several are equally shallow), so a repository that keeps its
/// schemes in a subfolder installs like one that keeps them at the top.
/// Without any scheme, the archive's one top folder, as GitHub archives
/// have. The result is empty or ends with `/`.
pub(crate) fn archive_root(names: &[String]) -> Option<String> {
    let mut best: Option<(usize, usize, &str)> = None;
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for name in names {
        if !name.to_ascii_lowercase().ends_with(SCHEMA_SUFFIX) {
            continue;
        }
        let folder = name.rfind('/').map_or("", |slash| &name[..=slash]);
        match counts.iter_mut().find(|(known, _)| *known == folder) {
            Some((_, count)) => *count += 1,
            None => counts.push((folder, 1)),
        }
    }
    for (folder, count) in counts {
        let depth = folder.matches('/').count();
        let better = best.is_none_or(|(best_depth, best_count, best_folder)| {
            (depth, std::cmp::Reverse(count), folder)
                < (best_depth, std::cmp::Reverse(best_count), best_folder)
        });
        if better {
            best = Some((depth, count, folder));
        }
    }
    if let Some((_, _, folder)) = best {
        return Some(folder.to_owned());
    }
    let first = names.first()?.split('/').next()?;
    let prefix = format!("{first}/");
    names
        .iter()
        .all(|name| name.starts_with(&prefix) || *name == first)
        .then_some(prefix)
}

/// Copies scheme files (or a folder of them) into the user folder. Returns
/// how many files were copied.
pub(crate) fn import_path(user_dir: &Path, source: &Path) -> io::Result<usize> {
    if source.is_dir() {
        let mut copied = 0;
        let mut pending = vec![source.to_path_buf()];
        while let Some(dir) = pending.pop() {
            for entry in fs::read_dir(&dir)? {
                let path = entry?.path();
                if path.is_dir() {
                    pending.push(path);
                    continue;
                }
                let Ok(relative) = path.strip_prefix(source) else {
                    continue;
                };
                let Some(relative) = relative.to_str() else {
                    continue;
                };
                if let Some(target) = scheme_file_target(user_dir, relative) {
                    if let Some(parent) = target.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    fs::copy(&path, &target)?;
                    copied += 1;
                }
            }
        }
        return Ok(copied);
    }
    let name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "file name"))?;
    let Some(target) = scheme_file_target(user_dir, name) else {
        return Ok(0);
    };
    fs::create_dir_all(user_dir)?;
    fs::copy(source, target)?;
    Ok(1)
}

/// The scheme ids of the files a folder holds, to tell what an install added.
pub(crate) fn scheme_ids_in(dir: &Path) -> BTreeSet<String> {
    installed_schemes(dir, Path::new(""))
        .into_iter()
        .map(|scheme| scheme.id)
        .collect()
}

/// A GitHub repository as plum accepts it: `owner/repo`, optionally with
/// `@branch`, or its github.com URL. Returns the archive URL to download.
pub(crate) fn repository_archive_url(input: &str) -> Option<String> {
    let input = input.trim().trim_end_matches('/');
    let input = input
        .strip_prefix("https://github.com/")
        .or_else(|| input.strip_prefix("github.com/"))
        .unwrap_or(input);
    let input = input.strip_suffix(".git").unwrap_or(input);
    let (path, branch) = match input.split_once('@') {
        Some((path, branch)) => (path, Some(branch)),
        None => (input, None),
    };
    let mut parts = path.split('/');
    let (owner, repository) = (parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let name_ok = |part: &str| {
        !part.is_empty()
            && part.len() <= 100
            && !part.starts_with('.')
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    };
    if !name_ok(owner) || !name_ok(repository) {
        return None;
    }
    // A bare name is one of Rime's own repositories, as in plum.
    match branch {
        Some(branch)
            if name_ok(branch) || branch.contains('/') && branch.split('/').all(name_ok) =>
        {
            Some(format!(
                "https://github.com/{owner}/{repository}/archive/refs/heads/{branch}.zip"
            ))
        }
        Some(_) => None,
        None => Some(format!(
            "https://github.com/{owner}/{repository}/archive/HEAD.zip"
        )),
    }
}

#[cfg(test)]
mod tests;
