#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#[cfg(not(windows))]
fn main() {
    eprintln!("Paperflow GUI is a Windows application. Use paperflow-cli on this platform.")
}
#[cfg(windows)]
fn main() {
    if let Err(e) = gui::start() {
        native_windows_gui::simple_message("Paperflow", &format!("{e:#}"));
    }
}

#[cfg(windows)]
mod gui {
    use anyhow::{anyhow, Context, Result};
    use native_windows_gui as nwg;
    use paperflow::engine::{self, Job, Operation, Report};
    use std::{
        cell::{Cell, RefCell},
        path::{Path, PathBuf},
        rc::Rc,
        sync::mpsc::{self, Receiver, Sender},
        thread,
        time::Instant,
    };
    const OPS: [&str; 9] = [
        "Merge PDFs",
        "Split every N pages",
        "Split after selected pages",
        "Split by bookmarks",
        "Split by maximum size",
        "Extract pages",
        "Rotate pages",
        "Alternate mix",
        "Insert back pages",
    ];

    enum Message {
        Log(String),
        Done(Result<Report>, f64),
    }
    #[derive(Default)]
    struct UI {
        window: nwg::Window,
        title_font: nwg::Font,
        section_font: nwg::Font,
        title: nwg::Label,
        subtitle: nwg::Label,
        queue_label: nwg::Label,
        list: nwg::ListBox<String>,
        add: nwg::Button,
        remove: nwg::Button,
        up: nwg::Button,
        down: nwg::Button,
        clear: nwg::Button,
        ops_label: nwg::Label,
        ops: nwg::ComboBox<String>,
        hint: nwg::Label,
        first_label: nwg::Label,
        first: nwg::TextInput,
        second_label: nwg::Label,
        second: nwg::TextInput,
        opt: nwg::CheckBox,
        path_label: nwg::Label,
        dest: nwg::TextInput,
        browse: nwg::Button,
        run: nwg::Button,
        open: nwg::Button,
        status: nwg::Label,
        progress: nwg::ProgressBar,
        log_title: nwg::Label,
        log: nwg::TextBox,
        notice: nwg::Notice,
        files: RefCell<Vec<PathBuf>>,
        busy: Cell<bool>,
        rx: RefCell<Option<Receiver<Message>>>,
        last: RefCell<Option<PathBuf>>,
    }
    macro_rules! label {
        ($ui:ident,$field:ident,$text:expr,$x:expr,$y:expr,$w:expr,$h:expr) => {
            nwg::Label::builder()
                .text($text)
                .position(($x, $y))
                .size(($w, $h))
                .parent(&$ui.window)
                .build(&mut $ui.$field)?;
        };
    }
    macro_rules! button {
        ($ui:ident,$field:ident,$text:expr,$x:expr,$y:expr,$w:expr,$h:expr) => {
            nwg::Button::builder()
                .text($text)
                .position(($x, $y))
                .size(($w, $h))
                .parent(&$ui.window)
                .build(&mut $ui.$field)?;
        };
    }
    macro_rules! input {
        ($ui:ident,$field:ident,$text:expr,$x:expr,$y:expr,$w:expr,$h:expr) => {
            nwg::TextInput::builder()
                .text($text)
                .position(($x, $y))
                .size(($w, $h))
                .parent(&$ui.window)
                .build(&mut $ui.$field)?;
        };
    }
    impl UI {
        fn build() -> Result<Self> {
            let mut u = UI::default();
            nwg::Window::builder()
                .title("Paperflow — Native PDF workbench")
                .size((940, 652))
                .center(true)
                .flags(
                    nwg::WindowFlags::WINDOW
                        | nwg::WindowFlags::VISIBLE
                        | nwg::WindowFlags::MINIMIZE_BOX,
                )
                .accept_files(true)
                .build(&mut u.window)?;
            nwg::Font::builder()
                .family("Segoe UI")
                .size(25)
                .weight(700)
                .build(&mut u.title_font)?;
            nwg::Font::builder()
                .family("Segoe UI")
                .size(12)
                .weight(600)
                .build(&mut u.section_font)?;
            nwg::Label::builder()
                .text("Paperflow")
                .font(Some(&u.title_font))
                .position((24, 16))
                .size((500, 42))
                .parent(&u.window)
                .build(&mut u.title)?;
            label!(
                u,
                subtitle,
                "PDF page operations  •  Local processing  •  Native Rust",
                24,
                60,
                890,
                24
            );
            nwg::Label::builder()
                .text("Input documents")
                .font(Some(&u.section_font))
                .position((24, 98))
                .size((545, 24))
                .parent(&u.window)
                .build(&mut u.queue_label)?;
            nwg::ListBox::builder()
                .position((24, 132))
                .size((548, 245))
                .parent(&u.window)
                .build(&mut u.list)?;
            button!(u, add, "+ Add PDFs", 24, 384, 105, 32);
            button!(u, remove, "Remove", 137, 384, 85, 32);
            button!(u, up, "Move up", 230, 384, 85, 32);
            button!(u, down, "Move down", 323, 384, 94, 32);
            button!(u, clear, "Clear", 425, 384, 85, 32);
            nwg::Label::builder()
                .text("Operation")
                .font(Some(&u.section_font))
                .position((600, 98))
                .size((310, 24))
                .parent(&u.window)
                .build(&mut u.ops_label)?;
            nwg::ComboBox::builder()
                .collection(OPS.iter().map(|s| s.to_string()).collect())
                .selected_index(Some(0))
                .position((600, 132))
                .size((314, 160))
                .parent(&u.window)
                .build(&mut u.ops)?;
            label!(u, hint, "", 600, 165, 314, 58);
            label!(u, first_label, "", 600, 229, 314, 22);
            input!(u, first, "", 600, 251, 314, 28);
            label!(u, second_label, "", 600, 287, 314, 22);
            input!(u, second, "", 600, 309, 314, 28);
            nwg::CheckBox::builder()
                .text("")
                .position((600, 349))
                .size((314, 28))
                .parent(&u.window)
                .build(&mut u.opt)?;
            label!(u, path_label, "Output PDF", 24, 435, 890, 22);
            input!(u, dest, "", 24, 460, 778, 30);
            button!(u, browse, "Browse…", 812, 460, 102, 30);
            label!(u, log_title, "Activity", 24, 503, 180, 20);
            nwg::TextBox::builder().text("Add or drop PDF files to get started.\r\nYour originals will not be overwritten.").readonly(true).limit(262144)
            .position((24,527)).size((890,64)).parent(&u.window).build(&mut u.log)?;
            label!(u, status, "Ready", 24, 606, 520, 28);
            nwg::ProgressBar::builder()
                .position((24, 637))
                .size((516, 7))
                .parent(&u.window)
                .flags(nwg::ProgressBarFlags::VISIBLE | nwg::ProgressBarFlags::MARQUEE)
                .marquee(false)
                .build(&mut u.progress)?;
            button!(u, open, "Open output", 583, 605, 144, 36);
            button!(u, run, "Run operation", 744, 605, 170, 36);
            nwg::Notice::builder()
                .parent(&u.window)
                .build(&mut u.notice)?;
            u.open.set_enabled(false);
            u.update_mode();
            u.refresh_queue(None);
            Ok(u)
        }
        fn mode(&self) -> usize {
            self.ops.selection().unwrap_or(0)
        }
        fn split(&self) -> bool {
            (1..=4).contains(&self.mode())
        }
        fn update_mode(&self) {
            let (hint, first, default1, second, default2, opt, checked) = match self.mode() {
                0 => (
                    "Combine files in the displayed order.",
                    "",
                    "",
                    "",
                    "",
                    "Bookmark each input file",
                    true,
                ),
                1 => (
                    "Create a numbered PDF for each group.",
                    "Pages per output",
                    "1",
                    "",
                    "",
                    "",
                    false,
                ),
                2 => (
                    "Start a new PDF after each listed page.",
                    "Split after pages",
                    "2,5",
                    "",
                    "",
                    "",
                    false,
                ),
                3 => (
                    "Split at local destinations of bookmarks.",
                    "Bookmark level",
                    "1",
                    "",
                    "",
                    "",
                    false,
                ),
                4 => (
                    "Check actual PDF byte size; an oversized single page stays intact.",
                    "Maximum size (MiB)",
                    "10",
                    "",
                    "",
                    "",
                    false,
                ),
                5 => (
                    "Select or reorder pages from one PDF.",
                    "Pages (all, odd, even, 1,3-5)",
                    "all",
                    "",
                    "",
                    "",
                    false,
                ),
                6 => (
                    "Rotate selected pages without re-rendering.",
                    "Pages",
                    "all",
                    "Clockwise degrees (90 / 180 / 270)",
                    "90",
                    "",
                    false,
                ),
                7 => (
                    "Alternate groups from two PDFs; extra pages are kept.",
                    "Pages from first PDF at a time",
                    "1",
                    "Pages from second PDF at a time",
                    "1",
                    "Reverse second PDF order",
                    false,
                ),
                _ => (
                    "Interleave fronts and backs. Two PDFs must have equal page counts.",
                    "",
                    "",
                    "",
                    "",
                    "Reverse backs order",
                    true,
                ),
            };
            self.hint.set_text(hint);
            self.first_label.set_text(first);
            self.first.set_text(default1);
            self.second_label.set_text(second);
            self.second.set_text(default2);
            self.first_label.set_visible(!first.is_empty());
            self.first.set_visible(!first.is_empty());
            self.second_label.set_visible(!second.is_empty());
            self.second.set_visible(!second.is_empty());
            self.opt.set_visible(!opt.is_empty());
            self.opt.set_text(opt);
            self.opt.set_check_state(if checked {
                nwg::CheckBoxState::Checked
            } else {
                nwg::CheckBoxState::Unchecked
            });
            self.path_label.set_text(if self.split() {
                "Output folder (numbered parts)"
            } else {
                "Output PDF (new file)"
            });
            self.dest.set_text("");
            self.suggest_output();
        }
        fn suggest_output(&self) {
            if !self.dest.text().trim().is_empty() {
                return;
            }
            if let Some(path) = self.files.borrow().first() {
                let parent = path.parent().unwrap_or(Path::new("."));
                let p = if self.split() {
                    parent.to_owned()
                } else {
                    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                    let mut p = parent.join(format!("{stem}_paperflow.pdf"));
                    let mut i = 2;
                    while p.exists() {
                        p = parent.join(format!("{stem}_paperflow_{i}.pdf"));
                        i += 1;
                    }
                    p
                };
                self.dest.set_text(&p.to_string_lossy());
            }
        }
        fn refresh_queue(&self, selection: Option<usize>) {
            let files = self.files.borrow();
            self.list.set_collection(
                files
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        format!(
                            "{:02}   {}    |    {}",
                            i + 1,
                            p.file_name().unwrap_or_default().to_string_lossy(),
                            p.parent().unwrap_or(Path::new("")).display()
                        )
                    })
                    .collect(),
            );
            self.list
                .set_selection(selection.filter(|&i| i < files.len()));
            self.queue_label
                .set_text(&format!("Input documents  ({})", files.len()));
            self.run.set_enabled(!self.busy.get() && !files.is_empty());
        }
        fn add_paths(&self, paths: impl IntoIterator<Item = PathBuf>) {
            if self.busy.get() {
                return;
            }
            let mut files = self.files.borrow_mut();
            for path in paths {
                if path.is_file()
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
                {
                    files.push(path);
                }
            }
            drop(files);
            self.refresh_queue(None);
            self.suggest_output();
        }
        fn pick_files(&self) -> Result<()> {
            let mut dlg = nwg::FileDialog::default();
            nwg::FileDialog::builder()
                .title("Add PDF documents")
                .action(nwg::FileDialogAction::Open)
                .multiselect(true)
                .filters("PDF documents(*.pdf)")
                .build(&mut dlg)?;
            if dlg.run(Some(&self.window)) {
                self.add_paths(dlg.get_selected_items()?.into_iter().map(PathBuf::from));
            }
            Ok(())
        }
        fn pick_output(&self) -> Result<()> {
            let mut dlg = nwg::FileDialog::default();
            let mut builder =
                nwg::FileDialog::builder()
                    .title("Choose output")
                    .action(if self.split() {
                        nwg::FileDialogAction::OpenDirectory
                    } else {
                        nwg::FileDialogAction::Save
                    });
            if !self.split() {
                builder = builder.filters("PDF document(*.pdf)");
            }
            builder.build(&mut dlg)?;
            if dlg.run(Some(&self.window)) {
                let mut p = PathBuf::from(dlg.get_selected_item()?);
                if !self.split() && p.extension().is_none() {
                    p.set_extension("pdf");
                }
                self.dest.set_text(&p.to_string_lossy());
            }
            Ok(())
        }
        fn reorder(&self, delta: i32) {
            if let Some(i) = self.list.selection() {
                let mut f = self.files.borrow_mut();
                let n = i as i32 + delta;
                if n >= 0 && (n as usize) < f.len() {
                    f.swap(i, n as usize);
                    drop(f);
                    self.refresh_queue(Some(n as usize));
                }
            }
        }
        fn job(&self) -> Result<Job> {
            let val = self.first.text();
            let second = self.second.text();
            let checked = self.opt.check_state() == nwg::CheckBoxState::Checked;
            let n = || val.trim().parse().context("Enter a positive whole number");
            let op = match self.mode() {
                0 => Operation::Merge {
                    file_bookmarks: checked,
                },
                1 => Operation::SplitEvery { pages: n()? },
                2 => Operation::SplitAfter { pages: val },
                3 => Operation::SplitBookmarks { level: n()? },
                4 => {
                    let mb = val.trim().parse::<f64>().context("Enter a size in MiB")?;
                    if !mb.is_finite() || mb <= 0.0 || mb > 1000000.0 {
                        return Err(anyhow!("Size must be positive and finite"));
                    }
                    Operation::SplitSize {
                        bytes: (mb * 1048576.0) as u64,
                    }
                }
                5 => Operation::Extract { pages: val },
                6 => Operation::Rotate {
                    pages: val,
                    degrees: second.trim().parse().context("Enter rotation in degrees")?,
                },
                7 => Operation::Mix {
                    first_step: n()?,
                    second_step: second
                        .trim()
                        .parse()
                        .context("Enter a positive second step")?,
                    reverse_second: checked,
                },
                _ => Operation::BackPages {
                    reverse_back: checked,
                },
            };
            let path = self.dest.text();
            if path.trim().is_empty() {
                return Err(anyhow!("Choose an output path"));
            }
            let mut output = PathBuf::from(path.trim().trim_matches('"'));
            if !self.split() && output.extension().is_none() {
                output.set_extension("pdf");
            }
            Ok(Job {
                files: self.files.borrow().clone(),
                output,
                operation: op,
            })
        }
        fn busy(&self, busy: bool) {
            self.busy.set(busy);
            for b in [
                &self.add,
                &self.remove,
                &self.up,
                &self.down,
                &self.clear,
                &self.browse,
            ] {
                b.set_enabled(!busy)
            }
            self.ops.set_enabled(!busy);
            self.first.set_enabled(!busy);
            self.second.set_enabled(!busy);
            self.opt.set_enabled(!busy);
            self.dest.set_enabled(!busy);
            self.list.set_enabled(!busy);
            self.run
                .set_enabled(!busy && !self.files.borrow().is_empty());
            self.open.set_enabled(!busy && self.last.borrow().is_some());
            self.progress.set_marquee(busy, 30);
        }
        fn run(&self) -> Result<()> {
            let job = self.job()?;
            self.busy(true);
            self.last.replace(None);
            self.log.set_text("Starting native PDF job…");
            self.status.set_text("Processing…");
            let (tx, rx) = mpsc::channel();
            self.rx.replace(Some(rx));
            let sender = self.notice.sender();
            thread::spawn(move || {
                let start = Instant::now();
                let emit = |tx: &Sender<Message>, m| {
                    let _ = tx.send(m);
                    sender.notice();
                };
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    engine::run(job, |s| emit(&tx, Message::Log(s)))
                }))
                .unwrap_or_else(|_| {
                    Err(anyhow!(
                        "PDF engine stopped unexpectedly. Check the input PDF."
                    ))
                });
                emit(&tx, Message::Done(result, start.elapsed().as_secs_f64()));
            });
            Ok(())
        }
        fn receive(&self) {
            let messages: Vec<_> = self
                .rx
                .borrow()
                .as_ref()
                .map(|rx| rx.try_iter().collect())
                .unwrap_or_default();
            for msg in messages {
                match msg {
                    Message::Log(s) => self.log.appendln(&s),
                    Message::Done(Ok(r), secs) => {
                        for w in &r.warnings {
                            self.log.appendln(&format!("Warning: {w}"))
                        }
                        self.log.appendln(&format!(
                            "Done: {} PDFs / {} pages in {:.2}s",
                            r.files.len(),
                            r.pages,
                            secs
                        ));
                        for p in &r.files {
                            self.log.appendln(&p.to_string_lossy());
                        }
                        self.last
                            .replace(r.files.first().and_then(|p| p.parent()).map(Path::to_owned));
                        self.status.set_text(&format!(
                            "Finished · {} PDF(s) · {:.2}s",
                            r.files.len(),
                            secs
                        ));
                        self.rx.replace(None);
                        self.busy(false);
                    }
                    Message::Done(Err(e), _) => {
                        self.log.appendln(&format!("Error: {e:#}"));
                        self.status.set_text("Job failed — see activity log");
                        self.rx.replace(None);
                        self.busy(false);
                    }
                }
            }
        }
        fn open(&self) -> Result<()> {
            if let Some(p) = self.last.borrow().as_ref() {
                std::process::Command::new("explorer.exe").arg(p).spawn()?;
            }
            Ok(())
        }
    }
    pub fn start() -> Result<()> {
        nwg::init()?;
        nwg::Font::set_global_family("Segoe UI")?;
        let u = Rc::new(UI::build()?);
        let events = u.clone();
        let handler = nwg::full_bind_event_handler(&u.window.handle, move |evt, data, h| {
            use nwg::Event as E;
            let u = &*events;
            let result: Result<()> = match evt {
                E::OnWindowClose if h == u.window.handle => {
                    if u.busy.get() {
                        if let nwg::EventData::OnWindowClose(d) = data {
                            d.close(false);
                        }
                        nwg::modal_info_message(
                            &u.window,
                            "Processing",
                            "Wait until the PDF job finishes.",
                        );
                    } else {
                        nwg::stop_thread_dispatch();
                    }
                    Ok(())
                }
                E::OnFileDrop => {
                    u.add_paths(data.on_file_drop().files().into_iter().map(PathBuf::from));
                    Ok(())
                }
                E::OnComboxBoxSelection if h == u.ops.handle => {
                    u.update_mode();
                    Ok(())
                }
                E::OnNotice if h == u.notice.handle => {
                    u.receive();
                    Ok(())
                }
                E::OnButtonClick if h == u.add.handle => u.pick_files(),
                E::OnButtonClick if h == u.browse.handle => u.pick_output(),
                E::OnButtonClick if h == u.run.handle => u.run(),
                E::OnButtonClick if h == u.open.handle => u.open(),
                E::OnButtonClick if h == u.up.handle => {
                    u.reorder(-1);
                    Ok(())
                }
                E::OnButtonClick if h == u.down.handle => {
                    u.reorder(1);
                    Ok(())
                }
                E::OnButtonClick if h == u.clear.handle => {
                    u.files.borrow_mut().clear();
                    u.refresh_queue(None);
                    u.dest.set_text("");
                    Ok(())
                }
                E::OnButtonClick if h == u.remove.handle => {
                    if let Some(i) = u.list.selection() {
                        u.files.borrow_mut().remove(i);
                        u.refresh_queue(Some(i.saturating_sub(1)));
                    }
                    Ok(())
                }
                _ => Ok(()),
            };
            if let Err(e) = result {
                u.log.appendln(&format!("Error: {e:#}"));
                u.status.set_text("Check inputs");
            }
        });
        nwg::dispatch_thread_events();
        nwg::unbind_event_handler(&handler);
        Ok(())
    }
}
