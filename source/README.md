# Paper 0.16.1 — native Rust PDF, image and XML workbench
An independent Windows PDF, image and XML utility written in Rust, with a graphical app and optional command-line program. It does not use PDFsam's code, copy its interface, or require Java.

## What's new in 0.16.1
- Refined the Rotate pages sidebar glyph with a pixel-aligned circular arc, rounded tail, and one symmetric tangent arrowhead at small sizes.
- No operation or processing changes.

## What's new in 0.16.0
- Connected clockwise rotation glyph, animated Appearance hover, and idle-fading scrollbars in reserved gutters.
- Full-width, evenly spaced settings choices; longer labels wrap at their normal font size, including Vietnamese.
- All-in-one per-user Windows setup, Start menu shortcut and standard Apps & features uninstall entry. The unsigned setup may still trigger Windows security warnings; no security setting is changed.

## What's new in 0.15.0 — Paper
- New app and executable names, with matching Windows icons, per-executable version information and a new Windows shell identity. Existing Paperflow appearance preferences are read as a fallback.
- Scrollbars have a dedicated gutter and theme-aware colors; the rotation arrow is a single connected vector.
- Appearance highlights only when open, and fades/slides out on closure. Operation titles no longer have generic subtitles.

## What's new in 0.14.1 — seamless comparison tiles and flat brand
- Fixed bright lines between refined image comparison tiles at fractional zoom. Each tile is composited against the same white backdrop, includes a 2-pixel source bleed for seamless bilinear sampling, and shares exact boundary coordinates with neighbouring tiles. No per-tile white rectangle or outline is drawn. PDF tile boundaries also use shared endpoints. The existing parallel, progressive, cancellable renderer and bounded caches remain.
- A completely flat mint monogram replaces the previous shaded logo. The sidebar uses the unboxed mark directly on its background, with exact-size antialiased alpha coverage and no surrounding rim or shadow. The executable and window/taskbar icons use the same flat monogram on a solid deep-teal tile, with seven independently sampled icon sizes. Editable SVG assets are bundled.
- Exported image and PDF pixels, quality settings, document processing and compression behavior remain unchanged.

## What's new in 0.14.0 — faster progressive previews and sharper icons
- The original comparison overview renders concurrently with actual compression, and original source pixels can be reused when changing compression settings if the source file is unchanged. The real temporary compressed file is still used, with actual measured size and savings. Both sides of PDF page navigation render concurrently; recently visited overview pairs are cached under a 48 MiB GPU budget.
- Comparison starts with a modest 1200-pixel overview. PDF detail is rendered at physical display resolution in visible, center-prioritized tiles using the existing 3x supersampling; image details use cached full-resolution preview pixels (up to the existing 4096-edge / 12 MP limit). Only visible tiles are uploaded, under a 64 MiB detail texture budget. Zoom/pan uses the existing immediate GPU texture transforms.
- Split and Rotate use two independent render workers with a latest-view queue, 45 ms settling instead of 140 ms, stable pixel-aligned tile coordinates, cached visible tiles and cancellation of obsolete render requests. The Windows renderer uses lossless BMP for opaque PDF tile transport when supported, falling back to PNG; native async rendering can be cancelled. Linux tests cancel the cropped renderer subprocess. Export quality and operations are unchanged.
- The original vector monogram has a cleaner silhouette. The sidebar icon is antialiased at the actual DPI-scaled physical size instead of minifying an oversized texture; the main window uses a dedicated 64-pixel icon, and both Windows executables include the seven-resolution ICO (16–256 px). If Explorer displays an old cached icon after replacing an executable, extract the new version to a fresh folder.

