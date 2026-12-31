//! Desktop application of Benzaiten. The interface is in `ui/`, the engine in the
//! `benzaiten` library.

// No terminal next to the window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod pages;

use std::path::PathBuf;

use benzaiten_app::editor::Editor;
use benzaiten_app::engine;
#[cfg(windows)]
use benzaiten_app::path_variable;
use benzaiten_app::worker::{Program, Worker};
use commands::Session;
use serde_json::json;
use tauri::{DragDropEvent, Emitter, Manager, RunEvent, UriSchemeResponder, WindowEvent};

fn main() {
    // Before anything that needs a screen: the checks of a release use it.
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_ref().is_some_and(|arg| arg == "--version") {
        println!("benzaiten-app {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if first.as_ref().is_some_and(|arg| arg == engine::ARGUMENT) {
        engine::run(args.next().as_ref().and_then(|version| version.to_str()));
    }
    // The installer of Windows gives these two.
    #[cfg(windows)]
    if let Some(change) = first.as_ref().and_then(|arg| path_change(arg)) {
        if let Err(err) = change() {
            eprintln!("error: {err:#}");
            std::process::exit(1);
        }
        return;
    }
    // The macOS of the past gave options of its own.
    let file = first
        .filter(|arg| !arg.to_string_lossy().starts_with('-'))
        .and_then(|arg| std::path::absolute(PathBuf::from(arg)).ok());

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Session::new(file))
        .manage(Editor::default())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            quit_like_close(app)?;
            let handle = app.handle().clone();
            // Without a window, there is nobody to tell.
            app.manage(Worker::new(Program::this()?, move |event| {
                let _ = handle.emit("preview", event);
            }));
            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol("page", |context, request, responder| {
            let app = context.app_handle().clone();
            let path = request.uri().path().to_string();
            tauri::async_runtime::spawn_blocking(move || {
                let responder: UriSchemeResponder = responder;
                responder.respond(pages::answer(&app.state::<Worker>(), &path));
            });
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.state::<Editor>().is_open() {
                    api.prevent_close();
                    // What was just typed is not here yet. The interface sends it, asks
                    // what to do if something is not saved, then calls `quit`.
                    let _ = window.emit("closing", ());
                }
                return;
            }
            let WindowEvent::DragDrop(event) = event else {
                return;
            };
            let (state, paths) = match event {
                DragDropEvent::Enter { paths, .. } => ("over", paths.as_slice()),
                DragDropEvent::Drop { paths, .. } => ("drop", paths.as_slice()),
                DragDropEvent::Leave => ("leave", [].as_slice()),
                _ => return,
            };
            let _ = window.emit("drop", json!({ "state": state, "paths": paths }));
        })
        .invoke_handler(tauri::generate_handler![
            commands::start,
            commands::command_state,
            commands::install_command,
            commands::templates,
            commands::pick_document,
            commands::pick_template,
            commands::pick_folder,
            commands::pick_output,
            commands::preview,
            commands::cancel,
            commands::close_document,
            commands::export_pdf,
            commands::open_file,
            commands::show_file,
            commands::template_schema,
            commands::template_fonts,
            commands::open_template,
            commands::create_template,
            commands::template_state,
            commands::change_template,
            commands::write_template_text,
            commands::add_template_file,
            commands::save_template,
            commands::close_template,
            commands::show_template,
            commands::pick_model,
            commands::sample_document,
            commands::quit,
        ])
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|app, event| {
            if let RunEvent::Exit = event {
                app.state::<Editor>().clear();
            }
        }),
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    }
}

/// The "Quit" of the menu ends the program without a word. This one closes the window,
/// which asks first when something is not saved.
#[cfg(target_os = "macos")]
fn quit_like_close(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem, MenuItemKind};
    let menu = Menu::default(app.handle())?;
    if let Some(MenuItemKind::Submenu(first)) = menu.items()?.first() {
        if let Some(quit) = first.items()?.last() {
            first.remove(quit)?;
        }
        let quit = MenuItem::with_id(app, "quit", "Quit Benzaiten", true, Some("Cmd+Q"))?;
        first.append(&quit)?;
    }
    app.set_menu(menu)?;
    app.on_menu_event(|app, event| {
        if event.id() == "quit" {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.close();
            }
        }
    });
    Ok(())
}

/// What to do with the `PATH` of the user, when the first argument asks for it.
#[cfg(windows)]
fn path_change(argument: &std::ffi::OsStr) -> Option<fn() -> anyhow::Result<()>> {
    if argument == path_variable::ADD {
        Some(path_variable::install)
    } else if argument == path_variable::REMOVE {
        Some(path_variable::uninstall)
    } else {
        None
    }
}
