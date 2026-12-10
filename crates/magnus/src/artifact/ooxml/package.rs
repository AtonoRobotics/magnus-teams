//! An Office file's package: the parts of its zip, unpacked on demand, and
//! the bits of XML they are made of, which the Word, Excel and PowerPoint
//! readers share. Nothing in a file runs.

use std::io::Read;

/// The most one part of a file may hold once unpacked.
const MAX_PART_BYTES: usize = 32 << 20;

/// The parts of a zip, read from its central directory.
pub(super) struct Zip<'a> {
    bytes: &'a [u8],
    entries: Vec<(String, u16, usize, usize)>,
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}

impl<'a> Zip<'a> {
    pub(super) fn open(bytes: &'a [u8]) -> Option<Self> {
        let end = (0..bytes.len().saturating_sub(21)).rev().find(|&i| bytes[i..].starts_with(&[0x50, 0x4b, 5, 6]))?;
        let (count, mut at) = (u16_at(bytes, end + 10)?, u32_at(bytes, end + 16)?);
        let mut entries = Vec::new();
        for _ in 0..count {
            if !bytes.get(at..)?.starts_with(&[0x50, 0x4b, 1, 2]) {
                return None;
            }
            let (method, size, n, extra, note, local) = (
                u16_at(bytes, at + 10)?,
                u32_at(bytes, at + 20)?,
                u16_at(bytes, at + 28)? as usize,
                u16_at(bytes, at + 30)? as usize,
                u16_at(bytes, at + 32)? as usize,
                u32_at(bytes, at + 42)?,
            );
            let name = String::from_utf8_lossy(bytes.get(at + 46..at + 46 + n)?).into_owned();
            entries.push((name, method, size, local));
            at += 46 + n + extra + note;
        }
        Some(Zip { bytes, entries })
    }

    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|e| e.0.as_str())
    }

    pub(super) fn text(&self, name: &str) -> Option<String> {
        self.bytes(name).map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    /// A part's bytes, as stored or deflated.
    pub(super) fn bytes(&self, name: &str) -> Option<Vec<u8>> {
        let (_, method, size, local) = self.entries.iter().find(|e| e.0 == name)?;
        let b = self.bytes;
        let start = local + 30 + u16_at(b, local + 26)? as usize + u16_at(b, local + 28)? as usize;
        let raw = b.get(start..start.checked_add(*size)?)?;
        let mut out = Vec::new();
        match method {
            0 => out.extend_from_slice(raw),
            8 => {
                flate2::read::DeflateDecoder::new(raw).take(MAX_PART_BYTES as u64 + 1).read_to_end(&mut out).ok()?;
            }
            _ => return None,
        }
        (out.len() <= MAX_PART_BYTES).then_some(out)
    }
}

/// XML as a run of tags and the text between them.
pub(super) enum Bit<'a> {
    Open(&'a str, &'a str),
    Close(&'a str),
    Text(&'a str),
}

pub(super) fn bits(xml: &str) -> impl Iterator<Item = Bit<'_>> {
    let mut rest = xml;
    std::iter::from_fn(move || loop {
        if rest.is_empty() {
            return None;
        }
        if let Some(tag) = rest.strip_prefix('<') {
            let end = tag.find('>')?;
            let inner = &tag[..end];
            rest = &tag[end + 1..];
            if inner.starts_with('?') || inner.starts_with('!') {
                continue;
            }
            if let Some(name) = inner.strip_prefix('/') {
                return Some(Bit::Close(name.trim()));
            }
            let inner = inner.trim_end_matches('/');
            let (name, attrs) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
            return Some(Bit::Open(name, attrs));
        }
        let end = rest.find('<').unwrap_or(rest.len());
        let text = &rest[..end];
        rest = &rest[end..];
        return Some(Bit::Text(text));
    })
}

/// An attribute's value, by its name.
pub(super) fn attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let at = attrs.find(&format!("{name}=\""))? + name.len() + 2;
    attrs[at..].split('"').next()
}

/// XML's escapes undone.
pub(super) fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(end) = tail.find(';') else {
            out.push_str(tail);
            return out;
        };
        let code = &tail[1..end];
        let c = match code {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => code.strip_prefix("#x").map_or_else(|| code.strip_prefix('#').and_then(|n| n.parse().ok()), |h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Parts named `<dir><stem><n>.xml`, in number order.
pub(super) fn numbered<'z>(parts: &'z Zip, dir: &str, stem: &str) -> Vec<&'z str> {
    let mut found: Vec<(u32, &str)> = parts.names().filter_map(|n| Some((n.strip_prefix(dir)?.strip_prefix(stem)?.strip_suffix(".xml")?.parse().ok()?, n))).collect();
    found.sort();
    found.into_iter().map(|(_, n)| n).collect()
}

/// The texts of `<t>` elements inside each `item` element.
pub(super) fn texts_in(xml: &str, item: &str, text: &str) -> Vec<String> {
    let (mut all, mut now, mut inside) = (Vec::new(), String::new(), false);
    for bit in bits(xml) {
        match bit {
            Bit::Open(n, _) if n == text => inside = true,
            Bit::Close(n) if n == text => inside = false,
            Bit::Text(t) if inside => now.push_str(&unescape(t)),
            Bit::Close(n) if n == item => all.push(std::mem::take(&mut now)),
            _ => {}
        }
    }
    all
}

/// A column's number from a cell reference: A1 is 0, AB7 is 27.
pub(super) fn column(r: &str) -> usize {
    r.chars().take_while(char::is_ascii_alphabetic).fold(0, |n, c| n * 26 + (c.to_ascii_uppercase() as usize - 'A' as usize + 1)).saturating_sub(1)
}

#[cfg(test)]
#[path = "package_tests.rs"]
mod tests;