## What's new in 0.13.0 — continuous curves, Inter and a new identity
- Fields now have a single animated outer focus outline; native editing, selection, keyboard navigation and numeric input remain available.
- Shared continuous quintic corner geometry, with a consistent radius hierarchy for cards, controls, menus, previews and gallery tiles. Square PDF pages and original image pixels are unaffected.
- Inter Regular and Bold are embedded, with Vietnamese glyphs and DejaVu fallback for less common characters. The font license is bundled.
- The original vector folded-paper ribbon monogram is used in the app and both Windows executables. The editable SVG and multi-resolution ICO are included in the source assets.
- The Appearance menu follows the same spacing, palette, corners and animated control styling as the rest of the app. Short eased hover, press, focus and selection transitions extend across buttons, checkboxes, sliders, text/numeric fields, menu and modal entry, rows, color swatches, navigation, drop zones and status feedback. Native file dialogs and system-managed window decorations remain platform-styled.

## What's new in 0.12.0 — Appearance and comparison zoom
- One **Appearance** submenu replaces the separate language and theme rows in the sidebar. It contains Light/Dark mode, English/Vietnamese, and 12 accent palettes. Settings are remembered locally on Windows (existing preferences are retained). The selected palette applies throughout the app without recoloring PDF pages or image pixels, and safety warnings retain their semantic colors.
- Ctrl + wheel in either comparison pane now uses egui's zoom input channel, keeping both views synchronized and zooming toward the pointer. Ordinary scrolling pans, dragging still pans, and Fit, 1:1 and plus/minus remain available. The existing fit-to-1600% zoom range and preview resolution limits are unchanged.

## What's new in 0.11.0 — Vietnamese interface, information popups and thumbnail gallery
- **Switch language** is directly above the light/dark mode control in the sidebar. Switch between English and Vietnamese without resetting the selected tool, queued files or settings. The choice is remembered on Windows. Vietnamese labels use a bundled font fallback. Windows-owned dialogs, some third-party diagnostic details, and the optional command-line program may still use English. The page-range syntax and actual document contents are unchanged.
- Animated **i** information popups now appear throughout settings, split/rotate editors and output controls. Explanatory text stays accessible without crowding the main layout; important quality and safety warnings remain visible.
- Compress images now uses a scrollable gallery of original-picture thumbnails, rather than file-only rows. A single input gets a larger thumbnail; batches use responsive cards with filenames, sizes, reorder and remove controls. Visible thumbnails are decoded on a background worker, with orientation and aspect ratio preserved and up to 960 pixels on the long edge. The cache has a 48 MiB texture budget. These thumbnail limits do not affect compression output.
- The existing before/after compression comparison layout, zoom and processing behavior are retained, with Vietnamese labels when the language is switched. All previous operations and both themes remain available.

## What's new in 0.10.0 — metadata controls and compression comparison
- **Strip metadata** is an optional, independent checkbox for both PDF and image compression, including lossless and lossy modes. Off by default. Supported JPEG EXIF/XMP/IPTC/comments and PNG descriptive text/time/EXIF data are removed while preserving orientation, ICC/color and other display-critical data. PDFs remove document Info, standard XMP metadata references and supported embedded JPEG descriptive metadata. Bookmarks, page content and attachments are retained. This is not a complete privacy sanitization tool: unknown/private metadata, attachment contents and visible personal information may remain. Unsupported image formats may be unchanged; signed/encrypted PDFs and protected JPEG/PNG containers are not stripped.
- **Preview comparison…** opens a synchronized side-by-side view using the actual result produced by the compression engine in a temporary folder. Choose a queued file, inspect PDF pages with Previous/Next, and compare file size and savings. Ctrl+wheel, zoom buttons, Fit, 1:1 preview pixels and drag-to-pan are shared between both panes. Change compression or metadata settings and click Update preview to regenerate. Closing releases the temporary result; export still runs the normal compression job. Image comparison uses the first frame; preview resolution is bounded (up to 3072 pixels for PDF, 4096 for images, subject to the GPU and 12 MP image-preview cap). Zooming beyond rendered detail magnifies those preview pixels; the actual saved image is not downscaled by preview.
- Lengthy compression explanations are now behind a compact animated **i** icon. Artifact warnings stay visible. The metadata checkbox, comparison controls, information icon, quality sliders, input focus outlines and page-navigation controls use matching short hover/press/selection transitions in both light and dark themes.
- Original inputs remain untouched. Normal compression never produces an output larger than the original; when requested metadata has been removed, the result is retained even if a PDF becomes slightly larger. Output size and savings are based on the actual generated file.

