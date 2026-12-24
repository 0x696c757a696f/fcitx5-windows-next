#![forbid(unsafe_code)]

//! The data pack: dictionaries, language models and other files under `lib`
//! and `share` that rarely change between releases. `data-pack.txt` at the
//! installation root lists each of them with its size and SHA-256, so an
//! update can tell whether the data already on disk is the data the new
//! version needs and only download it when it is not.

use std::fs;
use std::path::{Path, PathBuf};

use crate::update::PENDING_DELETE_DIRECTORY;
use crate::{is_safe_relative_package_path, path_contains_reparse_component, sha256_digest};

/// Name of the list at the installation root.
pub const DATA_PACK_LIST_NAME: &str = "data-pack.txt";

const HEADER: &str = "fcitx5-data-pack 1";
const MAX_LIST_BYTES: u64 = 4 * 1024 * 1024;
const MAX_ENTRIES: usize = 20_000;
const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DataPackEntry {
    path: String,
    size: u64,
    sha256: String,
}

impl DataPackEntry {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn sha256(&self) -> &str {
        &self.sha256
    }
}

/// Whether a payload path, relative to the installation root with `/`
/// separators, belongs to the data pack: every file under `lib` or `share`
/// except libraries, which change with each build.
pub fn is_data_pack_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    (lower.starts_with("lib/") || lower.starts_with("share/")) && !lower.ends_with(".dll")
}

/// Parses `data-pack.txt`: a header line, then one `sha256<TAB>size<TAB>path`
/// line per file, sorted by path.
pub fn parse_data_pack_list(text: &str) -> Result<Vec<DataPackEntry>, String> {
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return Err("data pack list has an unknown format".to_owned());
    }
    let mut entries: Vec<DataPackEntry> = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if entries.len() == MAX_ENTRIES {
            return Err("data pack list has too many entries".to_owned());
        }
        let mut fields = line.splitn(3, '\t');
        let (Some(sha256), Some(size), Some(path)) = (fields.next(), fields.next(), fields.next())
        else {
            return Err("data pack list line is malformed".to_owned());
        };
        if sha256.len() != 64
            || !sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err("data pack list has an invalid SHA-256".to_owned());
        }
        let size = size
            .parse::<u64>()
            .ok()
            .filter(|size| *size <= MAX_FILE_BYTES)
            .ok_or_else(|| "data pack list has an invalid size".to_owned())?;
        if !is_safe_relative_package_path(path) || !is_data_pack_path(path) {
            return Err("data pack list has a path outside lib or share".to_owned());
        }
        if let Some(previous) = entries.last() {
            if previous.path.to_ascii_lowercase() >= path.to_ascii_lowercase() {
                return Err("data pack list is not sorted or repeats a path".to_owned());
            }
        }
        entries.push(DataPackEntry {
            path: path.to_owned(),
            size,
            sha256: sha256.to_owned(),
        });
    }
    if entries.is_empty() {
        return Err("data pack list is empty".to_owned());
    }
    Ok(entries)
}

/// Reads and parses a data pack list file.
pub fn read_data_pack_list(list: &Path) -> Result<Vec<DataPackEntry>, String> {
    let metadata = fs::metadata(list).map_err(|_| "data pack list is missing".to_owned())?;
    if !metadata.is_file() || metadata.len() > MAX_LIST_BYTES {
        return Err("data pack list is missing".to_owned());
    }
    let bytes = fs::read(list).map_err(|_| "data pack list cannot be read".to_owned())?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "data pack list is not UTF-8".to_owned())?;
    parse_data_pack_list(text)
}

fn entry_path(root: &Path, entry: &DataPackEntry) -> PathBuf {
    let mut path = root.to_path_buf();
    for component in entry.path.split('/') {
        path.push(component);
    }
    path
}

fn entry_matches(root: &Path, entry: &DataPackEntry) -> bool {
    let path = entry_path(root, entry);
    let Ok(metadata) = fs::symlink_metadata(&path) else {
        return false;
    };
    if !metadata.is_file() || metadata.len() != entry.size {
        return false;
    }
    fs::read(&path)
        .map(|bytes| sha256_digest(&bytes).as_str() == entry.sha256)
        .unwrap_or(false)
}

/// The listed files that are missing below `root` or differ from the list.
/// Only files of the listed size are read and hashed.
pub fn mismatched_data_pack_entries<'a>(
    root: &Path,
    entries: &'a [DataPackEntry],
) -> Result<Vec<&'a DataPackEntry>, String> {
    if !root.is_absolute() || path_contains_reparse_component(root).unwrap_or(true) {
        return Err("data pack root is invalid".to_owned());
    }
    Ok(entries
        .iter()
        .filter(|entry| !entry_matches(root, entry))
        .collect())
}

