# Desktop application: design

## Goal

Let someone who does not use a terminal turn a Markdown file into a PDF: open or drop a
file, choose a template, see the pages, export. Every choice is optional: a file alone
gives a good PDF. The `md2pdf` command does not change.

The second step, not part of this one, is to create and edit templates in the
application. This design leaves it a place.

Not in the first version: the template editor, a Markdown editor, several documents at
once or merged, automatic updates, signed installers.

## Approaches

- **Tauri** (chosen): the page is drawn by the web view of the system, the engine is
  called directly in Rust. Forms, colors and text fields, which the template editor
  needs, are what a web page does best. The installers stay small.
- **egui**: one binary without a web view, but text entry and forms are poorer, and the
  look is foreign to each system.
- **A local web server and the browser**: no installer, but no real file dialogs or drop
  of files with their path, which the images of a document need.

## Parts

```
md2pdf (library)            engine, without a command line when the `cli` feature is off
├── src/options.rs          Options: what a user chooses, whatever the interface
├── src/watch.rs            files that a document depends on, and their changes
├── src/template.rs         list, find and create templates
├── src/preview.rs          images of the pages (feature `preview`)
└── src/cli.rs, cli/        command line (feature `cli`, on by default)
app/ (crate md2pdf-app)
├── src/worker.rs           one thread that owns the conversion and watches the files
├── src/pages.rs            pages of the preview, as PNG images
├── src/commands.rs         commands called by the interface
└── ui/                     HTML, CSS and JavaScript, without a build step
    ├── main.js             start, and the screens
    ├── backend.js          the only file that calls Rust
    ├── i18n.js             texts, in English and French
    └── screens/convert.js  the screen of this version
```

`app/` belongs to the same workspace, so that both programs use the same version of
Typst. It is not a default member: `cargo build` and `cargo test` do not need a web view.

## Between the interface and Rust

Commands (`invoke`). A failed command rejects with a text to show.

| Command | Answer |
| --- | --- |
| `start()` | `{ version, templates, file }`; `file` is the path given at launch, or `null` |
| `templates()` | `[{ name, origin }]`, `origin` being `built-in` or `stored` |
| `pick_document()`, `pick_template()`, `pick_folder()` | path chosen in the dialog of the system, or `null` |
| `pick_output()` | path for the PDF, proposed next to the document, or `null` |
| `preview({ request })` | `id` of the conversion, which then runs in the background |
| `close_document()` | nothing: stops watching |
| `export_pdf({ path })` | nothing: the PDF of the current request is written |
| `command_state()` | on macOS, `installed`, `missing` or `other` for the link to the command; `null` elsewhere |
| `install_command({ prompt, replace })` | `true`, or `false` when the password dialog is closed |
| `open_file({ path })`, `show_file({ path })` | nothing: only for a PDF that was exported in this session |

`request`: `{ path, template, lang, toc, standards, remoteImages, allow }`. `template` is
a name, the path of a folder, or `null` for the one that the document asks for; `lang`
is a code or `null`; `toc` is `true`, `false` or `null`; `standards` and `allow` are
lists of texts.

Event `preview`, for each step of a conversion. The conversion runs again by itself when
a file of the document changes, with the same `id` and a new `version`:

```
{ id, version, state: "working" }
{ id, version, state: "ready",  pages: [{ width, height }], messages }   // sizes in points
{ id, version, state: "failed", messages }                              // the last pages stay
```

`messages`: `[{ level, text, fix }]`, `level` being `error`, `warning` or `note`. `fix`
is `null`, `{ kind: "allow", folder }` or `{ kind: "remote-images" }`: what the interface
offers to change in the request.

Event `drop`: `{ state: "over" | "leave" | "drop", paths }`.

Images of the pages: `convertFileSrc("<version>/<page>/<width in pixels>", "page")`,
pages counted from 0. The interface only asks for those that are near the screen.

## Rules

- The document has the same rights as on the command line: its folder, and the folders
  that the user allows. No network, unless the user asks for the remote images.
- The interface has no access to the disk or to the network: a strict content policy, no
  plugin permission, and only the commands above. Texts of a document are put on the page
  as texts, never as HTML.
- An export refuses to replace the document or a file that it uses.

## Place of the template editor

- **Screens.** `ui/screens/` holds one module per screen, with `mount` and `unmount`.
  `main.js` shows a navigation bar as soon as there are two.
- **Preview.** A template is a folder. The editor works on a copy, and gives its path as
  `template` in the same `preview` request, with the document of the user or an example.
  The files of the template are already watched.
- **Forms.** `settings::Kind` describes every key and what it accepts: color, length,
  font, page format, group. The forms are to be made from it, not from a second list.
- **Create.** `template::create` makes a template, empty or from a Word or LibreOffice
  document. `template::available` tells which ones belong to the user: the built-in ones
  can only be copied.
- **Left to decide then.** Writing `template.yaml` without losing the comments of the
  user, and what to do with the templates that have their own Typst code.
