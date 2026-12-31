use anyhow::{anyhow, bail, ensure, Context, Result};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use rayon::prelude::*;
use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashMap, HashSet},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

#[derive(Clone, Debug)]
pub enum Operation {
    CompressPdf {
        mode: crate::compress::Mode,
        strip_metadata: bool,
    },
    CompressImages {
        mode: crate::compress::Mode,
        strip_metadata: bool,
    },
    ImagesToPdf {
        size: crate::images::PageSize,
    },
    MergeXml {
        include_filenames: bool,
    },
    Merge {
        file_bookmarks: bool,
        table_of_contents: bool,
        preserve_metadata: bool,
    },
    SplitEvery {
        pages: usize,
    },
    SplitAfter {
        pages: String,
    },
    SplitBookmarks {
        level: usize,
    },
    SplitSize {
        bytes: u64,
    },
    Extract {
        pages: String,
    },
    Rotate {
        pages: String,
        degrees: i64,
    },
    Mix {
        first_step: usize,
        second_step: usize,
        reverse_second: bool,
    },
    BackPages {
        reverse_back: bool,
    },
}
impl Operation {
    pub fn is_split(&self) -> bool {
        matches!(
            self,
            Self::SplitEvery { .. }
                | Self::SplitAfter { .. }
                | Self::SplitBookmarks { .. }
                | Self::SplitSize { .. }
        )
    }
}
#[derive(Clone, Debug)]
pub struct Job {
    pub files: Vec<PathBuf>,
    pub output: PathBuf,
    pub operation: Operation,
}
#[derive(Debug, Default)]
pub struct Report {
    pub xml_documents: usize,
    pub compression: Option<crate::compress::Stats>,
    pub files: Vec<PathBuf>,
    pub pages: usize,
    pub warnings: Vec<String>,
    pub toc_pages: usize,
    pub read_time: Duration,
    pub build_time: Duration,
    pub write_time: Duration,
}
struct Source {
    doc: Document,
    pages: Vec<ObjectId>,
    page_ids: HashSet<ObjectId>,
    path: PathBuf,
}

fn load(path: &Path) -> Result<Source> {
    let doc = Document::load(path).with_context(|| format!("Reading {}", path.display()))?;
    ensure!(
        !doc.is_encrypted(),
        "Encrypted PDF not supported: {}",
        path.display()
    );
    let pages: Vec<_> = doc.get_pages().into_values().collect();
    ensure!(!pages.is_empty(), "No readable pages in {}", path.display());
    let page_ids = pages.iter().copied().collect();
    Ok(Source {
        doc,
        pages,
        page_ids,
        path: path.to_owned(),
    })
}

pub fn page_range(s: &str, count: usize) -> Result<Vec<usize>> {
    ensure!(count > 0, "PDF has no pages");
    let s = s.trim().to_ascii_lowercase();
    let mut out = Vec::new();
    let mut seen = vec![false; count];
    let mut push = |p: usize| -> Result<()> {
        ensure!((1..=count).contains(&p), "Page {p} is outside 1–{count}");
        if !seen[p - 1] {
            seen[p - 1] = true;
            out.push(p - 1);
        }
        Ok(())
    };
    for part in s.split(',').map(str::trim) {
        match part {
            "" => bail!("Empty range; use all, odd, even, or ranges like 1,3-5,8-"),
            "all" => {
                for p in 1..=count {
                    push(p)?;
                }
            }
            "odd" => {
                for p in (1..=count).step_by(2) {
                    push(p)?;
                }
            }
            "even" => {
                for p in (2..=count).step_by(2) {
                    push(p)?;
                }
            }
            _ => {
                if let Some((a, b)) = part.split_once('-') {
                    let a = if a.trim().is_empty() {
                        1
                    } else {
                        a.trim().parse::<usize>().context("Invalid first page")?
                    };
                    let b = if b.trim().is_empty() {
                        count
                    } else {
                        b.trim().parse::<usize>().context("Invalid last page")?
                    };
                    ensure!(
                        a > 0 && a <= count && b > 0 && b <= count,
                        "Range {part} is outside 1–{count}"
                    );
                    if a <= b {
                        for p in a..=b {
                            push(p)?;
                        }
                    } else {
                        for p in (b..=a).rev() {
                            push(p)?;
                        }
                    }
                } else {
                    push(part.parse().context("Invalid page number")?)?;
                }
            }
        }
    }
    ensure!(!out.is_empty(), "No pages selected");
    Ok(out)
}

fn inherited(doc: &Document, page: ObjectId, key: &[u8]) -> Result<Option<Object>> {
    let mut current = page;
    let mut visited = HashSet::new();
    loop {
        ensure!(visited.insert(current), "Cycle in PDF page tree");
        let dict = doc.get_dictionary(current)?;
        if let Ok(value) = dict.get(key) {
            return Ok(Some(value.clone()));
        }
        match dict.get(b"Parent") {
            Ok(p) => current = p.as_reference()?,
            Err(_) => return Ok(None),
        }
    }
}

