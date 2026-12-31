use super::*;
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
            Self::FitPage => "Fit page".into(),
            Self::FitWidth => "Fit width".into(),
            Self::Free(factor) => format!("{:.0}% width", factor * 100.),
        }
    }
}
const MIN_ZOOM: f32 = 0.10;
const MAX_ZOOM: f32 = 8.0;
// Render at 150% of the v0.5.5 physical-pixel target (225% of pixel count).
// Scale the safety ceilings too, while still respecting the GPU's own limit.
const PREVIEW_RENDER_SCALE: f32 = 1.5;
const MAX_PREVIEW_EDGE: u32 = 12_288;
const MAX_PREVIEW_PIXELS: f32 = 36_000_000.;
const CACHE_BYTES: usize = 192 * 1024 * 1024;
const SCROLL_GUTTER: f32 = 13.;
const RENDER_SETTLE_SECONDS: f64 = 0.14;
type RenderRequest = (usize, u32);
const CACHE_LIMIT: usize = 5;
const ROW_HEIGHT: f32 = 38.;
const ROW_GAP: f32 = 6.;
const PANE_INSET: f32 = 13.;
const PREVIEW_GUTTER: f32 = 10.;
const PAPER_MARGIN: f32 = 8.;
const VIEW_BG: Color32 = Color32::from_rgb(231, 237, 240);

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
    visuals.extreme_bg_color = Color32::from_rgb(218, 228, 232);
    visuals.widgets.inactive.fg_stroke.color = Color32::from_rgb(143, 161, 168);
    visuals.widgets.hovered.fg_stroke.color = ACCENT;
    visuals.widgets.active.fg_stroke.color = ACCENT;
    // egui's usual 3-point paint margin is useful for text, but unsafe in a
    // PDF viewport: it lets a scrolled page paint outside the visible canvas.
    ui.visuals_mut().clip_rect_margin = 0.;
}
fn preview_nav_button(ui: &mut Ui, next: bool, enabled: bool) -> bool {
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            ui.add_sized(
                vec2(32., 32.),
                Button::new("")
                    .fill(CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .corner_radius(8),
            )
        })
        .inner;
    let c = response.rect.center();
    let d = if next { 1. } else { -1. };
    let color = if enabled {
        INK
    } else {
        Color32::from_rgb(168, 184, 188)
    };
    ui.painter().add(egui::Shape::line(
        vec![
            c + vec2(-3. * d, -5.),
            c + vec2(2. * d, 0.),
            c + vec2(-3. * d, 5.),
        ],
        Stroke::new(1.7_f32, color),
    ));
    response
        .on_hover_text(if next { "Next page" } else { "Previous page" })
        .clicked()
}