## What's new in 0.9.0 — compression, speed and dark mode
- Lossless JPEG entropy optimization now rewrites Huffman codes while preserving quantized coefficients, sampling, resolution, scan structure, EXIF/ICC and other application segments. Supports conventional 8-bit sequential/baseline and progressive Huffman JPEGs, including restart markers, grayscale and CMYK. Already optimized JPEGs may not shrink; malformed/unsupported, multi-picture, authenticity-marker and trailing-payload JPEGs are kept unchanged. PDF DCT image streams use the same lossless optimizer.
- PDF compression has **Lossless**, **Balanced** and **Maximum** presets instead of a JPEG quality slider. Lossless preserves the original decoded streams and embedded image coefficients. Balanced (internal image quality 80) and Maximum (45) reduce only eligible embedded raster image detail, including simple indirect and ICCBased RGB/gray color spaces; original text, vector graphics, geometry and color-profile references remain. Stronger modes explicitly warn about artifacts. They are not target-size modes. Signed or encrypted PDFs are left unchanged when readable. For archival/signed documents retain originals.
- Image compression keeps a separate optional quality slider; the default is lossless. PNGs, and verified BMP/PNM-to-PNG conversion, are still supported. Unsupported formats remain unchanged. The status and per-file log distinguish no-reduction cases from actual savings. Outputs are never larger than their inputs.
- Dark mode is toggled at the bottom of the sidebar; the preference is remembered in local app settings on Windows. All app panels, text, controls, alerts and page list/preview surrounds follow the theme, while the document page itself keeps its original appearance.
- Faster zlib backend, bounded parallel compression for batches and independent PDF streams, cached split plans and sorted page lists (recomputed only when needed), linear boolean page partitions, faster page-range membership, reduced PDF stream dictionary cloning, skipped redundant oversize-singleton serialization, and zero-copy UTF-8 XML bodies. Small split parts remain sequential after benchmarks showed thread scheduling overhead; larger independent parts use bounded parallel assembly. Existing direct JPEG/PNG image-to-PDF paths, visual fidelity, PDF selection behavior, XML validation and no-overwrite protections remain.
- Synthetic Linux release benchmarks versus 0.8.0: eight lossless PNG compressions 0.368s → 0.166s (2.22×); mixed 56-image conversion 0.403s → 0.309s (1.31×); 60 XML merge 0.060s → 0.048s (1.25×). A synthetic 12.49 MB unoptimized JPEG shrank to 10.80 MB (13.52%) with exact decoded pixels. These are machine-specific tests, not guaranteed savings or timings for every input. Raw benchmark trials are included in source/tests/benchmark_v09_results.json.

## What's new in 0.8.0 (historical) — Edit, compression, and sorting
- The **Edit** section contains Rotate pages, Compress PDFs, and Compress images. Extract is no longer a separate GUI tool; Custom split handles page selection and the existing CLI extract command remains available.
- Rotate now shares the detailed, zoomable page preview. The preview shows the proposed rotation on selected pages without changing the source. The page list can show rotated or unchanged pages first.
- All Split page lists support ascending or descending page order; modes with known output boundaries can also sort by output part number, by part size, or display only part starts. Custom split also sorts kept/removed pages first. These are viewing controls only and do not reorder output. File-size split boundaries are not known before processing. A document with no outline now displays "No bookmarks detected".
- Batch compression writes each output separately with a _compressed suffix, adding a number if that filename exists. Originals remain untouched. If an optimized result is not smaller, the original bytes are copied instead. The activity log shows sizes and savings.
- **Lossless (default):** PDF stream recompression and deduplication of identical image streams without rasterizing pages; signed or encrypted PDFs are left untouched. PNG is recompressed while preserving pixels and ancillary chunks. BMP/PNM may convert to PNG only after pixel/depth verification. Other image formats, including JPEG and TIFF, are copied unchanged when no supported lossless optimization is available.
- **JPEG quality (optional):** optimizes eligible JPEGs, opaque 8-bit PNGs and eligible simple embedded PDF images. Text and vector content are not converted to images. The quality setting is not a target file size; lower quality permits stronger compression, with artifact/legibility warnings at aggressive settings. Transparent/animated PNGs fall back to lossless, and unsupported cases are copied unchanged. Format conversion may change format-specific metadata. Signed files should be retained as originals.
- Compression is limited to 512 MiB input files, with bounded 128 MiB stream inflation; larger or unsupported streams are not aggressively recompressed. File sizes and savings vary.

