#![forbid(unsafe_code)]

//! Random typing and key repeat.

use super::*;

pub(super) fn run_typing_fuzz_reconnect(
    identity: &CurrentUserRuntimeIdentity,
    engine_path: &Path,
) -> Result<(), String> {
    let reconnect_context = 0x4242_4242_u64;
    {
        let mut abandoned = connect_engine(identity, engine_path)?;
        let h = abandoned
            .process_key(reconnect_context, b'H' as u32, 0, 0)
            .ok_or("disconnect recovery setup transport failed")?;
        if h.preedit != b"h" {
            return Err("disconnect recovery setup failed".to_owned());
        }
        // Drop: the pipe closes, the engine keeps the context alive.
    }
    let mut recovered = connect_engine(identity, engine_path)?;
    let n = recovered
        .process_key(reconnect_context, b'N' as u32, 0, 0)
        .ok_or("same-epoch reconnect transport failed")?;
    if n.preedit != b"n" {
        return Err(format!(
            "same-epoch reconnect retained stale composition: {}",
            utf8(&n.preedit)
        ));
    }
    recovered.close();
    Ok(())
}

/// Minimal reproducible MT19937-64 (matches std::mt19937_64 so the typing-fuzz
/// key stream is byte-identical to the C++ corpus).
pub(super) struct Mt19937_64 {
    pub(super) state: [u64; 312],
    pub(super) index: usize,
}

impl Mt19937_64 {
    pub(super) fn new(seed: u64) -> Self {
        let mut state = [0_u64; 312];
        state[0] = seed;
        for i in 1..312 {
            state[i] = 6_364_136_223_846_793_005_u64
                .wrapping_mul(state[i - 1] ^ (state[i - 1] >> 62))
                + i as u64;
        }
        Mt19937_64 { state, index: 312 }
    }

    pub(super) fn next_u64(&mut self) -> u64 {
        const LOWER_MASK: u64 = (1 << 31) - 1;
        const UPPER_MASK: u64 = !LOWER_MASK;
        if self.index >= 312 {
            for i in 0..312 {
                let y = (self.state[i] & UPPER_MASK) | (self.state[(i + 1) % 312] & LOWER_MASK);
                let x = (self.state[(i + 397) % 312] ^ (y >> 1))
                    ^ if y & 1 != 0 { 0xB502_6F5A_A966_19E9 } else { 0 };
                self.state[i] = x;
            }
            self.index = 0;
        }
        let mut y = self.state[self.index];
        self.index += 1;
        y ^= (y >> 29) & 0x5555_5555_5555_5555;
        y ^= (y << 17) & 0x71D6_7FFF_ED60_0600;
        y ^= (y << 37) & 0xFFF7_EEE0_0000_0000;
        y ^= y >> 43;
        y
    }
}

