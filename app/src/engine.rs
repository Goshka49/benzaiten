//! The engine, in a process of its own: it converts the document, watches its files
//! and draws its pages. Whatever a document does to it, the window stays.

use std::io::{stdin, stdout, BufReader};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::exit;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use benzaiten::compile::{self, Compiler, PagedDocument};
use benzaiten::watch::{self, Outputs, Stamps, Watcher};
use benzaiten::{is_same_file, preview, printable, Document, Input, Options};

use crate::lock;
use crate::protocol::{self, Event, Fix, Level, Message, Order, Report, Request, Size, Step};

/// First argument of this process. The version comes next: the file of the program
/// can be replaced by a new one while the application runs.
pub const ARGUMENT: &str = "--engine";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Typst and the reading of Markdown go deeper than the usual stack of a thread.
const STACK: usize = 64 * 1024 * 1024;

/// Pages drawn at the same time, at most.
const PAINTERS: usize = 4;

/// Follows the orders of the standard input until it ends, which is also how the end
/// of the window is known. `version` is the one that the window has.
pub fn run(version: Option<&str>) -> ! {
    if version != Some(VERSION) {
        eprintln!("error: this is benzaiten-app {VERSION}, start the application again");
        exit(2);
    }
    // When there is no memory left, the system stops this process first.
    #[cfg(target_os = "linux")]
    let _ = std::fs::write("/proc/self/oom_score_adj", "500");

    let shown = Shown::default();
    let (orders, receiver) = channel();
    let mut desk = Desk {
        shown: shown.clone(),
        version: 0,
        work: None,
    };
    spawn("conversion", move || desk.run(&receiver));
    let (pages, receiver) = channel();
    let receiver = Arc::new(Mutex::new(receiver));
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    for _ in 0..cores.min(PAINTERS) {
        let (shown, receiver) = (shown.clone(), receiver.clone());
        spawn("pages", move || paint(&shown, &receiver));
    }

    let mut input = BufReader::new(stdin());
    while let Ok((order, _)) = protocol::read(&mut input) {
        let sent = match order {
            Order::Page {
                call,
                version,
                page,
                width,
            } => pages.send((call, version, page, width)).is_ok(),
            order => orders.send(order).is_ok(),
        };
        if !sent {
            break;
        }
    }
    // Even in the middle of a conversion.
    exit(0);
}

/// Starts a thread. The process does not go on without it.
fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    let thread = std::thread::Builder::new()
        .name(name.to_string())
        .stack_size(STACK)
        .spawn(move || {
            let _ = catch_unwind(AssertUnwindSafe(work));
            exit(1);
        });
    if let Err(err) = thread {
        eprintln!("error: cannot start a thread: {err}");
        exit(1);
    }
}

fn send(report: &Report, data: &[u8]) {
    if protocol::write(stdout().lock(), report, data).is_err() {
        // There is no window any more.
        exit(1);
    }
}

fn answer(call: u64, result: Result<Vec<u8>>) {
    let (error, data) = match result {
        Ok(data) => (None, data),
        Err(err) => (Some(format!("{err:#}")), Vec::new()),
    };
    send(&Report::Answer { call, error }, &data);
}

/// Pages to show, with their version.
type Shown = Arc<Mutex<Option<(u64, Arc<PagedDocument>)>>>;

/// Draws the pages asked for: number of the call, version, page and width.
fn paint(shown: &Shown, calls: &Mutex<Receiver<(u64, u64, usize, u32)>>) {
    loop {
        let Ok((call, version, page, width)) = lock(calls).recv() else {
            return;
        };
        let shown = lock(shown).clone();
        let doc = shown.filter(|(known, _)| *known == version);
        let image = doc
            .context("this version is no longer there")
            .and_then(|(_, doc)| guard(|| preview::png(&doc, page, width)));
        answer(call, image);
    }
}

