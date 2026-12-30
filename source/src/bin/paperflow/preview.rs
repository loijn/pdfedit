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
fn screenshot(path: &Path, mut app: Paperflow, width: u32, height: u32) -> Result<()> {
    let ctx = egui::Context::default();
    style(&ctx);
    ctx.set_pixels_per_point(1.0);
    if app.tool.editor() {
        if let Some(f) = app.files.first() {
            let path = f.path.clone();
            let r = paperflow::preview_pdf::Renderer::open(&path)?;
            let images = (0..r.count()?)
                .map(|i| r.render(i, 2000))
                .collect::<Result<Vec<_>>>()?;
            app.editor.set_mock(&path, images, &ctx);
        }
    }
    let mut textures = HashMap::new();
    let mut final_output = None;
    for i in 0..4 {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                pos2(0., 0.),
                vec2(width as f32, height as f32),
            )),
            time: Some(i as f64 / 60.0),
            ..Default::default()
        };
        let output = ctx.run(raw, |c| app.render(c));
        apply_textures(&mut textures, &output.textures_delta);
        final_output = Some(output);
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
        println!("Linux build: render the Windows GUI layout with paperflow <preview.png> [empty|merge|split|xml|images|editor] [width] [height]");
        return Ok(());
    }
    let mut app = Paperflow::new();
    let mode = args.get(2).map(String::as_str).unwrap_or("merge");
    if mode == "editor" {
        app.select_tool(Tool::CustomSplit);
        let path = PathBuf::from(args.get(5).context("Editor preview requires a PDF path")?);
        app.add_paths([path]);
        app.output = r"C:\Documents\Selected pages.pdf".into();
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
    let width = args.get(3).map(|s| s.parse()).transpose()?.unwrap_or(1180);
    let height = args.get(4).map(|s| s.parse()).transpose()?.unwrap_or(790);
    screenshot(Path::new(&args[1]), app, width, height)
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
        click(&mut app, &ctx, pos2(1003., 340.), 0.2);
        assert_eq!(app.editor.selected(), 1);
        assert_eq!(app.editor.kept_count(), 2);
        // Checkboxes alone determine what the extraction job keeps.
        click(&mut app, &ctx, pos2(934., 300.), 0.3);
        assert_eq!(app.editor.selected(), 1);
        assert_eq!(app.editor.kept_count(), 1);
        assert!(matches!(app.job().unwrap().operation,Operation::Extract{pages} if pages=="2"));
        click(&mut app, &ctx, pos2(301., 118.), 0.4);
        assert_eq!(app.editor.selected(), 2);
        click(&mut app, &ctx, pos2(934., 381.), 0.5);
        assert!(matches!(app.job().unwrap().operation,Operation::Extract{pages} if pages=="2-3"));
        click(&mut app, &ctx, pos2(1013., 202.), 0.6);
        assert_eq!(app.editor.kept_count(), 0);
        assert!(app.job().is_err());
        click(&mut app, &ctx, pos2(1070., 202.), 0.7);
        assert!(matches!(app.job().unwrap().operation,Operation::Extract{pages} if pages=="1-3"));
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
        click(&mut app, &ctx, pos2(934., 420.), 0.9);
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
        click(&mut app, &ctx, pos2(713., 225.), 0.1);
        assert_eq!(app.files[0].name(), "2.jpg");
        assert_eq!(app.files.len(), 56);
        click(&mut app, &ctx, pos2(742., 293.), 0.2);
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
        click(&mut app, &ctx, pos2(713., 225.), 0.1);
        assert_eq!(
            app.files[0].name(),
            "second.pdf",
            "move-down button should reorder documents"
        );
        click(&mut app, &ctx, pos2(742., 293.), 0.2);
        assert_eq!(app.files.len(), 2, "remove button should remove a document");
        click(&mut app, &ctx, pos2(96., 581.), 0.3);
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
