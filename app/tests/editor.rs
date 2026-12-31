//! Templates of the storage folder, created and changed, then used by the engine of the
//! real application. One test alone: it chooses the storage folder of the process.

use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use benzaiten::meta::Value;
use benzaiten_app::editor::{Editor, From, Json};
use benzaiten_app::protocol::{Request, Step};
use benzaiten_app::worker::{Program, Worker};

fn text(value: &str) -> Json {
    Json(Value::Text(value.to_string()))
}

#[test]
fn a_new_template_is_created_changed_and_seen() {
    let home = tempfile::tempdir().unwrap();
    for name in ["HOME", "APPDATA", "XDG_CONFIG_HOME"] {
        std::env::set_var(name, home.path());
    }
    let editor = Editor::default();
    let state = editor.create("house", None).unwrap().state;
    assert_eq!((state.origin, state.dirty), ("stored", false));
    for wrong in ["house", "report", "Default", "../a", "a/b", ""] {
        assert!(editor.create(wrong, None).is_err(), "{wrong}");
    }

    // The example with the working copy, which changes by itself.
    let (sender, events) = mpsc::channel();
    let program = Program::engine(env!("CARGO_BIN_EXE_benzaiten-app").into());
    let worker = Worker::new(program, move |event| {
        let _ = sender.send(event);
    });
    let done = || loop {
        let event = events.recv_timeout(Duration::from_secs(120)).unwrap();
        match event.step {
            Step::Working => {}
            Step::Ready { pages, messages } => return (pages, messages),
            step => panic!("{step:?}"),
        }
    };
    for lang in ["en", "fr"] {
        worker.preview(Request {
            path: editor.sample(lang).unwrap(),
            template: Some(state.folder.display().to_string()),
            lang: None,
            toc: None,
            standards: Vec::new(),
            remote_images: false,
            allow: Vec::new(),
        });
        let (pages, messages) = done();
        assert!(pages.len() > 3 && messages.is_empty(), "{messages:?}");
        assert!((pages[0].width - 595.3).abs() < 1.0);
    }
    let path = ["page", "format"].map(String::from);
    let state = editor.set(&path, &text("a5")).unwrap();
    assert!(state.dirty);
    assert!((done().0[0].width - 419.5).abs() < 1.0);

    assert!(editor.save(false).unwrap().conflicts.is_empty());
    let saved = |path: &Path| fs::read_to_string(path.join("template.yaml")).unwrap();
    assert!(saved(&state.path).contains("format: a5"));
    // The comments of the user stay.
    assert!(saved(&state.path).contains("# font: Calibri"));

    let from = From::Template {
        name: "house".to_string(),
    };
    let copy = editor.create("house 2", Some(from)).unwrap().state;
    assert_eq!(saved(&copy.path), saved(&state.path));

    // A model that cannot be read leaves nothing behind.
    let model = home.path().join("model.docx");
    fs::write(&model, "x").unwrap();
    let from = From::Office { path: model };
    assert!(editor.create("model", Some(from)).is_err());
    let names = benzaiten::template::available();
    assert!(!names.iter().any(|(name, _)| name == "model"));

    // Nor removes the template that another program makes in the meantime.
    #[cfg(unix)]
    {
        let model = home.path().join("slow.docx");
        let made = std::process::Command::new("mkfifo").arg(&model).status();
        assert!(made.unwrap().success());
        let other = state.path.with_file_name("slow");
        std::thread::scope(|scope| {
            let from = From::Office {
                path: model.clone(),
            };
            let create = scope.spawn(|| editor.create("slow", Some(from)));
            // Opens once the import reads it, so after its check of the name.
            let pipe = fs::OpenOptions::new().write(true).open(&model).unwrap();
            fs::create_dir(&other).unwrap();
            fs::write(other.join("template.yaml"), "mine").unwrap();
            drop(pipe);
            assert!(create.join().unwrap().is_err());
        });
        assert_eq!(saved(&other), "mine");
    }
    editor.clear();
}
