use super::*;
use std::io::Write;

/// A PNG of `w` by `h` pixels, red with half of them see-through: the
/// pictures the document tests use.
pub(crate) fn png(w: u32, h: u32) -> Vec<u8> {
    let chunk = |kind: &[u8], body: &[u8]| {
        let mut c = (body.len() as u32).to_be_bytes().to_vec();
        c.extend_from_slice(kind);
        c.extend_from_slice(body);
        let mut crc = kind.to_vec();
        crc.extend_from_slice(body);
        c.extend_from_slice(&crc32fast::hash(&crc).to_be_bytes());
        c
    };
    let mut ihdr = w.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut raw = vec![];
    for y in 0..h {
        // Each row a different filter, so unfiltering is checked too.
        raw.push((y % 5) as u8);
        for x in 0..w {
            raw.extend_from_slice(&[200, 30, 30, if (x + y) % 2 == 0 { 255 } else { 0 }]);
        }
    }
    // The bytes as filtered: filter 0 is the pixels; the others are made from them.
    let row = w as usize * 4;
    let mut filtered = vec![];
    for y in 0..h as usize {
        let f = raw[y * (row + 1)];
        filtered.push(f);
        let px = |yy: usize, x: usize| raw[yy * (row + 1) + 1 + x];
        for x in 0..row {
            let a = if x >= 4 { px(y, x - 4) } else { 0 };
            let up = if y > 0 { px(y - 1, x) } else { 0 };
            let ul = if x >= 4 && y > 0 { px(y - 1, x - 4) } else { 0 };
            let pred = match f {
                1 => a,
                2 => up,
                3 => ((u16::from(a) + u16::from(up)) / 2) as u8,
                4 => {
                    let p = i16::from(a) + i16::from(up) - i16::from(ul);
                    let (pa, pb, pc) = ((p - i16::from(a)).abs(), (p - i16::from(up)).abs(), (p - i16::from(ul)).abs());
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        up
                    } else {
                        ul
                    }
                }
                _ => 0,
            };
            filtered.push(px(y, x).wrapping_sub(pred));
        }
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(&filtered).unwrap();
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend(chunk(b"IHDR", &ihdr));
    out.extend(chunk(b"IDAT", &z.finish().unwrap()));
    out.extend(chunk(b"IEND", &[]));
    out
}

#[test]
fn a_picture_is_known_by_its_header() {
    let p = png(12, 7);
    assert_eq!(kind(&p), Some(Kind::Png));
    assert_eq!(pixels(&p), Some((12, 7)));
    let url = data_url(&p).unwrap();
    assert!(url.starts_with("data:image/png;base64,"));
    assert_eq!(of_url(&url).unwrap().1, p);
    // A JPEG's size is in its frame header, after the other markers.
    let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 0, 0, 0xFF, 0xC0, 0, 11, 8, 0, 30, 0, 40, 3, 0, 0, 0].to_vec();
    assert_eq!(kind(&jpeg), Some(Kind::Jpeg));
    assert_eq!(pixels(&jpeg), Some((40, 30)));
}

#[test]
fn only_pictures_a_document_takes_are_taken() {
    assert!(of_url("https://example.com/a.png").is_err(), "a link is not a picture");
    assert!(of_url("data:image/gif;base64,R0lGODlh").is_err(), "a GIF is not taken");
    assert!(of_url("data:image/png;base64,not base64!").is_err());
    let big = vec![0u8; MAX_IMAGE_BYTES + 1];
    assert!(of_url(&format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(big))).is_err());
}

#[test]
fn colours_are_written_as_word_writes_them() {
    assert_eq!(hex("#1f4e79").as_deref(), Some("1F4E79"));
    assert_eq!(hex("1F4E79").as_deref(), Some("1F4E79"));
    assert_eq!(hex("#abc").as_deref(), Some("AABBCC"));
    assert_eq!(hex("navy"), None);
    assert_eq!(hex("#12345G"), None);
    assert!(dark("#1F4E79") && !dark("#FFF2CC"));
}

/// A PNG's pixels come out as they went in, its transparency apart, every
/// row filter undone.
#[test]
fn a_png_becomes_a_pdf_image() {
    let img = pdf_image(&png(6, 5)).expect("a PDF image");
    assert_eq!((img.width, img.height, img.space, img.filter), (6, 5, "DeviceRGB", "FlateDecode"));
    let mut rgb = vec![];
    flate2::read::ZlibDecoder::new(&img.data[..]).read_to_end(&mut rgb).unwrap();
    assert_eq!(rgb.len(), 6 * 5 * 3);
    assert!(rgb.chunks(3).all(|p| p == [200, 30, 30]), "every row filter is undone");
    let mut alpha = vec![];
    flate2::read::ZlibDecoder::new(&img.alpha.expect("its transparency")[..]).read_to_end(&mut alpha).unwrap();
    assert_eq!(alpha[..3], [255, 0, 255]);
}
