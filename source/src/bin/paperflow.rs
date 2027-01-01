#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use anyhow::{anyhow, Context, Result};
use egui::{
    pos2, vec2, Align, Align2, Color32, FontId, Frame, Layout, Margin, Rect, RichText, ScrollArea,
    Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2,
};
use paperflow::engine::{self, Job, Operation, Report};
macro_rules! lf {
    ($en:literal,$vi:literal $(,$arg:expr)* $(,)?) => {
        if vietnamese() {format!($vi $(,$arg)*)} else {format!($en $(,$arg)*)}
    }
}

#[path = "paperflow/page_editor.rs"]
mod page_editor;
#[path = "paperflow/preview_tiles.rs"]
mod preview_tiles;
use page_editor::PageEditor;
#[path = "paperflow/compression_preview.rs"]
mod compression_preview;
use compression_preview::{Comparison, Options as ComparisonOptions};
#[path = "paperflow/image_gallery.rs"]
mod image_gallery;
use image_gallery::Gallery;
#[path = "paperflow/appearance.rs"]
mod appearance;
use appearance::{current_accent, set_accent, Accent};
#[path = "paperflow/design.rs"]
mod design;
#[path = "paperflow/motion.rs"]
mod ui_motion;
use design::*;
#[path = "paperflow/i18n.rs"]
mod i18n;
use i18n::{localize_message, set_vietnamese, tr, vietnamese};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

