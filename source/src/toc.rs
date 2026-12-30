use anyhow::{anyhow, Result};
use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use std::collections::{BTreeMap, BTreeSet};
use ttf_parser::Face;

pub const FONT: &[u8] = include_bytes!("../assets/DejaVuSans.ttf");
pub struct Entry {
    pub name: String,
    pub offset: usize,
    pub page: ObjectId,
}
fn name(s: &str) -> Object {
    Object::Name(s.as_bytes().to_vec())
}
fn compressed(doc: &mut Document, d: lopdf::Dictionary, data: Vec<u8>) -> Result<ObjectId> {
    let mut stream = Stream::new(d, data);
    stream.compress()?;
    Ok(doc.add_object(stream))
}
struct Font<'a> {
    face: Face<'a>,
    cids: BTreeMap<char, u16>,
}
impl Font<'_> {
    fn width(&self, c: char, size: f32) -> f32 {
        let gid = self
            .face
            .glyph_index(c)
            .or_else(|| self.face.glyph_index('?'))
            .unwrap();
        self.face.glyph_hor_advance(gid).unwrap_or(600) as f32 / self.face.units_per_em() as f32
            * size
    }
    fn text(&self, s: &str) -> String {
        s.chars()
            .map(|c| format!("{:04X}", self.cids[&c]))
            .collect()
    }
    fn wrap(&self, s: &str, width: f32) -> Vec<String> {
        let mut lines = vec![String::new()];
        let mut used = 0.0;
        for c in s.chars() {
            let w = self.width(c, 11.0);
            if used + w > width && !lines.last().unwrap().is_empty() {
                lines.push(String::new());
                used = 0.0;
            }
            lines.last_mut().unwrap().push(c);
            used += w;
        }
        lines
    }
    fn embed(&self, doc: &mut Document) -> Result<ObjectId> {
        let scale = |v: i16| (v as f32 * 1000.0 / self.face.units_per_em() as f32).round() as i64;
        let bb = self.face.global_bounding_box();
        let buf = compressed(
            doc,
            dictionary! {"Length1"=>FONT.len() as i64},
            FONT.to_vec(),
        )?;
        let descriptor = doc.add_object(dictionary! {
            "Type"=>"FontDescriptor", "FontName"=>"DejaVuSans", "Flags"=>32,
            "FontBBox"=>vec![scale(bb.x_min).into(),scale(bb.y_min).into(),scale(bb.x_max).into(),scale(bb.y_max).into()],
            "ItalicAngle"=>0, "Ascent"=>scale(self.face.ascender()), "Descent"=>scale(self.face.descender()),
            "CapHeight"=>scale(self.face.capital_height().unwrap_or(self.face.ascender())), "StemV"=>80, "FontFile2"=>buf
        });
        let mut gids = vec![0, 0];
        let mut widths = Vec::new();
        let mut unicode = Vec::new();
        for (&ch, &cid) in &self.cids {
            let gid = self
                .face
                .glyph_index(ch)
                .or_else(|| self.face.glyph_index('?'))
                .unwrap();
            gids.extend(gid.0.to_be_bytes());
            widths.push(Object::Integer((self.width(ch, 1000.0)).round() as i64));
            let mut u = [0u16; 2];
            let code = ch
                .encode_utf16(&mut u)
                .iter()
                .map(|c| format!("{c:04X}"))
                .collect::<String>();
            unicode.push(format!("<{cid:04X}> <{code}>\n"));
        }
        let map = compressed(doc, dictionary! {}, gids)?;
        let mut cmap = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /PaperflowUnicode def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
        for chunk in unicode.chunks(100) {
            cmap.push_str(&format!("{} beginbfchar\n", chunk.len()));
            for item in chunk {
                cmap.push_str(item);
            }
            cmap.push_str("endbfchar\n");
        }
        cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        let uni = compressed(doc, dictionary! {}, cmap.into_bytes())?;
        let cid = doc.add_object(dictionary!{
            "Type"=>"Font","Subtype"=>"CIDFontType2","BaseFont"=>"DejaVuSans",
            "CIDSystemInfo"=>dictionary!{"Registry"=>Object::string_literal("Adobe"),"Ordering"=>Object::string_literal("Identity"),"Supplement"=>0},
            "FontDescriptor"=>descriptor,"CIDToGIDMap"=>map,"DW"=>1000,
            "W"=>vec![Object::Integer(1),Object::Array(widths)]
        });
        Ok(doc.add_object(dictionary! {
            "Type"=>"Font","Subtype"=>"Type0","BaseFont"=>"DejaVuSans","Encoding"=>"Identity-H",
            "DescendantFonts"=>vec![Object::Reference(cid)],"ToUnicode"=>uni
        }))
    }
}
fn text(out: &mut String, font: &Font, s: &str, x: f32, y: f32, size: f32, color: &str) {
    out.push_str(&format!(
        "BT {color} rg /F1 {size} Tf 1 0 0 1 {x:.2} {y:.2} Tm <{}> Tj ET\n",
        font.text(s)
    ));
}
pub fn add(
    doc: &mut Document,
    root: ObjectId,
    entries: &[Entry],
) -> Result<(Vec<ObjectId>, Vec<String>)> {
    let face = Face::parse(FONT, 0).map_err(|_| anyhow!("Could not load contents font"))?;
    let mut chars: BTreeSet<char> = "Table of contentsFILE NAMESTART PAGEPage 0123456789/ ·?"
        .chars()
        .collect();
    for e in entries {
        chars.extend(e.name.chars());
    }
    anyhow::ensure!(
        chars.len() < 65535,
        "Too many unique characters in filenames"
    );
    let missing = chars
        .iter()
        .filter(|c| face.glyph_index(**c).is_none())
        .count();
    let font = Font {
        face,
        cids: chars
            .into_iter()
            .enumerate()
            .map(|(i, c)| (c, (i + 1) as u16))
            .collect(),
    };
    let font_id = font.embed(doc)?;
    // Pagination is based on row heights, before physical page numbers are assigned.
    let mut sheets: Vec<Vec<(usize, Vec<String>)>> = vec![vec![]];
    let mut space = 650.0;
    for (i, e) in entries.iter().enumerate() {
        let lines = font.wrap(&e.name, 390.0);
        for chunk in lines.chunks(36) {
            let h = chunk.len() as f32 * 15.0 + 12.0;
            if h > space && !sheets.last().unwrap().is_empty() {
                sheets.push(vec![]);
                space = 650.0;
            }
            sheets.last_mut().unwrap().push((i, chunk.to_vec()));
            space -= h;
        }
    }
    let sheet_count = sheets.len();
    let mut ids = Vec::new();
    for (idx, rows) in sheets.into_iter().enumerate() {
        let page_id = doc.new_object_id();
        let mut stream = "0.04 0.20 0.25 rg 0 752 595 90 re f\n".to_string();
        text(
            &mut stream,
            &font,
            "Table of contents",
            44.,
            795.,
            23.,
            "1 1 1",
        );
        text(
            &mut stream,
            &font,
            "FILE NAME",
            44.,
            731.,
            10.,
            "0.26 0.38 0.42",
        );
        text(
            &mut stream,
            &font,
            "START PAGE",
            477.,
            731.,
            10.,
            "0.26 0.38 0.42",
        );
        stream.push_str("0.85 0.89 0.90 RG 0.7 w 44 721 m 551 721 l S\n");
        let mut y = 719.0;
        let mut links = Vec::new();
        for (i, lines) in rows {
            let h = lines.len() as f32 * 15. + 12.;
            let e = &entries[i];
            for (j, line) in lines.iter().enumerate() {
                text(
                    &mut stream,
                    &font,
                    line,
                    44.,
                    y - 15. - j as f32 * 15.,
                    11.,
                    "0.08 0.30 0.35",
                );
            }
            let number = (sheet_count + e.offset + 1).to_string();
            let width = number.chars().map(|c| font.width(c, 11.)).sum::<f32>();
            text(
                &mut stream,
                &font,
                &number,
                550. - width,
                y - 15.,
                11.,
                "0.10 0.15 0.20",
            );
            let link = doc.add_object(dictionary! {
                "Type"=>"Annot","Subtype"=>"Link",
                "Rect"=>vec![44.into(),Object::Real(y-h),551.into(),Object::Real(y)],
                "Border"=>vec![0.into(),0.into(),0.into()],
                "Dest"=>vec![Object::Reference(e.page),name("Fit")]
            });
            links.push(Object::Reference(link));
            y -= h;
            stream.push_str(&format!(
                "0.89 0.92 0.93 RG 0.5 w 44 {y:.2} m 551 {y:.2} l S\n"
            ));
        }
        text(
            &mut stream,
            &font,
            &format!("Page {} / {}", idx + 1, sheet_count),
            44.,
            34.,
            10.,
            "0.35 0.42 0.46",
        );
        let contents = compressed(doc, dictionary! {}, stream.into_bytes())?;
        doc.objects.insert(page_id,Object::Dictionary(dictionary!{
            "Type"=>"Page","Parent"=>root,"MediaBox"=>vec![0.into(),0.into(),595.into(),842.into()],
            "Resources"=>dictionary!{"Font"=>dictionary!{"F1"=>font_id}},
            "Contents"=>contents,"Annots"=>links
        }));
        ids.push(page_id);
    }
    let warnings = if missing > 0 {
        vec![format!("Contents font has no glyph for {missing} unique filename character(s); those glyphs appear as question marks, while Unicode text and bookmarks retain the names.")]
    } else {
        vec![]
    };
    Ok((ids, warnings))
}
