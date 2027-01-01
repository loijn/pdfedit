use anyhow::{ensure, Context, Result};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use windows::{
    core::HSTRING,
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Foundation::{AsyncStatus, IAsyncAction},
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapEncoder, BitmapPixelFormat, BitmapTransform,
        ColorManagementMode, ExifOrientationMode,
    },
    Storage::{FileAccessMode, StorageFile, Streams::InMemoryRandomAccessStream},
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

struct Apartment;
impl Apartment {
    fn initialize() -> Result<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.context("Initializing Windows Runtime")?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}
fn file(path: &Path) -> Result<StorageFile> {
    let path = std::path::absolute(path)?;
    Ok(StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.get()?)
}
pub struct PdfRenderer {
    doc: PdfDocument,
    _apartment: Apartment,
}
impl PdfRenderer {
    pub fn open(path: &Path) -> Result<Self> {
        let apartment = Apartment::initialize()?;
        let file = file(path)?;
        let doc = PdfDocument::LoadFromFileAsync(&file)?
            .get()
            .context("Windows could not open PDF preview")?;
        Ok(Self {
            doc,
            _apartment: apartment,
        })
    }
    pub fn count(&self) -> Result<usize> {
        Ok(self.doc.PageCount()? as usize)
    }
    pub fn render(&self, index: usize, max: u32) -> Result<image::RgbaImage> {
        let page = self.doc.GetPage(index.try_into()?)?;
        let size = page.Size()?;
        ensure!(
            size.Width.is_finite()
                && size.Height.is_finite()
                && size.Width > 0.
                && size.Height > 0.,
            "Invalid PDF page dimensions"
        );
        let scale = max as f32 / size.Width.max(size.Height);
        let opts = PdfPageRenderOptions::new()?;
        opts.SetDestinationWidth((size.Width * scale).round().max(1.) as u32)?;
        opts.SetDestinationHeight((size.Height * scale).round().max(1.) as u32)?;
        opts.SetBitmapEncoderId(BitmapEncoder::PngEncoderId()?)?;
        let stream = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&stream, &opts)?.get()?;
        stream.Seek(0)?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;
        let result = rgba(&decoder)?;
        page.Close()?;
        Ok(result)
    }
    pub fn render_region(
        &self,
        index: usize,
        region: crate::preview_pdf::Region,
    ) -> Result<image::RgbaImage> {
        self.render_region_cancellable(index, region, &AtomicBool::new(false))
    }
    pub fn render_region_cancellable(
        &self,
        index: usize,
        region: crate::preview_pdf::Region,
        cancel: &AtomicBool,
    ) -> Result<image::RgbaImage> {
        region.validate()?;
        let mut last = None;
        // Preserve 3x sampling, with the existing driver fallback. The native
        // PDF raster is opaque; uncompressed BMP avoids expensive PNG deflate
        // and inflate without changing rendered detail. PNG is a codec fallback.
        for samples in (1..=crate::preview_pdf::DETAIL_SAMPLES).rev() {
            for bmp in [true, false] {
                ensure!(!cancel.load(Ordering::Relaxed), "Preview superseded");
                match self.render_region_samples(index, region, samples, bmp, cancel) {
                    Ok(im) => return Ok(im),
                    Err(e) => last = Some(e),
                }
            }
        }
        Err(last.context("No supported detail sampling mode")?)
    }
    fn render_region_samples(
        &self,
        index: usize,
        region: crate::preview_pdf::Region,
        samples: u32,
        bmp: bool,
        cancel: &AtomicBool,
    ) -> Result<image::RgbaImage> {
        use crate::preview_pdf::resolve_detail;
        let p = region.padded();
        let page = self.doc.GetPage(index.try_into()?)?;
        let size = page.Size()?;
        ensure!(
            size.Width.is_finite()
                && size.Height.is_finite()
                && size.Width > 0.
                && size.Height > 0.,
            "Invalid PDF dimensions"
        );
        // SourceRect is in native page DIPs, destination dimensions in pixels.
        let sx = size.Width / p.full[0] as f32;
        let sy = size.Height / p.full[1] as f32;
        let opts = PdfPageRenderOptions::new()?;
        let x = p.origin[0] as f32 * sx;
        let y = p.origin[1] as f32 * sy;
        opts.SetSourceRect(windows::Foundation::Rect {
            X: x,
            Y: y,
            Width: (p.size[0] as f32 * sx).min(size.Width - x),
            Height: (p.size[1] as f32 * sy).min(size.Height - y),
        })?;
        opts.SetDestinationWidth(p.size[0] * samples)?;
        opts.SetDestinationHeight(p.size[1] * samples)?;
        opts.SetBitmapEncoderId(if bmp {
            BitmapEncoder::BmpEncoderId()?
        } else {
            BitmapEncoder::PngEncoderId()?
        })?;
        // Keep a white background and preserve the native renderer's antialiasing.
        let stream = InMemoryRandomAccessStream::new()?;
        let operation = page.RenderWithOptionsToStreamAsync(&stream, &opts)?;
        wait_render(&operation, cancel)?;
        ensure!(!cancel.load(Ordering::Relaxed), "Preview superseded");
        stream.Seek(0)?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;
        let im = rgba(&decoder)?;
        page.Close()?;
        ensure!(!cancel.load(Ordering::Relaxed), "Preview superseded");
        resolve_detail(im, region, p, samples)
    }
}
fn wait_render(op: &IAsyncAction, cancel: &AtomicBool) -> Result<()> {
    while op.Status()? == AsyncStatus::Started {
        if cancel.load(Ordering::Relaxed) {
            let _ = op.Cancel();
            // Let the driver finish cancelling before reusing this renderer.
            let _ = op.get();
            anyhow::bail!("Preview superseded");
        }
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    op.get()?;
    Ok(())
}
fn rgba(decoder: &BitmapDecoder) -> Result<image::RgbaImage> {
    let w = decoder.OrientedPixelWidth()?;
    let h = decoder.OrientedPixelHeight()?;
    crate::images::check_dimensions(w, h)?;
    let transform = BitmapTransform::new()?;
    let provider = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Straight,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::ColorManageToSRgb,
        )?
        .get()?;
    let bytes = provider.DetachPixelData()?.to_vec();
    image::RgbaImage::from_raw(w, h, bytes).context("Unexpected Windows image pixel layout")
}
pub fn decode_image(path: &Path) -> Result<(image::RgbaImage, u32)> {
    let _apartment = Apartment::initialize()?;
    let file = file(path)?;
    let stream = file.OpenAsync(FileAccessMode::Read)?.get()?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?
        .get()
        .context("Windows has no compatible image decoder for this file")?;
    let frames = decoder.FrameCount()?;
    let pixels = rgba(&decoder)?;
    Ok((pixels, frames))
}
