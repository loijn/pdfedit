//! Shared accent palettes. Neutral surfaces and semantic warning/error colors
//! remain stable; every interactive accent follows the selected palette.
use super::*;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Accent {
    #[default]
    Teal,
    Blue,
    Indigo,
    Violet,
    Rose,
    Red,
    Orange,
    Amber,
    Green,
    Lime,
    Cyan,
    Slate,
}
impl Accent {
    pub(super) const ALL: [Self; 12] = [
        Self::Teal,
        Self::Blue,
        Self::Indigo,
        Self::Violet,
        Self::Rose,
        Self::Red,
        Self::Orange,
        Self::Amber,
        Self::Green,
        Self::Lime,
        Self::Cyan,
        Self::Slate,
    ];
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Teal => "Teal",
            Self::Blue => "Blue",
            Self::Indigo => "Indigo",
            Self::Violet => "Violet",
            Self::Rose => "Rose",
            Self::Red => "Red",
            Self::Orange => "Orange",
            Self::Amber => "Amber",
            Self::Green => "Green",
            Self::Lime => "Lime",
            Self::Cyan => "Cyan",
            Self::Slate => "Slate",
        }
    }
    pub(super) fn parse(s: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|c| c.name().eq_ignore_ascii_case(s.trim()))
            .unwrap_or_default()
    }
    pub(super) fn colors(self) -> (Color32, Color32) {
        // Dark enough for white button text, bright enough for dark surfaces.
        let (base, bright) = match self {
            Self::Teal => ([8, 119, 108], [108, 221, 190]),
            Self::Blue => ([32, 94, 181], [131, 188, 255]),
            Self::Indigo => ([74, 75, 180], [163, 169, 255]),
            Self::Violet => ([120, 61, 176], [204, 164, 255]),
            Self::Rose => ([169, 47, 100], [252, 153, 196]),
            Self::Red => ([177, 48, 53], [255, 155, 159]),
            Self::Orange => ([161, 78, 24], [255, 179, 121]),
            Self::Amber => ([139, 96, 16], [248, 207, 114]),
            Self::Green => ([37, 114, 66], [133, 225, 159]),
            Self::Lime => ([90, 111, 22], [199, 226, 126]),
            Self::Cyan => ([15, 111, 143], [107, 216, 244]),
            Self::Slate => ([81, 99, 122], [180, 201, 226]),
        };
        (
            Color32::from_rgb(base[0], base[1], base[2]),
            Color32::from_rgb(bright[0], bright[1], bright[2]),
        )
    }
}
thread_local! { static CURRENT: std::cell::Cell<Accent> = const {std::cell::Cell::new(Accent::Teal)}; }
pub(super) fn set_accent(value: Accent) {
    CURRENT.with(|c| c.set(value));
}
pub(super) fn current_accent() -> Accent {
    CURRENT.with(|c| c.get())
}

pub(super) const MENU_ID: &str = "appearance-submenu";

#[cfg(test)]
pub(super) fn remember(ui: &Ui, key: &'static str, rect: Rect) {
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::new(key), rect));
}