## What's new in 0.7.0 — high-detail previews and animated controls
- The preview now starts with a modest whole-page bitmap, then independently renders only the visible areas directly from the original PDF. Detail tiles are at most 512 physical pixels per edge, with a two-pixel bleed to avoid seams. Native Windows renders each tile at 3× the physical resolution per axis, resolves it with 3×3 area sampling, and displays it on the aligned physical-pixel grid without additional texture filtering. If 3× fails, it retries at 2× and then 1×. No giant zoom-level page bitmap is needed.
- A 32 MiB whole-page cache and 64 MiB detail tile cache replace the previous 192 MiB whole-page cache. Renders run one at a time on a background worker; the base stays visible while sharper detail arrives. These are texture budgets, not process RAM guarantees. On extremely large displays, only a bounded number of central detail tiles are requested. On a renderer failure, the base remains available. Raster scans cannot gain missing source detail.
- **All five Split modes** share the large clipped preview, page navigation, Ctrl+wheel zoom, and right-hand list. Every N pages and After pages show output part numbers; By bookmarks uses the same bookmark boundaries as the processing engine. By file size previews source pages; exact part boundaries depend on serialization and are calculated during the split. Only Custom split has keep/remove checkboxes. A single selected source PDF is shared within the Split section.
- Shared hover, press, and selection transitions apply to action buttons, sidebar navigation, row controls, checkboxes, choice chips, zoom navigation and dropdown controls. The original teal/slate design is retained. Both executables embed a seven-size Windows icon resource, and the GUI window uses the same artwork.
- Preview changes do not alter the saved PDF objects. Existing tools, output options, and faster image conversion remain available; no OCR.

## What's new in 0.6.0 — higher-resolution PDF previews
- Custom split renders each preview at **1.5× the width and height** of the v0.5.5 target resolution at the same zoom and display DPI, providing up to 2.25× as many pixels. The page stays the same size on screen, with no mipmap filtering.
- The preview limits increase from 8192 to 12,288 pixels on the longest edge and from 16 to 36 megapixels, subject to the graphics device's texture-size limit. The five-page cache also has a 192 MiB texture budget. The active page is refreshed asynchronously after zoom settles; higher resolution may take longer to render, especially at extreme zoom. Source scans still cannot gain detail they did not contain.
- Continuous Ctrl + wheel zoom, cursor-centered navigation, clipping fixes, and all previous tools and optimizations are retained. Saving pages preserves their original PDF objects, not the higher-resolution preview.

## What's new in 0.5.5 — sharper PDF previews and continuous zoom
- Hold Ctrl and scroll over the page to zoom smoothly toward the pointer, from 10% to 800% of fit width. Normal wheel scrolling pans the page; drag the page or use the scrollbars to move around. Fit page, Fit width, and common zoom percentages remain available from the dropdown. Ctrl-wheel over the right-hand page list does not change PDF zoom.
- Removed mipmap filtering from PDF page textures. Render near the actual physical screen resolution, accounting for Windows DPI. After a short pause in zooming, rerender the active page at the new resolution; the old preview stays visible in the meantime. Render again when zooming out to avoid unnecessarily downscaling a large texture.
- Preview resolution is bounded by the GPU texture limit, an 8192-pixel long edge, and a 16-megapixel target budget. Very high zoom or low-resolution scan content can still look pixelated; this is not OCR or restoration. At most five recently rendered pages are cached, with an additional 128 MiB texture budget; the active render is asynchronous.
- Original PDF objects are still retained in the output. All other tools and previous clipping fixes remain in place.

