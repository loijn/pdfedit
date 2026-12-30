# Paperflow 0.2.0 — native Rust PDF workbench
An independent implementation of the core PDF page-manipulation operations, inspired by the functionality of PDFsam Basic. It does not modify the PDFsam MSI, use the original application's code, copy its interface, or require Java.

## What's new in 0.2.0
- Redesigned responsive workspace with a teal/navy sidebar, light document cards, and separate operation settings, output and activity sections.
- File sizes, file order, per-file up/down/remove controls, a clear drag-and-drop target, and a persistent run/status footer.
- Native Windows file and folder selection, background processing, copyable activity messages and an open-output button.
- The PDF engine and CLI logic are unchanged from 0.1.0. All nine operations remain available.
- GUI rendering uses egui and eframe with OpenGL. A suitable Windows graphics driver is required.
- The included preview is rendered from the real GUI layout using sample data, not a Windows screenshot.
 
## Run on Windows 10/11 x64
1. Extract the release ZIP normally.
2. Open **paperflow.exe**.
3. Add PDF files (or drag them into the window), use the up/down arrow controls to arrange their order, and select an operation.
4. Choose a new output PDF or, for splits, an existing output folder. Use an empty folder for split jobs.
5. Click Run operation. Open output opens the produced files' folder. Read the activity log for warnings or errors.

The executable is unsigned. There's no installer, account, updater, background service, or Java runtime. The new graphical frontend is larger than v0.1.0 because it includes its own UI rendering system. The command-line program is optional.

## Operations
- Merge: concatenates the inputs in queue order. Optional new outline entry for each input filename.
- Split every N pages, split after listed pages, split at an outline level, or split by maximum serialized size (MiB). A single page exceeding the requested maximum remains a whole page and produces a warning.
- Extract: supports ordered, deduplicated ranges such as all, odd, even, 1,3-5,8-, and descending ranges like 5-2.
- Rotate: changes page rotation by 90/180/270 degrees without rasterizing the document.
- Alternate mix: interleave groups of pages from two PDFs, optionally reverse the second, and retain remaining pages.
- Insert back pages: interleave equal-length front/back scan PDFs, optionally reversing the backs.

The Rust backend uses lopdf, copies only reachable page objects, preserves compressed streams and inherited page attributes, shares resources within each output, bounds concurrent input loads, and keeps operations off the GUI's main thread. No page imaging or font re-encoding is used for these operations. Outputs use non-overwriting temporary-file writes.

## Scope and limitations
- This is an early release, not a complete feature-for-feature replacement for PDFsam Basic. It covers the nine operations listed above, not PDFsam's full preference system or all advanced per-file options.
- Password-protected PDFs requiring a password and interactive forms in rebuilt PDFs are not supported. Rotation is performed directly on the original document structure and still invalidates digital signatures, as can other edits. Keep originals.
- Page-rebuilding operations do not preserve all document-level metadata, existing outline trees, named links, attachments, accessibility structures, or optional-content layer settings. Links to omitted pages may be invalid. Use a full-featured PDF tool for documents requiring such preservation.
- Multi-output operations can leave finished parts in the selected folder if a later part fails; no original files or existing output files are overwritten.
- The Windows GUI was cross-compiled and verified to be a Windows x64 GUI binary. The new layout was software-rendered from actual egui draw data and inspected at 1180×790 and 950×680. The Windows runtime and native dialogs were not directly tested here. The unchanged Rust engine was exercised via a native Linux CLI.
- No PDFsam timing baseline was available. The included timings are synthetic tests, not a promise of performance on your machine.

## Build from source
Install stable Rust with Cargo and the Windows MSVC C++ build tools. From the source folder:
```
cargo build --release --locked --bins
```
The output is in target/release. For the GNU toolchain on Windows, install the corresponding MinGW toolchain and run cargo build --release --locked --target x86_64-pc-windows-gnu --bins.

The same PDF engine and CLI also build on Linux:
```
cargo build --release --locked --bin paperflow-cli
cargo test --release --locked --test operations
```

## CLI examples (PowerShell)
```
.\paperflow-cli.exe --help
.\paperflow-cli.exe merge merged.pdf first.pdf second.pdf
.\paperflow-cli.exe extract selected.pdf "1,3-5" input.pdf
.\paperflow-cli.exe rotate turned.pdf 90 all input.pdf
.\paperflow-cli.exe split-every C:\output 5 input.pdf
```

## Tests performed
- GUI headless interaction test: operation navigation, move-down and remove controls, and input-count validation.
- Rust unit/integration tests: range validation, merge, inherited page properties, outline creation, rotation and overwrite protection.
- Independent Python test using ReportLab, PyMuPDF and pypdf: all nine operation modes, output page counts and ordering, pixel-equivalent renders, bookmark counts, size cap, and output overwrite refusal.
- Synthetic 500-page vector merge: 0.045 seconds.
- Synthetic 60-page image-heavy merge, 23.1 MiB input: 0.363 seconds including CLI launch (all 60 pages rendered identically before/after).
- The test script is in tests/validate_outputs.py. Those Python dependencies are only used for validation, not required to run Paperflow.
- The prior v0.1.0 benchmark figures above describe the unchanged PDF engine, not a new comparison or GUI startup benchmark.
- Linux headless preview: cargo run --release --bin paperflow -- preview.png merge 1180 790
