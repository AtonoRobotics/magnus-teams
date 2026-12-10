//! Byte-buffered Server-Sent Events frame decoder for desktop streams.

/// Maximum buffered bytes allowed for a single SSE frame before dropping the stream.
pub const MAX_SSE_BUFFER_BYTES: usize = 4 * 1024 * 1024;

pub(crate) struct SseFrames {
    buf: Vec<u8>,
    max_bytes: usize,
}

impl Default for SseFrames {
    fn default() -> Self {
        Self::with_max_bytes(MAX_SSE_BUFFER_BYTES)
    }
}

impl SseFrames {
    pub fn with_max_bytes(max_bytes: usize) -> Self {
        Self { buf: Vec::new(), max_bytes }
    }

    pub fn push(&mut self, chunk: &[u8]) -> Result<(), String> {
        if self.buf.len().saturating_add(chunk.len()) > self.max_bytes {
            return Err(format!("SSE buffer exceeded {} bytes", self.max_bytes));
        }
        self.buf.extend_from_slice(chunk);
        Ok(())
    }

    pub fn next_data(&mut self) -> Option<String> {
        loop {
            let (end, sep_len) = find_delimiter(&self.buf)?;
            let frame_bytes: Vec<u8> = self.buf.drain(..end + sep_len).collect();
            let frame = String::from_utf8_lossy(&frame_bytes[..end]);
            let mut data_lines = Vec::new();
            for line in frame.lines() {
                let line = line.strip_suffix('\r').unwrap_or(line);
                if let Some(rest) = line.strip_prefix("data:") {
                    data_lines.push(rest.strip_prefix(' ').unwrap_or(rest));
                }
            }
            if !data_lines.is_empty() {
                return Some(data_lines.join("\n"));
            }
        }
    }
}

fn find_delimiter(buf: &[u8]) -> Option<(usize, usize)> {
    let lf = buf.windows(2).position(|w| w == b"\n\n").map(|i| (i, 2));
    let crlf = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|i| (i, 4));
    let mixed = buf.windows(3).position(|w| w == b"\n\r\n").map(|i| (i, 3));
    [lf, crlf, mixed].into_iter().flatten().min_by_key(|&(pos, _)| pos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_frames_preserves_split_utf8_crlf_and_bounds() {
        let mut f = SseFrames::with_max_bytes(128);
        let emoji = "🚀".as_bytes();
        let a = [b": ping\r\n\r\ndata: {\"t\":\"", &emoji[..2]].concat();
        let b = [&emoji[2..], b"\"}\r\n\r\ndata: {\"t\":\"ok\"}\n\n"].concat();
        f.push(&a).unwrap();
        assert_eq!(f.next_data(), None);
        f.push(&b).unwrap();
        assert_eq!(f.next_data().as_deref(), Some("{\"t\":\"🚀\"}"));
        assert_eq!(f.next_data().as_deref(), Some("{\"t\":\"ok\"}"));
        assert_eq!(f.next_data(), None);
        assert!(f.push(&[b'x'; 129]).is_err());
    }
}