## What's new in 0.5.4 — refined Custom split layout
- Fixed-size preview and page-list viewports, with inset clipping and dedicated non-overlay scrollbar space. Fit page always displays the complete page with no scrollbar. Zoomed pages are confined to the inner viewing rectangle while scrolling or resizing.
- Consistent card corners, button sizes, navigation icons, page-row spacing, square teal checkboxes, and clear selected-page/keep/remove states. The output controls remain outside the preview area.
- GPU mipmap filtering makes downscaled PDF previews smoother. Preview rendering remains asynchronous and the recent-page cache remains limited to five pages; saved PDFs are built from original PDF objects, not screenshots.
- Other tools, PDF output semantics, and the faster image conversion engine are unchanged.

## What's new in 0.5.3 — larger Custom split preview
- Dedicated two-pane editor: a large preview occupies the majority of the workspace, with a scrollable page list to its right. Click page names to inspect them without changing the keep/remove selection; use checkboxes to keep or remove pages. Keep all, Remove all and Invert are still available.
- Navigate with the previous/next buttons or enter a page number. Choose Fit page, Fit width, 150% width or 200% width; scroll the enlarged preview to inspect details.
- Page images render asynchronously at up to 2000 pixels on the longest side. Only the active page is requested, with at most five recently rendered pages cached. Page selection remains available if preview rendering fails.
- The output path and save action stay accessible at the bottom, and Activity is available in a separate window. The saved PDF still uses original page objects rather than preview images.
- All earlier operations, including accelerated Images to PDF, remain available.

## What's new in 0.5.2 — faster Images to PDF
- Standard grayscale and RGB/YCbCr JPEGs are embedded using their original compressed pixel data, without decoding and re-encoding. All eight EXIF orientations are handled by PDF transformation matrices. JPEG application metadata other than JFIF and Adobe color-transform markers, and comments, is stripped as in the previous raster-based workflow.
- Compatible non-interlaced, 8-bit opaque grayscale/RGB PNGs reuse their original IDAT data and a PDF PNG predictor. Chunk CRCs and decompressed row lengths/filter types are validated. Images with alpha, palettes, uncommon encodings and other supported formats use the normal decoder and lossless RGB fallback. No lower-quality JPEG conversion is used.
- Fallback image decoding and encoding runs in bounded ordered batches of up to four worker threads, using faster lossless zlib compression instead of maximum-level compression. The input order remains unchanged. Fallback files may be somewhat larger.
- The document queue renders only visible rows, instead of laying out every file on every UI frame. Processing logs show image counts, direct embedding/fallback mode and preparation/assembly/write timing.
- Benchmark on the same synthetic 56-file JPEG workload (1240×1754 pixels per image, 35.05 MiB input) in the Linux development environment: v0.5.1 105.11 seconds and 96.77 MiB PDF; v0.5.2 0.36 seconds and 35.08 MiB PDF. A 56-file mixed JPEG/opaque-PNG workload took 0.82 seconds in the new build. These are synthetic local measurements, not guarantees for Windows, network storage, or every format. Native Windows preview and codec paths remain untested on Windows.
- All existing PDF, Custom split, XML and image-conversion options remain available. No OCR.

## What's new in 0.5.1
- The visual page picker is now **Custom split**, located in the **SPLIT** sidebar section. Choose one PDF, review its page previews, choose what to keep or remove, and save the kept pages as one new PDF. All previous PDF, XML, and image operations remain unchanged.