// A restrained, high-contrast document workspace with an independent design.
// Theme is scoped to the UI thread. PDF textures remain unmodified (white paper).
thread_local! { static NIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
fn tone(light: Color32, dark: Color32) -> Color32 {
    NIGHT.with(|v| if v.get() { dark } else { light })
}
fn set_night(v: bool) {
    NIGHT.with(|c| c.set(v));
}
fn bg() -> Color32 {
    tone(
        Color32::from_rgb(242, 246, 247),
        Color32::from_rgb(19, 28, 34),
    )
}
fn card_color() -> Color32 {
    tone(Color32::WHITE, Color32::from_rgb(29, 40, 48))
}
fn ink() -> Color32 {
    tone(
        Color32::from_rgb(24, 44, 53),
        Color32::from_rgb(233, 241, 244),
    )
}
fn muted() -> Color32 {
    tone(
        Color32::from_rgb(93, 113, 123),
        Color32::from_rgb(164, 184, 194),
    )
}
fn border() -> Color32 {
    tone(
        Color32::from_rgb(219, 229, 232),
        Color32::from_rgb(54, 72, 81),
    )
}
fn nav() -> Color32 {
    tone(Color32::from_rgb(22, 43, 53), Color32::from_rgb(13, 23, 29))
}
fn nav_muted() -> Color32 {
    tone(
        Color32::from_rgb(171, 194, 200),
        Color32::from_rgb(161, 186, 196),
    )
}
fn nav_active() -> Color32 {
    if current_accent() == Accent::Teal {
        tone(Color32::from_rgb(38, 66, 75), Color32::from_rgb(35, 58, 65))
    } else {
        blend(nav(), mint(), 0.16)
    }
}
fn accent() -> Color32 {
    let (base, bright) = current_accent().colors();
    tone(base, bright)
}
fn accent_light() -> Color32 {
    if current_accent() == Accent::Teal {
        tone(
            Color32::from_rgb(225, 245, 238),
            Color32::from_rgb(33, 68, 66),
        )
    } else {
        blend(
            card_color(),
            accent(),
            if NIGHT.with(|n| n.get()) { 0.18 } else { 0.11 },
        )
    }
}
fn primary_fill() -> Color32 {
    if current_accent() == Accent::Teal {
        tone(
            Color32::from_rgb(8, 119, 108),
            Color32::from_rgb(16, 116, 105),
        )
    } else {
        current_accent().colors().0
    }
}
fn mint() -> Color32 {
    if current_accent() == Accent::Teal {
        Color32::from_rgb(120, 239, 194)
    } else {
        current_accent().colors().1
    }
}
fn danger() -> Color32 {
    tone(
        Color32::from_rgb(157, 49, 56),
        Color32::from_rgb(255, 145, 149),
    )
}
fn input_bg() -> Color32 {
    tone(
        Color32::from_rgb(248, 250, 251),
        Color32::from_rgb(24, 35, 42),
    )
}
fn stripe() -> Color32 {
    tone(
        Color32::from_rgb(249, 251, 252),
        Color32::from_rgb(32, 45, 53),
    )
}
fn disabled_ink() -> Color32 {
    tone(
        Color32::from_rgb(168, 184, 188),
        Color32::from_rgb(91, 114, 123),
    )
}
fn warning_ink() -> Color32 {
    tone(
        Color32::from_rgb(128, 78, 22),
        Color32::from_rgb(255, 201, 138),
    )
}
fn warning_bg() -> Color32 {
    tone(
        Color32::from_rgb(255, 246, 231),
        Color32::from_rgb(66, 48, 30),
    )
}
fn warning_border() -> Color32 {
    tone(
        Color32::from_rgb(231, 195, 154),
        Color32::from_rgb(143, 104, 62),
    )
}
fn scroll_track() -> Color32 {
    tone(
        Color32::from_rgb(218, 228, 232),
        Color32::from_rgb(39, 53, 61),
    )
}
fn scroll_thumb() -> Color32 {
    tone(
        Color32::from_rgb(143, 161, 168),
        Color32::from_rgb(99, 123, 132),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    Merge,
    MergeXml,
    ImagesPdf,
    CustomSplit,
    SplitEvery,
    SplitAfter,
    SplitBookmarks,
    SplitSize,
    CompressPdf,
    CompressImages,
    Rotate,
    Mix,
    BackPages,
}
#[derive(Clone, Copy)]
struct ToolInfo {
    name: &'static str,
    heading: &'static str,

    run: &'static str,
    first: &'static str,
    first_hint: &'static str,
    first_default: &'static str,
    second: &'static str,
    second_default: &'static str,
    option: &'static str,
    option_default: bool,
    needs: &'static str,
}
impl Tool {
    fn info(self) -> ToolInfo {
        use Tool::*;
        match self {
            Merge => ToolInfo {
                name: tr("Merge PDFs"),
                heading: tr("Merge PDFs"),

                run: tr("Merge PDFs"),
                first: "",
                first_hint: "",
                first_default: "",
                second: "",
                second_default: "",
                option: tr("Create bookmarks for each file"),
                option_default: true,
                needs: tr("Add one or more PDFs"),
            },
            MergeXml => ToolInfo {
                name: tr("Merge XML"),
                heading: tr("Merge XML files"),

                run: tr("Merge XML"),
                first: "",
                first_hint: "",
                first_default: "",
                second: "",
                second_default: "",
                option: tr("Include source filenames"),
                option_default: true,
                needs: tr("Add one or more XML files"),
            },
            ImagesPdf => ToolInfo {
                name: tr("Images to PDF"),
                heading: tr("Images to PDF"),

                run: tr("Convert to PDF"),
                first: "",
                first_hint: "",
                first_default: "A4",
                second: "",
                second_default: "",
                option: "",
                option_default: false,
                needs: tr("Add one or more images"),
            },
            CustomSplit => ToolInfo {
                name: tr("Custom split"),
                heading: tr("Custom split"),

                run: tr("Save kept pages"),
                first: "",
                first_hint: "",
                first_default: "",
                second: "",
                second_default: "",
                option: "",
                option_default: false,
                needs: tr("Choose one PDF"),
            },
            SplitEvery => ToolInfo {
                name: tr("Every N pages"),
                heading: tr("Split by page count"),

                run: tr("Split PDF"),
                first: tr("Pages per output"),
                first_hint: tr("For example, 5 pages per file."),
                first_default: "1",
                second: "",
                second_default: "",
                option: "",
                option_default: false,
                needs: tr("Add exactly one PDF"),
            },
            SplitAfter => ToolInfo {
                name: tr("After pages"),
                heading: tr("Split after pages"),

                run: tr("Split PDF"),
                first: tr("Split after pages"),
                first_hint: tr("For example, 2, 5, 10"),
                first_default: "2,5",
                second: "",
                second_default: "",
                option: "",
                option_default: false,
                needs: tr("Add exactly one PDF"),
            },
            SplitBookmarks => ToolInfo {
                name: tr("By bookmarks"),
                heading: tr("Split by bookmarks"),

                run: tr("Split PDF"),
                first: tr("Bookmark level"),
                first_hint: tr("1 is the top level of the outline."),
                first_default: "1",
                second: "",
                second_default: "",
                option: "",
                option_default: false,
                needs: tr("Add exactly one PDF"),
            },
            SplitSize => ToolInfo {
                name: tr("By file size"),
                heading: tr("Split by file size"),

                run: tr("Split PDF"),
                first: tr("Maximum size (MiB)"),
                first_hint: tr("An oversized single page is kept intact."),
                first_default: "10",
                second: "",
                second_default: "",
                option: "",
                option_default: false,
                needs: tr("Add exactly one PDF"),
            },
            CompressPdf => ToolInfo {
                name: tr("Compress PDFs"),
                heading: tr("Compress PDFs"),

                run: tr("Compress PDFs"),
                first: "",
                first_hint: "",
                first_default: "",
                second: "",
                second_default: "",
                option: "",
                option_default: false,
                needs: tr("Add one or more PDFs"),
            },
            CompressImages => ToolInfo {
                name: tr("Compress images"),
                heading: tr("Compress images"),

                run: tr("Compress images"),
                first: "",
                first_hint: "",
                first_default: "",
                second: "",
                second_default: "",
                option: "",
                option_default: false,
                needs: tr("Add one or more images"),
            },
            Rotate => ToolInfo {
                name: tr("Rotate pages"),
                heading: tr("Rotate pages"),

                run: tr("Rotate pages"),
                first: tr("Page selection"),
                first_hint: tr("All, odd, even, or page ranges."),
                first_default: "all",
                second: tr("Clockwise rotation"),
                second_default: "90",
                option: "",
                option_default: false,
                needs: tr("Add exactly one PDF"),
            },
            Mix => ToolInfo {
                name: tr("Alternate mix"),
                heading: tr("Alternate mix"),

                run: tr("Mix PDFs"),
                first: tr("Pages from first document"),
                first_hint: tr("Number of pages per turn."),
                first_default: "1",
                second: tr("Pages from second document"),
                second_default: "1",
                option: tr("Reverse the second document"),
                option_default: false,
                needs: tr("Add exactly two PDFs"),
            },
            BackPages => ToolInfo {
                name: tr("Insert back pages"),
                heading: tr("Insert back pages"),

                run: tr("Insert back pages"),
                first: "",
                first_hint: "",
                first_default: "",
                second: "",
                second_default: "",
                option: tr("Reverse the back-page document"),
                option_default: true,
                needs: tr("Add exactly two PDFs"),
            },
        }
    }
    fn images(self) -> bool {
        self == Self::ImagesPdf
    }
    fn editor(self) -> bool {
        self == Self::CustomSplit || self == Self::Rotate || self.split()
    }
    fn compression(self) -> bool {
        matches!(self, Self::CompressPdf | Self::CompressImages)
    }
    fn image_input(self) -> bool {
        self.images() || self == Self::CompressImages
    }
    fn output_folder(self) -> bool {
        self.split() || self.compression()
    }
    fn slot(self) -> usize {
        if self == Self::CompressPdf {
            4
        } else if self == Self::CompressImages {
            5
        } else if self.xml() {
            1
        } else if self.images() {
            2
        } else if self.editor() {
            3
        } else {
            0
        }
    }
    fn accepts(self, path: &Path) -> bool {
        if self.image_input() {
            // The Windows decoder can also handle installed codec formats.
            return path.extension().is_some_and(|e| {
                paperflow::images::EXTENSIONS
                    .iter()
                    .any(|x| e.eq_ignore_ascii_case(x))
            }) || (cfg!(windows)
                && path.extension().is_some_and(|e| {
                    !e.eq_ignore_ascii_case("pdf") && !e.eq_ignore_ascii_case("xml")
                }));
        }
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(self.extension()))
    }
    fn xml(self) -> bool {
        self == Self::MergeXml
    }
    fn extension(self) -> &'static str {
        if self.xml() {
            "xml"
        } else {
            "pdf"
        }
    }
    fn file_type(self) -> &'static str {
        if self.image_input() {
            "image"
        } else if self.xml() {
            "XML"
        } else {
            "PDF"
        }
    }
    fn split(self) -> bool {
        matches!(
            self,
            Self::SplitEvery | Self::SplitAfter | Self::SplitBookmarks | Self::SplitSize
        )
    }
    fn count_valid(self, n: usize) -> bool {
        match self {
            Self::Merge
            | Self::MergeXml
            | Self::ImagesPdf
            | Self::CompressPdf
            | Self::CompressImages => n > 0,
            Self::Mix | Self::BackPages => n == 2,
            _ => n == 1,
        }
    }
}
struct FileEntry {
    path: PathBuf,
    bytes: u64,
}
impl FileEntry {
    fn from_path(path: PathBuf, tool: Tool) -> Option<Self> {
        let meta = std::fs::metadata(&path).ok()?;
        if meta.is_file() && tool.accepts(&path) {
            Some(Self {
                path,
                bytes: meta.len(),
            })
        } else {
            None
        }
    }
    fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
    fn folder(&self) -> String {
        self.path
            .parent()
            .unwrap_or(Path::new(""))
            .to_string_lossy()
            .into_owned()
    }
}
fn human_size(n: u64) -> String {
    if n >= 1_048_576 {
        format!("{:.1} MB", n as f64 / 1_048_576.0)
    } else if n >= 1024 {
        format!("{:.0} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

fn style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, font) in [
        (
            "Inter Regular",
            include_bytes!("../../assets/Inter-Regular.ttf").as_slice(),
        ),
        (
            "Inter Bold",
            include_bytes!("../../assets/Inter-Bold.ttf").as_slice(),
        ),
        (
            "paperflow-unicode",
            include_bytes!("../../assets/DejaVuSans.ttf").as_slice(),
        ),
    ] {
        fonts.font_data.insert(
            name.into(),
            std::sync::Arc::new(egui::FontData::from_static(font)),
        );
    }
    let regular = fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default();
    regular.insert(0, "Inter Regular".into());
    regular.insert(1, "paperflow-unicode".into());
    let mut bold = regular.clone();
    bold.insert(0, "Inter Bold".into());
    fonts.families.insert(bold_family(), bold);
    ctx.set_fonts(fonts);
    set_accent(Accent::default());
    apply_theme(ctx, false);
}
#[cfg(windows)]
fn reduce_motion_enabled() -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn SystemParametersInfoW(
            action: u32,
            param: u32,
            value: *mut std::ffi::c_void,
            flags: u32,
        ) -> i32;
    }
    let mut enabled: i32 = 1;
    let ok = unsafe { SystemParametersInfoW(0x1042, 0, (&mut enabled as *mut i32).cast(), 0) };
    ok != 0 && enabled == 0
}
#[cfg(not(windows))]
fn reduce_motion_enabled() -> bool {
    false
}
fn apply_theme(ctx: &egui::Context, dark: bool) {
    set_night(dark);
    ctx.set_theme(if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    let mut s = (*ctx.style()).clone();
    s.visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    s.visuals.override_text_color = Some(ink());
    s.animation_time = if reduce_motion_enabled() { 0. } else { 0.20 };
    s.visuals.window_corner_radius = egui::CornerRadius::same(R_CARD as u8);
    s.visuals.menu_corner_radius = egui::CornerRadius::same(R_MENU as u8);
    s.visuals.window_stroke = Stroke::new(1_f32, border());
    s.spacing.menu_margin = Margin::same(12);
    s.spacing.scroll = paper_scroll_style();
    s.drag_value_text_style = egui::TextStyle::Body;
    s.visuals.panel_fill = bg();
    s.visuals.window_fill = card_color();
    s.visuals.extreme_bg_color = input_bg();
    s.visuals.faint_bg_color = bg();
    s.visuals.selection.bg_fill = accent_light();
    s.visuals.selection.stroke = Stroke::new(1.0_f32, accent());
    s.visuals.widgets.inactive.bg_fill = input_bg();
    s.visuals.widgets.inactive.weak_bg_fill = input_bg();
    s.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, border());
    s.visuals.widgets.hovered.bg_fill = accent_light();
    s.visuals.widgets.hovered.weak_bg_fill = accent_light();
    s.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, blend(border(), accent(), 0.52));
    s.visuals.widgets.active.bg_fill = accent_light();
    s.visuals.widgets.active.weak_bg_fill = accent_light();
    s.visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, accent());
    s.visuals.widgets.open.bg_fill = card_color();
    s.visuals.widgets.open.weak_bg_fill = card_color();
    s.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, muted());
    for w in [
        &mut s.visuals.widgets.inactive,
        &mut s.visuals.widgets.hovered,
        &mut s.visuals.widgets.active,
        &mut s.visuals.widgets.open,
    ] {
        w.corner_radius = egui::CornerRadius::same(R_CONTROL as u8);
        w.expansion = 0.;
        w.fg_stroke = Stroke::new(1.0_f32, ink());
    }
    s.spacing.item_spacing = vec2(9.0, 9.0);
    s.spacing.interact_size = vec2(38.0, 34.0);
    s.spacing.button_padding = vec2(11.0, 6.0);
    s.text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(14.0));
    s.text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(14.0));
    s.text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(12.0));
    s.text_styles
        .insert(egui::TextStyle::Heading, FontId::new(18., bold_family()));
    ctx.set_style(s);
}
fn compression_warning(ui: &mut Ui, message: &str, high: bool) {
    SmoothFrame::new()
        .fill(warning_bg())
        .stroke(Stroke::new(1_f32, warning_border()))
        .corner_radius(R_TILE)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.label(
                RichText::new(message)
                    .color(if high { danger() } else { warning_ink() })
                    .size(12.5)
                    .strong()
                    .family(bold_family()),
            );
        });
}
fn card() -> SmoothFrame {
    card_shell(R_CARD, Margin::same(18))
}
fn caption(ui: &mut Ui, s: impl Into<String>) {
    ui.label(RichText::new(s.into()).color(muted()).size(13.0));
}
fn tool_info_popup(ui: &mut Ui, tool: Tool) {
    info_popup(ui, tool, false);
}
fn info_popup(ui: &mut Ui, tool: Tool, output: bool) {
    let (rect, r) = ui.allocate_exact_size(vec2(26., 26.), Sense::click());
    #[cfg(test)]
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::new(("info-control", output)), rect));
    let id = ui.make_persistent_id(("tool-info-popup", tool.slot(), tool as u8, output));
    let is_open = ui.memory(|m| m.is_popup_open(id));
    let hover = motion(ui, &r, true);
    let press = press_motion(ui, &r, true);
    let active = animated(ui.ctx(), r.id.with("info-active"), is_open, 0.17);
    let c = rect.center();
    let p = ui.painter();
    p.circle(
        c,
        10.,
        blend(card_color(), accent_light(), hover.max(active).max(press)),
        Stroke::new(
            1.2_f32,
            blend(border(), accent(), hover.max(active).max(press)),
        ),
    );
    p.text(
        c,
        Align2::CENTER_CENTER,
        "i",
        FontId::proportional(14.),
        if hover.max(active) > 0.05 {
            accent()
        } else {
            muted()
        },
    );
    let r = r.on_hover_text(tr("Tool information"));
    if r.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    smooth_popup(
        ui,
        id,
        &r,
        if ui.ctx().screen_rect().bottom() - rect.bottom() < 270. {
            egui::AboveOrBelow::Above
        } else {
            egui::AboveOrBelow::Below
        },
        egui::popup::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_min_width(300.);
            ui.set_max_width(330.);
            heading(
                ui,
                if output {
                    tr("Output")
                } else if tool.compression() {
                    tr("Compression information")
                } else {
                    tr("Tool information")
                },
            );
            if output {
                if tool.compression() {
                    caption(ui,tr("Separate files with _compressed suffixes are saved in the destination folder."));
                } else if tool.split() {
                    caption(
                        ui,
                        tr("Numbered PDF parts are written into the selected folder."),
                    );
                } else {
                    caption(ui, tr("Choose a new output file."));
                }
                ui.add_space(5.);
                caption(ui, tr("Original documents are never overwritten."));
                return;
            }
            if tool == Tool::CompressPdf {
                caption(ui,tr("Lossless optimizes streams and embedded images without reducing quality. Balanced and Maximum reduce only eligible raster image detail; text and vectors remain intact."));
                ui.add_space(5.);
                caption(ui,tr("Signed and encrypted PDFs are left unchanged. Strip metadata removes supported document Info/XMP and descriptive JPEG metadata; attachments and bookmarks are retained."));
            } else if tool == Tool::CompressImages {
                caption(ui,tr("Lossless supports JPEG and PNG; BMP/PNM may convert to PNG. Adjust quality supports JPEG and opaque PNG. Lower quality may introduce artifacts and is not a target file size."));
                ui.add_space(5.);
                caption(ui,tr("Strip metadata removes supported EXIF, XMP, IPTC, comments and PNG text/time data. Orientation and color information are retained. Unsupported formats may be unchanged."));
            } else {
                let paragraphs: &[&str] = match tool {
                    Tool::Merge => &[tr("Clickable contents with filenames and page numbers. Manual moves disable auto-sort."), tr("Keep metadata & attachments preserves supported source metadata and embedded files.")],
                    Tool::MergeXml => &[tr("Each input retains its own XML structure. Source filenames appear as wrapper attributes when enabled."), tr("Output: UTF-8 XML with a single MergedDocuments root."), tr("Digital signatures and source schemas are not guaranteed to remain valid.")],
                    Tool::ImagesPdf => &[tr("One page per image. JPEGs and compatible PNGs are embedded directly; transparency is placed on white paper."), tr("First frame of animated or multi-image files. Common formats are built in; others depend on Windows codecs."), tr("A4 fits the image on a standard page; Image size follows its pixel dimensions.")],
                    Tool::Mix => &[tr("Pages alternate between the two input PDFs in the group sizes you enter. Reverse the second document if needed.")],
                    Tool::BackPages => &[tr("The first PDF contains the front pages. The second PDF contains the corresponding backs.")],
                    Tool::CustomSplit => &[tr("Check the pages to keep. Click any page to preview it. Unchecked pages are omitted from the saved PDF.")],
                    Tool::SplitEvery | Tool::SplitAfter | Tool::SplitBookmarks | Tool::SplitSize => &[tool.info().first_hint, tr("Numbered PDF parts are written into the selected folder.")],
                    Tool::Rotate => &[tr("All, odd, even, or page ranges."), tr("Preview the selected rotation before saving a new PDF.")],
                    _ => &[],
                };
                for paragraph in paragraphs {
                    caption(ui, *paragraph);
                    ui.add_space(5.);
                }
            }
            if tool.compression() {
                ui.add_space(5.);
                caption(ui,tr("Already optimized or protected files may not shrink. Metadata removal can make a PDF slightly larger. This is not a complete privacy sanitization tool."));
                ui.add_space(5.);
            }
            if tool.compression() {
                caption(ui,tr("Separate files with _compressed suffixes are saved in the destination folder."));
                ui.add_space(5.);
            }
            caption(ui, tr("Original documents are never overwritten."));
        },
    );
}
fn compression_quality_slider(ui: &mut Ui, value: &mut u8) {
    quality_slider(ui, value);
}
fn heading(ui: &mut Ui, s: &str) {
    ui.label(
        RichText::new(s)
            .strong()
            .family(bold_family())
            .size(17.0)
            .color(ink()),
    );
}
// All app-owned controls share short, non-layout-changing hover and press motion.
fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0., 1.);
    let a = a.to_array();
    let b = b.to_array();
    let c = std::array::from_fn::<_, 4, _>(|i| {
        (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8
    });
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}
fn motion(ui: &Ui, r: &egui::Response, enabled: bool) -> f32 {
    animated(
        ui.ctx(),
        r.id.with("hover-motion"),
        enabled && (r.hovered() || r.has_focus()),
        0.17,
    )
}
fn press_motion(ui: &Ui, r: &egui::Response, enabled: bool) -> f32 {
    animated(
        ui.ctx(),
        r.id.with("press-motion"),
        enabled && r.is_pointer_button_down_on(),
        0.12,
    )
}
fn animated_button(
    ui: &mut Ui,
    text: &str,
    size: Vec2,
    enabled: bool,
    primary: bool,
    selected: bool,
) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        // Keep the actual Inter font size and provide room for the label.
        // When a narrow layout limits the width, wrap rather than squeeze.
        let (size, galley) = if text.is_empty() {
            (size, None)
        } else {
            let font = egui::TextStyle::Button.resolve(ui.style());
            let natural = ui
                .painter()
                .layout_no_wrap(text.to_owned(), font.clone(), ink());
            let w = size
                .x
                .max(natural.size().x + 22.)
                .min(ui.available_width().max(size.x));
            let g = if natural.size().x <= w - 16. {
                natural
            } else {
                ui.painter()
                    .layout(text.to_owned(), font, ink(), (w - 16.).max(12.))
            };
            (vec2(w, size.y.max(g.size().y + 10.)), Some(g))
        };
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        let enabled = r.enabled();
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, text));
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new(("test-control", text)), rect));
        let hover = motion(ui, &r, enabled);
        let press = press_motion(ui, &r, enabled);
        let selected = animated(ui.ctx(), r.id.with("selected-motion"), selected, 0.18);
        let base = if primary {
            primary_fill()
        } else {
            blend(card_color(), accent_light(), selected)
        };
        let hot = if primary {
            blend(primary_fill(), Color32::BLACK, 0.12)
        } else {
            accent_light()
        };
        let down = if primary {
            blend(primary_fill(), Color32::BLACK, 0.26)
        } else {
            blend(accent_light(), accent(), 0.16)
        };
        let fill = if enabled {
            blend(blend(base, hot, hover), down, press)
        } else {
            blend(base, bg(), 0.56)
        };
        let border = if primary {
            Stroke::new(
                if r.has_focus() { 1.4_f32 } else { 0. },
                Color32::WHITE.gamma_multiply(hover),
            )
        } else {
            Stroke::new(
                1_f32,
                blend(border(), accent(), hover.max(selected).max(press)),
            )
        };
        let drawn = rect;
        smooth_rect(
            ui.painter(),
            drawn,
            R_CONTROL,
            fill,
            border,
            StrokeKind::Inside,
        );
        if let Some(galley) = galley {
            let fg = if primary {
                Color32::WHITE
            } else if enabled {
                ink()
            } else {
                muted()
            };
            ui.painter()
                .with_clip_rect(rect.shrink(3.))
                .galley_with_override_text_color(rect.center() - galley.size() * 0.5, galley, fg);
        }
        r
    })
    .inner
}
fn primary(ui: &mut Ui, text: &str, size: Vec2, enabled: bool) -> bool {
    animated_button(ui, text, size, enabled, true, false).clicked()
}
fn secondary(ui: &mut Ui, text: &str, size: Vec2, enabled: bool) -> bool {
    animated_button(ui, text, size, enabled, false, false).clicked()
}
fn animated_choice(ui: &mut Ui, selected: bool, text: &str) -> bool {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let width = ui
        .painter()
        .layout_no_wrap(text.into(), font, ink())
        .size()
        .x
        + 2. * ui.spacing().button_padding.x;
    animated_button(
        ui,
        text,
        vec2(width.max(44.), ui.spacing().interact_size.y.max(32.)),
        true,
        false,
        selected,
    )
    .clicked()
}
fn option_group(ui: &mut Ui, labels: &[&str], selected: usize) -> Option<usize> {
    let width = ui.available_width().max(1.);
    let spacing = 7.;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let min_width = labels
        .iter()
        .map(|label| {
            ui.painter()
                .layout_no_wrap((*label).to_owned(), font.clone(), ink())
                .size()
                .x
                + 26.
        })
        .fold(54f32, f32::max);
    let equal =
        (width - spacing * (labels.len().saturating_sub(1)) as f32) / labels.len().max(1) as f32;
    let mut chosen = None;
    let mut draw = |ui: &mut Ui, w: f32| {
        for (index, label) in labels.iter().enumerate() {
            if animated_button(ui, label, vec2(w, 36.), true, false, selected == index).clicked() {
                chosen = Some(index);
            }
        }
    };
    if equal >= min_width {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = spacing;
            draw(ui, equal);
        });
    } else {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = spacing;
            draw(ui, width);
        });
    }
    chosen
}
fn animated_check(ui: &mut Ui, value: &mut bool, text: &str) -> egui::Response {
    let height = ui.spacing().interact_size.y.max(23.);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let max = (ui.available_width() - 27.).max(40.);
    let galley = ui.painter().layout(text.into(), font, ink(), max);
    let height = height.max(galley.size().y + 4.);
    let (rect, mut r) = ui.allocate_exact_size(
        vec2((galley.size().x + 27.).min(ui.available_width()), height),
        Sense::click(),
    );
    if r.clicked() {
        *value = !*value;
        r.mark_changed();
    }
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, r.enabled(), *value, text)
    });
    #[cfg(test)]
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::new(("test-control", text)), rect));
    let hover = motion(ui, &r, r.enabled());
    let press = press_motion(ui, &r, r.enabled());
    let a = animated(ui.ctx(), r.id.with("check-motion"), *value, 0.16);
    let c = rect.left_center() + vec2(9., 0.);
    let square = Rect::from_center_size(c, vec2(16., 16.));
    smooth_rect(
        ui.painter(),
        square,
        R_CHECK,
        blend(
            blend(card_color(), primary_fill(), a),
            accent_light(),
            press * 0.12,
        ),
        Stroke::new(1_f32, blend(border(), accent(), a.max(hover).max(press))),
        StrokeKind::Inside,
    );
    if a > 0.01 {
        ui.painter().add(egui::Shape::line(
            vec![c + vec2(-4., 0.), c + vec2(-1., 3.), c + vec2(5., -4.)],
            Stroke::new(1.8_f32, Color32::WHITE.gamma_multiply(a)),
        ));
    }
    ui.painter().with_clip_rect(rect).galley(
        pos2(rect.left() + 25., rect.center().y - galley.size().y / 2.),
        galley,
        ink(),
    );
    r
}
fn small_icon_button(ui: &mut Ui, direction: i32, enabled: bool, tooltip: &str) -> bool {
    let r = animated_button(ui, "", vec2(27., 28.), enabled, false, false).on_hover_text(tooltip);
    #[cfg(test)]
    ui.ctx().data_mut(|d| {
        if let Some(index) = d.get_temp::<usize>(egui::Id::new("queue-row")) {
            d.insert_temp(egui::Id::new(("queue-control", index, direction)), r.rect);
        }
    });
    let c = r.rect.center();
    let color = if enabled { ink() } else { disabled_ink() };
    let stroke = Stroke::new(1.5_f32, color);
    if direction == 0 {
        ui.painter()
            .line_segment([c + vec2(-4., -4.), c + vec2(4., 4.)], stroke);
        ui.painter()
            .line_segment([c + vec2(-4., 4.), c + vec2(4., -4.)], stroke);
    } else {
        let d = direction as f32;
        ui.painter()
            .line_segment([c + vec2(0., -5. * d), c + vec2(0., 5. * d)], stroke);
        ui.painter()
            .line_segment([c + vec2(-4., 1. * d), c + vec2(0., 5. * d)], stroke);
        ui.painter()
            .line_segment([c + vec2(0., 5. * d), c + vec2(4., 1. * d)], stroke);
    }
    r.clicked()
}
fn label_trunc(ui: &mut Ui, s: impl Into<String>, color: Color32, size: f32) {
    let s = s.into();
    ui.add(egui::Label::new(RichText::new(&s).color(color).size(size)).truncate())
        .on_hover_text(s);
}
fn document_icon(p: &egui::Painter, r: Rect, bg: Color32, fg: Color32) {
    smooth_fill(p, r, R_CONTROL, bg);
    let c = r.center();
    let a = pos2(c.x - 6.5, c.y - 10.0);
    let b = pos2(c.x + 2.5, c.y - 10.0);
    let d = pos2(c.x + 8.0, c.y - 4.0);
    let e = pos2(c.x + 8.0, c.y + 10.0);
    let f = pos2(c.x - 6.5, c.y + 10.0);
    p.add(egui::Shape::closed_line(
        vec![a, b, d, e, f],
        Stroke::new(1.5_f32, fg),
    ));
    p.line_segment([b, pos2(b.x, d.y)], Stroke::new(1.3_f32, fg));
    p.line_segment([pos2(b.x, d.y), d], Stroke::new(1.3_f32, fg));
    for y in [c.y + 1.0, c.y + 5.0] {
        p.line_segment(
            [pos2(c.x - 3.0, y), pos2(c.x + 4.0, y)],
            Stroke::new(1.3_f32, fg),
        );
    }
}
fn glyph(p: &egui::Painter, c: egui::Pos2, t: Tool, color: Color32) {
    let s = Stroke::new(1.45_f32, color);
    let line = |x1: f32, y1: f32, x2: f32, y2: f32| {
        p.line_segment([c + vec2(x1, y1), c + vec2(x2, y2)], s);
    };
    let box_at = |x: f32, y: f32, w: f32, h: f32| {
        smooth_stroke(
            p,
            Rect::from_min_size(c + vec2(x, y), vec2(w, h)),
            2.5,
            s,
            StrokeKind::Inside,
        );
    };
    match t {
        Tool::Merge => {
            box_at(-8., -7., 10., 12.);
            box_at(-2., -2., 10., 12.);
        }
        Tool::MergeXml => {
            line(-2., -7., -8., 0.);
            line(-8., 0., -2., 7.);
            line(2., -7., 8., 0.);
            line(8., 0., 2., 7.);
        }
        Tool::ImagesPdf => {
            box_at(-8., -7., 16., 14.);
            line(-7., 5., -2., 0.);
            line(-2., 0., 2., 4.);
            line(2., 4., 5., 0.);
            line(5., 0., 8., 3.);
            p.circle_filled(c + vec2(3., -3.), 1.6, color);
        }
        Tool::CustomSplit => {
            box_at(-8., -7., 7., 7.);
            box_at(1., -7., 7., 7.);
            box_at(-8., 2., 7., 7.);
            box_at(1., 2., 7., 7.);
        }
        Tool::SplitEvery => {
            box_at(-8., -8., 16., 16.);
            line(-8., 0., 8., 0.);
        }
        Tool::SplitAfter => {
            box_at(-8., -8., 16., 16.);
            line(-4., -3., 4., -3.);
            line(-4., 2., 4., 2.);
        }
        Tool::SplitBookmarks => {
            p.add(egui::Shape::closed_line(
                vec![
                    c + vec2(-6., -8.),
                    c + vec2(6., -8.),
                    c + vec2(6., 8.),
                    c + vec2(0., 4.),
                    c + vec2(-6., 8.),
                ],
                s,
            ));
        }
        Tool::SplitSize => {
            box_at(-8., -8., 16., 16.);
            line(-4., 4., -4., 0.);
            line(0., 4., 0., -4.);
            line(4., 4., 4., -1.);
        }
        Tool::CompressPdf | Tool::CompressImages => {
            box_at(-8., -8., 16., 16.);
            line(-5., -5., -1., -1.);
            line(-5., -1., -1., -1.);
            line(-1., -5., -1., -1.);
            line(5., 5., 1., 1.);
            line(5., 1., 1., 1.);
            line(1., 5., 1., 1.);
        }
        Tool::Rotate => {
            // At 16–18 px the two stroked arrowhead arms produced a visible
            // seam and an awkward extra corner. Use a mathematically circular
            // arc terminating inside one symmetric filled arrowhead.
            let dpi = p.ctx().pixels_per_point();
            let center = pos2(
                ((c.x - 0.65) * dpi).round() / dpi,
                (c.y * dpi).round() / dpi,
            );
            let radius = 6.45;
            let stroke = Stroke::new(1.55_f32, color);
            let start = 0.73_f32;
            let end = std::f32::consts::TAU - 0.12;
            let points: Vec<_> = (0..=64)
                .map(|i| {
                    let a = start + (end - start) * (i as f32 / 64.);
                    center + vec2(a.cos(), a.sin()) * radius
                })
                .collect();
            let first = points[0];
            let joint = *points.last().unwrap();
            // Tilt the arrowhead ten degrees in the opposite direction from the original tangent.
            // The shared joint and circular arc remain fixed.
            let head_angle = end - 10.0_f32.to_radians();
            let direction = vec2(-head_angle.sin(), head_angle.cos());
            let normal = vec2(direction.y, -direction.x);
            let tip = joint + direction * 1.5;
            let base = joint - direction * 3.1;
            p.add(egui::Shape::line(points, stroke));
            p.circle_filled(first, stroke.width * 0.5, color);
            p.add(egui::Shape::convex_polygon(
                vec![tip, base + normal * 2.65, base - normal * 2.65],
                color,
                Stroke::NONE,
            ));
        }
        Tool::Mix => {
            line(-8., -6., -4., -6.);
            line(-4., -6., 4., 6.);
            line(4., 6., 8., 6.);
            line(-8., 6., -4., 6.);
            line(-4., 6., 4., -6.);
            line(4., -6., 8., -6.);
        }
        Tool::BackPages => {
            box_at(-8., -8., 10., 13.);
            box_at(-2., -2., 10., 13.);
            line(0., 2., 5., 2.);
        }
    }
}
enum Worker {
    Log(String),
    Done(Result<Report>, f64),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Ready,
    Running,
    Finished,
    Error,
}
struct Paperflow {
    dark: bool,
    vietnamese: bool,
    accent: Accent,
    gallery: Gallery,
    pdf_compression: u8,
    tool: Tool,
    presented_tool: Tool,
    tool_motion_started: f64,
    files: Vec<FileEntry>,
    saved_queues: [Vec<FileEntry>; 6],
    compression_lossy: bool,
    compression_quality: u8,
    strip_metadata: bool,
    comparison: Comparison,
    image_auto_sort: bool,
    image_size: paperflow::images::PageSize,
    editor: PageEditor,
    xml_auto_sort: bool,
    xml_filenames: bool,
    phase_output_type: bool,
    output: String,
    first: String,
    second: String,
    option: bool,
    toc: bool,
    preserve_metadata: bool,
    auto_sort: bool,
    phase: Phase,
    status: String,
    logs: Vec<String>,
    rx: Option<Receiver<Worker>>,
    last_folder: Option<PathBuf>,
    last_files: Vec<PathBuf>,
    activity_open: bool,
    editor_activity_open: bool,
}
impl Paperflow {
    fn new() -> Self {
        let t = Tool::Merge.info();
        Self {
            dark: false,
            vietnamese: false,
            accent: Accent::default(),
            gallery: Gallery::default(),
            pdf_compression: 0,
            tool: Tool::Merge,
            presented_tool: Tool::Merge,
            tool_motion_started: -1.,
            files: Vec::new(),
            saved_queues: std::array::from_fn(|_| Vec::new()),
            image_auto_sort: true,
            compression_lossy: false,
            compression_quality: 80,
            strip_metadata: false,
            comparison: Comparison::default(),
            image_size: paperflow::images::PageSize::A4,
            editor: PageEditor::default(),
            xml_auto_sort: true,
            xml_filenames: true,
            phase_output_type: false,
            output: String::new(),
            first: t.first_default.into(),
            second: t.second_default.into(),
            option: t.option_default,
            toc: true,
            preserve_metadata: true,
            auto_sort: true,
            phase: Phase::Ready,
            status: "Ready".into(),
            logs: Vec::new(),
            rx: None,
            last_folder: None,
            last_files: Vec::new(),
            activity_open: true,
            editor_activity_open: false,
        }
    }
    fn busy(&self) -> bool {
        self.phase == Phase::Running
    }
    fn select_tool(&mut self, t: Tool) {
        if self.tool == t || self.busy() {
            return;
        }
        let i = t.info();
        if self.tool.slot() != t.slot() {
            self.saved_queues[self.tool.slot()] = std::mem::take(&mut self.files);
            self.files = std::mem::take(&mut self.saved_queues[t.slot()]);
        }
        self.tool = t;
        if t.compression() {
            self.compression_lossy = false;
            self.pdf_compression = 0;
            self.strip_metadata = false;
        }
        self.comparison.close();
        self.first = i.first_default.into();
        self.second = i.second_default.into();
        self.option = i.option_default;
        if (t == Tool::Merge && self.auto_sort)
            || (t.xml() && self.xml_auto_sort)
            || (t.images() && self.image_auto_sort)
            || t.compression()
        {
            self.sort_files();
        }
        self.output.clear();
        self.suggest_output();
        self.phase = Phase::Ready;
        self.status = "Ready".into();
    }
    fn suggest_output(&mut self) {
        if !self.output.trim().is_empty() {
            return;
        }
        if let Some(f) = self.files.first() {
            let parent = f.path.parent().unwrap_or(Path::new("."));
            let path = if self.tool.output_folder() {
                parent.to_owned()
            } else {
                let stem = f.path.file_stem().unwrap_or_default().to_string_lossy();
                let ext = self.tool.extension();
                let mut p = parent.join(format!("{stem}_paper.{ext}"));
                let mut i = 2;
                while p.exists() {
                    p = parent.join(format!("{stem}_paper_{i}.{ext}"));
                    i += 1;
                }
                p
            };
            self.output = path.to_string_lossy().into_owned();
        }
    }
    fn sort_files(&mut self) {
        self.files.sort_by(|a, b| {
            engine::natural_cmp(
                &a.path.file_name().unwrap_or_default().to_string_lossy(),
                &b.path.file_name().unwrap_or_default().to_string_lossy(),
            )
        });
    }
    fn add_paths(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        if self.busy() {
            return;
        }
        let mut rejected = 0;
        let mut selected_editor = false;
        for p in paths {
            if let Some(f) = FileEntry::from_path(p, self.tool) {
                if self.tool.editor() {
                    if selected_editor {
                        rejected += 1;
                        continue;
                    }
                    selected_editor = true;
                    self.files.clear();
                    self.editor.clear();
                    self.output.clear();
                }
                self.files.push(f)
            } else {
                rejected += 1
            }
        }
        if (self.tool == Tool::Merge && self.auto_sort)
            || (self.tool.xml() && self.xml_auto_sort)
            || (self.tool.images() && self.image_auto_sort)
            || self.tool.compression()
        {
            self.sort_files();
        }
        if rejected > 0 {
            self.logs.push(format!(
                "Skipped {rejected} unsupported, unavailable or extra {} file(s).",
                self.tool.file_type()
            ));
        }
        self.suggest_output();
    }
    #[cfg(windows)]
    fn add_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new().set_title(if vietnamese() {
            format!(
                "Thêm tệp {}",
                if self.tool.image_input() {
                    "ảnh"
                } else {
                    self.tool.file_type()
                }
            )
        } else {
            format!("Add {} files", self.tool.file_type())
        });
        if self.tool.image_input() {
            dialog = dialog
                .add_filter(tr("Image files"), paperflow::images::EXTENSIONS)
                .add_filter(tr("All files"), &["*"]);
        } else {
            dialog = dialog.add_filter(
                if vietnamese() {
                    format!("Tài liệu {}", self.tool.file_type())
                } else {
                    format!("{} documents", self.tool.file_type())
                },
                &[self.tool.extension()],
            );
        }
        if self.tool.editor() {
            if let Some(path) = dialog.pick_file() {
                self.add_paths([path]);
            }
        } else if let Some(paths) = dialog.pick_files() {
            self.add_paths(paths);
        }
    }
    #[cfg(not(windows))]
    fn add_dialog(&mut self) {
        self.logs.push(format!(
            "Drop {} files into the window; the Windows build includes native file dialogs.",
            self.tool.file_type()
        ));
    }
    #[cfg(windows)]
    fn output_dialog(&mut self) {
        let dlg = rfd::FileDialog::new().set_title(if self.tool.output_folder() {
            tr("Choose output folder")
        } else {
            if self.tool.xml() {
                tr("Save output XML")
            } else {
                tr("Save output PDF")
            }
        });
        let path = if self.tool.output_folder() {
            dlg.pick_folder()
        } else {
            let mut dlg = dlg.add_filter(
                format!(
                    "{} {}",
                    tr("Documents"),
                    if self.tool.xml() { "XML" } else { "PDF" }
                ),
                &[self.tool.extension()],
            );
            let p = Path::new(&self.output);
            if let Some(n) = p.file_name().and_then(|s| s.to_str()) {
                dlg = dlg.set_file_name(n);
            }
            if let Some(parent) = p.parent().filter(|p| p.is_dir()) {
                dlg = dlg.set_directory(parent);
            }
            dlg.save_file().map(|mut p| {
                if p.extension().is_none() {
                    p.set_extension(self.tool.extension());
                }
                p
            })
        };
        if let Some(p) = path {
            self.output = p.to_string_lossy().into_owned();
        }
    }
    #[cfg(not(windows))]
    fn output_dialog(&mut self) {
        self.logs.push(
            "Enter an output path directly; the Windows build includes native file dialogs.".into(),
        );
    }
    fn compression_mode(&self) -> paperflow::compress::Mode {
        if self.tool == Tool::CompressPdf {
            match self.pdf_compression {
                1 => paperflow::compress::Mode::Quality(80),
                2 => paperflow::compress::Mode::Quality(45),
                _ => paperflow::compress::Mode::Lossless,
            }
        } else if self.compression_lossy {
            paperflow::compress::Mode::Quality(self.compression_quality)
        } else {
            paperflow::compress::Mode::Lossless
        }
    }
    fn job(&self) -> Result<Job> {
        anyhow::ensure!(
            self.tool.count_valid(self.files.len()),
            "{}",
            self.tool.info().needs
        );
        let positive = |s: &str| -> Result<usize> {
            let n = s
                .trim()
                .parse::<usize>()
                .context("Enter a positive whole number")?;
            anyhow::ensure!(n > 0, "Enter a positive whole number");
            Ok(n)
        };
        let op = match self.tool {
            Tool::Merge => Operation::Merge {
                file_bookmarks: self.option,
                table_of_contents: self.toc,
                preserve_metadata: self.preserve_metadata,
            },
            Tool::ImagesPdf => Operation::ImagesToPdf {
                size: self.image_size,
            },
            Tool::CustomSplit => Operation::Extract {
                pages: self.editor.expression()?,
            },
            Tool::MergeXml => Operation::MergeXml {
                include_filenames: self.xml_filenames,
            },
            Tool::SplitEvery => Operation::SplitEvery {
                pages: positive(&self.first)?,
            },
            Tool::SplitAfter => Operation::SplitAfter {
                pages: self.first.clone(),
            },
            Tool::SplitBookmarks => Operation::SplitBookmarks {
                level: positive(&self.first)?,
            },
            Tool::SplitSize => {
                let mb = self
                    .first
                    .trim()
                    .parse::<f64>()
                    .context("Enter a size in MiB")?;
                anyhow::ensure!(
                    mb.is_finite() && mb > 0.0 && mb <= 1_000_000.0,
                    "Enter a positive finite size"
                );
                Operation::SplitSize {
                    bytes: (mb * 1048576.0) as u64,
                }
            }
            Tool::CompressPdf => Operation::CompressPdf {
                mode: self.compression_mode(),
                strip_metadata: self.strip_metadata,
            },
            Tool::CompressImages => Operation::CompressImages {
                mode: self.compression_mode(),
                strip_metadata: self.strip_metadata,
            },
            Tool::Rotate => {
                if self.editor.count() > 0 {
                    engine::page_range(&self.first, self.editor.count())?;
                }
                Operation::Rotate {
                    pages: self.first.clone(),
                    degrees: self.second.parse()?,
                }
            }
            Tool::Mix => Operation::Mix {
                first_step: positive(&self.first)?,
                second_step: positive(&self.second)?,
                reverse_second: self.option,
            },
            Tool::BackPages => Operation::BackPages {
                reverse_back: self.option,
            },
        };
        anyhow::ensure!(!self.output.trim().is_empty(), "Choose an output location");
        let mut output = PathBuf::from(self.output.trim().trim_matches('"'));
        if !self.tool.output_folder() && output.extension().is_none() {
            output.set_extension(self.tool.extension());
        }
        if self.tool.xml() {
            anyhow::ensure!(
                output
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("xml")),
                "Choose an output filename ending in .xml"
            );
        }
        Ok(Job {
            files: self.files.iter().map(|f| f.path.clone()).collect(),
            output,
            operation: op,
        })
    }
    fn start(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let job = match self.job() {
            Ok(job) => job,
            Err(e) => {
                self.phase = Phase::Error;
                self.status = format!("{e}");
                self.logs.push(format!("Error: {e:#}"));
                return;
            }
        };
        self.phase_output_type = self.tool.xml();
        self.phase = Phase::Running;
        self.status = "Processing documents…".into();
        self.logs.clear();
        self.last_files.clear();
        self.last_folder = None;
        self.activity_open = true;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let start = Instant::now();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                engine::run(job, |msg| {
                    let _ = tx.send(Worker::Log(msg));
                    ctx.request_repaint();
                })
            }))
            .unwrap_or_else(|_| {
                Err(anyhow!(
                    "Processing engine stopped unexpectedly. Check the input files."
                ))
            });
            let _ = tx.send(Worker::Done(result, start.elapsed().as_secs_f64()));
            ctx.request_repaint();
        });
    }
    fn poll(&mut self) {
        let messages: Vec<_> = self
            .rx
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for msg in messages {
            match msg {
                Worker::Log(s) => self.logs.push(s),
                Worker::Done(Ok(r), secs) => {
                    for w in r.warnings {
                        self.logs.push(format!("Warning: {w}"));
                    }
                    let compression_summary = r.compression.as_ref().map(|stats| {
                        let change=stats.savings();
                        let summary = format!("{} → {} · {:.1}% {}",
                            human_size(stats.input_bytes),human_size(stats.output_bytes),
                            change.abs(),if change<0.{"larger"}else{"saved"});
                        self.logs.push(format!(
                            "Done: {summary} · {} file(s) unchanged · {:.3}s",
                            stats.unchanged, secs
                        ));
                        if stats.input_bytes==stats.output_bytes && stats.unchanged==r.files.len(){
                            self.logs.push("No smaller result was available for these settings. See per-file reasons above.".into());
                            format!("{} · no reduction possible",human_size(stats.input_bytes))
                        }else{summary}
                    });
                    if compression_summary.is_some() {
                        // The per-file results and total savings are already logged.
                    } else if r.xml_documents > 0 {
                        self.logs.push(format!(
                            "Done: {} XML files merged into one in {:.3}s",
                            r.xml_documents, secs
                        ));
                    } else {
                        self.logs.push(format!(
                            "Done: {} PDF(s), {} pages{} in {:.3}s",
                            r.files.len(),
                            r.pages,
                            if r.toc_pages > 0 {
                                format!(" ({} contents)", r.toc_pages)
                            } else {
                                String::new()
                            },
                            secs
                        ));
                    }
                    self.last_folder = r.files.first().and_then(|p| p.parent()).map(Path::to_owned);
                    self.last_files = r.files;
                    self.phase = Phase::Finished;
                    self.status = if let Some(summary) = compression_summary {
                        format!("{} file(s) · {}", self.last_files.len(), summary)
                    } else {
                        format!(
                            "{} {} ready · {:.3}s",
                            self.last_files.len(),
                            if self.phase_output_type {
                                "XML file"
                            } else {
                                "PDF(s)"
                            },
                            secs
                        )
                    };
                    self.rx = None;
                }
                Worker::Done(Err(e), _) => {
                    self.logs.push(format!("Error: {e:#}"));
                    self.phase = Phase::Error;
                    self.status = "Job failed — see activity".into();
                    self.rx = None;
                }
            }
        }
    }
    fn open_folder(&mut self) {
        if let Some(path) = self.last_folder.as_ref() {
            #[cfg(windows)]
            let mut cmd = std::process::Command::new("explorer.exe");
            #[cfg(not(windows))]
            let mut cmd = std::process::Command::new("xdg-open");
            if let Err(e) = cmd.arg(path).spawn() {
                self.logs.push(format!("Cannot open output folder: {e}"));
            }
        }
    }
    fn nav_item(&mut self, ui: &mut Ui, t: Tool) {
        let (r, response) = ui.allocate_exact_size(
            vec2(
                ui.available_width(),
                if ui.ctx().screen_rect().height() < 700.0 {
                    25.0
                } else {
                    31.0
                },
            ),
            Sense::click(),
        );
        let selected = self.tool == t;
        let hover = motion(ui, &response, !self.busy());
        let press = press_motion(ui, &response, !self.busy());
        let active = animated(ui.ctx(), response.id.with("nav-selected"), selected, 0.18);
        let color = blend(blend(nav_muted(), Color32::WHITE, hover), mint(), active);
        smooth_fill(
            ui.painter(),
            r,
            R_CONTROL,
            blend(nav(), nav_active(), hover.max(active).max(press)),
        );
        if active > 0.01 {
            smooth_fill(
                ui.painter(),
                Rect::from_center_size(pos2(r.left() + 1.5, r.center().y), vec2(3., 21. * active)),
                1.5,
                mint().gamma_multiply(active),
            );
        }
        glyph(ui.painter(), r.left_center() + vec2(17.0, 0.0), t, color);
        ui.painter().text(
            r.left_center() + vec2(34.0, 0.0),
            Align2::LEFT_CENTER,
            t.info().name,
            FontId::proportional(14.0),
            if selected { Color32::WHITE } else { color },
        );
        if response.clicked() && !self.busy() {
            self.select_tool(t);
        }
    }
    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("tools")
            .exact_width(218.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(nav())
                    .inner_margin(Margin::symmetric(14, 20)),
            )
            .show(ctx, |ui| {
                let compact = ctx.screen_rect().height() < 700.;
                if compact {
                    ui.spacing_mut().item_spacing.y = 4.;
                }
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(36., 36.), Sense::hover());
                    brand_icon(ui, r);
                    ui.label(
                        RichText::new("Paper")
                            .size(23.0)
                            .strong()
                            .family(bold_family())
                            .color(Color32::WHITE),
                    );
                });
                ui.add_space(if compact { 7.0 } else { 12.0 });
                for (group, tools) in [
                    (
                        tr("ORGANIZE"),
                        &[
                            Tool::Merge,
                            Tool::MergeXml,
                            Tool::ImagesPdf,
                            Tool::Mix,
                            Tool::BackPages,
                        ][..],
                    ),
                    (
                        tr("SPLIT"),
                        &[
                            Tool::CustomSplit,
                            Tool::SplitEvery,
                            Tool::SplitAfter,
                            Tool::SplitBookmarks,
                            Tool::SplitSize,
                        ][..],
                    ),
                    (
                        tr("EDIT"),
                        &[Tool::Rotate, Tool::CompressPdf, Tool::CompressImages][..],
                    ),
                ] {
                    ui.add_space(if compact { 2.0 } else { 4.0 });
                    ui.label(
                        RichText::new(group)
                            .size(11.5)
                            .strong()
                            .family(bold_family())
                            .color(nav_muted()),
                    );
                    ui.add_space(3.0);
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        for t in tools {
                            self.nav_item(ui, *t)
                        }
                    });
                    ui.add_space(if compact { 3.0 } else { 6.0 });
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.label(
                        RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                            .size(12.0)
                            .color(nav_muted()),
                    );
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(9., 10.), Sense::hover());
                        ui.painter().circle_filled(r.center(), 3.5, mint());
                        ui.label(
                            RichText::new(tr("Local processing"))
                                .size(12.0)
                                .color(nav_muted()),
                        );
                    });
                    appearance::menu(self, ui);
                    ui.add_space(3.0);
                    ui.painter().line_segment(
                        [
                            ui.cursor().left_top(),
                            ui.cursor().left_top() + vec2(ui.available_width(), 0.0),
                        ],
                        Stroke::new(1.0_f32, nav_active()),
                    );
                });
            });
    }
    fn footer(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("actions")
            .frame(
                Frame::new()
                    .fill(card_color())
                    .stroke(Stroke::new(1.0_f32, border()))
                    .inner_margin(Margin::symmetric(24, 14)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let color = match self.phase {
                        Phase::Ready => muted(),
                        Phase::Running => accent(),
                        Phase::Finished => accent(),
                        Phase::Error => danger(),
                    };
                    if self.busy() {
                        ui.add(egui::Spinner::new().size(17.0).color(accent()));
                    } else {
                        let (r, _) = ui.allocate_exact_size(vec2(12.0, 18.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 4.0, color);
                    }
                    ui.add(
                        egui::Label::new(
                            RichText::new(localize_message(&self.status))
                                .size(13.0)
                                .strong()
                                .family(bold_family())
                                .color(color),
                        )
                        .truncate(),
                    )
                    .on_hover_text(localize_message(&self.status));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ready = !self.busy()
                            && self.tool.count_valid(self.files.len())
                            && (self.tool != Tool::CustomSplit || self.editor.kept_count() > 0)
                            && !self.output.trim().is_empty();
                        if primary(
                            ui,
                            if self.busy() {
                                tr("Processing…")
                            } else {
                                self.tool.info().run
                            },
                            vec2(155., 40.),
                            ready,
                        ) {
                            self.start(ctx)
                        }
                        if secondary(
                            ui,
                            tr("Open output"),
                            vec2(120., 40.),
                            !self.busy() && self.last_folder.is_some(),
                        ) {
                            self.open_folder()
                        }
                    });
                });
            });
    }
    fn queue_card(&mut self, ui: &mut Ui, width: f32, hover_drop: bool) {
        card().show(ui, |ui| {
            ui.set_width(width - 38.0);
            ui.set_min_height(292.0);
            ui.horizontal(|ui| {
                heading(
                    ui,
                    if self.tool == Tool::CompressImages {
                        tr("Images")
                    } else {
                        tr("Documents")
                    },
                );
                ui.label(
                    RichText::new(format!("{}", self.files.len()))
                        .size(12.0)
                        .color(accent())
                        .strong()
                        .family(bold_family()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary(
                        ui,
                        if self.tool.image_input() {
                            tr("+ Add images")
                        } else if self.tool.xml() {
                            tr("+ Add XMLs")
                        } else {
                            tr("+ Add PDFs")
                        },
                        vec2(112., 34.),
                        !self.busy(),
                    ) {
                        self.add_dialog();
                    }
                    if !self.files.is_empty()
                        && secondary(ui, tr("Clear"), vec2(62., 34.), !self.busy())
                    {
                        self.files.clear();
                        self.output.clear();
                    }
                });
            });
            ui.add_space(5.0);
            if self.files.is_empty() {
                let (r, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 196.0), Sense::click());
                let a = animated(
                    ui.ctx(),
                    response.id.with("drop-hover"),
                    hover_drop || response.hovered(),
                    0.15,
                );
                let pressed = press_motion(ui, &response, !self.busy());
                let color = blend(input_bg(), accent_light(), a.max(pressed));
                let stroke = Stroke::new(1.2_f32, blend(border(), accent(), a));
                smooth_fill(ui.painter(), r, R_CARD, color);
                dash_outline(ui.painter(), r, R_CARD, stroke);
                let c = r.center();
                document_icon(
                    ui.painter(),
                    Rect::from_center_size(c - vec2(0., 38.), vec2(46., 46.)),
                    accent_light(),
                    accent(),
                );
                ui.painter().text(
                    c + vec2(0., 2.),
                    Align2::CENTER_CENTER,
                    if self.tool.image_input() {
                        tr("Drop images here")
                    } else if self.tool.xml() {
                        tr("Drop XML files here")
                    } else {
                        tr("Drop PDFs here")
                    },
                    FontId::proportional(18.0),
                    ink(),
                );
                ui.painter().text(
                    c + vec2(0., 26.),
                    Align2::CENTER_CENTER,
                    tr("or click to browse"),
                    FontId::proportional(13.0),
                    muted(),
                );

                if response.clicked() && !self.busy() {
                    self.add_dialog();
                }
            } else {
                caption(
                    ui,
                    if self.tool.compression() {
                        tr("Each file is compressed separately.")
                    } else {
                        tr("Files are processed from top to bottom.")
                    },
                );
                let mut command = None;
                if self.tool == Tool::CompressImages {
                    command = self
                        .gallery
                        .show(ui, &self.files, self.phase == Phase::Running);
                } else {
                    paper_scroll_rows(
                        ui,
                        ScrollArea::vertical()
                            .id_salt("file-queue")
                            .max_height(196.0)
                            .auto_shrink([false, false]),
                        59.0,
                        self.files.len(),
                        |ui, range| {
                            for index in range {
                                let f = &self.files[index];
                                let row_color = if index % 2 == 0 {
                                    stripe()
                                } else {
                                    card_color()
                                };
                                SmoothFrame::new()
                                    .fill(row_color)
                                    .stroke(Stroke::new(1.0_f32, border()))
                                    .corner_radius(R_TILE)
                                    .hover_tint()
                                    .inner_margin(Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!("{:02}", index + 1))
                                                    .color(muted())
                                                    .size(12.0)
                                                    .family(egui::FontFamily::Proportional),
                                            );
                                            let (r, _) = ui.allocate_exact_size(
                                                vec2(34., 38.),
                                                Sense::hover(),
                                            );
                                            document_icon(
                                                ui.painter(),
                                                r,
                                                accent_light(),
                                                accent(),
                                            );
                                            let right = 100.0;
                                            let content =
                                                (ui.available_width() - right - 12.0).max(65.0);
                                            ui.allocate_ui_with_layout(
                                                vec2(content, 38.0),
                                                Layout::top_down(Align::Min),
                                                |ui| {
                                                    ui.spacing_mut().item_spacing.y = 2.0;
                                                    label_trunc(ui, f.name(), ink(), 14.0);
                                                    label_trunc(
                                                        ui,
                                                        format!(
                                                            "{}  ·  {}",
                                                            human_size(f.bytes),
                                                            f.folder()
                                                        ),
                                                        muted(),
                                                        11.0,
                                                    );
                                                },
                                            );
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    #[cfg(test)]
                                                    ui.ctx().data_mut(|d| {
                                                        d.insert_temp(
                                                            egui::Id::new("queue-row"),
                                                            index,
                                                        )
                                                    });
                                                    ui.spacing_mut().item_spacing.x = 3.0;
                                                    if small_icon_button(
                                                        ui,
                                                        0,
                                                        !self.busy(),
                                                        tr("Remove document"),
                                                    ) {
                                                        command = Some((index, 0));
                                                    }
                                                    if small_icon_button(
                                                        ui,
                                                        1,
                                                        !self.busy()
                                                            && index + 1 < self.files.len(),
                                                        tr("Move down"),
                                                    ) {
                                                        command = Some((index, 1));
                                                    }
                                                    if small_icon_button(
                                                        ui,
                                                        -1,
                                                        !self.busy() && index > 0,
                                                        tr("Move up"),
                                                    ) {
                                                        command = Some((index, -1));
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(3.0);
                            }
                        },
                    );
                }
                if let Some((i, dir)) = command {
                    if dir == 0 {
                        self.files.remove(i);
                    } else {
                        self.files.swap(i, (i as i32 + dir) as usize);
                        if self.tool == Tool::Merge {
                            self.auto_sort = false;
                        }
                        if self.tool.xml() {
                            self.xml_auto_sort = false;
                        }
                        if self.tool.images() {
                            self.image_auto_sort = false;
                        }
                    }
                }
                ui.add_space(2.0);
                caption(
                    ui,
                    localize_message(&format!(
                        "{} total",
                        human_size(self.files.iter().map(|f| f.bytes).sum())
                    )),
                );
            }
        });
    }
    fn settings_card(&mut self, ui: &mut Ui, width: f32) {
        let info = self.tool.info();
        card().show(ui,|ui|{
            ui.set_width(width-38.0);ui.set_max_width(width-38.0);ui.set_min_height(292.0);
            if self.tool==Tool::Merge || self.tool.xml() || self.tool.images() || self.tool.compression() {
                ui.spacing_mut().interact_size.y=27.0;
                ui.spacing_mut().item_spacing.y=7.0;
            }
            ui.horizontal(|ui|{
                heading(ui,tr("Settings"));
                ui.with_layout(Layout::right_to_left(Align::Center),|ui|tool_info_popup(ui,self.tool));
            });ui.add_space(7.0);
            ui.add_enabled_ui(!self.busy(),|ui|{
                if !info.first.is_empty(){
                    ui.label(RichText::new(info.first).strong().family(bold_family()).size(13.0));
                    text_field(ui,vec2(ui.available_width(),33.0),TextEdit::singleline(&mut self.first),Margin::symmetric(8,6));
                    ui.add_space(7.0);
                }
                if !info.second.is_empty(){
                    ui.label(RichText::new(info.second).strong().family(bold_family()).size(13.0));
                    if self.tool==Tool::Rotate{
                        ui.horizontal(|ui|{for a in ["90","180","270"]{let checked=self.second==a;if animated_choice(ui,checked,&format!("{a}°")){self.second=a.into();}}});
                    }else{text_field(ui,vec2(ui.available_width(),33.0),TextEdit::singleline(&mut self.second),Margin::symmetric(8,6));}
                    ui.add_space(7.0);
                }
                if self.tool.compression(){
                    ui.label(RichText::new(tr("Compression mode")).strong().family(bold_family()));
                    if self.tool==Tool::CompressPdf {
                        if let Some(i) = option_group(ui, &[tr("Lossless"), tr("Balanced"), tr("Maximum")], self.pdf_compression as usize) {
                            self.pdf_compression = i as _;
                        }
                        match self.pdf_compression{
                            1=>compression_warning(ui,tr("Some image artifacts are possible."),false),
                            2=>compression_warning(ui,tr("High compression: visible artifacts and reduced scanned-text legibility are likely."),true),
                            _=>{}
                        }
                    }else{
                        if let Some(i) = option_group(ui, &[tr("Lossless"), tr("Adjust quality")], usize::from(self.compression_lossy)) {
                            self.compression_lossy = i == 1;
                        }
                        if self.compression_lossy {
                            ui.add_space(5.);
                            let quality=|ui:&mut Ui|{
                                ui.label(RichText::new(tr("Quality")).strong().family(bold_family()));
                                compression_quality_slider(ui,&mut self.compression_quality);
                            };
                            if vietnamese()&&width<320.{ui.vertical(quality);}else{ui.horizontal(quality);}
                            let high=self.compression_quality<=45;
                            let message=if high{tr("High compression: visible artifacts and reduced text legibility are likely.")}else if self.compression_quality<=70{tr("Artifacts may be visible on text and fine lines.")}else{tr("Lossy: image detail may be altered.")};
                            compression_warning(ui,message,high);
                        }
                    }
                    ui.add_space(7.);
                    ui.separator();
                    ui.add_space(3.);
                    animated_check(ui,&mut self.strip_metadata,tr("Strip metadata")).on_hover_text(tr("Remove supported descriptive metadata; keep orientation and color data."));
                    ui.add_space(7.);
                    let opts=ComparisonOptions{pdf:self.tool==Tool::CompressPdf,mode:self.compression_mode(),strip:self.strip_metadata};
                    let preview_enabled=!self.files.is_empty()&&!self.comparison.working();
                    let preview_width=ui.available_width();
                    if secondary(ui,tr("Preview comparison…"),vec2(preview_width,34.),preview_enabled){
                        self.comparison.open_file(&self.files,opts,ui.ctx());
                    }
                }else if self.tool.images(){
                    ui.label(RichText::new(tr("Page size")).strong().family(bold_family()));
                    if let Some(i) = option_group(ui, &["A4", tr("Image size")],
                        usize::from(self.image_size==paperflow::images::PageSize::Image)) {
                        self.image_size = if i == 0 { paperflow::images::PageSize::A4 } else { paperflow::images::PageSize::Image };
                    }
                    ui.add_space(3.);
                    if animated_check(ui,&mut self.image_auto_sort,tr("Sort filenames naturally")).changed() && self.image_auto_sort {self.sort_files();}
                } else if self.tool.xml(){
                    animated_check(ui,&mut self.xml_filenames,tr("Include source filenames"));
                    if animated_check(ui,&mut self.xml_auto_sort,tr("Sort filenames naturally")).changed() && self.xml_auto_sort {self.sort_files();}
                }else if !info.option.is_empty(){animated_check(ui,&mut self.option,info.option);}
                if self.tool==Tool::Merge{
                    animated_check(ui,&mut self.toc,tr("Add table of contents"));
                    animated_check(ui,&mut self.preserve_metadata,tr("Keep metadata & attachments"));
                    if animated_check(ui,&mut self.auto_sort,tr("Sort filenames naturally")).changed() && self.auto_sort {self.sort_files();}
                }
            });
            ui.separator();ui.add_space(5.0);
            let valid=self.tool.count_valid(self.files.len());
            ui.horizontal(|ui|{
                let(r,hit)=ui.allocate_exact_size(vec2(10.,16.),Sense::hover());let a=animated(ui.ctx(),hit.id.with("input-ready"),valid,0.20);ui.painter().circle_filled(r.center(),4.,blend(muted(),accent(),a));
                ui.label(RichText::new(if valid{tr("Input count ready")}else{info.needs}).color(if valid{accent()}else{muted()}).size(12.5));
            });
        });
    }
    fn output_card(&mut self, ui: &mut Ui) {
        let inner_width = (ui.available_width() - 38.).max(1.);
        card().show(ui, |ui| {
            ui.set_width(inner_width);
            ui.horizontal(|ui| {
                heading(ui, tr("Output"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    info_popup(ui, self.tool, true)
                });
            });
            ui.label(
                RichText::new(if self.tool.output_folder() {
                    tr("Destination folder")
                } else {
                    if self.tool.xml() {
                        tr("Save as XML")
                    } else {
                        tr("Save as PDF")
                    }
                })
                .size(13.)
                .color(muted()),
            );
            let avail = ui.available_width();
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!self.busy(), |ui| {
                    text_field(
                        ui,
                        vec2((avail - 116.0).max(100.), 37.0),
                        TextEdit::singleline(&mut self.output).hint_text(
                            if self.tool.output_folder() {
                                tr("Choose an output folder")
                            } else {
                                tr("Choose a new output file")
                            },
                        ),
                        Margin::symmetric(8, 8),
                    );
                    if secondary(ui, tr("Browse…"), vec2(105., 37.), true) {
                        self.output_dialog();
                    }
                });
            });
        });
    }
    fn activity(&mut self, ui: &mut Ui) {
        let inner_width = (ui.available_width() - 38.).max(1.);
        card().show(ui, |ui| {
            ui.set_width(inner_width);
            ui.horizontal(|ui| {
                heading(ui, tr("Activity"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary(
                        ui,
                        if self.activity_open {
                            tr("Hide")
                        } else {
                            tr("Show")
                        },
                        vec2(59., 28.),
                        true,
                    ) {
                        self.activity_open = !self.activity_open
                    }
                    if self.activity_open && !self.logs.is_empty() {
                        if secondary(ui, tr("Copy log"), vec2(82., 28.), true) {
                            ui.ctx().copy_text(
                                self.logs
                                    .iter()
                                    .map(|line| localize_message(line))
                                    .collect::<Vec<_>>()
                                    .join("\n"),
                            );
                        }
                    }
                });
            });
            let activity_motion = animated(
                ui.ctx(),
                ui.id().with("activity-open"),
                self.activity_open,
                0.20,
            );
            if self.activity_open {
                ui.add_space(2.);
                ui.scope(|ui| {
                    ui.multiply_opacity(0.55 + 0.45 * activity_motion);
                    if self.logs.is_empty() {
                        caption(ui, tr("Processing messages and results will appear here."));
                    } else {
                        paper_scroll(
                            ui,
                            ScrollArea::vertical()
                                .id_salt("activity-scroll")
                                .max_height(128.)
                                .stick_to_bottom(true),
                            |ui| {
                                for line in &self.logs {
                                    let color = if line.starts_with("Error:") {
                                        danger()
                                    } else if line.starts_with("Warning:") {
                                        warning_ink()
                                    } else if line.starts_with("Done:") {
                                        accent()
                                    } else {
                                        muted()
                                    };
                                    ui.label(
                                        RichText::new(localize_message(line))
                                            .color(color)
                                            .size(12.5),
                                    );
                                }
                            },
                        );
                        if !self.last_files.is_empty() {
                            ui.add_space(4.0);
                            caption(
                                ui,
                                self.last_files
                                    .iter()
                                    .take(3)
                                    .map(|p| p.file_name().unwrap_or_default().to_string_lossy())
                                    .collect::<Vec<_>>()
                                    .join(", "),
                            );
                        }
                    }
                });
            }
        });
    }
    fn editor_workspace(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(self.tool.info().heading)
                    .strong()
                    .family(bold_family())
                    .size(31.)
                    .color(ink()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if primary(
                    ui,
                    if self.files.is_empty() {
                        tr("Choose PDF")
                    } else {
                        tr("Change PDF")
                    },
                    vec2(115., 34.),
                    !self.busy(),
                ) {
                    self.add_dialog();
                }
                if !self.files.is_empty()
                    && secondary(ui, tr("Clear"), vec2(62., 34.), !self.busy())
                {
                    self.files.clear();
                    self.editor.clear();
                    self.output.clear();
                }
                tool_info_popup(ui, self.tool);
            });
        });
        if let Some(file) = self.files.first() {
            label_trunc(
                ui,
                format!("{}  ·  {}", file.name(), human_size(file.bytes)),
                muted(),
                14.,
            );
        }
        self.editor
            .sync(self.files.first().map(|f| f.path.as_path()), ctx);
        self.editor.poll(ctx);
        if self.tool.split() || self.tool == Tool::Rotate {
            let info = self.tool.info();
            SmoothFrame::new()
                .fill(card_color())
                .stroke(Stroke::new(1_f32, border()))
                .corner_radius(R_TILE)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(info.first)
                                .strong()
                                .family(bold_family())
                                .size(13.),
                        );
                        ui.add_enabled_ui(!self.busy(), |ui| {
                            text_field(
                                ui,
                                vec2(115., 30.),
                                TextEdit::singleline(&mut self.first),
                                Margin::symmetric(8, 5),
                            );
                        });
                        if self.tool == Tool::Rotate {
                            ui.add_enabled_ui(!self.busy(), |ui| {
                                ui.label(RichText::new(tr("Clockwise")).size(12.).color(muted()));
                                for a in ["90", "180", "270"] {
                                    if animated_choice(ui, self.second == a, &format!("{a}°")) {
                                        self.second = a.into();
                                    }
                                }
                            });
                        }
                    });
                });
        }
        if self.tool == Tool::Rotate {
            self.editor
                .configure_rotation(&self.first, self.second.parse().unwrap_or(90), ctx);
        } else {
            self.editor.configure(self.tool, &self.first, ctx);
        }
        let height = (ui.available_height() - 44. - ui.spacing().item_spacing.y).max(1.);
        self.editor.show(ui, self.phase == Phase::Running, height);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if self.tool.split() {
                    tr("Save to")
                } else {
                    tr("Save as")
                })
                .size(13.)
                .color(muted()),
            );
            let avail = ui.available_width();
            ui.add_enabled_ui(!self.busy() && !self.files.is_empty(), |ui| {
                text_field(
                    ui,
                    vec2(
                        (avail - 185. - 2. * ui.spacing().item_spacing.x).max(1.),
                        34.,
                    ),
                    TextEdit::singleline(&mut self.output).hint_text(if self.tool.split() {
                        tr("Choose an output folder")
                    } else {
                        tr("Choose a new output PDF")
                    }),
                    Margin::symmetric(8, 6),
                );
                if secondary(ui, tr("Browse…"), vec2(100., 34.), true) {
                    self.output_dialog();
                }
            });
            if secondary(ui, tr("Activity"), vec2(85., 34.), true) {
                self.editor_activity_open = true;
                self.activity_open = true;
            }
        });
        let log_motion = animated(
            ctx,
            egui::Id::new("activity-window-motion"),
            self.editor_activity_open,
            0.20,
        );
        if self.editor_activity_open {
            let mut close = false;
            egui::Window::new(tr("Processing activity"))
                .id(egui::Id::new("processing-activity-window"))
                .title_bar(false)
                .frame(Frame::NONE)
                .default_width(520.)
                .show(ctx, |ui| {
                    ui.multiply_opacity(0.65 + 0.35 * log_motion);
                    card_shell(R_CARD, Margin::same(12)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            heading(ui, tr("Processing activity"));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if secondary(ui, tr("Close"), vec2(68., 30.), true) {
                                    close = true;
                                }
                            });
                        });
                        self.activity(ui);
                    });
                });
            if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.editor_activity_open = false;
            }
        }
    }
    fn render(&mut self, ctx: &egui::Context) {
        set_night(self.dark);
        set_accent(self.accent);
        set_vietnamese(self.vietnamese);
        if ctx.style().visuals.dark_mode != self.dark
            || ctx.style().visuals.selection.stroke.color != accent()
        {
            apply_theme(ctx, self.dark);
        }
        self.poll();
        self.comparison.poll(ctx);
        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
        if self.busy() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.status = "Wait until processing finishes".into();
        }
        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect::<Vec<_>>()
        });
        if !dropped.is_empty() && !self.comparison.open {
            self.add_paths(dropped);
        }
        let hover_drop = ctx.input(|i| !i.raw.hovered_files.is_empty());
        self.sidebar(ctx);
        let now = ctx.input(|i| i.time);
        if self.tool != self.presented_tool {
            self.presented_tool = self.tool;
            self.tool_motion_started = now;
        }
        let t = if ctx.style().animation_time <= 0. {
            1.
        } else {
            ((now - self.tool_motion_started) / 0.235).clamp(0., 1.) as f32
        };
        if t < 1. {
            ctx.request_repaint();
        }
        let workspace_opacity = 0.87 + 0.13 * ui_motion::page_curve(t);
        self.footer(ctx);
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(bg())
                    .inner_margin(Margin::symmetric(24, 20)),
            )
            .show(ctx, |ui| {
                ui.multiply_opacity(workspace_opacity);
                if self.tool.editor() {
                    self.editor_workspace(ui, ctx);
                    return;
                }
                paper_scroll(
                    ui,
                    ScrollArea::vertical()
                        .id_salt("workspace-scroll")
                        .auto_shrink([false, false]),
                    |ui| {
                        let i = self.tool.info();
                        ui.label(
                            RichText::new(i.heading)
                                .strong()
                                .family(bold_family())
                                .size(31.0)
                                .color(ink()),
                        );
                        ui.add_space(9.);
                        let w = ui.available_width();
                        if w >= 760.0 {
                            let right = (w * 0.40 - 6.).max(if vietnamese() { 360. } else { 330. });
                            let left = w - right - 12.;
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                ui.allocate_ui_with_layout(
                                    vec2(left, 0.),
                                    Layout::top_down(Align::Min),
                                    |ui| self.queue_card(ui, left, hover_drop),
                                );
                                ui.allocate_ui_with_layout(
                                    vec2(right, 0.),
                                    Layout::top_down(Align::Min),
                                    |ui| self.settings_card(ui, right),
                                );
                            });
                        } else {
                            self.queue_card(ui, w, hover_drop);
                            ui.add_space(9.);
                            self.settings_card(ui, w);
                        }
                        ui.add_space(10.);
                        self.output_card(ui);
                        ui.add_space(10.);
                        self.activity(ui);
                        ui.add_space(6.);
                    },
                );
            });
        if self.tool.compression() {
            self.comparison.show(
                ctx,
                &self.files,
                self.tool == Tool::CompressPdf,
                &mut self.pdf_compression,
                &mut self.compression_lossy,
                &mut self.compression_quality,
                &mut self.strip_metadata,
            );
        }
    }
}

