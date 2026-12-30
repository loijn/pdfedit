use anyhow::{bail, Context, Result};
use paperflow::engine::{run, Job, Operation};
use std::{env, path::PathBuf, time::Instant};
fn main() {
    if let Err(e) = real_main() {
        eprintln!("Error: {e:#}");
        std::process::exit(1)
    }
}
fn real_main() -> Result<()> {
    let mut a = env::args_os().skip(1);
    let cmd = a
        .next()
        .context("Usage: paperflow-cli <operation> <output> [options] <input.pdf> …; run --help")?;
    if cmd == "--help" {
        println!("paperflow-cli merge OUT FILES…\nmerge-bookmarks OUT FILES…\nextract OUT PAGES FILE\nrotate OUT DEGREES PAGES FILE\nsplit-every FOLDER N FILE\nsplit-after FOLDER PAGES FILE\nsplit-bookmarks FOLDER LEVEL FILE\nsplit-size FOLDER BYTES FILE\nmix OUT FIRST_STEP SECOND_STEP REVERSE_SECOND FILE1 FILE2\nbackpages OUT REVERSE_BACK FRONT BACK\nPAGES: all, odd, even, 1,3-5,8-; REVERSE: true/false");
        return Ok(());
    }
    let output = PathBuf::from(a.next().context("Missing output path")?);
    let mut next = || {
        a.next()
            .context("Missing operation argument")
            .map(|s| s.to_string_lossy().into_owned())
    };
    let op = match cmd.to_str().unwrap_or("") {
        "merge" => Operation::Merge {
            file_bookmarks: false,
        },
        "merge-bookmarks" => Operation::Merge {
            file_bookmarks: true,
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
    let files = a.map(PathBuf::from).collect();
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
    println!(
        "Written {} PDF(s), {} pages, {:.3}s",
        report.files.len(),
        report.pages,
        start.elapsed().as_secs_f64()
    );
    for path in report.files {
        println!("{}", path.display())
    }
    Ok(())
}
