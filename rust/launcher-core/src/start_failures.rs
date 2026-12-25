#![forbid(unsafe_code)]

//! A short record of engine starts that failed, beside the launcher's state file.
//!
//! An engine that exits by itself leaves no trace in any Windows log, so without this the only
//! thing known afterwards is that Safe Mode began. Nothing is written while starts succeed.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const FILE_NAME: &str = "engine-start-failures.log";
/// The file is cut back to its newest lines once it passes this size.
const MAXIMUM_BYTES: usize = 16 * 1024;

/// How an engine start ended when it did not last.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum StartFailure {
    /// The process ended by itself with this exit code, if Windows gave one.
    Exited(Option<i32>),
    /// The process never said it was ready and was stopped.
    NeverReady,
    /// The process could not be created.
    NotStarted,
}

pub(super) fn path_beside(state_path: &Path) -> PathBuf {
    state_path.with_file_name(FILE_NAME)
}

/// One line for a failed start: when, which generation, how it ended and how long it ran.
pub(super) fn line(
    unix_seconds: u64,
    generation: &str,
    safe_mode: bool,
    failure: StartFailure,
    runtime_milliseconds: u64,
    detail: &str,
) -> String {
    let ended = match failure {
        StartFailure::Exited(Some(code)) => format!("exited code={:#010x}", code as u32),
        StartFailure::Exited(None) => "exited code=unknown".to_owned(),
        StartFailure::NeverReady => "never-ready".to_owned(),
        StartFailure::NotStarted => "not-started".to_owned(),
    };
    let detail: String = detail
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .take(200)
        .collect();
    format!(
        "{unix_seconds} generation={generation} safe-mode={} {ended} runtime-ms={runtime_milliseconds} {detail}",
        u8::from(safe_mode)
    )
    .trim_end()
    .to_owned()
}

/// `existing` with `line` added, keeping only the newest lines that fit.
pub(super) fn appended(existing: &str, line: &str) -> String {
    let mut text = format!("{existing}{line}\n");
    while text.len() > MAXIMUM_BYTES {
        match text.find('\n') {
            Some(end) if end + 1 < text.len() => text.drain(..=end),
            _ => break,
        };
    }
    text
}

/// Records a failed start. A record that cannot be written is given up: the input method
/// must not depend on it.
pub(super) fn record(
    state_path: &Path,
    generation: &str,
    safe_mode: bool,
    failure: StartFailure,
    runtime_milliseconds: u64,
    detail: &str,
) {
    let path = path_beside(state_path);
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let entry = line(
        now,
        generation,
        safe_mode,
        failure,
        runtime_milliseconds,
        detail,
    );
    let _ = fs::write(&path, appended(&existing, &entry));
}
