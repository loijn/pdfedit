use anyhow::{ensure, Context, Result};
use std::path::Path;
use windows::{
    core::HSTRING,
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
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
