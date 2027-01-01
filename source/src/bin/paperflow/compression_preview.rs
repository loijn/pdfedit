// Comparison uses an actual temporary result from the same compression engine
// used for export. Two synchronized views show the selected page or image.
use super::page_editor::{region_rect, snap_to_pixels, visible_regions};
use super::preview_tiles::{color_image, texture_bytes, TilePool};
use super::*;
use paperflow::compress::Mode;
use paperflow::preview_pdf::Region;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex},
};
const BASE_EDGE: u32 = 1200;
const PAIR_CACHE_BYTES: usize = 48 * 1024 * 1024;
const DETAIL_CACHE_BYTES: usize = 64 * 1024 * 1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
struct CompareTile {
    side: usize,
    page: usize,
    region: Region,
}
enum TileSource {
    Pdf([paperflow::preview_pdf::Renderer; 2]),
    Image([Arc<image::RgbaImage>; 2]),
}
type CachedImage = Arc<image::RgbaImage>;
#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    path: PathBuf,
    len: u64,
    modified: std::time::SystemTime,
}
impl Stamp {
    fn read(path: &Path) -> Option<Self> {
        let m = std::fs::metadata(path).ok()?;
        Some(Self {
            path: path.to_owned(),
            len: m.len(),
            modified: m.modified().ok()?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Options {
    pub pdf: bool,
    pub mode: Mode,
    pub strip: bool,
}
fn options(pdf: bool, preset: u8, lossy: bool, q: u8, strip: bool) -> Options {
    Options {
        pdf,
        mode: if pdf {
            match preset {
                1 => Mode::Quality(80),
                2 => Mode::Quality(45),
                _ => Mode::Lossless,
            }
        } else if lossy {
            Mode::Quality(q)
        } else {
            Mode::Lossless
        },
        strip,
    }
}
struct Prepared {
    _folder: tempfile::TempDir,
    source: PathBuf,
    output: PathBuf,
    settings: Options,
    before: u64,
    after: u64,
    pages: usize,
    note: String,
}
struct Rendered {
    prepared: Arc<Prepared>,
    page: usize,
    before: CachedImage,
    after: CachedImage,
    stamp: Option<Stamp>,
}
fn render_one(path: &Path, pdf: bool, page: usize, max: u32) -> Result<CachedImage> {
    let im = if pdf {
        let r = paperflow::preview_pdf::Renderer::open(path)?;
        anyhow::ensure!(page < r.count()?, "Preview page is not available");
        // First paint a smaller whole-page fallback. Native tiles then
        // render at exact physical display resolution, including high zoom.
        r.render(page, max.min(BASE_EDGE))?
    } else {
        paperflow::images::comparison_preview(path, max)?
    };
    Ok(Arc::new(im))
}
fn render_pair(prepared: Arc<Prepared>, page: usize, max: u32) -> Result<Rendered> {
    // Each renderer lives on its own thread / COM apartment.
    let (before, after) = thread::scope(|scope| {
        let a = scope.spawn(|| render_one(&prepared.source, prepared.settings.pdf, page, max));
        let b = render_one(&prepared.output, prepared.settings.pdf, page, max);
        Ok::<_, anyhow::Error>((
            a.join()
                .map_err(|_| anyhow!("Original renderer stopped"))??,
            b?,
        ))
    })?;
    Ok(Rendered {
        prepared,
        page,
        before,
        after,
        stamp: None,
    })
}
// Match the framebuffer's previous white-backdrop blend, but make the
// display texture opaque before painting. Per-tile backdrop rectangles used
// to draw an anti-aliased white fringe over already painted adjacent tiles.
fn opaque_image(im: &image::RgbaImage) -> egui::ColorImage {
    let mut image = color_image(im);
    for c in &mut image.pixels {
        if c.a() != 255 {
            *c = Color32::WHITE.blend(*c);
        }
    }
    image
}
// A two-source-pixel bleed ensures the bilinear filter samples the real
// neighbouring image pixels at tile edges, rather than clamping at each crop.
fn image_tile(im: &image::RgbaImage, r: Region) -> Result<egui::ColorImage> {
    r.validate()?;
    anyhow::ensure!(
        im.dimensions() == (r.full[0], r.full[1]),
        "Image tile grid changed"
    );
    let p = r.padded();
    Ok(opaque_image(
        &image::imageops::crop_imm(im, p.origin[0], p.origin[1], p.size[0], p.size[1]).to_image(),
    ))
}
fn image_tile_geometry(image: Rect, r: Region) -> (Rect, Rect) {
    let full = vec2(r.full[0] as f32, r.full[1] as f32);
    let pos = |x: u32, y: u32| image.min + vec2(x as f32, y as f32) / full * image.size();
    // Both neighbours calculate their shared edge from the same source
    // coordinate, rather than adding a separately rounded tile width.
    let draw = Rect::from_min_max(
        pos(r.origin[0], r.origin[1]),
        pos(r.origin[0] + r.size[0], r.origin[1] + r.size[1]),
    );
    let p = r.padded();
    let extent = vec2(p.size[0] as f32, p.size[1] as f32);
    let offset = vec2(
        (r.origin[0] - p.origin[0]) as f32,
        (r.origin[1] - p.origin[1]) as f32,
    );
    let uv = Rect::from_min_max(
        (offset / extent).to_pos2(),
        ((offset + vec2(r.size[0] as f32, r.size[1] as f32)) / extent).to_pos2(),
    );
    (draw, uv)
}
fn base(im: &image::RgbaImage) -> egui::ColorImage {
    let (w, h) = im.dimensions();
    if w.max(h) > BASE_EDGE {
        let scale = BASE_EDGE as f64 / w.max(h) as f64;
        // Quick whole-frame overview; full detail stays in decoded source
        // pixels and will be uploaded only for visible areas.
        opaque_image(&image::imageops::thumbnail(
            im,
            (w as f64 * scale).round().max(1.) as u32,
            (h as f64 * scale).round().max(1.) as u32,
        ))
    } else {
        opaque_image(im)
    }
}
fn prepare_progress(
    path: PathBuf,
    settings: Options,
    max: u32,
    reuse: Option<CachedImage>,
    on_original: impl FnOnce(egui::ColorImage, Vec2) + Send,
) -> Result<Rendered> {
    let initial_stamp = Stamp::read(&path);
    thread::scope(|scope| {
        // The source is independent of compression. Decode/render it while
        // the actual export engine creates the temporary result.
        let source = path.clone();
        let original = scope.spawn(move || {
            let before = match reuse {
                Some(im) => im,
                None => render_one(&source, settings.pdf, 0, max)?,
            };
            let size = vec2(before.width() as f32, before.height() as f32);
            on_original(base(&before), size);
            Ok::<_, anyhow::Error>(before)
        });
        let folder = tempfile::tempdir().context("Creating temporary comparison workspace")?;
        let logs = Mutex::new(Vec::new());
        let report = paperflow::compress::run(
            vec![path.clone()],
            folder.path().to_owned(),
            settings.pdf,
            settings.mode,
            settings.strip,
            |s| {
                if let Ok(mut lines) = logs.lock() {
                    lines.push(s);
                }
            },
        )?;
        let stats = report.compression.context("No compression result")?;
        let output = report
            .files
            .into_iter()
            .next()
            .context("No preview result")?;
        let note = logs
            .into_inner()
            .unwrap_or_default()
            .into_iter()
            .last()
            .unwrap_or_default();
        let after = render_one(&output, settings.pdf, 0, max)?;
        let before = original
            .join()
            .map_err(|_| anyhow!("Original renderer stopped"))??;
        let p = Arc::new(Prepared {
            _folder: folder,
            source: path,
            output,
            settings,
            before: stats.input_bytes,
            after: stats.output_bytes,
            pages: if settings.pdf { report.pages } else { 1 },
            note,
        });
        let stamp = initial_stamp.filter(|s| Stamp::read(&p.source).as_ref() == Some(s));
        Ok(Rendered {
            prepared: p,
            page: 0,
            before,
            after,
            stamp,
        })
    })
}
#[cfg(not(windows))]
fn prepare(path: PathBuf, settings: Options, max: u32) -> Result<Rendered> {
    prepare_progress(path, settings, max, None, |_, _| {})
}
struct DisplayPair {
    prepared: Arc<Prepared>,
    page: usize,
    pixels: [egui::ColorImage; 2],
    sizes: [Vec2; 2],
    full_images: Option<[CachedImage; 2]>,
    original: CachedImage,
    stamp: Option<Stamp>,
}
impl From<Rendered> for DisplayPair {
    fn from(r: Rendered) -> Self {
        let sizes = [
            vec2(r.before.width() as f32, r.before.height() as f32),
            vec2(r.after.width() as f32, r.after.height() as f32),
        ];
        let pixels = [base(&r.before), base(&r.after)];
        let full_images = (!r.prepared.settings.pdf).then(|| [r.before.clone(), r.after]);
        Self {
            prepared: r.prepared,
            page: r.page,
            pixels,
            sizes,
            full_images,
            original: r.before,
            stamp: r.stamp,
        }
    }
}
enum PreviewEvent {
    Original(egui::ColorImage, Vec2),
    Complete(Result<DisplayPair>),
}

pub(super) struct Comparison {
    pub open: bool,
    selected: usize,
    pending: Option<Receiver<PreviewEvent>>,
    original: Option<(egui::TextureHandle, Vec2)>,
    original_cache: Option<(Stamp, bool, u32, CachedImage)>,
    sizes: [Vec2; 2],
    page_cache: HashMap<usize, ([egui::TextureHandle; 2], [Vec2; 2])>,
    page_order: VecDeque<usize>,
    detail_pool: Option<TilePool<CompareTile, egui::ColorImage>>,
    detail: HashMap<CompareTile, egui::TextureHandle>,
    detail_order: VecDeque<CompareTile>,
    failed_detail: HashSet<CompareTile>,
    detail_context: Option<Arc<Prepared>>,
    settle_until: f64,
    ready: Option<Arc<Prepared>>,
    tex: Option<[egui::TextureHandle; 2]>,
    page: usize,
    zoom: f32,
    focus: Vec2,
    error: Option<String>,
    last_view_size: Vec2,
    #[cfg(test)]
    test_views: [Rect; 2],
}
impl Default for Comparison {
    fn default() -> Self {
        Self {
            open: false,
            selected: 0,
            pending: None,
            original: None,
            original_cache: None,
            sizes: [Vec2::ZERO; 2],
            page_cache: HashMap::new(),
            page_order: VecDeque::new(),
            detail_pool: None,
            detail: HashMap::new(),
            detail_order: VecDeque::new(),
            failed_detail: HashSet::new(),
            detail_context: None,
            settle_until: 0.,
            ready: None,
            tex: None,
            page: 0,
            zoom: 1.,
            focus: vec2(0.5, 0.5),
            error: None,
            last_view_size: vec2(360., 420.),
            #[cfg(test)]
            test_views: [Rect::NOTHING; 2],
        }
    }
}
impl Comparison {
    pub fn working(&self) -> bool {
        self.pending.is_some()
    }
    pub fn close(&mut self) {
        self.open = false;
        self.ready = None;
        self.tex = None;
        self.original = None;
        self.original_cache = None;
        self.clear_render_cache();
        self.error = None;
        // Keep the single receiver until the current bounded temporary job
        // exits; don't launch overlapping compression previews.
    }
    fn max_texture(ctx: &egui::Context) -> u32 {
        ctx.input(|i| i.max_texture_side.min(4096).max(512)) as u32
    }
    fn launch(
        &mut self,
        ctx: &egui::Context,
        task: impl FnOnce(u32, &mpsc::Sender<PreviewEvent>, &egui::Context) -> Result<Rendered>
            + Send
            + 'static,
    ) {
        if self.working() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.error = None;
        let ctx2 = ctx.clone();
        let max = Self::max_texture(ctx);
        thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                task(max, &tx, &ctx2).map(DisplayPair::from)
            }))
            .unwrap_or_else(|_| Err(anyhow!("Preview renderer stopped unexpectedly")));
            let _ = tx.send(PreviewEvent::Complete(result));
            ctx2.request_repaint();
        });
    }
    pub fn begin(&mut self, path: PathBuf, settings: Options, ctx: &egui::Context) {
        if self.working() {
            return;
        }
        self.open = true;
        self.ready = None;
        self.tex = None;
        self.original = None;
        self.clear_render_cache();
        self.page = 0;
        self.zoom = 1.;
        self.focus = vec2(0.5, 0.5);
        let stamp = Stamp::read(&path);
        let reuse = self
            .original_cache
            .as_ref()
            .filter(|(s, p, max, _)| {
                Some(s) == stamp.as_ref() && *p == settings.pdf && *max == Self::max_texture(ctx)
            })
            .map(|(_, _, _, im)| im.clone());
        self.original_cache = None;
        self.launch(ctx, move |max, tx, ctx| {
            prepare_progress(path, settings, max, reuse, |im, size| {
                let _ = tx.send(PreviewEvent::Original(im, size));
                ctx.request_repaint();
            })
        });
    }
    pub fn open_file(&mut self, files: &[FileEntry], settings: Options, ctx: &egui::Context) {
        if self.working() || files.is_empty() {
            return;
        }
        self.selected = self.selected.min(files.len() - 1);
        self.begin(files[self.selected].path.clone(), settings, ctx);
    }
    fn page(&mut self, page: usize, ctx: &egui::Context) {
        if self.working() {
            return;
        }
        let Some(ready) = self.ready.clone() else {
            return;
        };
        if page >= ready.pages || page == self.page {
            return;
        }
        if let Some((pair, sizes)) = self.page_cache.get(&page).cloned() {
            self.page = page;
            self.tex = Some(pair);
            self.sizes = sizes;
            self.touch_page(page);
            if let Some(p) = &self.detail_pool {
                p.set(&[]);
            }
            ctx.request_repaint();
            return;
        }
        if let Some(p) = &self.detail_pool {
            p.set(&[]);
        }
        self.launch(ctx, move |max, _, _| render_pair(ready, page, max));
    }
    fn clear_render_cache(&mut self) {
        self.detail_pool = None;
        self.detail_context = None;
        self.detail.clear();
        self.detail_order.clear();
        self.failed_detail.clear();
        self.page_cache.clear();
        self.page_order.clear();
    }
    fn touch_page(&mut self, page: usize) {
        self.page_order.retain(|p| *p != page);
        self.page_order.push_back(page);
    }
    fn touch_detail(&mut self, key: CompareTile) {
        self.detail_order.retain(|k| *k != key);
        self.detail_order.push_back(key);
    }
    fn install(&mut self, ctx: &egui::Context, r: DisplayPair) {
        self.page = r.page;
        self.original = None;
        self.sizes = r.sizes;
        let new = self
            .detail_context
            .as_ref()
            .is_none_or(|p| !Arc::ptr_eq(p, &r.prepared));
        if new {
            self.clear_render_cache();
            let p = r.prepared.clone();
            let images = r.full_images.clone();
            // Renderers are deliberately initialized inside each worker:
            // native Windows PDF COM objects never cross apartments.
            self.detail_pool = Some(TilePool::new(
                2,
                ctx,
                move || {
                    if let Some(images) = &images {
                        Ok(TileSource::Image(images.clone()))
                    } else {
                        Ok(TileSource::Pdf([
                            paperflow::preview_pdf::Renderer::open(&p.source)?,
                            paperflow::preview_pdf::Renderer::open(&p.output)?,
                        ]))
                    }
                },
                |source, key: CompareTile, cancel| {
                    let r = key.region;
                    match source {
                        TileSource::Pdf(pdf) => pdf[key.side]
                            .render_region_cancellable(key.page, r, cancel)
                            .map(|im| color_image(&im)),
                        TileSource::Image(images) => image_tile(&images[key.side], r),
                    }
                },
            ));
            self.detail_context = Some(r.prepared.clone());
        }
        if r.page == 0 {
            if let Some(stamp) = r
                .stamp
                .filter(|s| Stamp::read(&r.prepared.source).as_ref() == Some(s))
            {
                self.original_cache = Some((
                    stamp,
                    r.prepared.settings.pdf,
                    Self::max_texture(ctx),
                    r.original,
                ));
            }
        }
        self.ready = Some(r.prepared);
        let [a, b] = r.pixels;
        let pair = [
            ctx.load_texture("compare-original", a, egui::TextureOptions::LINEAR),
            ctx.load_texture("compare-compressed", b, egui::TextureOptions::LINEAR),
        ];
        self.page_cache
            .insert(self.page, (pair.clone(), self.sizes));
        self.tex = Some(pair);
        self.touch_page(self.page);
        while self.page_order.len() > 1
            && (self.page_order.len() > 6
                || self
                    .page_cache
                    .values()
                    .map(|(p, _)| p.iter().map(texture_bytes).sum::<usize>())
                    .sum::<usize>()
                    > PAIR_CACHE_BYTES)
        {
            if let Some(old) = self.page_order.pop_front() {
                self.page_cache.remove(&old);
            }
        }
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some(pool) = &self.detail_pool {
            let results = pool.poll();
            if !results.is_empty() {
                ctx.request_repaint();
            }
            for (key, result) in results {
                match result {
                    Ok(im) => {
                        let pdf = self.ready.as_ref().is_some_and(|p| p.settings.pdf);
                        let tex = ctx.load_texture(
                            "comparison-detail",
                            im,
                            if pdf {
                                egui::TextureOptions::NEAREST
                            } else {
                                egui::TextureOptions::LINEAR
                            },
                        );
                        self.detail.insert(key, tex);
                        self.touch_detail(key);
                    }
                    Err(_) => {
                        if self.failed_detail.len() >= 512 {
                            self.failed_detail.clear();
                        }
                        self.failed_detail.insert(key);
                    }
                }
            }
            while self.detail.values().map(texture_bytes).sum::<usize>() > DETAIL_CACHE_BYTES {
                if let Some(old) = self.detail_order.pop_front() {
                    self.detail.remove(&old);
                } else {
                    break;
                }
            }
        }
        loop {
            let event = self.pending.as_ref().map(|rx| rx.try_recv());
            match event {
                Some(Ok(PreviewEvent::Original(im, size))) => {
                    if self.open {
                        self.original = Some((
                            ctx.load_texture("original-overview", im, egui::TextureOptions::LINEAR),
                            size,
                        ));
                    }
                }
                Some(Ok(PreviewEvent::Complete(r))) => {
                    self.pending = None;
                    if self.open {
                        match r {
                            Ok(r) => self.install(ctx, r),
                            Err(e) => self.error = Some(format!("{e:#}")),
                        }
                    }
                }
                Some(Err(mpsc::TryRecvError::Disconnected)) => {
                    self.pending = None;
                    if self.open {
                        self.error = Some("Preview worker disconnected".into());
                    }
                }
                _ => break,
            }
        }
        if self.pending.is_some() && self.open {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
    fn set_zoom(&mut self, z: f32) {
        self.zoom = z.clamp(1., 16.);
        if self.zoom == 1. {
            self.focus = vec2(0.5, 0.5);
        }
    }
    fn pixel_zoom(&self, dpi: f32) -> f32 {
        if self.tex.is_some() {
            let mut size = self.sizes[0];
            if self.ready.as_ref().is_some_and(|p| p.settings.pdf) {
                size *= 3072. / size.x.max(size.y);
            }
            let fit = (self.last_view_size.x / size.x)
                .min(self.last_view_size.y / size.y)
                .max(0.00001);
            (1. / (fit * dpi)).clamp(1., 16.)
        } else {
            1.
        }
    }
    fn fit_image(size: Vec2, area: Vec2, zoom: f32) -> Vec2 {
        let fit = (area.x / size.x).min(area.y / size.y).max(0.0001);
        size * (fit * zoom)
    }
    fn constrain_focus(focus: Vec2, draw: Vec2, area: Vec2) -> Vec2 {
        let mx = (area.x / (draw.x * 2.)).min(0.5);
        let my = (area.y / (draw.y * 2.)).min(0.5);
        vec2(focus.x.clamp(mx, 1. - mx), focus.y.clamp(my, 1. - my))
    }
    // Identical zoom and normalized pan in both panes. Pointer-centered wheel
    // zoom and drag use the visible view, clipped to each pane.
    fn interact_view(&mut self, ui: &Ui, response: &egui::Response, rect: Rect, size: Vec2) {
        let area = (rect.size() - vec2(14., 14.)).max(vec2(1., 1.));
        let draw = Self::fit_image(size, area, self.zoom);
        self.focus = Self::constrain_focus(self.focus, draw, area);
        if response.dragged() {
            let delta = ui.input(|i| i.pointer.delta());
            self.focus -= vec2(delta.x / draw.x, delta.y / draw.y);
            self.focus = Self::constrain_focus(self.focus, draw, area);
            ui.ctx().request_repaint();
        }
        // Egui consumes Ctrl/Command-wheel into zoom_delta(), rather than
        // smooth_scroll_delta. Read the accumulated factor even after the
        // modifier is released so a wheel notch finishes its smooth motion.
        if ui.rect_contains_pointer(rect) {
            let (zoom_delta, pointer, wheel) = ui.input_mut(|i| {
                let wheel = i.smooth_scroll_delta;
                i.smooth_scroll_delta = Vec2::ZERO;
                (i.zoom_delta(), i.pointer.hover_pos(), wheel)
            });
            if zoom_delta.is_finite() && zoom_delta > 0. && (zoom_delta - 1.).abs() > 0.0001 {
                let delta = pointer.unwrap_or(rect.center()) - rect.center();
                let point = self.focus + vec2(delta.x / draw.x, delta.y / draw.y);
                self.set_zoom(self.zoom * zoom_delta);
                let new = Self::fit_image(size, area, self.zoom);
                self.focus = Self::constrain_focus(
                    point - vec2(delta.x / new.x, delta.y / new.y),
                    new,
                    area,
                );
                ui.ctx().request_repaint();
            } else if wheel != Vec2::ZERO {
                self.focus = Self::constrain_focus(
                    self.focus - vec2(wheel.x / draw.x, wheel.y / draw.y),
                    draw,
                    area,
                );
                ui.ctx().request_repaint();
            }
        }
    }
    fn paint_view(
        &mut self,
        ui: &Ui,
        rect: Rect,
        side: usize,
        hover: f32,
        missing: &mut Vec<CompareTile>,
    ) {
        let painter = ui.painter().with_clip_rect(rect);
        smooth_rect(
            &painter,
            rect,
            R_TILE,
            tone(
                Color32::from_rgb(231, 237, 240),
                Color32::from_rgb(12, 21, 27),
            ),
            Stroke::new(1_f32, blend(border(), accent(), hover * 0.5)),
            StrokeKind::Inside,
        );
        let current = self
            .tex
            .as_ref()
            .map(|t| (t[side].clone(), self.sizes[side]));
        let fallback = if side == 0 {
            self.original.clone()
        } else {
            None
        };
        if let Some((tex, size)) = current.or(fallback) {
            let area = (rect.size() - vec2(14., 14.)).max(vec2(1., 1.));
            let draw = Self::fit_image(size, area, self.zoom);
            let focus = Self::constrain_focus(self.focus, draw, area);
            let dpi = ui.ctx().pixels_per_point();
            let image =
                snap_to_pixels(Rect::from_min_size(rect.center() - focus * draw, draw), dpi);
            let clip = rect.shrink(4.);
            let p = ui.painter().with_clip_rect(clip);
            p.rect_filled(image, 0., Color32::WHITE);
            p.image(
                tex.id(),
                image,
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
            if self.tex.is_none() || self.working() {
                return;
            }
            let Some(ready) = &self.ready else {
                return;
            };
            let pdf = ready.settings.pdf;
            let limit = ui.input(|i| i.max_texture_side);
            let limit = if pdf {
                limit
            } else {
                limit.saturating_sub(4).max(1)
            };
            // PDF: render at the exact display scale (3x sampling); images:
            // use full decoded source pixels only where visible. The GPU
            // scales these losslessly from the cached source-resolution tile.
            let (grid, view, scale) = if pdf {
                (image, clip, dpi)
            } else {
                // The fast overview is sufficient until the user zooms in.
                if draw.x * dpi <= tex.size_vec2().x && draw.y * dpi <= tex.size_vec2().y {
                    return;
                }
                if tex.size_vec2() == size {
                    return;
                }
                let uv_min = (clip.min - image.min) / image.size();
                let uv_max = (clip.max - image.min) / image.size();
                (
                    Rect::from_min_size(pos2(0., 0.), size),
                    Rect::from_min_max((uv_min * size).to_pos2(), (uv_max * size).to_pos2()),
                    1.,
                )
            };
            let keys = visible_regions(grid, view, scale, limit, self.page);
            for k in keys {
                let key = CompareTile {
                    side,
                    page: self.page,
                    region: k.region,
                };
                if let Some(t) = self.detail.get(&key) {
                    let (r, uv) = if pdf {
                        (
                            region_rect(image, k.region, dpi),
                            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                        )
                    } else {
                        image_tile_geometry(image, k.region)
                    };
                    // One opaque textured quad. No per-tile white fill, stroke
                    // or AA edge that could paint over a neighbouring tile.
                    p.image(t.id(), r, uv, Color32::WHITE);
                    self.touch_detail(key);
                } else if !self.failed_detail.contains(&key) {
                    missing.push(key);
                }
            }
        } else {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                if self.working() {
                    tr("Preparing actual output…")
                } else {
                    tr("Preview unavailable")
                },
                FontId::proportional(13.),
                muted(),
            );
        }
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        files: &[FileEntry],
        pdf: bool,
        preset: &mut u8,
        lossy: &mut bool,
        quality: &mut u8,
        strip: &mut bool,
    ) {
        let old_zoom = self.zoom;
        let fade = animated(
            ctx,
            egui::Id::new("compression-modal-fade"),
            self.open,
            0.20,
        );
        if !self.open {
            return;
        }
        if files.is_empty() {
            self.close();
            return;
        }
        self.selected = self.selected.min(files.len() - 1);
        let mut close = false;
        let scr = ctx.screen_rect();
        let width = (scr.width() - 70.).clamp(700., 1120.);
        let height = (scr.height() - 350.).clamp(180., 535.);
        let modal = egui::Modal::new(egui::Id::new("compression-comparison"))
            .frame(Frame::NONE)
            .backdrop_color(Color32::from_black_alpha((140. * fade) as u8))
            .show(ctx, |ui| {
                ui.multiply_opacity(0.65 + 0.35 * fade);
                card().show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing = vec2(9., 8.);
                    ui.horizontal(|ui| {
                        heading(ui, tr("Compression preview"));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if secondary(ui, tr("Close"), vec2(68., 30.), true) {
                                close = true;
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tr("File")).color(muted()).size(13.));
                        let before = self.selected;
                        ui.add_enabled_ui(!self.working(), |ui| {
                            let label = files[self.selected].name();
                            smooth_combo(
                                ui,
                                "compare-file",
                                label,
                                (width - 250.).min(430.),
                                |ui| {
                                    ScrollArea::vertical().max_height(230.).show_rows(
                                        ui,
                                        30.,
                                        files.len(),
                                        |ui, rows| {
                                            for i in rows {
                                                let name = files[i].name();
                                                if animated_button(
                                                    ui,
                                                    &name,
                                                    vec2(ui.available_width(), 30.),
                                                    true,
                                                    false,
                                                    i == self.selected,
                                                )
                                                .on_hover_text(files[i].path.display().to_string())
                                                .clicked()
                                                {
                                                    self.selected = i;
                                                }
                                            }
                                        },
                                    );
                                },
                            );
                        });
                        if self.selected != before {
                            self.begin(
                                files[self.selected].path.clone(),
                                options(pdf, *preset, *lossy, *quality, *strip),
                                ctx,
                            );
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if self.working() {
                                ui.add(egui::Spinner::new().size(18.).color(accent()));
                                caption(ui, tr("Processing preview"));
                            } else {
                                caption(ui, tr("Temporary output only"));
                            }
                        });
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().interact_size.y = 28.;
                        if pdf {
                            for (i, label) in
                                [(0, tr("Lossless")), (1, tr("Balanced")), (2, tr("Maximum"))]
                            {
                                if animated_choice(ui, *preset == i, label) {
                                    *preset = i;
                                }
                            }
                        } else {
                            if animated_choice(ui, !*lossy, tr("Lossless")) {
                                *lossy = false;
                            }
                            if animated_choice(ui, *lossy, tr("Adjust quality")) {
                                *lossy = true;
                            }
                            if *lossy {
                                quality_slider(ui, quality);
                            }
                        }
                        animated_check(ui, strip, tr("Strip metadata"));
                        let settings = options(pdf, *preset, *lossy, *quality, *strip);
                        let stale = self.ready.as_ref().is_none_or(|r| {
                            r.settings != settings || r.source != files[self.selected].path
                        });
                        if primary(
                            ui,
                            tr("Update preview"),
                            vec2(128., 30.),
                            !self.working() && stale,
                        ) {
                            self.begin(files[self.selected].path.clone(), settings, ctx);
                        }
                    });
                    let settings = options(pdf, *preset, *lossy, *quality, *strip);
                    if let Some(p) = &self.ready {
                        if p.settings != settings {
                            ui.label(
                                RichText::new(tr("Settings changed — update preview to compare."))
                                    .size(12.)
                                    .color(warning_ink()),
                            );
                        } else if matches!(settings.mode,Mode::Quality(q) if q<=45) {
                            ui.label(
                                RichText::new(tr(
                                    "High compression may introduce visible artifacts.",
                                ))
                                .size(12.)
                                .color(warning_ink()),
                            );
                        } else {
                            caption(
                                ui,
                                tr("Compare the actual output at the same zoom and position."),
                            );
                        }
                    } else {
                        caption(
                            ui,
                            if self.working() {
                                tr("Creating a temporary compressed copy…")
                            } else {
                                tr("Update preview to retry.")
                            },
                        );
                    }
                    let page_count = self.ready.as_ref().map(|p| p.pages).unwrap_or(0);
                    ui.horizontal(|ui| {
                        if pdf {
                            if secondary(ui, "‹", vec2(32., 28.), !self.working() && self.page > 0)
                            {
                                self.page(self.page - 1, ctx);
                            }
                            caption(
                                ui,
                                lf!(
                                    "Page {} / {}",
                                    "Trang {} / {}",
                                    if page_count > 0 { self.page + 1 } else { 0 },
                                    page_count
                                ),
                            );
                            if secondary(
                                ui,
                                "›",
                                vec2(32., 28.),
                                !self.working() && self.page + 1 < page_count,
                            ) {
                                self.page(self.page + 1, ctx);
                            }
                            ui.separator();
                        }
                        if secondary(
                            ui,
                            "−",
                            vec2(31., 28.),
                            self.tex.is_some() && self.zoom > 1.,
                        ) {
                            self.set_zoom(self.zoom / 1.25);
                        }
                        if animated_choice(ui, self.zoom == 1., tr("Fit")) {
                            self.set_zoom(1.);
                        }
                        let px = self.pixel_zoom(ctx.pixels_per_point());
                        if animated_choice(
                            ui,
                            (self.zoom - px).abs() < 0.01 && self.zoom > 1.,
                            "1:1",
                        ) {
                            self.set_zoom(px);
                        }
                        if secondary(
                            ui,
                            "+",
                            vec2(31., 28.),
                            self.tex.is_some() && self.zoom < 16.,
                        ) {
                            self.set_zoom(self.zoom * 1.25);
                        }
                        caption(ui, lf!("{:.0}% of fit", "{:.0}% khung", self.zoom * 100.));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            caption(ui, tr("Ctrl + wheel to zoom · Drag to pan"))
                        });
                    });
                    let panel = (width - 12.) * 0.5;
                    let stats = self.ready.as_ref().map(|p| (p.before, p.after));
                    let (mut left, mut right) = (Rect::NOTHING, Rect::NOTHING);
                    let (mut lhot, mut rhot) = (0., 0.);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.;
                        ui.allocate_ui_with_layout(
                            vec2(panel, 0.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.horizontal(|ui| {
                                    heading(ui, tr("Original"));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        caption(
                                            ui,
                                            stats
                                                .map(|s| human_size(s.0))
                                                .unwrap_or_else(|| "—".into()),
                                        )
                                    });
                                });
                                let (r, hit) = ui.allocate_exact_size(
                                    vec2(panel, height),
                                    Sense::click_and_drag(),
                                );
                                lhot = motion(ui, &hit, self.tex.is_some());
                                left = r;
                                if self.tex.is_some() {
                                    let size = self.sizes[0];
                                    self.interact_view(ui, &hit, r, size);
                                }
                            },
                        );
                        ui.allocate_ui_with_layout(
                            vec2(panel, 0.),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.horizontal(|ui| {
                                    heading(ui, tr("Compressed"));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        caption(
                                            ui,
                                            stats
                                                .map(|s| human_size(s.1))
                                                .unwrap_or_else(|| "—".into()),
                                        )
                                    });
                                });
                                let (r, hit) = ui.allocate_exact_size(
                                    vec2(panel, height),
                                    Sense::click_and_drag(),
                                );
                                rhot = motion(ui, &hit, self.tex.is_some());
                                right = r;
                                if self.tex.is_some() {
                                    let size = self.sizes[1];
                                    self.interact_view(ui, &hit, r, size);
                                }
                            },
                        );
                    });
                    self.last_view_size = (left.size() - vec2(14., 14.)).max(vec2(1., 1.));
                    #[cfg(test)]
                    {
                        self.test_views = [left, right];
                    }
                    // Paint only after both interactions have been applied; neither
                    // pane lags a frame behind the other when drawing a drag or zoom.
                    let now = ui.input(|i| i.time);
                    if self.zoom != old_zoom {
                        self.settle_until = now + 0.045;
                    }
                    let mut left_missing = Vec::new();
                    let mut right_missing = Vec::new();
                    self.paint_view(ui, left, 0, lhot, &mut left_missing);
                    self.paint_view(ui, right, 1, rhot, &mut right_missing);
                    // Interleave the two center-first lists for matched sharpening.
                    let mut missing = Vec::new();
                    for i in 0..left_missing.len().max(right_missing.len()) {
                        if let Some(k) = left_missing.get(i) {
                            missing.push(*k);
                        }
                        if let Some(k) = right_missing.get(i) {
                            missing.push(*k);
                        }
                    }
                    if let Some(pool) = &self.detail_pool {
                        let mut remaining = DETAIL_CACHE_BYTES / 2;
                        missing.retain(|k| {
                            let region = if self.ready.as_ref().is_some_and(|p| p.settings.pdf) {
                                k.region
                            } else {
                                k.region.padded()
                            };
                            let bytes = region.size[0] as usize * region.size[1] as usize * 4;
                            if bytes > remaining {
                                false
                            } else {
                                remaining -= bytes;
                                true
                            }
                        });
                        pool.set(if now >= self.settle_until {
                            &missing
                        } else {
                            &[]
                        });
                        if now < self.settle_until {
                            ctx.request_repaint_after(Duration::from_secs_f64(
                                (self.settle_until - now).max(0.005),
                            ));
                        }
                    }
                    if let Some((a, b)) = stats {
                        let change = if a == 0 {
                            0.
                        } else {
                            100. * (1. - b as f64 / a as f64)
                        };
                        let msg = if change > 0. {
                            lf!("{:.1}% smaller", "Giảm {:.1}%", change)
                        } else if change < 0. {
                            lf!("{:.1}% larger", "Tăng {:.1}%", -change)
                        } else {
                            tr("Same file size").into()
                        };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(msg).strong().family(bold_family()).color(
                                if change >= 0. {
                                    accent()
                                } else {
                                    warning_ink()
                                },
                            ));
                            if let Some(p) = &self.ready {
                                let detail = egui::Label::new(
                                    RichText::new(localize_message(&p.note))
                                        .size(12.)
                                        .color(muted()),
                                )
                                .truncate();
                                ui.add(detail).on_hover_text(localize_message(&p.note));
                            }
                        });
                    }
                    if let Some(e) = &self.error {
                        ui.add(
                            egui::Label::new(
                                RichText::new(lf!("Preview: {e}", "Bản xem: {e}"))
                                    .color(danger())
                                    .size(12.),
                            )
                            .truncate(),
                        )
                        .on_hover_text(e);
                    }
                });
            });
        if close || modal.should_close() {
            self.close();
            animated(ctx, egui::Id::new("compression-modal-fade"), false, 0.20);
        }
    }
    #[cfg(test)]
    pub(super) fn test_geometry(&self) -> ([Rect; 2], [Rect; 2], f32, Vec2) {
        let drawings = std::array::from_fn(|i| {
            let rect = self.test_views[i];
            let area = (rect.size() - vec2(14., 14.)).max(vec2(1., 1.));
            let draw = Self::fit_image(self.sizes[i], area, self.zoom);
            let focus = Self::constrain_focus(self.focus, draw, area);
            Rect::from_min_size(rect.center() - focus * draw, draw)
        });
        (self.test_views, drawings, self.zoom, self.focus)
    }
    #[cfg(test)]
    pub(super) fn test_has_pair(&self) -> bool {
        self.tex.is_some() && self.ready.as_ref().is_some_and(|p| p.output.is_file())
    }
    #[cfg(not(windows))]
    pub(super) fn mock_zoom(&mut self, zoom: f32) {
        self.set_zoom(zoom);
    }
    #[cfg(not(windows))]
    pub fn mock_prepare(
        &mut self,
        path: PathBuf,
        opts: Options,
        ctx: &egui::Context,
    ) -> Result<()> {
        self.open = true;
        let r = prepare(path, opts, 2048)?;
        self.install(ctx, r.into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adjacent_image_tiles_share_edges_and_bilinear_source_pixels() {
        // Deliberately vary colour and alpha on both axes, including around
        // the exact centre tile boundaries. The padded tile must sample the
        // same pixels as a single unbroken source texture.
        let im = image::RgbaImage::from_fn(1031, 1027, |x, y| {
            image::Rgba([
                (x % 251) as u8,
                (y % 253) as u8,
                ((x + y) % 249) as u8,
                if (x + y) % 3 == 0 { 128 } else { 255 },
            ])
        });
        let a = Region {
            full: [1031, 1027],
            origin: [0, 0],
            size: [512, 512],
        };
        let b = Region {
            origin: [512, 0],
            ..a
        };
        let c = Region {
            origin: [0, 512],
            ..a
        };
        let d = Region {
            origin: [1024, 1024],
            size: [7, 3],
            ..a
        };
        let full = opaque_image(&im);
        for zoom in [1., 1.25, 3.73, 9.03, 16.] {
            let image = Rect::from_min_size(pos2(-1573.11, 23.731), vec2(831.37, 827.21) * zoom);
            let (ra, uva) = image_tile_geometry(image, a);
            let (rb, uvb) = image_tile_geometry(image, b);
            let (rc, uvc) = image_tile_geometry(image, c);
            assert_eq!(ra.max.x, rb.min.x);
            assert_eq!(ra.max.y, rc.min.y);
            assert_eq!(ra.min.y, rb.min.y);
            assert_eq!(ra.min.x, rc.min.x);
            for (r, uv) in [
                (a, uva),
                (b, uvb),
                (c, uvc),
                (d, image_tile_geometry(image, d).1),
            ] {
                let tile = image_tile(&im, r).unwrap();
                let padded = r.padded();
                assert_eq!(tile.size, padded.size.map(|n| n as usize));
                assert!(tile.pixels.iter().all(|c| c.a() == 255));
                for i in 0..2 {
                    assert!(
                        (uv.min[i] * tile.size[i] as f32 - (r.origin[i] - padded.origin[i]) as f32)
                            .abs()
                            < 0.001
                    );
                    assert!(
                        (uv.max[i] * tile.size[i] as f32
                            - (r.origin[i] + r.size[i] - padded.origin[i]) as f32)
                            .abs()
                            < 0.001
                    );
                }
                // Check a band of texels either side of all tile edges, including
                // the 2px bleed: real source texels, not repeated edge colors.
                for y in 0..padded.size[1] {
                    for x in 0..padded.size[0] {
                        if x >= 4 && x + 4 < padded.size[0] && y >= 4 && y + 4 < padded.size[1] {
                            continue;
                        }
                        let idx = y as usize * tile.size[0] + x as usize;
                        let src_idx = (y + padded.origin[1]) as usize * full.size[0]
                            + (x + padded.origin[0]) as usize;
                        assert_eq!(tile.pixels[idx], full.pixels[src_idx]);
                    }
                }
            }
        }
    }
    #[test]
    fn high_zoom_comparison_paints_no_per_tile_white_backdrops() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("dark.png");
        // 1600px forces progressive refinement above the 1200px overview.
        image::RgbaImage::from_pixel(1600, 1000, image::Rgba([35, 35, 35, 255]))
            .save(&src)
            .unwrap();
        let ctx = egui::Context::default();
        let mut c = Comparison::default();
        c.mock_prepare(
            src,
            Options {
                pdf: false,
                mode: Mode::Lossless,
                strip: false,
            },
            &ctx,
        )
        .unwrap();
        c.set_zoom(9.03);
        // Put the intersection of four tiles at the centre of each pane, as
        // in the reported 903% zoom case.
        c.focus = vec2(512. / 1600., 512. / 1000.);
        let panes = [
            Rect::from_min_size(pos2(10., 35.), vec2(420., 300.)),
            Rect::from_min_size(pos2(443., 35.), vec2(420., 300.)),
        ];
        let mut last = None;
        let start = Instant::now();
        for i in 0..120 {
            c.poll(&ctx);
            let mut missing = Vec::new();
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(900., 400.))),
                time: Some(i as f64 / 60.),
                ..Default::default()
            };
            let out = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for (side, pane) in panes.iter().copied().enumerate() {
                        c.paint_view(ui, pane, side, 0., &mut missing);
                    }
                });
            });
            if missing.is_empty() && c.detail.len() >= 8 {
                last = Some(out);
                break;
            }
            c.detail_pool.as_ref().unwrap().set(&missing);
            thread::sleep(Duration::from_millis(5));
            assert!(start.elapsed() < Duration::from_secs(5));
        }
        let out = last.expect("both panes must load four visible high-detail tiles");
        let white_rects = out
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape,egui::Shape::Rect(r) if r.fill==Color32::WHITE))
            .count();
        // Only the two whole-image backgrounds; the old bug painted an
        // additional antialiased white rectangle beneath every refined tile.
        assert_eq!(white_rects, 2);
        let textures: HashSet<_> = c.detail.values().map(|t| t.id()).collect();
        let visible_tiles = out
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape,egui::Shape::Mesh(m) if textures.contains(&m.texture_id)))
            .count();
        assert!(visible_tiles >= 8);
    }

    #[test]
    fn comparison_refines_visible_tiles_and_reuses_pdf_pages() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("pages.pdf");
        let mut pdf = lopdf::Document::with_version("1.7");
        let pages = pdf.new_object_id();
        let a=pdf.add_object(lopdf::dictionary!{"Type"=>"Page","Parent"=>pages,"MediaBox"=>lopdf::Object::Array(vec![0.into(),0.into(),300.into(),300.into()]),"Resources"=>lopdf::dictionary!{}});
        let b=pdf.add_object(lopdf::dictionary!{"Type"=>"Page","Parent"=>pages,"MediaBox"=>lopdf::Object::Array(vec![0.into(),0.into(),300.into(),300.into()]),"Resources"=>lopdf::dictionary!{}});
        pdf.objects.insert(pages,lopdf::Object::Dictionary(lopdf::dictionary!{"Type"=>"Pages","Kids"=>lopdf::Object::Array(vec![lopdf::Object::Reference(a),lopdf::Object::Reference(b)]),"Count"=>2}));
        let catalog = pdf.add_object(lopdf::dictionary! {"Type"=>"Catalog","Pages"=>pages});
        pdf.trailer.set("Root", catalog);
        pdf.save(&source).unwrap();
        let ctx = egui::Context::default();
        let mut c = Comparison::default();
        let opts = Options {
            pdf: true,
            mode: Mode::Lossless,
            strip: false,
        };
        c.mock_prepare(source, opts, &ctx).unwrap();
        let original_tex = c.tex.as_ref().unwrap()[0].id();
        let keys = [
            CompareTile {
                side: 0,
                page: 0,
                region: Region {
                    full: [2400, 2400],
                    origin: [500, 600],
                    size: [256, 256],
                },
            },
            CompareTile {
                side: 1,
                page: 0,
                region: Region {
                    full: [2400, 2400],
                    origin: [500, 600],
                    size: [256, 256],
                },
            },
        ];
        c.detail_pool.as_ref().unwrap().set(&keys);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !keys.iter().all(|k| c.detail.contains_key(k)) && Instant::now() < deadline {
            c.poll(&ctx);
            thread::sleep(Duration::from_millis(10));
        }
        assert!(keys.iter().all(|k| c.detail.contains_key(k)));
        c.page(1, &ctx);
        let deadline = Instant::now() + Duration::from_secs(5);
        while c.working() && Instant::now() < deadline {
            c.poll(&ctx);
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(c.page, 1);
        c.page(0, &ctx);
        assert!(
            !c.working(),
            "revisiting a cached page must not spawn a job"
        );
        assert_eq!(c.tex.as_ref().unwrap()[0].id(), original_tex);
        assert!(keys.iter().all(|k| c.detail.contains_key(k)));
        c.close();
        assert!(c.page_cache.is_empty() && c.detail.is_empty() && c.detail_pool.is_none());
    }
    #[test]
    fn progressive_original_uses_actual_source_and_full_image_is_retained() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("test.png");
        let im = image::RgbaImage::from_pixel(1600, 1000, image::Rgba([35, 125, 175, 128]));
        im.save(&src).unwrap();
        let original_seen = std::sync::atomic::AtomicBool::new(false);
        let result = prepare_progress(
            src,
            Options {
                pdf: false,
                mode: Mode::Lossless,
                strip: false,
            },
            4096,
            None,
            |base, size| {
                assert_eq!(size, vec2(1600., 1000.));
                assert_eq!(base.size, [1200, 750]);
                original_seen.store(true, std::sync::atomic::Ordering::Relaxed);
            },
        )
        .unwrap();
        assert!(original_seen.load(std::sync::atomic::Ordering::Relaxed));
        let display = DisplayPair::from(result);
        assert_eq!(display.full_images.unwrap()[0].dimensions(), (1600, 1000));
    }
    #[test]
    fn preview_matches_export_and_temp_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("image.jpg");
        let img = image::RgbImage::from_fn(130, 170, |x, y| {
            image::Rgb([(x * 5) as u8, (y * 9) as u8, ((x + y) * 3) as u8])
        });
        img.save(&source).unwrap();
        let opts = Options {
            pdf: false,
            mode: Mode::Quality(60),
            strip: true,
        };
        let pair = prepare(source.clone(), opts, 2048).unwrap();
        let temp_path = pair.prepared.output.clone();
        let exported = tempfile::tempdir().unwrap();
        let report = paperflow::compress::run(
            vec![source],
            exported.path().to_owned(),
            false,
            opts.mode,
            opts.strip,
            |_| {},
        )
        .unwrap();
        assert_eq!(
            std::fs::read(&temp_path).unwrap(),
            std::fs::read(&report.files[0]).unwrap()
        );
        assert_eq!(pair.before.dimensions(), pair.after.dimensions());
        assert_eq!(
            pair.prepared.after,
            std::fs::metadata(&report.files[0]).unwrap().len()
        );
        drop(pair);
        assert!(!temp_path.exists());
    }
}
