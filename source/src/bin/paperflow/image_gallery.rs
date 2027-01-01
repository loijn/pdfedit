// Visible-row-only, bounded original image thumbnails. One decoder at a time;
// compressed comparison remains a separate, unchanged workflow.
use super::*;
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
struct Key {
    path: PathBuf,
    bytes: u64,
}
impl From<&FileEntry> for Key {
    fn from(f: &FileEntry) -> Self {
        Self {
            path: f.path.clone(),
            bytes: f.bytes,
        }
    }
}
enum Thumbnail {
    Image(egui::TextureHandle),
    Failed,
}
#[derive(Default)]
pub(super) struct Gallery {
    cache: HashMap<Key, Thumbnail>,
    order: VecDeque<Key>,
    pending: Option<(Key, Receiver<Result<image::RgbaImage>>)>,
}
impl Gallery {
    #[cfg(test)]
    pub fn test_loaded(&self) -> usize {
        self.cache
            .values()
            .filter(|item| matches!(item, Thumbnail::Image(_)))
            .count()
    }
    #[cfg(not(windows))]
    pub fn working(&self) -> bool {
        self.pending.is_some()
    }
    fn touch(&mut self, key: &Key) {
        self.order.retain(|k| k != key);
        self.order.push_back(key.clone());
    }
    fn poll(&mut self, ctx: &egui::Context) {
        let result = self.pending.as_ref().map(|(_, rx)| rx.try_recv());
        match result {
            Some(Ok(result)) => {
                let (key, _) = self.pending.take().unwrap();
                let item = match result {
                    Ok(im) => Thumbnail::Image(ctx.load_texture(
                        "image-thumbnail",
                        egui::ColorImage::from_rgba_unmultiplied(
                            [im.width() as usize, im.height() as usize],
                            im.as_raw(),
                        ),
                        egui::TextureOptions::LINEAR,
                    )),
                    Err(_) => Thumbnail::Failed,
                };
                self.cache.insert(key.clone(), item);
                self.touch(&key);
                while self.order.len() > 64
                    || self
                        .cache
                        .values()
                        .map(|v| match v {
                            Thumbnail::Image(t) => t.size()[0] * t.size()[1] * 4,
                            Thumbnail::Failed => 0,
                        })
                        .sum::<usize>()
                        > 48 * 1024 * 1024
                {
                    if let Some(old) = self.order.pop_front() {
                        self.cache.remove(&old);
                    } else {
                        break;
                    }
                }
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                if let Some((key, _)) = self.pending.take() {
                    self.cache.insert(key.clone(), Thumbnail::Failed);
                    self.touch(&key);
                }
            }
            _ => {}
        }
    }
    pub fn clear_stale(&mut self, files: &[FileEntry]) {
        // Remove cached entries no longer queued (duplicates share the image).
        self.cache.retain(|key, _| {
            files
                .iter()
                .any(|f| f.path == key.path && f.bytes == key.bytes)
        });
        self.order.retain(|k| self.cache.contains_key(k));
    }
    fn request(&mut self, key: &Key, ctx: &egui::Context) {
        if self.pending.is_some() || self.cache.contains_key(key) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some((key.clone(), rx));
        let path = key.path.clone();
        let ctx = ctx.clone();
        let edge = ctx.input(|i| i.max_texture_side.min(960).max(64)) as u32;
        thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                paperflow::images::comparison_preview(&path, edge)
            }))
            .unwrap_or_else(|_| Err(anyhow!("Thumbnail decoder stopped")));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    pub fn show(&mut self, ui: &mut Ui, files: &[FileEntry], busy: bool) -> Option<(usize, i32)> {
        self.poll(ui.ctx());
        self.clear_stale(files);
        let mut command = None;
        // A sole image has a larger preview. Multiple pictures use a compact
        // gallery with a virtualized grid rather than a text-only row list.
        let cols = if files.len() == 1 {
            1
        } else {
            (ui.available_width() / 180.).floor().clamp(1., 3.) as usize
        };
        let preview_h = if files.len() == 1 { 194. } else { 132. };
        let row_height = preview_h + 79.;
        let rows = files.len().div_ceil(cols);
        let view_height = (rows as f32 * (row_height + ui.spacing().item_spacing.y)).min(440.);
        // The card is initially allocated with a short available height.
        // Reserve the full gallery viewport so single-image controls never
        // get hidden below an accidental inner scroll boundary.
        paper_scroll_rows(
            ui,
            ScrollArea::vertical()
                .id_salt("compression-image-gallery")
                .max_height(view_height)
                .min_scrolled_height(view_height)
                .auto_shrink([false, false]),
            row_height,
            rows,
            |ui, range| {
                let spacing = 8.;
                let w =
                    ((ui.available_width() - (cols - 1) as f32 * spacing) / cols as f32).max(100.);
                for row in range {
                    ui.horizontal_top(|ui| {
                        ui.set_min_height(row_height);
                        ui.spacing_mut().item_spacing.x = spacing;
                        for index in row * cols..((row + 1) * cols).min(files.len()) {
                            let f = &files[index];
                            let key = Key::from(f);
                            self.request(&key, ui.ctx());
                            if self.cache.contains_key(&key) {
                                self.touch(&key);
                            }
                            // Keep a stable tile width and height; filenames never
                            // expand the gallery or crop the original thumbnail.
                            ui.push_id(index, |ui| {
                                ui.allocate_ui_with_layout(
                                    vec2(w, row_height),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_max_width(w);
                                        SmoothFrame::new()
                                            .fill(stripe())
                                            .stroke(Stroke::new(1_f32, border()))
                                            .corner_radius(R_TILE)
                                            .hover_tint()
                                            .inner_margin(Margin::same(7))
                                            .show(ui, |ui| {
                                                let tw = (w - 16.).max(80.);
                                                ui.set_width(tw);
                                                ui.set_max_width(tw);
                                                ui.spacing_mut().item_spacing.y = 3.;
                                                let (rect, hit) = ui.allocate_exact_size(
                                                    vec2(tw, preview_h),
                                                    Sense::hover(),
                                                );
                                                let a = motion(ui, &hit, true);
                                                let p = ui.painter_at(rect);
                                                smooth_rect(
                                                    &p,
                                                    rect,
                                                    R_CONTROL,
                                                    input_bg(),
                                                    Stroke::new(
                                                        1_f32,
                                                        blend(border(), accent(), a * 0.5),
                                                    ),
                                                    StrokeKind::Inside,
                                                );
                                                match self.cache.get(&key) {
                                                    Some(Thumbnail::Image(tex)) => {
                                                        let area = rect.shrink(5.);
                                                        let size = tex.size_vec2();
                                                        let scale = (area.width() / size.x)
                                                            .min(area.height() / size.y)
                                                            .min(1.);
                                                        let draw = Rect::from_center_size(
                                                            area.center(),
                                                            size * scale,
                                                        );
                                                        p.rect_filled(draw, 0., Color32::WHITE);
                                                        p.image(
                                                            tex.id(),
                                                            draw,
                                                            Rect::from_min_max(
                                                                pos2(0., 0.),
                                                                pos2(1., 1.),
                                                            ),
                                                            Color32::WHITE,
                                                        );
                                                    }
                                                    Some(Thumbnail::Failed) => {
                                                        p.text(
                                                            rect.center(),
                                                            Align2::CENTER_CENTER,
                                                            tr("Preview unavailable"),
                                                            FontId::proportional(12.),
                                                            muted(),
                                                        );
                                                    }
                                                    None => {
                                                        egui::Spinner::new()
                                                            .size(20.)
                                                            .color(accent())
                                                            .paint_at(
                                                                ui,
                                                                Rect::from_center_size(
                                                                    rect.center(),
                                                                    vec2(20., 20.),
                                                                ),
                                                            );
                                                    }
                                                }
                                                hit.on_hover_text(f.path.display().to_string());
                                                label_trunc(ui, f.name(), ink(), 13.);
                                                ui.horizontal(|ui| {
                                                    label_trunc(
                                                        ui,
                                                        format!(
                                                            "#{} · {}",
                                                            index + 1,
                                                            human_size(f.bytes)
                                                        ),
                                                        muted(),
                                                        11.,
                                                    );
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            ui.spacing_mut().item_spacing.x = 2.;
                                                            if small_icon_button(
                                                                ui,
                                                                0,
                                                                !busy,
                                                                tr("Remove document"),
                                                            ) {
                                                                command = Some((index, 0));
                                                            }
                                                            if small_icon_button(
                                                                ui,
                                                                1,
                                                                !busy && index + 1 < files.len(),
                                                                tr("Move down"),
                                                            ) {
                                                                command = Some((index, 1));
                                                            }
                                                            if small_icon_button(
                                                                ui,
                                                                -1,
                                                                !busy && index > 0,
                                                                tr("Move up"),
                                                            ) {
                                                                command = Some((index, -1));
                                                            }
                                                        },
                                                    );
                                                });
                                            });
                                    },
                                );
                            });
                        }
                    });
                }
            },
        );
        if self.pending.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(60));
        }
        command
    }
}
