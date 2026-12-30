use anyhow::{Context, Result};
use std::path::Path;
pub fn page_count(path: &Path) -> Result<usize> {
    let doc = lopdf::Document::load(path).with_context(|| format!("Reading {}", path.display()))?;
    anyhow::ensure!(!doc.is_encrypted(), "Encrypted PDFs are not supported");
    let n = doc.get_pages().len();
    anyhow::ensure!(n > 0, "No readable pages");
    Ok(n)
}
#[cfg(windows)]
pub use crate::native_windows::PdfRenderer as Renderer;
#[cfg(not(windows))]
pub struct Renderer {
    path: std::path::PathBuf,
    count: usize,
}
#[cfg(not(windows))]
impl Renderer {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self {
            path: path.to_owned(),
            count: page_count(path)?,
        })
    }
    pub fn count(&self) -> Result<usize> {
        Ok(self.count)
    }
    // Linux development/test build uses the local Poppler tool; the Windows
    // release uses the native WinRT renderer, no additional executable.
    pub fn render(&self, index: usize, max: u32) -> Result<image::RgbaImage> {
        let page = (index + 1).to_string();
        let output = std::process::Command::new("pdftoppm")
            .args([
                "-f",
                &page,
                "-l",
                &page,
                "-scale-to",
                &max.to_string(),
                "-singlefile",
                "-png",
            ])
            .arg(&self.path)
            .output()
            .context("Running PDF thumbnail renderer")?;
        anyhow::ensure!(
            output.status.success(),
            "Thumbnail render failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(
            image::load_from_memory_with_format(&output.stdout, image::ImageFormat::Png)?
                .to_rgba8(),
        )
    }
}