fn options(request: &Request) -> Options {
    Options {
        template: request.template.clone(),
        style: None,
        lang: request.lang.clone(),
        toc: request.toc,
        allow: request.allow.clone(),
        remote_images: request.remote_images,
        pdf_standards: request.standards.clone(),
        repeated: true,
    }
}

impl Message {
    fn new(level: Level, text: &str) -> Self {
        Self::fixed(level, text, None)
    }

    /// The fix comes from the engine, never from the text: a document that is
    /// quoted there could name another folder.
    fn fixed(level: Level, text: &str, fix: Option<&benzaiten::Fix>) -> Self {
        // The options of the command line are buttons here.
        let text = match fix {
            Some(fix) => text.replacen(&fix.to_string(), "", usize::MAX),
            None => text.to_string(),
        };
        let text = match fix {
            Some(_) => text.trim_end_matches([' ', '(', ')', ':', ';']),
            None => &text,
        };
        Self {
            level,
            text: printable(text),
            fix: fix.and_then(benzaiten::Fix::for_click).and_then(Fix::from),
        }
    }
}

impl Fix {
    /// `None` for a folder whose name cannot be shown as it is.
    fn from(fix: benzaiten::Fix) -> Option<Self> {
        Some(match fix {
            benzaiten::Fix::Allow(folder) => Self::Allow {
                folder: short(folder.to_str()?).to_string(),
            },
            benzaiten::Fix::RemoteImages => Self::RemoteImages,
        })
    }
}