## What's new in 0.5.0
- **Custom split (formerly Manage pages):** open one PDF, see a scrollable grid of page thumbnails, click individual pages to keep or remove, or use Keep all / Remove all / Invert. The count updates as pages are selected. Choose a destination and save a new PDF in original page order.
- Thumbnails are rendered on demand in the background using the native Windows PDF rendering API (Windows 10/11). If preview rendering is unavailable, page numbers remain selectable with a warning. The edited file is assembled from original PDF objects, not rendered thumbnails; text, fonts, and source page content remain selectable if originally selectable.
- **Images to PDF:** mixed-format batch conversion, natural filename sorting and manual order; one page per image, A4 with automatic landscape/portrait orientation or image-size pages. Input aspect ratios are preserved without cropping, EXIF orientation is applied, and transparency is composited onto white. Compatible compressed images are embedded directly; other image streams use lossless compression rather than lower-quality JPEG re-encoding.
- Built-in Rust codecs handle JPEG/JPG, PNG, BMP, TIFF, ICO, PNM (PPM/PGM/PBM/PAM), TGA, DDS, HDR and farbfeld. Additional formats including GIF, WebP, AVIF, HEIC/HEIF, JPEG XR and RAW depend on native Windows codecs installed on the computer. Not every image format or variant can be decoded; unsupported files stop the operation with an error. The first frame/image is used for animated or multi-image inputs; original color profiles, metadata and high bit depth are not guaranteed to be retained. There is a 100-megapixel safety limit per image.
- Separate queues for standard PDF tools, Custom split, Images to PDF, and Merge XML. No OCR. Existing PDF and XML functionality is retained.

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
2. Open **paper.exe**.
3. Select a PDF operation, Custom split, Images to PDF, Merge XML, or compression. Add matching files or drag them into the window, and verify the queue order.
4. Select a new output PDF or XML, or an existing folder for splits or compression. Use an empty folder for split jobs.
5. Click the operation button. Open output opens the destination folder; consult the activity log for details.
No installer, Java, account, network connection or background service is required. The executable is unsigned and uses OpenGL with the system graphics driver.

## Operations
- Custom split: visually pick pages to retain from one PDF. Save to a new PDF without rasterizing the source pages.
- Images to PDF: combine decoded raster images into a single PDF with one page per input image.
- Merge XML: combine complete XML documents beneath a single root, optionally labeling sources with filenames.
- Merge: concatenate PDFs, with natural sort, table of contents, bookmarks and metadata options.
- Split every N pages, split after listed pages, split at an outline level, or split by maximum serialized size (MiB). A single page exceeding the requested maximum remains a whole page and produces a warning.
- Extract (CLI only): supports ordered, deduplicated ranges such as all, odd, even, 1,3-5,8-, and descending ranges like 5-2.
- Rotate: previews and alters page rotation without rasterization.
- Compress PDFs / Compress images: batch lossless optimization or optional image-detail reduction; optional metadata stripping and actual before/after comparison.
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

## Custom split and image conversion limitations
The visual editor handles page removal/retention, not editing of existing text or annotations. It uses the same page-rebuilding engine as Extract: document-level metadata, original outline trees, accessibility tags, signatures and links to excluded pages may not be retained. Retain original signed documents and images. Image conversion does not create a searchable text layer. Fallback lossless RGB page streams can produce larger PDFs than original compressed images. Direct JPEG embedding checks headers and scans structurally instead of fully decoding the image, so it is not a comprehensive JPEG integrity validator.
The Windows renderer and additional installed image codecs were cross-compiled, not directly executed on Windows. Preview behavior was exercised with real PDF pages in the Linux development build (Poppler is used only there).

