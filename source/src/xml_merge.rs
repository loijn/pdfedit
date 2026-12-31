//! Merge full, independent XML documents without guessing at their schemas.
//! Retain each decoded document body (not reserialized element-by-element).
use crate::engine::Report;
use anyhow::{anyhow, bail, ensure, Context, Result};
use quick_xml::{events::Event, Reader};
use std::{
    borrow::Cow,
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    time::Instant,
};
use tempfile::NamedTempFile;
use xml::reader::{ParserConfig2, XmlEvent};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    Utf8,
    Utf16Le,
    Utf16Be,
}

fn decode(data: &[u8]) -> Result<(Cow<'_, str>, Encoding)> {
    ensure!(
        !data.starts_with(&[0xff, 0xfe, 0, 0]) && !data.starts_with(&[0, 0, 0xfe, 0xff]),
        "UTF-32 XML is unsupported; convert it to UTF-8 first"
    );
    let (body, encoding) = if data.starts_with(&[0xff, 0xfe]) {
        (&data[2..], Encoding::Utf16Le)
    } else if data.starts_with(&[0xfe, 0xff]) {
        (&data[2..], Encoding::Utf16Be)
    } else if data.starts_with(&[0xef, 0xbb, 0xbf]) {
        (&data[3..], Encoding::Utf8)
    } else {
        (data, Encoding::Utf8)
    };
    let text = match encoding {
        Encoding::Utf8 => Cow::Borrowed(
            std::str::from_utf8(body)
                .context("XML is not valid UTF-8; save it as UTF-8 or BOM-marked UTF-16")?,
        ),
        Encoding::Utf16Le | Encoding::Utf16Be => {
            ensure!(body.len() % 2 == 0, "Incomplete UTF-16 code unit");
            let chars = body
                .chunks_exact(2)
                .map(|c| {
                    if encoding == Encoding::Utf16Le {
                        u16::from_le_bytes([c[0], c[1]])
                    } else {
                        u16::from_be_bytes([c[0], c[1]])
                    }
                })
                .collect::<Vec<_>>();
            Cow::Owned(String::from_utf16(&chars).context("Invalid UTF-16 text")?)
        }
    };
    Ok((text, encoding))
}
fn validated_body(data: &[u8]) -> Result<(Cow<'_, str>, bool)> {
    let (text, encoding) = decode(data)?;
    let mut reader = Reader::from_str(&text);
    let mut body_start = 0;
    loop {
        let start = reader.buffer_position();
        match reader.read_event().context("Malformed XML syntax")? {
            Event::Decl(decl) => {
                ensure!(start==0 && body_start==0,"XML declaration must appear once at the beginning");
                ensure!(decl.version()?.as_ref()==b"1.0","Only XML 1.0 documents can be merged");
                if let Some(enc)=decl.encoding() {
                    let enc=enc?;
                    let enc=std::str::from_utf8(&enc)?.to_ascii_lowercase();
                    let compatible=match encoding{
                        Encoding::Utf8=>matches!(enc.as_str(),"utf-8"|"utf8"|"us-ascii"|"ascii"),
                        Encoding::Utf16Le=>matches!(enc.as_str(),"utf-16"|"utf-16le"),
                        Encoding::Utf16Be=>matches!(enc.as_str(),"utf-16"|"utf-16be"),
                    };
                    ensure!(compatible,"Unsupported or inconsistent XML encoding {enc}; convert to UTF-8 first");
                    if matches!(enc.as_str(),"us-ascii"|"ascii") {ensure!(text.is_ascii(),"ASCII declaration contains non-ASCII characters");}
                }
                body_start=reader.buffer_position() as usize;
            }
            Event::DocType(_) => bail!("DOCTYPE/DTD declarations are unsupported; external and custom entities are never loaded"),
            Event::Eof=>break,
            _=>{}
        }
    }
    // A second, namespace-aware parser checks document well-formedness,
    // declarations, attributes, entity references and a single root element.
    // The lexical DOCTYPE check above prevents even internal entity expansion.
    let mut roots = 0;
    let mut depth: usize = 0;
    let mut signed = false;
    // Parse the original XML (including its declaration) for full validation.
    let config = ParserConfig2::new().allow_multiple_root_elements(false);
    for item in config.create_reader(data) {
        match item.context("XML is not well-formed")? {
            XmlEvent::StartElement { name, .. } => {
                if depth == 0 {
                    roots += 1;
                }
                depth += 1;
                ensure!(depth <= 4096, "XML nesting is too deep");
                if name.local_name == "Signature"
                    && name.namespace.as_deref() == Some("http://www.w3.org/2000/09/xmldsig#")
                {
                    signed = true;
                }
            }
            XmlEvent::EndElement { .. } => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| anyhow!("Unmatched XML end tag"))?;
            }
            XmlEvent::Characters(t) | XmlEvent::CData(t) if depth == 0 => ensure!(
                t.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n')),
                "Text outside the document root"
            ),
            _ => {}
        }
    }
    ensure!(
        roots == 1 && depth == 0,
        "Each source must have exactly one complete XML root"
    );
    let body = match text {
        Cow::Borrowed(t) => Cow::Borrowed(&t[body_start..]),
        Cow::Owned(mut t) => {
            t.drain(..body_start);
            Cow::Owned(t)
        }
    };
    Ok((body, signed))
}

