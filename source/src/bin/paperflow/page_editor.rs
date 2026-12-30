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
                    let tex = ctx.load_texture(
                        format!("pdf-page-{i}"),
                        data,
                        egui::TextureOptions::LINEAR,
                    );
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
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::hover());
        let check = Rect::from_center_size(r.left_center() + vec2(17., 0.), vec2(28., 30.));
        let label = Rect::from_min_max(pos2(check.right() + 2., r.top()), r.max);
        let hit = ui.interact(label, ui.id().with(("preview-page", i)), Sense::click());
        if hit.clicked() {
            self.select(i, false);
            ui.ctx().request_repaint();
        }
        let active = i == self.selected;
        let p = ui.painter_at(r);
        p.rect(
            r,
            6.,
            if active {
                ACCENT_LIGHT
            } else if hit.hovered() {
                BG
            } else {
                CARD
            },
            Stroke::new(1.0_f32, if active { ACCENT } else { BORDER }),
            StrokeKind::Inside,
        );
        let mut check_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("keep-page", i))
                .max_rect(check)
                .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
        );
        check_ui
            .add_enabled(!busy, egui::Checkbox::without_text(&mut self.kept[i]))
            .on_hover_text("Checked pages are included in the output");
        p.text(
            label.left_center() + vec2(4., 0.),
            Align2::LEFT_CENTER,
            format!("Page {}", i + 1),
            FontId::proportional(14.),
            INK,
        );
        p.text(
            r.right_center() - vec2(9., 0.),
            Align2::RIGHT_CENTER,
            if self.kept[i] { "Keep" } else { "Remove" },
            FontId::proportional(12.),
            if self.kept[i] { ACCENT } else { DANGER },
        );
        hit.on_hover_text("Preview this page");
    }
    fn page_list(&mut self, ui: &mut Ui, h: f32, busy: bool) {
        ui.set_height(h);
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
            ui.spacing_mut().item_spacing.x = 4.;
            ui.spacing_mut().button_padding = vec2(5., 4.);
            for (label, action) in [("Keep all", 0), ("Remove all", 1), ("Invert", 2)] {
                if ui
                    .add_enabled(
                        !busy && self.count() > 0,
                        Button::new(RichText::new(label).size(12.)).min_size(vec2(0., 28.)),
                    )
                    .clicked()
                {
                    match action {
                        0 => self.kept.fill(true),
                        1 => self.kept.fill(false),
                        _ => self.kept.iter_mut().for_each(|v| *v = !*v),
                    }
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
        caption(ui, "Click a page to preview. Check to keep.");
        ui.spacing_mut().item_spacing.y = 5.;
        let list_height = ui.available_height().max(50.);
        let mut scroll = ScrollArea::vertical()
            .id_salt(("page-selection-list", &self.path))
            .max_height(list_height)
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.scroll_to_selected) {
            let offset = self.selected as f32 * 40. - (list_height - 35.) / 2.;
            scroll = scroll.vertical_scroll_offset(offset.max(0.));
        }
        scroll.show_rows(ui, 35., self.count(), |ui, rows| {
            for i in rows {
                self.page_row(ui, i, busy);
            }
        });
    }
    fn preview(&mut self, ui: &mut Ui, h: f32) {
        ui.set_height(h);
        let n = self.count();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            if secondary(ui, "‹", vec2(29., 30.), n > 0 && self.selected > 0) {
                self.select(self.selected - 1, true);
            }
            if secondary(ui, "›", vec2(29., 30.), self.selected + 1 < n) {
                self.select(self.selected + 1, true);
            }
            if n > 0 {
                ui.label("Page");
                let mut page = self.selected + 1;
                if ui
                    .add(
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
                    .width(92.)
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
            ui.label(
                RichText::new(if kept {
                    "Included in output"
                } else {
                    "Excluded from output"
                })
                .size(12.)
                .color(if kept { ACCENT } else { DANGER }),
            );
            self.request(self.selected);
        } else if let Some(error) = &self.error {
            ui.label(RichText::new(error).color(DANGER).size(12.));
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
        let w = ui.available_width().max(100.);
        let h = ui.available_height().max(90.);
        let frame = Frame::new()
            .fill(Color32::from_rgb(231, 237, 240))
            .corner_radius(6);
        frame.show(ui, |ui| {
            ui.set_width(w);
            ui.set_height(h);
            let tex = self.textures.get(&self.selected);
            let image_size = tex.map(|t| {
                let size = t.size_vec2();
                let fit_width = (w - 28.).max(1.) / size.x;
                let fit_height = (h - 28.).max(1.) / size.y;
                size * match self.zoom {
                    Zoom::FitPage => fit_width.min(fit_height),
                    Zoom::FitWidth => fit_width,
                    Zoom::Width150 => fit_width * 1.5,
                    Zoom::Width200 => fit_width * 2.,
                }
            });
            let content = image_size
                .map(|s| (s + vec2(24., 24.)).max(vec2(w, h)))
                .unwrap_or(vec2(w, h));
            ScrollArea::both()
                .id_salt(("large-page-preview", &self.path, self.selected, self.zoom))
                .auto_shrink([false, false])
                .max_width(w)
                .max_height(h)
                .show(ui, |ui| {
                    let (canvas, _) = ui.allocate_exact_size(content, Sense::hover());
                    let painter = ui.painter_at(canvas);
                    if let (Some(texture), Some(size)) = (tex, image_size) {
                        let paper = Rect::from_center_size(canvas.center(), size);
                        painter.rect_filled(
                            paper.translate(vec2(2., 3.)),
                            2.,
                            Color32::from_black_alpha(25),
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
                    } else {
                        let text = if self.loading {
                            "Reading PDF…"
                        } else if n == 0 {
                            "No page to preview"
                        } else if self.failed.contains(&self.selected) || self.requests.is_none() {
                            "Preview unavailable"
                        } else {
                            "Rendering page…"
                        };
                        painter.text(
                            canvas.center(),
                            Align2::CENTER_CENTER,
                            text,
                            FontId::proportional(16.),
                            MUTED,
                        );
                    }
                });
        });
    }
    pub fn show(&mut self, ui: &mut Ui, busy: bool, height: f32) {
        if let Some(error) = &self.preview_error {
            ui.label(RichText::new(error).color(MUTED).size(12.));
        }
        let w = ui.available_width();
        let right = (w * 0.265).clamp(220., 285.);
        let left = w - right - 10.;
        let h = (height
            - if self.preview_error.is_some() {
                28.
            } else {
                0.
            })
        .max(210.);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.;
            let frame = || {
                Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .corner_radius(10)
                    .inner_margin(Margin::same(10))
            };
            ui.allocate_ui_with_layout(vec2(left, h), Layout::top_down(Align::Min), |ui| {
                frame().show(ui, |ui| {
                    ui.set_width(left - 22.);
                    self.preview(ui, h - 22.);
                });
            });
            ui.allocate_ui_with_layout(vec2(right, h), Layout::top_down(Align::Min), |ui| {
                frame().show(ui, |ui| {
                    ui.set_width(right - 22.);
                    self.page_list(ui, h - 22., busy);
                });
            });
        });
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
                    egui::TextureOptions::LINEAR,
                ),
            );
        }
        if self.kept.len() > 2 {
            self.kept[2] = false;
        }
    }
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
