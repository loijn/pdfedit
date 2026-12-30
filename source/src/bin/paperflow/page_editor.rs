use super::*;
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::Sender,
};

enum Event {
    Count(usize),
    Image(usize, image::RgbaImage),
    Failed(usize, String),
    PreviewError(String),
    OpenError(String),
}
#[derive(Default)]
pub(super) struct PageEditor {
    path: Option<PathBuf>,
    kept: Vec<bool>,
    textures: HashMap<usize, egui::TextureHandle>,
    requested: HashSet<usize>,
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
                    send(Event::PreviewError(format!("Thumbnail preview unavailable: {e:#}. You can still select pages by number.")));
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
                let event = match renderer.render(i, 260) {
                    Ok(image) => Event::Image(i, image),
                    Err(e) => Event::Failed(i, format!("Page {} thumbnail: {e:#}", i + 1)),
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
                    self.textures.insert(i, tex);
                }
                Event::Failed(i, msg) => {
                    self.failed.insert(i);
                    self.preview_error = Some(msg);
                }
                Event::PreviewError(msg) => {
                    self.preview_error = Some(msg);
                    self.requests = None;
                }
                Event::OpenError(msg) => {
                    self.error = Some(msg);
                    self.loading = false;
                    self.requests = None;
                }
            }
        }
    }
    fn request(&mut self, i: usize) {
        if self.requested.insert(i) {
            if let Some(tx) = &self.requests {
                let _ = tx.send(i);
            }
        }
    }
    fn tile(&mut self, ui: &mut Ui, i: usize, w: f32, busy: bool) {
        self.request(i);
        let (r, response) = ui.allocate_exact_size(
            vec2(w, 211.),
            if busy { Sense::hover() } else { Sense::click() },
        );
        let kept = self.kept[i];
        if response.clicked() && !busy {
            self.kept[i] = !kept;
        }
        let kept = self.kept[i];
        let p = ui.painter_at(r);
        let bg = if kept {
            Color32::from_rgb(246, 251, 249)
        } else {
            Color32::from_rgb(251, 241, 241)
        };
        let border = if response.hovered() {
            ACCENT
        } else if kept {
            Color32::from_rgb(174, 216, 204)
        } else {
            Color32::from_rgb(220, 182, 182)
        };
        p.rect(r, 8., bg, Stroke::new(1.0_f32, border), StrokeKind::Inside);
        let image_area =
            Rect::from_min_max(r.min + vec2(8., 8.), pos2(r.max.x - 8., r.max.y - 43.));
        if let Some(texture) = self.textures.get(&i) {
            let s = texture.size_vec2();
            let scale = (image_area.width() / s.x).min(image_area.height() / s.y);
            let ir = Rect::from_center_size(image_area.center(), s * scale);
            p.rect_filled(ir.expand(1.), 1., BORDER);
            p.image(
                texture.id(),
                ir,
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                if kept {
                    Color32::WHITE
                } else {
                    Color32::from_gray(180)
                },
            );
        } else {
            let paper = Rect::from_center_size(
                image_area.center(),
                vec2(image_area.width().min(88.), 118.),
            );
            p.rect(
                paper,
                2.,
                Color32::WHITE,
                Stroke::new(1.0_f32, BORDER),
                StrokeKind::Inside,
            );
            p.text(
                paper.center(),
                Align2::CENTER_CENTER,
                format!("{}", i + 1),
                FontId::proportional(23.),
                MUTED,
            );
            p.text(
                pos2(image_area.center().x, image_area.bottom() - 5.),
                Align2::CENTER_CENTER,
                if self.failed.contains(&i) || self.requests.is_none() {
                    "No preview"
                } else {
                    "Loading…"
                },
                FontId::proportional(10.),
                MUTED,
            );
        }
        let c = if kept { ACCENT } else { DANGER };
        p.text(
            pos2(r.center().x, r.bottom() - 28.),
            Align2::CENTER_CENTER,
            format!("Page {}", i + 1),
            FontId::proportional(13.),
            INK,
        );
        p.text(
            pos2(r.center().x, r.bottom() - 12.),
            Align2::CENTER_CENTER,
            if kept { "✓ Keep" } else { "× Remove" },
            FontId::proportional(12.),
            c,
        );
        response.on_hover_text(if kept {
            "Click to remove this page"
        } else {
            "Click to keep this page"
        });
    }
    pub fn show(&mut self, ui: &mut Ui, busy: bool) {
        if let Some(error) = &self.error {
            ui.label(RichText::new(error).color(DANGER));
            return;
        }
        if self.loading {
            ui.horizontal(|ui| {
                ui.spinner();
                caption(ui, "Reading PDF pages…");
            });
            return;
        }
        if self.kept.is_empty() {
            caption(ui, "Choose a PDF to display its pages.");
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let keep = self.kept_count();
            ui.label(
                RichText::new(format!("{keep} of {} kept", self.count()))
                    .strong()
                    .color(ACCENT),
            );
            if secondary(ui, "Keep all", vec2(80., 30.), !busy) {
                self.kept.fill(true);
            }
            if secondary(ui, "Remove all", vec2(99., 30.), !busy) {
                self.kept.fill(false);
            }
            if secondary(ui, "Invert", vec2(70., 30.), !busy) {
                for k in &mut self.kept {
                    *k = !*k;
                }
            }
        });
        caption(
            ui,
            "Click any page thumbnail to keep or remove it. The original order is preserved.",
        );
        if let Some(error) = &self.preview_error {
            ui.label(RichText::new(error).color(MUTED).size(12.));
        }
        let columns = ((ui.available_width() + 8.) / 158.).floor().max(1.) as usize;
        let w = (ui.available_width() - (columns.saturating_sub(1) as f32) * 8.) / columns as f32;
        let rows = self.count().div_ceil(columns);
        ScrollArea::vertical()
            .id_salt("visual-page-grid")
            .max_height((ui.ctx().screen_rect().height() - 365.).clamp(220., 480.))
            .auto_shrink([false, false])
            .show_rows(ui, 211., rows, |ui, range| {
                for row in range {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.;
                        for i in row * columns..((row + 1) * columns).min(self.count()) {
                            self.tile(ui, i, w, busy);
                        }
                    });
                }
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