fn escape_attribute(s: &str) -> Result<String> {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' => out.push_str("&#x9;"),
            '\n' => out.push_str("&#xA;"),
            '\r' => out.push_str("&#xD;"),
            c if c < '\u{20}' || matches!(c, '\u{fffe}' | '\u{ffff}') => {
                bail!("A filename has a character that cannot be represented in XML")
            }
            c => out.push(c),
        }
    }
    Ok(out)
}
pub fn merge(
    files: Vec<PathBuf>,
    output: PathBuf,
    include_filenames: bool,
    progress: impl Fn(String) + Sync,
) -> Result<Report> {
    ensure!(!files.is_empty(), "Add at least one XML file");
    ensure!(
        output
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("xml")),
        "Choose an output filename ending in .xml"
    );
    ensure!(
        !output.exists(),
        "Output already exists: {}",
        output.display()
    );
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    ensure!(
        parent.is_dir(),
        "Output directory does not exist: {}",
        parent.display()
    );
    let started = Instant::now();
    let mut report = Report::default();
    let mut tmp = NamedTempFile::new_in(parent)?;
    let mut bytes = 0u64;
    let mut signed = Vec::new();
    progress(format!("Reading {} input XML file(s)…", files.len()));
    {
        let mut writer = BufWriter::with_capacity(256 * 1024, tmp.as_file_mut());
        let t = Instant::now();
        writeln!(writer, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>")?;
        writeln!(writer, "<MergedDocuments>")?;
        report.write_time += t.elapsed();
        for path in &files {
            let t = Instant::now();
            ensure!(
                path.extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("xml")),
                "Expected an XML file: {}",
                path.display()
            );
            let data = fs::read(path).with_context(|| format!("Reading {}", path.display()))?;
            bytes += data.len() as u64;
            let (body, has_signature) = validated_body(&data)
                .with_context(|| format!("Invalid or unsupported XML: {}", path.display()))?;
            let filename = path.file_name().unwrap_or_default().to_string_lossy();
            if has_signature {
                signed.push(filename.to_string());
            }
            report.read_time += t.elapsed();
            progress(format!("{filename}: validated"));
            let t = Instant::now();
            if include_filenames {
                writeln!(
                    writer,
                    "<Document filename=\"{}\">",
                    escape_attribute(&filename)?
                )?;
            }
            writer.write_all(body.as_bytes())?;
            // Newlines are outside the original root elements; the root subtree
            // itself is never reindented or altered.
            writer.write_all(b"\n")?;
            if include_filenames {
                writer.write_all(b"</Document>\n")?;
            }
            report.write_time += t.elapsed();
            report.xml_documents += 1;
        }
        let t = Instant::now();
        writer.write_all(b"</MergedDocuments>\n")?;
        writer.flush()?;
        report.write_time += t.elapsed();
    }
    let t = Instant::now();
    tmp.persist_noclobber(&output)
        .map_err(|e| e.error)
        .with_context(|| format!("Saving {}", output.display()))?;
    report.write_time += t.elapsed();
    report.build_time = started
        .elapsed()
        .saturating_sub(report.read_time + report.write_time);
    if !signed.is_empty() {
        report.warnings.push(format!("{} source XML file(s) contain digital signature elements. Their original signature validity is not guaranteed after nesting; retain the original files.",signed.len()));
    }
    let size = fs::metadata(&output)?.len();
    progress(format!(
        "Timing: read/validate {:.3}s | build {:.3}s | write {:.3}s",
        report.read_time.as_secs_f64(),
        report.build_time.as_secs_f64(),
        report.write_time.as_secs_f64()
    ));
    progress(format!("Size: {bytes} bytes input → {size} bytes output"));
    report.files.push(output);
    Ok(report)
}
