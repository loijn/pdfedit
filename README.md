# Paperflow 0.4.0 — native Rust PDF and XML workbench
An independent Windows PDF and XML utility written in Rust, with a graphical app and optional command-line program. It does not use PDFsam's code, copy its interface, or require Java.

## What's new in 0.4.0
- **Merge XML** is a new, independent operation with its own queue, XML file picker, drag-and-drop, filename sorting, manual ordering, and XML output picker. Switching between PDF and XML retains each input queue.
- Writes a single well-formed XML 1.0 document in UTF-8. By default the root is `MergedDocuments` with one `Document filename="…"` child per source. Each original root, namespace declaration and its contents are kept intact. Uncheck **Include source filenames** to nest original roots directly beneath `MergedDocuments`.
- Validates every input before committing the output. Invalid XML, DTDs, unsupported encodings and existing outputs are rejected. The file is saved through a non-overwriting temporary-file commit. UTF-8 (with or without BOM) and BOM-marked UTF-16 LE/BE are supported. Source XML declarations and BOMs are omitted; original XML bodies are transcoded to UTF-8 without normalizing the element content, whitespace or values.
- Original electronic invoice signatures and source-specific schemas are not certified valid when nested. Keep the originals. The combined file is a generic container, not a MISA or tax-portal import format. No OCR is included.

## PDF features retained from 0.3.0
- Merge automatically sorts filenames in numerical order (1.pdf, 2.pdf, 10.pdf). Manual up/down moves disable sorting; re-enable the checkbox to sort the current queue.
- Optional printed table of contents at the front of the merged document, with full filenames, actual output page numbers, clickable entries, and automatic pagination. The embedded DejaVu Sans font supports Vietnamese text. Characters unsupported by the font show a replacement glyph and a warning.
- Optional sidebar bookmarks for each filename and for the contents page.
- Merge preserves embedded file attachments (including invoice XML) and original XMP streams as attachments. The generated Paperflow-source-metadata.txt attachment records each original filename, output start page, source Info dictionary values, original text-string bytes, and attachment names. Repeated attachment names are made unique. Common author, subject and keyword strings are retained in the merged PDF's Info dictionary when identical in every source.
- Grouped, specific compatibility warnings, rather than repeating the same generic message for every input.
- Detailed read/parse, build and write timings and input/output sizes. Buffered output reduces small filesystem writes; source page streams are copied rather than rasterized. Changes in speed depend on input size, PDF structure and computer.
- All four merge checkboxes are enabled initially in the GUI. The command line preserves supplied input order and omits TOC unless requested; metadata preservation is on by default.

## Run on Windows 10/11 x64
1. Extract the release ZIP normally.
2. Open **paperflow.exe**.
3. Select a PDF operation or Merge XML. Add matching files or drag them into the window, and verify the queue order.
4. Select a new output PDF or XML, or an existing folder for splits. Use an empty folder for split jobs.
5. Click the operation button. Open output opens the destination folder; consult the activity log for details.
No installer, Java, account, network connection or background service is required. The executable is unsigned and uses OpenGL with the system graphics driver.

## Operations
- Merge XML: combine complete XML documents beneath a single root, optionally labeling sources with filenames.
- Merge: concatenate PDFs, with natural sort, table of contents, bookmarks and metadata options.
- Split every N pages, split after listed pages, split at an outline level, or split by maximum serialized size (MiB). A single page exceeding the requested maximum remains a whole page and produces a warning.
- Extract: supports ordered, deduplicated ranges such as all, odd, even, 1,3-5,8-, and descending ranges like 5-2.
- Rotate: alters page rotation without rasterization.
- Alternate mix: interleave groups of pages from two PDFs, optionally reverse the second, and retain remaining pages.
- Insert back pages: interleave equal-length front/back scan PDFs, optionally reversing the backs.

