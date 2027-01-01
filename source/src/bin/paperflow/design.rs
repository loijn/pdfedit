//! Paperflow's design primitives: one geometry system, one control surface,
//! and consistent short motion. Document pixels and native OS dialogs are
//! intentionally outside this design layer.
use super::*;

pub(super) const R_CARD: f32 = 17.;
pub(super) const R_TILE: f32 = 12.;
pub(super) const R_CONTROL: f32 = 10.;
pub(super) const R_CHECK: f32 = 5.;
pub(super) const R_MENU: f32 = 18.;

// A regular rounded rectangle abruptly joins a circle to a straight line.
// This quintic corner starts/ends with collinear derivatives and zero
// curvature; the curvature ramps in and out. Four rotations form a convex
// continuous-style rounded rectangle. Keep a shared radius hierarchy.
fn corner(t: f32) -> Vec2 {
    let u = 1. - t;
    let a = 5. * u.powi(4) * t;
    let b = 10. * u.powi(3) * t.powi(2);
    let c = 10. * u.powi(2) * t.powi(3);
    let d = 5. * u * t.powi(4);
    let e = t.powi(5);
    vec2(0.38 * a + 0.72 * b + c + d + e, 0.28 * c + 0.62 * d + e)
}
pub(super) fn smooth_points(rect: Rect, radius: f32) -> Vec<egui::Pos2> {
    let r = radius.clamp(0., rect.width().min(rect.height()).max(0.) * 0.5);
    if r < 0.5 {
        return vec![
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ];
    }
    let n = if r > 15. { 14 } else { 10 };
    let mut points = Vec::with_capacity(4 * (n + 1));
    for k in 0..4 {
        for i in 0..=n {
            let q = corner(i as f32 / n as f32);
            let p = match k {
                0 => pos2(rect.right() - r + r * q.x, rect.top() + r * q.y),
                1 => pos2(rect.right() - r * q.y, rect.bottom() - r + r * q.x),
                2 => pos2(rect.left() + r - r * q.x, rect.bottom() - r * q.y),
                _ => pos2(rect.left() + r * q.y, rect.top() + r - r * q.x),
            };
            if points
                .last()
                .is_none_or(|prev: &egui::Pos2| prev.distance_sq(p) > 0.00001)
            {
                points.push(p);
            }
        }
    }
    if points.len() > 3 && points[0].distance_sq(*points.last().unwrap()) < 0.00001 {
        points.pop();
    }
    points
}
fn smooth_shape(
    rect: Rect,
    radius: f32,
    fill: Color32,
    stroke: Stroke,
    kind: StrokeKind,
) -> egui::Shape {
    if !rect.is_positive() {
        return egui::Shape::Noop;
    }
    egui::Shape::convex_polygon(
        smooth_points(rect, radius),
        fill,
        egui::epaint::PathStroke::from(stroke).with_kind(kind),
    )
}
pub(super) fn smooth_rect(
    p: &egui::Painter,
    rect: Rect,
    radius: f32,
    fill: Color32,
    stroke: Stroke,
    kind: StrokeKind,
) {
    p.add(smooth_shape(rect, radius, fill, stroke, kind));
}
pub(super) fn smooth_fill(p: &egui::Painter, rect: Rect, radius: f32, color: Color32) {
    smooth_rect(p, rect, radius, color, Stroke::NONE, StrokeKind::Inside);
}
pub(super) fn smooth_stroke(
    p: &egui::Painter,
    rect: Rect,
    radius: f32,
    stroke: Stroke,
    kind: StrokeKind,
) {
    smooth_rect(p, rect, radius, Color32::TRANSPARENT, stroke, kind);
}
pub(super) fn dash_outline(p: &egui::Painter, rect: Rect, radius: f32, stroke: Stroke) {
    let points = smooth_points(rect, radius);
    let mut remaining: f32 = 5.;
    let mut draw = true;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        let len = a.distance(b);
        if len < 0.001 {
            continue;
        }
        let dir = (b - a) / len;
        let mut offset = 0.;
        while offset < len - 0.001 {
            let step = remaining.min(len - offset);
            if draw {
                p.line_segment([a + dir * offset, a + dir * (offset + step)], stroke);
            }
            offset += step;
            remaining -= step;
            if remaining < 0.001 {
                remaining = 5.;
                draw = !draw;
            }
        }
    }
}

