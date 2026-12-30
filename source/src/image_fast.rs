// Fast PDF-compatible embedding of standard JPEG and simple PNG images.
// The PDF holds the original compressed pixel data without recompressing it.
use anyhow::{ensure, Result};
use image::metadata::Orientation;
use lopdf::{dictionary, Stream};
use std::io::{Cursor, Read};
use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

pub struct PreparedImage {
    pub stream: Stream,
    pub w: u32,
    pub h: u32,
    pub orientation: Orientation,
    pub mode: &'static str,
    pub multi: bool,
    pub input_bytes: u64,
}
fn stream_base(w: u32, h: u32, colors: u8) -> lopdf::Dictionary {
    dictionary! {"Type"=>"XObject","Subtype"=>"Image","Width"=>w as i64,"Height"=>h as i64,
    "ColorSpace"=> if colors==1{"DeviceGray"}else{"DeviceRGB"},"BitsPerComponent"=>8}
}
pub fn oriented_dimensions(w: u32, h: u32, o: Orientation) -> (u32, u32) {
    match o {
        Orientation::Rotate90
        | Orientation::Rotate270
        | Orientation::Rotate90FlipH
        | Orientation::Rotate270FlipH => (h, w),
        _ => (w, h),
    }
}
/// The destination size is the final oriented image size in PDF points.
/// Rotate/mirror the compressed image via a matrix rather than modifying pixels.
pub fn matrix(o: Orientation, dw: f32, dh: f32, x: f32, y: f32) -> [f32; 6] {
    use Orientation::*;
    match o {
        NoTransforms => [dw, 0., 0., dh, x, y],
        FlipHorizontal => [-dw, 0., 0., dh, x + dw, y],
        FlipVertical => [dw, 0., 0., -dh, x, y + dh],
        Rotate180 => [-dw, 0., 0., -dh, x + dw, y + dh],
        Rotate90 => [0., -dh, dw, 0., x, y + dh],
        Rotate270 => [0., dh, -dw, 0., x + dw, y],
        Rotate90FlipH => [0., -dh, -dw, 0., x + dw, y + dh],
        Rotate270FlipH => [0., dh, dw, 0., x, y],
    }
}
/// JPEG marker validation and metadata sanitization. Keep the encoded scans,
/// quantization/Huffman tables, JFIF and Adobe color-transform markers.
/// Strip other application metadata and comments, as the old raster conversion
/// did. This also prevents an EXIF orientation being applied twice.
fn clean_jpeg(data: &[u8]) -> Option<Vec<u8>> {
    if !data.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let mut output = Vec::with_capacity(data.len());
    output.extend_from_slice(&data[..2]);
    let mut pos = 2usize;
    let mut scan = false;
    let mut sof = false;
    let mut sos = false;
    while pos < data.len() {
        if scan {
            let start = pos;
            // Entropy-coded data ends at a non-stuffed, non-restart marker.
            loop {
                let rel = data.get(pos..)?.iter().position(|&b| b == 0xff)?;
                pos += rel;
                let mut j = pos + 1;
                while data.get(j) == Some(&0xff) {
                    j += 1;
                }
                let marker = *data.get(j)?;
                if marker == 0x00 || (0xd0..=0xd7).contains(&marker) {
                    pos = j + 1;
                    continue;
                }
                break;
            }
            output.extend_from_slice(&data[start..pos]);
            scan = false;
        }
        let start = pos;
        if *data.get(pos)? != 0xff {
            return None;
        }
        while data.get(pos) == Some(&0xff) {
            pos += 1;
        }
        let marker = *data.get(pos)?;
        pos += 1;
        if marker == 0xd9 {
            if !sof || !sos {
                return None;
            }
            output.extend_from_slice(&[0xff, 0xd9]);
            // A few applications append irrelevant bytes after EOI; discard
            // them rather than embedding anything outside the JPEG.
            return Some(output);
        }
        if marker == 0x00 || marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            return None;
        }
        let len = u16::from_be_bytes(data.get(pos..pos + 2)?.try_into().ok()?) as usize;
        if len < 2 {
            return None;
        }
        let end = pos.checked_add(len)?;
        let payload = data.get(pos + 2..end)?;
        if matches!(marker, 0xc0 | 0xc1 | 0xc2) {
            if sof || payload.len() < 6 || payload[0] != 8 || !matches!(payload[5], 1 | 3) {
                return None;
            }
            sof = true;
        } else if (0xc0..=0xcf).contains(&marker) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            return None;
        }
        if marker == 0xda {
            if !sof {
                return None;
            }
            scan = true;
            sos = true;
        }
        if !((0xe1..=0xed).contains(&marker) || marker == 0xef || marker == 0xfe) {
            output.extend_from_slice(data.get(start..end)?);
        }
        pos = end;
    }
    None
}
pub fn jpeg(data: Vec<u8>) -> Result<Option<PreparedImage>> {
    if !data.starts_with(&[0xff, 0xd8]) {
        return Ok(None);
    }
    let opts = DecoderOptions::default().set_strict_mode(true);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(data.as_slice()), opts);
    if decoder.decode_headers().is_err() {
        return Ok(None);
    }
    let Some((w, h)) = decoder.dimensions() else {
        return Ok(None);
    };
    let (w, h) = (w as u32, h as u32);
    crate::images::check_dimensions(w, h)?;
    let (colors, transform) = match decoder.input_colorspace() {
        Some(ColorSpace::Luma) => (1, 0),
        Some(ColorSpace::RGB) => (3, 0),
        Some(ColorSpace::YCbCr) => (3, 1),
        _ => return Ok(None),
    };
    let orientation = decoder
        .exif()
        .and_then(|b| Orientation::from_exif_chunk(b))
        .unwrap_or(Orientation::NoTransforms);
    let input_bytes = data.len() as u64;
    let Some(content) = clean_jpeg(&data) else {
        return Ok(None);
    };
    let mut d = stream_base(w, h, colors);
    d.set("Filter", "DCTDecode");
    if colors == 3 {
        d.set("DecodeParms", dictionary! {"ColorTransform"=>transform});
    }
    Ok(Some(PreparedImage {
        stream: Stream::new(d, content),
        w,
        h,
        orientation,
        mode: "JPEG direct",
        multi: false,
        input_bytes,
    }))
}
/// Direct PNG IDAT reuse, using PDF's PNG predictor. Restrict to opaque,
/// non-interlaced, 8-bit RGB/gray PNGs. Check chunk CRCs and the complete
/// zlib stream before embedding; alpha, palette, APNG and uncommon PNGs fall back.
pub fn png(data: Vec<u8>) -> Result<Option<PreparedImage>> {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok(None);
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut colors = 0u8;
    let mut idat = Vec::new();
    let mut after_idat = false;
    let mut ended = false;
    while pos < data.len() {
        let Some(head) = data.get(pos..pos.saturating_add(8)) else {
            return Ok(None);
        };
        let len = u32::from_be_bytes(head[..4].try_into()?) as usize;
        let kind = &head[4..8];
        let Some(end) = pos.checked_add(12).and_then(|p| p.checked_add(len)) else {
            return Ok(None);
        };
        let Some(chunk) = data.get(pos + 8..end.saturating_sub(4)) else {
            return Ok(None);
        };
        let Some(crc) = data.get(end.saturating_sub(4)..end) else {
            return Ok(None);
        };
        let mut hash = crc32fast::Hasher::new();
        hash.update(kind);
        hash.update(chunk);
        if hash.finalize() != u32::from_be_bytes(crc.try_into()?) {
            return Ok(None);
        }
        if pos == 8 && kind != b"IHDR" {
            return Ok(None);
        }
        match kind {
            b"IHDR" => {
                if pos != 8 || len != 13 {
                    return Ok(None);
                }
                width = u32::from_be_bytes(chunk[..4].try_into()?);
                height = u32::from_be_bytes(chunk[4..8].try_into()?);
                crate::images::check_dimensions(width, height)?;
                if chunk[8] != 8 || chunk[10..13] != [0, 0, 0] {
                    return Ok(None);
                }
                colors = match chunk[9] {
                    0 => 1,
                    2 => 3,
                    _ => return Ok(None),
                };
            }
            b"tRNS" | b"acTL" | b"eXIf" => return Ok(None),
            b"IDAT" => {
                if after_idat || colors == 0 {
                    return Ok(None);
                }
                idat.extend_from_slice(chunk);
            }
            b"IEND" => {
                if len != 0 || idat.is_empty() || end != data.len() {
                    return Ok(None);
                }
                ended = true;
                break;
            }
            b"PLTE" => {
                if !idat.is_empty() {
                    return Ok(None);
                }
            }
            _ => {
                if kind[0].is_ascii_uppercase() {
                    return Ok(None);
                }
            }
        }
        if kind != b"IDAT" && !idat.is_empty() {
            after_idat = true;
        }
        pos = end;
    }
    if !ended {
        return Ok(None);
    }
    // Validate rows without reconstructing filtered pixels. This avoids
    // recompression while refusing truncated/corrupted compressed input.
    let mut decoder = flate2::bufread::ZlibDecoder::new(Cursor::new(&idat));
    let mut row = vec![0; 1 + width as usize * colors as usize];
    for _ in 0..height {
        if decoder.read_exact(&mut row).is_err() || row[0] > 4 {
            return Ok(None);
        }
    }
    let mut extra = [0u8; 1];
    if decoder.read(&mut extra).ok() != Some(0) || decoder.total_in() != idat.len() as u64 {
        return Ok(None);
    }
    let mut d = stream_base(width, height, colors);
    d.set("Filter", "FlateDecode");
    d.set("DecodeParms",dictionary!{"Predictor"=>15,"Colors"=>colors as i64,"BitsPerComponent"=>8,"Columns"=>width as i64});
    ensure!(!idat.is_empty(), "PNG has no image data");
    Ok(Some(PreparedImage {
        stream: Stream::new(d, idat),
        w: width,
        h: height,
        orientation: Orientation::NoTransforms,
        mode: "PNG direct",
        multi: false,
        input_bytes: data.len() as u64,
    }))
}