pub(super) fn run_typing_fuzz(client: &mut EngineClient) -> Result<(), String> {
    const COMMON_KEYS: [u32; 48] = [
        b'A' as u32,
        b'B' as u32,
        b'C' as u32,
        b'D' as u32,
        b'E' as u32,
        b'F' as u32,
        b'G' as u32,
        b'H' as u32,
        b'I' as u32,
        b'J' as u32,
        b'K' as u32,
        b'L' as u32,
        b'M' as u32,
        b'N' as u32,
        b'O' as u32,
        b'P' as u32,
        b'Q' as u32,
        b'R' as u32,
        b'S' as u32,
        b'T' as u32,
        b'U' as u32,
        b'V' as u32,
        b'W' as u32,
        b'X' as u32,
        b'Y' as u32,
        b'Z' as u32,
        b'0' as u32,
        b'1' as u32,
        b'2' as u32,
        b'3' as u32,
        b'4' as u32,
        b'5' as u32,
        b'6' as u32,
        b'7' as u32,
        b'8' as u32,
        b'9' as u32,
        VK_SPACE,
        VK_BACK,
        VK_RETURN,
        VK_ESCAPE,
        VK_LEFT,
        VK_RIGHT,
        VK_UP,
        VK_DOWN,
        VK_PRIOR,
        VK_NEXT,
        0,
        u32::MAX,
    ];
    const LONG_STRING_ROUNDS: u32 = 300;
    const LONG_STRING_CONTEXT: u64 = 0x4841_4841;
    const LONG_STRING_KEYS: [u32; 3] = [b'H' as u32, b'A' as u32, VK_SPACE];
    let mut latencies = Vec::with_capacity(LONG_STRING_ROUNDS as usize * 3);
    for round in 0..LONG_STRING_ROUNDS {
        let mut outcome = None;
        for &key in &LONG_STRING_KEYS {
            let start = Instant::now();
            let current = client
                .process_key(LONG_STRING_CONTEXT, key, 0, 0)
                .ok_or_else(|| {
                    format!("continuous ha typing smoke failed at round {round} key=0x{key:x}")
                })?;
            latencies.push(start.elapsed().as_micros() as i64);
            outcome = Some(current);
        }
        let round_end = outcome.expect("three keys per round");
        if round_end.commit.is_empty() || !round_end.preedit.is_empty() {
            return Err(format!(
                "continuous ha typing did not commit cleanly at round {round}"
            ));
        }
    }
    // Per key position (letter, letter, space): shows which step of a syllable is slow.
    for (position, name) in ["first-letter", "second-letter", "commit"]
        .iter()
        .enumerate()
    {
        let mut samples: Vec<i64> = latencies
            .iter()
            .skip(position)
            .step_by(3)
            .copied()
            .collect();
        samples.sort_unstable();
        let at = |value: usize| samples[(samples.len() - 1) * value / 100];
        println!(
            "continuous-typing-{name} p50-us={} p99-us={} max-us={}",
            at(50),
            at(99),
            samples[samples.len() - 1]
        );
    }
    latencies.sort_unstable();
    let percentile = |value: usize| -> i64 { latencies[(latencies.len() - 1) * value / 100] };
    println!(
        "continuous-typing-rounds={} keys={} p50-us={} p95-us={} p99-us={} max-us={}",
        LONG_STRING_ROUNDS,
        LONG_STRING_ROUNDS * 3,
        percentile(50),
        percentile(95),
        percentile(99),
        latencies[latencies.len() - 1]
    );
    // docs/requirements.md: a key round trip stays under one 60 Hz frame at the 99th percentile.
    const KEY_ROUND_TRIP_P99_BUDGET_US: i64 = 16_000;
    if percentile(99) > KEY_ROUND_TRIP_P99_BUDGET_US {
        return Err(format!(
            "key round trip p99 is {} us, over the {KEY_ROUND_TRIP_P99_BUDGET_US} us budget",
            percentile(99)
        ));
    }

    const ITERATIONS: u32 = 4_000;
    const CONTEXT_BASE: u64 = 0xF022_0000;
    let mut random = Mt19937_64::new(0x4657_5F54_5950_494E);
    let mut active_contexts: HashMap<u64, bool> = HashMap::new();
    let mut recovered_failures = 0_u32;
    let fuzz_start = Instant::now();
    for index in 0..ITERATIONS {
        let context = CONTEXT_BASE + (random.next_u64() % 16);
        let active = active_contexts.get(&context).copied().unwrap_or(false);
        let reachable = if active { COMMON_KEYS.len() - 2 } else { 36 };
        let key = COMMON_KEYS[(random.next_u64() as usize) % reachable];
        let flags = if random.next_u64() & 1 == 0 {
            0
        } else {
            KEY_FLAG_SHIFT
        };
        let outcome = client.process_key(context, key, flags, 0);
        let Some(outcome) = outcome else {
            recovered_failures += 1;
            active_contexts.clear();
            let recovery_context = CONTEXT_BASE + 100;
            let recovered = client
                .process_key(recovery_context, b'N' as u32, 0, 0)
                .ok_or_else(|| {
                    format!("typing fuzz did not recover after transport failure at {index} key=0x{key:x}")
                })?;
            if recovered.preedit != b"n" {
                return Err(format!(
                    "typing fuzz did not recover after transport failure at {index}"
                ));
            }
            active_contexts.insert(recovery_context, true);
            continue;
        };
        if outcome.preedit.len() > MAX_PREEDIT_UTF8
            || outcome.commit.len() > MAX_COMMIT_UTF8
            || outcome.candidates.len() > MAX_CANDIDATES
            || outcome.candidate_visibility > 2
            || (outcome.selected_candidate != u32::MAX
                && outcome.selected_candidate as usize >= outcome.candidates.len())
        {
            return Err(format!(
                "typing fuzz response invariant failed at iteration {index}"
            ));
        }
        active_contexts.insert(
            context,
            !outcome.preedit.is_empty() || !outcome.candidates.is_empty(),
        );
        if index % 64 == 63 {
            for cleanup in 0..16 {
                client
                    .process_key(CONTEXT_BASE + cleanup, VK_ESCAPE, 0, 0)
                    .ok_or("typing fuzz context cleanup failed")?;
                active_contexts.insert(CONTEXT_BASE + cleanup, false);
            }
        }
    }
    if recovered_failures > ITERATIONS / 100 {
        return Err(format!(
            "typing fuzz transport failure rate exceeded 1%: {recovered_failures}/{ITERATIONS}"
        ));
    }
    println!(
        "typing-fuzz-seed=0x46575f545950494e iterations={ITERATIONS} recovered-failures={recovered_failures} elapsed-ms={}",
        fuzz_start.elapsed().as_millis()
    );
    Ok(())
}