type Page = (usize, usize); // source index, zero-based page index
struct Assembler<'a> {
    sources: &'a [Source],
    out: Document,
    pages_root: ObjectId,
    map: HashMap<(usize, ObjectId), ObjectId>,
}
impl<'a> Assembler<'a> {
    fn new(sources: &'a [Source]) -> Self {
        let mut out = Document::with_version("1.7");
        // Preserve a PDF 2.0 header if any input requires it.
        if sources.iter().any(|s| s.doc.version.starts_with("2.")) {
            out.version = "2.0".into();
        }
        let pages_root = out.new_object_id();
        Self {
            sources,
            out,
            pages_root,
            map: HashMap::new(),
        }
    }
    fn object(&mut self, source: usize, object: &Object, depth: usize) -> Result<Object> {
        ensure!(depth < 256, "PDF object nesting is too deep");
        Ok(match object {
            Object::Reference(id) => {
                if let Some(&new) = self.map.get(&(source, *id)) {
                    Object::Reference(new)
                } else if self.sources[source].page_ids.contains(id) {
                    // A destination to an excluded page cannot remain valid.
                    Object::Null
                } else {
                    let sources = self.sources;
                    let original = sources[source]
                        .doc
                        .objects
                        .get(id)
                        .ok_or_else(|| anyhow!("Missing PDF object {} {}", id.0, id.1))?;
                    // Avoid importing the original catalog/page tree through a stray reference.
                    if original
                        .as_dict()
                        .ok()
                        .and_then(|d| d.get_type().ok())
                        .is_some_and(|t| t == b"Catalog" || t == b"Pages")
                    {
                        Object::Null
                    } else {
                        let new = self.out.new_object_id();
                        self.map.insert((source, *id), new);
                        let imported = self.object(source, original, depth + 1)?;
                        self.out.objects.insert(new, imported);
                        Object::Reference(new)
                    }
                }
            }
            Object::Array(items) => Object::Array(
                items
                    .iter()
                    .map(|v| self.object(source, v, depth + 1))
                    .collect::<Result<_>>()?,
            ),
            Object::Dictionary(d) => Object::Dictionary(self.dict(source, d, depth + 1)?),
            Object::Stream(s) => Object::Stream(Stream {
                dict: self.dict(source, &s.dict, depth + 1)?,
                content: s.content.clone(),
                allows_compression: s.allows_compression,
                start_position: None,
            }),
            other => other.clone(),
        })
    }
    fn dict(&mut self, source: usize, dict: &Dictionary, depth: usize) -> Result<Dictionary> {
        let mut copy = Dictionary::new();
        for (key, value) in dict.iter() {
            copy.set(key.clone(), self.object(source, value, depth)?);
        }
        Ok(copy)
    }
    fn preserve_metadata(
        &mut self,
        catalog: &mut Dictionary,
        toc_pages: usize,
        warnings: &mut Vec<String>,
    ) -> Result<()> {
        let sources = self.sources;
        let mut attached: BTreeMap<Vec<u8>, ObjectId> = BTreeMap::new();
        let mut used = HashSet::new();
        let mut manifest=String::from("Paperflow source metadata\nEach section describes an original source, not a signature or certification of the merged PDF.\n");
        let mut offset = toc_pages + 1;
        let mut skipped = Vec::new();
        for (index, src) in sources.iter().enumerate() {
            let source_name = filename(&src.path);
            manifest.push_str(&format!(
                "\nSource {}: {}\nPages: {} (starts on output page {})\n",
                index + 1,
                source_name,
                src.pages.len(),
                offset
            ));
            offset += src.pages.len();
            if let Some(info) = src
                .doc
                .trailer
                .get(b"Info")
                .ok()
                .and_then(|o| resolve(&src.doc, o))
                .and_then(|o| o.as_dict().ok())
            {
                for (key, value) in info.iter() {
                    let v = resolve(&src.doc, value).unwrap_or(value);
                    let decoded = lopdf::decode_text_string(v).unwrap_or_else(|_| format!("{v:?}"));
                    manifest.push_str(&format!(
                        "Info {}: {:?}\n",
                        String::from_utf8_lossy(key),
                        decoded
                    ));
                    if let Ok(raw) = v.as_str() {
                        manifest.push_str(&format!(
                            "  raw hex: {}\n",
                            raw.iter().map(|b| format!("{b:02X}")).collect::<String>()
                        ));
                    }
                }
            }
            let old = src.doc.catalog()?;
            if let Some(meta) = old
                .get(b"Metadata")
                .ok()
                .and_then(|o| resolve(&src.doc, o))
                .and_then(|o| o.as_stream().ok())
            {
                match meta.get_plain_content() {
                    Ok(bytes) => {
                        let n = unique_attachment(
                            &mut used,
                            &format!("{:03}_{}.xmp", index + 1, source_name),
                            index,
                        );
                        let id = embedded(&mut self.out, &n, "application/xml", bytes, "Source")?;
                        attached.insert(utf16(&n), id);
                        manifest.push_str(&format!("Original XMP: {n}\n"));
                    }
                    Err(_) => skipped.push(source_name.clone()),
                }
            }
            let mut candidates = Vec::new();
            if let Some(names) = old
                .get(b"Names")
                .ok()
                .and_then(|o| resolve(&src.doc, o))
                .and_then(|o| o.as_dict().ok())
            {
                if let Ok(tree) = names.get(b"EmbeddedFiles") {
                    collect_file_tree(&src.doc, tree, 0, &mut HashSet::new(), &mut candidates);
                }
            }
            if let Some(af) = old
                .get(b"AF")
                .ok()
                .and_then(|o| resolve(&src.doc, o))
                .and_then(|o| o.as_array().ok())
            {
                candidates.extend(af.iter().map(|o| (None, o)));
            }
            let mut seen = HashSet::new();
            for (hint, spec) in candidates {
                if let Ok(id) = spec.as_reference() {
                    if !seen.insert(id) {
                        continue;
                    }
                }
                let Some(d) = resolve(&src.doc, spec).and_then(|o| o.as_dict().ok()) else {
                    skipped.push(source_name.clone());
                    continue;
                };
                if !d.has(b"EF") {
                    skipped.push(source_name.clone());
                    continue;
                }
                let original = d
                    .get(b"UF")
                    .or_else(|_| d.get(b"F"))
                    .ok()
                    .and_then(|o| resolve(&src.doc, o))
                    .and_then(|o| lopdf::decode_text_string(o).ok())
                    .or(hint)
                    .unwrap_or_else(|| "attachment".into());
                let new = unique_attachment(&mut used, &original, index);
                let mut copied = self.dict(index, d, 0)?;
                copied.set("Type", "Filespec");
                copied.set("F", Object::string_literal(new.as_bytes().to_vec()));
                copied.set("UF", Object::string_literal(utf16(&new)));
                if !copied.has(b"AFRelationship") {
                    copied.set("AFRelationship", "Unspecified");
                }
                let id = self.out.add_object(copied);
                attached.insert(utf16(&new), id);
                manifest.push_str(&format!("Attachment: {:?} -> {:?}\n", original, new));
            }
        }
        let n = unique_attachment(&mut used, "Paperflow-source-metadata.txt", 0);
        let id = embedded(
            &mut self.out,
            &n,
            "text/plain",
            manifest.into_bytes(),
            "Data",
        )?;
        attached.insert(utf16(&n), id);
        let mut names = Vec::new();
        let mut associated = Vec::new();
        for (n, id) in attached {
            names.push(Object::string_literal(n));
            names.push(Object::Reference(id));
            associated.push(Object::Reference(id));
        }
        catalog.set(
            "Names",
            dictionary! {"EmbeddedFiles"=>dictionary!{"Names"=>Object::Array(names)}},
        );
        catalog.set("AF", Object::Array(associated));
        let mut info = dictionary! {"Producer"=>Object::string_literal("Paperflow 0.10.0"),"Title"=>Object::string_literal("Merged PDF")};
        for key in [b"Author".as_slice(), b"Subject", b"Keywords"] {
            let values = sources
                .iter()
                .map(|src| {
                    src.doc
                        .trailer
                        .get(b"Info")
                        .ok()
                        .and_then(|o| resolve(&src.doc, o))
                        .and_then(|o| o.as_dict().ok())
                        .and_then(|d| d.get(key).ok())
                        .and_then(|o| resolve(&src.doc, o))
                        .and_then(|o| o.as_str().ok())
                })
                .collect::<Vec<_>>();
            if let Some(Some(first)) = values.first() {
                if values.iter().all(|v| *v == Some(*first)) {
                    info.set(key.to_vec(), Object::string_literal(first.to_vec()));
                }
            }
        }
        let id = self.out.add_object(info);
        self.out.trailer.set("Info", id);
        skipped.sort();
        skipped.dedup();
        if !skipped.is_empty() {
            warnings.push(format!("{} PDF(s) had unreadable metadata or external/unsupported attachments; originals should be retained ({}).",skipped.len(),skipped.iter().take(3).cloned().collect::<Vec<_>>().join(", ")));
        }
        Ok(())
    }
    fn assemble(self, order: &[Page], bookmarks: bool) -> Result<Document> {
        Ok(self.assemble_full(order, bookmarks, false, false)?.0)
    }
    fn assemble_full(
        mut self,
        order: &[Page],
        bookmarks: bool,
        toc: bool,
        preserve: bool,
    ) -> Result<(Document, usize, Vec<String>)> {
        ensure!(!order.is_empty(), "No output pages");
        let mut kids = Vec::with_capacity(order.len());
        for &(s, p) in order {
            let original = self.sources[s].pages[p];
            ensure!(
                !self.map.contains_key(&(s, original)),
                "A source page was requested twice; add its PDF again to duplicate it"
            );
            let new = self.out.new_object_id();
            self.map.insert((s, original), new);
            kids.push(new);
        }
        for (&(s, p), &new) in order.iter().zip(&kids) {
            let original = self.sources[s].pages[p];
            let doc = &self.sources[s].doc;
            let mut d = doc.get_dictionary(original)?.clone();
            for key in [b"Resources".as_slice(), b"MediaBox", b"CropBox", b"Rotate"] {
                if !d.has(key) {
                    if let Some(v) = inherited(doc, original, key)? {
                        d.set(key.to_vec(), v);
                    }
                }
            }
            ensure!(d.has(b"MediaBox"), "Page {} has no media box", p + 1);
            d.remove(b"Parent");
            // Structure-tree indices only make sense with the original document tree.
            d.remove(b"StructParents");
            d.remove(b"StructParent");
            let mut copied = self.dict(s, &d, 0)?;
            copied.set("Parent", self.pages_root);
            self.out.objects.insert(new, Object::Dictionary(copied));
        }
        let mut seen = HashSet::new();
        let entries: Vec<_> = order
            .iter()
            .zip(&kids)
            .enumerate()
            .filter_map(|(offset, (&(s, _), &page))| {
                seen.insert(s).then(|| crate::toc::Entry {
                    name: filename(&self.sources[s].path),
                    offset,
                    page,
                })
            })
            .collect();
        let (toc_kids, mut warnings) = if toc {
            crate::toc::add(&mut self.out, self.pages_root, &entries)?
        } else {
            (vec![], vec![])
        };
        let toc_pages = toc_kids.len();
        let full_kids: Vec<_> = toc_kids
            .iter()
            .chain(kids.iter())
            .copied()
            .map(Object::Reference)
            .collect();
        self.out.objects.insert(
            self.pages_root,
            Object::Dictionary(dictionary! {
                "Type"=>"Pages", "Kids"=>Object::Array(full_kids),
                "Count"=>(order.len()+toc_pages) as i64
            }),
        );
        let mut catalog = dictionary! {"Type"=>"Catalog","Pages"=>self.pages_root};
        if preserve {
            self.preserve_metadata(&mut catalog, toc_pages, &mut warnings)?;
        }
        if bookmarks {
            let mut outline = Vec::new();
            if let Some(&first) = toc_kids.first() {
                outline.push(("Table of contents".to_string(), first));
            }
            outline.extend(entries.into_iter().map(|e| (e.name, e.page)));
            let entries = outline;
            if !entries.is_empty() {
                // UTF-16BE outline titles support non-ASCII filenames.
                let root = self.out.new_object_id();
                let ids: Vec<_> = entries.iter().map(|_| self.out.new_object_id()).collect();
                for (i, (title, page)) in entries.iter().enumerate() {
                    let mut utf16 = vec![0xfe, 0xff];
                    for c in title.encode_utf16() {
                        utf16.extend_from_slice(&c.to_be_bytes());
                    }
                    let mut item = dictionary! {"Title"=>Object::string_literal(utf16),"Parent"=>root,
                    "Dest"=>Object::Array(vec![Object::Reference(*page),Object::Name(b"Fit".to_vec())])};
                    if i > 0 {
                        item.set("Prev", ids[i - 1]);
                    }
                    if i + 1 < ids.len() {
                        item.set("Next", ids[i + 1]);
                    }
                    self.out.objects.insert(ids[i], Object::Dictionary(item));
                }
                self.out.objects.insert(
                    root,
                    Object::Dictionary(dictionary! {"Type"=>"Outlines",
                    "First"=>ids[0],"Last"=>ids[ids.len()-1],"Count"=>ids.len() as i64}),
                );
                catalog.set("Outlines", root);
            }
        }
        let root = self.out.add_object(catalog);
        self.out.trailer.set("Root", root);
        Ok((self.out, toc_pages, warnings))
    }
}

