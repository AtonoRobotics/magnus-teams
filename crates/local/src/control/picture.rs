//! A picture of the screen: read from what each system gives, made small
//! enough to send and for the agent to point in, and sent as JPEG.
use anyhow::{bail, Context, Result};

/// The largest picture sent, so the agent's points stay coarse enough to aim.
const MAX_SHOT_WIDTH_PX: u32 = 1280;
const MAX_SHOT_HEIGHT_PX: u32 = 800;
/// JPEG qualities tried in turn until the picture fits what may be sent.
const QUALITIES: [u8; 3] = [70, 55, 40];

/// Pixels as red, green and blue bytes, row by row.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

impl Picture {
    /// A PNG file's pixels, whatever its colours and depth.
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    pub fn from_png(bytes: &[u8]) -> Result<Picture> {
        let mut decoder = png::Decoder::new(bytes);
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().context("the picture is not a PNG")?;
        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).context("the PNG could not be read")?;
        let channels = match info.color_type {
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            png::ColorType::Grayscale => 1,
            png::ColorType::GrayscaleAlpha => 2,
            png::ColorType::Indexed => bail!("the PNG's palette was not expanded"),
        };
        let pixels = buf.get(..info.width as usize * info.height as usize * channels).context("the PNG is shorter than its size")?;
        let rgb = pixels
            .chunks_exact(channels)
            .flat_map(|p| match channels {
                1 | 2 => [p[0], p[0], p[0]],
                _ => [p[0], p[1], p[2]],
            })
            .collect();
        Ok(Picture { width: info.width, height: info.height, rgb })
    }

    /// Windows' pixels: blue, green, red and a spare byte, top row first.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn from_bgra(width: u32, height: u32, bgra: &[u8]) -> Picture {
        Picture { width, height, rgb: bgra.as_chunks::<4>().0.iter().flat_map(|&[b, g, r, _]| [r, g, b]).collect() }
    }
}

/// The size `width` by `height` is shown at, keeping its shape.
pub(crate) fn fitted(width: u32, height: u32) -> (u32, u32) {
    let scale = (f64::from(MAX_SHOT_WIDTH_PX) / f64::from(width.max(1))).min(f64::from(MAX_SHOT_HEIGHT_PX) / f64::from(height.max(1))).min(1.0);
    (((f64::from(width) * scale).round() as u32).max(1), ((f64::from(height) * scale).round() as u32).max(1))
}

/// The picture made no bigger than may be sent: each new pixel is the
/// average of the ones it covers, so text stays as legible as it can.
pub(crate) fn fit(p: &Picture) -> Picture {
    let (w, h) = fitted(p.width, p.height);
    if (w, h) == (p.width, p.height) {
        return p.clone();
    }
    let span = |i: u32, out: u32, src: u32| {
        let start = (u64::from(i) * u64::from(src) / u64::from(out)) as usize;
        let end = ((u64::from(i) + 1) * u64::from(src) / u64::from(out)) as usize;
        start..end.max(start + 1)
    };
    let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
    for y in 0..h {
        let rows = span(y, h, p.height);
        for x in 0..w {
            let cols = span(x, w, p.width);
            let mut sum = [0u64; 3];
            for r in rows.clone() {
                let row = r * p.width as usize * 3;
                for c in cols.clone() {
                    for (k, s) in sum.iter_mut().enumerate() {
                        *s += u64::from(p.rgb[row + c * 3 + k]);
                    }
                }
            }
            let n = (rows.len() * cols.len()) as u64;
            rgb.extend(sum.map(|s| (s / n) as u8));
        }
    }
    Picture { width: w, height: h, rgb }
}

/// The picture as a JPEG no bigger than may be sent.
pub(crate) fn jpeg(p: &Picture) -> Result<Vec<u8>> {
    let (w, h) = (u16::try_from(p.width).context("the picture is too wide")?, u16::try_from(p.height).context("the picture is too tall")?);
    for q in QUALITIES {
        let mut out = Vec::new();
        jpeg_encoder::Encoder::new(&mut out, q).encode(&p.rgb, w, h, jpeg_encoder::ColorType::Rgb).context("the picture could not be made a JPEG")?;
        if out.len() <= magnus_local_proto::MAX_IMAGE_BYTES {
            return Ok(out);
        }
    }
    bail!("the picture of the screen is larger than {} bytes even at the lowest quality", magnus_local_proto::MAX_IMAGE_BYTES)
}
