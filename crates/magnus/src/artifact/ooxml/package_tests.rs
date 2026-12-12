use super::Zip;
use std::io::Write;

/// Word itself compresses its parts; a zip of one deflated part.
fn deflated(name: &str, body: &str) -> Vec<u8> {
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(body.as_bytes()).unwrap();
    let data = enc.finish().unwrap();
    let crc = crc32fast::hash(body.as_bytes());
    let mut out = Vec::new();
    let head = |sig: &[u8], to: &mut Vec<u8>| {
        to.extend_from_slice(sig);
        to.extend_from_slice(&[20, 0, 0, 0, 8, 0, 0, 0, 0, 0]);
        for v in [crc, data.len() as u32, body.len() as u32] {
            to.extend_from_slice(&v.to_le_bytes());
        }
        to.extend_from_slice(&(name.len() as u16).to_le_bytes());
        to.extend_from_slice(&[0, 0]);
    };
    head(&[0x50, 0x4b, 3, 4], &mut out);
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(&data);
    let central = out.len();
    out.extend_from_slice(&[0x50, 0x4b, 1, 2, 20, 0]);
    head(&[], &mut out);
    out.extend_from_slice(&[0; 14]);
    out.extend_from_slice(name.as_bytes());
    let size = out.len() - central;
    out.extend_from_slice(&[0x50, 0x4b, 5, 6, 0, 0, 0, 0, 1, 0, 1, 0]);
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&(central as u32).to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

#[test]
fn a_compressed_part_unpacks() {
    let xml = r#"<w:document><w:body><w:p><w:r><w:t>Ship it&amp;go</w:t></w:r></w:p></w:body></w:document>"#;
    let file = deflated("word/document.xml", xml);
    let zip = Zip::open(&file).expect("a zip");
    assert_eq!(zip.text("word/document.xml").as_deref(), Some(xml));
    assert_eq!(zip.names().collect::<Vec<_>>(), vec!["word/document.xml"]);
}

#[test]
fn what_is_not_a_zip_is_not_opened() {
    assert!(Zip::open(b"hello").is_none());
    assert!(Zip::open(b"PK not really").is_none());
}