fn utf16(s: &str) -> Vec<u8> {
    let mut data = vec![0xfe, 0xff];
    for c in s.encode_utf16() {
        data.extend(c.to_be_bytes());
    }
    data
}
fn unique_attachment(used: &mut HashSet<String>, name: &str, index: usize) -> String {
    // Strip any directory components; never interpret attachments as disk paths.
    let base = name
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("attachment");
    let mut n = base.to_owned();
    let mut counter = 0;
    while !used.insert(n.to_lowercase()) {
        counter += 1;
        n = if counter == 1 {
            format!("{:03}_{base}", index + 1)
        } else {
            format!("{:03}_{counter}_{base}", index + 1)
        };
    }
    n
}
fn embedded(
    doc: &mut Document,
    filename: &str,
    mime: &str,
    data: Vec<u8>,
    relationship: &str,
) -> Result<ObjectId> {
    let size = data.len() as i64;
    let mut stream = lopdf::Stream::new(
        dictionary! {"Type"=>"EmbeddedFile","Subtype"=>Object::Name(mime.as_bytes().to_vec()),"Params"=>dictionary!{"Size"=>size}},
        data,
    );
    stream.compress()?;
    let stream = doc.add_object(stream);
    Ok(doc.add_object(dictionary!{"Type"=>"Filespec","F"=>Object::string_literal(filename),"UF"=>Object::string_literal(utf16(filename)),
        "EF"=>dictionary!{"F"=>stream,"UF"=>stream},"AFRelationship"=>Object::Name(relationship.as_bytes().to_vec())}))
}
fn collect_file_tree<'a>(
    doc: &'a Document,
    tree: &'a Object,
    depth: usize,
    seen: &mut HashSet<ObjectId>,
    out: &mut Vec<(Option<String>, &'a Object)>,
) {
    if depth > 64 {
        return;
    }
    if let Ok(id) = tree.as_reference() {
        if !seen.insert(id) {
            return;
        }
    }
    let Some(d) = resolve(doc, tree).and_then(|o| o.as_dict().ok()) else {
        return;
    };
    if let Some(names) = d
        .get(b"Names")
        .ok()
        .and_then(|o| resolve(doc, o))
        .and_then(|o| o.as_array().ok())
    {
        for pair in names.chunks_exact(2) {
            out.push((lopdf::decode_text_string(&pair[0]).ok(), &pair[1]));
        }
    }
    if let Some(kids) = d
        .get(b"Kids")
        .ok()
        .and_then(|o| resolve(doc, o))
        .and_then(|o| o.as_array().ok())
    {
        for kid in kids {
            collect_file_tree(doc, kid, depth + 1, seen, out);
        }
    }
}
fn all_pages(sources: &[Source]) -> Vec<Page> {
    sources
        .iter()
        .enumerate()
        .flat_map(|(s, p)| (0..p.pages.len()).map(move |i| (s, i)))
        .collect()
}
fn selections(pages: &[usize]) -> Vec<Page> {
    pages.iter().map(|p| (0, *p)).collect()
}
fn save(doc: &mut Document, path: &Path) -> Result<()> {
    ensure!(!path.exists(), "Output already exists: {}", path.display());
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    ensure!(
        parent.is_dir(),
        "Output directory does not exist: {}",
        parent.display()
    );
    let mut tmp = NamedTempFile::new_in(parent)?;
    {
        let mut writer = BufWriter::with_capacity(256 * 1024, tmp.as_file_mut());
        doc.save_to(&mut writer)
            .with_context(|| format!("Writing {}", path.display()))?;
        writer.flush()?;
    }
    tmp.persist_noclobber(path)
        .map_err(|e| e.error)
        .with_context(|| format!("Saving {}", path.display()))?;
    Ok(())
}
fn save_bytes(bytes: &[u8], path: &Path) -> Result<()> {
    let parent = path.parent().unwrap_or(Path::new("."));
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.persist_noclobber(path)
        .map_err(|e| e.error)
        .with_context(|| format!("Saving {}", path.display()))?;
    Ok(())
}
fn part_path(folder: &Path, i: usize) -> PathBuf {
    folder.join(format!("part_{:04}.pdf", i + 1))
}
fn subset(sources: &[Source], a: usize, b: usize) -> Result<Document> {
    let order = (a..b).map(|p| (0, p)).collect::<Vec<_>>();
    Assembler::new(sources).assemble(&order, false)
}

