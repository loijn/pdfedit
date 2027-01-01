// Comparison uses an actual temporary result from the same compression engine
// used for export. Two synchronized views show the selected page or image.
use super::*;
use paperflow::compress::Mode;
use std::sync::{Arc, Mutex};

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
    before: image::RgbaImage,
    after: image::RgbaImage,
}
fn render_pair(prepared: Arc<Prepared>, page: usize, max: u32) -> Result<Rendered> {
    let (before, after) = if prepared.settings.pdf {
        let a = paperflow::preview_pdf::Renderer::open(&prepared.source)?;
        let b = paperflow::preview_pdf::Renderer::open(&prepared.output)?;
        anyhow::ensure!(
            page < a.count()? && page < b.count()?,
            "Preview page is not available"
        );
        let target = max.min(3072);
        (a.render(page, target)?, b.render(page, target)?)
    } else {
        (
            paperflow::images::comparison_preview(&prepared.source, max)?,
            paperflow::images::comparison_preview(&prepared.output, max)?,
        )
    };
    Ok(Rendered {
        prepared,
        page,
        before,
        after,
    })
}
fn prepare(path: PathBuf, settings: Options, max: u32) -> Result<Rendered> {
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
    render_pair(p, 0, max)
}

pub(super) struct Comparison {
    pub open: bool,
    selected: usize,
    pending: Option<Receiver<Result<Rendered>>>,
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
        task: impl FnOnce(u32) -> Result<Rendered> + Send + 'static,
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
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| task(max)))
                .unwrap_or_else(|_| Err(anyhow!("Preview renderer stopped unexpectedly")));
            let _ = tx.send(result);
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
        self.page = 0;
        self.zoom = 1.;
        self.focus = vec2(0.5, 0.5);
        self.launch(ctx, move |max| prepare(path, settings, max));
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
        self.launch(ctx, move |max| render_pair(ready, page, max));
    }
    fn install(&mut self, ctx: &egui::Context, r: Rendered) {
        self.page = r.page;
        self.ready = Some(r.prepared);
        let upload = |label: &str, im: image::RgbaImage| {
            let size = [im.width() as usize, im.height() as usize];
            ctx.load_texture(
                label,
                egui::ColorImage::from_rgba_unmultiplied(size, im.as_raw()),
                egui::TextureOptions::LINEAR,
            )
        };
        self.tex = Some([
            upload("compare-original", r.before),
            upload("compare-compressed", r.after),
        ]);
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        let event = self.pending.as_ref().map(|rx| rx.try_recv());
        match event {
            Some(Ok(r)) => {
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
                    self.error = Some("Preview worker disconnected".into())
                }
            }
            _ => {}
        }
        if self.pending.is_some() && self.open {
            ctx.request_repaint_after(Duration::from_millis(70));
        }
    }
    fn set_zoom(&mut self, z: f32) {
        self.zoom = z.clamp(1., 16.);
        if self.zoom == 1. {
            self.focus = vec2(0.5, 0.5);
        }
    }
    fn pixel_zoom(&self, dpi: f32) -> f32 {
        if let Some(tex) = &self.tex {
            let size = tex[0].size_vec2();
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
    fn paint_view(&self, ui: &Ui, rect: Rect, tex: Option<&egui::TextureHandle>, hover: f32) {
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
        if let Some(tex) = tex {
            let area = (rect.size() - vec2(14., 14.)).max(vec2(1., 1.));
            let draw = Self::fit_image(tex.size_vec2(), area, self.zoom);
            let focus = Self::constrain_focus(self.focus, draw, area);
            let image = Rect::from_min_size(
                rect.center() - vec2(focus.x * draw.x, focus.y * draw.y),
                draw,
            );
            let clip = rect.shrink(4.);
            let p = ui.painter().with_clip_rect(clip);
            p.rect_filled(image, 0., Color32::WHITE);
            p.image(
                tex.id(),
                image,
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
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
                                if let Some(tex) = &self.tex {
                                    let size = tex[0].size_vec2();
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
                                if let Some(tex) = &self.tex {
                                    let size = tex[1].size_vec2();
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
                    self.paint_view(ui, left, self.tex.as_ref().map(|t| &t[0]), lhot);
                    self.paint_view(ui, right, self.tex.as_ref().map(|t| &t[1]), rhot);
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
        let tex = self.tex.as_ref().unwrap();
        let drawings = std::array::from_fn(|i| {
            let rect = self.test_views[i];
            let area = (rect.size() - vec2(14., 14.)).max(vec2(1., 1.));
            let draw = Self::fit_image(tex[i].size_vec2(), area, self.zoom);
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
    pub fn mock_prepare(
        &mut self,
        path: PathBuf,
        opts: Options,
        ctx: &egui::Context,
    ) -> Result<()> {
        self.open = true;
        let r = prepare(path, opts, 2048)?;
        self.install(ctx, r);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