/// Moves `target` below the pending-delete folder of `root`. A running engine
/// maps the larger data files into memory; Windows neither overwrites nor
/// deletes such a file, but it can be renamed.
fn set_aside(root: &Path, target: &Path) -> std::io::Result<()> {
    let relative = target
        .strip_prefix(root)
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    let pending = root.join(PENDING_DELETE_DIRECTORY);
    for number in 0..100 {
        let aside = pending
            .join(format!("data-{}-{number}", std::process::id()))
            .join(relative);
        if fs::symlink_metadata(&aside).is_ok() {
            continue;
        }
        if let Some(parent) = aside.parent() {
            fs::create_dir_all(parent)?;
        }
        return fs::rename(target, &aside);
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Renames `temporary` to `target`, moving a target that is in use aside.
fn replace_data_file(root: &Path, temporary: &Path, target: &Path) -> std::io::Result<()> {
    fs::rename(temporary, target).or_else(|_| {
        set_aside(root, target)?;
        fs::rename(temporary, target)
    })
}

/// Moves every installed file that differs from the list aside, so that Setup
/// writes only the files that are gone and never touches one the running input
/// method may hold. Returns the files that could not be moved because a
/// program has them open.
pub fn set_changed_data_aside<'a>(
    root: &Path,
    entries: &'a [DataPackEntry],
) -> Result<Vec<&'a DataPackEntry>, String> {
    Ok(mismatched_data_pack_entries(root, entries)?
        .into_iter()
        .filter(|entry| {
            let target = entry_path(root, entry);
            fs::symlink_metadata(&target).is_ok() && set_aside(root, &target).is_err()
        })
        .collect())
}

/// Copies every listed file that is missing or damaged below `root` from
/// `source`, a directory the data pack archive was extracted to. Each source
/// file is checked against the list before it replaces anything, and is
/// written next to its target first so a failed copy never leaves half a file.
/// Returns how many files were replaced.
pub fn install_data_pack_files(
    root: &Path,
    source: &Path,
    entries: &[DataPackEntry],
) -> Result<usize, String> {
    if !source.is_absolute() || path_contains_reparse_component(source).unwrap_or(true) {
        return Err("data pack source is invalid".to_owned());
    }
    let mismatched = mismatched_data_pack_entries(root, entries)?;
    for entry in &mismatched {
        let from = entry_path(source, entry);
        let bytes =
            fs::read(&from).map_err(|_| format!("data pack archive is missing {}", entry.path))?;
        if bytes.len() as u64 != entry.size || sha256_digest(&bytes).as_str() != entry.sha256 {
            return Err(format!("data pack archive has a damaged {}", entry.path));
        }
        let target = entry_path(root, entry);
        let parent = target
            .parent()
            .ok_or_else(|| "data pack target is invalid".to_owned())?;
        fs::create_dir_all(parent)
            .map_err(|_| format!("cannot create the directory for {}", entry.path))?;
        let mut temporary_name = target.as_os_str().to_owned();
        temporary_name.push(format!(".data-pack.{}", std::process::id()));
        let temporary = PathBuf::from(temporary_name);
        let written = fs::write(&temporary, &bytes)
            .and_then(|()| replace_data_file(root, &temporary, &target))
            .map_err(|_| format!("cannot write {}", entry.path));
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        written?;
    }
    Ok(mismatched.len())
}

/// Gives `generation`, a runtime generation below `root`, every listed file it
/// lacks. The files are hard links to the ones in `root`, which the caller has
/// verified, so the data takes its space on disk once; a file system without
/// hard links gets copies. Returns how many files were added.
pub fn link_data_pack_files(
    generation: &Path,
    root: &Path,
    entries: &[DataPackEntry],
) -> Result<usize, String> {
    if !root.is_absolute() || !generation.starts_with(root) || generation == root {
        return Err("runtime generation is outside the installation".to_owned());
    }
    let missing = mismatched_data_pack_entries(generation, entries)?;
    for entry in &missing {
        let target = entry_path(generation, entry);
        let parent = target
            .parent()
            .ok_or_else(|| "data pack target is invalid".to_owned())?;
        let mut temporary_name = target.as_os_str().to_owned();
        temporary_name.push(format!(".data-pack.{}", std::process::id()));
        let temporary = PathBuf::from(temporary_name);
        let added = fs::create_dir_all(parent)
            .and_then(|()| link_or_copy(&entry_path(root, entry), &temporary))
            .and_then(|()| replace_data_file(root, &temporary, &target))
            .map_err(|_| format!("cannot write {}", entry.path));
        if added.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        added?;
    }
    Ok(missing.len())
}

