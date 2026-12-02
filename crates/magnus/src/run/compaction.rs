//! Compaction: a long run's older tool results leave its context.
//!
//! Every model call resends the whole run, so a result read early (a mail,
//! a page, a list) was paid for again at every later step: an hour of
//! unsubscribing cost 5% of a week's plan. Once a run's results pass
//! `COMPACT_AFTER_RESULT_BYTES`, those older than its newest
//! `KEEP_WHOLE_RESULT_STEPS` replies keep only their start, and say how much
//! left. The call that made one is still there, so the model can make it
//! again. The line moves in blocks of `COMPACT_BLOCK_STEPS` replies, so
//! between moves the context only grows at its end and the provider's cache
//! keeps reading it (C1). A short run is never compacted.

/// A run's tool results, in bytes as the model reads them, past which its older ones are compacted.
pub(crate) const COMPACT_AFTER_RESULT_BYTES: usize = 48_000;
/// How many of the newest replies keep their results whole.
pub(crate) const KEEP_WHOLE_RESULT_STEPS: usize = 4;
/// How many replies the compaction line moves by at once.
pub(crate) const COMPACT_BLOCK_STEPS: usize = 4;
/// How much of a compacted result stays, in bytes.
pub(crate) const COMPACTED_RESULT_BYTES: usize = 1_500;
/// What a compacted result's note adds, in bytes at most: a result this much
/// over the kept start is left whole, as compacting it would save nothing.
const NOTE_BYTES: usize = 160;

/// The replies before this one have their results compacted: none while
/// the run's results together are short, and the line moves in blocks.
pub(crate) fn compacted_before(result_bytes: usize, replies: usize) -> usize {
    if result_bytes <= COMPACT_AFTER_RESULT_BYTES || replies <= KEEP_WHOLE_RESULT_STEPS {
        return 0;
    }
    (replies - KEEP_WHOLE_RESULT_STEPS) / COMPACT_BLOCK_STEPS * COMPACT_BLOCK_STEPS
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
        assert_eq!(compacted_before(COMPACT_AFTER_RESULT_BYTES, 200), 0);
        assert_eq!(compacted_before(10 * COMPACT_AFTER_RESULT_BYTES, KEEP_WHOLE_RESULT_STEPS), 0);
    }

    /// The line moves only in blocks and never back: between moves the
    /// context grows only at its end.
    #[test]
    fn the_line_moves_in_blocks_and_keeps_the_newest_whole() {
        let mut last = 0;
        let mut moves = 0;
        for replies in 0..100 {
            let at = compacted_before(COMPACT_AFTER_RESULT_BYTES + 1, replies);
            assert!(at >= last, "the line moved back at {replies}");
            assert_eq!(at % COMPACT_BLOCK_STEPS, 0);
            assert!(replies < KEEP_WHOLE_RESULT_STEPS || at <= replies - KEEP_WHOLE_RESULT_STEPS, "a newest reply was compacted at {replies}");
            if at != last {
                moves += 1;
            }
            last = at;
        }
        assert!(moves <= 100 / COMPACT_BLOCK_STEPS, "{moves} moves");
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