fn resolve<'a>(doc: &'a Document, o: &'a Object) -> Option<&'a Object> {
    doc.dereference(o).ok().map(|(_, o)| o)
}
fn key_bytes(o: &Object) -> Option<&[u8]> {
    match o {
        Object::Name(v) | Object::String(v, _) => Some(v),
        _ => None,
    }
}
fn named_dest<'a>(
    doc: &'a Document,
    tree: &'a Object,
    key: &[u8],
    depth: usize,
) -> Option<&'a Object> {
    if depth > 64 {
        return None;
    }
    let d = resolve(doc, tree)?.as_dict().ok()?;
    if let Ok(names) = d.get(b"Names") {
        if let Some(arr) = resolve(doc, names)?.as_array().ok() {
            for pair in arr.chunks_exact(2) {
                if key_bytes(&pair[0]) == Some(key) {
                    return Some(&pair[1]);
                }
            }
        }
    }
    if let Ok(kids) = d.get(b"Kids") {
        for child in resolve(doc, kids)?.as_array().ok()? {
            if let Some(v) = named_dest(doc, child, key, depth + 1) {
                return Some(v);
            }
        }
    }
    None
}
fn destination(doc: &Document, o: &Object, depth: usize) -> Option<ObjectId> {
    if depth > 32 {
        return None;
    }
    let o = resolve(doc, o)?;
    if let Ok(a) = o.as_array() {
        return a.first()?.as_reference().ok();
    }
    if let Ok(d) = o.as_dict() {
        return destination(doc, d.get(b"D").ok()?, depth + 1);
    }
    let name = key_bytes(o)?;
    let c = doc.catalog().ok()?;
    if let Ok(dests) = c.get(b"Dests") {
        if let Some(d) = resolve(doc, dests).and_then(|v| v.as_dict().ok()) {
            if let Ok(v) = d.get(name) {
                return destination(doc, v, depth + 1);
            }
        }
    }
    let names = resolve(doc, c.get(b"Names").ok()?)?.as_dict().ok()?;
    let v = named_dest(doc, names.get(b"Dests").ok()?, name, 0)?;
    destination(doc, v, depth + 1)
}
fn outline_pages(src: &Source, level: usize) -> Result<Vec<usize>> {
    ensure!(level > 0 && level <= 64, "Bookmark level must be 1–64");
    let c = src.doc.catalog()?;
    let root = resolve(
        &src.doc,
        c.get(b"Outlines")
            .map_err(|_| anyhow!("No bookmarks detected"))?,
    )
    .and_then(|v| v.as_dict().ok())
    .context("Invalid bookmarks")?;
    let mut stack = vec![(
        root.get(b"First")
            .map_err(|_| anyhow!("No bookmarks detected"))?
            .as_reference()?,
        1usize,
    )];
    let mut seen = HashSet::new();
    let mut cuts = Vec::new();
    let indices: HashMap<_, _> = src
        .pages
        .iter()
        .enumerate()
        .map(|(i, id)| (*id, i))
        .collect();
    while let Some((id, depth)) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        let d = src.doc.get_dictionary(id)?;
        if let Ok(next) = d.get(b"Next").and_then(Object::as_reference) {
            stack.push((next, depth))
        }
        if depth < level {
            if let Ok(first) = d.get(b"First").and_then(Object::as_reference) {
                stack.push((first, depth + 1))
            }
        }
        if depth == level {
            let dest = d.get(b"Dest").ok().or_else(|| {
                let action = resolve(&src.doc, d.get(b"A").ok()?)?.as_dict().ok()?;
                if action.get(b"S").ok()?.as_name().ok()? != b"GoTo" {
                    return None;
                }
                action.get(b"D").ok()
            });
            if let Some(page) = dest
                .and_then(|v| destination(&src.doc, v, 0))
                .and_then(|id| indices.get(&id))
            {
                cuts.push(*page)
            }
        }
    }
    ensure!(
        !cuts.is_empty(),
        "No local page destinations at bookmark level {level}"
    );
    cuts.push(0);
    cuts.push(src.pages.len());
    cuts.sort_unstable();
    cuts.dedup();
    Ok(cuts)
}

