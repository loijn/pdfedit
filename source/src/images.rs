use crate::engine::Report;
use crate::image_fast::{self, PreparedImage};
use anyhow::{ensure, Context, Result};
use image::{metadata::Orientation, ImageDecoder, ImageReader};
use lopdf::{dictionary, Document, Object, Stream};
use rayon::prelude::*;
use std::{
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    time::Instant,
};
use tempfile::NamedTempFile;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageSize {
    A4,
    Image,
}
pub const EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "bmp", "dib", "tif", "tiff", "ico", "pnm", "pbm", "pgm",
    "ppm", "pam", "tga", "dds", "hdr", "ff", "farbfeld", "gif", "webp", "heic", "heif", "avif",
    "wdp", "jxr", "hdp", "exr", "qoi", "raw", "dng", "cr2", "nef", "arw", "orf", "rw2",
];
pub fn check_dimensions(w: u32, h: u32) -> Result<()> {
    ensure!(
        w > 0 && h > 0 && w <= 32000 && h <= 32000 && (w as u64) * (h as u64) <= 100_000_000,
        "Image dimensions exceed the 100-megapixel safety limit"
    );
    Ok(())
}
fn rust_decode(path: &Path) -> Result<image::RgbaImage> {
    let mut reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(32000);
    limits.max_image_height = Some(32000);
    limits.max_alloc = Some(800_000_000);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    check_dimensions(w, h)?;
    let orientation = decoder.orientation()?;
    let mut decoded = image::DynamicImage::from_decoder(decoder)?;
    decoded.apply_orientation(orientation);
    Ok(decoded.into_rgba8())
}
fn decode(path: &Path) -> Result<(image::RgbaImage, bool)> {
    // For multi-frame formats and Windows codec-dependent formats, the native
    // decoder is preferred to detect animation or additional TIFF pages.
    #[cfg(windows)]
    if path.extension().is_some_and(|s| {
        ["gif", "tif", "tiff", "heic", "heif", "avif", "ico", "webp"]
            .iter()
            .any(|x| s.eq_ignore_ascii_case(x))
    }) {
        if let Ok((im, n)) = crate::native_windows::decode_image(path) {
            return Ok((im, n > 1));
        }
    }
    match rust_decode(path) {
        Ok(im) => Ok((
            im,
            path.extension().is_some_and(|s| {
                ["tif", "tiff", "ico"]
                    .iter()
                    .any(|x| s.eq_ignore_ascii_case(x))
            }),
        )),
        #[cfg(windows)]
        Err(e) => crate::native_windows::decode_image(path)
            .map(|(im, n)| (im, n > 1))
            .map_err(|w| anyhow::anyhow!("No supported image decoder: {e}; Windows codec: {w}")),
        #[cfg(not(windows))]
        Err(e) => Err(e),
    }
}
/// Display-only preview. Respect orientation, prefer color-managed Windows
/// codecs when available, and cap the GPU texture size without modifying output.
pub fn comparison_preview(path: &Path, max_edge: u32) -> Result<image::RgbaImage> {
    #[cfg(windows)]
    let im = crate::native_windows::decode_image(path)
        .map(|v| v.0)
        .or_else(|_| decode(path).map(|v| v.0))?;
    #[cfg(not(windows))]
    let im = decode(path)?.0;
    let (w, h) = im.dimensions();
    let scale = (max_edge as f64 / w.max(h) as f64)
        .min((12_000_000.0 / (w as f64 * h as f64)).sqrt())
        .min(1.);
    if scale < 1.0 {
        Ok(image::imageops::resize(
            &im,
            (w as f64 * scale).round().max(1.) as u32,
            (h as f64 * scale).round().max(1.) as u32,
            image::imageops::FilterType::Lanczos3,
        ))
    } else {
        Ok(im)
    }
}
fn prepare(path: &Path) -> Result<PreparedImage> {
    // Read only possible compressed passthrough inputs, then fall back to
    // the normal native/Rust decoders for other formats or unsupported variants.
    let ext = path.extension().unwrap_or_default();
    if ["jpg", "jpeg", "jpe", "jfif", "png"]
        .iter()
        .any(|e| ext.eq_ignore_ascii_case(e))
    {
        let data = std::fs::read(path)?;
        if data.starts_with(&[0xff, 0xd8]) {
            if let Some(prepared) = image_fast::jpeg(data)? {
                return Ok(prepared);
            }
        } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            if let Some(prepared) = image_fast::png(data)? {
                return Ok(prepared);
            }
        }
    }
    let (im, multi) = decode(path)?;
    let (w, h) = im.dimensions();
    check_dimensions(w, h)?;
    let input_bytes = std::fs::metadata(path)?.len();
    // Keep fallback conversion lossless but avoid lopdf's slow level-9
    // compression. Opaque pixels bypass alpha arithmetic.
    let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
    for pixel in im.into_raw().chunks_exact(4) {
        match pixel[3] {
            255 => rgb.extend_from_slice(&pixel[..3]),
            0 => rgb.extend_from_slice(&[255, 255, 255]),
            alpha => {
                let a = alpha as u16;
                for &v in &pixel[..3] {
                    rgb.push(((v as u16 * a + 255 * (255 - a) + 127) / 255) as u8);
                }
            }
        }
    }
    let mut d = dictionary! {"Type"=>"XObject","Subtype"=>"Image","Width"=>w as i64,"Height"=>h as i64,"ColorSpace"=>"DeviceRGB","BitsPerComponent"=>8};
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&rgb)?;
    let compressed = encoder.finish()?;
    let stream = if compressed.len() + 19 < rgb.len() {
        d.set("Filter", "FlateDecode");
        Stream::new(d, compressed)
    } else {
        Stream::new(d, rgb)
    };
    Ok(PreparedImage {
        stream,
        w,
        h,
        orientation: Orientation::NoTransforms,
        mode: "lossless conversion",
        multi,
        input_bytes,
    })
}

