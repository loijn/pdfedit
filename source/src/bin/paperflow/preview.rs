use super::*;
use egui::epaint::{ClippedPrimitive, ImageData, Primitive};
use image::{Rgba, RgbaImage};
use std::collections::HashMap;

struct Texture {
    size: [usize; 2],
    pixels: Vec<Color32>,
}
fn apply_textures(textures: &mut HashMap<egui::TextureId, Texture>, delta: &egui::TexturesDelta) {
    for (id, d) in &delta.set {
        let size = d.image.size();
        let pixels = match &d.image {
            ImageData::Color(im) => im.pixels.clone(),
            ImageData::Font(im) => im.srgba_pixels(None).collect(),
        };
        if let Some([x, y]) = d.pos {
            if let Some(t) = textures.get_mut(id) {
                for row in 0..size[1] {
                    let dst = (y + row) * t.size[0] + x;
                    let src = row * size[0];
                    t.pixels[dst..dst + size[0]].copy_from_slice(&pixels[src..src + size[0]]);
                }
            }
        } else {
            textures.insert(*id, Texture { size, pixels });
        }
    }
}
fn edge(a: egui::Pos2, b: egui::Pos2, c: egui::Pos2) -> f32 {
    (c.x - a.x) * (b.y - a.y) - (c.y - a.y) * (b.x - a.x)
}
fn draw(
    image: &mut RgbaImage,
    primitives: Vec<ClippedPrimitive>,
    textures: &HashMap<egui::TextureId, Texture>,
    scale: f32,
) {
    for primitive in primitives {
        let Primitive::Mesh(mesh) = primitive.primitive else {
            continue;
        };
        let Some(tex) = textures.get(&mesh.texture_id) else {
            continue;
        };
        let clip = primitive.clip_rect;
        for inds in mesh.indices.chunks_exact(3) {
            let vs = [
                mesh.vertices[inds[0] as usize],
                mesh.vertices[inds[1] as usize],
                mesh.vertices[inds[2] as usize],
            ];
            let [a, b, c] = vs.map(|v| v.pos);
            let area = edge(a, b, c);
            if area.abs() < 1e-8 {
                continue;
            }
            let minx = ((a.x.min(b.x).min(c.x).max(clip.min.x) * scale)
                .floor()
                .max(0.0)) as u32;
            let miny = ((a.y.min(b.y).min(c.y).max(clip.min.y) * scale)
                .floor()
                .max(0.0)) as u32;
            let maxx = ((a.x.max(b.x).max(c.x).min(clip.max.x) * scale)
                .ceil()
                .max(0.0) as u32)
                .min(image.width());
            let maxy = ((a.y.max(b.y).max(c.y).min(clip.max.y) * scale)
                .ceil()
                .max(0.0) as u32)
                .min(image.height());
            for y in miny..maxy {
                for x in minx..maxx {
                    let p = pos2((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
                    if !clip.contains(p) {
                        continue;
                    }
                    let u = edge(b, c, p) / area;
                    let v = edge(c, a, p) / area;
                    let w = 1.0 - u - v;
                    if u < -0.00001 || v < -0.00001 || w < -0.00001 {
                        continue;
                    }
                    let uv =
                        vs[0].uv.to_vec2() * u + vs[1].uv.to_vec2() * v + vs[2].uv.to_vec2() * w;
                    let tx =
                        ((uv.x * tex.size[0] as f32).floor().max(0.) as usize).min(tex.size[0] - 1);
                    let ty =
                        ((uv.y * tex.size[1] as f32).floor().max(0.) as usize).min(tex.size[1] - 1);
                    let t = tex.pixels[ty * tex.size[0] + tx].to_array();
                    let colors = vs.map(|v| v.color.to_array());
                    let mut src = [0.0; 4];
                    for k in 0..4 {
                        src[k] = (colors[0][k] as f32 * u
                            + colors[1][k] as f32 * v
                            + colors[2][k] as f32 * w)
                            * (t[k] as f32 / 255.0);
                    }
                    let dst = image.get_pixel_mut(x, y);
                    let a = src[3] / 255.0;
                    for k in 0..3 {
                        dst.0[k] = (src[k] + dst.0[k] as f32 * (1.0 - a))
                            .round()
                            .clamp(0.0, 255.0) as u8;
                    }
                    dst.0[3] = 255;
                }
            }
        }
    }
}
fn screenshot(
    path: &Path,
    mut app: Paperflow,
    width: u32,
    height: u32,
    menu: bool,
    focus: bool,
    idle: bool,
) -> Result<()> {
    let ctx = egui::Context::default();
    style(&ctx);
    ctx.set_pixels_per_point(1.0);
    if menu {
        ctx.memory_mut(|m| m.open_popup(egui::Id::new(appearance::MENU_ID)));
    }
    if app.comparison.open && app.tool.compression() && !app.files.is_empty() {
        let opts = ComparisonOptions {
            pdf: app.tool == Tool::CompressPdf,
            mode: app.compression_mode(),
            strip: app.strip_metadata,
        };
        app.comparison
            .mock_prepare(app.files[0].path.clone(), opts, &ctx)?;
    }
    let mut pending_textures = None;
    if app.tool.editor() {
        if let Some(f) = app.files.first() {
            let path = f.path.clone();
            let r = paperflow::preview_pdf::Renderer::open(&path)?;
            app.editor
                .set_mock_first(&path, r.count()?, r.render(0, 400)?, &ctx);
            let layout_input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0., 0.),
                    vec2(width as f32, height as f32),
                )),
                max_texture_side: Some(8192),
                time: Some(0.),
                ..Default::default()
            };
            let initial = ctx.run(layout_input, |c| app.render(c));
            // Preserve the font atlas emitted in this initial pass for the
            // software screenshot renderer.
            let target = app.editor.mock_render_target();
            app.editor
                .set_mock_first(&path, r.count()?, r.render(0, target)?, &ctx);
            let second = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        pos2(0., 0.),
                        vec2(width as f32, height as f32),
                    )),
                    max_texture_side: Some(8192),
                    time: Some(0.017),
                    ..Default::default()
                },
                |c| app.render(c),
            );
            app.editor.mock_render_detail(&r, &ctx)?;
            let mut delta = initial.textures_delta;
            delta.append(second.textures_delta);
            pending_textures = Some(delta);
        }
    }
    let mut textures = HashMap::new();
    if let Some(delta) = pending_textures {
        apply_textures(&mut textures, &delta);
    }
    let mut final_output = None;
    for i in 0..if idle {
        100
    } else if app.tool == Tool::CompressImages && !app.comparison.open {
        80
    } else {
        24
    } {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                pos2(0., 0.),
                vec2(width as f32, height as f32),
            )),
            time: Some((i + 3) as f64 / 60.0),
            max_texture_side: Some(8192),
            ..Default::default()
        };
        let output = ctx.run(raw, |c| app.render(c));
        if focus && i == 3 {
            if let Some((_, _, id)) =
                ctx.data(|d| d.get_temp::<(Rect, Rect, egui::Id)>(egui::Id::new("last-text-field")))
            {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
        apply_textures(&mut textures, &output.textures_delta);
        final_output = Some(output);
        if app.comparison.open {
            std::thread::sleep(Duration::from_millis(20));
        }
        if app.tool == Tool::CompressImages && app.gallery.working() {
            std::thread::sleep(Duration::from_millis(65));
        }
    }
    let output = final_output.unwrap();
    let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
    let mut image = RgbaImage::from_pixel(width, height, Rgba([242, 246, 247, 255]));
    draw(&mut image, primitives, &textures, 1.);
    image.save(path)?;
    println!("Rendered {}", path.display());
    Ok(())
}
pub(super) fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() < 2 {
        println!("Linux build: render the Windows GUI layout with paper <preview.png> [empty|merge|split|xml|images|editor] [width] [height]");
        return Ok(());
    }
    let mut app = Paperflow::new();
    app.dark = args.iter().any(|s| s == "--dark");
    app.vietnamese = args.iter().any(|s| s == "--vi");
    if let Some(name) = args.iter().find_map(|s| s.strip_prefix("--accent=")) {
        app.accent = Accent::parse(name);
    }
    let mode = args.get(2).map(String::as_str).unwrap_or("merge");
    if matches!(
        mode,
        "editor" | "every" | "after" | "bookmarks" | "size" | "rotate"
    ) {
        app.select_tool(match mode {
            "every" => Tool::SplitEvery,
            "after" => Tool::SplitAfter,
            "bookmarks" => Tool::SplitBookmarks,
            "size" => Tool::SplitSize,
            "rotate" => Tool::Rotate,
            _ => Tool::CustomSplit,
        });
        if mode == "every" {
            app.first = "3".into();
        }

        let path = PathBuf::from(args.get(5).context("Editor preview requires a PDF path")?);
        app.add_paths([path]);
        if let Some(zoom) = args.get(6).filter(|s| s.as_str() != "--dark") {
            app.editor.mock_zoom(zoom);
        }
        app.output = if app.tool.split() {
            r"C:\Documents\PDF parts"
        } else {
            r"C:\Documents\Selected pages.pdf"
        }
        .into();
    } else if matches!(
        mode,
        "compress-pdf"
            | "compress-pdf-max"
            | "compress-images"
            | "compress-high"
            | "compare-pdf"
            | "compare-image"
            | "gallery"
    ) {
        app.select_tool(
            if mode == "compress-images"
                || mode == "compress-high"
                || mode == "compare-image"
                || mode == "gallery"
            {
                Tool::CompressImages
            } else {
                Tool::CompressPdf
            },
        );
        let names = if app.tool.image_input() {
            ["1.png", "2.jpg", "3.bmp"]
        } else {
            ["invoice1.pdf", "invoice2.pdf", "invoice3.pdf"]
        };
        app.files = names
            .into_iter()
            .enumerate()
            .map(|(i, name)| FileEntry {
                path: PathBuf::from(format!("Documents/{name}")),
                bytes: (i + 1) as u64 * 1036200,
            })
            .collect();
        app.output = r"C:\Documents\Compressed".into();
        if mode == "compress-pdf-max" {
            app.pdf_compression = 2;
        }
        if mode == "compress-high" {
            app.compression_lossy = true;
            app.compression_quality = 30;
        }
        app.strip_metadata = true;
        if mode == "gallery" {
            app.files.clear();
            let paths = args
                .iter()
                .skip(5)
                .filter(|p| !p.starts_with("--"))
                .map(PathBuf::from)
                .collect::<Vec<_>>();
            app.add_paths(paths);
        }
        if mode.starts_with("compare-") {
            let path = PathBuf::from(args.get(5).context("Comparison requires source path")?);
            app.files = vec![FileEntry {
                bytes: std::fs::metadata(&path)?.len(),
                path,
            }];
            app.comparison.open = true;
            if mode == "compare-image" {
                app.compression_lossy = true;
                app.compression_quality = 35;
            } else {
                app.pdf_compression = 1;
            }
        }
    } else if mode == "images" {
        app.select_tool(Tool::ImagesPdf);
        app.files = vec![
            FileEntry {
                path: "Documents/1.jpg".into(),
                bytes: 923200,
            },
            FileEntry {
                path: "Documents/2.png".into(),
                bytes: 813600,
            },
            FileEntry {
                path: "Documents/10.tiff".into(),
                bytes: 2212000,
            },
        ];
        app.output = r"C:\Documents\combined.pdf".into();
    } else if mode == "xml" {
        app.select_tool(Tool::MergeXml);
        app.files = vec![
            FileEntry {
                path: "Documents/1.xml".into(),
                bytes: 9232,
            },
            FileEntry {
                path: "Documents/2.xml".into(),
                bytes: 8158,
            },
            FileEntry {
                path: "Documents/10.xml".into(),
                bytes: 12028,
            },
        ];
        app.output = r"C:\Documents\combined.xml".into();
    } else if mode != "empty" {
        app.files = vec![
            FileEntry {
                path: PathBuf::from(r"C:\Documents\Annual report.pdf"),
                bytes: 6_525_000,
            },
            FileEntry {
                path: PathBuf::from(r"C:\Documents\Financial appendix.pdf"),
                bytes: 2_730_000,
            },
            FileEntry {
                path: PathBuf::from(r"C:\Documents\Supporting documents.pdf"),
                bytes: 4_135_000,
            },
        ];
        // Linux parses Windows backslashes as literal characters, so preview
        // uses platform-independent sample paths and the same display code.
        for (entry, name) in app.files.iter_mut().zip([
            "Annual report.pdf",
            "Financial appendix.pdf",
            "Supporting documents.pdf",
        ]) {
            entry.path = PathBuf::from(format!("Documents/{name}"));
        }
        app.output = r"C:\Documents\Combined report.pdf".into();
        if mode == "split" {
            app.files.truncate(1);
            app.select_tool(Tool::SplitSize);
            app.output = r"C:\Documents\PDF parts".into();
            app.first = "10".into();
        }
    }
    if app.comparison.open {
        if let Some(zoom) = args.iter().find_map(|s| {
            s.strip_prefix("--zoom=")
                .and_then(|z| z.parse::<f32>().ok())
        }) {
            app.comparison.mock_zoom(zoom / 100.);
        }
    }
    if args.iter().any(|s| s == "--empty-output") {
        app.output.clear();
    }
    let width = args.get(3).map(|s| s.parse()).transpose()?.unwrap_or(1180);
    let height = args.get(4).map(|s| s.parse()).transpose()?.unwrap_or(790);
    screenshot(
        Path::new(&args[1]),
        app,
        width,
        height,
        args.iter().any(|s| s == "--appearance"),
        args.iter().any(|s| s == "--focus-output"),
        args.iter().any(|s| s == "--idle"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(app: &mut Paperflow, ctx: &egui::Context, events: Vec<egui::Event>, time: f64) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1180., 790.))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |c| app.render(c));
    }
    fn click(app: &mut Paperflow, ctx: &egui::Context, p: egui::Pos2, t: f64) {
        frame(
            app,
            ctx,
            vec![
                egui::Event::PointerMoved(p),
                egui::Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            t,
        );
        frame(
            app,
            ctx,
            vec![egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            t + 0.016,
        );
    }
    fn click_control(app: &mut Paperflow, ctx: &egui::Context, key: impl std::hash::Hash, t: f64) {
        let rect = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new(key)))
            .expect("control rectangle");
        click(app, ctx, rect.center(), t);
    }
    #[test]
    fn appearance_hover_highlights_and_menu_animates_closed() {
        let ctx = egui::Context::default();
        style(&ctx);
        let mut app = Paperflow::new();
        let id = egui::Id::new(appearance::MENU_ID);
        let progress = || {
            ctx.data(|d| d.get_temp::<f32>(id.with("animation")))
                .unwrap()
        };
        frame(&mut app, &ctx, vec![], 0.);
        let rect = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new("appearance-button")))
            .unwrap();
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(rect.center())],
            0.016,
        );
        assert_eq!(progress(), 0.);
        for i in 0..12 {
            frame(&mut app, &ctx, vec![], 0.025 + i as f64 * 0.016);
        }
        let highlight = || {
            ctx.data(|d| d.get_temp::<f32>(id.with("highlight")))
                .unwrap()
        };
        assert!(highlight() > 0.7);
        assert!(!ctx.memory(|m| m.is_popup_open(id)));
        // Pointer hover is visual only.
        open_appearance(&mut app, &ctx, 0.25);
        for i in 0..20 {
            frame(&mut app, &ctx, vec![], 0.35 + i as f64 * 0.016);
        }
        assert!(progress() > 0.99);
        click(&mut app, &ctx, rect.center(), 0.75);
        assert!(!ctx.memory(|m| m.is_popup_open(id)));
        assert!(progress() > 0.);
        frame(&mut app, &ctx, vec![], 0.81);
        assert!(progress() > 0. && progress() < 1.);
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(pos2(450., 100.))],
            0.85,
        );
        for i in 0..30 {
            frame(&mut app, &ctx, vec![], 0.86 + i as f64 * 0.016);
        }
        assert_eq!(progress(), 0.);
        assert_eq!(highlight(), 0.);
    }
    fn appearance_click(app: &mut Paperflow, ctx: &egui::Context, key: &'static str, t: f64) {
        let rect = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new(key)))
            .expect(key);
        click(app, ctx, rect.center(), t);
        frame(app, ctx, vec![], t + 0.05);
        frame(app, ctx, vec![], t + 0.08);
    }
    fn open_appearance(app: &mut Paperflow, ctx: &egui::Context, t: f64) {
        appearance_click(app, ctx, "appearance-button", t);
        assert!(ctx.memory(|m| m.is_popup_open(egui::Id::new(appearance::MENU_ID))));
    }
    #[test]
    fn comparison_ctrl_wheel_zoom_and_pan_on_both_panes() {
        let dir = tempfile::tempdir().unwrap();
        let input_image = dir.path().join("zoom.png");
        image::RgbImage::from_fn(720, 720, |x, y| {
            image::Rgb([(x % 255) as u8, (y % 255) as u8, 80])
        })
        .save(&input_image)
        .unwrap();
        let input_pdf = dir.path().join("zoom.pdf");
        let mut pdf = lopdf::Document::with_version("1.7");
        let pages = pdf.new_object_id();
        let page = pdf.add_object(lopdf::dictionary! {"Type"=>"Page","Parent"=>pages,"MediaBox"=>lopdf::Object::Array(vec![0.into(),0.into(),300.into(),300.into()]),"Resources"=>lopdf::dictionary!{}});
        pdf.objects.insert(pages,lopdf::Object::Dictionary(lopdf::dictionary!{"Type"=>"Pages","Kids"=>lopdf::Object::Array(vec![lopdf::Object::Reference(page)]),"Count"=>1}));
        let catalog = pdf.add_object(lopdf::dictionary! {"Type"=>"Catalog","Pages"=>pages});
        pdf.trailer.set("Root", catalog);
        pdf.save(&input_pdf).unwrap();
        let wheel = |delta: f32, ctrl: bool| egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0., delta),
            modifiers: if ctrl {
                egui::Modifiers::CTRL
            } else {
                egui::Modifiers::NONE
            },
        };
        for (source, tool) in [
            (input_image, Tool::CompressImages),
            (input_pdf, Tool::CompressPdf),
        ] {
            let ctx = egui::Context::default();
            style(&ctx);
            let mut app = Paperflow::new();
            app.select_tool(tool);
            app.add_paths([source.clone()]);
            let opts = ComparisonOptions {
                pdf: tool == Tool::CompressPdf,
                mode: paperflow::compress::Mode::Lossless,
                strip: false,
            };
            app.comparison.mock_prepare(source, opts, &ctx).unwrap();
            let mut t = 0.;
            for _ in 0..6 {
                frame(&mut app, &ctx, vec![], t);
                t += 0.02;
            }
            let (views, start, z, _) = app.comparison.test_geometry();
            assert_eq!(z, 1.);
            let mut settle = |app: &mut Paperflow, events: Vec<egui::Event>| {
                frame(app, &ctx, events, t);
                t += 0.02;
                for _ in 0..25 {
                    frame(app, &ctx, vec![], t);
                    t += 0.02;
                }
            };
            let pointer = views[0].center() + vec2(15., -15.);
            let uv = (pointer - start[0].min) / start[0].size();
            settle(
                &mut app,
                vec![egui::Event::PointerMoved(pointer), wheel(180., true)],
            );
            let (_, zoomed, z, _) = app.comparison.test_geometry();
            assert!(z > 1.3, "Ctrl-wheel must zoom");
            assert!((uv - (pointer - zoomed[0].min) / zoomed[0].size()).length() < 0.035);
            assert!((zoomed[0].size() - zoomed[1].size()).length() < 0.01);
            let pointer2 = views[1].center();
            settle(
                &mut app,
                vec![egui::Event::PointerMoved(pointer2), wheel(100., true)],
            );
            let (_, second, z2, focus) = app.comparison.test_geometry();
            assert!(z2 > z);
            assert!((second[0].size() - second[1].size()).length() < 0.01);
            settle(&mut app, vec![wheel(-80., false)]);
            let (_, _, z3, panned) = app.comparison.test_geometry();
            assert_eq!(z3, z2);
            assert!(panned.y > focus.y + 0.01, "Normal wheel pans");
            settle(&mut app, vec![wheel(-180., true)]);
            let (_, _, z4, _) = app.comparison.test_geometry();
            assert!(z4 < z3);
            settle(
                &mut app,
                vec![egui::Event::PointerMoved(pos2(6., 6.)), wheel(200., true)],
            );
            assert_eq!(
                app.comparison.test_geometry().2,
                z4,
                "Outside comparison must not zoom"
            );
        }
    }
    #[test]
    fn compression_controls_open_info_and_comparison() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("test.png");
        image::RgbImage::from_pixel(80, 100, image::Rgb([15, 110, 98]))
            .save(&source)
            .unwrap();
        let ctx = egui::Context::default();
        style(&ctx);
        let mut app = Paperflow::new();
        app.select_tool(Tool::CompressImages);
        app.add_paths([source.clone()]);
        app.output = dir.path().display().to_string();
        frame(&mut app, &ctx, vec![], 0.);
        frame(&mut app, &ctx, vec![], 0.1);
        assert!(!app.strip_metadata);
        click_control(&mut app, &ctx, ("info-control", false), 0.2);
        assert!(ctx.memory(|m| m.any_popup_open()));
        click(&mut app, &ctx, pos2(350., 80.), 0.4);
        assert!(!ctx.memory(|m| m.any_popup_open()));
        frame(&mut app, &ctx, vec![], 0.5);
        frame(&mut app, &ctx, vec![], 0.55);
        let strip = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new(("test-control", "Strip metadata"))))
            .unwrap();
        click(&mut app, &ctx, strip.center(), 0.6);
        assert!(app.strip_metadata);
        assert!(matches!(
            app.job().unwrap().operation,
            Operation::CompressImages {
                strip_metadata: true,
                ..
            }
        ));
        let preview = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new(("test-control", "Preview comparison…"))))
            .unwrap();
        click(&mut app, &ctx, preview.center(), 0.8);
        assert!(app.comparison.open, "preview button should open modal");
        for i in 0..100 {
            frame(&mut app, &ctx, vec![], 1.0 + i as f64 * 0.02);
            if !app.comparison.working() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!app.comparison.working());
        assert!(app.comparison.open);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        assert!(app.comparison.test_has_pair());
        app.comparison.close();
        assert!(!app.comparison.open);
    }
    #[test]
    fn vietnamese_switch_and_gallery_keep_queue() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("ảnh 1.png");
        let b = dir.path().join("ảnh 2.png");
        image::RgbImage::from_pixel(230, 140, image::Rgb([20, 100, 140]))
            .save(&a)
            .unwrap();
        image::RgbImage::from_pixel(140, 230, image::Rgb([140, 100, 20]))
            .save(&b)
            .unwrap();
        let ctx = egui::Context::default();
        style(&ctx);
        let mut app = Paperflow::new();
        app.select_tool(Tool::CompressImages);
        app.add_paths([a.clone(), b.clone()]);
        frame(&mut app, &ctx, vec![], 0.);
        open_appearance(&mut app, &ctx, 0.1);
        appearance_click(&mut app, &ctx, "Tiếng Việt", 0.22);
        assert!(app.vietnamese);
        assert_eq!(Tool::CompressImages.info().heading, "Nén ảnh");
        for i in 0..100 {
            frame(&mut app, &ctx, vec![], 0.3 + i as f64 * 0.02);
            if app.gallery.test_loaded() == 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(app.gallery.test_loaded(), 2);
        assert_eq!(app.job().unwrap().files, vec![a, b]);
        appearance_click(&mut app, &ctx, "English", 2.6);
        click(&mut app, &ctx, pos2(400., 80.), 2.8);
        frame(&mut app, &ctx, vec![], 2.9);
        assert!(!app.vietnamese);
        assert_eq!(Tool::CompressImages.info().heading, "Compress images");
        app.select_tool(Tool::MergeXml);
        frame(&mut app, &ctx, vec![], 3.);
        click_control(&mut app, &ctx, ("info-control", false), 3.15);
        assert!(ctx.memory(|m| m.any_popup_open()));
    }
    #[test]
    fn dark_mode_and_pdf_preset_controls() {
        let ctx = egui::Context::default();
        style(&ctx);
        let mut app = Paperflow::new();
        frame(&mut app, &ctx, vec![], 0.0);
        assert!(!ctx.style().visuals.dark_mode);
        open_appearance(&mut app, &ctx, 0.1);
        appearance_click(&mut app, &ctx, "Dark mode", 0.22);
        appearance_click(&mut app, &ctx, "Violet", 0.36);
        assert_eq!(app.accent, Accent::Violet);
        assert_eq!(
            ctx.style().visuals.selection.stroke.color,
            Accent::Violet.colors().1
        );
        assert_eq!(Accent::parse("violet"), Accent::Violet);
        assert_eq!(Accent::parse("bad"), Accent::Teal);
        click(&mut app, &ctx, pos2(400., 80.), 0.5);
        assert!(!ctx.memory(|m| m.any_popup_open()));
        assert!(app.dark && ctx.style().visuals.dark_mode);
        assert_ne!(card_color(), Color32::WHITE);
        app.select_tool(Tool::CompressPdf);
        app.pdf_compression = 2;
        assert_eq!(
            app.compression_mode(),
            paperflow::compress::Mode::Quality(45)
        );
        app.select_tool(Tool::CompressImages);
        assert_eq!(app.compression_mode(), paperflow::compress::Mode::Lossless);
        // Keep tests isolated even when the harness reuses a UI thread.
        set_night(false);
    }
    #[test]
    fn xml_tool_keeps_independent_queue_and_correct_job() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.pdf");
        let a = dir.path().join("10.xml");
        let b = dir.path().join("2.xml");
        std::fs::write(&p, b"test").unwrap();
        std::fs::write(&a, b"<invoice/>").unwrap();
        std::fs::write(&b, b"<invoice/>").unwrap();
        let mut app = Paperflow::new();
        app.add_paths([p.clone()]);
        assert_eq!(app.files.len(), 1);
        app.select_tool(Tool::MergeXml);
        assert!(app.files.is_empty());
        app.add_paths([a.clone(), p, b.clone()]);
        assert_eq!(app.files.len(), 2);
        assert_eq!(app.files[0].path, b);
        assert!(app.output.ends_with(".xml"));
        let job = app.job().unwrap();
        assert!(matches!(
            job.operation,
            Operation::MergeXml {
                include_filenames: true
            }
        ));
        assert_eq!(job.files, vec![b, a]);
        app.select_tool(Tool::Merge);
        assert_eq!(app.files.len(), 1);
        app.select_tool(Tool::MergeXml);
        assert_eq!(app.files.len(), 2);
    }
    #[test]
    fn visual_page_selection_click_updates_extraction_job() {
        let ctx = egui::Context::default();
        style(&ctx);
        let mut app = Paperflow::new();
        for i in 0..4 {
            frame(&mut app, &ctx, vec![], i as f64 * 0.016);
        }
        click(&mut app, &ctx, pos2(96., 335.), 0.07);
        assert_eq!(
            app.tool,
            Tool::CustomSplit,
            "Custom split should be selectable within the Split section"
        );
        app.files = vec![FileEntry {
            path: "sample.pdf".into(),
            bytes: 1200,
        }];
        app.output = "kept.pdf".into();
        let im = image::RgbaImage::from_pixel(80, 120, image::Rgba([255, 255, 255, 255]));
        app.editor.set_mock(
            Path::new("sample.pdf"),
            vec![im.clone(), im.clone(), im],
            &ctx,
        );
        for i in 0..4 {
            frame(&mut app, &ctx, vec![], 0.1 + i as f64 * 0.016);
        }
        assert_eq!(app.editor.kept_count(), 2);
        // Selecting a preview must not change the saved-page selection.
        let list = app.editor.list_clip().unwrap();
        let row = |i: usize| list.top() + 19. + 44. * i as f32;
        click(&mut app, &ctx, pos2(list.center().x, row(1)), 0.2);
        assert_eq!(app.editor.selected(), 1);
        assert_eq!(app.editor.kept_count(), 2);
        // Checkboxes alone determine what the extraction job keeps.
        click(&mut app, &ctx, pos2(list.left() + 18., row(0)), 0.3);
        assert_eq!(app.editor.selected(), 1);
        assert_eq!(app.editor.kept_count(), 1);
        assert!(matches!(app.job().unwrap().operation,Operation::Extract{pages} if pages=="2"));
        click(&mut app, &ctx, pos2(309., 120.), 0.4);
        assert_eq!(app.editor.selected(), 2);
        click(&mut app, &ctx, pos2(list.left() + 18., row(2)), 0.5);
        assert!(matches!(app.job().unwrap().operation,Operation::Extract{pages} if pages=="2-3"));
        click(&mut app, &ctx, pos2(1034., 208.), 0.6);
        assert_eq!(app.editor.kept_count(), 0);
        assert!(app.job().is_err());
        click(&mut app, &ctx, pos2(1113., 208.), 0.7);
        assert!(matches!(app.job().unwrap().operation,Operation::Extract{pages} if pages=="1-3"));
    }
    #[test]
    fn zoomed_preview_stays_inside_viewport_when_scrolling_and_resizing() {
        for landscape in [false, true] {
            let ctx = egui::Context::default();
            style(&ctx);
            let mut app = Paperflow::new();
            app.select_tool(Tool::CustomSplit);
            app.files = vec![FileEntry {
                path: "clip-test.pdf".into(),
                bytes: 5000,
            }];
            app.output = "kept.pdf".into();
            let (w, h) = if landscape { (130, 80) } else { (80, 130) };
            let im = image::RgbaImage::from_pixel(w, h, image::Rgba([255, 255, 255, 255]));
            app.editor
                .set_mock(Path::new("clip-test.pdf"), vec![im; 56], &ctx);
            let mut time = 0.;
            for zoom in ["page", "width", "150", "200"] {
                app.editor.mock_zoom(zoom);
                // Logical window dimensions, including the minimum supported size.
                for (size, dpi) in [
                    (vec2(1180., 790.), 1.),
                    (vec2(930., 650.), 1.5),
                    (vec2(1400., 910.), 1.25),
                ] {
                    for step in 0..8 {
                        time += 0.033;
                        let screen = Rect::from_min_size(pos2(0., 0.), size);
                        let mut events = vec![];
                        if step == 3 && zoom != "page" {
                            let center = app.editor.preview_clip().unwrap().center();
                            events = vec![
                                egui::Event::PointerMoved(center),
                                egui::Event::MouseWheel {
                                    unit: egui::MouseWheelUnit::Point,
                                    delta: vec2(-220., -270.),
                                    modifiers: egui::Modifiers::NONE,
                                },
                            ];
                        }
                        let mut input = egui::RawInput {
                            screen_rect: Some(screen),
                            time: Some(time),
                            events,
                            ..Default::default()
                        };
                        input
                            .viewports
                            .get_mut(&egui::ViewportId::ROOT)
                            .unwrap()
                            .native_pixels_per_point = Some(dpi);
                        let out = ctx.run(input, |c| app.render(c));
                        assert!((out.pixels_per_point - dpi).abs() < 0.01);
                        let preview = app.editor.preview_clip().expect("preview bounds");
                        let list = app.editor.list_clip().expect("list bounds");
                        assert!(screen.contains_rect(preview), "preview {preview:?} outside {screen:?}; actual context {:?}, {zoom} {size:?} dpi {dpi}, step {step}", ctx.screen_rect());
                        assert!(screen.contains_rect(list), "list {list:?} outside {screen:?}; actual context {:?}, {zoom} {size:?} dpi {dpi}, step {step}", ctx.screen_rect());
                        assert!(preview.right() < list.left());
                        let brand_texture = ctx
                            .data(|d| {
                                d.get_temp::<(u32, egui::TextureHandle)>(egui::Id::new(
                                    "paperflow-brand-texture",
                                ))
                            })
                            .map(|(_, tex)| tex.id());
                        let primitives = ctx.tessellate(out.shapes, out.pixels_per_point);
                        let mut page_mesh = 0;
                        for p in primitives {
                            if let egui::epaint::Primitive::Mesh(mesh) = p.primitive {
                                // Exclude the font atlas and new brand icon;
                                // all other textures are the PDF page/tiles.
                                if mesh.texture_id != egui::TextureId::Managed(0)
                                    && Some(mesh.texture_id) != brand_texture
                                {
                                    assert!(preview.expand(0.1).contains_rect(p.clip_rect),
                                        "page spill at {zoom}, {size:?}, {dpi}: {:?} vs {preview:?}", p.clip_rect);
                                    if zoom == "page" {
                                        assert!(
                                            preview.contains_rect(mesh.calc_bounds()),
                                            "fit-page is cropped"
                                        );
                                    }
                                    page_mesh += 1;
                                }
                            }
                        }
                        assert!(page_mesh > 0, "missing PDF preview for {zoom}");
                    }
                }
            }
        }
    }
    #[test]
    fn ctrl_wheel_zooms_continuously_around_pointer_and_normal_wheel_pans() {
        let ctx = egui::Context::default();
        style(&ctx);
        let mut app = Paperflow::new();
        app.select_tool(Tool::CustomSplit);
        app.files = vec![FileEntry {
            path: "zoom-test.pdf".into(),
            bytes: 5000,
        }];
        app.output = "kept.pdf".into();
        let im = image::RgbaImage::from_pixel(120, 180, image::Rgba([255, 255, 255, 255]));
        app.editor
            .set_mock(Path::new("zoom-test.pdf"), vec![im; 56], &ctx);
        app.editor.mock_zoom("150");
        for i in 0..4 {
            frame(&mut app, &ctx, vec![], i as f64 * 0.016);
        }
        let pointer = app.editor.preview_clip().unwrap().center() + vec2(40., -30.);
        let old = app.editor.painted_page().unwrap();
        let uv_before = (pointer - old.min) / old.size();
        let wheel = |delta: f32, ctrl: bool| egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0., delta),
            modifiers: if ctrl {
                egui::Modifiers::CTRL
            } else {
                egui::Modifiers::NONE
            },
        };
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::PointerMoved(pointer), wheel(120., true)],
            0.1,
        );
        for i in 0..25 {
            frame(&mut app, &ctx, vec![], 0.12 + i as f64 * 0.02);
        }
        let enlarged = app.editor.painted_page().unwrap();
        assert!(enlarged.width() > old.width() * 1.3, "Ctrl+wheel must zoom");
        assert!(
            (uv_before - (pointer - enlarged.min) / enlarged.size()).length() < 0.025,
            "cursor anchor moved: {old:?} -> {enlarged:?}"
        );
        assert_ne!(app.editor.zoom_label(), "150% width");
        assert_eq!(app.editor.kept_count(), 55);
        let label = app.editor.zoom_label();
        frame(&mut app, &ctx, vec![wheel(-120., false)], 0.7);
        for i in 0..25 {
            frame(&mut app, &ctx, vec![], 0.72 + i as f64 * 0.02);
        }
        let panned = app.editor.painted_page().unwrap();
        assert!(panned.top() < enlarged.top() - 60.);
        assert_eq!(app.editor.zoom_label(), label);
        frame(&mut app, &ctx, vec![wheel(-120., true)], 1.3);
        for i in 0..25 {
            frame(&mut app, &ctx, vec![], 1.32 + i as f64 * 0.02);
        }
        assert!(app.editor.painted_page().unwrap().width() < enlarged.width() * 0.8);
        let label = app.editor.zoom_label();
        frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(pos2(1050., 400.)),
                wheel(240., true),
            ],
            2.0,
        );
        for i in 0..25 {
            frame(&mut app, &ctx, vec![], 2.02 + i as f64 * 0.02);
        }
        assert_eq!(
            app.editor.zoom_label(),
            label,
            "Ctrl+wheel outside preview must not zoom the PDF"
        );
    }
    #[test]
    fn large_custom_split_list_scrolls_and_selects_independently() {
        let ctx = egui::Context::default();
        style(&ctx);
        let mut app = Paperflow::new();
        app.select_tool(Tool::CustomSplit);
        app.files = vec![FileEntry {
            path: "long.pdf".into(),
            bytes: 5000,
        }];
        app.output = "kept.pdf".into();
        let im = image::RgbaImage::from_pixel(15, 20, image::Rgba([255, 255, 255, 255]));
        app.editor
            .set_mock(Path::new("long.pdf"), vec![im; 56], &ctx);
        for i in 0..4 {
            frame(&mut app, &ctx, vec![], i as f64 * 0.016);
        }
        frame(
            &mut app,
            &ctx,
            vec![
                egui::Event::PointerMoved(pos2(1050., 420.)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., -1900.),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            0.1,
        );
        for i in 0..35 {
            frame(&mut app, &ctx, vec![], 0.12 + i as f64 * 0.016);
        }
        click(&mut app, &ctx, pos2(1000., 420.), 0.8);
        let selected = app.editor.selected();
        assert!(
            selected >= 20,
            "list should scroll far beyond the initial rows; got {selected}"
        );
        assert_eq!(app.editor.kept_count(), 55);
        click(&mut app, &ctx, pos2(940., 420.), 0.9);
        assert_eq!(app.editor.selected(), selected);
        assert_eq!(app.editor.kept_count(), 54);
    }
    #[test]
    fn large_image_queue_can_edit_visible_rows() {
        let ctx = egui::Context::default();
        style(&ctx);
        let mut app = Paperflow::new();
        app.select_tool(Tool::ImagesPdf);
        app.files = (1..=56)
            .map(|i| FileEntry {
                path: format!("{i}.jpg").into(),
                bytes: 1200,
            })
            .collect();
        app.output = "batch.pdf".into();
        for i in 0..4 {
            frame(&mut app, &ctx, vec![], i as f64 * 0.016);
        }
        click_control(&mut app, &ctx, ("queue-control", 0usize, 1i32), 0.1);
        assert_eq!(app.files[0].name(), "2.jpg");
        assert_eq!(app.files.len(), 56);
        frame(&mut app, &ctx, vec![], 0.15);
        click_control(&mut app, &ctx, ("queue-control", 1usize, 0i32), 0.2);
        assert_eq!(app.files.len(), 55);
        // Output still uses the complete queue, not just the rendered rows.
        assert_eq!(app.job().unwrap().files.len(), 55);
    }
    #[test]
    fn queue_and_navigation_controls() {
        let ctx = egui::Context::default();
        style(&ctx);
        let mut app = Paperflow::new();
        app.files = vec![
            FileEntry {
                path: "first.pdf".into(),
                bytes: 100,
            },
            FileEntry {
                path: "second.pdf".into(),
                bytes: 200,
            },
            FileEntry {
                path: "third.pdf".into(),
                bytes: 300,
            },
        ];
        app.output = "merged.pdf".into();
        for i in 0..4 {
            frame(&mut app, &ctx, vec![], (i as f64) * 0.016);
        }
        click_control(&mut app, &ctx, ("queue-control", 0usize, 1i32), 0.1);
        assert_eq!(
            app.files[0].name(),
            "second.pdf",
            "move-down button should reorder documents"
        );
        frame(&mut app, &ctx, vec![], 0.15);
        click_control(&mut app, &ctx, ("queue-control", 1usize, 0i32), 0.2);
        assert_eq!(app.files.len(), 2, "remove button should remove a document");
        click(&mut app, &ctx, pos2(96., 547.), 0.3);
        assert_eq!(
            app.tool,
            Tool::Rotate,
            "sidebar should change active operation"
        );
        assert_eq!(app.first, "all");
        assert_eq!(app.second, "90");
        assert!(app.job().is_err(), "rotate requires exactly one document");
    }
}