// Layout uses egui's Frame margins, but its painted rectangle is replaced by
// our continuous curve. Paint behind children without a nested outline.
#[derive(Clone, Copy)]
pub(super) struct SmoothFrame {
    frame: Frame,
    radius: f32,
    hover_tint: bool,
    elevated: bool,
}
impl SmoothFrame {
    pub(super) fn new() -> Self {
        Self {
            frame: Frame::new(),
            radius: R_TILE,
            hover_tint: false,
            elevated: false,
        }
    }
    pub(super) fn fill(mut self, c: Color32) -> Self {
        self.frame = self.frame.fill(c);
        self
    }
    pub(super) fn stroke(mut self, s: Stroke) -> Self {
        self.frame = self.frame.stroke(s);
        self
    }
    pub(super) fn corner_radius(mut self, r: f32) -> Self {
        self.radius = r;
        self
    }
    pub(super) fn inner_margin(mut self, m: Margin) -> Self {
        self.frame = self.frame.inner_margin(m);
        self
    }
    pub(super) fn hover_tint(mut self) -> Self {
        self.hover_tint = true;
        self
    }
    pub(super) fn elevated(mut self) -> Self {
        self.elevated = true;
        self
    }
    pub(super) fn show<R>(
        self,
        ui: &mut Ui,
        body: impl FnOnce(&mut Ui) -> R,
    ) -> egui::InnerResponse<R> {
        let place = ui.painter().add(egui::Shape::Noop);
        let mut prepared = self.frame.begin(ui);
        let inner = body(&mut prepared.content_ui);
        let rect = self.frame.widget_rect(prepared.content_ui.min_rect());
        let response = prepared.allocate_space(ui);
        if ui.is_rect_visible(rect) {
            let mut fill = self.frame.fill;
            let mut stroke = self.frame.stroke;
            if self.hover_tint {
                let a = animated(
                    ui.ctx(),
                    response.id.with("surface-hover"),
                    ui.rect_contains_pointer(rect),
                    0.15,
                );
                fill = blend(fill, accent_light(), a * 0.25);
                stroke.color = blend(stroke.color, accent(), a * 0.38);
            }
            let shape = smooth_shape(rect, self.radius, fill, stroke, StrokeKind::Inside);
            let shape = if self.elevated {
                let shadow = egui::epaint::Shadow {
                    offset: [0, 5],
                    blur: 18,
                    spread: 1,
                    color: tone(Color32::from_black_alpha(34), Color32::from_black_alpha(90)),
                };
                egui::Shape::Vec(vec![
                    shadow
                        .as_shape(rect, egui::CornerRadius::same(self.radius as u8))
                        .into(),
                    shape,
                ])
            } else {
                shape
            };
            ui.painter().set(place, shape);
        }
        egui::InnerResponse::new(inner, response)
    }
}
pub(super) fn animated(ctx: &egui::Context, id: egui::Id, value: bool, seconds: f32) -> f32 {
    ui_motion::boolean(ctx, id, value, seconds)
}
pub(super) fn bold_family() -> egui::FontFamily {
    egui::FontFamily::Name("Inter Bold".into())
}