// Compact flyout above the one sidebar entry. Use the same animated controls
// as the rest of the workbench; updates don't disturb the active tool or queue.
pub(super) fn menu(app: &mut Paperflow, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let id = egui::Id::new(MENU_ID);
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("Appearance"))
    });
    #[cfg(test)]
    remember(ui, "appearance-button", r);
    if response.clicked() {
        ctx.memory_mut(|m| m.toggle_popup(id));
    }
    let open = ctx.memory(|m| m.is_popup_open(id));
    let hover = animated(
        &ctx,
        response.id.with("appearance-hover"),
        response.hovered(),
        0.13,
    );
    let press = press_motion(ui, &response, true);
    let active = animated(&ctx, response.id.with("appearance-active"), open, 0.18);
    let highlight = active.max(hover * 0.85).max(press);
    let p = ui.painter();
    smooth_fill(
        p,
        r.shrink(press * 0.5),
        R_CONTROL,
        blend(nav(), nav_active(), highlight),
    );
    let c = r.left_center() + vec2(15., 0.);
    let glyph_color = blend(nav_muted(), mint(), highlight);
    let stroke = Stroke::new(1.4_f32, glyph_color);
    // Palette icon, then a small upward chevron.
    p.circle_stroke(c, 7.2, stroke);
    for d in [vec2(-3., -2.), vec2(2., -3.), vec2(3., 2.)] {
        p.circle_filled(c + d, 1.3, glyph_color);
    }
    p.text(
        r.left_center() + vec2(31., 0.),
        Align2::LEFT_CENTER,
        tr("Appearance"),
        FontId::proportional(13.),
        blend(nav_muted(), Color32::WHITE, highlight),
    );
    let chevron = r.right_center() - vec2(13., 0.);
    let lift = 2. - 4. * active;
    p.line_segment(
        [chevron + vec2(-4., lift), chevron + vec2(0., -lift)],
        stroke,
    );
    p.line_segment(
        [chevron + vec2(0., -lift), chevron + vec2(4., lift)],
        stroke,
    );
    // Keep the closing flyout alive until its exit animation finishes.
    // The closing surface is non-interactive, so underlying controls work.
    #[cfg(test)]
    ctx.data_mut(|d| {
        d.insert_temp(id.with("animation"), active);
        d.insert_temp(id.with("highlight"), highlight);
    });
    if !open && active <= 0.001 {
        return;
    }
    let area = egui::Area::new(id.with("flyout"))
        .order(egui::Order::Foreground)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(r.left_top() + vec2(0., -5. + (1. - active) * 8.))
        .default_width(346.)
        .interactable(open)
        .enabled(open)
        .fade_in(false)
        .show(&ctx, |ui| {
            ui.multiply_opacity(active.max(if open { 0.03 } else { 0. }));
            card_shell(R_MENU, Margin::same(14))
                .elevated()
                .show(ui, |ui| {
                    ui.set_min_width(318.);
                    ui.set_max_width(318.);
                    ui.spacing_mut().item_spacing = vec2(6., 8.);
                    heading(ui, tr("Appearance"));
                    ui.separator();
                    caption(ui, tr("Theme"));
                    ui.horizontal(|ui| {
                        for (dark, label) in [(false, "Light mode"), (true, "Dark mode")] {
                            let hit = animated_button(
                                ui,
                                tr(label),
                                vec2(156., 36.),
                                true,
                                false,
                                app.dark == dark,
                            );
                            #[cfg(test)]
                            remember(ui, label, hit.rect);
                            if hit.clicked() && app.dark != dark {
                                app.dark = dark;
                                #[cfg(windows)]
                                save_theme(dark);
                                ctx.request_repaint();
                            }
                        }
                    });
                    caption(ui, tr("Switch language"));
                    ui.horizontal(|ui| {
                        for (vi, label) in [(false, "English"), (true, "Tiếng Việt")] {
                            let hit = animated_button(
                                ui,
                                label,
                                vec2(156., 36.),
                                true,
                                false,
                                app.vietnamese == vi,
                            );
                            #[cfg(test)]
                            remember(ui, label, hit.rect);
                            if hit.clicked() && app.vietnamese != vi {
                                app.vietnamese = vi;
                                #[cfg(windows)]
                                save_language(vi);
                                ctx.request_repaint();
                            }
                        }
                    });
                    ui.separator();
                    caption(ui, tr("Accent color"));
                    for row in Accent::ALL.chunks(4) {
                        ui.horizontal(|ui| {
                            for &choice in row {
                                ui.push_id(choice.name(), |ui| {
                                    let (rect, hit) =
                                        ui.allocate_exact_size(vec2(75., 50.), Sense::click());
                                    #[cfg(test)]
                                    remember(ui, choice.name(), rect);
                                    hit.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::WidgetType::Button,
                                            true,
                                            tr(choice.name()),
                                        )
                                    });
                                    let hover = motion(ui, &hit, true);
                                    let press = press_motion(ui, &hit, true);
                                    let selected = app.accent == choice;
                                    let active = animated(
                                        &ctx,
                                        hit.id.with("swatch-selection"),
                                        selected,
                                        0.14,
                                    );
                                    let (base, bright) = choice.colors();
                                    let color = if app.dark { bright } else { base };
                                    let p = ui.painter();
                                    smooth_rect(
                                        p,
                                        rect.shrink(press * 0.5),
                                        R_TILE,
                                        blend(
                                            card_color(),
                                            accent_light(),
                                            hover.max(active) * 0.8,
                                        ),
                                        Stroke::new(
                                            1. + active,
                                            blend(border(), color, hover.max(active)),
                                        ),
                                        StrokeKind::Inside,
                                    );
                                    let center = rect.center_top() + vec2(0., 16.);
                                    p.circle_filled(center, 9. + hover * 1.2 - press * 0.7, color);
                                    if active > 0.01 {
                                        let stroke = Stroke::new(
                                            1.6_f32,
                                            (if app.dark { nav() } else { Color32::WHITE })
                                                .gamma_multiply(active),
                                        );
                                        p.line_segment(
                                            [center + vec2(-4., 0.), center + vec2(-1., 3.)],
                                            stroke,
                                        );
                                        p.line_segment(
                                            [center + vec2(-1., 3.), center + vec2(4., -3.)],
                                            stroke,
                                        );
                                    }
                                    p.text(
                                        rect.center_bottom() - vec2(0., 10.),
                                        Align2::CENTER_CENTER,
                                        tr(choice.name()),
                                        FontId::proportional(11.5),
                                        ink(),
                                    );
                                    if hit.clicked() && app.accent != choice {
                                        app.accent = choice;
                                        #[cfg(windows)]
                                        save_accent(choice);
                                        ctx.request_repaint();
                                    }
                                });
                            }
                        });
                    }
                });
        });
    if open
        && (ctx.input(|i| i.key_pressed(egui::Key::Escape))
            || (!response.clicked()
                && response.clicked_elsewhere()
                && area.response.clicked_elsewhere()))
    {
        ctx.memory_mut(|m| m.close_popup());
        ctx.request_repaint();
    }
}