#[derive(Default)]
pub(super) struct PageEditor {
    path: Option<PathBuf>,
    kept: Vec<bool>,
    textures: HashMap<usize, egui::TextureHandle>,
    pending: Option<RenderRequest>,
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
    failed: HashSet<RenderRequest>,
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
            while let Ok((i, target)) = rq_rx.recv() {
                if i >= n {
                    continue;
                }
                let event = match renderer.render(i, target) {
                    Ok(image) => Event::Image(i, target, image),
                    Err(e) => Event::Failed(i, target, format!("Page {} preview: {e:#}", i + 1)),
                };
                if !send(event) {
                    return;
                }
            }
        });
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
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
                    self.pending = None;
                }
                Event::OpenError(msg) => {
                    self.error = Some(msg);
                    self.loading = false;
                    self.requests = None;
                    self.pending = None;
                }
            }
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
                if tx.send((i, target)).is_ok() {
                    self.pending = Some((i, target));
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
            self.pan = Vec2::ZERO;
            self.scroll_grab = [None; 2];
            self.settle_until = 0.;
            self.preview_error = None;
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
        let check = Rect::from_min_max(r.min, pos2(r.left() + 36., r.bottom()));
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
            if busy { Sense::hover() } else { Sense::click() },
        );
        if toggle.clicked() && !busy {
            self.kept[i] = !self.kept[i];
            toggle.mark_changed();
            ui.ctx().request_repaint();
        }
        let kept = self.kept[i];
        toggle.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::Checkbox,
                !busy,
                kept,
                format!("Keep page {}", i + 1),
            )
        });
        let active = i == self.selected;
        let p = ui.painter_at(r);
        p.rect(
            r,
            8.,
            if active {
                ACCENT_LIGHT
            } else if hit.hovered() || toggle.hovered() {
                BG
            } else if i % 2 == 0 {
                Color32::from_rgb(249, 251, 252)
            } else {
                CARD
            },
            Stroke::new(1.0_f32, if active { ACCENT } else { BORDER }),
            StrokeKind::Inside,
        );
        let square = Rect::from_center_size(check.center(), vec2(17., 17.));
        let checkbox_fill = if kept {
            if busy {
                Color32::from_rgb(135, 172, 168)
            } else {
                ACCENT
            }
        } else {
            CARD
        };
        let checkbox_border = if kept {
            checkbox_fill
        } else if toggle.hovered() {
            ACCENT
        } else {
            Color32::from_rgb(168, 184, 188)
        };
        p.rect(
            square,
            4.,
            checkbox_fill,
            Stroke::new(1.0_f32, checkbox_border),
            StrokeKind::Inside,
        );
        if kept {
            let c = square.center();
            p.add(egui::Shape::line(
                vec![c + vec2(-4., 0.), c + vec2(-1., 3.), c + vec2(5., -4.)],
                Stroke::new(1.8_f32, Color32::WHITE),
            ));
        }
        if toggle.has_focus() {
            p.rect_stroke(
                square.expand(2.),
                5.,
                Stroke::new(1.0_f32, ACCENT),
                StrokeKind::Inside,
            );
        }
        p.text(
            label.left_center() + vec2(3., 0.),
            Align2::LEFT_CENTER,
            format!("Page {}", i + 1),
            FontId::proportional(14.),
            INK,
        );
        p.text(
            r.right_center() - vec2(10., 0.),
            Align2::RIGHT_CENTER,
            if kept { "Keep" } else { "Remove" },
            FontId::proportional(12.),
            if kept { ACCENT } else { DANGER },
        );
        toggle.on_hover_text(if kept {
            "Remove this page from the output"
        } else {
            "Keep this page in the output"
        });
        hit.on_hover_text("Preview this page");
    }
    fn page_list(&mut self, ui: &mut Ui, busy: bool) {
        ui.horizontal(|ui| {
            heading(ui, "Pages");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                caption(ui, format!("{} total", self.count()));
            });
        });
        let keep = self.kept_count();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{keep} kept")).strong().color(ACCENT));
            ui.label(
                RichText::new(format!("{} removed", self.count() - keep))
                    .color(MUTED)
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
                ("Keep all", 0, 0.32),
                ("Remove all", 1, 0.40),
                ("Invert", 2, 0.28),
            ] {
                if secondary(ui, label, vec2(available * fraction, 32.), enabled) {
                    match action {
                        0 => self.kept.fill(true),
                        1 => self.kept.fill(false),
                        _ => self.kept.iter_mut().for_each(|v| *v = !*v),
                    }
                    ui.ctx().request_repaint();
                }
            }
        });
        ui.separator();
        if self.kept.is_empty() {
            caption(
                ui,
                if self.loading {
                    "Reading PDF pages…"
                } else {
                    "No pages loaded"
                },
            );
            return;
        }
        ui.label(
            RichText::new("Check to keep. Click to preview.")
                .size(12.)
                .color(MUTED),
        );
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
            let offset =
                self.selected as f32 * (ROW_HEIGHT + ROW_GAP) - (rect.height() - ROW_HEIGHT) / 2.;
            scroll = scroll.vertical_scroll_offset(offset.max(0.));
        }
        scroll.show_rows(&mut list, ROW_HEIGHT, self.count(), |ui, rows| {
            for i in rows {
                self.page_row(ui, i, busy);
            }
        });
    }
    fn preview(&mut self, ui: &mut Ui) {
        let n = self.count();
        let previous_zoom = self.zoom;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            ui.spacing_mut().interact_size.y = 32.;
            ui.spacing_mut().button_padding = vec2(8., 5.);
            ui.visuals_mut().widgets.inactive.bg_fill = CARD;
            ui.visuals_mut().widgets.inactive.weak_bg_fill = CARD;
            if preview_nav_button(ui, false, n > 0 && self.selected > 0) {
                self.select(self.selected - 1, true);
            }
            if preview_nav_button(ui, true, self.selected + 1 < n) {
                self.select(self.selected + 1, true);
            }
            if n > 0 {
                ui.label("Page");
                let mut page = self.selected + 1;
                if ui
                    .add_sized(
                        vec2(47., 32.),
                        egui::DragValue::new(&mut page)
                            .range(1..=n)
                            .speed(1.)
                            .update_while_editing(false),
                    )
                    .on_hover_text("Enter a page number or drag to navigate")
                    .changed()
                {
                    self.select(page - 1, true);
                }
                caption(ui, format!("/ {n}"));
            } else {
                caption(ui, "Page preview");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::ComboBox::from_id_salt("page-preview-zoom")
                    .selected_text(self.zoom.label())
                    .width(101.)
                    .show_ui(ui, |ui| {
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
                            ui.selectable_value(&mut self.zoom, z, z.label());
                        }
                    });
            });
        });
        if previous_zoom != self.zoom {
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
                let color = if kept { ACCENT } else { DANGER };
                ui.painter().circle_filled(dot.center(), 3.5, color);
                ui.label(
                    RichText::new(if kept {
                        "Included in output"
                    } else {
                        "Excluded from output"
                    })
                    .size(12.)
                    .color(color),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(
                            if self.pending.is_some() && self.textures.contains_key(&self.selected)
                            {
                                "Sharpening preview…"
                            } else {
                                "Ctrl + wheel to zoom"
                            },
                        )
                        .size(12.)
                        .color(MUTED),
                    );
                });
            });
            ui.spacing_mut().interact_size.y = row_height;
        } else if let Some(error) = &self.error {
            label_trunc(ui, error, DANGER, 12.);
        } else {
            caption(
                ui,
                if self.loading {
                    "Reading PDF…"
                } else {
                    "Open a PDF to inspect its pages."
                },
            );
        }
        // A fixed outer canvas and a separate, inset clipping rectangle. The
        // inset stays visible at every scroll offset, even on a zoomed page.
        let (canvas, _) =
            ui.allocate_exact_size(ui.available_size().max(vec2(1., 1.)), Sense::hover());
        ui.painter_at(canvas).rect(
            canvas,
            8.,
            VIEW_BG,
            Stroke::new(1.0_f32, BORDER),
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
                    "Reading PDF…"
                } else {
                    "No page to preview"
                },
                FontId::proportional(16.),
                MUTED,
            );
            return;
        }
        let source = self
            .textures
            .get(&self.selected)
            .map(|t| t.size_vec2())
            .unwrap_or(vec2(595., 842.));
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
                layout = ViewLayout::new(viewport, source, self.zoom);
                self.pan = layout.anchor(old, pointer);
                self.scroll_grab = [None; 2];
                self.settle_until = now + RENDER_SETTLE_SECONDS;
                ui.ctx().request_repaint();
            }
        }
        let pan_hit = child.interact(layout.view, child.id().with("page-pan"), Sense::drag());
        if pan_hit.dragged() {
            self.pan = layout.clamp_pan(self.pan - pan_hit.drag_delta());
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
        let target = render_target(layout.paper_size, dpi, texture_limit);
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
            let text = if self.requests.is_none()
                || self.failed.iter().any(|(i, _)| *i == self.selected) && self.pending.is_none()
            {
                "Preview unavailable"
            } else {
                "Rendering page…"
            };
            child.painter().text(
                viewport.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(16.),
                MUTED,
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
        paint_page(&child.painter().with_clip_rect(layout.view), paper, texture);
    }
    pub fn show(&mut self, ui: &mut Ui, busy: bool, height: f32) {
        let before = ui.available_height();
        if let Some(error) = &self.preview_error {
            label_trunc(ui, error, MUTED, 12.);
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
            ui.painter_at(rect).rect(
                rect,
                12.,
                CARD,
                Stroke::new(1.0_f32, BORDER),
                StrokeKind::Inside,
            );
        }
        let mut preview = fixed_child(ui, preview_rect.shrink(PANE_INSET), "preview-pane");
        self.preview(&mut preview);
        let mut list = fixed_child(ui, list_rect.shrink(PANE_INSET), "page-list-pane");
        self.page_list(&mut list, busy);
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
    ui.painter()
        .rect_filled(track, 4., Color32::from_rgb(218, 228, 232));
    ui.painter().rect_filled(
        thumb,
        4.,
        if response.hovered() || response.dragged() {
            ACCENT
        } else {
            Color32::from_rgb(143, 161, 168)
        },
    );
    offset
}
fn resolution_is_close(current: u32, desired: u32) -> bool {
    current >= desired && current <= desired.saturating_add(64) || current.abs_diff(desired) <= 24
}
// Supersample the actual physical pixel resolution by 1.5x in both axes.
// A small cache tolerance avoids re-rendering for single-pixel rounding
// changes. Bound by the device's maximum texture, edge and pixel budgets.
fn render_target(paper: Vec2, dpi: f32, texture_limit: usize) -> u32 {
    let long = paper.x.max(paper.y).max(1.);
    let short = paper.x.min(paper.y).max(1.);
    let area_cap = (MAX_PREVIEW_PIXELS * long / short).sqrt().floor();
    let cap = area_cap
        .min(MAX_PREVIEW_EDGE as f32)
        .min(texture_limit.max(1) as f32);
    let previous_target = (long * dpi).round().max(192.);
    let desired = (previous_target * PREVIEW_RENDER_SCALE).round();
    desired.min(cap).max(1.) as u32
}
fn snap_to_pixels(rect: Rect, dpi: f32) -> Rect {
    let snap = |p: egui::Pos2| pos2((p.x * dpi).round() / dpi, (p.y * dpi).round() / dpi);
    Rect::from_min_max(snap(rect.min), snap(rect.max))
}
fn paint_page(painter: &egui::Painter, paper: Rect, texture: &egui::TextureHandle) {
    painter.rect_filled(
        paper.translate(vec2(2., 3.)),
        2.,
        Color32::from_black_alpha(28),
    );
    painter.rect_filled(paper, 0., Color32::WHITE);
    painter.image(
        texture.id(),
        paper,
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        Color32::WHITE,
    );
    painter.rect_stroke(
        paper.expand(1.),
        1.,
        Stroke::new(1.0_f32, BORDER),
        StrokeKind::Outside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), vec![(0, 768)]);
        editor.pending = None;
        editor.request(editor.selected, 1536, true);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), vec![(6, 1536)]);
        assert_eq!(editor.kept_count(), 56);
    }
    #[test]
    fn adaptive_resolution_uses_screen_pixels_and_bounded_cache() {
        assert_eq!(preview_texture_options().mipmap_mode, None);
        let fit = render_target(vec2(400., 600.), 1., 8192);
        let hidpi = render_target(vec2(400., 600.), 1.5, 8192);
        let zoomed = render_target(vec2(1200., 1800.), 1., 8192);
        assert_eq!(fit, 900);
        assert_eq!(hidpi, 1350);
        assert_eq!(zoomed, 2700);
        assert!((5999..=6000).contains(&render_target(vec2(8000., 8000.), 2., 8192)));
        assert_eq!(render_target(vec2(8000., 8000.), 2., 2048), 2048);
        let ctx = egui::Context::default();
        let mut editor = PageEditor::default();
        editor.kept = vec![true; 2];
        let texture = ctx.load_texture(
            "fit",
            egui::ColorImage::new([2, 3], Color32::WHITE),
            preview_texture_options(),
        );
        editor.cache(0, fit, texture);
        let (tx, rx) = mpsc::channel();
        editor.requests = Some(tx);
        editor.request(0, zoomed, false);
        assert!(rx.try_recv().is_err(), "wait until zoom settles");
        editor.request(0, zoomed, true);
        assert_eq!(rx.try_recv().unwrap(), (0, zoomed));
        assert!(
            editor.textures.contains_key(&0),
            "old preview remains visible during rerender"
        );
        editor.pending = None;
        let texture = ctx.load_texture(
            "zoomed",
            egui::ColorImage::new([2, 3], Color32::WHITE),
            preview_texture_options(),
        );
        editor.cache(0, zoomed, texture);
        editor.request(0, fit, true);
        assert_eq!(rx.try_recv().unwrap(), (0, fit), "rerender on zoom out too");
    }
    #[test]
    fn supersampling_scales_every_zoom_and_dpi_by_one_and_a_half() {
        let viewport = Rect::from_min_size(pos2(0., 0.), vec2(620., 460.));
        for source in [vec2(595., 842.), vec2(842., 595.)] {
            for zoom in [
                Zoom::FitPage,
                Zoom::FitWidth,
                Zoom::Free(0.1),
                Zoom::Free(0.5),
                Zoom::Free(1.25),
                Zoom::Free(2.),
                Zoom::Free(4.),
                Zoom::Free(8.),
            ] {
                let layout = ViewLayout::new(viewport, source, zoom);
                for dpi in [1., 1.25, 1.5, 2.] {
                    let long = layout.paper_size.x.max(layout.paper_size.y).max(1.);
                    let short = layout.paper_size.x.min(layout.paper_size.y).max(1.);
                    let old_limit = (16_000_000. * long / short).sqrt().floor().min(8192.);
                    let old_target = (long * dpi).round().max(192.).min(old_limit) as u32;
                    let expected = (old_target as f32 * 1.5).round() as u32;
                    let actual = render_target(layout.paper_size, dpi, 16_384);
                    assert!(
                        actual.abs_diff(expected) <= 2,
                        "zoom {}: old {old_target}, new {actual}, expected {expected}",
                        zoom.label()
                    );
                    assert!(actual <= MAX_PREVIEW_EDGE);
                    assert!((actual as f32).powi(2) * short / long <= MAX_PREVIEW_PIXELS + 2.);
                    assert!(render_target(layout.paper_size, dpi, 2048) <= 2048);
                }
            }
        }
        assert_eq!(render_target(vec2(20_000., 1000.), 2., 16_384), 12_288);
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