## XML output example
```xml
<?xml version="1.0" encoding="UTF-8"?>
<MergedDocuments>
<Document filename="1.xml">
<Invoice><Number>000001</Number></Invoice>
</Document>
<Document filename="2.xml">
<Invoice><Number>000002</Number></Invoice>
</Document>
</MergedDocuments>
```
The original element names and schema are not guessed or changed. Multiple input root types and namespaces are supported. XML 1.1, DTDs/entity declarations, and legacy encodings are refused rather than silently converted or expanded. No remote entities are fetched. Source documents are processed one at a time. The optional filename wrappers add provenance and are not a domain-specific invoice schema.

## Metadata and document integrity
- Preserve the original invoice PDFs and original XML files. Rebuilding a PDF is not a way to preserve the legal validity of digital signatures, and a newly merged PDF is not certified as PDF/A or an original signed e-invoice.
- Source metadata is retained as a readable manifest and original XMP as separate embedded files, not merged into a single XMP packet. Document-level attachments are copied where supported; this does not guarantee preservation of every PDF feature or dictionary. External attachments are not fetched.
- Original outline trees, accessibility structure tags, named destinations, layer settings and certain document-level structures may not be retained; grouped warnings identify detected features. Links to omitted pages may be invalid. Interactive forms in rebuilt PDFs and password-protected PDFs requiring a password are unsupported.
- The embedded TOC font adds approximately 0.37 MiB to merged files. Source metadata and attachments can add further size. Disable these options if not needed.
- Split, extract, mix and back-pages rebuild pages without the new merge-only metadata preservation option. Rotation modifies the original document structure in a new PDF and can invalidate signatures.
- No source files or existing output files are overwritten. Multi-output jobs can leave completed parts if a later part fails.

## Command line examples (PowerShell)
```
.\paperflow-cli.exe --help
.\paperflow-cli.exe merge-xml combined.xml --sort-natural 10.xml 1.xml 2.xml
.\paperflow-cli.exe merge-xml direct.xml --no-filenames 1.xml 2.xml
.\paperflow-cli.exe merge result.pdf --toc --bookmarks --sort-natural 10.pdf 1.pdf 2.pdf
.\paperflow-cli.exe merge result.pdf --no-metadata first.pdf second.pdf
.\paperflow-cli.exe extract selected.pdf "1,3-5" input.pdf
.\paperflow-cli.exe rotate turned.pdf 90 all input.pdf
.\paperflow-cli.exe split-every C:\output 5 input.pdf
```

## Build from source
Install stable Rust with Cargo and Windows MSVC C++ build tools. From the source folder:
```
cargo build --release --locked --bins
```
For GNU use a matching MinGW toolchain and cargo build --release --locked --target x86_64-pc-windows-gnu --bins.

## Validation
- XML tests independently parse the merged file and check numerical order, UTF-8/BOM/UTF-16, namespaces, unchanged source root strings and invoice values, CDATA, signature warning, filename escaping, optional filename wrappers, malformed XML/DTD refusal, no-clobber and atomic failure. The GUI test verifies independent PDF/XML queues and correct XML operation selection.
- Windows x64 GUI and console executables were cross-compiled; their PE architecture and binary types were checked. The native Windows runtime and file dialogs were not directly executed here.
- Native Linux Rust tests and headless egui interaction tests were run. The GUI preview is rendered from actual egui draw data, not a Windows screenshot.
- Independent Python tests (ReportLab, PyMuPDF and pypdf) checked all nine PDF operations, pixel-identical source pages, output order, bookmarks, rotations, size caps and overwrite refusal.
- A synthetic 11-invoice fixture matched the reported workload (23 source pages, 24 with TOC). Every original page was pixel-identical after merging, numerical ordering was correct, all 11 contents links pointed to the correct pages, and 11 XML invoice attachments and 11 XMP streams matched the original bytes. Vietnamese filenames, multiple TOC pages and opt-outs were verified.
- The tests are in tests/validate_outputs.py, tests/validate_v3.py and tests/validate_xml.py. The fixture documents are synthetic, not your actual invoices. No direct timing comparison on your PC was available.

The bundled DejaVu Sans font license is included with the source assets and third-party notices.