/// Makes `target` a hard link to `source`, or a copy where links do not exist.
pub(crate) fn link_or_copy(source: &Path, target: &Path) -> std::io::Result<()> {
    fs::hard_link(source, target).or_else(|_| fs::copy(source, target).map(|_| ()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(bytes: &[u8]) -> String {
        sha256_digest(bytes).as_str().to_owned()
    }

    fn list(entries: &[(&str, &[u8])]) -> String {
        let mut text = format!("{HEADER}\n");
        for (path, bytes) in entries {
            text.push_str(&format!("{}\t{}\t{}\n", digest(bytes), bytes.len(), path));
        }
        text
    }

    fn temporary_root(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("fcitx5-data-pack-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn write(root: &Path, path: &str, bytes: &[u8]) {
        let target = root.join(path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, bytes).unwrap();
    }

    #[test]
    fn data_pack_paths_are_lib_and_share_without_libraries() {
        assert!(is_data_pack_path("lib/libime/zh_CN.lm"));
        assert!(is_data_pack_path("share/rime-data/default.yaml"));
        assert!(is_data_pack_path("Share/fcitx5/addon/pinyin.conf"));
        assert!(!is_data_pack_path("lib/fcitx5/libpinyin.dll"));
        assert!(!is_data_pack_path("lib/fcitx5/LIBRIME.DLL"));
        assert!(!is_data_pack_path("bin/fcitx5-engine.exe"));
        assert!(!is_data_pack_path("libime/zh_CN.lm"));
        assert!(!is_data_pack_path("themes/default/theme.conf"));
    }

    #[test]
    fn a_generation_shares_the_data_of_the_installation() {
        let root = temporary_root("link");
        write(&root, "share/a.txt", b"first");
        let entries = parse_data_pack_list(&list(&[("share/a.txt", b"first")])).unwrap();
        let generation = root.join("runtime").join("0001");
        assert_eq!(link_data_pack_files(&generation, &root, &entries), Ok(1));
        assert_eq!(link_data_pack_files(&generation, &root, &entries), Ok(0));
        // One file under two names: a write through one shows in the other.
        fs::write(root.join("share/a.txt"), b"other").unwrap();
        assert_eq!(fs::read(generation.join("share/a.txt")).unwrap(), b"other");
        // An update replaces the file and leaves the running generation its own.
        let updated = temporary_root("link-update");
        write(&updated, "share/a.txt", b"second");
        let next = parse_data_pack_list(&list(&[("share/a.txt", b"second")])).unwrap();
        assert_eq!(install_data_pack_files(&root, &updated, &next), Ok(1));
        assert_eq!(fs::read(root.join("share/a.txt")).unwrap(), b"second");
        assert_eq!(fs::read(generation.join("share/a.txt")).unwrap(), b"other");
        assert!(link_data_pack_files(&updated, &root, &entries).is_err());
        assert!(link_data_pack_files(&root, &root, &entries).is_err());
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&updated);
    }

    #[test]
    fn only_changed_data_is_moved_aside() {
        let root = temporary_root("aside");
        write(&root, "share/same.txt", b"same");
        write(&root, "share/changed.txt", b"before");
        let text = list(&[
            ("share/changed.txt", b"after"),
            ("share/new.txt", b"new"),
            ("share/same.txt", b"same"),
        ]);
        let entries = parse_data_pack_list(&text).unwrap();
        assert!(set_changed_data_aside(&root, &entries).unwrap().is_empty());
        assert!(root.join("share/same.txt").exists());
        assert!(!root.join("share/changed.txt").exists());
        let aside = root
            .join(PENDING_DELETE_DIRECTORY)
            .join(format!("data-{}-0", std::process::id()))
            .join("share/changed.txt");
        assert_eq!(fs::read(aside).unwrap(), b"before");
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_cannot_be_moved_is_reported() {
        use std::os::windows::fs::OpenOptionsExt;
        const SHARE_READ: u32 = 1;
        let root = temporary_root("aside-open");
        write(&root, "share/a.txt", b"before");
        let entries = parse_data_pack_list(&list(&[("share/a.txt", b"after")])).unwrap();
        let open = fs::OpenOptions::new()
            .read(true)
            .share_mode(SHARE_READ)
            .open(root.join("share/a.txt"))
            .unwrap();
        assert_eq!(set_changed_data_aside(&root, &entries).unwrap().len(), 1);
        drop(open);
        assert!(set_changed_data_aside(&root, &entries).unwrap().is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_a_sorted_list() {
        let text = list(&[("lib/libime/zh_CN.lm", b"model"), ("share/a b.txt", b"x")]);
        let entries = parse_data_pack_list(&text).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].path(), "share/a b.txt");
        assert_eq!(entries[1].size(), 1);
        assert_eq!(entries[0].sha256(), digest(b"model"));
    }

    #[test]
    fn accepts_crlf_line_endings() {
        let text = list(&[("share/a.txt", b"a")]).replace('\n', "\r\n");
        assert_eq!(parse_data_pack_list(&text).unwrap().len(), 1);
    }

    #[test]
    fn rejects_malformed_lists() {
        let good = digest(b"a");
        for text in [
            String::new(),
            "fcitx5-data-pack 2\n".to_owned(),
            format!("{HEADER}\n"),
            format!("{HEADER}\n{good}\t1\n"),
            format!("{HEADER}\n{}\t1\tshare/a.txt\n", good.to_uppercase()),
            format!("{HEADER}\n{good}\t-1\tshare/a.txt\n"),
            format!("{HEADER}\n{good}\t1\tbin/fcitx5-engine.exe\n"),
            format!("{HEADER}\n{good}\t1\tlib/fcitx5/libpinyin.dll\n"),
            format!("{HEADER}\n{good}\t1\tshare/../bin/evil.txt\n"),
            format!("{HEADER}\n{good}\t1\t/share/a.txt\n"),
            format!("{HEADER}\n{good}\t1\tshare\\a.txt\n"),
            format!("{HEADER}\n{good}\t1\tshare/b.txt\n{good}\t1\tshare/a.txt\n"),
            format!("{HEADER}\n{good}\t1\tshare/a.txt\n{good}\t1\tshare/A.txt\n"),
        ] {
            assert!(parse_data_pack_list(&text).is_err(), "accepted {text:?}");
        }
    }

    #[test]
    fn finds_missing_resized_and_changed_files() {
        let root = temporary_root("mismatch");
        let text = list(&[
            ("lib/libime/zh_CN.lm", b"model"),
            ("share/a.txt", b"aaaa"),
            ("share/b.txt", b"bbbb"),
        ]);
        let entries = parse_data_pack_list(&text).unwrap();

        let all = mismatched_data_pack_entries(&root, &entries).unwrap();
        assert_eq!(all.len(), 3);

        write(&root, "lib/libime/zh_CN.lm", b"model");
        write(&root, "share/a.txt", b"aaaa");
        write(&root, "share/b.txt", b"bbbb");
        assert!(mismatched_data_pack_entries(&root, &entries)
            .unwrap()
            .is_empty());

        write(&root, "share/a.txt", b"aaaaa");
        let resized = mismatched_data_pack_entries(&root, &entries).unwrap();
        assert_eq!(
            resized.iter().map(|entry| entry.path()).collect::<Vec<_>>(),
            ["share/a.txt"]
        );

        write(&root, "share/a.txt", b"aaaa");
        write(&root, "share/b.txt", b"BBBB");
        let changed = mismatched_data_pack_entries(&root, &entries).unwrap();
        assert_eq!(
            changed.iter().map(|entry| entry.path()).collect::<Vec<_>>(),
            ["share/b.txt"]
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_the_list_from_disk() {
        let root = temporary_root("read");
        let path = root.join(DATA_PACK_LIST_NAME);
        assert!(read_data_pack_list(&path).is_err());
        fs::write(&path, list(&[("share/a.txt", b"a")])).unwrap();
        assert_eq!(read_data_pack_list(&path).unwrap().len(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_a_relative_root() {
        let entries = parse_data_pack_list(&list(&[("share/a.txt", b"a")])).unwrap();
        assert!(mismatched_data_pack_entries(Path::new("relative"), &entries).is_err());
    }

    #[test]
    fn installs_only_missing_or_damaged_files_from_a_verified_source() {
        let root = temporary_root("install-root");
        let source = temporary_root("install-source");
        let text = list(&[("lib/libime/zh_CN.lm", b"model"), ("share/a.txt", b"aaaa")]);
        let entries = parse_data_pack_list(&text).unwrap();
        write(&source, "lib/libime/zh_CN.lm", b"model");
        write(&source, "share/a.txt", b"aaaa");
        write(&root, "share/a.txt", b"old!");

        assert_eq!(
            install_data_pack_files(&root, &source, &entries).unwrap(),
            2
        );
        assert!(mismatched_data_pack_entries(&root, &entries)
            .unwrap()
            .is_empty());
        assert_eq!(
            install_data_pack_files(&root, &source, &entries).unwrap(),
            0
        );

        // A damaged archive copy is refused before it replaces anything.
        fs::remove_file(root.join("share/a.txt")).unwrap();
        write(&source, "share/a.txt", b"evil");
        assert!(install_data_pack_files(&root, &source, &entries).is_err());
        assert!(!root.join("share/a.txt").exists());
        let leftovers = fs::read_dir(root.join("share")).unwrap().count();
        assert_eq!(leftovers, 0);

        fs::remove_file(source.join("share/a.txt")).unwrap();
        assert!(install_data_pack_files(&root, &source, &entries).is_err());
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&source);
    }
}
