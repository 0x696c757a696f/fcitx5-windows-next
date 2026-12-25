#![forbid(unsafe_code)]

//! A short record of engine starts that failed, beside the launcher's state file.
//!
//! An engine that exits by itself leaves no trace in any Windows log, so without this the only
//! thing known afterwards is that Safe Mode began. Nothing is written while starts succeed.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const FILE_NAME: &str = "engine-start-failures.log";
/// The file is cut back to its newest lines once it passes this size.
const MAXIMUM_BYTES: usize = 16 * 1024;
/// How much of the engine's error stream is kept in memory, and how many of its last lines
/// go under a failed start.
const LAST_BYTES: usize = 4 * 1024;
const LAST_LINES: usize = 16;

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

/// The last lines the engine wrote before it ended, each cut to a readable length and set in
/// under the entry they belong to.
pub(super) fn indented(last_words: &str) -> Vec<String> {
    let lines: Vec<&str> = last_words
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .collect();
    lines[lines.len().saturating_sub(LAST_LINES)..]
        .iter()
        .map(|line| {
            let line: String = line
                .chars()
                .map(|character| {
                    if character.is_control() {
                        ' '
                    } else {
                        character
                    }
                })
                .take(300)
                .collect();
            format!("  {line}")
        })
        .collect()
}

/// What the engine last wrote to its error stream, kept in memory only: nothing reaches the
/// disk unless the start fails.
#[derive(Clone, Default)]
pub(super) struct LastWords(Arc<Mutex<Vec<u8>>>);

impl LastWords {
    /// Reads `stream` to its end on a thread of its own, keeping the newest bytes. The thread
    /// sleeps in the read while the engine is quiet and ends with the engine.
    pub(super) fn follow(stream: impl Read + Send + 'static) -> Self {
        let words = Self::default();
        let kept = words.clone();
        let _ = std::thread::Builder::new()
            .name("engine-last-words".to_owned())
            .spawn(move || {
                let mut stream = stream;
                let mut buffer = [0_u8; 1024];
                while let Ok(read @ 1..) = stream.read(&mut buffer) {
                    kept.push(&buffer[..read]);
                }
            });
        words
    }

    pub(super) fn push(&self, bytes: &[u8]) {
        let Ok(mut kept) = self.0.lock() else {
            return;
        };
        kept.extend_from_slice(bytes);
        if kept.len() > LAST_BYTES {
            let surplus = kept.len() - LAST_BYTES;
            kept.drain(..surplus);
        }
    }

    pub(super) fn text(&self) -> String {
        self.0
            .lock()
            .map(|kept| String::from_utf8_lossy(&kept).into_owned())
            .unwrap_or_default()
    }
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
    last_words: &str,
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
    let mut text = appended(&existing, &entry);
    for words in indented(last_words) {
        text = appended(&text, &words);
    }
    let _ = fs::write(&path, text);
}