#[cfg(windows)]
impl eframe::App for Paperflow {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.render(ctx);
    }
}

#[cfg(windows)]
fn app_icon() -> egui::IconData {
    let im = image::load_from_memory(include_bytes!("../../assets/paperflow-window-icon.png"))
        .expect("embedded icon")
        .to_rgba8();
    let (width, height) = im.dimensions();
    egui::IconData {
        rgba: im.into_raw(),
        width,
        height,
    }
}

#[cfg(windows)]
fn theme_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Paper").join("theme.txt"))
}
#[cfg(windows)]
fn read_preference(name: &str) -> Option<String> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    std::fs::read_to_string(root.join("Paper").join(name))
        .or_else(|_| std::fs::read_to_string(root.join("Paperflow").join(name)))
        .ok()
}
#[cfg(windows)]
fn save_theme(dark: bool) {
    if let Some(path) = theme_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, if dark { "dark" } else { "light" });
    }
}
#[cfg(windows)]
fn save_language(vi: bool) {
    if let Some(path) = theme_path().map(|p| p.with_file_name("language.txt")) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, if vi { "vi" } else { "en" });
    }
}
#[cfg(windows)]
fn save_accent(value: Accent) {
    if let Some(path) = theme_path().map(|p| p.with_file_name("accent.txt")) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, value.name());
    }
}
#[cfg(windows)]
fn main() {
    #[link(name = "shell32")]
    extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(id: *const u16) -> i32;
    }
    let id: Vec<u16> = "Paper.DocumentWorkbench"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    // A distinct shell identity prevents old Paperflow shortcut icon grouping.
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180., 790.])
            .with_min_inner_size([930., 650.])
            .with_icon(app_icon()),
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };
    let result = eframe::run_native(
        "Paper",
        options,
        Box::new(|cc| {
            style(&cc.egui_ctx);
            let mut app = Paperflow::new();
            app.dark = read_preference("theme.txt").is_some_and(|s| s.trim() == "dark");
            app.vietnamese = read_preference("language.txt").is_some_and(|s| s.trim() == "vi");
            app.accent = read_preference("accent.txt")
                .map(|s| Accent::parse(&s))
                .unwrap_or_default();
            set_accent(app.accent);
            set_vietnamese(app.vietnamese);
            apply_theme(&cc.egui_ctx, app.dark);
            app.add_paths(std::env::args_os().skip(1).map(PathBuf::from));
            Ok(Box::new(app))
        }),
    );
    if let Err(error) = result {
        rfd::MessageDialog::new()
            .set_title("Paper could not start")
            .set_description(format!(
                "{error}\n\nThe interface requires a working Windows OpenGL graphics driver."
            ))
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}

// Linux-only software rendering of the actual egui layout. This supplies a
// reproducible screenshot even in build environments without a window server.
#[cfg(not(windows))]
#[path = "paperflow/preview.rs"]
mod preview;
#[cfg(not(windows))]
fn main() {
    if let Err(e) = preview::main() {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
}