## Metadata and document integrity
- Preserve the original invoice PDFs and original XML files. Rebuilding a PDF is not a way to preserve the legal validity of digital signatures, and a newly merged PDF is not certified as PDF/A or an original signed e-invoice.
- Source metadata is retained as a readable manifest and original XMP as separate embedded files, not merged into a single XMP packet. Document-level attachments are copied where supported; this does not guarantee preservation of every PDF feature or dictionary. External attachments are not fetched.
- Original outline trees, accessibility structure tags, named destinations, layer settings and certain document-level structures may not be retained; grouped warnings identify detected features. Links to omitted pages may be invalid. Interactive forms in rebuilt PDFs and password-protected PDFs requiring a password are unsupported.
- The embedded TOC font adds approximately 0.37 MiB to merged files. Source metadata and attachments can add further size. Disable these options if not needed.
- Split, extract, mix and back-pages rebuild pages without the new merge-only metadata preservation option. Rotation modifies the original document structure in a new PDF and can invalidate signatures.
- No source files or existing output files are overwritten. Multi-output jobs can leave completed parts if a later part fails.

## Command line examples (PowerShell)
```
.\paper-cli.exe --help
.\paper-cli.exe images-to-pdf combined.pdf --sort-natural 10.jpg 1.png 2.bmp
.\paper-cli.exe images-to-pdf native-size.pdf --image-size picture.png
.\paper-cli.exe merge-xml combined.xml --sort-natural 10.xml 1.xml 2.xml
.\paper-cli.exe merge-xml direct.xml --no-filenames 1.xml 2.xml
.\paper-cli.exe merge result.pdf --toc --bookmarks --sort-natural 10.pdf 1.pdf 2.pdf
.\paper-cli.exe merge result.pdf --no-metadata first.pdf second.pdf
.\paper-cli.exe extract selected.pdf "1,3-5" input.pdf
.\paper-cli.exe rotate turned.pdf 90 all input.pdf
.\paper-cli.exe split-every C:\output 5 input.pdf
.\paper-cli.exe compress-pdf C:\output input.pdf other.pdf
.\paper-cli.exe compress-pdf C:\output --balanced input.pdf
.\paper-cli.exe compress-pdf C:\output --maximum input.pdf
.\paper-cli.exe compress-images C:\output --quality=70 photo.jpg picture.png
.\paper-cli.exe compress-images C:\output --strip-metadata photo.jpg picture.png
.\paper-cli.exe compress-pdf C:\output --balanced --strip-metadata input.pdf
```

## Build from source
Install stable Rust with Cargo and Windows MSVC C++ build tools including the Windows SDK. Open the x64 Native Tools Command Prompt (so rc.exe is available), then from the source folder:
```
cargo build --release --locked --bins
```
For GNU use a matching MinGW toolchain with windres on PATH (or set WINDRES to the resource compiler path) and cargo build --release --locked --target x86_64-pc-windows-gnu --bins.

