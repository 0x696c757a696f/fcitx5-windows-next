#![forbid(unsafe_code)]

//! Time from a key to its candidates on screen, through the real engine and candidate window.

use super::*;

/// Pause after a key, so each frame is shown before the next key replaces it.
const KEY_PAUSE: Duration = Duration::from_millis(30);
/// The candidate window must show at least this share of the typed letters' frames.
const MINIMUM_SHOWN_PERCENT: usize = 80;
/// Half of the letters must be on screen within one 60 Hz frame of the key. GitHub's runners
/// measured 4.0 ms for pinyin and 2.1 ms for Rime (2026-12-25), so this catches a regression of
/// several times, not runner noise.
const MEDIAN_BUDGET_US: u64 = 16_000;

fn wall_clock_microseconds() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|now| now.as_micros() as u64)
        .map_err(|error| format!("system clock before Unix epoch: {error}"))
}

struct CandidateWindow {
    child: Child,
    frame_times: PathBuf,
}

impl CandidateWindow {
    fn start(engine_path: &Path) -> Result<Self, String> {
        use std::os::windows::process::CommandExt;
        let ui = engine_path
            .parent()
            .map(|directory| directory.join("fcitx5-ui.exe"))
            .ok_or("engine parent directory unavailable")?;
        let frame_times = env::temp_dir().join(format!(
            "fcitx5-frame-times-{}-{}.txt",
            std::process::id(),
            wall_clock_microseconds()?
        ));
        let child = Command::new(&ui)
            .arg("--parent-pid")
            .arg(std::process::id().to_string())
            .env("FCITX5_TEST_FRAME_TIMES", &frame_times)
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|error| format!("candidate window spawn failed: {error}"))?;
        Ok(Self { child, frame_times })
    }

    /// Stops the window and returns when each revision's frame was shown.
    fn finish(mut self) -> HashMap<u64, u64> {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let recorded = std::fs::read_to_string(&self.frame_times).unwrap_or_default();
        let _ = std::fs::remove_file(&self.frame_times);
        recorded
            .lines()
            .filter_map(|line| {
                let (revision, shown) = line.split_once(' ')?;
                Some((revision.parse().ok()?, shown.parse().ok()?))
            })
            .collect()
    }
}

/// Types words at a steady pace with the candidate window running and prints how long a
/// letter's candidates took to reach the screen: key sent, engine answer, presentation pipe,
/// layout, paint, and the layered window update.
pub(super) fn run_frame_latency(
    client: &mut EngineClient,
    engine_path: &Path,
    scenario: &str,
) -> Result<(), String> {
    const WORDS: [&str; 12] = [
        "jintian", "tianqi", "zhende", "henhao", "women", "gongyuan", "sanbu", "ranhou", "huijia",
        "shurufa", "xingneng", "chengxu",
    ];
    let context = 0x4652_414D_4554_494D_u64;
    let window = CandidateWindow::start(engine_path)?;
    client.set_caret(400, 400, 24, 96);
    let mut sent_at: HashMap<u64, u64> = HashMap::new();
    let mut answers = Vec::new();
    // The first round starts the window's pipe, fonts and theme; it is not counted.
    let mut typed = Ok(());
    'rounds: for round in 0..3 {
        for word in WORDS {
            for letter in word.bytes() {
                let sent = wall_clock_microseconds()?;
                let pressed = Instant::now();
                let Some(outcome) =
                    client.process_key(context, u32::from(letter.to_ascii_uppercase()), 0, 0)
                else {
                    typed = Err(format!("frame latency: no answer while typing {word}"));
                    break 'rounds;
                };
                if round > 0 {
                    answers.push(pressed.elapsed().as_micros() as u64);
                    sent_at.insert(outcome.revision, sent);
                }
                std::thread::sleep(KEY_PAUSE);
            }
            let committed = client.process_key(context, VK_SPACE, 0, 0);
            if committed.is_some_and(|committed| !committed.preedit.is_empty()) {
                let _ = client.process_key(context, VK_ESCAPE, 0, 0);
            }
            std::thread::sleep(KEY_PAUSE);
        }
    }
    client.clear_caret();
    let shown_at = window.finish();
    typed?;

    let mut frames: Vec<u64> = sent_at
        .iter()
        .filter_map(|(revision, sent)| shown_at.get(revision)?.checked_sub(*sent))
        .collect();
    if frames.len() * 100 < sent_at.len() * MINIMUM_SHOWN_PERCENT {
        return Err(format!(
            "the candidate window showed {} of {} typed letters ({} frames recorded)",
            frames.len(),
            sent_at.len(),
            shown_at.len()
        ));
    }
    frames.sort_unstable();
    answers.sort_unstable();
    let at = |values: &[u64], percent: usize| {
        values[(values.len() * percent / 100).min(values.len() - 1)]
    };
    println!(
        "frame-latency scenario={scenario} frames={} key-to-screen-p50-us={} p95-us={} p99-us={} max-us={} engine-answer-p50-us={} p95-us={}",
        frames.len(),
        at(&frames, 50),
        at(&frames, 95),
        at(&frames, 99),
        at(&frames, 100),
        at(&answers, 50),
        at(&answers, 95),
    );
    if at(&frames, 50) > MEDIAN_BUDGET_US {
        return Err(format!(
            "half of the letters took more than {MEDIAN_BUDGET_US} us to reach the screen"
        ));
    }
    Ok(())
}