// UI text is still native egui text editing, including selection, copy/paste,
// Tab focus, IME, undo and clipboard. Paint exactly one shell around the full
// edit rect (egui reports the INNER response rect after removing margins).
pub(super) fn text_field(
    ui: &mut Ui,
    size: Vec2,
    edit: TextEdit<'_>,
    margin: Margin,
) -> egui::Response {
    let bg_slot = ui.painter().add(egui::Shape::Noop);
    let response = ui.add_sized(
        size,
        edit.frame(false)
            .margin(margin)
            .vertical_align(Align::Center),
    );
    let rect = response.rect + margin;
    paint_field(ui, bg_slot, rect, &response);
    #[cfg(not(windows))]
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            egui::Id::new("last-text-field"),
            (rect, response.rect, response.id),
        )
    });
    response
}
fn paint_field(ui: &Ui, slot: egui::layers::ShapeIdx, rect: Rect, r: &egui::Response) {
    let hover = motion(ui, r, r.enabled());
    let focus = animated(
        ui.ctx(),
        r.id.with("field-focus"),
        r.enabled() && r.has_focus(),
        0.17,
    );
    let fill = blend(input_bg(), card_color(), focus * 0.55);
    let edge = blend(border(), accent(), focus.max(hover * 0.62));
    ui.painter().set(
        slot,
        smooth_shape(
            rect,
            R_CONTROL,
            fill,
            Stroke::new(1. + focus * 0.45, edge),
            StrokeKind::Inside,
        ),
    );
}

// Keep the native editable/drag numeric control and its keyboard behavior;
// make its internal button and TextEdit frameless, then use the same shell.
pub(super) fn numeric_field(
    ui: &mut Ui,
    size: Vec2,
    widget: egui::DragValue<'_>,
) -> egui::Response {
    let slot = ui.painter().add(egui::Shape::Noop);
    let scope = ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.extreme_bg_color = Color32::TRANSPARENT;
        v.selection.stroke = Stroke::NONE;
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.bg_fill = Color32::TRANSPARENT;
            w.weak_bg_fill = Color32::TRANSPARENT;
            w.bg_stroke = Stroke::NONE;
            w.expansion = 0.;
        }
        ui.add_sized(size, widget)
    });
    let r = scope.inner;
    paint_field(ui, slot, scope.response.rect, &r);
    r
}

