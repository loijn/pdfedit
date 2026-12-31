// Descriptive metadata only. Do not alter image samples, color profiles,
// orientation, attachments, or structural data. Not a forensic sanitizer.
use anyhow::{ensure, Context, Result};
use image::metadata::Orientation;
use lopdf::{Dictionary, Document, Object};

/// Minimal TIFF payload retaining only the orientation entry.
pub(crate) fn orientation_exif(raw: &[u8]) -> Option<Vec<u8>> {
    let o = Orientation::from_exif_chunk(raw)?.to_exif();
    if o == 1 {
        return None;
    }
    let mut out = b"II\x2a\x00\x08\x00\x00\x00\x01\x00\x12\x01\x03\x00\x01\x00\x00\x00".to_vec();
    out.extend_from_slice(&[o, 0, 0, 0, 0, 0, 0, 0]);
    Some(out)
}
fn jpeg_segment(out: &mut Vec<u8>, marker: u8, data: &[u8]) -> Result<()> {
    let len = u16::try_from(data.len() + 2)?;
    out.extend_from_slice(&[0xff, marker]);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(data);
    Ok(())
}
/// Preserve entropy scan bytes verbatim, including restarts. Refuse protected
/// or multi-picture JPEGs and any trailing payload (e.g. motion photos).
pub(crate) fn jpeg(data: &[u8]) -> Result<(Option<Vec<u8>>, usize)> {
    ensure!(data.starts_with(&[0xff, 0xd8]), "Not JPEG");
    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(&data[..2]);
    let mut pos = 2;
    let mut removed = 0;
    let mut seen_scan = false;
    while pos < data.len() {
        let start = pos;
        ensure!(data[pos] == 0xff, "Invalid JPEG marker");
        while data.get(pos) == Some(&0xff) {
            pos += 1;
        }
        let marker = *data.get(pos).context("Truncated JPEG marker")?;
        pos += 1;
        if marker == 0xd9 {
            ensure!(
                seen_scan && pos == data.len(),
                "JPEG has trailing or auxiliary payload"
            );
            out.extend_from_slice(&data[start..pos]);
            return Ok(((removed > 0).then_some(out), removed));
        }
        ensure!(
            !matches!(marker, 0 | 1 | 0xd0..=0xd8),
            "Unsupported JPEG marker"
        );
        let len = u16::from_be_bytes(
            data.get(pos..pos + 2)
                .context("Truncated JPEG length")?
                .try_into()?,
        ) as usize;
        ensure!(len >= 2, "Invalid JPEG length");
        let end = pos.checked_add(len).context("JPEG size overflow")?;
        let p = data.get(pos + 2..end).context("Truncated JPEG segment")?;
        pos = end;
        ensure!(
            marker != 0xeb && !(marker == 0xe2 && p.starts_with(b"MPF\0")),
            "Protected or multi-picture JPEG"
        );
        match marker {
            0xe1 if p.starts_with(b"Exif\0\0") => {
                if let Some(minimal) = orientation_exif(&p[6..]) {
                    let mut exif = b"Exif\0\0".to_vec();
                    exif.extend_from_slice(&minimal);
                    if exif != p {
                        jpeg_segment(&mut out, marker, &exif)?;
                        removed += 1;
                    } else {
                        out.extend_from_slice(&data[start..end]);
                    }
                } else {
                    removed += 1;
                }
            }
            0xe1 if p.starts_with(b"http://ns.adobe.com/xap/1.0/\0")
                || p.starts_with(b"http://ns.adobe.com/xmp/extension/\0") =>
            {
                removed += 1
            }
            0xed if p.starts_with(b"Photoshop 3.0\0") => removed += 1,
            0xec if p.starts_with(b"Ducky") => removed += 1,
            0xfe => removed += 1,
            0xe0 if p.starts_with(b"JFXX\0") => removed += 1,
            0xe0 if p.starts_with(b"JFIF\0") && p.len() > 14 => {
                let mut head = p[..14].to_vec();
                head[12] = 0;
                head[13] = 0;
                jpeg_segment(&mut out, marker, &head)?;
                removed += 1;
            }
            0xda => {
                seen_scan = true;
                out.extend_from_slice(&data[start..end]);
                let scan_start = pos;
                loop {
                    let Some(rel) = memchr::memchr(0xff, &data[pos..]) else {
                        anyhow::bail!("Unterminated JPEG entropy")
                    };
                    let at = pos + rel;
                    pos = at + 1;
                    while data.get(pos) == Some(&0xff) {
                        pos += 1;
                    }
                    let m = *data.get(pos).context("Truncated JPEG scan")?;
                    if m == 0 || (0xd0..=0xd7).contains(&m) {
                        pos += 1;
                    } else {
                        out.extend_from_slice(&data[scan_start..at]);
                        pos = at;
                        break;
                    }
                }
            }
            _ => out.extend_from_slice(&data[start..end]),
        }
    }
    anyhow::bail!("Missing JPEG end")
}
fn dict(d: &mut Dictionary) -> usize {
    let mut n = 0;
    // Keep attached invoice XML and attachment descriptions/data untouched.
    if matches!(
        d.get(b"Type").and_then(Object::as_name).ok(),
        Some(b"Filespec" | b"EmbeddedFile")
    ) {
        return 0;
    }
    if d.remove(b"Metadata").is_some() {
        n += 1;
    }
    for (_, v) in d.iter_mut() {
        n += object(v);
    }
    n
}
fn object(o: &mut Object) -> usize {
    match o {
        Object::Dictionary(d) => dict(d),
        Object::Array(v) => v.iter_mut().map(object).sum(),
        Object::Stream(s) => dict(&mut s.dict),
        _ => 0,
    }
}
pub(crate) fn pdf(doc: &mut Document) -> usize {
    let mut n = usize::from(doc.trailer.remove(b"Info").is_some());
    for o in doc.objects.values_mut() {
        n += object(o);
    }
    n
}
