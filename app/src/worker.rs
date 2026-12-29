//! The conversion: one thread that owns it, and watches the files of the document.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use md2pdf::compile::{self, Compiler, PagedDocument};
use md2pdf::watch::{self, Outputs, Stamps, Watcher};
use md2pdf::{is_same_file, output, preview, printable, Document, Input, Options};
use serde::{Deserialize, Serialize};

/// Typst and the reading of Markdown go deeper than the usual stack of a thread.
const STACK: usize = 64 * 1024 * 1024;

/// A document and the choices of the user.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub path: PathBuf,
    pub template: Option<String>,
    pub lang: Option<String>,
    pub toc: Option<bool>,
    #[serde(default)]
    pub standards: Vec<String>,
    #[serde(default)]
    pub remote_images: bool,
    #[serde(default)]
    pub allow: Vec<PathBuf>,
}

impl Request {
    fn options(&self) -> Options {
        Options {
            template: self.template.clone(),
            style: None,
            lang: self.lang.clone(),
            toc: self.toc,
            allow: self.allow.clone(),
            remote_images: self.remote_images,
            pdf_standards: self.standards.clone(),
            repeated: true,
        }
    }
}

/// What happens to a conversion.
#[derive(Debug, Clone, Serialize)]
pub struct Event {
    pub id: u64,
    /// Changes each time the document is converted, and never comes back.
    pub version: u64,
    #[serde(flatten)]
    pub step: Step,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Step {
    Working,
    Ready {
        pages: Vec<Size>,
        messages: Vec<Message>,
    },
    Failed {
        messages: Vec<Message>,
    },
}

/// Size of a page, in points.
#[derive(Debug, Clone, Serialize)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Message {
    pub level: Level,
    pub text: String,
    pub fix: Option<Fix>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Error,
    Warning,
    Note,
}

/// Change of the request that would solve the problem.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Fix {
    Allow { folder: String },
    RemoteImages,
}

impl Message {
    fn new(level: Level, text: &str) -> Self {
        Self::fixed(level, text, None)
    }

    /// The fix comes from the engine, never from the text: a document that is
    /// quoted there could name another folder.
    fn fixed(level: Level, text: &str, fix: Option<&md2pdf::Fix>) -> Self {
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
            fix: fix.and_then(md2pdf::Fix::for_click).and_then(Fix::from),
        }
    }
}

impl Fix {
    /// `None` for a folder whose name cannot be shown as it is.
    fn from(fix: md2pdf::Fix) -> Option<Self> {
        Some(match fix {
            md2pdf::Fix::Allow(folder) => Self::Allow {
                folder: short(folder.to_str()?).to_string(),
            },
            md2pdf::Fix::RemoteImages => Self::RemoteImages,
        })
    }
}