## Validation
- v0.12.0: 24 Rust tests and eight independent regression suites passed. Headless interaction tests drive Ctrl-wheel events over both image and PDF comparison panes, verify pointer anchoring, shared zoom, normal pan, and no zoom outside the preview. Appearance interactions verify theme/color/language changes and preserved queues. Light/dark and minimum-size Vietnamese layouts were inspected. Windows PE icon resources verified; native Windows runtime is not tested.
- v0.11.0: 23 Rust tests and eight independent regression suites passed. Headless layout tests include bilingual switching, asynchronous thumbnail loading, queue preservation, and information/comparison controls. Windows binaries were cross-compiled and their icon resources verified; native Windows execution remains untested.
- v0.10.0: 22 Rust tests and eight independent regression suites passed. Metadata tests verify exact lossless JPEG pixels, EXIF orientation, ICC, PNG alpha, PDF page text and rendered pixels, PDF Info/XMP stripping, attachment/bookmark retention, signature protection and auxiliary-payload protection. Comparison uses the same compression engine and temporary results; headless interaction and screenshot checks cover the new controls. Windows executables are cross-compiled, not tested on a Windows desktop.
- v0.9.0: 20 Rust tests and seven independent regression suites, including exact decoded JPEG pixel equality for baseline/progressive, all standard sampling modes and restart markers, grayscale and CMYK, EXIF, and DCT image streams inside PDFs. Real RGB ICCBased PDF image test confirms lossy preset reduces size while preserving text and geometry. Both Windows executables were cross-compiled; native Windows runtime testing is outstanding. Headless screenshots show real egui layouts.
- v0.8.0: 19 Rust tests passed, including new page-list sorting and rotated tile mapping. Independent compression tests checked pixel/text equality, bookmarks/attachments, signed file copy, output collisions, PNG/BMP pixel equality, transparency, JPEG quality/EXIF and PDF image geometry, and unchanged TIFF. Windows binaries were cross-compiled; native Windows execution is untested.
- v0.7.0: 17 Rust tests passed, including cropped-render alignment at high zoom, shared split grouping, clipping, cursor anchoring, and bookmark boundaries. All five independent Python regression suites also passed. Both PE files contain seven RT_ICON images and an RT_GROUP_ICON resource. Windows runtime testing remains outstanding.
- Direct image-path tests check PNG predictor pixels, standard/progressive/grayscale JPEGs, all eight EXIF orientation matrices, metadata stripping, alpha and palette fallback, invalid inputs, and non-overwrite. A 56-row image-queue interaction test verifies ordering/removal and that the complete queue is passed to the backend. Synthetic workbench benchmarks compare the prior and current release on the same 56 JPEGs.
- Independent image conversion tests: JPEG, PNG, BMP, TIFF, ICO, PPM and TGA, pixel colors, alpha compositing, EXIF rotation, A4/image-size page dimensions, natural ordering, invalid input and non-overwrite. The selected-page regression test checks original selectable text and rendered page equality. GUI tests exercise page selection, queue reordering, navigation and XML queue independence.
- XML tests independently parse the merged file and check numerical order, UTF-8/BOM/UTF-16, namespaces, unchanged source root strings and invoice values, CDATA, signature warning, filename escaping, optional filename wrappers, malformed XML/DTD refusal, no-clobber and atomic failure. The GUI test verifies independent PDF/XML queues and correct XML operation selection.
- Windows x64 GUI and console executables were cross-compiled; their PE architecture and binary types were checked. The native Windows runtime and file dialogs were not directly executed here.
- Native Linux Rust tests and headless egui interaction tests were run. The GUI preview is rendered from actual egui draw data, not a Windows screenshot.
- Independent Python tests (ReportLab, PyMuPDF and pypdf) checked all nine PDF operations, pixel-identical source pages, output order, bookmarks, rotations, size caps and overwrite refusal.
- A synthetic 11-invoice fixture matched the reported workload (23 source pages, 24 with TOC). Every original page was pixel-identical after merging, numerical ordering was correct, all 11 contents links pointed to the correct pages, and 11 XML invoice attachments and 11 XMP streams matched the original bytes. Vietnamese filenames, multiple TOC pages and opt-outs were verified.
- The tests are in tests/validate_outputs.py, tests/validate_v3.py, tests/validate_xml.py, tests/validate_images.py and tests/validate_fast_images.py. The fixture documents are synthetic, not your actual invoices. No direct timing comparison on your PC was available.

The bundled DejaVu Sans font license is included with the source assets and third-party notices.

### Windows setup

Run the standalone `Paper_Setup_v0.16.1_Windows_x64.exe` to install Paper for the current Windows account. Setup installs both executables in `%LOCALAPPDATA%\Programs\Paper`, adds a Start menu shortcut, and registers an uninstaller in Windows Settings > Apps. The preferences folder (`%LOCALAPPDATA%\Paper`) is retained on uninstall. Setup does not need administrator access or network connectivity. It is **unsigned**: a new unsigned download can still trigger Microsoft Defender SmartScreen. No security policies or trusted certificates are added or changed.

To rebuild the setup from source, compile Paper's Windows binaries first, then run `python installer/build_installer.py --release target/x86_64-pc-windows-gnu/release --output Paper_Setup.exe` with MinGW-w64 available. The setup embeds the app and command-line executables, documentation, notices and a native uninstaller.
