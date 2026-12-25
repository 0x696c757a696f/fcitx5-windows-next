#![forbid(unsafe_code)]

//! When each frame reached the screen, for the latency measurement of the real-engine tests.
//!
//! Off unless `FCITX5_TEST_FRAME_TIMES` names a file. A record is a frame's revision and the
//! wall-clock time it was shown: nothing of what was typed. Records wait in memory and are
//! written when the window hides, so the measured frames do no file access.

use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Frames kept between two flushes; a composition shows far fewer.
const MAX_PENDING_FRAMES: usize = 1024;

pub(super) struct FrameTimes {
    path: PathBuf,
    pending: Vec<(u64, u64)>,
}

impl FrameTimes {
    pub(super) fn from_environment() -> Option<Self> {
        let path = std::env::var_os("FCITX5_TEST_FRAME_TIMES").filter(|path| !path.is_empty())?;
        Some(Self {
            path: PathBuf::from(path),
            pending: Vec::with_capacity(MAX_PENDING_FRAMES),
        })
    }

    /// Notes that the frame of `revision` is on screen now.
    pub(super) fn shown(&mut self, revision: u64) {
        if self.pending.len() == MAX_PENDING_FRAMES {
            return;
        }
        if let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) {
            self.pending.push((revision, now.as_micros() as u64));
        }
    }

    /// Appends the waiting records to the file, one `revision microseconds` line each.
    pub(super) fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let mut lines = String::with_capacity(self.pending.len() * 32);
        for (revision, shown) in self.pending.drain(..) {
            lines.push_str(&format!("{revision} {shown}\n"));
        }
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            let _ = file.write_all(lines.as_bytes());
        }
    }
}
