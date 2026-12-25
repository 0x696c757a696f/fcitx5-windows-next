#![forbid(unsafe_code)]

//! The candidate window's page arrows, sent the way the window sends them.

use super::*;

/// Low byte of the candidate id that turns to the previous page, and to the next.
const PREVIOUS_PAGE: u64 = 0xfe;
const NEXT_PAGE: u64 = 0xff;

fn turn_page(
    client: &mut EngineClient,
    context: u64,
    composition_id: u64,
    code: u64,
    step: &str,
) -> Result<KeyOutcome, String> {
    if !client.select_candidate(context, (composition_id << 8) | code) {
        return Err(format!("the engine refused the {step} page arrow"));
    }
    let polled = client
        .poll_state(context)
        .ok_or(format!("no state followed the {step} page arrow"))?;
    if !polled.commit.is_empty() || polled.candidates.is_empty() {
        return Err(format!(
            "the {step} page arrow left commit={} candidates={}",
            utf8(&polled.commit),
            polled.candidates.len()
        ));
    }
    Ok(polled)
}

/// Types a syllable with several pages of candidates, turns forward and back with the arrows,
/// and checks that the composition survives and the pages are the ones the keys would show.
///
/// `page_local` says the input method sends one page at a time (Rime); otherwise the whole
/// list arrives and only the page number moves (pinyin).
pub(super) fn run_page_arrows(client: &mut EngineClient, page_local: bool) -> Result<(), String> {
    let context = 0x5041_4745_4152_524F_u64;
    let mut typed = None;
    for key in [b'S' as u32, b'H' as u32, b'I' as u32] {
        typed = client.process_key(context, key, 0, 0);
    }
    let typed = typed.ok_or("page arrow typing transport failed")?;
    let first_text = typed
        .candidates
        .first()
        .map(|candidate| candidate.text_utf8.clone())
        .ok_or("page arrow typing gave no candidates")?;
    if typed.candidate_page != 0 {
        return Err(format!(
            "a fresh list starts on page {}",
            typed.candidate_page
        ));
    }
    if page_local && typed.candidate_total as usize <= typed.candidates.len() {
        return Err(format!(
            "a page with more behind it must say so: total={} shown={}",
            typed.candidate_total,
            typed.candidates.len()
        ));
    }

    let next = turn_page(client, context, typed.composition_id, NEXT_PAGE, "next")?;
    if next.preedit != typed.preedit || next.candidate_page == 0 {
        return Err(format!(
            "the next page arrow gave page={} preedit={}",
            next.candidate_page,
            utf8(&next.preedit)
        ));
    }
    if page_local && next.candidates[0].text_utf8 == first_text {
        return Err("the next page arrow showed the first page again".to_owned());
    }

    let back = turn_page(
        client,
        context,
        next.composition_id,
        PREVIOUS_PAGE,
        "previous",
    )?;
    if back.preedit != typed.preedit
        || back.candidate_page != 0
        || back.candidates[0].text_utf8 != first_text
    {
        return Err(format!(
            "the previous page arrow gave page={} first={} instead of the first page",
            back.candidate_page,
            utf8(&back.candidates[0].text_utf8)
        ));
    }

    // There is no page before the first: the arrow is refused and nothing changes.
    if client.select_candidate(context, (back.composition_id << 8) | PREVIOUS_PAGE) {
        return Err("the engine turned back from the first page".to_owned());
    }
    let cleared = client
        .process_key(context, VK_ESCAPE, 0, 0)
        .ok_or("page arrow cleanup transport failed")?;
    if !cleared.preedit.is_empty() {
        return Err("Escape did not clear the page arrow composition".to_owned());
    }
    println!("page-arrows page-local={page_local} ok");
    Ok(())
}
