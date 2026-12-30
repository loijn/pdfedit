use super::*;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::mpsc::Sender,
};

enum Event {
    Count(usize),
    Image(usize, image::RgbaImage),
    Failed(usize, String),
    PreviewError(String),
    OpenError(String),
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
enum Zoom {
    #[default]
    FitPage,
    FitWidth,
    Width150,
    Width200,
}
impl Zoom {
    fn label(self) -> &'static str {
        match self {
            Self::FitPage => "Fit page",
            Self::FitWidth => "Fit width",
            Self::Width150 => "150% width",
            Self::Width200 => "200% width",
        }
    }
}
const PREVIEW_RESOLUTION: u32 = 2000;
const CACHE_LIMIT: usize = 5;
const ROW_HEIGHT: f32 = 38.;
const ROW_GAP: f32 = 6.;
const PANE_INSET: f32 = 13.;
const PREVIEW_GUTTER: f32 = 10.;
const PAPER_MARGIN: f32 = 8.;
const VIEW_BG: Color32 = Color32::from_rgb(231, 237, 240);

fn preview_texture_options() -> egui::TextureOptions {
    egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))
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
    pending: Option<usize>,
    cache_order: VecDeque<usize>,
    selected: usize,
    zoom: Zoom,
    scroll_to_selected: bool,
    failed: HashSet<usize>,
    rx: Option<Receiver<Event>>,
    requests: Option<Sender<usize>>,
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
        let (rq_tx, rq_rx) = mpsc::channel();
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
            while let Ok(i) = rq_rx.recv() {
                if i >= n {
                    continue;
                }
                let event = match renderer.render(i, PREVIEW_RESOLUTION) {
                    Ok(image) => Event::Image(i, image),
                    Err(e) => Event::Failed(i, format!("Page {} preview: {e:#}", i + 1)),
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
                Event::Image(i, im) => {
                    let size = [im.width() as usize, im.height() as usize];
                    let data = egui::ColorImage::from_rgba_unmultiplied(size, im.as_raw());
                    let tex =
                        ctx.load_texture(format!("pdf-page-{i}"), data, preview_texture_options());
                    self.pending = None;
                    self.cache(i, tex);
                    ctx.request_repaint();
                }
                Event::Failed(i, msg) => {
                    self.pending = None;
                    self.failed.insert(i);
                    self.preview_error = Some(msg);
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
    fn cache(&mut self, i: usize, texture: egui::TextureHandle) {
        self.textures.insert(i, texture);
        self.touch(i);
        while self.cache_order.len() > CACHE_LIMIT {
            if let Some(old) = self.cache_order.pop_front() {
                self.textures.remove(&old);
            }
        }
    }
    fn touch(&mut self, i: usize) {
        self.cache_order.retain(|n| *n != i);
        self.cache_order.push_back(i);
    }
    fn request(&mut self, i: usize) {
        if self.textures.contains_key(&i) {
            self.touch(i);
            return;
        }
        // One outstanding request, even when navigating rapidly. The next
        // frame after completion asks for the current page, not stale pages.
        if self.pending.is_none() && !self.failed.contains(&i) {
            if let Some(tx) = &self.requests {
                if tx.send(i).is_ok() {
                    self.pending = Some(i);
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
        }
    }
    #[cfg(test)]
    pub fn selected(&self) -> usize {
        self.selected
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
                            Zoom::Width150,
                            Zoom::Width200,
                        ] {
                            ui.selectable_value(&mut self.zoom, z, z.label());
                        }
                    });
            });
        });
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
            });
            ui.spacing_mut().interact_size.y = row_height;
            self.request(self.selected);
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
        contained_scroll_style(&mut child);
        let Some(texture) = self.textures.get(&self.selected) else {
            let text = if self.loading {
                "Reading PDF…"
            } else if n == 0 {
                "No page to preview"
            } else if self.failed.contains(&self.selected) || self.requests.is_none() {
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
        let source_size = texture.size_vec2();
        if self.zoom == Zoom::FitPage {
            // Fit page is never a scroll view: there is no scroll offset or
            // scrollbar animation that could accidentally crop the document.
            let paper_size = scaled_page(source_size, viewport.size(), self.zoom);
            paint_page(child.painter(), viewport, paper_size, texture);
            return;
        }
        let axes = if self.zoom == Zoom::FitWidth {
            [false, true]
        } else {
            [true, true]
        };
        ScrollArea::new(axes)
            .id_salt(("large-page-preview", &self.path, self.selected, self.zoom))
            .auto_shrink([false, false])
            .max_width(viewport.width())
            .max_height(viewport.height())
            .show_viewport(&mut child, |ui, visible| {
                // Scale from the *actual* available scroll viewport, not the
                // enclosing frame; solid scrollbars have their own gutters.
                let paint_clip = visible
                    .translate(ui.max_rect().min.to_vec2())
                    .intersect(viewport);
                ui.set_clip_rect(ui.clip_rect().intersect(paint_clip));
                let paper_size = scaled_page(source_size, visible.size(), self.zoom);
                let mut content =
                    (paper_size + vec2(PAPER_MARGIN * 2., PAPER_MARGIN * 2.)).max(visible.size());
                if !axes[0] {
                    content.x = visible.width();
                }
                let (area, _) = ui.allocate_exact_size(content, Sense::hover());
                paint_page(ui.painter(), area, paper_size, texture);
            });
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
    pub(super) fn mock_zoom(&mut self, zoom: &str) {
        self.zoom = match zoom {
            "width" => Zoom::FitWidth,
            "150" => Zoom::Width150,
            "200" => Zoom::Width200,
            _ => Zoom::FitPage,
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
fn scaled_page(source: Vec2, viewport: Vec2, zoom: Zoom) -> Vec2 {
    let available = (viewport - Vec2::splat(2. * PAPER_MARGIN)).max(Vec2::splat(1.));
    let width_scale = available.x / source.x.max(1.);
    let height_scale = available.y / source.y.max(1.);
    source
        * match zoom {
            Zoom::FitPage => width_scale.min(height_scale),
            Zoom::FitWidth => width_scale,
            Zoom::Width150 => width_scale * 1.5,
            Zoom::Width200 => width_scale * 2.,
        }
}
fn paint_page(painter: &egui::Painter, area: Rect, size: Vec2, texture: &egui::TextureHandle) {
    let paper = Rect::from_center_size(area.center(), size);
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
            editor.cache(i, tex);
        }
        assert_eq!(editor.textures.len(), CACHE_LIMIT);
        assert!(!editor.textures.contains_key(&0));
        assert!(editor.textures.contains_key(&11));
        let (tx, rx) = mpsc::channel();
        editor.requests = Some(tx);
        editor.request(0);
        for i in 1..7 {
            editor.select(i, true);
            editor.request(i);
        }
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), vec![0]);
        editor.pending = None;
        editor.request(editor.selected);
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), vec![6]);
        assert_eq!(editor.kept_count(), 56);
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