pub(super) fn run_key_repeat(client: &mut EngineClient) -> Result<u64, String> {
    let repeat_context = 0x1618_0339_u64;
    const REPEAT_COUNT: u32 = 120;
    const REPEAT_PERIOD: Duration = Duration::from_micros(16_667);
    let repeat_start = Instant::now();
    let mut deadline = repeat_start;
    let mut last_epoch = 0_u64;
    for index in 0..REPEAT_COUNT {
        deadline += REPEAT_PERIOD;
        let key = if index & 1 == 0 { b'N' as u32 } else { VK_BACK };
        let outcome = client
            .process_key(repeat_context, key, 0, 0)
            .ok_or_else(|| format!("60 Hz key-repeat request failed at {index}"))?;
        if !outcome.handled {
            return Err(format!("60 Hz key-repeat not handled at {index}"));
        }
        last_epoch = outcome.engine_epoch;
        let now = Instant::now();
        if now < deadline {
            std::thread::sleep(deadline - now);
        }
    }
    let repeat_elapsed = repeat_start.elapsed();
    let budget = REPEAT_PERIOD * REPEAT_COUNT + Duration::from_millis(750);
    if repeat_elapsed > budget {
        return Err(format!(
            "60 Hz key-repeat accumulated backlog elapsed-ms={}",
            repeat_elapsed.as_millis()
        ));
    }
    println!(
        "key-repeat-count={REPEAT_COUNT} elapsed-ms={}",
        repeat_elapsed.as_millis()
    );
    Ok(last_epoch)
}

/// What typing cost the engine.
pub(super) struct TypingCost {
    pub(super) processor_microseconds_per_key: u64,
    /// Private memory at the end over what it was after the first round.
    pub(super) memory_growth_bytes: u64,
}

