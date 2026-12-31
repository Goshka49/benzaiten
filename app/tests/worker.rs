//! The worker, with the engine in the process of the real application.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use benzaiten_app::protocol::{self, Event, Fix, Level, Message, Order, Report, Request, Step};
use benzaiten_app::worker::{Program, Worker};

/// Far less than the slow template needs, and enough for a busy machine.
const SOON: Duration = Duration::from_secs(30);

fn program() -> Program {
    Program::engine(env!("CARGO_BIN_EXE_benzaiten-app").into())
}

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
        let worker = Worker::new(program(), move |event| {
            let _ = sender.send(event);
        });
        Self {
            dir,
            worker,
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

    /// With a template that takes hours.
    fn slow(&self) -> Request {
        fs::create_dir_all(self.path("slow")).unwrap();
        fs::write(self.path("slow/template.yaml"), "").unwrap();
        let work = "#for a in range(10000) { for b in range(10000) { \
                    for c in range(10000) { let x = a + b + c } } }";
        fs::write(self.path("slow/template.typ"), work).unwrap();
        fs::write(self.path("slow.md"), "# Slow\n").unwrap();
        Request {
            template: Some(self.path("slow").display().to_string()),
            ..self.request("slow.md")
        }
    }

    /// Asks for a conversion that does not end by itself, and waits for its start.
    fn start_slow(&self) -> Event {
        let id = self.worker.preview(self.slow());
        loop {
            let event = self.events.recv_timeout(SOON).unwrap();
            if event.id == id && !event.lost {
                assert!(matches!(event.step, Step::Working), "{event:?}");
                // Now it is in the template.
                std::thread::sleep(Duration::from_millis(300));
                return event;
            }
        }
    }

    /// Nothing more is told.
    fn is_quiet(&self) -> bool {
        self.events.recv_timeout(Duration::from_secs(2)).err() == Some(RecvTimeoutError::Timeout)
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
        Step::Working | Step::Cancelled => &[],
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
    assert_eq!(bench.worker.export(&pdf).unwrap(), event.version);
    assert!(fs::read(&pdf).unwrap().starts_with(b"%PDF-"));
    // Not the source of the document.
    assert!(bench.worker.export(&bench.path("a.md")).is_err());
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
    assert!(bench.worker.export(&bench.path("a.pdf")).is_err());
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
    let version = bench.worker.export(&bench.path("a.pdf")).unwrap();
    let mut event = bench.done();
    while event.id != 2 {
        event = bench.done();
    }
    assert_eq!(event.version, version);
    // A cover, then the text.
    assert!(matches!(&event.step, Step::Ready { pages, .. } if pages.len() > 1));
    bench.worker.close();
    assert!(bench.worker.export(&bench.path("b.pdf")).is_err());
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
fn a_cancelled_conversion_can_run_again() {
    let bench = Bench::new(&[("a.md", "# One\n")]);
    let working = bench.start_slow();
    let engine = bench.worker.process();
    let start = Instant::now();
    bench.worker.cancel();
    let event = bench.done();
    assert!(start.elapsed() < SOON);
    assert!(
        matches!(event.step, Step::Cancelled) && event.lost,
        "{event:?}"
    );
    assert!(event.id == working.id && event.version > working.version);
    assert_eq!(bench.worker.process(), None);
    assert!(bench.is_quiet());
    // Once more changes nothing.
    bench.worker.cancel();
    assert!(bench.is_quiet());
    let mut request = bench.slow();
    request.template = None;
    let id = bench.worker.preview(request);
    let last = bench.done();
    assert!(matches!(last.step, Step::Ready { .. }), "{last:?}");
    assert!(last.id == id && last.version > event.version);
    assert_ne!(bench.worker.process(), engine);
    // Nothing is under way.
    bench.worker.cancel();
    assert!(bench.worker.page(last.version, 0, 100).is_some());
}

#[test]
fn another_document_does_not_wait_for_the_last_one() {
    let bench = Bench::new(&[("a.md", "# One\n")]);
    // Replaced.
    bench.start_slow();
    let start = Instant::now();
    let id = bench.worker.preview(bench.request("a.md"));
    let event = bench.done();
    assert!(
        event.id == id && matches!(event.step, Step::Ready { .. }),
        "{event:?}"
    );
    assert!(start.elapsed() < SOON);
    // Closed.
    let slow = bench.start_slow();
    assert!(slow.version > event.version);
    bench.worker.close();
    assert_eq!(bench.worker.process(), None);
    assert!(bench.is_quiet());
    let last = bench.worker.preview(bench.request("a.md"));
    let event = bench.done();
    assert!(
        event.id == last && event.version > slow.version,
        "{event:?}"
    );
}

#[test]
fn quick_changes_keep_the_same_engine() {
    let bench = Bench::new(&[("a.md", "# One\n"), ("b.md", "# Two\n")]);
    let mut request = bench.request("a.md");
    bench.worker.preview(request.clone());
    let first = bench.done();
    let engine = bench.worker.process();
    assert!(engine.is_some());
    for toc in [true, false, true] {
        request.toc = Some(toc);
        bench.worker.preview(request.clone());
        let event = bench.done();
        assert!(event.version > first.version && !event.lost, "{event:?}");
    }
    bench.worker.close();
    bench.worker.preview(bench.request("b.md"));
    bench.done();
    // After the delay given to a conversion that is replaced.
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(bench.worker.process(), engine);
}

#[test]
fn those_who_wait_get_an_answer() {
    let bench = Bench::new(&[("a.md", "# One\n")]);
    fs::write(bench.path("old.pdf"), "old").unwrap();
    bench.worker.preview(bench.request("a.md"));
    let first = bench.done();
    let stops: [&dyn Fn(); 2] = [&|| bench.worker.cancel(), &|| bench.worker.close()];
    for stop in stops {
        bench.start_slow();
        let (worker, pdf) = (&bench.worker, bench.path("old.pdf"));
        std::thread::scope(|scope| {
            let export = scope.spawn(|| worker.export(&pdf));
            std::thread::sleep(Duration::from_millis(300));
            assert!(!export.is_finished());
            stop();
            assert!(export.join().unwrap().is_err());
        });
        assert!(bench.worker.page(first.version, 0, 100).is_none());
        assert!(bench.worker.export(&bench.path("old.pdf")).is_err());
    }
    assert_eq!(fs::read(bench.path("old.pdf")).unwrap(), b"old");
    let left = fs::read_dir(bench.dir.path()).unwrap();
    let mut left = left.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    assert!(!left.any(|name| name.ends_with("tmp")));
}

#[test]
fn an_engine_that_makes_no_sense_is_an_error() {
    let (sender, events) = mpsc::channel();
    let mut program = program();
    program.args = vec!["--version".into()];
    let mut worker = Worker::new(program.clone(), move |event| {
        let _ = sender.send(event);
    });
    let request = Bench::new(&[]).request("a.md");
    let id = worker.preview(request.clone());
    let event = events.recv_timeout(SOON).unwrap();
    assert!(event.id == id && event.lost, "{event:?}");
    assert_eq!(messages(&event)[0].level, Level::Error);
    // It is not started again by itself.
    assert!(events.recv_timeout(Duration::from_secs(1)).is_err());
    assert_eq!(worker.process(), None);
    // A program that is not there.
    let (sender, events) = mpsc::channel();
    program.path = PathBuf::from("no-such-program");
    worker = Worker::new(program, move |event| {
        let _ = sender.send(event);
    });
    worker.preview(request);
    let event = events.recv_timeout(SOON).unwrap();
    assert!(
        messages(&event)[0].text.contains("cannot start"),
        "{event:?}"
    );
}

#[cfg(unix)]
#[test]
fn an_engine_that_dies_is_an_error() {
    let bench = Bench::new(&[("a.md", "# One\n")]);
    let kill = || {
        let id = bench.worker.process().unwrap().to_string();
        let done = Command::new("kill").args(["-9", &id]).status().unwrap();
        assert!(done.success());
        id
    };
    let working = bench.start_slow();
    let id = kill();
    let event = bench.done();
    assert!(matches!(event.step, Step::Failed { .. }), "{event:?}");
    assert!(event.lost && event.id == working.id && event.version > working.version);
    assert_eq!(messages(&event)[0].level, Level::Error);
    assert!(bench.is_quiet());
    // The system has forgotten it.
    let known = Command::new("kill")
        .args(["-0", &id])
        .stderr(Stdio::null())
        .status();
    assert!(!known.unwrap().success());
    // The same while nothing is under way.
    bench.worker.preview(bench.request("a.md"));
    assert!(matches!(bench.done().step, Step::Ready { .. }));
    kill();
    let event = bench.done();
    assert!(
        matches!(event.step, Step::Failed { .. }) && event.lost,
        "{event:?}"
    );
    bench.worker.preview(bench.request("a.md"));
    assert!(matches!(bench.done().step, Step::Ready { .. }));
    // Without a document, there is nothing to tell.
    bench.worker.close();
    kill();
    assert!(bench.is_quiet());
}

#[test]
fn the_engine_ends_with_the_window() {
    let bench = Bench::new(&[]);
    let program = program();
    let mut engine = Command::new(&program.path)
        .args(&program.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let order = Order::Preview {
        id: 1,
        after: 7,
        request: bench.slow(),
    };
    let mut input = engine.stdin.take().unwrap();
    let mut output = engine.stdout.take().unwrap();
    protocol::write(&mut input, &order, &[]).unwrap();
    let (report, _) = protocol::read::<Report>(&mut output).unwrap();
    assert!(
        matches!(&report, Report::Step(Event { version: 8, .. })),
        "{report:?}"
    );
    std::thread::sleep(Duration::from_millis(300));
    assert!(engine.try_wait().unwrap().is_none());
    drop(input);
    let start = Instant::now();
    while engine.try_wait().unwrap().is_none() {
        if start.elapsed() > SOON {
            engine.kill().unwrap();
            panic!("still there");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
