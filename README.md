# Paper 0.17.2

A native Rust utility for working with PDFs, images and XML on Windows. Paper runs locally, works offline and includes a graphical interface and an optional command-line tool.

## Features

- **PDFs:** merge, custom split, split by page count, page number, bookmark or size, rotate, alternate mix and insert back pages. Merge supports natural filename sorting, clickable contents, bookmarks and metadata retention.
- **Images:** convert images to PDF with A4 or image-sized pages and reorder inputs before exporting.
- **Compression:** lossless PDF and image optimization, adjustable image quality, PDF compression presets, optional metadata removal and a synchronized before/after comparison.
- **XML:** merge XML documents into a single container, optionally including source filenames.
- **Appearance:** English and Vietnamese, light and dark modes, 12 accent colors and zoomable document previews.

## Installation

Requires Windows 10/11 x64 and a working graphics driver.

Run `Paper_Setup_v0.17.2_Windows_x64.exe` to open the guided per-user installer. It installs the app and CLI, adds a Start menu shortcut and Windows Installed apps entry, and offers an optional desktop shortcut. No administrator access is required.

For portable use, extract the ZIP and run `paper.exe`. The unsigned installer or application may trigger Windows SmartScreen warnings.

## Usage

1. Choose an operation and add or drag in your files.
2. Arrange the files, select pages or adjust the settings as needed.
3. Choose an output path or folder, then run the operation.

Use **Ctrl + scroll** to zoom previews and drag to pan. Use **Appearance** to change the theme, language and accent color.

## Command line

Run `paper-cli.exe --help` to see all supported commands. Examples in PowerShell:

```powershell
.\paper-cli.exe merge result.pdf --toc --bookmarks first.pdf second.pdf
.\paper-cli.exe extract selected.pdf "1,3-5" input.pdf
.\paper-cli.exe images-to-pdf combined.pdf photo.jpg scan.png
.\paper-cli.exe merge-xml combined.xml first.xml second.xml
```

## Important notes

- Paper does not overwrite source files or existing outputs.
- Rebuilt PDFs and merged XML files may not retain valid digital signatures, every original document feature or metadata. Keep original signed files and invoices. Combined XML is a generic container, not a domain-specific import format.
- Lossy compression may introduce artifacts. File size savings vary, and metadata removal is not complete privacy sanitization.
- Paper does not perform OCR. Additional image-format support depends on installed Windows codecs.

## Build from source

Install stable Rust and the Windows C++ build tools with the Windows SDK, then run:

```sh
cargo build --release --locked --bins
```

For the GNU target, use MinGW-w64 and `windres`. Run `installer/build_installer.py --help` for setup packaging options.

All 38 application tests and 4 installer motion tests passed for v0.17.2. Windows executables were cross-compiled; native Windows execution remains untested.

## Release history

- **0.17.2** — Buffered installer drawing to prevent button-hover flicker, crossfading pages, an idle animation timer, and shared interruptible, critically damped motion across Paper’s interface.

- **0.17.1** — Removed dotted installer focus rings, added animated wizard transitions and controls, and linked the sidebar logo to the selected accent color.

- **0.17.0** — Redesigned, DPI-aware setup and removal wizards; light/dark styling, install options, progress and finish screen. Tilted the Rotate arrowhead 10° in the opposite direction from its original tangent.
- **0.16.2** — Adjusted the Rotate arrowhead angle.
- **0.16.1** — Refined the Rotate icon; shortened documentation.
- **0.16.0** — Added offline per-user installer, improved setting layouts, hover behavior and scrollbar fading.
- **0.15.0** — Renamed the app to Paper, unified executable icons, removed subtitles, refined Appearance and scrolling.
- **0.14.1** — Fixed comparison tile seams and simplified the logo.
- **0.14.0** — Faster progressive previews, improved zoom responsiveness and sharper icons.
- **0.13.0** — Inter font, continuous curves, unified animations, input focus and new vector identity.
- **0.12.0** — Appearance submenu, accent colors and Ctrl-wheel comparison zoom.
- **0.11.0** — Vietnamese interface, information popups and image thumbnail gallery.
- **0.10.0** — Metadata stripping, compression previews and comparisons.
- **0.9.0** — Improved compression and processing speed; introduced dark mode.
- **0.8.0** — Edit section, PDF/image compression, split sorting and Rotate preview.
- **0.7.0** — High-detail previews throughout Split, executable icons and animated controls.
- **0.6.0** — Increased PDF preview resolution.
- **0.5.5** — Sharper previews and continuous Ctrl-wheel zoom.
- **0.5.4** — Refined Custom split layout and clipping.
- **0.5.3** — Enlarged Custom split preview with a page selection list.
- **0.5.2** — Faster batch image-to-PDF loading and processing.
- **0.5.1** — Relocated visual page selection to Custom split.
- **0.5.0** — Added image-to-PDF conversion and visual page selection.
- **0.4.0** — Added XML merging.
- **0.3.0** — Expanded PDF operations, contents and metadata handling.
- **0.2.0** — Refined the graphical interface.
- **0.1.0** — Initial native Rust PDF workbench and CLI.

## License

MIT. Third-party notices and font licenses are included.
