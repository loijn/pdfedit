use super::preview_tiles::{color_image, TilePool};
use super::*;
use paperflow::preview_pdf::Region;
use std::sync::atomic::AtomicBool;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::mpsc::Sender,
};

enum Event {
    Count(usize),
    Image(usize, u32, image::RgbaImage),
    Failed(usize, u32, String),
    PreviewError(String),
    OpenError(String),
}
#[derive(Clone, Copy, Default, PartialEq)]
enum Zoom {
    #[default]
    FitPage,
    FitWidth,
    Free(f32),
}
impl Zoom {
    fn label(self) -> String {
        match self {
            Self::FitPage => tr("Fit page").into(),
            Self::FitWidth => tr("Fit width").into(),
            Self::Free(factor) => lf!("{:.0}% width", "{:.0}% chiều ngang", factor * 100.),
        }
    }
}
const MIN_ZOOM: f32 = 0.10;
const MAX_ZOOM: f32 = 8.0;
// Keep whole-page fallback modest. Crisp detail uses independently rendered
// physical-pixel tiles, not a huge texture of the whole zoomed PDF.
const BASE_EDGE: u32 = 1400;
const CACHE_BYTES: usize = 32 * 1024 * 1024;
const DETAIL_CACHE_BYTES: usize = 64 * 1024 * 1024;
const TILE_EDGE: u32 = 512;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(super) struct DetailKey {
    pub(super) page: usize,
    pub(super) region: Region,
    pub(super) rotation: u8,
}
impl DetailKey {
    fn source_region(self) -> Region {
        let Region {
            full: [w, h],
            origin: [x, y],
            size: [tw, th],
        } = self.region;
        match self.rotation % 4 {
            1 => Region {
                full: [h, w],
                origin: [y, w - x - tw],
                size: [th, tw],
            },
            2 => Region {
                full: [w, h],
                origin: [w - x - tw, h - y - th],
                size: [tw, th],
            },
            3 => Region {
                full: [h, w],
                origin: [h - y - th, x],
                size: [th, tw],
            },
            _ => self.region,
        }
    }
    #[cfg(not(windows))]
    fn render(self, r: &paperflow::preview_pdf::Renderer) -> Result<image::RgbaImage> {
        return self.render_cancellable(r, &AtomicBool::new(false));
    }
    fn render_cancellable(
        self,
        r: &paperflow::preview_pdf::Renderer,
        cancel: &AtomicBool,
    ) -> Result<image::RgbaImage> {
        let im = r.render_region_cancellable(self.page, self.source_region(), cancel)?;
        Ok(match self.rotation % 4 {
            1 => image::imageops::rotate90(&im),
            2 => image::imageops::rotate180(&im),
            3 => image::imageops::rotate270(&im),
            _ => im,
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum ListOrder {
    #[default]
    PageAsc,
    PageDesc,
    PartAsc,
    PartDesc,
    LargestPart,
    SmallestPart,
    PartStarts,
    KeptFirst,
    RemovedFirst,
    RotatedFirst,
}
impl ListOrder {
    fn label(self) -> &'static str {
        match self {
            Self::PageAsc => tr("Page ↑"),
            Self::PageDesc => tr("Page ↓"),
            Self::PartAsc => tr("Part ↑"),
            Self::PartDesc => tr("Part ↓"),
            Self::LargestPart => tr("Largest part"),
            Self::SmallestPart => tr("Smallest part"),
            Self::PartStarts => tr("Part starts only"),
            Self::KeptFirst => tr("Kept first"),
            Self::RemovedFirst => tr("Removed first"),
            Self::RotatedFirst => tr("Rotated first"),
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RenderRequest {
    Base(usize, u32),
}
const SCROLL_GUTTER: f32 = 13.;
const RENDER_SETTLE_SECONDS: f64 = 0.045;
const CACHE_LIMIT: usize = 5;
const ROW_HEIGHT: f32 = 38.;
const ROW_GAP: f32 = 6.;
const PANE_INSET: f32 = 13.;
const PREVIEW_GUTTER: f32 = 10.;
const PAPER_MARGIN: f32 = 8.;
fn view_bg() -> Color32 {
    tone(
        Color32::from_rgb(231, 237, 240),
        Color32::from_rgb(12, 21, 27),
    )
}

fn preview_texture_options() -> egui::TextureOptions {
    // The native PDF renderer supplies pixels at the target display scale.
    // Avoid a mipmapped texture, which can blur small document text.
    egui::TextureOptions::LINEAR
}

// Reserve layout space exactly once, and constrain child painting and input to
// that exact rectangle. A zoomed page or oversized widget cannot resize a pane.
fn fixed_child(ui: &mut Ui, rect: Rect, id: &'static str) -> Ui {
    let clip = rect.intersect(ui.clip_rect());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(clip);
    child
}
fn contained_scroll_style(ui: &mut Ui) {
    let mut scroll = egui::style::ScrollStyle::solid();
    scroll.bar_width = 7.;
    scroll.bar_inner_margin = 5.;
    scroll.bar_outer_margin = 1.;
    scroll.foreground_color = true;
    ui.spacing_mut().scroll = scroll;
    let visuals = ui.visuals_mut();
    visuals.extreme_bg_color = scroll_track();
    visuals.widgets.inactive.fg_stroke.color = scroll_thumb();
    visuals.widgets.hovered.fg_stroke.color = accent();
    visuals.widgets.active.fg_stroke.color = accent();
    // egui's usual 3-point paint margin is useful for text, but unsafe in a
    // PDF viewport: it lets a scrolled page paint outside the visible canvas.
    ui.visuals_mut().clip_rect_margin = 0.;
}
fn preview_nav_button(ui: &mut Ui, next: bool, enabled: bool) -> bool {
    let response = animated_button(ui, "", vec2(32., 32.), enabled, false, false);
    let c = response.rect.center();
    let d = if next { 1. } else { -1. };
    let color = if enabled { ink() } else { disabled_ink() };
    ui.painter().add(egui::Shape::line(
        vec![
            c + vec2(-3. * d, -5.),
            c + vec2(2. * d, 0.),
            c + vec2(-3. * d, 5.),
        ],
        Stroke::new(1.7_f32, color),
    ));
    response
        .on_hover_text(if next {
            tr("Next page")
        } else {
            tr("Previous page")
        })
        .clicked()
}

#[derive(Default)]
pub(super) struct PageEditor {
    path: Option<PathBuf>,
    kept: Vec<bool>,
    textures: HashMap<usize, egui::TextureHandle>,
    pending: Option<RenderRequest>,
    detail: HashMap<DetailKey, egui::TextureHandle>,
    detail_pool: Option<TilePool<DetailKey, egui::ColorImage>>,
    detail_order: VecDeque<DetailKey>,
    detail_failed: HashSet<DetailKey>,
    detail_status: bool,
    detail_warning: Option<String>,
    #[cfg(not(windows))]
    mock_regions: Vec<DetailKey>,
    mode: Option<Tool>,
    list_order: ListOrder,
    rotate_flags: Vec<bool>,
    quarter_turns: u8,
    parts: Vec<usize>,
    plan_key: Option<(Tool, String, usize)>,
    rotation_key: Option<(String, i64, usize)>,
    ordered_for: Option<ListOrder>,
    ordered_cache: Vec<usize>,
    plan_message: String,
    bookmark_rx: Option<Receiver<(usize, Result<Vec<usize>, String>)>>,
    bookmark_result: Option<(usize, Result<Vec<usize>, String>)>,

    resolutions: HashMap<usize, u32>,
    cache_order: VecDeque<usize>,
    selected: usize,
    zoom: Zoom,
    pan: Vec2,
    scroll_grab: [Option<f32>; 2],
    settle_until: f64,
    #[cfg(test)]
    painted_page: Option<Rect>,
    #[cfg(not(windows))]
    mock_target: u32,
    scroll_to_selected: bool,
    failed: HashSet<(usize, u32)>,
    rx: Option<Receiver<Event>>,
    requests: Option<Sender<RenderRequest>>,
    error: Option<String>,
    preview_error: Option<String>,
    loading: bool,
    #[cfg(test)]
    preview_bounds: Option<Rect>,
    #[cfg(test)]
    list_bounds: Option<Rect>,
}
impl PageEditor {
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn count(&self) -> usize {
        self.kept.len()
    }
    pub fn kept_count(&self) -> usize {
        self.kept.iter().filter(|v| **v).count()
    }
    pub fn expression(&self) -> Result<String> {
        anyhow::ensure!(
            self.count() > 0 && !self.loading,
            "Wait for the PDF page list to load"
        );
        anyhow::ensure!(self.kept_count() > 0, "Keep at least one page");
        let mut ranges = vec![];
        let mut i = 0;
        while i < self.kept.len() {
            if !self.kept[i] {
                i += 1;
                continue;
            }
            let start = i;
            while i + 1 < self.kept.len() && self.kept[i + 1] {
                i += 1;
            }
            ranges.push(if start == i {
                format!("{}", i + 1)
            } else {
                format!("{}-{}", start + 1, i + 1)
            });
            i += 1;
        }
        Ok(ranges.join(","))
    }
    pub fn sync(&mut self, path: Option<&Path>, ctx: &egui::Context) {
        if self.path.as_deref() == path {
            return;
        }
        self.clear();
        let Some(path) = path else {
            return;
        };
        let path = path.to_owned();
        self.path = Some(path.clone());
        self.loading = true;
        let (tx, rx) = mpsc::channel();
        let (rq_tx, rq_rx) = mpsc::channel::<RenderRequest>();
        self.rx = Some(rx);
        self.requests = Some(rq_tx);
        let detail_path = path.clone();
        self.detail_pool = Some(TilePool::new(
            2,
            ctx,
            move || paperflow::preview_pdf::Renderer::open(&detail_path),
            |r, key: DetailKey, cancel| {
                key.render_cancellable(r, cancel).map(|im| color_image(&im))
            },
        ));
        let ctx = ctx.clone();
        thread::spawn(move || {
            let send = |e| {
                let ok = tx.send(e).is_ok();
                ctx.request_repaint();
                ok
            };
            let n = match paperflow::preview_pdf::page_count(&path) {
                Ok(n) => n,
                Err(e) => {
                    send(Event::OpenError(format!("{e:#}")));
                    return;
                }
            };
            if !send(Event::Count(n)) {
                return;
            }
            let renderer = match paperflow::preview_pdf::Renderer::open(&path) {
                Ok(r) => r,
                Err(e) => {
                    send(Event::PreviewError(format!(
                        "Page preview unavailable: {e:#}. You can still select pages by number."
                    )));
                    return;
                }
            };
            if renderer.count().ok() != Some(n) {
                send(Event::PreviewError("Preview page count did not match the PDF engine; selection remains available by page number.".into()));
                return;
            }
            while let Ok(req) = rq_rx.recv() {
                let event = match req {
                    RenderRequest::Base(i, target) => {
                        if i >= n {
                            continue;
                        }
                        match renderer.render(i, target) {
                            Ok(image) => Event::Image(i, target, image),
                            Err(e) => {
                                Event::Failed(i, target, format!("Page {} preview: {e:#}", i + 1))
                            }
                        }
                    }
                };
                if !send(event) {
                    return;
                }
            }
        });
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.poll_details(ctx);
        let messages: Vec<_> = self
            .rx
            .as_ref()
            .map(|r| r.try_iter().take(16).collect())
            .unwrap_or_default();
        for e in messages {
            match e {
                Event::Count(n) => {
                    self.kept = vec![true; n];
                    self.loading = false;
                }
                Event::Image(i, target, im) => {
                    let size = [im.width() as usize, im.height() as usize];
                    let data = egui::ColorImage::from_rgba_unmultiplied(size, im.as_raw());
                    let tex =
                        ctx.load_texture(format!("pdf-page-{i}"), data, preview_texture_options());
                    self.pending = None;
                    self.cache(i, target, tex);
                    if i == self.selected {
                        self.preview_error = None;
                    }
                    ctx.request_repaint();
                }
                Event::Failed(i, target, msg) => {
                    self.pending = None;
                    self.failed.insert((i, target));
                    if i == self.selected {
                        self.preview_error = Some(msg);
                    }
                }
                Event::PreviewError(msg) => {
                    self.preview_error = Some(msg);
                    self.requests = None;
                    self.detail_pool = None;
                    self.pending = None;
                }
                Event::OpenError(msg) => {
                    self.error = Some(msg);
                    self.loading = false;
                    self.requests = None;
                    self.detail_pool = None;
                    self.pending = None;
                }
            }
        }
    }
    fn poll_details(&mut self, ctx: &egui::Context) {
        let results = self
            .detail_pool
            .as_ref()
            .map(|p| p.poll())
            .unwrap_or_default();
        if !results.is_empty() {
            ctx.request_repaint();
        }
        for (key, result) in results {
            match result {
                Ok(im) => self.cache_detail_pixels(ctx, key, im),
                Err(e) => {
                    if self.detail_failed.len() >= 512 {
                        self.detail_failed.clear();
                    }
                    self.detail_failed.insert(key);
                    if key.page == self.selected {
                        self.detail_warning = Some(format!("Detail render unavailable: {e:#}"));
                    }
                }
            }
        }
    }
    #[cfg(not(windows))]
    fn cache_detail(&mut self, ctx: &egui::Context, key: DetailKey, im: image::RgbaImage) {
        self.cache_detail_pixels(ctx, key, color_image(&im));
    }
    fn cache_detail_pixels(&mut self, ctx: &egui::Context, key: DetailKey, im: egui::ColorImage) {
        let tex = ctx.load_texture("pdf-detail", im, egui::TextureOptions::NEAREST);
        self.detail.insert(key, tex);
        self.touch_detail(key);
        while self
            .detail
            .values()
            .map(|t| t.size()[0] * t.size()[1] * 4)
            .sum::<usize>()
            > DETAIL_CACHE_BYTES
        {
            if let Some(old) = self.detail_order.pop_front() {
                self.detail.remove(&old);
            } else {
                break;
            }
        }
    }
    fn touch_detail(&mut self, key: DetailKey) {
        self.detail_order.retain(|k| *k != key);
        self.detail_order.push_back(key);
    }
    fn custom(&self) -> bool {
        self.mode.unwrap_or(Tool::CustomSplit) == Tool::CustomSplit
    }
    pub(super) fn configure(&mut self, mode: Tool, setting: &str, ctx: &egui::Context) {
        // Rebuild boundaries and sorting only when input, parameters, or a
        // bookmark result actually change, not on every repaint/zoom tick.
        if mode == Tool::SplitBookmarks {
            if let Some(rx) = &self.bookmark_rx {
                if let Ok(result) = rx.try_recv() {
                    self.bookmark_result = Some(result);
                    self.bookmark_rx = None;
                    self.plan_key = None;
                }
            }
        }
        let n = self.count();
        if self
            .plan_key
            .as_ref()
            .is_some_and(|(m, s, c)| *m == mode && s == setting && *c == n)
        {
            return;
        }
        self.plan_key = Some((mode, setting.to_owned(), n));
        self.ordered_for = None;
        if mode != Tool::Rotate {
            self.rotation_key = None;
        }
        if self.mode != Some(mode)
            && !matches!(self.list_order, ListOrder::PageAsc | ListOrder::PageDesc)
        {
            self.list_order = ListOrder::PageAsc;
        }
        self.mode = Some(mode);
        self.parts.clear();
        self.plan_message.clear();
        let n = self.count();
        if n == 0 || self.custom() || mode == Tool::Rotate {
            return;
        }
        let positive = || setting.trim().parse::<usize>().ok().filter(|v| *v > 0);
        let cuts = match mode {
            Tool::SplitEvery => {
                positive().map(|v| (0..n).step_by(v).chain([n]).collect::<Vec<_>>())
            }
            Tool::SplitAfter => engine::page_range(setting, n).ok().map(|v| {
                let mut cuts = v
                    .into_iter()
                    .map(|i| i + 1)
                    .chain([0, n])
                    .collect::<Vec<_>>();
                cuts.sort_unstable();
                cuts.dedup();
                cuts
            }),
            Tool::SplitBookmarks => {
                let Some(level) = positive().filter(|v| *v <= 64) else {
                    self.plan_message = "Enter a bookmark level from 1 to 64.".into();
                    return;
                };
                if let Some((_, result)) =
                    self.bookmark_result.as_ref().filter(|(l, _)| *l == level)
                {
                    match result {
                        Ok(cuts) => Some(cuts.clone()),
                        Err(e) => {
                            self.plan_message = if e.contains("No bookmarks detected")
                                || e.contains("PDF has no bookmarks")
                            {
                                "No bookmarks detected".into()
                            } else if e.contains("No local page destinations") {
                                "No bookmarks at this level".into()
                            } else {
                                "Could not read bookmarks".into()
                            };
                            return;
                        }
                    }
                } else {
                    if self.bookmark_rx.is_none() {
                        if let Some(path) = self.path.clone() {
                            let (tx, rx) = mpsc::channel();
                            self.bookmark_rx = Some(rx);
                            let ctx = ctx.clone();
                            thread::spawn(move || {
                                let result = engine::bookmark_preview(&path, level)
                                    .map_err(|e| format!("{e:#}"));
                                let _ = tx.send((level, result));
                                ctx.request_repaint();
                            });
                        }
                    }
                    self.plan_message = "Reading bookmark destinations…".into();
                    return;
                }
            }
            Tool::SplitSize => {
                self.plan_message = "Part sizes are calculated when splitting.".into();
                return;
            }
            _ => None,
        };
        if let Some(cuts) = cuts {
            for (i, win) in cuts.windows(2).enumerate() {
                self.parts
                    .extend(std::iter::repeat_n(i + 1, win[1] - win[0]));
            }
            self.plan_message = format!("{} output parts", cuts.len() - 1);
        } else {
            self.plan_message = "Enter valid split settings.".into();
        }
    }
    pub(super) fn configure_rotation(&mut self, range: &str, degrees: i64, ctx: &egui::Context) {
        let count = self.count();
        if self.mode == Some(Tool::Rotate)
            && self
                .rotation_key
                .as_ref()
                .is_some_and(|(r, d, n)| r == range && *d == degrees && *n == count)
        {
            return;
        }
        self.rotation_key = Some((range.to_owned(), degrees, count));
        self.ordered_for = None;
        let previous = self.rotation(self.selected);
        self.configure(Tool::Rotate, range, ctx);
        self.quarter_turns = (degrees.rem_euclid(360) / 90) as u8;
        self.rotate_flags = vec![false; self.count()];
        if self.count() > 0 {
            match engine::page_range(range, self.count()) {
                Ok(indices) => {
                    for &i in &indices {
                        self.rotate_flags[i] = true;
                    }
                    self.plan_message = format!("{} pages to rotate", indices.len());
                }
                Err(_) => self.plan_message = "Enter a valid page selection".into(),
            }
        }
        if self.rotation(self.selected) != previous {
            self.pan = Vec2::ZERO;
            self.scroll_grab = [None; 2];
            self.detail_warning = None;
            self.settle_until = 0.;
        }
    }
    fn rotation(&self, i: usize) -> u8 {
        if self.mode == Some(Tool::Rotate) && self.rotate_flags.get(i).copied().unwrap_or(false) {
            self.quarter_turns
        } else {
            0
        }
    }
    fn allowed_orders(&self) -> Vec<ListOrder> {
        let mut result = vec![ListOrder::PageAsc, ListOrder::PageDesc];
        if !self.parts.is_empty() {
            result.extend([
                ListOrder::PartAsc,
                ListOrder::PartDesc,
                ListOrder::LargestPart,
                ListOrder::SmallestPart,
                ListOrder::PartStarts,
            ]);
        } else if self.custom() {
            result.extend([ListOrder::KeptFirst, ListOrder::RemovedFirst]);
        } else if self.mode == Some(Tool::Rotate) {
            result.push(ListOrder::RotatedFirst);
        }
        result
    }
    fn ordered_pages(&self) -> Vec<usize> {
        let mut pages = (0..self.count()).collect::<Vec<_>>();
        match self.list_order {
            ListOrder::PageAsc | ListOrder::PartAsc => {}
            ListOrder::PageDesc => pages.reverse(),
            ListOrder::PartDesc if !self.parts.is_empty() => {
                pages.sort_by_key(|&i| (std::cmp::Reverse(self.parts[i]), i))
            }
            ListOrder::LargestPart | ListOrder::SmallestPart if !self.parts.is_empty() => {
                let mut sizes = vec![0; self.parts.iter().copied().max().unwrap_or(0) + 1];
                for &p in &self.parts {
                    sizes[p] += 1;
                }
                pages.sort_by_key(|&i| {
                    (
                        if self.list_order == ListOrder::LargestPart {
                            usize::MAX - sizes[self.parts[i]]
                        } else {
                            sizes[self.parts[i]]
                        },
                        self.parts[i],
                        i,
                    )
                });
            }
            ListOrder::PartStarts if !self.parts.is_empty() => {
                pages.retain(|&i| i == 0 || self.parts[i] != self.parts[i - 1])
            }
            ListOrder::KeptFirst | ListOrder::RemovedFirst | ListOrder::RotatedFirst => {
                let first = |i: usize| match self.list_order {
                    ListOrder::KeptFirst => self.kept[i],
                    ListOrder::RemovedFirst => !self.kept[i],
                    _ => self.rotation(i) != 0,
                };
                pages.clear();
                pages.extend((0..self.count()).filter(|&i| first(i)));
                pages.extend((0..self.count()).filter(|&i| !first(i)));
            }
            _ => {}
        }
        pages
    }
    fn page_status(&self, i: usize) -> String {
        if self.custom() {
            if self.kept[i] {
                tr("Keep")
            } else {
                tr("Remove")
            }
            .into()
        } else if self.mode == Some(Tool::Rotate) {
            let a = self.rotation(i);
            if a > 0 {
                format!("{}°", a as u16 * 90)
            } else {
                tr("Unchanged").into()
            }
        } else if let Some(part) = self.parts.get(i) {
            lf!("Part {part}", "Phần {part}")
        } else {
            String::new()
        }
    }
    fn cache(&mut self, i: usize, target: u32, texture: egui::TextureHandle) {
        self.textures.insert(i, texture);
        self.resolutions.insert(i, target);
        self.touch(i);
        // A few small pages can stay cached; larger zoomed pages consume more
        // of the budget and cause older textures to be released sooner.
        while self.cache_order.len() > 1
            && (self.cache_order.len() > CACHE_LIMIT
                || self
                    .textures
                    .values()
                    .map(|t| t.size()[0] * t.size()[1] * 4)
                    .sum::<usize>()
                    > CACHE_BYTES)
        {
            if let Some(old) = self.cache_order.pop_front() {
                self.textures.remove(&old);
                self.resolutions.remove(&old);
            }
        }
    }
    fn touch(&mut self, i: usize) {
        self.cache_order.retain(|n| *n != i);
        self.cache_order.push_back(i);
    }
    fn request(&mut self, i: usize, mut target: u32, settled: bool) {
        let has_texture = self.textures.contains_key(&i);
        if has_texture {
            self.touch(i);
            if !settled {
                return;
            }
        }
        if self.failed.contains(&(i, target)) && !has_texture && target > 1000 {
            target = 1000; // keep a usable preview even if high resolution failed
        }
        if let Some(&current) = self.resolutions.get(&i) {
            // Render close to physical screen size, without thrashing for tiny
            // changes. This sharpens both upscaled and downscaled previews.
            if resolution_is_close(current, target) {
                return;
            }
        }
        if self.pending.is_none() && !self.failed.contains(&(i, target)) {
            if let Some(tx) = &self.requests {
                if tx.send(RenderRequest::Base(i, target)).is_ok() {
                    self.pending = Some(RenderRequest::Base(i, target));
                } else {
                    self.requests = None;
                    self.preview_error = Some(
                        "Page preview unavailable. You can still select pages by number.".into(),
                    );
                }
            }
        }
    }
    fn select(&mut self, i: usize, scroll: bool) {
        if i < self.count() && self.selected != i {
            self.selected = i;
            self.scroll_to_selected = scroll;
            if let Some(pool) = &self.detail_pool {
                pool.set(&[]);
            }
            self.pan = Vec2::ZERO;
            self.scroll_grab = [None; 2];
            self.settle_until = 0.;
            self.preview_error = None;
            self.detail_warning = None;
        }
    }
    #[cfg(test)]
    pub fn selected(&self) -> usize {
        self.selected
    }
    #[cfg(test)]
    pub(super) fn painted_page(&self) -> Option<Rect> {
        self.painted_page
    }
    #[cfg(test)]
    pub(super) fn zoom_label(&self) -> String {
        self.zoom.label()
    }
    fn page_row(&mut self, ui: &mut Ui, i: usize, busy: bool) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::hover());
        let custom = self.custom();
        let check = Rect::from_min_max(
            r.min,
            pos2(r.left() + if custom { 36. } else { 8. }, r.bottom()),
        );
        let label = Rect::from_min_max(pos2(check.right(), r.top()), r.max);
        let hit = ui.interact(label, ui.id().with(("preview-page", i)), Sense::click());
        if hit.clicked() {
            self.select(i, false);
            ui.ctx().request_repaint();
        }
        // A generous hit area around a small square checkbox; separate from
        // the page-name target, so browsing is never a keep/remove action.
        let mut toggle = ui.interact(
            check,
            ui.id().with(("keep-page", i)),
            if busy || !custom {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        if toggle.clicked() && !busy && custom {
            self.kept[i] = !self.kept[i];
            self.ordered_for = None;
            toggle.mark_changed();
            ui.ctx().request_repaint();
        }
        let kept = self.kept[i];
        if custom {
            toggle.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::Checkbox,
                    !busy,
                    kept,
                    lf!("Keep page {}", "Giữ trang {}", i + 1),
                )
            });
        }
        let active = i == self.selected;
        let p = ui.painter_at(r);
        let h = motion(ui, &hit, true).max(press_motion(ui, &hit, true));
        let t =
            motion(ui, &toggle, custom && !busy).max(press_motion(ui, &toggle, custom && !busy));
        let a = animated(ui.ctx(), ui.id().with(("page-selected", i)), active, 0.18);
        let row_bg = if i % 2 == 0 { stripe() } else { card_color() };
        smooth_rect(
            &p,
            r,
            R_TILE,
            blend(blend(row_bg, bg(), h.max(t)), accent_light(), a),
            Stroke::new(1_f32, blend(border(), accent(), a.max(h * 0.6))),
            StrokeKind::Inside,
        );
        if custom {
            let square = Rect::from_center_size(check.center(), vec2(17., 17.));
            let checked_anim = animated(ui.ctx(), ui.id().with(("page-checked", i)), kept, 0.16);
            let checkbox_fill = if kept {
                if busy {
                    tone(
                        Color32::from_rgb(135, 172, 168),
                        Color32::from_rgb(55, 93, 89),
                    )
                } else {
                    primary_fill()
                }
            } else {
                card_color()
            };
            let checkbox_border = if kept {
                checkbox_fill
            } else if toggle.hovered() {
                accent()
            } else {
                disabled_ink()
            };
            smooth_rect(
                &p,
                square.shrink(press_motion(ui, &toggle, !busy) * 0.45),
                R_CHECK,
                blend(card_color(), checkbox_fill, checked_anim),
                Stroke::new(1.0_f32 + t * 0.5, blend(checkbox_border, accent(), t)),
                StrokeKind::Inside,
            );
            if checked_anim > 0.01 {
                let c = square.center();
                p.add(egui::Shape::line(
                    vec![c + vec2(-4., 0.), c + vec2(-1., 3.), c + vec2(5., -4.)],
                    Stroke::new(1.8_f32, Color32::WHITE.gamma_multiply(checked_anim)),
                ));
            }
        }
        p.text(
            label.left_center() + vec2(3., 0.),
            Align2::LEFT_CENTER,
            lf!("Page {}", "Trang {}", i + 1),
            FontId::proportional(14.),
            ink(),
        );
        p.text(
            r.right_center() - vec2(10., 0.),
            Align2::RIGHT_CENTER,
            self.page_status(i),
            FontId::proportional(12.),
            if !custom || kept { accent() } else { danger() },
        );
        if custom {
            toggle.on_hover_text(if kept {
                tr("Remove this page from the output")
            } else {
                tr("Keep this page in the output")
            });
        }
        hit.on_hover_text(tr("Preview this page"));
    }
    fn page_list(&mut self, ui: &mut Ui, busy: bool) {
        ui.horizontal(|ui| {
            heading(ui, tr("Pages"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                caption(ui, lf!("{} total", "Tổng {}", self.count()));
            });
        });
        if self.custom() {
            let keep = self.kept_count();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(lf!("{keep} kept", "Giữ {keep}"))
                        .strong()
                        .family(bold_family())
                        .color(accent()),
                );
                ui.label(
                    RichText::new(lf!("{} removed", "Bỏ {}", self.count() - keep))
                        .color(muted())
                        .size(13.),
                );
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.;
                ui.spacing_mut().button_padding = vec2(4., 4.);
                ui.style_mut()
                    .text_styles
                    .insert(egui::TextStyle::Button, FontId::proportional(13.));
                let available = ui.available_width() - 10.;
                let enabled = !busy && self.count() > 0;
                for (label, action, fraction) in [
                    (tr("Keep all"), 0, 0.32),
                    (tr("Remove all"), 1, 0.40),
                    (tr("Invert"), 2, 0.28),
                ] {
                    if secondary(ui, label, vec2(available * fraction, 32.), enabled) {
                        self.ordered_for = None;
                        match action {
                            0 => self.kept.fill(true),
                            1 => self.kept.fill(false),
                            _ => self.kept.iter_mut().for_each(|v| *v = !*v),
                        }
                        ui.ctx().request_repaint();
                    }
                }
            });
        } else {
            ui.label(
                RichText::new(localize_message(&self.plan_message))
                    .size(12.5)
                    .color(accent())
                    .strong()
                    .family(bold_family()),
            );
        }
        ui.separator();
        if self.kept.is_empty() {
            caption(
                ui,
                if self.loading {
                    tr("Reading PDF pages…")
                } else {
                    tr("No pages loaded")
                },
            );
            return;
        }
        ui.label(
            RichText::new(if self.custom() {
                tr("Check to keep. Click to preview.")
            } else {
                tr("Click any page to preview.")
            })
            .size(12.)
            .color(muted()),
        );
        let allowed = self.allowed_orders();
        if !allowed.contains(&self.list_order) {
            self.list_order = ListOrder::PageAsc;
        }
        let before = self.list_order;
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("Sort / view")).size(12.).color(muted()));
            let width = (ui.available_width() - 8.).max(80.);
            let label = self.list_order.label();
            smooth_combo(ui, "split-list-sort", label, width, |ui| {
                for order in allowed {
                    if animated_choice(ui, self.list_order == order, order.label()) {
                        self.list_order = order;
                    }
                }
            });
        });
        if before != self.list_order {
            self.scroll_to_selected = true;
        }
        let pages = if self.ordered_for == Some(self.list_order) {
            std::mem::take(&mut self.ordered_cache)
        } else {
            self.ordered_for = Some(self.list_order);
            self.ordered_pages()
        };
        let (rect, _) =
            ui.allocate_exact_size(ui.available_size().max(vec2(1., 1.)), Sense::hover());
        #[cfg(test)]
        {
            self.list_bounds = Some(rect);
        }
        let mut list = fixed_child(ui, rect, "page-list-viewport");
        contained_scroll_style(&mut list);
        list.spacing_mut().item_spacing.y = ROW_GAP;
        let mut scroll = ScrollArea::vertical()
            .id_salt(("page-selection-list", &self.path))
            .max_height(rect.height())
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.scroll_to_selected) {
            let position = pages
                .iter()
                .position(|&i| i == self.selected)
                .or_else(|| {
                    self.parts.get(self.selected).and_then(|part| {
                        pages.iter().position(|&i| self.parts.get(i) == Some(part))
                    })
                })
                .unwrap_or(0);
            let offset =
                position as f32 * (ROW_HEIGHT + ROW_GAP) - (rect.height() - ROW_HEIGHT) / 2.;
            scroll = scroll.vertical_scroll_offset(offset.max(0.));
        }
        scroll.show_rows(&mut list, ROW_HEIGHT, pages.len(), |ui, rows| {
            for i in rows {
                self.page_row(ui, pages[i], busy);
            }
        });
        self.ordered_cache = pages;
    }
    fn preview(&mut self, ui: &mut Ui) {
        let n = self.count();
        let previous_zoom = self.zoom;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            ui.spacing_mut().interact_size.y = 32.;
            ui.spacing_mut().button_padding = vec2(8., 5.);
            ui.visuals_mut().widgets.inactive.bg_fill = card_color();
            ui.visuals_mut().widgets.inactive.weak_bg_fill = card_color();
            if preview_nav_button(ui, false, n > 0 && self.selected > 0) {
                self.select(self.selected - 1, true);
            }
            if preview_nav_button(ui, true, self.selected + 1 < n) {
                self.select(self.selected + 1, true);
            }
            if n > 0 {
                ui.label(tr("Page"));
                let mut page = self.selected + 1;
                let edit = numeric_field(
                    ui,
                    vec2(47., 32.),
                    egui::DragValue::new(&mut page)
                        .range(1..=n)
                        .speed(1.)
                        .update_while_editing(false),
                )
                .on_hover_text(tr("Enter a page number or drag to navigate"));
                if edit.changed() {
                    self.select(page - 1, true);
                }
                caption(ui, format!("/ {n}"));
            } else {
                caption(ui, tr("Page preview"));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = self.zoom.label();
                smooth_combo(ui, "page-preview-zoom", label, 108., |ui| {
                    for z in [
                        Zoom::FitPage,
                        Zoom::FitWidth,
                        Zoom::Free(0.25),
                        Zoom::Free(0.5),
                        Zoom::Free(0.75),
                        Zoom::Free(1.25),
                        Zoom::Free(1.5),
                        Zoom::Free(2.),
                        Zoom::Free(3.),
                        Zoom::Free(4.),
                        Zoom::Free(6.),
                        Zoom::Free(8.),
                    ] {
                        if animated_choice(ui, self.zoom == z, &z.label()) {
                            self.zoom = z;
                        }
                    }
                });
            });
        });
        if previous_zoom != self.zoom {
            self.detail_warning = None;
            self.pan = Vec2::ZERO;
            self.scroll_grab = [None; 2];
            self.settle_until = ui.input(|i| i.time) + RENDER_SETTLE_SECONDS;
        }
        if n > 0 {
            let kept = self.kept[self.selected];
            let row_height = ui.spacing().interact_size.y;
            ui.spacing_mut().interact_size.y = 18.;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                let (dot, _) = ui.allocate_exact_size(vec2(8., 12.), Sense::hover());
                let color = if !self.custom() || kept {
                    accent()
                } else {
                    danger()
                };
                ui.painter().circle_filled(dot.center(), 3.5, color);
                ui.label(
                    RichText::new(if self.custom() {
                        if kept {
                            tr("Included in output").to_string()
                        } else {
                            tr("Excluded from output").to_string()
                        }
                    } else if self.mode == Some(Tool::Rotate) {
                        let a = self.rotation(self.selected);
                        if a == 0 {
                            tr("Unchanged orientation").into()
                        } else {
                            lf!(
                                "{}° clockwise preview",
                                "Xoay {}° theo chiều kim đồng hồ",
                                a as u16 * 90
                            )
                        }
                    } else if let Some(p) = self.parts.get(self.selected) {
                        lf!("Output part {p}", "Phần đầu ra {p}")
                    } else {
                        tr("Source page").to_string()
                    })
                    .size(12.)
                    .color(color),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(
                            if (self.pending.is_some() || self.detail_status)
                                && self.textures.contains_key(&self.selected)
                            {
                                tr("Sharpening preview…")
                            } else if self.detail_warning.is_some() {
                                tr("Detail fallback active")
                            } else {
                                tr("Ctrl + wheel to zoom")
                            },
                        )
                        .size(12.)
                        .color(muted()),
                    )
                    .on_hover_text(
                        self.detail_warning
                            .as_deref()
                            .unwrap_or(tr("Hold Ctrl and scroll over the page to zoom")),
                    );
                });
            });
            ui.spacing_mut().interact_size.y = row_height;
        } else if let Some(error) = &self.error {
            label_trunc(ui, localize_message(error), danger(), 12.);
        } else {
            caption(
                ui,
                if self.loading {
                    tr("Reading PDF…")
                } else {
                    tr("Open a PDF to inspect its pages.")
                },
            );
        }
        // A fixed outer canvas and a separate, inset clipping rectangle. The
        // inset stays visible at every scroll offset, even on a zoomed page.
        let (canvas, _) =
            ui.allocate_exact_size(ui.available_size().max(vec2(1., 1.)), Sense::hover());
        smooth_rect(
            &ui.painter_at(canvas),
            canvas,
            R_TILE,
            view_bg(),
            Stroke::new(1.0_f32, border()),
            StrokeKind::Inside,
        );
        let viewport = canvas.shrink(PREVIEW_GUTTER);
        if !viewport.is_positive() {
            return;
        }
        #[cfg(test)]
        {
            self.preview_bounds = Some(viewport);
        }
        let mut child = fixed_child(ui, viewport, "pdf-preview-viewport");
        if n == 0 {
            child.painter().text(
                viewport.center(),
                Align2::CENTER_CENTER,
                if self.loading {
                    tr("Reading PDF…")
                } else {
                    tr("No page to preview")
                },
                FontId::proportional(16.),
                muted(),
            );
            return;
        }
        let rotation = self.rotation(self.selected);
        let source = self
            .textures
            .get(&self.selected)
            .map(|t| t.size_vec2())
            .unwrap_or(vec2(595., 842.));
        let source = if rotation % 2 == 1 {
            vec2(source.y, source.x)
        } else {
            source
        };
        let mut layout = ViewLayout::new(viewport, source, self.zoom);
        self.pan = layout.clamp_pan(self.pan);
        let (zoom_delta, pointer, now, dpi, texture_limit) = child.input(|i| {
            (
                i.zoom_delta(),
                i.pointer.hover_pos(),
                i.time,
                i.pixels_per_point(),
                i.max_texture_side,
            )
        });
        // Consume egui's smoothly accumulated Ctrl-wheel zoom factor only
        // when the pointer is inside the preview. Keep the document point
        // underneath the pointer fixed as the zoom changes.
        if let Some(pointer) = pointer.filter(|p| viewport.contains(*p)) {
            if child.rect_contains_pointer(viewport)
                && zoom_delta.is_finite()
                && (zoom_delta - 1.).abs() > 0.0001
            {
                let old = layout.paper_rect(self.pan);
                let relative = layout.paper_size.x / ViewLayout::width_basis(viewport);
                let next = (relative * zoom_delta).clamp(MIN_ZOOM, MAX_ZOOM);
                self.zoom = Zoom::Free(next);
                self.detail_warning = None;
                layout = ViewLayout::new(viewport, source, self.zoom);
                self.pan = layout.anchor(old, pointer);
                self.scroll_grab = [None; 2];
                self.settle_until = now + RENDER_SETTLE_SECONDS;
                ui.ctx().request_repaint();
            }
        }
        let pan_hit = child.interact(layout.view, child.id().with("page-pan"), Sense::drag());
        if pan_hit.dragged() {
            self.pan = layout.clamp_pan(self.pan - child.input(|i| i.pointer.delta()));
            child.ctx().request_repaint();
        }
        if child.rect_contains_pointer(layout.view) {
            let delta = child.input_mut(|i| {
                let d = i.smooth_scroll_delta;
                i.smooth_scroll_delta = Vec2::ZERO;
                d
            });
            if delta != Vec2::ZERO {
                self.pan = layout.clamp_pan(self.pan - delta);
                child.ctx().request_repaint();
            }
        }
        self.pan = layout.clamp_pan(self.pan);
        // Non-overlay scrollbars occupy dedicated gutters. A fixed geometry
        // avoids scrollbar animation shifting the zoom anchor or page scale.
        for axis in 0..2 {
            if let Some(track) = layout.track(axis) {
                self.pan[axis] = scroll_bar(
                    &mut child,
                    track,
                    axis,
                    self.pan[axis],
                    layout.view.size()[axis],
                    layout.content[axis],
                    &mut self.scroll_grab[axis],
                );
            } else {
                self.scroll_grab[axis] = None;
            }
        }
        let target = BASE_EDGE.min(texture_limit.max(1) as u32);
        #[cfg(not(windows))]
        {
            self.mock_target = target;
        }
        let settled = now >= self.settle_until;
        if !settled {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(
                (self.settle_until - now).max(0.01),
            ));
        }
        self.request(self.selected, target, settled);
        let Some(texture) = self.textures.get(&self.selected) else {
            if let Some(pool) = &self.detail_pool {
                pool.set(&[]);
            }
            let text = if self.requests.is_none()
                || self.failed.iter().any(|(i, _)| *i == self.selected) && self.pending.is_none()
            {
                tr("Preview unavailable")
            } else {
                tr("Rendering page…")
            };
            child.painter().text(
                viewport.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(16.),
                muted(),
            );
            return;
        };
        // Strict clip rectangle and pixel-aligned page edges, independent of
        // zoom, DPI, scroll positions, or the resolution of a pending render.
        let paper = snap_to_pixels(layout.paper_rect(self.pan), dpi);
        #[cfg(test)]
        {
            self.painted_page = Some(paper);
        }
        let painter = child.painter().with_clip_rect(layout.view);
        paint_page(&painter, paper, texture, rotation);
        let mut keys = visible_regions(paper, layout.view, dpi, texture_limit, self.selected);
        for key in &mut keys {
            key.rotation = rotation;
        }
        #[cfg(not(windows))]
        {
            self.mock_regions = keys.clone();
        }
        self.detail_status = false;
        let mut missing = Vec::new();
        for key in keys.iter().copied() {
            if let Some(tex) = self.detail.get(&key) {
                let r = region_rect(paper, key.region, dpi);
                painter.image(
                    tex.id(),
                    r,
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                );
                self.touch_detail(key);
            } else if !self.detail_failed.contains(&key) {
                self.detail_status = self.detail_pool.is_some();
                missing.push(key);
            }
        }
        if let Some(pool) = &self.detail_pool {
            // While Ctrl-wheel is still moving, scale the existing preview
            // immediately and cancel obsolete work. Once stable, render the
            // center-first visible set concurrently instead of a frame per tile.
            pool.set(if settled { &missing } else { &[] });
        }
    }
    pub fn show(&mut self, ui: &mut Ui, busy: bool, height: f32) {
        let before = ui.available_height();
        if let Some(error) = &self.preview_error {
            label_trunc(ui, error, muted(), 12.);
        }
        let error_height = (before - ui.available_height()).max(0.);
        let w = ui.available_width();
        let right = (w * 0.27).clamp(238., 298.);
        let left = w - right - 12.;
        let h = (height - error_height).min(ui.available_height()).max(1.);
        let (workspace, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let preview_rect = Rect::from_min_size(workspace.min, vec2(left, h));
        let list_rect = Rect::from_min_max(
            pos2(preview_rect.right() + 12., workspace.top()),
            workspace.max,
        );
        for rect in [preview_rect, list_rect] {
            smooth_rect(
                &ui.painter_at(rect),
                rect,
                R_CARD,
                card_color(),
                Stroke::new(1.0_f32, border()),
                StrokeKind::Inside,
            );
        }
        let mut preview = fixed_child(ui, preview_rect.shrink(PANE_INSET), "preview-pane");
        self.preview(&mut preview);
        let mut list = fixed_child(ui, list_rect.shrink(PANE_INSET), "page-list-pane");
        self.page_list(&mut list, busy);
    }
    #[cfg(not(windows))]
    pub(super) fn mock_render_detail(
        &mut self,
        r: &paperflow::preview_pdf::Renderer,
        ctx: &egui::Context,
    ) -> Result<()> {
        for key in self.mock_regions.clone() {
            self.cache_detail(ctx, key, key.render(r)?);
        }
        Ok(())
    }
    #[cfg(not(windows))]
    pub(super) fn mock_render_target(&self) -> u32 {
        self.mock_target.max(192)
    }
    #[cfg(not(windows))]
    pub(super) fn mock_zoom(&mut self, zoom: &str) {
        self.zoom = match zoom {
            "width" => Zoom::FitWidth,
            "page" => Zoom::FitPage,
            other => other
                .parse::<f32>()
                .ok()
                .map(|p| Zoom::Free((p / 100.).clamp(MIN_ZOOM, MAX_ZOOM)))
                .unwrap_or(Zoom::FitPage),
        };
    }
    #[cfg(test)]
    pub(super) fn preview_clip(&self) -> Option<Rect> {
        self.preview_bounds
    }
    #[cfg(test)]
    pub(super) fn list_clip(&self) -> Option<Rect> {
        self.list_bounds
    }
    #[cfg(not(windows))]
    pub(super) fn set_mock_first(
        &mut self,
        path: &Path,
        count: usize,
        image: image::RgbaImage,
        ctx: &egui::Context,
    ) {
        self.set_mock(path, vec![image], ctx);
        self.kept.resize(count, true);
        if count > 2 {
            self.kept[2] = false;
        }
    }
    #[cfg(not(windows))]
    pub fn set_mock(&mut self, path: &Path, images: Vec<image::RgbaImage>, ctx: &egui::Context) {
        self.path = Some(path.to_owned());
        self.kept = vec![true; images.len()];
        for (i, im) in images.into_iter().enumerate() {
            let size = [im.width() as usize, im.height() as usize];
            self.resolutions.insert(i, size[0].max(size[1]) as u32);
            self.textures.insert(
                i,
                ctx.load_texture(
                    format!("mock-pdf-{i}"),
                    egui::ColorImage::from_rgba_unmultiplied(size, im.as_raw()),
                    preview_texture_options(),
                ),
            );
        }
        if self.kept.len() > 2 {
            self.kept[2] = false;
        }
    }
}
#[derive(Debug, Clone, Copy)]
struct ViewLayout {
    outer: Rect,
    view: Rect,
    paper_size: Vec2,
    content: Vec2,
}
impl ViewLayout {
    fn width_basis(viewport: Rect) -> f32 {
        (viewport.width() - SCROLL_GUTTER - 2. * PAPER_MARGIN).max(1.)
    }
    fn new(outer: Rect, source: Vec2, zoom: Zoom) -> Self {
        // Fit page uses the entire space; other modes reserve stable gutters
        // for scrolling so width and cursor anchors don't oscillate.
        let view = if zoom == Zoom::FitPage {
            outer
        } else {
            Rect::from_min_size(
                outer.min,
                (outer.size() - Vec2::splat(SCROLL_GUTTER)).max(Vec2::splat(1.)),
            )
        };
        let available = (view.size() - Vec2::splat(2. * PAPER_MARGIN)).max(Vec2::splat(1.));
        let fit_width = available.x / source.x.max(1.);
        let fit_height = available.y / source.y.max(1.);
        let paper_size = source
            * match zoom {
                Zoom::FitPage => fit_width.min(fit_height),
                Zoom::FitWidth => fit_width,
                Zoom::Free(factor) => fit_width * factor,
            };
        let content = (paper_size + Vec2::splat(2. * PAPER_MARGIN)).max(view.size());
        Self {
            outer,
            view,
            paper_size,
            content,
        }
    }
    fn paper_origin(self) -> Vec2 {
        (self.content - self.paper_size) * 0.5
    }
    fn paper_rect(self, pan: Vec2) -> Rect {
        Rect::from_min_size(self.view.min + self.paper_origin() - pan, self.paper_size)
    }
    fn clamp_pan(self, pan: Vec2) -> Vec2 {
        pan.max(Vec2::ZERO)
            .min((self.content - self.view.size()).max(Vec2::ZERO))
    }
    fn anchor(self, old_paper: Rect, at: egui::Pos2) -> Vec2 {
        let local = (at - old_paper.min) / old_paper.size().max(Vec2::splat(1.));
        let uv = local.max(Vec2::ZERO).min(Vec2::splat(1.));
        self.clamp_pan(self.paper_origin() + uv * self.paper_size - (at - self.view.min))
    }
    fn track(self, axis: usize) -> Option<Rect> {
        if self.content[axis] <= self.view.size()[axis] + 0.5 {
            return None;
        }
        if axis == 0 {
            Some(Rect::from_min_max(
                pos2(self.view.left(), self.view.bottom() + 5.),
                pos2(self.view.right(), self.outer.bottom()),
            ))
        } else {
            Some(Rect::from_min_max(
                pos2(self.view.right() + 5., self.view.top()),
                pos2(self.outer.right(), self.view.bottom()),
            ))
        }
    }
}
fn scroll_bar(
    ui: &mut Ui,
    track: Rect,
    axis: usize,
    mut offset: f32,
    visible: f32,
    total: f32,
    grab: &mut Option<f32>,
) -> f32 {
    let max_offset = (total - visible).max(0.);
    let length = track.size()[axis];
    let thumb_len = (length * visible / total.max(1.)).clamp(length.min(20.), length);
    let travel = (length - thumb_len).max(1.);
    let start = track.min[axis] + offset / max_offset.max(1.) * travel;
    let response = ui.interact(
        track.expand(2.).intersect(ui.clip_rect()),
        ui.id().with(("preview-scrollbar", axis)),
        Sense::click_and_drag(),
    );
    if response.is_pointer_button_down_on() || response.clicked() {
        if let Some(pointer) = response.interact_pointer_pos() {
            let value = *grab.get_or_insert_with(|| {
                if pointer[axis] >= start && pointer[axis] <= start + thumb_len {
                    pointer[axis] - start
                } else {
                    thumb_len * 0.5
                }
            });
            offset = ((pointer[axis] - track.min[axis] - value) / travel * max_offset)
                .clamp(0., max_offset);
            ui.ctx().request_repaint();
        }
    } else {
        *grab = None;
    }
    let mut thumb = track;
    thumb.min[axis] = track.min[axis] + offset / max_offset.max(1.) * travel;
    thumb.max[axis] = thumb.min[axis] + thumb_len;
    smooth_fill(ui.painter(), track, 4., scroll_track());
    let hot = motion(ui, &response, true).max(press_motion(ui, &response, true));
    smooth_fill(
        ui.painter(),
        thumb,
        4.,
        blend(scroll_thumb(), accent(), hot),
    );
    offset
}
fn resolution_is_close(current: u32, desired: u32) -> bool {
    current >= desired && current <= desired.saturating_add(64) || current.abs_diff(desired) <= 24
}
// Tile coordinates are integers in the snapped physical-pixel page grid.
pub(super) fn visible_regions(
    paper: Rect,
    viewport: Rect,
    dpi: f32,
    limit: usize,
    page: usize,
) -> Vec<DetailKey> {
    let visible = paper.intersect(viewport);
    if !visible.is_positive() || dpi <= 0. {
        return vec![];
    }
    let full = [
        (paper.width() * dpi).round().max(1.) as u32,
        (paper.height() * dpi).round().max(1.) as u32,
    ];
    let tile = TILE_EDGE.min(limit.max(1) as u32);
    let min = (visible.min - paper.min) * dpi;
    let max = (visible.max - paper.min) * dpi;
    let mut keys = Vec::new();
    let x0 = (min.x.floor().max(0.) as u32 / tile) * tile;
    let y0 = (min.y.floor().max(0.) as u32 / tile) * tile;
    for y in (y0..(max.y.ceil() as u32).min(full[1])).step_by(tile as usize) {
        for x in (x0..(max.x.ceil() as u32).min(full[0])).step_by(tile as usize) {
            keys.push(DetailKey {
                page,
                rotation: 0,
                region: Region {
                    full,
                    origin: [x, y],
                    size: [tile.min(full[0] - x), tile.min(full[1] - y)],
                },
            });
        }
    }
    // Center tile first, so the area being viewed sharpens first.
    let center = (visible.center() - paper.min) * dpi;
    keys.sort_by_key(|key| {
        let r = key.region;
        ((vec2(
            r.origin[0] as f32 + r.size[0] as f32 / 2.,
            r.origin[1] as f32 + r.size[1] as f32 / 2.,
        ) - center)
            .length_sq()) as u64
    });
    let mut bytes = 0usize;
    keys.retain(|k| {
        let n = k.region.size[0] as usize * k.region.size[1] as usize * 4;
        if bytes + n > DETAIL_CACHE_BYTES {
            false
        } else {
            bytes += n;
            true
        }
    });
    keys
}
pub(super) fn region_rect(paper: Rect, r: Region, dpi: f32) -> Rect {
    // Derive both ends from the same grid; adjacent tiles share exactly
    // the same floating-point coordinate at fractional display scales.
    Rect::from_min_max(
        paper.min + vec2(r.origin[0] as f32, r.origin[1] as f32) / dpi,
        paper.min
            + vec2(
                (r.origin[0] + r.size[0]) as f32,
                (r.origin[1] + r.size[1]) as f32,
            ) / dpi,
    )
}
pub(super) fn snap_to_pixels(rect: Rect, dpi: f32) -> Rect {
    let snap = |p: egui::Pos2| pos2((p.x * dpi).round() / dpi, (p.y * dpi).round() / dpi);
    Rect::from_min_size(
        snap(rect.min),
        vec2(
            (rect.width() * dpi).round().max(1.) / dpi,
            (rect.height() * dpi).round().max(1.) / dpi,
        ),
    )
}
fn paint_page(painter: &egui::Painter, paper: Rect, texture: &egui::TextureHandle, rotation: u8) {
    smooth_fill(
        painter,
        paper.translate(vec2(2., 3.)),
        2.,
        Color32::from_black_alpha(28),
    );
    painter.rect_filled(paper, 0., Color32::WHITE);
    let corners = [
        paper.left_top(),
        paper.right_top(),
        paper.right_bottom(),
        paper.left_bottom(),
    ];
    let uv = [pos2(0., 0.), pos2(1., 0.), pos2(1., 1.), pos2(0., 1.)];
    let mut mesh = egui::Mesh::with_texture(texture.id());
    for i in 0..4 {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: corners[i],
            uv: uv[(i + 4 - rotation as usize % 4) % 4],
            color: Color32::WHITE,
        });
    }
    mesh.indices.extend([0, 1, 2, 0, 2, 3]);
    painter.add(egui::Shape::mesh(mesh));
    painter.rect_stroke(
        paper.expand(1.),
        0.,
        Stroke::new(1.0_f32, border()),
        StrokeKind::Outside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sorting_is_read_only_and_supports_part_starts() {
        let ctx = egui::Context::default();
        let mut e = PageEditor::default();
        e.kept = vec![true, false, true, true, true, true, true];
        e.configure(Tool::SplitAfter, "2,5", &ctx);
        e.list_order = ListOrder::PartDesc;
        assert_eq!(e.ordered_pages(), vec![5, 6, 2, 3, 4, 0, 1]);
        e.list_order = ListOrder::LargestPart;
        assert_eq!(e.ordered_pages(), vec![2, 3, 4, 0, 1, 5, 6]);
        e.list_order = ListOrder::PartStarts;
        assert_eq!(e.ordered_pages(), vec![0, 2, 5]);
        e.configure(Tool::CustomSplit, "", &ctx);
        e.list_order = ListOrder::RemovedFirst;
        assert_eq!(e.ordered_pages()[0], 1);
        assert_eq!(e.expression().unwrap(), "1,3-7");
    }
    #[test]
    fn rotate_ranges_and_tile_mapping() {
        let ctx = egui::Context::default();
        let mut e = PageEditor::default();
        e.kept = vec![true; 4];
        e.configure_rotation("2,4", 90, &ctx);
        assert_eq!(e.rotation(0), 0);
        assert_eq!(e.rotation(1), 1);
        assert_eq!(e.page_status(3), "90°");
        let region = Region {
            full: [400, 600],
            origin: [50, 70],
            size: [100, 120],
        };
        for (rotation, expected) in [
            (
                1,
                Region {
                    full: [600, 400],
                    origin: [70, 250],
                    size: [120, 100],
                },
            ),
            (
                2,
                Region {
                    full: [400, 600],
                    origin: [250, 410],
                    size: [100, 120],
                },
            ),
            (
                3,
                Region {
                    full: [600, 400],
                    origin: [410, 50],
                    size: [120, 100],
                },
            ),
        ] {
            let key = DetailKey {
                page: 0,
                rotation,
                region,
            };
            assert_eq!(key.source_region(), expected);
            expected.validate().unwrap();
        }
    }
    #[test]
    fn preview_cache_and_request_queue_are_bounded() {
        let mut editor = PageEditor::default();
        editor.kept = vec![true; 56];
        let ctx = egui::Context::default();
        for i in 0..12 {
            let tex = ctx.load_texture(
                "test",
                egui::ColorImage::new([1, 1], Color32::WHITE),
                egui::TextureOptions::LINEAR,
            );
            editor.cache(i, 1, tex);
        }
        assert_eq!(editor.textures.len(), CACHE_LIMIT);
        assert!(!editor.textures.contains_key(&0));
        assert!(editor.textures.contains_key(&11));
        let (tx, rx) = mpsc::channel();
        editor.requests = Some(tx);
        editor.request(0, 768, true);
        for i in 1..7 {
            editor.select(i, true);
            editor.request(i, 768, true);
        }
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![RenderRequest::Base(0, 768)]
        );
        editor.pending = None;
        editor.request(editor.selected, 1536, true);
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            vec![RenderRequest::Base(6, 1536)]
        );
        assert_eq!(editor.kept_count(), 56);
    }
    #[test]
    fn details_are_pixel_aligned_and_bounded_at_very_high_zoom() {
        let view = Rect::from_min_size(pos2(20., 30.), vec2(720., 500.));
        for dpi in [1., 1.25, 1.5, 2., 3.] {
            for factor in [0.1, 0.5, 1., 2., 4., 8.] {
                let layout = ViewLayout::new(view, vec2(595., 842.), Zoom::Free(factor));
                let paper =
                    snap_to_pixels(layout.paper_rect(layout.clamp_pan(vec2(400., 600.))), dpi);
                let keys = visible_regions(paper, view, dpi, 8192, 0);
                assert!(!keys.is_empty());
                for key in keys {
                    key.region.validate().unwrap();
                    assert!(key.region.size.iter().all(|&n| n <= TILE_EDGE));
                    let r = region_rect(paper, key.region, dpi);
                    assert!(r.intersects(view));
                    assert!(((r.min.x * dpi).round() - r.min.x * dpi).abs() < 0.01);
                    assert!(((r.height() * dpi).round() - r.height() * dpi).abs() < 0.01);
                }
            }
        }
    }
    #[test]
    fn cursor_anchor_preserves_document_point_without_edge_clamping() {
        let viewport = Rect::from_min_size(pos2(250., 180.), vec2(600., 450.));
        let page = vec2(595., 842.);
        let old = ViewLayout::new(viewport, page, Zoom::Free(1.5));
        let old_pan = vec2(90., 180.);
        let pointer = viewport.center() + vec2(65., -50.);
        let a = old.paper_rect(old_pan);
        let uv_before = (pointer - a.min) / a.size();
        let new = ViewLayout::new(viewport, page, Zoom::Free(2.3));
        let b = new.paper_rect(new.anchor(a, pointer));
        let uv_after = (pointer - b.min) / b.size();
        assert!((uv_before - uv_after).length() < 0.0001);
    }
    #[test]
    fn split_modes_show_groups_without_changing_custom_selection() {
        let ctx = egui::Context::default();
        let mut e = PageEditor::default();
        e.kept = vec![true, false, true, true, true, true, true];
        e.configure(Tool::SplitEvery, "3", &ctx);
        assert_eq!(e.parts, vec![1, 1, 1, 2, 2, 2, 3]);
        assert_eq!(e.page_status(1), "Part 1");
        e.configure(Tool::SplitAfter, "5,2,2", &ctx);
        assert_eq!(e.parts, vec![1, 1, 2, 2, 2, 3, 3]);
        e.configure(Tool::SplitAfter, "99", &ctx);
        assert!(e.parts.is_empty());
        e.configure(Tool::SplitSize, "10", &ctx);
        assert!(e.plan_message.contains("when splitting"));
        e.configure(Tool::CustomSplit, "", &ctx);
        assert_eq!(e.expression().unwrap(), "1,3-7");
    }
    #[test]
    fn selection_ranges_follow_visible_keep_flags() {
        let mut editor = PageEditor::default();
        editor.kept = vec![true, true, false, true, true, false, true];
        assert_eq!(editor.expression().unwrap(), "1-2,4-5,7");
        assert_eq!(editor.kept_count(), 5);
        editor.kept.fill(false);
        assert!(editor.expression().is_err());
        editor.kept.fill(true);
        assert_eq!(editor.expression().unwrap(), "1-7");
    }
}
