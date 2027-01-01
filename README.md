# Paper 0.16.1

A native Rust utility for working with PDFs, images and XML on Windows. Paper runs locally, works offline and includes a graphical interface and an optional command-line tool.

## Features

- **PDFs:** merge, custom split, split by page count, page number, bookmark or size, rotate, alternate mix and insert back pages. Merge supports natural filename sorting, clickable contents, bookmarks and metadata retention.
- **Images:** convert images to PDF with A4 or image-sized pages and reorder inputs before exporting.
- **Compression:** lossless PDF and image optimization, adjustable image quality, PDF compression presets, optional metadata removal and a synchronized before/after comparison.
- **XML:** merge XML documents into a single container, optionally including source filenames.
- **Appearance:** English and Vietnamese, light and dark modes, 12 accent colors and zoomable document previews.

## Installation

Requires Windows 10/11 x64 and a working graphics driver.

Run `Paper_Setup_v0.16.1_Windows_x64.exe` for a per-user installation with a Start menu shortcut and an Apps & features uninstall entry. No administrator access is required.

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

All 34 automated tests passed for v0.16.1. Windows executables were cross-compiled; native Windows execution remains untested.

## License

MIT. Third-party notices and font licenses are included.
