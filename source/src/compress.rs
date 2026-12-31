// Conservative, opt-in document and raster optimization. A job never writes
// into an input file. Original bytes win whenever a candidate is not smaller.
use crate::engine::Report;
use anyhow::{ensure, Context, Result};
use flate2::{bufread::ZlibDecoder, write::ZlibEncoder, Compression};
use image::{
    codecs::jpeg::JpegEncoder, GenericImageView, ImageDecoder, ImageEncoder, ImageFormat,
    ImageReader,
};
use lopdf::{Document, Object, ObjectId, Stream};
use rayon::prelude::*;
use std::{
    collections::{HashMap, HashSet},
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    time::Instant,
};

const MAX_FILE: u64 = 512 * 1024 * 1024;
const MAX_INFLATE: usize = 128 * 1024 * 1024;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Lossless,
    Quality(u8),
}
impl Mode {
    pub fn validate(self) -> Result<()> {
        if let Self::Quality(q) = self {
            ensure!((10..=95).contains(&q), "JPEG quality must be 10–95");
        }
        Ok(())
    }
}
#[derive(Debug, Default)]
pub struct Stats {
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub unchanged: usize,
}
impl Stats {
    pub fn savings(&self) -> f64 {
        if self.input_bytes == 0 {
            0.
        } else {
            100. * (1. - self.output_bytes as f64 / self.input_bytes as f64)
        }
    }
}
fn inflate(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    let mut decoder = ZlibDecoder::new(data);
    let mut out = Vec::new();
    (&mut decoder)
        .take(limit as u64 + 1)
        .read_to_end(&mut out)?;
    ensure!(out.len() <= limit, "Decoded stream exceeds safety limit");
    ensure!(
        decoder.total_in() as usize == data.len(),
        "Unexpected trailing compressed data"
    );
    Ok(out)
}
fn deflate(data: &[u8]) -> Result<Vec<u8>> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::best());
    e.write_all(data)?;
    Ok(e.finish()?)
}
fn is_image(s: &Stream) -> bool {
    s.dict.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Image")
}
fn single_filter(s: &Stream, name: &[u8]) -> bool {
    s.filters().is_ok_and(|v| v.len() == 1 && v[0] == name)
}
fn signed(o: &Object) -> bool {
    match o {
        Object::Dictionary(d) => {
            d.has(b"ByteRange")
                || d.get(b"Type").and_then(Object::as_name).ok() == Some(b"Sig")
                || d.iter().any(|(_, v)| signed(v))
        }
        Object::Array(a) => a.iter().any(signed),
        _ => false,
    }
}
fn pdf_image(s: &Stream, quality: u8, channels: usize) -> Result<Option<Vec<u8>>> {
    if !is_image(s)
        || !s.allows_compression
        || [
            b"Mask".as_slice(),
            b"SMask",
            b"ImageMask",
            b"Decode",
            b"Matte",
            b"Alternates",
            b"F",
            b"FFilter",
            b"FDecodeParms",
            b"SMaskInData",
        ]
        .iter()
        .any(|k| s.dict.has(k))
    {
        return Ok(None);
    }
    if s.dict
        .get(b"BitsPerComponent")
        .and_then(Object::as_i64)
        .ok()
        != Some(8)
    {
        return Ok(None);
    }
    let ct = match channels {
        3 => image::ExtendedColorType::Rgb8,
        1 => image::ExtendedColorType::L8,
        _ => return Ok(None),
    };
    let w = s.dict.get(b"Width")?.as_i64()?.try_into()?;
    let h = s.dict.get(b"Height")?.as_i64()?.try_into()?;
    crate::images::check_dimensions(w, h)?;
    let expected = (w as usize)
        .checked_mul(h as usize)
        .and_then(|p| p.checked_mul(channels))
        .context("Image size overflow")?;
    if expected > MAX_INFLATE {
        return Ok(None);
    }
    let raw = if single_filter(s, b"DCTDecode") {
        // Only ordinary grayscale and RGB/YCbCr JPEGs, with default colour transform.
        if let Ok(params) = s.dict.get(b"DecodeParms") {
            if !matches!(params, Object::Null)
                && !params.as_dict().ok().is_some_and(|d| {
                    !d.has(b"ColorTransform")
                        || d.get(b"ColorTransform").and_then(Object::as_i64).ok() == Some(1)
                })
            {
                return Ok(None);
            }
        }
        if crate::image_fast::jpeg(s.content.clone())?.is_none() {
            return Ok(None);
        }
        let im = decode_image(&s.content, ImageFormat::Jpeg)?;
        if im.width() != w || im.height() != h || im.color().channel_count() as usize != channels {
            return Ok(None);
        }
        if channels == 1 {
            im.to_luma8().into_raw()
        } else {
            im.to_rgb8().into_raw()
        }
    } else if !s.dict.has(b"Filter") {
        if s.content.len() != expected {
            return Ok(None);
        }
        s.content.clone()
    } else if single_filter(s, b"FlateDecode") {
        let data = inflate(&s.content, MAX_INFLATE)?;
        let pred = match s.dict.get(b"DecodeParms") {
            Ok(Object::Dictionary(d)) => d.get(b"Predictor").and_then(Object::as_i64).unwrap_or(1),
            Ok(Object::Null) | Err(_) => 1,
            _ => return Ok(None),
        };
        if pred == 1 {
            data
        } else if (10..=15).contains(&pred) {
            let d = s.dict.get(b"DecodeParms")?.as_dict()?;
            if d.get(b"Columns").and_then(Object::as_i64).unwrap_or(1) != w as i64
                || d.get(b"Colors").and_then(Object::as_i64).unwrap_or(1) != channels as i64
                || d.get(b"BitsPerComponent")
                    .and_then(Object::as_i64)
                    .unwrap_or(8)
                    != 8
            {
                return Ok(None);
            }
            let row = w as usize * channels;
            if data.len() != (row + 1) * h as usize {
                return Ok(None);
            }
            let mut out = vec![0u8; expected];
            for (y, encoded) in data.chunks_exact(row + 1).enumerate() {
                let filter = encoded[0];
                if filter > 4 {
                    return Ok(None);
                }
                for x in 0..row {
                    let i = y * row + x;
                    let a = if x >= channels { out[i - channels] } else { 0 };
                    let b = if y > 0 { out[i - row] } else { 0 };
                    let c = if y > 0 && x >= channels {
                        out[i - row - channels]
                    } else {
                        0
                    };
                    let p = match filter {
                        0 => 0,
                        1 => a,
                        2 => b,
                        3 => ((a as u16 + b as u16) / 2) as u8,
                        _ => paeth(a, b, c),
                    };
                    out[i] = encoded[x + 1].wrapping_add(p);
                }
            }
            out
        } else {
            return Ok(None);
        }
    } else {
        return Ok(None);
    };
    if raw.len() != expected {
        return Ok(None);
    }
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, quality).encode(&raw, w, h, ct)?;
    Ok((jpeg.len() + 32 < s.content.len()).then_some(jpeg))
}
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i32 + b as i32 - c as i32;
    let (pa, pb, pc) = (
        (p - a as i32).abs(),
        (p - b as i32).abs(),
        (p - c as i32).abs(),
    );
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}
fn resolve_object<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Object> {
    let mut o = obj;
    for _ in 0..16 {
        if let Object::Reference(id) = o {
            o = doc.objects.get(id)?;
        } else {
            return Some(o);
        }
    }
    None
}
fn optimize_stream(s: &mut Stream, mode: Mode, channels: usize) -> Result<(usize, usize, usize)> {
    if !s.allows_compression
        || s.dict.has(b"F")
        || s.dict.has(b"FFilter")
        || matches!(
            s.dict.get(b"Type").and_then(Object::as_name).ok(),
            Some(b"Metadata" | b"EmbeddedFile" | b"XRef" | b"ObjStm")
        )
    {
        return Ok((0, 0, 0));
    }
    if let Mode::Quality(q) = mode {
        if channels > 0 {
            if let Ok(Some(jpeg)) = pdf_image(s, q, channels) {
                // Optimize generated JPEG entropy as well, without further image loss.
                let jpeg = crate::jpeg_lossless::optimize(&jpeg)
                    .ok()
                    .flatten()
                    .unwrap_or(jpeg);
                s.dict.set("Filter", "DCTDecode");
                s.dict.remove(b"DecodeParms");
                s.set_content(jpeg);
                return Ok((0, 1, 0));
            }
        }
    }
    if is_image(s) && single_filter(s, b"DCTDecode") {
        if let Ok(Some(bytes)) = crate::jpeg_lossless::optimize(&s.content) {
            s.set_content(bytes);
            return Ok((0, 0, 1));
        }
    } else if !s.dict.has(b"Filter") {
        if !s.dict.has(b"DecodeParms") && s.content.len() <= MAX_INFLATE && s.content.len() > 64 {
            // Best-level zlib instead of lopdf's default compression.
            if let Ok(z) = deflate(&s.content) {
                if z.len() + 20 < s.content.len() {
                    s.dict.set("Filter", "FlateDecode");
                    s.set_content(z);
                    return Ok((1, 0, 0));
                }
            }
        }
    } else if single_filter(s, b"FlateDecode") && s.content.len() <= MAX_INFLATE {
        if let Ok(plain) = inflate(&s.content, MAX_INFLATE) {
            if let Ok(z) = deflate(&plain) {
                if z.len() < s.content.len() {
                    s.set_content(z);
                    return Ok((1, 0, 0));
                }
            }
        }
    }
    Ok((0, 0, 0))
}
fn optimize_pdf(data: &[u8], mode: Mode, strip: bool) -> Result<(Option<Vec<u8>>, String, usize)> {
    let mut doc = Document::load_mem(data).context("Reading PDF")?;
    let n = doc.get_pages().len();
    ensure!(n > 0, "No readable PDF pages");
    if doc.is_encrypted() || doc.trailer.has(b"Encrypt") {
        return Ok((None, "encrypted PDF left unchanged".into(), n));
    }
    if memchr::memmem::find(data, b"/ByteRange").is_some() || doc.objects.values().any(signed) {
        return Ok((
            None,
            "signed PDF left unchanged to protect signatures".into(),
            n,
        ));
    }
    let mut metadata_removed = 0;
    let mut metadata_skipped = 0;
    let mut protected = HashSet::new();
    if strip {
        metadata_removed = crate::strip_metadata::pdf(&mut doc);
        for (&id, o) in doc.objects.iter_mut() {
            if let Ok(s) = o.as_stream_mut() {
                if is_image(s) && single_filter(s, b"DCTDecode") && !s.dict.has(b"F") {
                    match crate::strip_metadata::jpeg(&s.content) {
                        Ok((Some(bytes), n)) => {
                            s.set_content(bytes);
                            metadata_removed += n;
                        }
                        Ok((None, _)) => {}
                        Err(_) => {
                            metadata_skipped += 1;
                            protected.insert(id);
                        }
                    }
                }
            }
        }
    }
    // Resolve direct/indirect DeviceRGB, DeviceGray and ICCBased RGB/gray.
    // ICC profile references remain unchanged; no color-profile conversion.
    let channels: HashMap<ObjectId, usize> = if matches!(mode, Mode::Quality(_)) {
        doc.objects
            .iter()
            .filter_map(|(&id, o)| {
                let st = o.as_stream().ok()?;
                if !is_image(st) {
                    return None;
                }
                let cs = st.dict.get(b"ColorSpace").ok()?;
                let cs = resolve_object(&doc, cs)?;
                let n = match cs {
                    Object::Name(n) if n == b"DeviceRGB" => 3,
                    Object::Name(n) if n == b"DeviceGray" => 1,
                    Object::Array(a)
                        if a.len() == 2 && a[0].as_name().ok() == Some(b"ICCBased") =>
                    {
                        let profile = resolve_object(&doc, &a[1])?.as_stream().ok()?;
                        let n = profile.dict.get(b"N").ok()?.as_i64().ok()?;
                        // Only the conventional 0..1 component range is supported.
                        if profile.dict.has(b"Range") {
                            return None;
                        }
                        if n == 1 || n == 3 {
                            n as usize
                        } else {
                            return None;
                        }
                    }
                    _ => return None,
                };
                Some((id, n))
            })
            .collect()
    } else {
        HashMap::new()
    };
    // Process small independent streams concurrently, with at most 2 large
    // streams at once. This avoids multiplying the inflation memory limit by
    // the machine's core count. Keep result order immaterial to PDF objects.
    let mut work: Vec<_> = doc
        .objects
        .iter_mut()
        .filter_map(|(&id, o)| {
            if protected.contains(&id) {
                None
            } else {
                o.as_stream_mut().ok().map(|s| (id, s))
            }
        })
        .collect();
    let mut streams = 0;
    let mut images = 0;
    let mut jpeg_streams = 0;
    for batch in work.chunks_mut(2) {
        let results: Vec<_> = batch
            .par_iter_mut()
            .map(|(id, s)| optimize_stream(s, mode, channels.get(id).copied().unwrap_or(0)))
            .collect();
        for r in results {
            let (a, b, c) = r?;
            streams += a;
            images += b;
            jpeg_streams += c;
        }
    }
    drop(work);
    // Deduplicate only identical image streams, not arbitrary PDF objects.
    // Avoid images with external references or structural semantics.
    let mut seen: HashMap<(usize, u32), Vec<ObjectId>> = HashMap::new();
    let mut duplicate = HashMap::new();
    for (&id, o) in &doc.objects {
        let Object::Stream(s) = o else { continue };
        if !is_image(s)
            || [
                b"StructParent".as_slice(),
                b"StructParents",
                b"Metadata",
                b"OC",
                b"F",
            ]
            .iter()
            .any(|k| s.dict.has(k))
        {
            continue;
        }
        let group = seen
            .entry((s.content.len(), crc32fast::hash(&s.content)))
            .or_default();
        if let Some(&other) = group.iter().find(|v| {
            let Ok(t) = doc.get_object(**v).and_then(Object::as_stream) else {
                return false;
            };
            s.content == t.content && s.dict == t.dict
        }) {
            duplicate.insert(id, other);
        } else {
            group.push(id);
        }
    }
    if !duplicate.is_empty() {
        doc.traverse_objects(|o| {
            if let Object::Reference(id) = o {
                if let Some(&other) = duplicate.get(id) {
                    *id = other;
                }
            }
        });
        for id in duplicate.keys() {
            doc.objects.remove(id);
        }
    }
    let removed = doc.prune_objects().len();
    // Old xref positions after rewrite cannot be used.
    doc.trailer.remove(b"Prev");
    doc.trailer.remove(b"XRefStm");
    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    let metadata_note = if strip {
        format!("; {metadata_removed} metadata item(s) removed; {metadata_skipped} protected/unsupported embedded JPEG(s) skipped")
    } else {
        String::new()
    };
    if out.len() >= data.len() && metadata_removed == 0 {
        return Ok((None, format!("already optimized{metadata_note}"), n));
    }
    let check = Document::load_mem(&out).context("Validating optimized PDF")?;
    ensure!(
        check.get_pages().len() == n,
        "Page count changed during optimization"
    );
    Ok((Some(out),format!("{streams} optimized streams, {jpeg_streams} lossless JPEG streams, {} duplicate images, {removed} unused objects, {images} reduced-detail images{metadata_note}",duplicate.len()),n))
}
fn push_chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = crc32fast::Hasher::new();
    crc.update(kind);
    crc.update(data);
    out.extend_from_slice(&crc.finalize().to_be_bytes());
}
fn png_chunks(data: &[u8]) -> Result<Vec<(&[u8], &[u8], &[u8])>> {
    ensure!(data.starts_with(b"\x89PNG\r\n\x1a\n"), "Invalid PNG header");
    let mut pos = 8;
    let mut chunks = Vec::new();
    while pos < data.len() {
        let head = data.get(pos..pos + 8).context("Truncated PNG chunk")?;
        let len = u32::from_be_bytes(head[..4].try_into()?) as usize;
        let end = pos
            .checked_add(12)
            .and_then(|v| v.checked_add(len))
            .context("PNG chunk length overflow")?;
        let bytes = data.get(pos..end).context("Truncated PNG data")?;
        let kind = &bytes[4..8];
        let payload = &bytes[8..8 + len];
        ensure!(
            crc32fast::hash(&bytes[4..8 + len]) == u32::from_be_bytes(bytes[8 + len..].try_into()?),
            "Corrupt PNG chunk"
        );
        chunks.push((kind, payload, bytes));
        pos = end;
        if kind == b"IEND" {
            ensure!(
                pos == data.len() && len == 0,
                "Unexpected trailing PNG bytes"
            );
            break;
        }
    }
    ensure!(
        chunks.first().is_some_and(|c| c.0 == b"IHDR")
            && chunks.last().is_some_and(|c| c.0 == b"IEND"),
        "Invalid PNG structure"
    );
    Ok(chunks)
}
fn strip_png(data: &[u8]) -> Result<(Option<Vec<u8>>, usize)> {
    let chunks = png_chunks(data)?;
    ensure!(!chunks.iter().any(|c| c.0 == b"dSIG"), "Signed PNG");
    let mut out = data[..8].to_vec();
    let mut n = 0;
    for (kind, payload, bytes) in chunks {
        match kind {
            b"tEXt" | b"zTXt" | b"iTXt" | b"tIME" => n += 1,
            b"eXIf" => match crate::strip_metadata::orientation_exif(payload) {
                Some(exif) if exif == payload => out.extend_from_slice(bytes),
                Some(exif) => {
                    push_chunk(&mut out, kind, &exif);
                    n += 1;
                }
                None => n += 1,
            },
            _ => out.extend_from_slice(bytes),
        }
    }
    Ok(((n > 0).then_some(out), n))
}
fn optimize_png(data: &[u8]) -> Result<Option<Vec<u8>>> {
    let chunks = png_chunks(data)?;
    if chunks.iter().any(|c| c.0 == b"dSIG") {
        return Ok(None);
    }
    let mut idat = Vec::new();
    let mut ended = false;
    for &(kind, payload, _) in &chunks {
        if kind == b"IDAT" {
            ensure!(!ended, "Non-consecutive PNG IDAT chunks");
            idat.extend_from_slice(payload);
        } else if !idat.is_empty() {
            ended = true;
        }
    }
    ensure!(!idat.is_empty(), "Missing PNG image data");
    let plain = inflate(&idat, MAX_INFLATE)?;
    let compressed = deflate(&plain)?;
    let mut out = data[..8].to_vec();
    let mut inserted = false;
    for &(kind, _, bytes) in &chunks {
        if kind == b"IDAT" {
            if !inserted {
                push_chunk(&mut out, kind, &compressed);
                inserted = true;
            }
        } else {
            out.extend_from_slice(bytes)
        }
    }
    Ok((out.len() < data.len()).then_some(out))
}
fn bounded_decoder(data: &[u8], format: ImageFormat) -> Result<impl ImageDecoder + '_> {
    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(32000);
    limits.max_image_height = Some(32000);
    limits.max_alloc = Some(400_000_000);
    reader.limits(limits);
    let decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    crate::images::check_dimensions(w, h)?;
    Ok(decoder)
}
fn decode_image(data: &[u8], format: ImageFormat) -> Result<image::DynamicImage> {
    Ok(image::DynamicImage::from_decoder(bounded_decoder(
        data, format,
    )?)?)
}
fn image_to_jpeg(data: &[u8], format: ImageFormat, quality: u8) -> Result<Option<Vec<u8>>> {
    if format == ImageFormat::Png {
        let chunks = png_chunks(data)?;
        if chunks
            .iter()
            .any(|c| matches!(c.0, b"acTL" | b"dSIG" | b"tRNS"))
        {
            return Ok(None);
        }
    } else if format == ImageFormat::Jpeg {
        if memchr::memmem::find(data, b"MPF\0").is_some()
            || crate::image_fast::jpeg(data.to_vec())?.is_none()
        {
            return Ok(None);
        }
    } else {
        return Ok(None);
    }
    let mut decoder = bounded_decoder(data, format)?;
    if !matches!(
        decoder.color_type(),
        image::ColorType::Rgb8 | image::ColorType::L8
    ) {
        return Ok(None);
    }
    let icc = decoder.icc_profile()?;
    let exif = decoder.exif_metadata()?;
    let im = image::DynamicImage::from_decoder(decoder)?;
    let mut bytes = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut bytes, quality);
    if let Some(profile) = icc {
        encoder.set_icc_profile(profile)?;
    }
    if let Some(exif) = exif {
        encoder.set_exif_metadata(exif)?;
    }
    encoder.encode(im.as_bytes(), im.width(), im.height(), im.color().into())?;
    let bytes = crate::jpeg_lossless::optimize(&bytes)
        .ok()
        .flatten()
        .unwrap_or(bytes);
    Ok((bytes.len() < data.len()).then_some(bytes))
}
fn optimize_image(
    data: &[u8],
    mode: Mode,
) -> Result<(Option<Vec<u8>>, Option<&'static str>, String)> {
    let format = image::guess_format(data).ok();
    if let Mode::Quality(q) = mode {
        if let Some(f @ (ImageFormat::Jpeg | ImageFormat::Png)) = format {
            if let Some(bytes) = image_to_jpeg(data, f, q)? {
                return Ok((
                    Some(bytes),
                    if f == ImageFormat::Png {
                        Some("jpg")
                    } else {
                        None
                    },
                    format!("JPEG quality {q}; lossy"),
                ));
            }
        }
    }
    match format {
        Some(ImageFormat::Png) => Ok((
            optimize_png(data)?,
            None,
            "lossless PNG stream optimization".into(),
        )),
        Some(f @ (ImageFormat::Bmp | ImageFormat::Pnm)) => {
            let im = decode_image(data, f)?;
            let mut bytes = Cursor::new(Vec::new());
            im.write_to(&mut bytes, ImageFormat::Png)?;
            let bytes = bytes.into_inner();
            // Verify the lossless conversion preserves decoded pixels (and color depth).
            let check = decode_image(&bytes, ImageFormat::Png)?;
            if check.color() == im.color()
                && check.dimensions() == im.dimensions()
                && check.as_bytes() == im.as_bytes()
                && bytes.len() < data.len()
            {
                Ok((
                    Some(bytes),
                    Some("png"),
                    "lossless PNG conversion (format metadata may differ)".into(),
                ))
            } else {
                Ok((None, None, "no smaller lossless conversion".into()))
            }
        }
        Some(ImageFormat::Jpeg) => match crate::jpeg_lossless::optimize(data) {
            Ok(Some(bytes)) => Ok((
                Some(bytes),
                None,
                "lossless JPEG Huffman optimization (original coefficients kept)".into(),
            )),
            Ok(None) => Ok((
                None,
                None,
                "JPEG already entropy-optimized; no smaller lossless result".into(),
            )),
            Err(_) => Ok((
                None,
                None,
                "JPEG structure not supported for safe lossless optimization".into(),
            )),
        },
        _ => Ok((
            None,
            None,
            "format kept unchanged; safe optimizer unavailable".into(),
        )),
    }
}
fn optimize_image_with_metadata(
    data: &[u8],
    mode: Mode,
    strip: bool,
) -> Result<(Option<Vec<u8>>, Option<&'static str>, String)> {
    if !strip {
        return optimize_image(data, mode);
    }
    let result = match image::guess_format(data).ok() {
        Some(ImageFormat::Jpeg) => crate::strip_metadata::jpeg(data),
        Some(ImageFormat::Png) => strip_png(data),
        _ => {
            let (candidate, ext, note) = optimize_image(data, mode)?;
            return Ok((
                candidate,
                ext,
                format!("{note}; metadata stripping unsupported for source format"),
            ));
        }
    };
    let (stripped, removed) = match result {
        Ok(v) => v,
        Err(e) => return Ok((None, None, format!("metadata stripping skipped: {e:#}"))),
    };
    let input = stripped.as_deref().unwrap_or(data);
    let (candidate, ext, note) = match optimize_image(input, mode) {
        Ok(v) => v,
        Err(e) if stripped.is_some() => (
            None,
            None,
            format!("metadata only; further compression skipped: {e:#}"),
        ),
        Err(e) => return Err(e),
    };
    let result = candidate.or(stripped);
    Ok((result,ext,format!("{note}; {removed} descriptive metadata item(s) removed (orientation/color data retained)")))
}
fn destination(folder: &Path, src: &Path, ext: Option<&str>) -> PathBuf {
    let stem = src.file_stem().unwrap_or_default().to_string_lossy();
    let ext = ext.map(str::to_owned).unwrap_or_else(|| {
        src.extension()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    });
    for n in 1.. {
        let name = if n == 1 {
            format!("{stem}_compressed")
        } else {
            format!("{stem}_compressed_{n}")
        };
        let p = folder.join(if ext.is_empty() {
            name
        } else {
            format!("{name}.{ext}")
        });
        if !p.exists() {
            return p;
        }
    }
    unreachable!()
}
pub fn run(
    files: Vec<PathBuf>,
    folder: PathBuf,
    pdf: bool,
    mode: Mode,
    strip_metadata: bool,
    progress: impl Fn(String) + Sync,
) -> Result<Report> {
    mode.validate()?;
    ensure!(!files.is_empty(), "Add files to compress");
    ensure!(folder.is_dir(), "Choose an existing output folder");
    let mut report = Report::default();
    let mut stats = Stats::default();
    let start = Instant::now();
    if let Mode::Quality(q) = mode {
        progress(if pdf {
            format!("Warning: PDF image-detail reduction is lossy (internal quality {q}); text and vectors are not rasterized.")
        } else {
            format!("Warning: JPEG quality {q} is lossy. Low settings may introduce visible artifacts and reduce scanned-text legibility.")
        });
    }
    // Batch up to four photographs (two PDFs), with an input byte budget.
    // Optimization runs concurrently; deterministic, collision-safe saves stay ordered.
    let mut offset = 0;
    while offset < files.len() {
        let mut end = offset;
        let mut total = 0u64;
        let max = if pdf { 2 } else { 4 };
        while end < files.len() && end - offset < max {
            let size = std::fs::metadata(&files[end]).map(|m| m.len()).unwrap_or(0);
            if end > offset && total.saturating_add(size) > 64 * 1024 * 1024 {
                break;
            }
            total = total.saturating_add(size);
            end += 1;
        }
        let group = &files[offset..end];
        let results: Vec<
            Result<(
                Vec<u8>,
                Option<Vec<u8>>,
                Option<&'static str>,
                usize,
                String,
            )>,
        > = group
            .par_iter()
            .map(|src| {
                let size = std::fs::metadata(src)?.len();
                ensure!(
                    size <= MAX_FILE,
                    "File exceeds 512 MiB compression safety limit"
                );
                let data = std::fs::read(src)?;
                let (candidate, ext, n, note) = if pdf {
                    let (c, m, n) = optimize_pdf(&data, mode, strip_metadata)?;
                    (c, None, n, m)
                } else {
                    let (c, e, m) = optimize_image_with_metadata(&data, mode, strip_metadata)?;
                    (c, e, 0, m)
                };
                Ok((data, candidate, ext, n, note))
            })
            .collect();
        for (src, prepared) in group.iter().zip(results) {
            let result = (|| -> Result<(PathBuf, u64, u64, usize, String, bool)> {
                let (data, candidate, ext, n, note) = prepared?;
                let candidate = candidate
                    .as_ref()
                    .filter(|b| strip_metadata || b.len() < data.len());
                let bytes = candidate.map(Vec::as_slice).unwrap_or(&data);
                let path = destination(&folder, src, if candidate.is_some() { ext } else { None });
                let mut tmp = tempfile::NamedTempFile::new_in(&folder)?;
                tmp.write_all(bytes)?;
                tmp.persist_noclobber(&path).map_err(|e| e.error)?;
                let note = if bytes.len() > data.len() {
                    format!("{note}; metadata stripping resulted in a larger PDF")
                } else {
                    note
                };
                Ok((
                    path,
                    data.len() as u64,
                    bytes.len() as u64,
                    n,
                    note,
                    bytes == data.as_slice(),
                ))
            })();
            match result {
                Ok((path, a, b, n, note, identical)) => {
                    let saved = if a == 0 {
                        0.
                    } else {
                        100. * (1. - b as f64 / a as f64)
                    };
                    progress(format!(
                        "{}: {} → {} bytes · {:.1}% saved · {}",
                        src.file_name().unwrap_or_default().to_string_lossy(),
                        a,
                        b,
                        saved,
                        if identical {
                            format!("unchanged ({note})")
                        } else {
                            note
                        }
                    ));
                    stats.input_bytes += a;
                    stats.output_bytes += b;
                    stats.unchanged += usize::from(identical);
                    report.files.push(path);
                    report.pages += n;
                }
                Err(e) => {
                    let m = format!("{}: {e:#}", src.display());
                    progress(format!("Warning: {m}"));
                    report.warnings.push(m);
                }
            }
        }
        offset = end;
    }
    ensure!(
        !report.files.is_empty(),
        "No files could be compressed; see activity"
    );
    report.build_time = start.elapsed();
    report.compression = Some(stats);
    Ok(report)
}