pub fn convert(
    files: Vec<PathBuf>,
    output: PathBuf,
    size: PageSize,
    progress: impl Fn(String) + Sync,
) -> Result<Report> {
    ensure!(!files.is_empty(), "Add at least one image");
    ensure!(
        output
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("pdf")),
        "Choose a PDF output filename"
    );
    ensure!(
        !output.exists(),
        "Output already exists: {}",
        output.display()
    );
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    ensure!(parent.is_dir(), "Output directory does not exist");
    let mut report = Report::default();
    let mut doc = Document::with_version("1.7");
    let pages_root = doc.new_object_id();
    let mut kids = Vec::with_capacity(files.len());
    let mut multiframe = Vec::new();
    let mut bytes = 0u64;
    // Fixed-size ordered batches allow parallel decode/compression without
    // creating one full-size pixel buffer for every source at once.
    let workers = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .min(4)
        .min(files.len());
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(workers)
        .build()?;
    progress(format!(
        "Preparing {} image file(s) (up to {workers} in parallel)…",
        files.len()
    ));
    let mut direct = 0usize;
    for batch in files.chunks(workers) {
        let start = Instant::now();
        let prepared: Vec<Result<PreparedImage>> = pool.install(|| {
            batch
                .par_iter()
                .map(|path| {
                    prepare(path).with_context(|| format!("Decoding image {}", path.display()))
                })
                .collect()
        });
        report.read_time += start.elapsed();
        for (path, prepared) in batch.iter().zip(prepared) {
            let im = prepared?;
            let (w, h) = image_fast::oriented_dimensions(im.w, im.h, im.orientation);
            bytes += im.input_bytes;
            if im.multi {
                multiframe.push(
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                );
            }
            if im.mode.ends_with("direct") {
                direct += 1;
            }
            progress(format!(
                "[{}/{}] {}: {w} × {h} · {}",
                report.pages + 1,
                files.len(),
                path.file_name().unwrap_or_default().to_string_lossy(),
                im.mode
            ));
            let start = Instant::now();
            let orientation = im.orientation;
            let img = doc.add_object(im.stream);
            let (pw, ph, margin) = match size {
                PageSize::A4 => {
                    if w > h {
                        (841.89f32, 595.28f32, 18.)
                    } else {
                        (595.28, 841.89, 18.)
                    }
                }
                PageSize::Image => {
                    let scale = (14400. / w.max(h) as f32).min(1.);
                    (w as f32 * scale, h as f32 * scale, 0.)
                }
            };
            let scale = ((pw - 2. * margin) / w as f32).min((ph - 2. * margin) / h as f32);
            let dw = w as f32 * scale;
            let dh = h as f32 * scale;
            let [a, b, c, d, e, f] =
                image_fast::matrix(orientation, dw, dh, (pw - dw) / 2., (ph - dh) / 2.);
            let content=format!("q\n1 1 1 rg 0 0 {pw:.3} {ph:.3} re f\n{a:.4} {b:.4} {c:.4} {d:.4} {e:.4} {f:.4} cm /Im0 Do\nQ\n");
            let content = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
            let page=doc.add_object(dictionary!{
            "Type"=>"Page","Parent"=>pages_root,"MediaBox"=>vec![Object::Integer(0),Object::Integer(0),Object::Real(pw),Object::Real(ph)],
            "Resources"=>dictionary!{"XObject"=>dictionary!{"Im0"=>img}},"Contents"=>content
        });
            kids.push(Object::Reference(page));
            report.pages += 1;
            report.build_time += start.elapsed();
        }
    }
    progress(format!(
        "{direct} of {} images embedded directly; {} converted losslessly.",
        files.len(),
        files.len() - direct
    ));
    doc.objects.insert(
        pages_root,
        Object::Dictionary(
            dictionary! {"Type"=>"Pages","Kids"=>Object::Array(kids),"Count"=>report.pages as i64},
        ),
    );
    let catalog = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages_root});
    doc.trailer.set("Root", catalog);
    let info=doc.add_object(dictionary!{"Producer"=>Object::string_literal("Paperflow 0.14.1"),"Title"=>Object::string_literal("Images to PDF")});
    doc.trailer.set("Info", info);
    let start = Instant::now();
    let mut tmp = NamedTempFile::new_in(parent)?;
    {
        let mut w = BufWriter::with_capacity(256 * 1024, tmp.as_file_mut());
        doc.save_to(&mut w)?;
        w.flush()?;
    }
    tmp.persist_noclobber(&output)
        .map_err(|e| e.error)
        .with_context(|| format!("Saving {}", output.display()))?;
    report.write_time = start.elapsed();
    if !multiframe.is_empty() {
        report.warnings.push(format!(
            "{} potentially multi-frame image(s): first image/frame only; retain original files.",
            multiframe.len()
        ));
    }
    progress(format!(
        "Timing: prepare {:.3}s | assemble {:.3}s | write {:.3}s",
        report.read_time.as_secs_f64(),
        report.build_time.as_secs_f64(),
        report.write_time.as_secs_f64()
    ));
    progress(format!(
        "Size: {bytes} bytes input → {} bytes output",
        std::fs::metadata(&output)?.len()
    ));
    report.files.push(output);
    Ok(report)
}