// Same popup frame, margin, and open animation for every app-owned menu.
// Use egui's own popup state/close logic and layering so Esc and outside click
// remain correct even inside the comparison modal.
pub(super) fn smooth_popup<R>(
    ui: &mut Ui,
    id: egui::Id,
    anchor: &egui::Response,
    side: egui::AboveOrBelow,
    behavior: egui::popup::PopupCloseBehavior,
    body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let open = ui.memory(|m| m.is_popup_open(id));
    let a = animated(ui.ctx(), id.with("popup-motion"), open, 0.20);
    if !open {
        return None;
    }
    let original = ui.style().clone();
    {
        let s = ui.style_mut();
        s.spacing.menu_margin = Margin::ZERO;
        s.visuals.window_fill = Color32::TRANSPARENT;
        s.visuals.window_stroke = Stroke::NONE;
        s.visuals.popup_shadow = egui::epaint::Shadow::NONE;
    }
    let result = egui::popup::popup_above_or_below_widget(ui, id, anchor, side, behavior, |ui| {
        ui.set_style(original.clone());
        ui.multiply_opacity(0.62 + 0.38 * a);
        let inner = card_shell(R_MENU, Margin::same(14))
            .elevated()
            .show(ui, body);
        inner.inner
    });
    ui.set_style(original);
    result
}
pub(super) fn card_shell(radius: f32, margin: Margin) -> SmoothFrame {
    SmoothFrame::new()
        .fill(card_color())
        .stroke(Stroke::new(1_f32, border()))
        .corner_radius(radius)
        .inner_margin(margin)
}
// Natural, readable labels; exceptionally long filenames are elided instead
// of shrinking the font or expanding a virtualized list row.
fn one_line(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, width.max(1.));
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    ui.painter().layout_job(job)
}
pub(super) fn menu_row(ui: &mut Ui, text: &str, selected: bool) -> egui::Response {
    let width = ui.available_width().max(1.);
    let response = animated_button(ui, "", vec2(width, 32.), true, false, selected);
    let g = one_line(
        ui,
        text,
        egui::TextStyle::Button.resolve(ui.style()),
        ink(),
        width - 22.,
    );
    ui.painter()
        .with_clip_rect(response.rect.shrink(3.))
        .galley(
            pos2(
                response.rect.left() + 11.,
                response.rect.center().y - g.size().y / 2.,
            ),
            g,
            ink(),
        );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text));
    response.on_hover_text(text)
}
pub(super) fn smooth_combo<R>(
    ui: &mut Ui,
    id: &str,
    label: impl AsRef<str>,
    width: f32,
    body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let popup = ui.make_persistent_id(("smooth-combo", id));
    let open = ui.memory(|m| m.is_popup_open(popup));
    let text = label.as_ref();
    let h = ui.spacing().interact_size.y.max(28.);
    let response = ui
        .push_id(id, |ui| {
            animated_button(ui, "", vec2(width, h), true, false, open)
        })
        .inner
        .on_hover_text(text);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), text)
    });
    let a = animated(ui.ctx(), popup.with("chevron"), open, 0.17);
    let rect = response.rect;
    let painter = ui.painter().with_clip_rect(Rect::from_min_max(
        rect.min + vec2(6., 0.),
        rect.max - vec2(22., 0.),
    ));
    let color = if response.enabled() {
        ink()
    } else {
        disabled_ink()
    };
    let g = one_line(
        ui,
        text,
        FontId::proportional(13.),
        color,
        rect.width() - 32.,
    );
    painter.galley(
        pos2(rect.left() + 9., rect.center().y - g.size().y / 2.),
        g,
        color,
    );
    let c = rect.right_center() - vec2(11., 0.);
    let y = 2. - 4. * a;
    ui.painter().line_segment(
        [c + vec2(-4., -y), c + vec2(0., y)],
        Stroke::new(1.5_f32, muted()),
    );
    ui.painter().line_segment(
        [c + vec2(0., y), c + vec2(4., -y)],
        Stroke::new(1.5_f32, muted()),
    );
    if response.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup));
    }
    // Compact menu below by default; flip when near the bottom.
    let side = if ui.ctx().screen_rect().bottom() - rect.bottom() < 240. {
        egui::AboveOrBelow::Above
    } else {
        egui::AboveOrBelow::Below
    };
    smooth_popup(
        ui,
        popup,
        &response,
        side,
        egui::popup::PopupCloseBehavior::CloseOnClick,
        |ui| {
            let menu_width = (width - 30.).max(if id == "compare-file" { 170. } else { 160. });
            ui.set_width(menu_width);
            ui.set_max_width(menu_width);
            body(ui)
        },
    )
}