/// Types twenty words at full speed, `rounds` times, and prints what a key
/// costs the engine in processor time, which is what a fast typist pays for.
pub(super) fn run_typing_cost(
    client: &mut EngineClient,
    engine_process_id: u32,
    scenario: &str,
    rounds: u32,
) -> Result<TypingCost, String> {
    const WORDS: [&str; 20] = [
        "jintian", "tianqi", "zhende", "henhao", "women", "yiqi", "qu", "gongyuan", "sanbu",
        "ranhou", "huijia", "chifan", "shurufa", "ceshi", "xingneng", "youhua", "zhongguo",
        "renmin", "diannao", "chengxu",
    ];
    let context = 0x4350_5543_4F53_5400_u64;
    let cpu = || {
        process_cpu_time_100ns(engine_process_id)
            .map(|(kernel, user)| (kernel + user) / 10)
            .ok_or("engine processor time is unavailable")
    };
    let memory = || process_private_usage_bytes(engine_process_id).unwrap_or(0);
    let mut type_round = |letters: &mut Vec<u64>| -> Result<(), String> {
        for word in WORDS {
            for letter in word.bytes() {
                let pressed = Instant::now();
                client
                    .process_key(context, u32::from(letter.to_ascii_uppercase()), 0, 0)
                    .ok_or_else(|| format!("typing cost: no answer while typing {word}"))?;
                letters.push(pressed.elapsed().as_micros() as u64);
            }
            let committed = client
                .process_key(context, VK_SPACE, 0, 0)
                .ok_or_else(|| format!("typing cost: no answer committing {word}"))?;
            letters.push(0);
            if !committed.preedit.is_empty() {
                client
                    .process_key(context, VK_ESCAPE, 0, 0)
                    .ok_or("typing cost: no answer to Escape")?;
            }
        }
        Ok(())
    };
    // The first round loads what typing needs; it is not counted.
    type_round(&mut Vec::new())?;
    let memory_before = memory();
    let before = cpu()?;
    let started = Instant::now();
    // A letter's answer time; the committing key is counted with zero.
    let mut answers = Vec::new();
    for _ in 0..rounds {
        type_round(&mut answers)?;
    }
    let keys = answers.len() as u64;
    let wall = started.elapsed().as_micros() as u64;
    let cost = TypingCost {
        processor_microseconds_per_key: cpu()?.saturating_sub(before) / keys,
        memory_growth_bytes: memory().saturating_sub(memory_before),
    };
    answers.retain(|answer| *answer > 0);
    answers.sort_unstable();
    let at = |percent: usize| answers[(answers.len() * percent / 100).min(answers.len() - 1)];
    let slow: u64 = answers.iter().filter(|answer| **answer > 4 * at(50)).sum();
    println!(
        "typing-cost scenario={scenario} keys={keys} engine-cpu-us-per-key={} wall-us-per-key={} memory-growth-kib={} letter-p50-us={} p90-us={} p99-us={} max-us={} slow-letters-share-percent={}",
        cost.processor_microseconds_per_key,
        wall / keys,
        cost.memory_growth_bytes / 1024,
        at(50),
        at(90),
        at(99),
        answers[answers.len() - 1],
        slow * 100 / answers.iter().sum::<u64>().max(1)
    );
    Ok(cost)
}

/// The packaged Rime scheme, typed fast for thousands of keys: a key stays
/// cheap and memory stays where it was. The scheme's own script asks Lua to
/// collect on every key, which once cost several milliseconds a key.
///
/// `budgeted` is off for the comparison run whose profile leaves the scheme's
/// scripts out: its line only shows what share of a key the scripts are.
pub(super) fn run_rime_typing_cost_main(engine_path: &Path, budgeted: bool) -> Result<(), String> {
    const PROCESSOR_BUDGET_US: u64 = 6_000;
    const MEMORY_GROWTH_BUDGET_BYTES: u64 = 40 * 1024 * 1024;
    let identity = identity_security()?;
    let mut process = start_and_settle(engine_path, 1, false, 0, None, true)?;
    let mut client = connect_engine(&identity, engine_path)?;
    let cost = run_typing_cost(
        &mut client,
        process.child.id(),
        if budgeted {
            "packaged-rime"
        } else {
            "packaged-rime-without-scripts"
        },
        30,
    );
    client.close();
    if !process.stop_and_wait(Duration::from_secs(5)) && cost.is_ok() {
        return Err("real engine did not stop after the typing cost check".to_owned());
    }
    let cost = cost?;
    if !budgeted {
        return Ok(());
    }
    if cost.processor_microseconds_per_key > PROCESSOR_BUDGET_US {
        return Err(format!(
            "a key costs the engine {} us of processor time, over {PROCESSOR_BUDGET_US} us",
            cost.processor_microseconds_per_key
        ));
    }
    if cost.memory_growth_bytes > MEMORY_GROWTH_BUDGET_BYTES {
        return Err(format!(
            "typing grew the engine by {} KiB, over {} KiB",
            cost.memory_growth_bytes / 1024,
            MEMORY_GROWTH_BUDGET_BYTES / 1024
        ));
    }
    Ok(())
}