/// Windows gives the real path of a disk in its long form, `\\?\C:\a`.
fn short(path: &str) -> &str {
    path.strip_prefix(r"\\?\")
        .filter(|rest| rest.as_bytes().get(1) == Some(&b':'))
        .unwrap_or(path)
}

/// What the thread knows.
struct Desk {
    shown: Shown,
    version: u64,
    work: Option<Work>,
}

/// The open document.
struct Work {
    id: u64,
    request: Request,
    watcher: Watcher,
    /// `None` when the last conversion failed.
    ready: Option<Ready>,
    /// PDFs that are written: they are no reason to convert.
    exported: Vec<PathBuf>,
}

struct Ready {
    compiler: Compiler,
    doc: Arc<PagedDocument>,
    messages: Vec<Message>,
}

impl Desk {
    fn run(&mut self, orders: &Receiver<Order>) {
        let mut pause = watch::pause(Duration::ZERO);
        loop {
            let first = match &self.work {
                Some(_) => orders.recv_timeout(pause),
                None => orders.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match first {
                Ok(first) => {
                    let mut waiting = std::iter::once(first).chain(orders.try_iter()).peekable();
                    while let Some(order) = waiting.next() {
                        // Only the last choice counts, unless a PDF is made of
                        // this one.
                        let replaced =
                            matches!(waiting.peek(), Some(Order::Preview { .. } | Order::Close));
                        match order {
                            Order::Export { call, path } => answer(call, self.export(&path)),
                            _ if replaced => {}
                            Order::Preview { id, after, request } => {
                                self.version = self.version.max(after);
                                self.open(id, request);
                            }
                            Order::Close => self.close(),
                            // For the other threads.
                            Order::Page { .. } => {}
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    let start = Instant::now();
                    let changed = self.work.as_mut().is_some_and(Work::has_changed);
                    pause = watch::pause(start.elapsed());
                    if changed {
                        self.convert();
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn open(&mut self, id: u64, request: Request) {
        let work = match self.work.take() {
            // The files of the last conversion still count if this one fails.
            Some(work) if work.request.path == request.path => Work {
                id,
                request,
                ..work
            },
            _ => {
                self.close();
                Work {
                    id,
                    request,
                    watcher: Watcher::default(),
                    ready: None,
                    exported: Vec::new(),
                }
            }
        };
        self.work = Some(work);
        self.convert();
    }

    fn close(&mut self) {
        self.work = None;
        *lock(&self.shown) = None;
        compile::clear_cache();
    }

    fn convert(&mut self) {
        let Some(work) = &mut self.work else {
            return;
        };
        self.version += 1;
        let (id, version) = (work.id, self.version);
        let tell = |step| {
            let event = Event {
                id,
                version,
                lost: false,
                step,
            };
            send(&Report::Step(event), &[]);
        };
        tell(Step::Working);
        match work.convert() {
            Ok((doc, messages)) => {
                let size = |(width, height)| Size { width, height };
                let pages = preview::sizes(&doc).into_iter().map(size).collect();
                *lock(&self.shown) = Some((version, doc));
                tell(Step::Ready { pages, messages });
            }
            Err(messages) => tell(Step::Failed { messages }),
        }
    }

    /// PDF to write at this path. The window writes it: the end of this process does
    /// not leave half of a file.
    fn export(&mut self, path: &Path) -> Result<Vec<u8>> {
        let work = self.work.as_mut().context("no document is open")?;
        let ready = work
            .ready
            .as_ref()
            .context("the document has an error, see the messages")?;
        if is_same_file(path, &work.request.path) || ready.compiler.uses(path) {
            bail!("this file belongs to the document: choose another name");
        }
        let bytes = guard(|| ready.compiler.pdf(&ready.doc))?;
        work.exported.push(path.to_path_buf());
        Ok(bytes)
    }
}

impl Work {
    fn outputs(&self) -> Outputs {
        Outputs::new(self.exported.iter().map(PathBuf::as_path))
    }

    fn has_changed(&mut self) -> bool {
        let outputs = self.outputs();
        self.watcher.has_changed(&outputs, &mut Stamps::new())
    }

    /// Pages and messages, or only messages when there is no page.
    fn convert(&mut self) -> Result<(Arc<PagedDocument>, Vec<Message>), Vec<Message>> {
        let options = options(&self.request);
        let outputs = self.outputs();
        let inputs = [self.request.path.clone()];
        let mut messages = Vec::new();
        let result = self.watcher.record(&options, &inputs, &outputs, || {
            guard(|| convert(&inputs[0], &options, &mut messages))
        });
        match result {
            Ok(ready) => {
                let shown = (ready.doc.clone(), ready.messages.clone());
                self.ready = Some(ready);
                Ok(shown)
            }
            Err(err) => {
                self.ready = None;
                let fix = benzaiten::Fix::of(&err);
                let text = format!("{err:#}");
                messages.insert(0, Message::fixed(Level::Error, &text, fix.as_ref()));
                Err(messages)
            }
        }
    }
}

/// Converts a file. The messages are there even if it fails.
fn convert(path: &Path, options: &Options, messages: &mut Vec<Message>) -> Result<Ready> {
    let document = Document::new(options, &[Input::read(path)?])?;
    let warning = |text: &String| Message::new(Level::Warning, text);
    messages.extend(document.warnings.iter().map(|text| {
        let fix = document.fixes.iter().find(|(known, _)| known == text);
        Message::fixed(Level::Warning, text, fix.map(|(_, fix)| fix))
    }));
    if let Some(config) = &document.config {
        let text = format!("settings read from {}", config.display());
        messages.push(Message::new(Level::Note, &text));
    }
    if !document.attached.is_empty() {
        let text = format!("attached files: {}", document.attached.join(", "));
        messages.push(Message::new(Level::Note, &text));
    }
    let name = path.file_name().unwrap_or(path.as_os_str());
    let compiler = Compiler::new(&document, &name.to_string_lossy());
    let (doc, warnings) = compiler.compile();
    messages.extend(warnings.iter().map(warning));
    Ok(Ready {
        doc: Arc::new(doc?),
        compiler,
        messages: messages.clone(),
    })
}

/// A bug of the engine on one document must not stop the application.
fn guard<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| {
        Err(anyhow!(
            "internal error: this document made the engine fail"
        ))
    })
}