// Native slider still owns pointer, arrow keys and accessibility. Only its
// visuals are hidden; the painted rail/thumb follow the actual value instantly,
// with an eased hover/press thumb size and one editable percentage field.
pub(super) fn quality_slider(ui: &mut Ui, value: &mut u8) {
    ui.horizontal(|ui| {
        let scope = ui.scope(|ui| {
            let s = ui.style_mut();
            s.spacing.slider_width = (s.spacing.slider_width).clamp(65., 104.);
            s.visuals.slider_trailing_fill = false;
            for w in [
                &mut s.visuals.widgets.inactive,
                &mut s.visuals.widgets.hovered,
                &mut s.visuals.widgets.active,
                &mut s.visuals.widgets.open,
            ] {
                w.bg_fill = Color32::TRANSPARENT;
                w.weak_bg_fill = Color32::TRANSPARENT;
                w.bg_stroke = Stroke::NONE;
                w.fg_stroke = Stroke::NONE;
                w.expansion = 0.;
            }
            ui.add(
                egui::Slider::new(value, 10..=95)
                    .show_value(false)
                    .trailing_fill(false)
                    .handle_shape(egui::style::HandleShape::Circle),
            )
        });
        let r = scope.inner;
        let rect = r.rect;
        let rail = Rect::from_center_size(rect.center(), vec2(rect.width(), 5.));
        let handle = rect.height() / 2.5;
        let fraction = (*value as f32 - 10.) / 85.;
        let center = pos2(
            rect.left() + handle + (rect.width() - 2. * handle).max(0.) * fraction,
            rect.center().y,
        );
        let hover = motion(ui, &r, r.enabled());
        let press = press_motion(ui, &r, r.enabled());
        smooth_fill(
            ui.painter(),
            rail,
            2.5,
            blend(border(), scroll_track(), hover * 0.4),
        );
        let filled = Rect::from_min_max(rail.min, pos2(center.x, rail.max.y));
        smooth_fill(ui.painter(), filled, 2.5, accent());
        let radius = 8.;
        ui.painter().circle_filled(
            center,
            11.,
            accent().gamma_multiply(0.12 * hover + 0.08 * press),
        );
        ui.painter().circle_filled(
            center + vec2(0., 1.5),
            radius + 0.5,
            Color32::from_black_alpha(25),
        );
        ui.painter().circle(
            center,
            radius,
            card_color(),
            Stroke::new(1.2_f32 + press * 0.4, accent()),
        );
        numeric_field(
            ui,
            vec2(48., 28.),
            egui::DragValue::new(value)
                .range(10..=95)
                .speed(1.)
                .suffix("%"),
        );
    });
}
pub(super) fn brand_icon(ui: &Ui, rect: Rect) {
    let dpi = ui.ctx().pixels_per_point();
    let pixels = (rect.width().min(rect.height()) * dpi)
        .round()
        .clamp(16., 256.) as u32;
    let key = egui::Id::new("paperflow-brand-texture");
    // The unboxed sidebar mark uses a neutral alpha mask, averaged
    // directly down to the physical display size. No gradient, frame, or
    // Lanczos ringing around transparent edges.
    let tex = ui
        .ctx()
        .data(|d| d.get_temp::<(u32, egui::TextureHandle)>(key))
        .filter(|(size, _)| *size == pixels)
        .map(|(_, tex)| tex)
        .unwrap_or_else(|| {
            let master =
                image::load_from_memory(include_bytes!("../../../assets/paperflow-brand.png"))
                    .expect("embedded flat vector mark")
                    .to_rgba8();
            // Average alpha coverage (a single solid colour, not a shaded
            // bitmap); use the same RGB for each edge pixel.
            let alpha = image::GrayImage::from_fn(master.width(), master.height(), |x, y| {
                image::Luma([master.get_pixel(x, y)[3]])
            });
            let mask = image::imageops::thumbnail(&alpha, pixels, pixels);
            let im = egui::ColorImage {
                size: [pixels as usize; 2],
                pixels: mask
                    .as_raw()
                    .iter()
                    .map(|&a| {
                        // White premultiplied coverage; the mesh tint supplies
                        // the current accent without rebuilding the texture.
                        Color32::from_rgba_premultiplied(a, a, a, a)
                    })
                    .collect(),
            };
            let tex = ui
                .ctx()
                .load_texture("Paperflow brand", im, egui::TextureOptions::LINEAR);
            ui.ctx()
                .data_mut(|d| d.insert_temp(key, (pixels, tex.clone())));
            tex
        });
    let min = rect.center() - vec2(pixels as f32, pixels as f32) / (2. * dpi);
    let min = pos2((min.x * dpi).round() / dpi, (min.y * dpi).round() / dpi);
    let draw = Rect::from_min_size(min, vec2(pixels as f32, pixels as f32) / dpi);
    ui.painter().image(
        tex.id(),
        draw,
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        mint(),
    );
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sidebar_brand_matches_all_accents_without_rebuilding_texture() {
        let ctx = egui::Context::default();
        let key = egui::Id::new("paperflow-brand-texture");
        let mut first = None;
        for chosen in Accent::ALL {
            set_accent(chosen);
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(200., 120.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(36., 36.), Sense::hover());
                        brand_icon(ui, r);
                    });
                },
            );
            let id = ctx
                .data(|d| d.get_temp::<(u32, egui::TextureHandle)>(key))
                .unwrap()
                .1
                .id();
            assert_eq!(*first.get_or_insert(id), id);
            let mut found = false;
            for clip in ctx.tessellate(output.shapes, output.pixels_per_point) {
                if let egui::epaint::Primitive::Mesh(mesh) = clip.primitive {
                    if mesh.texture_id == id {
                        assert!(mesh.vertices.iter().all(|v| v.color == mint()));
                        found = true;
                    }
                }
            }
            assert!(found, "no brand mesh for {:?}", chosen);
        }
        set_accent(Accent::default());
    }
    #[test]
    fn text_field_uses_one_outer_focus_shell_and_accepts_input() {
        let ctx = egui::Context::default();
        style(&ctx);
        let mut value = String::new();
        let raw = |time, events| egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(400., 200.))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut render = |ctx: &egui::Context| {
            egui::CentralPanel::default().show(ctx, |ui| {
                text_field(
                    ui,
                    vec2(280., 36.),
                    TextEdit::singleline(&mut value).hint_text("Output"),
                    Margin::symmetric(8, 6),
                );
            });
        };
        let _ = ctx.run(raw(0., vec![]), &mut render);
        let (outer, inner, id) = ctx
            .data(|d| d.get_temp::<(Rect, Rect, egui::Id)>(egui::Id::new("last-text-field")))
            .unwrap();
        assert!(outer.contains_rect(inner) && outer.width() > inner.width());
        ctx.memory_mut(|m| m.request_focus(id));
        let _ = ctx.run(raw(0.2, vec![egui::Event::Text("abc".into())]), &mut render);
        let out = ctx.run(raw(0.5, vec![]), &mut render);
        drop(render);
        assert_eq!(value, "abc");
        assert!(ctx.memory(|m| m.has_focus(id)));
        let mut outer_paths = 0;
        let mut inner_frames = 0;
        for shape in out.shapes {
            match shape.shape {
                egui::Shape::Path(p) if p.stroke.width > 0. => {
                    let bounds = Rect::from_points(&p.points);
                    if (bounds.min - outer.min).length() < 0.2
                        && (bounds.max - outer.max).length() < 0.2
                    {
                        outer_paths += 1;
                    }
                }
                egui::Shape::Rect(r) if r.stroke.width > 0. => {
                    if ((r.rect.min - outer.min).length() < 1.
                        && (r.rect.max - outer.max).length() < 1.)
                        || ((r.rect.min - inner.min).length() < 1.
                            && (r.rect.max - inner.max).length() < 1.)
                    {
                        inner_frames += 1;
                    }
                }
                _ => {}
            }
        }
        assert_eq!(outer_paths, 1);
        assert_eq!(inner_frames, 0, "no native field frame can remain");
    }
    #[test]
    fn continuous_corners_are_convex_inside_and_symmetric() {
        for (w, h, r) in [(100., 40., 10.), (20., 20., 18.), (300., 200., 17.)] {
            let rect = Rect::from_min_size(pos2(2., 3.), vec2(w, h));
            let points = smooth_points(rect, r);
            assert!(points.iter().all(|p| rect.expand(0.001).contains(*p)));
            for i in 0..points.len() {
                let a = points[i];
                let b = points[(i + 1) % points.len()];
                let c = points[(i + 2) % points.len()];
                let u = b - a;
                let v = c - b;
                assert!(u.x * v.y - u.y * v.x >= -0.001, "convex curve");
            }
        }
        // The second derivative in the normal axis vanishes at each endpoint.
        assert!(corner(0.01).y < 0.00001 && 1. - corner(0.99).x < 0.00001);
    }
}