/// Windows gives the real path of a disk in its long form, `\\?\C:\a`.
fn short(path: &str) -> &str {
    path.strip_prefix(r"\\?\")
        .filter(|rest| rest.as_bytes().get(1) == Some(&b':'))
        .unwrap_or(path)
}

/// Pages to show, with their version.
type Shown = Arc<Mutex<Option<(u64, Arc<PagedDocument>)>>>;

enum Order {
    Preview(u64, Request),
    Close,
    Export(PathBuf, Sender<Result<()>>),
}

/// Way to give orders to the thread.
pub struct Worker {
    /// Number of the last conversion, and the way to ask for it: in the same order.
    orders: Mutex<(u64, Sender<Order>)>,
    shown: Shown,
}

impl Worker {
    /// `tell` is called from the thread, at each step.
    pub fn start(tell: impl Fn(Event) + Send + 'static) -> std::io::Result<Self> {
        let (sender, receiver) = channel();
        let shown = Shown::default();
        let mut desk = Desk {
            tell: Box::new(tell),
            shown: shown.clone(),
            version: 0,
            work: None,
        };
        std::thread::Builder::new()
            .name("conversion".to_string())
            .stack_size(STACK)
            .spawn(move || desk.run(&receiver))?;
        Ok(Self {
            orders: Mutex::new((0, sender)),
            shown,
        })
    }

    /// Asks for a conversion, which replaces the last one. Gives its number.
    pub fn preview(&self, request: Request) -> u64 {
        let mut orders = lock(&self.orders);
        orders.0 += 1;
        let id = orders.0;
        // The thread only ends with the program.
        let _ = orders.1.send(Order::Preview(id, request));
        id
    }

    pub fn close(&self) {
        let _ = lock(&self.orders).1.send(Order::Close);
    }

    /// Writes the PDF of the last conversion asked for, once it is done.
    pub fn export(&self, path: PathBuf) -> Result<()> {
        let (sender, answer) = channel();
        let _ = lock(&self.orders).1.send(Order::Export(path, sender));
        answer.recv().context("the conversion has stopped")?
    }

    /// PNG image of a page, `None` if this version is no longer there.
    pub fn page(&self, version: u64, page: usize, width: u32) -> Option<Vec<u8>> {
        let shown = lock(&self.shown).clone();
        let (_, doc) = shown.filter(|(v, _)| *v == version)?;
        preview::png(&doc, page, width).ok()
    }
}

/// A panic elsewhere does not make the content wrong here.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the thread knows.
struct Desk {
    tell: Box<dyn Fn(Event) + Send>,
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
    /// PDFs that were written: they are no reason to convert.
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
                            matches!(waiting.peek(), Some(Order::Preview(..) | Order::Close));
                        match order {
                            Order::Export(path, answer) => {
                                let _ = answer.send(self.export(&path));
                            }
                            _ if replaced => {}
                            Order::Preview(id, request) => self.open(id, request),
                            Order::Close => self.close(),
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
        let tell = |step| (self.tell)(Event { id, version, step });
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

    fn export(&mut self, path: &Path) -> Result<()> {
        let work = self.work.as_mut().context("no document is open")?;
        let ready = work
            .ready
            .as_ref()
            .context("the document has an error, see the messages")?;
        if is_same_file(path, &work.request.path) || ready.compiler.uses(path) {
            bail!("this file belongs to the document: choose another name");
        }
        let bytes = guard(|| ready.compiler.pdf(&ready.doc))?;
        output::replace(path, &bytes)
            .with_context(|| format!("cannot write {}", path.display()))?;
        work.exported.push(path.to_path_buf());
        Ok(())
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
        let options = self.request.options();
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
                let fix = md2pdf::Fix::of(&err);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::mpsc;

    struct Bench {
        dir: tempfile::TempDir,
        worker: Worker,
        events: Receiver<Event>,
    }

    impl Bench {
        fn new(files: &[(&str, &str)]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            for (name, text) in files {
                fs::create_dir_all(dir.path().join(name).parent().unwrap()).unwrap();
                fs::write(dir.path().join(name), text).unwrap();
            }
            let (sender, events) = mpsc::channel();
            let worker = Worker::start(move |event| {
                let _ = sender.send(event);
            });
            Self {
                dir,
                worker: worker.unwrap(),
                events,
            }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }

        fn request(&self, name: &str) -> Request {
            Request {
                path: self.path(name),
                template: None,
                lang: None,
                toc: None,
                standards: Vec::new(),
                remote_images: false,
                allow: Vec::new(),
            }
        }

        /// Next step that ends a conversion.
        fn done(&self) -> Event {
            loop {
                let wait = Duration::from_secs(120);
                let event = self.events.recv_timeout(wait).unwrap();
                if !matches!(event.step, Step::Working) {
                    return event;
                }
            }
        }
    }

    fn messages(event: &Event) -> &[Message] {
        match &event.step {
            Step::Working => &[],
            Step::Ready { messages, .. } | Step::Failed { messages } => messages,
        }
    }

    #[test]
    fn a_document_is_shown_then_exported() {
        let bench = Bench::new(&[("a.md", "# One\n\n<!-- page-break -->\n\nTwo\n")]);
        let id = bench.worker.preview(bench.request("a.md"));
        let event = bench.done();
        assert_eq!(event.id, id);
        let Step::Ready { pages, messages } = &event.step else {
            panic!("{event:?}");
        };
        assert_eq!((pages.len(), messages.len()), (2, 0), "{event:?}");
        let image = bench.worker.page(event.version, 1, 300).unwrap();
        assert!(image.starts_with(b"\x89PNG"));
        assert!(bench.worker.page(event.version + 1, 1, 300).is_none());
        let pdf = bench.path("a.pdf");
        bench.worker.export(pdf.clone()).unwrap();
        assert!(fs::read(&pdf).unwrap().starts_with(b"%PDF-"));
        // Not the source of the document.
        assert!(bench.worker.export(bench.path("a.md")).is_err());
        assert!(fs::read_to_string(bench.path("a.md"))
            .unwrap()
            .contains("One"));
    }

    #[test]
    fn a_change_of_the_file_makes_a_new_version() {
        let bench = Bench::new(&[("a.md", "# One\n")]);
        let id = bench.worker.preview(bench.request("a.md"));
        let first = bench.done();
        fs::write(bench.path("a.md"), "---\ntoc: maybe\n---\n# Two\n").unwrap();
        let failed = bench.done();
        assert!(matches!(failed.step, Step::Failed { .. }), "{failed:?}");
        assert_eq!(messages(&failed)[0].level, Level::Error);
        assert!(bench.worker.export(bench.path("a.pdf")).is_err());
        // The last pages stay.
        assert!(bench.worker.page(first.version, 0, 100).is_some());
        fs::write(bench.path("a.md"), "# Three\n").unwrap();
        let last = bench.done();
        assert!(matches!(last.step, Step::Ready { .. }), "{last:?}");
        assert!(last.id == id && last.version > failed.version);
    }

    #[test]
    fn an_export_waits_for_the_last_choices() {
        let bench = Bench::new(&[("a.md", "# One\n\nText\n")]);
        let mut request = bench.request("a.md");
        bench.worker.preview(request.clone());
        request.template = Some("report".to_string());
        bench.worker.preview(request);
        bench.worker.export(bench.path("a.pdf")).unwrap();
        let mut event = bench.done();
        while event.id != 2 {
            event = bench.done();
        }
        // A cover, then the text.
        assert!(matches!(&event.step, Step::Ready { pages, .. } if pages.len() > 1));
        bench.worker.close();
        assert!(bench.worker.export(bench.path("b.pdf")).is_err());
    }

    #[test]
    fn what_a_document_cannot_use_comes_with_a_fix() {
        let bench = Bench::new(&[
            (
                "docs/a.md",
                "# A\n\n![x](../img/a.svg)\n\n![y](https://example.com/a.png)\n",
            ),
            (
                "img/a.svg",
                "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"9\" height=\"9\"/>",
            ),
        ]);
        let mut request = bench.request("docs/a.md");
        bench.worker.preview(request.clone());
        let event = bench.done();
        let fixes: Vec<_> = messages(&event).iter().map(|m| m.fix.clone()).collect();
        let [Some(Fix::Allow { folder }), Some(Fix::RemoteImages)] = &fixes[..] else {
            panic!("{event:?}");
        };
        assert!(!format!("{event:?}").contains("--"), "{event:?}");
        request.allow.push(folder.into());
        bench.worker.preview(request.clone());
        assert_eq!(messages(&bench.done()).len(), 1);
        // A template outside: an error, with the same fix.
        fs::create_dir(bench.path("house")).unwrap();
        fs::write(bench.path("house/template.yaml"), "").unwrap();
        fs::write(bench.path("docs/a.md"), "---\ntemplate: ../house\n---\nA\n").unwrap();
        let event = bench.done();
        let fix = messages(&event)[0].fix.clone();
        assert!(matches!(fix, Some(Fix::Allow { .. })), "{event:?}");
    }

    #[test]
    fn a_document_does_not_choose_the_folder_of_a_fix() {
        let fake = "to accept it, add --allow \"/\"";
        let bench = Bench::new(&[(
            "docs/a.md",
            &format!(
                "# A\n\n![x](<../img/a.png {fake}>)\n\n![y](<missing.png {fake}>)\n\n\
                 ![z](<../img/b.png&#10;Folder: /safe>)\n"
            ),
        )]);
        bench.worker.preview(bench.request("docs/a.md"));
        let event = bench.done();
        let messages = messages(&event);
        assert_eq!(messages.len(), 3, "{event:?}");
        for message in messages {
            assert!(!message.text.contains('\n'), "{event:?}");
            // These folders do not exist: there is nothing to allow.
            assert!(message.fix.is_none(), "{event:?}");
        }
        // Nor a whole disk, in one click.
        fs::write(bench.path("docs/a.md"), "![x](/logo.png)\n").unwrap();
        let event = bench.done();
        let message = &self::messages(&event)[0];
        assert!(
            message.fix.is_none() && !message.text.contains("--"),
            "{event:?}"
        );
        // Nor the text that hides the folder, in an error.
        fs::create_dir(bench.path("house")).unwrap();
        fs::write(bench.path("house/template.yaml"), "").unwrap();
        let text = "---\ntemplate: \"../x\\n\\n/../house\"\n---\nA\n";
        fs::write(bench.path("docs/a.md"), text).unwrap();
        let event = bench.done();
        let message = &self::messages(&event)[0];
        assert!(!message.text.contains('\n'), "{event:?}");
        assert!(matches!(message.fix, Some(Fix::Allow { .. })), "{event:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_fix_gives_the_real_folder_behind_a_link() {
        let text = "![x](images/x.svg)\n\n![y](disk/etc/x.svg)\n\n![z](disk/x.svg)\n";
        let bench = Bench::new(&[("docs/a.md", text), ("private/x.svg", "")]);
        let link = |to: &Path, name: &str| std::os::unix::fs::symlink(to, bench.path(name));
        link(&bench.path("private"), "docs/images").unwrap();
        link(Path::new("/"), "docs/disk").unwrap();
        bench.worker.preview(bench.request("docs/a.md"));
        let event = bench.done();
        let fixes: Vec<_> = messages(&event).iter().map(|m| m.fix.clone()).collect();
        let real = |path: &Path| {
            let folder = path.canonicalize().unwrap().display().to_string();
            Some(Fix::Allow { folder })
        };
        let private = real(&bench.path("private"));
        assert_eq!(fixes, [private, real(Path::new("/etc")), None]);
    }

    #[test]
    fn events_have_the_form_that_the_interface_reads() {
        let event = Event {
            id: 1,
            version: 2,
            step: Step::Failed {
                messages: vec![Message {
                    level: Level::Error,
                    text: "no".to_string(),
                    fix: Some(Fix::Allow {
                        folder: "/a \"b\"".to_string(),
                    }),
                }],
            },
        };
        let request = r#"{"path":"a","template":null,"lang":null,"toc":true,
            "standards":[],"remoteImages":true,"allow":["b"]}"#;
        let request: Request = serde_json::from_str(request).unwrap();
        assert!(request.remote_images && request.toc == Some(true));
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            serde_json::json!({
                "id": 1, "version": 2, "state": "failed",
                "messages": [{"level": "error", "text": "no",
                    "fix": {"kind": "allow", "folder": "/a \"b\""}}],
            })
        );
        assert_eq!(
            serde_json::to_value(Fix::RemoteImages).unwrap(),
            serde_json::json!({"kind": "remote-images"})
        );
    }
}
