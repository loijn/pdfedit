use anyhow::{bail, Context, Result};
use paperflow::engine::{natural_cmp, run, Job, Operation};
use std::{env, path::PathBuf, time::Instant};
fn main() {
    if let Err(e) = real_main() {
        eprintln!("Error: {e:#}");
        std::process::exit(1)
    }
}
fn real_main() -> Result<()> {
    let mut a = env::args_os().skip(1);
    let cmd = a.next().context(
        "Usage: paperflow-cli <operation> <output> [options] <input files> …; run --help",
    )?;
    if cmd == "--help" {
        println!("paperflow-cli merge OUT [--toc] [--sort-natural] [--bookmarks] [--no-metadata] FILES…\nmerge-bookmarks OUT FILES…\nmerge-xml OUT [--sort-natural] [--no-filenames] FILES…\nimages-to-pdf OUT [--sort-natural] [--image-size] FILES…\ncompress-pdf FOLDER [--balanced|--maximum] [--strip-metadata] FILES…\ncompress-images FOLDER [--quality=10..95] [--strip-metadata] FILES…\nextract OUT PAGES FILE\nrotate OUT DEGREES PAGES FILE\nsplit-every FOLDER N FILE\nsplit-after FOLDER PAGES FILE\nsplit-bookmarks FOLDER LEVEL FILE\nsplit-size FOLDER BYTES FILE\nmix OUT FIRST_STEP SECOND_STEP REVERSE_SECOND FILE1 FILE2\nbackpages OUT REVERSE_BACK FRONT BACK\nPAGES: all, odd, even, 1,3-5,8-; REVERSE: true/false");
        return Ok(());
    }
    let output = PathBuf::from(a.next().context("Missing output path")?);
    let mut next = || {
        a.next()
            .context("Missing operation argument")
            .map(|s| s.to_string_lossy().into_owned())
    };
    let mut op = match cmd.to_str().unwrap_or("") {
        "merge" => Operation::Merge {
            file_bookmarks: false,
            table_of_contents: false,
            preserve_metadata: true,
        },
        "merge-bookmarks" => Operation::Merge {
            file_bookmarks: true,
            table_of_contents: false,
            preserve_metadata: true,
        },
        "merge-xml" => Operation::MergeXml {
            include_filenames: true,
        },
        "images-to-pdf" => Operation::ImagesToPdf {
            size: paperflow::images::PageSize::A4,
        },
        "compress-pdf" => Operation::CompressPdf {
            mode: paperflow::compress::Mode::Lossless,
            strip_metadata: false,
        },
        "compress-images" => Operation::CompressImages {
            mode: paperflow::compress::Mode::Lossless,
            strip_metadata: false,
        },
        "extract" => Operation::Extract { pages: next()? },
        "rotate" => Operation::Rotate {
            degrees: next()?.parse()?,
            pages: next()?,
        },
        "split-every" => Operation::SplitEvery {
            pages: next()?.parse()?,
        },
        "split-after" => Operation::SplitAfter { pages: next()? },
        "split-bookmarks" => Operation::SplitBookmarks {
            level: next()?.parse()?,
        },
        "split-size" => Operation::SplitSize {
            bytes: next()?.parse()?,
        },
        "mix" => Operation::Mix {
            first_step: next()?.parse()?,
            second_step: next()?.parse()?,
            reverse_second: next()?.parse()?,
        },
        "backpages" => Operation::BackPages {
            reverse_back: next()?.parse()?,
        },
        _ => bail!("Unknown operation; run --help"),
    };
    let mut files = Vec::new();
    let mut sort = false;
    let mut options = true;
    for arg in a {
        if options && arg == "--" {
            options = false;
            continue;
        }
        if options {
            if let Operation::CompressPdf { strip_metadata, .. }
            | Operation::CompressImages { strip_metadata, .. } = &mut op
            {
                if arg == "--strip-metadata" {
                    *strip_metadata = true;
                    continue;
                }
            }
            if let Operation::CompressPdf { mode, .. } = &mut op {
                match arg.to_str() {
                    Some("--balanced") => {
                        *mode = paperflow::compress::Mode::Quality(80);
                        continue;
                    }
                    Some("--maximum") => {
                        *mode = paperflow::compress::Mode::Quality(45);
                        continue;
                    }
                    _ => {}
                }
            }
            if let Operation::CompressPdf { mode, .. } | Operation::CompressImages { mode, .. } =
                &mut op
            {
                if let Some(q) = arg.to_str().and_then(|s| s.strip_prefix("--quality=")) {
                    *mode = paperflow::compress::Mode::Quality(q.parse()?);
                    continue;
                }
            }
            if let Operation::ImagesToPdf { size } = &mut op {
                match arg.to_str() {
                    Some("--sort-natural") => {
                        sort = true;
                        continue;
                    }
                    Some("--image-size") => {
                        *size = paperflow::images::PageSize::Image;
                        continue;
                    }
                    _ => {}
                }
            }
            if let Operation::MergeXml { include_filenames } = &mut op {
                match arg.to_str() {
                    Some("--sort-natural") => {
                        sort = true;
                        continue;
                    }
                    Some("--no-filenames") => {
                        *include_filenames = false;
                        continue;
                    }
                    _ => {}
                }
            }
            if let Operation::Merge {
                file_bookmarks,
                table_of_contents,
                preserve_metadata,
            } = &mut op
            {
                match arg.to_str() {
                    Some("--toc") => {
                        *table_of_contents = true;
                        continue;
                    }
                    Some("--sort-natural") => {
                        sort = true;
                        continue;
                    }
                    Some("--bookmarks") => {
                        *file_bookmarks = true;
                        continue;
                    }
                    Some("--no-metadata") => {
                        *preserve_metadata = false;
                        continue;
                    }
                    _ => {}
                }
            }
        }
        files.push(PathBuf::from(arg));
    }
    if sort {
        files.sort_by(|a, b| {
            natural_cmp(
                &a.file_name().unwrap_or_default().to_string_lossy(),
                &b.file_name().unwrap_or_default().to_string_lossy(),
            )
        });
    }
    let start = Instant::now();
    let report = run(
        Job {
            files,
            output,
            operation: op,
        },
        |s| eprintln!("{s}"),
    )?;
    for w in report.warnings {
        eprintln!("Warning: {w}")
    }
    if let Some(stats) = report.compression.as_ref() {
        println!(
            "Compressed {} files, {} → {} bytes ({:.1}% saved), {:.3}s",
            report.files.len(),
            stats.input_bytes,
            stats.output_bytes,
            stats.savings(),
            start.elapsed().as_secs_f64()
        );
    } else if report.xml_documents > 0 {
        println!(
            "Merged {} XML documents into one file, {:.3}s",
            report.xml_documents,
            start.elapsed().as_secs_f64()
        );
    } else {
        println!(
            "Written {} PDF(s), {} pages, {:.3}s",
            report.files.len(),
            report.pages,
            start.elapsed().as_secs_f64()
        );
    }
    for path in report.files {
        println!("{}", path.display())
    }
    Ok(())
}