// Solid, separately allocated gutters, rather than floating over document cards.
pub(super) fn paper_scroll_style() -> egui::style::ScrollStyle {
    let mut s = egui::style::ScrollStyle::solid();
    s.bar_width = 7.;
    s.bar_inner_margin = 8.;
    s.bar_outer_margin = 2.;
    s.handle_min_length = 20.;
    s.foreground_color = true;
    s
}
#[derive(Clone, Copy)]
struct ScrollFade {
    rect: Rect,
    offset: f32,
    until: f64,
}
const SCROLL_HOLD: f64 = 0.85;
// The track and thumb remain in a dedicated gutter even when transparent.
// Mouse/wheel movement, scrolling and hovering the gutter reveal the thumb.
pub(super) fn scrollbar_visibility(
    ui: &Ui,
    id: egui::Id,
    region: Rect,
    gutter: Rect,
    moving: bool,
) -> f32 {
    let (now, pointer, motion, wheel, down) = ui.input(|i| {
        (
            i.time,
            i.pointer.hover_pos(),
            i.pointer.delta(),
            i.raw_scroll_delta,
            i.pointer.primary_down(),
        )
    });
    let hit = pointer.is_some_and(|p| gutter.contains(p));
    let interacted = moving
        || hit
        || pointer.is_some_and(|p| {
            region.contains(p) && (motion.length_sq() > 0.01 || wheel != Vec2::ZERO || down)
        });
    let until = ui.ctx().data_mut(|d| {
        let key = id.with("scrollbar-expiry");
        let mut expiry = d.get_temp::<f64>(key).unwrap_or(now + SCROLL_HOLD);
        if interacted {
            expiry = now + SCROLL_HOLD;
        }
        d.insert_temp(key, expiry);
        expiry
    });
    if now < until {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64((until - now).max(0.001)));
    }
    let opacity = animated(
        ui.ctx(),
        id.with("scrollbar-opacity"),
        hit || now < until,
        0.24,
    );
    #[cfg(test)]
    ui.ctx()
        .data_mut(|d| d.insert_temp(id.with("scrollbar-test-opacity"), opacity));
    opacity
}
fn scroll_skin(ui: &mut Ui, id: egui::Id) {
    let state = ui.ctx().data(|d| d.get_temp::<ScrollFade>(id));
    let region = state
        .map(|s| s.rect)
        .unwrap_or(ui.available_rect_before_wrap());
    let gutter = Rect::from_min_max(
        pos2(region.right() - 17., region.top()),
        region.right_bottom(),
    );
    let opacity = scrollbar_visibility(
        ui,
        id,
        region,
        gutter,
        state.is_some_and(|s| ui.input(|i| i.time < s.until)),
    );
    ui.spacing_mut().scroll = paper_scroll_style();
    let v = ui.visuals_mut();
    v.extreme_bg_color = scroll_track().gamma_multiply(opacity * 0.65);
    v.widgets.inactive.fg_stroke.color = scroll_thumb().gamma_multiply(opacity);
    v.widgets.hovered.fg_stroke.color =
        blend(scroll_thumb(), accent(), 0.5).gamma_multiply(opacity);
    v.widgets.active.fg_stroke.color = accent().gamma_multiply(opacity);
    v.clip_rect_margin = 0.;
}
fn remember_scroll<R>(ui: &Ui, id: egui::Id, out: &egui::scroll_area::ScrollAreaOutput<R>) {
    let now = ui.input(|i| i.time);
    let previous = ui.ctx().data(|d| d.get_temp::<ScrollFade>(id));
    let offset = out.state.offset.y;
    let moved = previous.is_some_and(|s| (s.offset - offset).abs() > 0.1);
    let width = if out.content_size.y > out.inner_rect.height() {
        17.
    } else {
        0.
    };
    let mut rect = out.inner_rect;
    rect.max.x += width;
    let until = if moved {
        now + 0.05
    } else {
        previous.map(|s| s.until).unwrap_or(0.)
    };
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            id,
            ScrollFade {
                rect,
                offset,
                until,
            },
        )
    });
    if moved {
        ui.ctx().request_repaint();
    }
}
pub(super) fn paper_scroll<R>(
    ui: &mut Ui,
    area: ScrollArea,
    body: impl FnOnce(&mut Ui) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    let original = ui.style().clone();
    let id = ui.next_auto_id().with("paper-scroll-fade");
    scroll_skin(ui, id);
    let out = area.show(ui, |content| {
        let clip = content.clip_rect();
        // Constrain the non-scrolling axis too; wide cards must not paint into the gutter.
        let clip = clip.intersect(Rect::from_min_max(
            pos2(content.max_rect().left(), clip.top()),
            pos2(content.max_rect().right(), clip.bottom()),
        ));
        content.set_clip_rect(clip);
        content.set_style(original.clone());
        body(content)
    });
    ui.set_style(original);
    remember_scroll(ui, id, &out);
    out
}
pub(super) fn paper_scroll_rows<R>(
    ui: &mut Ui,
    area: ScrollArea,
    height: f32,
    count: usize,
    body: impl FnOnce(&mut Ui, std::ops::Range<usize>) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    let original = ui.style().clone();
    let id = ui.next_auto_id().with("paper-scroll-fade");
    scroll_skin(ui, id);
    let out = area.show_rows(ui, height, count, |content, rows| {
        let clip = content.clip_rect();
        // Constrain the non-scrolling axis too; wide cards must not paint into the gutter.
        let clip = clip.intersect(Rect::from_min_max(
            pos2(content.max_rect().left(), clip.top()),
            pos2(content.max_rect().right(), clip.bottom()),
        ));
        content.set_clip_rect(clip);
        content.set_style(original.clone());
        body(content, rows)
    });
    ui.set_style(original);
    remember_scroll(ui, id, &out);
    out
}

