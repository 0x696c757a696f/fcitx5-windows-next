#![forbid(unsafe_code)]

//! Icons a deployed scheme names for the taskbar but that are in neither Rime
//! folder. The indicator then falls back to a letter without a word, so the
//! Rime page says which file is missing.

use std::fs;
use std::path::Path;

use super::rime_schemes::{read_text, section_value};

const SCHEMA_SUFFIX: &str = ".schema.yaml";
/// Enough to name the problem; the rest shows once these are fixed.
const MAXIMUM_REPORTED: usize = 3;
const MAXIMUM_SCHEMA_BYTES: u64 = 4 * 1024 * 1024;

/// A scheme's display name and the icon file it names that was not found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MissingIcon {
    pub scheme: String,
    pub file: String,
}

fn found(user_dir: &Path, shared_dir: &Path, name: &str) -> bool {
    let relative = Path::new(name);
    // The indicator only reads a file inside one of the two folders.
    if relative.is_absolute()
        || relative
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return false;
    }
    [user_dir, shared_dir]
        .iter()
        .any(|dir| !dir.as_os_str().is_empty() && dir.join(relative).is_file())
}

/// The missing icons of the deployed schemes, in file order.
pub(crate) fn missing_icons(user_dir: &Path, shared_dir: &Path) -> Vec<MissingIcon> {
    let Ok(entries) = fs::read_dir(user_dir.join("build")) else {
        return Vec::new();
    };
    let mut files: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(SCHEMA_SUFFIX))
        })
        .collect();
    files.sort();
    let mut missing = Vec::new();
    for file in files {
        if fs::metadata(&file).map_or(true, |data| data.len() > MAXIMUM_SCHEMA_BYTES) {
            continue;
        }
        let Some(text) = read_text(&file) else {
            continue;
        };
        let scheme = section_value(&text, "schema", "name")
            .or_else(|| section_value(&text, "schema", "schema_id"))
            .unwrap_or_default();
        for key in ["icon", "ascii_icon"] {
            let Some(name) = section_value(&text, "schema", key) else {
                continue;
            };
            if !found(user_dir, shared_dir, &name) {
                missing.push(MissingIcon {
                    scheme: scheme.clone(),
                    file: name,
                });
                if missing.len() == MAXIMUM_REPORTED {
                    return missing;
                }
            }
        }
    }
    missing
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("fcitx5-rime-icons-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("build")).expect("folder");
        dir
    }

    #[test]
    fn names_the_icon_that_is_not_there() {
        let user = folder("missing");
        fs::write(
            user.join("build/star.schema.yaml"),
            "schema:\r\n  ascii_icon: \"star-ascii.ico\"\r\n  icon: star.ico\r\n  name: \"Star\"\r\n  schema_id: star\r\n",
        )
        .expect("schema");
        fs::write(user.join("star.ico"), [0u8, 0, 1, 0]).expect("icon");
        assert_eq!(
            missing_icons(&user, Path::new("")),
            vec![MissingIcon {
                scheme: "Star".to_owned(),
                file: "star-ascii.ico".to_owned(),
            }]
        );
        let _ = fs::remove_dir_all(&user);
    }

    #[test]
    fn an_icon_in_the_shared_folder_counts() {
        let user = folder("user");
        let shared = folder("shared");
        fs::write(
            user.join("build/star.schema.yaml"),
            "schema:\n  icon: icons/star.ico\n  name: Star\n",
        )
        .expect("schema");
        fs::create_dir_all(shared.join("icons")).expect("icons");
        fs::write(shared.join("icons/star.ico"), [0u8, 0, 1, 0]).expect("icon");
        assert!(missing_icons(&user, &shared).is_empty());
        let _ = fs::remove_dir_all(&user);
        let _ = fs::remove_dir_all(&shared);
    }

    #[test]
    fn a_scheme_without_icons_is_not_reported() {
        let user = folder("none");
        fs::write(
            user.join("build/plain.schema.yaml"),
            "schema:\n  name: Plain\n  icon: \"\"\n",
        )
        .expect("schema");
        assert!(missing_icons(&user, Path::new("")).is_empty());
        let _ = fs::remove_dir_all(&user);
    }
}
