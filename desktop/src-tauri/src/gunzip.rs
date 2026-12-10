//! The server gzips its JSON answers for a client that asks (2026-11-28):
//! lists compress about ten to one, and this app often reaches the server
//! over Tailscale. The app asks on its API calls and reads the answer back
//! here; an answer that is not gzipped is read as it is.

use futures_util::StreamExt;
use std::io::Read;

/// What the app's API calls accept.
pub const ACCEPT: &str = "gzip";
const MAX_API_BODY_BYTES: usize = 32 * 1024 * 1024;

/// A response's text, ungzipped when the server gzipped it, capped at `MAX_API_BODY_BYTES`.
pub async fn text(r: reqwest::Response) -> String {
    let gzipped = r.headers().get(reqwest::header::CONTENT_ENCODING).is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"gzip"));
    let mut stream = r.bytes_stream();
    let mut raw = Vec::new();
    while let Some(chunk) = stream.next().await {
        let Ok(bytes) = chunk else { return String::new() };
        if raw.len().saturating_add(bytes.len()) > MAX_API_BODY_BYTES {
            return String::new();
        }
        raw.extend_from_slice(&bytes);
    }
    decode_limited(&raw, gzipped, MAX_API_BODY_BYTES)
}

/// The text of `bytes`; empty when gzipped bytes do not read back or exceed
/// `max_bytes`, as an answer that could not be read at all.
pub fn decode_limited(bytes: &[u8], gzipped: bool, max_bytes: usize) -> String {
    if !gzipped {
        if bytes.len() > max_bytes {
            return String::new();
        }
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let mut out = Vec::new();
    match flate2::read::GzDecoder::new(bytes).take(max_bytes as u64 + 1).read_to_end(&mut out) {
        Ok(_) if out.len() <= max_bytes => String::from_utf8_lossy(&out).into_owned(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{decode_limited, MAX_API_BODY_BYTES};
    use std::io::Write;

    fn decode(bytes: &[u8], gzipped: bool) -> String {
        decode_limited(bytes, gzipped, MAX_API_BODY_BYTES)
    }

    #[test]
    fn a_gzipped_answer_reads_back_and_a_plain_one_as_it_is() {
        let json = r#"{"tasks":[{"task_id":"task_1","title":"Write the weekly report"}]}"#;
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(json.as_bytes()).unwrap();
        let gz = enc.finish().unwrap();
        assert_eq!(decode(&gz, true), json);
        assert_eq!(decode(json.as_bytes(), false), json);
        assert_eq!(decode(b"not gzip", true), "", "unreadable gzip is no answer");
    }

    #[test]
    fn gzip_bomb_exceeding_max_bytes_is_rejected() {
        let payload = vec![b'A'; 64 * 1024];
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        enc.write_all(&payload).unwrap();
        let gz = enc.finish().unwrap();
        assert!(gz.len() < 512);
        assert_eq!(decode_limited(&gz, true, 1024), "");
        assert_eq!(decode_limited(&gz, true, 100_000).len(), payload.len());
        assert_eq!(decode_limited(&payload, false, 1024), "");
    }
}
