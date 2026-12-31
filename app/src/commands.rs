//! Commands that the interface calls. A failure is a text to show.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use benzaiten::default_output;
use benzaiten::template::{self, Asset, Origin};
use benzaiten_app::editor::{self, Added, Created, Editor, Json, Saved};
use benzaiten_app::protocol::Request;
use benzaiten_app::worker::Worker;
use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder};

type Answer<T> = Result<T, String>;

/// What the commands remember.
#[derive(Default)]
pub struct Session {
    /// File given at launch.
    file: Option<PathBuf>,
    /// Document on the screen, to propose a place for its PDF.
    document: Mutex<Option<PathBuf>>,
    /// PDFs that were written: the only files that can be opened from here.
    exported: Mutex<HashSet<PathBuf>>,
}

impl Session {
    pub fn new(file: Option<PathBuf>) -> Self {
        Self {
            file,
            ..Self::default()
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn failure(err: impl std::fmt::Display) -> String {
    benzaiten::printable(&format!("{err:#}"))
}

#[derive(Serialize)]
pub struct Start {
    version: &'static str,
    templates: Vec<Template>,
    file: Option<PathBuf>,
}

#[derive(Serialize)]
pub struct Template {
    name: String,
    origin: &'static str,
}

#[tauri::command(async)]
pub fn start(session: State<Session>) -> Start {
    Start {
        version: env!("CARGO_PKG_VERSION"),
        templates: templates(),
        file: session.file.clone(),
    }
}

#[tauri::command(async)]
pub fn templates() -> Vec<Template> {
    let entry = |(name, origin)| Template {
        name,
        origin: match origin {
            Origin::BuiltIn => "built-in",
            Origin::Stored => "stored",
        },
    };
    template::available().into_iter().map(entry).collect()
}

/// Dialog of the system, in front of the window.
fn dialog(window: &WebviewWindow) -> FileDialogBuilder<tauri::Wry> {
    window.dialog().file().set_parent(window)
}

fn chosen(file: Option<tauri_plugin_dialog::FilePath>) -> Answer<Option<PathBuf>> {
    file.map(|file| file.into_path().map_err(failure))
        .transpose()
}

#[tauri::command(async)]
pub fn pick_document(window: WebviewWindow) -> Answer<Option<PathBuf>> {
    let file = dialog(&window)
        .add_filter("Markdown", &["md", "markdown", "txt"])
        .blocking_pick_file();
    chosen(file)
}

#[tauri::command(async)]
pub fn pick_template(window: WebviewWindow) -> Answer<Option<PathBuf>> {
    chosen(dialog(&window).blocking_pick_folder())
}

#[tauri::command(async)]
pub fn pick_folder(window: WebviewWindow) -> Answer<Option<PathBuf>> {
    chosen(dialog(&window).blocking_pick_folder())
}

#[tauri::command(async)]
pub fn pick_output(window: WebviewWindow, session: State<Session>) -> Answer<Option<PathBuf>> {
    let mut builder = dialog(&window).add_filter("PDF", &["pdf"]);
    if let Some(document) = lock(&session.document).clone() {
        let output = default_output(&document);
        if let Some(folder) = output.parent() {
            builder = builder.set_directory(folder);
        }
        if let Some(name) = output.file_name() {
            builder = builder.set_file_name(name.to_string_lossy());
        }
    }
    match chosen(builder.blocking_save_file())? {
        Some(path) => with_extension(path).map(Some),
        None => Ok(None),
    }
}

/// Some dialogs do not add the extension. They did not ask either whether the
/// file with this name can be replaced.
fn with_extension(path: PathBuf) -> Answer<PathBuf> {
    let is_pdf = |path: &Path| {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
    };
    if is_pdf(&path) {
        return Ok(path);
    }
    let mut name = path.into_os_string();
    name.push(".pdf");
    let path = PathBuf::from(name);
    if path.exists() {
        return Err(format!("{} already exists", failure(path.display())));
    }
    Ok(path)
}

#[tauri::command(async)]
pub fn preview(request: Request, worker: State<Worker>, session: State<Session>) -> u64 {
    // In one step, so that the last request is the one of the document.
    let mut document = lock(&session.document);
    *document = Some(request.path.clone());
    worker.preview(request)
}

/// Stops the conversion under way.
#[tauri::command(async)]
pub fn cancel(worker: State<Worker>) {
    worker.cancel();
}

#[tauri::command(async)]
pub fn close_document(worker: State<Worker>, session: State<Session>) {
    let mut document = lock(&session.document);
    *document = None;
    worker.close();
}

/// Gives the version that was written. It can wait for a long conversion: on a thread of
/// its own, since a computer with one core has one thread for all the commands.
#[tauri::command]
pub async fn export_pdf(path: PathBuf, app: AppHandle) -> Answer<u64> {
    let export = move || {
        let version = app.state::<Worker>().export(&path).map_err(failure)?;
        lock(&app.state::<Session>().exported).insert(path);
        Ok(version)
    };
    tauri::async_runtime::spawn_blocking(export)
        .await
        .map_err(failure)?
}

/// Refuses what is not a PDF of this session.
fn exported(session: &Session, path: &Path) -> Answer<()> {
    if lock(&session.exported).contains(path) {
        return Ok(());
    }
    Err("this file was not exported from here".to_string())
}

#[tauri::command(async)]
pub fn open_file(path: PathBuf, session: State<Session>) -> Answer<()> {
    exported(&session, &path)?;
    tauri_plugin_opener::open_path(&path, None::<&str>).map_err(failure)
}

#[tauri::command(async)]
pub fn show_file(path: PathBuf, session: State<Session>) -> Answer<()> {
    exported(&session, &path)?;
    tauri_plugin_opener::reveal_item_in_dir(&path).map_err(failure)
}

#[tauri::command(async)]
pub fn template_schema() -> editor::Keys {
    editor::schema()
}

#[tauri::command(async)]
pub fn template_fonts(editor: State<Editor>) -> Vec<String> {
    editor.fonts()
}

#[tauri::command(async)]
pub fn open_template(template: String, editor: State<Editor>) -> Answer<editor::State> {
    editor.open(&template).map_err(failure)
}

#[tauri::command(async)]
pub fn create_template(
    name: String,
    from: Option<editor::From>,
    editor: State<Editor>,
) -> Answer<Created> {
    editor.create(&name, from).map_err(failure)
}

#[tauri::command(async)]
pub fn template_state(editor: State<Editor>) -> Option<editor::State> {
    editor.state()
}

#[tauri::command(async)]
pub fn change_template(
    path: Vec<String>,
    value: Json,
    editor: State<Editor>,
) -> Answer<editor::State> {
    editor.set(&path, &value).map_err(failure)
}

#[tauri::command(async)]
pub fn write_template_text(
    name: String,
    text: String,
    editor: State<Editor>,
) -> Answer<editor::State> {
    editor.set_text(&name, &text).map_err(failure)
}

/// Copies a file that the user chooses in the working copy of the template.
#[tauri::command(async)]
pub fn add_template_file(
    kind: String,
    window: WebviewWindow,
    editor: State<Editor>,
) -> Answer<Option<Added>> {
    let (asset, name, extensions) = match kind.as_str() {
        "font" => (Asset::Font, "TTF, OTF", template::FONT_FILES),
        _ => (
            Asset::Image,
            "PNG, JPEG, SVG, PDF",
            benzaiten::pages::BACKGROUNDS,
        ),
    };
    let file = dialog(&window)
        .add_filter(name, extensions)
        .blocking_pick_file();
    let add = |file: PathBuf| editor.add(&file, asset).map_err(failure);
    chosen(file)?.map(add).transpose()
}

#[tauri::command(async)]
pub fn save_template(force: bool, editor: State<Editor>) -> Answer<Saved> {
    editor.save(force).map_err(failure)
}

#[tauri::command(async)]
pub fn close_template(editor: State<Editor>) {
    editor.close();
}

#[tauri::command(async)]
pub fn show_template(editor: State<Editor>) -> Answer<()> {
    let state = editor.state().ok_or("no template is open")?;
    tauri_plugin_opener::reveal_item_in_dir(&state.path).map_err(failure)
}

#[tauri::command(async)]
pub fn pick_model(window: WebviewWindow) -> Answer<Option<PathBuf>> {
    let file = dialog(&window)
        .add_filter("Word, LibreOffice", &["docx", "dotx", "odt", "ott"])
        .blocking_pick_file();
    chosen(file)
}

#[tauri::command(async)]
pub fn sample_document(lang: String, editor: State<Editor>) -> Answer<PathBuf> {
    editor.sample(&lang).map_err(failure)
}

/// Ends the application, whatever is not saved.
#[tauri::command(async)]
pub fn quit(app: AppHandle) {
    app.exit(0);
}

/// The command for the terminal, on macOS. Elsewhere, the installer adds it.
#[cfg(target_os = "macos")]
mod terminal {
    use super::{failure, Answer};
    use benzaiten_app::command_link as link;
    pub use benzaiten_app::command_link::State;
    use std::path::{Path, PathBuf};

    fn command() -> Option<PathBuf> {
        link::bundled(&std::env::current_exe().ok()?)
    }

    pub fn state() -> Answer<Option<State>> {
        command()
            .map(|command| link::state(Path::new(link::LINK), &command).map_err(failure))
            .transpose()
    }

    pub fn install(prompt: &str, replace: bool) -> Answer<bool> {
        let command = command().ok_or("this copy of Benzaiten does not hold the command")?;
        let ask = |command: &Path, place: &Path| link::with_password(prompt, command, place);
        link::install(Path::new(link::LINK), &command, replace, ask).map_err(failure)
    }
}

#[cfg(not(target_os = "macos"))]
mod terminal {
    use super::Answer;

    pub type State = ();

    pub fn state() -> Answer<Option<State>> {
        Ok(None)
    }

    pub fn install(_: &str, _: bool) -> Answer<bool> {
        Err("the installer of Benzaiten adds the command on this system".to_string())
    }
}

/// `null` when there is no command to install from here.
#[tauri::command(async)]
pub fn command_state() -> Answer<Option<terminal::State>> {
    terminal::state()
}

/// `false` when the user closed the password dialog. `replace` allows to replace
/// a command that was installed in another way.
#[tauri::command(async)]
pub fn install_command(prompt: String, replace: bool) -> Answer<bool> {
    terminal::install(&prompt, replace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdf_gets_its_extension_without_replacing_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        assert_eq!(with_extension(at("a.PDF")), Ok(at("a.PDF")));
        assert_eq!(with_extension(at("report 1.2")), Ok(at("report 1.2.pdf")));
        std::fs::write(at("a.pdf"), "").unwrap();
        assert!(with_extension(at("a")).is_err());
        assert_eq!(with_extension(at("a.pdf")), Ok(at("a.pdf")));
    }

    #[test]
    fn only_an_exported_pdf_can_be_opened() {
        let session = Session::default();
        let path = Path::new("/a.pdf");
        assert!(exported(&session, path).is_err());
        lock(&session.exported).insert(path.to_path_buf());
        assert!(exported(&session, path).is_ok());
    }
}