/// Same boundary calculation as the split engine, for read-only preview labels.
pub fn bookmark_preview(path: &Path, level: usize) -> Result<Vec<usize>> {
    outline_pages(&load(path)?, level)
}

fn filename(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let a = a.to_lowercase();
    let b = b.to_lowercase();
    let mut a = a.as_bytes();
    let mut b = b.as_bytes();
    while !a.is_empty() && !b.is_empty() {
        if a[0].is_ascii_digit() && b[0].is_ascii_digit() {
            let al = a.iter().take_while(|c| c.is_ascii_digit()).count();
            let bl = b.iter().take_while(|c| c.is_ascii_digit()).count();
            let aa = &a[..al];
            let bb = &b[..bl];
            let az = aa.iter().take_while(|&&c| c == b'0').count();
            let bz = bb.iter().take_while(|&&c| c == b'0').count();
            let av = &aa[az..];
            let bv = &bb[bz..];
            let cmp = av
                .len()
                .cmp(&bv.len())
                .then_with(|| av.cmp(bv))
                .then_with(|| al.cmp(&bl));
            if cmp != Ordering::Equal {
                return cmp;
            }
            a = &a[al..];
            b = &b[bl..];
        } else {
            let c = a[0].cmp(&b[0]);
            if c != Ordering::Equal {
                return c;
            }
            a = &a[1..];
            b = &b[1..];
        }
    }
    a.len().cmp(&b.len())
}
fn document_warnings(src: &Source, rotate: bool, preserve: bool) -> Result<Vec<&'static str>> {
    let c = src.doc.catalog()?;
    let mut warnings = Vec::new();
    if !rotate {
        ensure!(!c.has(b"AcroForm"),"{} contains interactive forms; this build does not safely merge/split forms. Use a form-aware tool.",src.path.display());
        if c.has(b"Outlines") {
            warnings.push("original bookmarks are not retained");
        }
        if c.has(b"StructTreeRoot") {
            warnings.push("accessibility structure tags are not retained");
        }
        if c.has(b"OCProperties") {
            warnings.push("layer settings may not be retained");
        }
        if c.has(b"Dests") {
            warnings.push("original named destinations may not be retained");
        }
        if let Some(names) = c
            .get(b"Names")
            .ok()
            .and_then(|o| resolve(&src.doc, o))
            .and_then(|o| o.as_dict().ok())
        {
            if names.iter().any(|(k, _)| k != b"EmbeddedFiles") {
                warnings
                    .push("original named destinations or other name trees may not be retained");
            }
            if !preserve && names.has(b"EmbeddedFiles") {
                warnings.push("document attachments are not retained");
            }
        }
        if !preserve && c.has(b"AF") {
            warnings.push("associated files are not retained");
        }
        if !preserve && (c.has(b"Metadata") || src.doc.trailer.has(b"Info")) {
            warnings.push("document-level metadata is not retained");
        }
    }
    if c.has(b"Perms")
        || src.doc.objects.values().any(|o| {
            o.as_dict()
                .ok()
                .is_some_and(|d| d.has(b"ByteRange") || d.get_type().ok() == Some(b"Sig"))
        })
    {
        warnings.push(
            "digital signatures cannot be relied on after modification; keep the signed originals",
        );
    }
    Ok(warnings)
}

