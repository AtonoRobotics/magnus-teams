//! Pictures and colours in a document (`word::Block::Image`, a run's
//! colour): a PNG or JPEG carried as a data URL, its size read from its own
//! header, and, for a PDF, its pixels as a PDF image takes them. Colours are
//! #RRGGBB, written to Word without the #.
use base64::Engine;
use std::io::Read;

/// The largest picture a document takes.
pub const MAX_IMAGE_BYTES: usize = 10 << 20;
/// A picture's pixels per inch when no width is given, as Word assumes.
pub const PIXELS_PER_INCH: f32 = 96.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Png,
    Jpeg,
}

impl Kind {
    pub fn ext(self) -> &'static str {
        match self {
            Kind::Png => "png",
            Kind::Jpeg => "jpeg",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Kind::Png => "image/png",
            Kind::Jpeg => "image/jpeg",
        }
    }
}

/// Which picture the bytes are, by their first bytes.
pub fn kind(bytes: &[u8]) -> Option<Kind> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(Kind::Png)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(Kind::Jpeg)
    } else {
        None
    }
}

fn be16(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?)))
}
fn be32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// A JPEG's frame header: its height, width and colour components.
fn jpeg_frame(b: &[u8]) -> Option<(u32, u32, u8)> {
    let mut at = 2;
    while at + 4 <= b.len() {
        if b[at] != 0xFF {
            return None;
        }
        let marker = b[at + 1];
        if marker == 0xFF {
            at += 1;
            continue;
        }
        let len = be16(b, at + 2)? as usize;
        // Start of frame, any kind but the huffman, arithmetic and layout markers.
        if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            return Some((be16(b, at + 5)?, be16(b, at + 7)?, *b.get(at + 9)?));
        }
        at += 2 + len;
    }
    None
}

/// Its width and height in pixels.
pub fn pixels(bytes: &[u8]) -> Option<(u32, u32)> {
    match kind(bytes)? {
        Kind::Png => Some((be32(bytes, 16)?, be32(bytes, 20)?)),
        Kind::Jpeg => jpeg_frame(bytes).map(|(h, w, _)| (w, h)),
    }
    .filter(|(w, h)| *w > 0 && *h > 0)
}

/// A picture as a data URL.
pub fn data_url(bytes: &[u8]) -> Option<String> {
    let k = kind(bytes)?;
    Some(format!("data:{};base64,{}", k.mime(), base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// A data URL's picture: Err says why it is not one a document takes.
pub fn of_url(src: &str) -> Result<(Kind, Vec<u8>), String> {
    let b64 = src.strip_prefix("data:").and_then(|r| r.split_once(";base64,")).map(|(_, b)| b).ok_or("an image's src is a data URL (data:image/png;base64,…)")?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64.trim()).map_err(|_| "an image's data is not base64".to_string())?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(format!("an image is over {} MB", MAX_IMAGE_BYTES >> 20));
    }
    let k = kind(&bytes).ok_or("an image is a PNG or a JPEG")?;
    pixels(&bytes).ok_or("an image's size cannot be read")?;
    Ok((k, bytes))
}

/// A colour as Word writes it, RRGGBB, from #RRGGBB, RRGGBB or #RGB.
pub fn hex(c: &str) -> Option<String> {
    let h = c.trim().trim_start_matches('#');
    let full: String = match h.len() {
        3 => h.chars().flat_map(|c| [c, c]).collect(),
        6 => h.to_string(),
        _ => return None,
    };
    full.chars().all(|c| c.is_ascii_hexdigit()).then(|| full.to_ascii_uppercase())
}

/// A colour's red, green and blue, 0 to 1.
pub fn rgb(c: &str) -> Option<(f32, f32, f32)> {
    let h = hex(c)?;
    let at = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|v| f32::from(v) / 255.0);
    Some((at(0)?, at(2)?, at(4)?))
}

/// Whether white words read better on it than black ones.
pub fn dark(c: &str) -> bool {
    rgb(c).is_some_and(|(r, g, b)| 0.299 * r + 0.587 * g + 0.114 * b < 0.55)
}

/// A picture as a PDF image takes it.
pub struct PdfImage {
    pub width: u32,
    pub height: u32,
    /// The colour space: DeviceRGB, DeviceGray or DeviceCMYK.
    pub space: &'static str,
    /// The filter its data is in: DCTDecode or FlateDecode.
    pub filter: &'static str,
    pub data: Vec<u8>,
    /// Its transparency, one byte a pixel, deflated, if any.
    pub alpha: Option<Vec<u8>>,
}

fn deflated(raw: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write;
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(raw).ok()?;
    z.finish().ok()
}

