use crate::engine::Report;
use anyhow::{ensure, Context, Result};
use image::{ImageDecoder, ImageReader};
use lopdf::{dictionary, Document, Object, Stream};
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
    progress(format!("Reading {} image file(s)…", files.len()));
    for path in &files {
        let start = Instant::now();
        let (im, multi) =
            decode(path).with_context(|| format!("Decoding image {}", path.display()))?;
        let (w, h) = im.dimensions();
        check_dimensions(w, h)?;
        bytes += std::fs::metadata(path)?.len();
        report.read_time += start.elapsed();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if multi {
            multiframe.push(name.to_string());
        }
        progress(format!("{name}: {w} × {h} pixels"));
        let start = Instant::now();
        // Flatten transparent pixels over white paper; use lossless RGB streams,
        // never re-encode photos with a lower JPEG quality.
        let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
        for pixel in im.into_raw().chunks_exact(4) {
            let alpha = pixel[3] as u16;
            for &v in &pixel[..3] {
                rgb.push(((v as u16 * alpha + 255 * (255 - alpha) + 127) / 255) as u8);
            }
        }
        let mut stream = Stream::new(
            dictionary! {
                "Type"=>"XObject","Subtype"=>"Image","Width"=>w as i64,"Height"=>h as i64,
                "ColorSpace"=>"DeviceRGB","BitsPerComponent"=>8
            },
            rgb,
        );
        stream.compress()?;
        let img = doc.add_object(stream);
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
        let content = format!(
            "q\n1 1 1 rg 0 0 {pw:.3} {ph:.3} re f\n{dw:.4} 0 0 {dh:.4} {:.4} {:.4} cm /Im0 Do\nQ\n",
            (pw - dw) / 2.,
            (ph - dh) / 2.
        );
        let content = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
        let page=doc.add_object(dictionary!{
            "Type"=>"Page","Parent"=>pages_root,"MediaBox"=>vec![Object::Integer(0),Object::Integer(0),Object::Real(pw),Object::Real(ph)],
            "Resources"=>dictionary!{"XObject"=>dictionary!{"Im0"=>img}},"Contents"=>content
        });
        kids.push(Object::Reference(page));
        report.pages += 1;
        report.build_time += start.elapsed();
    }
    doc.objects.insert(
        pages_root,
        Object::Dictionary(
            dictionary! {"Type"=>"Pages","Kids"=>Object::Array(kids),"Count"=>report.pages as i64},
        ),
    );
    let catalog = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>pages_root});
    doc.trailer.set("Root", catalog);
    let info=doc.add_object(dictionary!{"Producer"=>Object::string_literal("Paperflow 0.5.1"),"Title"=>Object::string_literal("Images to PDF")});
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
        "Timing: decode {:.3}s | build {:.3}s | write {:.3}s",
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
