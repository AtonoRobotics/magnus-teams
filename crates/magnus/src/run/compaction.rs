//! Compaction: a long run's older tool results leave its context.
//!
//! Every model call resends the whole run, so a result read early (a mail,
//! a page, a list) was paid for again at every later step: an hour of
//! unsubscribing cost 5% of a week's plan. Once the results the model reads
//! whole pass `COMPACT_AFTER_RESULT_BYTES`, those older than the newest
//! `KEEP_WHOLE_RESULT_STEPS` replies keep only their start, and say how much
//! left. The call that made one is still there, so the model can make it
//! again. A short run is never compacted.
//!
//! Each move of the line changes the context where it moves, and the
//! provider reads everything after that point again, uncached: in
//! production a move every 4 replies cost 40-60k uncached tokens each time,
//! more than it saved. So the line moves rarely and far: only once that
//! much has built up again past it, and then to the newest replies. Between
//! moves the context only grows at its end (C1). The line is worked out
//! from the run's own results, the same at every call.

/// The bytes of whole results, past the line, that move it.
pub(crate) const COMPACT_AFTER_RESULT_BYTES: usize = 128_000;
/// How many of the newest replies keep their results whole.
pub(crate) const KEEP_WHOLE_RESULT_STEPS: usize = 4;
/// How much of a compacted result stays, in bytes.
pub(crate) const COMPACTED_RESULT_BYTES: usize = 1_500;
/// What a compacted result's note adds, in bytes at most: a result this much
/// over the kept start is left whole, as compacting it would save nothing.
const NOTE_BYTES: usize = 160;

/// How many of a run's replies have their results compacted, given each
/// reply's result bytes as the model reads them, oldest first.
pub(crate) fn compacted_before(reply_result_bytes: &[usize]) -> usize {
    let mut line = 0;
    let mut whole = 0;
    for (i, bytes) in reply_result_bytes.iter().enumerate() {
        whole += bytes;
        let replies = i + 1;
        if whole > COMPACT_AFTER_RESULT_BYTES && replies > line + KEEP_WHOLE_RESULT_STEPS {
            let to = replies - KEEP_WHOLE_RESULT_STEPS;
            whole -= reply_result_bytes[line..to].iter().sum::<usize>();
            line = to;
        }
    }
    line
}

/// An older result as the model reads it: its start, and how much is gone.
pub(crate) fn compact(text: &str) -> String {
    if text.len() <= COMPACTED_RESULT_BYTES + NOTE_BYTES {
        return text.to_string();
    }
    let mut head = COMPACTED_RESULT_BYTES;
    while !text.is_char_boundary(head) {
        head -= 1;
    }
    format!("{}\n[The other {} bytes of this result have left your context. Make the call again to read them.]", &text[..head], text.len() - head)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_run_keeps_every_result() {
        assert_eq!(compacted_before(&[COMPACT_AFTER_RESULT_BYTES / 4; 4]), 0);
        assert_eq!(compacted_before(&[10 * COMPACT_AFTER_RESULT_BYTES; KEEP_WHOLE_RESULT_STEPS]), 0);
    }

    /// Production, 2026-12-02: the line moved every 4 replies, and every
    /// move made the provider read 40-60k tokens again uncached.
    #[test]
    fn the_line_moves_rarely_and_keeps_the_newest_whole() {
        const READ: usize = 10_000;
        const REPLIES: usize = 100;
        let mut last = 0;
        let mut moves = 0;
        for replies in 0..=REPLIES {
            let at = compacted_before(&vec![READ; replies]);
            assert!(at >= last, "the line moved back at {replies}");
            assert!(replies < KEEP_WHOLE_RESULT_STEPS || at <= replies - KEEP_WHOLE_RESULT_STEPS, "a newest reply was compacted at {replies}");
            if at != last {
                moves += 1;
            }
            last = at;
        }
        assert!(last > 0, "a long run was never compacted");
        assert!(moves <= REPLIES * READ / (COMPACT_AFTER_RESULT_BYTES - KEEP_WHOLE_RESULT_STEPS * READ), "{moves} moves");
    }

    #[test]
    fn an_old_result_keeps_its_start_and_says_what_left() {
        let mail = format!("From: shop@example.com\nSubject: Sale\n\n{}", "é".repeat(8_000));
        let c = compact(&mail);
        assert!(c.starts_with("From: shop@example.com\nSubject: Sale"));
        assert!(c.len() <= COMPACTED_RESULT_BYTES + NOTE_BYTES, "{} bytes", c.len());
        assert!(c.contains(&format!("other {} bytes", mail.len() - (c.find("\n[The other").unwrap_or(0)))), "the note does not say how much left");
        let short = "a".repeat(COMPACTED_RESULT_BYTES + 10);
        assert_eq!(compact(&short), short, "a result barely over was cut for nothing");
    }
}