/// A PNG read: width, height, colour type, unfiltered pixels, palette and transparency.
type PngPixels = (u32, u32, u8, Vec<u8>, Vec<u8>, Vec<u8>);

/// The pixels of a PNG, unfiltered.
fn png_pixels(b: &[u8]) -> Option<PngPixels> {
    let (mut at, mut idat, mut palette, mut trns) = (8, Vec::new(), Vec::new(), Vec::new());
    let (w, h, depth, color, interlace) = (be32(b, 16)?, be32(b, 20)?, *b.get(24)?, *b.get(25)?, *b.get(28)?);
    if depth != 8 || interlace != 0 {
        return None;
    }
    while at + 8 <= b.len() {
        let len = be32(b, at)? as usize;
        let body = b.get(at + 8..at + 8 + len)?;
        match b.get(at + 4..at + 8)? {
            b"IDAT" => idat.extend_from_slice(body),
            b"PLTE" => palette = body.to_vec(),
            b"tRNS" => trns = body.to_vec(),
            b"IEND" => break,
            _ => {}
        }
        at += 12 + len;
    }
    let channels: usize = match color {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return None,
    };
    let (row, rows) = (w as usize * channels, h as usize);
    let mut raw = Vec::new();
    flate2::read::ZlibDecoder::new(&idat[..]).take(((row + 1) * rows) as u64).read_to_end(&mut raw).ok()?;
    if raw.len() < (row + 1) * rows {
        return None;
    }
    let mut out = vec![0u8; row * rows];
    for y in 0..rows {
        let filter = raw[y * (row + 1)];
        for x in 0..row {
            let v = raw[y * (row + 1) + 1 + x];
            let a = if x >= channels { out[y * row + x - channels] } else { 0 };
            let up = if y > 0 { out[(y - 1) * row + x] } else { 0 };
            let ul = if x >= channels && y > 0 { out[(y - 1) * row + x - channels] } else { 0 };
            out[y * row + x] = match filter {
                0 => v,
                1 => v.wrapping_add(a),
                2 => v.wrapping_add(up),
                3 => v.wrapping_add(((u16::from(a) + u16::from(up)) / 2) as u8),
                4 => {
                    let p = i16::from(a) + i16::from(up) - i16::from(ul);
                    let (pa, pb, pc) = ((p - i16::from(a)).abs(), (p - i16::from(up)).abs(), (p - i16::from(ul)).abs());
                    v.wrapping_add(if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        up
                    } else {
                        ul
                    })
                }
                _ => return None,
            };
        }
    }
    Some((w, h, color, out, palette, trns))
}

/// A PNG or JPEG as a PDF image: a JPEG as it is, a PNG's pixels deflated
/// with its transparency apart. None for a PNG of other than 8 bits a
/// channel, or interlaced.
pub fn pdf_image(bytes: &[u8]) -> Option<PdfImage> {
    match kind(bytes)? {
        Kind::Jpeg => {
            let (height, width, parts) = jpeg_frame(bytes)?;
            let space = match parts {
                1 => "DeviceGray",
                4 => "DeviceCMYK",
                _ => "DeviceRGB",
            };
            Some(PdfImage { width, height, space, filter: "DCTDecode", data: bytes.to_vec(), alpha: None })
        }
        Kind::Png => {
            let (width, height, color, px, palette, trns) = png_pixels(bytes)?;
            let (mut colour, mut alpha) = (Vec::with_capacity(px.len()), Vec::new());
            let space = match color {
                0 => {
                    colour = px;
                    "DeviceGray"
                }
                4 => {
                    for p in px.chunks(2) {
                        colour.push(p[0]);
                        alpha.push(p[1]);
                    }
                    "DeviceGray"
                }
                2 => {
                    colour = px;
                    "DeviceRGB"
                }
                3 => {
                    for &i in &px {
                        let at = usize::from(i) * 3;
                        colour.extend_from_slice(palette.get(at..at + 3).unwrap_or(&[0, 0, 0]));
                        alpha.push(trns.get(usize::from(i)).copied().unwrap_or(255));
                    }
                    if alpha.iter().all(|a| *a == 255) {
                        alpha.clear();
                    }
                    "DeviceRGB"
                }
                _ => {
                    for p in px.chunks(4) {
                        colour.extend_from_slice(&p[..3]);
                        alpha.push(p[3]);
                    }
                    "DeviceRGB"
                }
            };
            let alpha = if alpha.is_empty() { None } else { Some(deflated(&alpha)?) };
            Some(PdfImage { width, height, space, filter: "FlateDecode", data: deflated(&colour)?, alpha })
        }
    }
}

#[cfg(test)]
#[path = "media_tests.rs"]
pub(crate) mod tests;
