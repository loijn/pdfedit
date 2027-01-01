use anyhow::{Context, Result};
use std::path::Path;

// A region in the virtual full-page physical-pixel grid. Only this bounded
// region is rasterized, even when the virtual page is many thousands of pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Region {
    pub full: [u32; 2],
    pub origin: [u32; 2],
    pub size: [u32; 2],
}
impl Region {
    pub fn validate(self) -> Result<()> {
        for a in 0..2 {
            anyhow::ensure!(
                self.full[a] > 0
                    && self.full[a] <= 1_000_000
                    && self.size[a] > 0
                    && self.size[a] <= 1024
                    && self.origin[a].saturating_add(self.size[a]) <= self.full[a],
                "Invalid preview region"
            );
        }
        Ok(())
    }
    // Include a two-pixel bleed to avoid clipping antialiasing at tile edges.
    pub fn padded(self) -> Self {
        let mut r = self;
        for a in 0..2 {
            r.origin[a] = self.origin[a].saturating_sub(2);
            r.size[a] = (self.origin[a] + self.size[a] + 2).min(self.full[a]) - r.origin[a];
        }
        r
    }
}
pub const DETAIL_SAMPLES: u32 = 3;
// Exact 3x3 area sampling onto the physical display pixel grid, with an
// opaque white backdrop. No second arbitrary scaling of small text.
pub fn resolve_detail(
    im: image::RgbaImage,
    region: Region,
    padded: Region,
    samples: u32,
) -> Result<image::RgbaImage> {
    anyhow::ensure!(
        im.width() == padded.size[0] * samples && im.height() == padded.size[1] * samples,
        "PDF renderer returned unexpected crop dimensions"
    );
    let [w, h] = region.size;
    let x0 = (region.origin[0] - padded.origin[0]) * samples;
    let y0 = (region.origin[1] - padded.origin[1]) * samples;
    let n = samples * samples;
    let stride = im.width() as usize * 4;
    let raw = im.as_raw();
    let mut out = vec![255u8; w as usize * h as usize * 4];
    for y in 0..h {
        for x in 0..w {
            let mut rgb = [0u32; 3];
            for dy in 0..samples {
                for dx in 0..samples {
                    let i = (y0 + y * samples + dy) as usize * stride
                        + (x0 + x * samples + dx) as usize * 4;
                    let a = raw[i + 3] as u32;
                    for c in 0..3 {
                        rgb[c] += if a == 255 {
                            raw[i + c] as u32
                        } else {
                            (raw[i + c] as u32 * a + 255 * (255 - a) + 127) / 255
                        };
                    }
                }
            }
            let i = (y * w + x) as usize * 4;
            for c in 0..3 {
                out[i + c] = ((rgb[c] + n / 2) / n) as u8;
            }
        }
    }
    Ok(image::RgbaImage::from_raw(w, h, out).context("Invalid detail bitmap")?)
}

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
                "-cropbox",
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
    pub fn render_region(&self, index: usize, region: Region) -> Result<image::RgbaImage> {
        self.render_region_cancellable(index, region, &std::sync::atomic::AtomicBool::new(false))
    }
    pub fn render_region_cancellable(
        &self,
        index: usize,
        region: Region,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<image::RgbaImage> {
        use std::sync::atomic::Ordering;
        anyhow::ensure!(!cancel.load(Ordering::Relaxed), "Preview superseded");
        region.validate()?;
        let p = region.padded();
        let s = DETAIL_SAMPLES;
        let page = (index + 1).to_string();
        let mut command = std::process::Command::new("pdftoppm");
        command
            .args([
                "-f",
                &page,
                "-l",
                &page,
                "-cropbox",
                "-scale-to-x",
                &(p.full[0] * s).to_string(),
                "-scale-to-y",
                &(p.full[1] * s).to_string(),
                "-x",
                &(p.origin[0] * s).to_string(),
                "-y",
                &(p.origin[1] * s).to_string(),
                "-W",
                &(p.size[0] * s).to_string(),
                "-H",
                &(p.size[1] * s).to_string(),
                "-singlefile",
                "-png",
            ])
            .arg(&self.path);
        let output =
            cancellable_output(&mut command, cancel).context("Running cropped PDF renderer")?;
        anyhow::ensure!(
            output.status.success(),
            "PDF crop failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let im = image::load_from_memory_with_format(&output.stdout, image::ImageFormat::Png)?
            .to_rgba8();
        // Poppler rounding can make the last row or column one sample shorter.
        let im = if im.dimensions() != (p.size[0] * s, p.size[1] * s) {
            anyhow::ensure!(
                im.width().abs_diff(p.size[0] * s) <= 2 && im.height().abs_diff(p.size[1] * s) <= 2,
                "Unexpected crop dimensions"
            );
            image::imageops::resize(
                &im,
                p.size[0] * s,
                p.size[1] * s,
                image::imageops::FilterType::Triangle,
            )
        } else {
            im
        };
        resolve_detail(im, region, p, s)
    }
}

#[cfg(not(windows))]
fn cancellable_output(
    command: &mut std::process::Command,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<std::process::Output> {
    use std::{io::Read, process::Stdio, sync::atomic::Ordering, time::Duration};
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdout = child.stdout.take().context("Missing PDF renderer stdout")?;
    let mut stderr = child.stderr.take().context("Missing PDF renderer stderr")?;
    std::thread::scope(|scope| {
        let out = scope.spawn(move || {
            let mut data = Vec::new();
            stdout.read_to_end(&mut data).map(|_| data)
        });
        let err = scope.spawn(move || {
            let mut data = Vec::new();
            stderr.read_to_end(&mut data).map(|_| data)
        });
        let status = loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                anyhow::bail!("Preview superseded");
            }
            if let Some(status) = child.try_wait()? {
                break status;
            }
            std::thread::sleep(Duration::from_millis(3));
        };
        Ok(std::process::Output {
            status,
            stdout: out
                .join()
                .map_err(|_| anyhow::anyhow!("Renderer reader stopped"))??,
            stderr: err
                .join()
                .map_err(|_| anyhow::anyhow!("Renderer reader stopped"))??,
        })
    })
}
