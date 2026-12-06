//! What one answer from `magnus-local`, the agent on the person's own
//! computer, may carry to Magnus. Both sides read these limits, so the
//! machine never sends what the server would have to cut.
//!
//! An answer is words, then, for an action that looks at the screen or the
//! camera, [`IMAGE`] and the picture's base64.

/// Put between an answer's words and its picture's base64.
pub const IMAGE: &str = "IMAGE:";
/// The most one picture may be, before base64.
pub const MAX_IMAGE_BYTES: usize = 384 * 1024;
/// The most one picture's base64 may be.
pub const MAX_IMAGE_B64_BYTES: usize = MAX_IMAGE_BYTES.div_ceil(3) * 4;
/// The most an answer's words may be. Past it they are cut, and say so.
pub const MAX_TEXT_BYTES: usize = 512 * 1024;
/// Room in a body for the job's id and the JSON around the answer.
const ENVELOPE_BYTES: usize = 64 * 1024;
/// JSON writes a control character as six bytes (`\u0001`).
const JSON_ESCAPE_WIDTH: usize = 6;
/// The most one answer's body may be: words at their widest once escaped,
/// and a picture.
pub const MAX_ANSWER_BODY_BYTES: usize = JSON_ESCAPE_WIDTH * MAX_TEXT_BYTES + MAX_IMAGE_B64_BYTES + ENVELOPE_BYTES;

/// The job that hands the person a file Magnus made on their computer: the
/// file's whole bytes as base64, never cut and never read as text.
pub const DOWNLOAD_OP: &str = "download";
/// The most a downloaded file may be: its base64 fills one answer's body.
pub const MAX_DOWNLOAD_BYTES: usize = (MAX_ANSWER_BODY_BYTES - ENVELOPE_BYTES) / 4 * 3;
/// How a refused download begins when the file is over [`MAX_DOWNLOAD_BYTES`].
pub const TOO_LARGE: &str = "too large to download:";

// A whole picture fits its base64 limit, and an answer its body; so does a
// whole download.
const _: () = assert!(MAX_IMAGE_B64_BYTES >= MAX_IMAGE_BYTES * 4 / 3);
const _: () = assert!(MAX_ANSWER_BODY_BYTES > MAX_TEXT_BYTES + MAX_IMAGE_B64_BYTES);
const _: () = assert!(MAX_DOWNLOAD_BYTES.div_ceil(3) * 4 + ENVELOPE_BYTES <= MAX_ANSWER_BODY_BYTES);

/// An answer's words and, after the last [`IMAGE`], its picture's base64
/// (which never holds a colon).
pub fn split(answer: &str) -> (&str, Option<&str>) {
    match answer.rsplit_once(IMAGE) {
        Some((words, image)) => (words, Some(image)),
        None => (answer, None),
    }
}

/// Words within [`MAX_TEXT_BYTES`]. Cut words end by saying they were cut,
/// and how much there was.
pub fn cut(words: &str) -> String {
    if words.len() <= MAX_TEXT_BYTES {
        return words.to_string();
    }
    let mut end = MAX_TEXT_BYTES;
    while !words.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n[cut here: the whole was {} bytes, and only the first {end} are shown]", &words[..end], words.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_within_the_limit_are_left_alone() {
        assert_eq!(cut("hello"), "hello");
        let full = "x".repeat(MAX_TEXT_BYTES);
        assert_eq!(cut(&full), full);
    }

    #[test]
    fn cut_words_say_so_and_never_split_a_character() {
        // "é" is two bytes, so the limit falls inside one.
        let long = format!("a{}", "é".repeat(MAX_TEXT_BYTES));
        let shown = cut(&long);
        let kept = MAX_TEXT_BYTES - 1;
        assert!(shown.ends_with(&format!("the whole was {} bytes, and only the first {kept} are shown]", long.len())), "{}", &shown[shown.len() - 120..]);
        assert!(shown.len() < MAX_TEXT_BYTES + 200);
    }

    #[test]
    fn the_picture_is_what_follows_the_last_mark() {
        assert_eq!(split("a file that says IMAGE: here"), ("a file that says ", Some(" here")));
        assert_eq!(split("words IMAGE: then\nIMAGE:AAAA"), ("words IMAGE: then\n", Some("AAAA")));
        assert_eq!(split("no picture"), ("no picture", None));
    }
}