#[cfg(test)]
mod layout_v16_tests {
    use super::*;
    #[test]
    fn scrollbar_fades_then_reveals_without_changing_gutter() {
        let ctx = egui::Context::default();
        style(&ctx);
        let id = egui::Id::new("visibility-test");
        let region = Rect::from_min_size(pos2(10., 10.), vec2(220., 180.));
        let gutter = Rect::from_min_max(pos2(213., 10.), region.right_bottom());
        let mut opacity = 0.;
        let mut render = |time: f64, events: Vec<egui::Event>| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(400., 300.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        opacity = scrollbar_visibility(ui, id, region, gutter, false);
                        assert_eq!(paper_scroll_style().allocated_width(), 17.);
                    });
                },
            );
            opacity
        };
        assert!(render(0., vec![]) > 0.99);
        let mut last = 1.;
        for i in 1..100 {
            last = render(i as f64 / 60., vec![]);
        }
        assert_eq!(last, 0.);
        last = render(1.7, vec![egui::Event::PointerMoved(gutter.center())]);
        for i in 1..24 {
            last = render(1.7 + i as f64 / 60., vec![]);
        }
        assert!(last > 0.99);
        render(2.2, vec![egui::Event::PointerMoved(pos2(300., 250.))]);
        for i in 1..100 {
            last = render(2.2 + i as f64 / 60., vec![]);
        }
        assert_eq!(last, 0.);
    }
    #[test]
    fn settings_option_groups_use_equal_width_and_stack_if_necessary() {
        for (w, stacked) in [(340., false), (175., true)] {
            let ctx = egui::Context::default();
            style(&ctx);
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(w + 30., 340.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(w);
                        option_group(ui, &["A4", "Theo kích thước ảnh"], 0);
                    });
                },
            );
            let rect = |s: &str| {
                ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(("test-control", s))))
                    .unwrap()
            };
            let a = rect("A4");
            let b = rect("Theo kích thước ảnh");
            assert!((a.width() - b.width()).abs() < 1.0);
            assert!(a.height() >= 36. && b.height() >= 36.);
            if stacked {
                assert!(b.top() >= a.bottom());
            } else {
                assert!((a.top() - b.top()).abs() < 1.);
            }
        }
    }
}