pub fn run(job: Job, progress: impl Fn(String) + Sync) -> Result<Report> {
    let Job {
        files,
        output,
        operation,
    } = job;
    if let Operation::CompressPdf {
        mode,
        strip_metadata,
    } = &operation
    {
        return crate::compress::run(files, output, true, *mode, *strip_metadata, progress);
    }
    if let Operation::CompressImages {
        mode,
        strip_metadata,
    } = &operation
    {
        return crate::compress::run(files, output, false, *mode, *strip_metadata, progress);
    }
    if let Operation::MergeXml { include_filenames } = &operation {
        return crate::xml_merge::merge(files, output, *include_filenames, progress);
    }
    if let Operation::ImagesToPdf { size } = &operation {
        return crate::images::convert(files, output, *size, progress);
    }
    ensure!(!files.is_empty(), "Add at least one PDF");
    match &operation {
        Operation::Merge { .. } => {}
        Operation::Mix {
            first_step,
            second_step,
            ..
        } => {
            ensure!(files.len() == 2, "Alternate mix needs exactly two PDFs");
            ensure!(
                *first_step > 0 && *second_step > 0,
                "Mix step must be greater than zero"
            );
        }
        Operation::BackPages { .. } => {
            ensure!(files.len() == 2, "Back pages needs exactly two PDFs")
        }
        _ => ensure!(files.len() == 1, "This operation needs exactly one PDF"),
    }
    if operation.is_split() {
        ensure!(output.is_dir(), "Choose an existing output folder");
    } else {
        ensure!(
            !output.exists(),
            "Output already exists: {}",
            output.display()
        );
    }
    progress(format!("Reading {} input PDF(s)…", files.len()));
    // Bound the outer parallelism: lopdf already parallelizes parsing, and very
    // large input sets otherwise increase memory pressure.
    let read_start = Instant::now();
    let mut sources = Vec::with_capacity(files.len());
    for group in files.chunks(4) {
        let loaded: Result<Vec<_>> = group.par_iter().map(|p| load(p)).collect();
        sources.extend(loaded?);
    }
    let mut report = Report::default();
    report.read_time = read_start.elapsed();
    let build_start = Instant::now();
    let mut grouped: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let preserve = matches!(
        &operation,
        Operation::Merge {
            preserve_metadata: true,
            ..
        }
    );
    for src in &sources {
        for issue in document_warnings(
            src,
            matches!(&operation, Operation::Rotate { .. }),
            preserve,
        )? {
            grouped.entry(issue).or_default().push(filename(&src.path));
        }
        progress(format!(
            "{}: {} pages",
            filename(&src.path),
            src.pages.len()
        ));
    }
    for (issue, names) in grouped {
        let sample = names.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        let rest = if names.len() > 3 {
            format!(", +{} more", names.len() - 3)
        } else {
            String::new()
        };
        report
            .warnings
            .push(format!("{} PDF(s): {issue} ({sample}{rest}).", names.len()));
    }
    let n = sources[0].pages.len();
    let mut cuts = None;
    let mut single = None;
    match operation {
        Operation::MergeXml { .. }
        | Operation::ImagesToPdf { .. }
        | Operation::CompressPdf { .. }
        | Operation::CompressImages { .. } => {
            unreachable!("Non-PDF jobs are dispatched separately")
        }
        Operation::Merge {
            file_bookmarks,
            table_of_contents,
            preserve_metadata,
        } => {
            let order = all_pages(&sources);
            report.pages = order.len();
            let (doc, toc_pages, warnings) = Assembler::new(&sources).assemble_full(
                &order,
                file_bookmarks,
                table_of_contents,
                preserve_metadata,
            )?;
            report.toc_pages = toc_pages;
            report.pages += toc_pages;
            report.warnings.extend(warnings);
            if toc_pages > 0 {
                progress(format!(
                    "Created {toc_pages} contents page(s) with {} links.",
                    sources.len()
                ));
            }
            single = Some(doc);
        }
        Operation::Extract { pages } => {
            let select = page_range(&pages, n)?;
            report.pages = select.len();
            single = Some(Assembler::new(&sources).assemble(&selections(&select), false)?);
        }
        Operation::Rotate { pages, degrees } => {
            ensure!(
                degrees % 90 == 0,
                "Rotation must be a multiple of 90 degrees"
            );
            let select = page_range(&pages, n)?;
            let src = &mut sources[0];
            for p in select {
                let id = src.pages[p];
                let previous = inherited(&src.doc, id, b"Rotate")?
                    .as_ref()
                    .and_then(|v| resolve(&src.doc, v))
                    .and_then(|v| v.as_i64().ok())
                    .unwrap_or(0);
                src.doc.get_dictionary_mut(id)?.set(
                    "Rotate",
                    (previous.rem_euclid(360) + degrees.rem_euclid(360)).rem_euclid(360),
                );
            }
            report.pages = n;
            single = Some(std::mem::replace(&mut src.doc, Document::new()));
        }
        Operation::Mix {
            first_step,
            second_step,
            reverse_second,
        } => {
            let mut a = (0..n).collect::<Vec<_>>();
            let mut b = (0..sources[1].pages.len()).collect::<Vec<_>>();
            if reverse_second {
                b.reverse()
            }
            a.reverse();
            b.reverse();
            let mut order = Vec::new();
            while !a.is_empty() || !b.is_empty() {
                for _ in 0..first_step.min(a.len()) {
                    order.push((0, a.pop().unwrap()));
                }
                for _ in 0..second_step.min(b.len()) {
                    order.push((1, b.pop().unwrap()));
                }
            }
            report.pages = order.len();
            single = Some(Assembler::new(&sources).assemble(&order, false)?);
        }
        Operation::BackPages { reverse_back } => {
            ensure!(
                n == sources[1].pages.len(),
                "Front and back PDFs must have the same number of pages"
            );
            let order = (0..n)
                .flat_map(|p| [(0, p), (1, if reverse_back { n - 1 - p } else { p })])
                .collect::<Vec<_>>();
            report.pages = order.len();
            single = Some(Assembler::new(&sources).assemble(&order, false)?);
        }
        Operation::SplitEvery { pages } => {
            ensure!(pages > 0, "Pages per part must be greater than zero");
            let mut v = (0..n).step_by(pages).collect::<Vec<_>>();
            v.push(n);
            cuts = Some(v)
        }
        Operation::SplitAfter { pages } => {
            let mut v = page_range(&pages, n)?
                .into_iter()
                .map(|p| p + 1)
                .collect::<Vec<_>>();
            v.extend([0, n]);
            v.sort_unstable();
            v.dedup();
            cuts = Some(v)
        }
        Operation::SplitBookmarks { level } => cuts = Some(outline_pages(&sources[0], level)?),
        Operation::SplitSize { bytes } => {
            ensure!(bytes > 0, "Size limit must be greater than zero");
            let mut start = 0;
            let mut index = 0;
            while start < n {
                // Check actual serialized bytes, not an estimated page size.
                // Binary search for a fitting contiguous interval.
                let mut best = None;
                let mut oversize_single = None;
                let mut step = 1usize;
                let mut hi = n;
                loop {
                    let end = start.saturating_add(step).min(n);
                    let mut doc = subset(&sources, start, end)?;
                    let mut data = Vec::new();
                    doc.save_to(&mut data)?;
                    if data.len() as u64 <= bytes {
                        best = Some((end, data));
                        if end == n {
                            break;
                        }
                        step = step.saturating_mul(2);
                    } else {
                        if end == start + 1 {
                            oversize_single = Some(data);
                        }
                        hi = end - 1;
                        break;
                    }
                }
                let mut lo = best.as_ref().map(|(end, _)| *end + 1).unwrap_or(start + 1);
                while lo <= hi && hi < n {
                    let mid = lo + (hi - lo) / 2;
                    let mut doc = subset(&sources, start, mid)?;
                    let mut data = Vec::new();
                    doc.save_to(&mut data)?;
                    if data.len() as u64 <= bytes {
                        best = Some((mid, data));
                        lo = mid + 1;
                    } else {
                        hi = mid - 1;
                    }
                }
                let (end, data) = if let Some(v) = best {
                    v
                } else {
                    let data = if let Some(data) = oversize_single {
                        data
                    } else {
                        let mut doc = subset(&sources, start, start + 1)?;
                        let mut data = Vec::new();
                        doc.save_to(&mut data)?;
                        data
                    };
                    report.warnings.push(format!(
                        "Page {} exceeds the requested size and was written alone.",
                        start + 1
                    ));
                    (start + 1, data)
                };
                let path = part_path(&output, index);
                let t = Instant::now();
                save_bytes(&data, &path)?;
                report.write_time += t.elapsed();
                report.files.push(path);
                report.pages += end - start;
                progress(format!(
                    "Part {}: pages {}–{} ({} bytes)",
                    index + 1,
                    start + 1,
                    end,
                    data.len()
                ));
                index += 1;
                start = end;
            }
        }
    }
    if let Some(v) = cuts {
        for i in 0..v.len() - 1 {
            ensure!(
                !part_path(&output, i).exists(),
                "Output exists: {}",
                part_path(&output, i).display()
            );
        }
        // Small parts are faster sequentially (measured). Only substantial
        // independent parts benefit from parallel assembly; cap memory use.
        let source_bytes = std::fs::metadata(&sources[0].path)
            .map(|m| m.len())
            .unwrap_or(u64::MAX);
        let average = n / (v.len() - 1).max(1);
        if average < 32 || source_bytes > 64 * 1024 * 1024 || v.len() < 4 {
            for (i, w) in v.windows(2).enumerate() {
                let mut doc = subset(&sources, w[0], w[1])?;
                let path = part_path(&output, i);
                let t = Instant::now();
                save(&mut doc, &path)?;
                report.write_time += t.elapsed();
                report.files.push(path);
                report.pages += w[1] - w[0];
                progress(format!("Part {}: pages {}–{}", i + 1, w[0] + 1, w[1]));
            }
        } else {
            let bounds: Vec<_> = v.windows(2).map(|w| (w[0], w[1])).collect();
            for (chunk, group) in bounds.chunks(4).enumerate() {
                let docs: Vec<Result<Document>> = group
                    .par_iter()
                    .map(|&(a, b)| subset(&sources, a, b))
                    .collect();
                for (j, ((a, b), doc)) in group.iter().zip(docs).enumerate() {
                    let i = chunk * 4 + j;
                    let path = part_path(&output, i);
                    let mut doc = doc?;
                    let t = Instant::now();
                    save(&mut doc, &path)?;
                    report.write_time += t.elapsed();
                    report.files.push(path);
                    report.pages += b - a;
                    progress(format!("Part {}: pages {}–{}", i + 1, a + 1, b));
                }
            }
        }
    }
    if let Some(mut doc) = single {
        progress(format!("Writing {} pages…", report.pages));
        let t = Instant::now();
        save(&mut doc, &output)?;
        report.write_time += t.elapsed();
        report.files.push(output);
    }
    report.build_time = build_start.elapsed().saturating_sub(report.write_time);
    let input_bytes: u64 = files
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .sum();
    let output_bytes: u64 = report
        .files
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .sum();
    progress(format!(
        "Timing: read/parse {:.3}s | build {:.3}s | write {:.3}s",
        report.read_time.as_secs_f64(),
        report.build_time.as_secs_f64(),
        report.write_time.as_secs_f64()
    ));
    progress(format!(
        "Size: {:.2} MiB input → {:.2} MiB output",
        input_bytes as f64 / 1048576.,
        output_bytes as f64 / 1048576.
    ));
    Ok(report)
}
