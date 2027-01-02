# Contributing

- [Propose a change](#propose-a-change)
- [Report a security problem](#report-a-security-problem)
- [Development](#development)
- [Code map](#code-map)
- [Publish a release](#publish-a-release)

## Propose a change

For a bug or an idea, open an [issue](https://github.com/Goshka49/benzaiten/issues).
For a bug, give the version (`benzaiten --version`), the system, the message and the
smallest Markdown file that shows the problem, without private content.

To change the code or the documentation, open a pull request to `main`:

1. For a large change, describe it in an issue first.
2. Add a test that fails without the change, when the behavior changes.
3. Run the [checks](#development).
4. Update the documentation: the [README](README.md) or the guides in `docs/`.

## Report a security problem

Do not open a public issue. Use the private form of GitHub: on the
[Security page](https://github.com/Goshka49/benzaiten/security) of the repository,
choose "Report a vulnerability". Only the maintainers see the report.

A document that reads a file outside the [allowed
folders](docs/settings.md#files-that-a-document-can-read), that runs Typst code
from its text, or that uses the network without `--remote-images`, is a security problem.

## Development

```bash
cargo test
cargo fmt
cargo clippy --all-targets -- -D warnings
```

End-to-end tests build real PDFs and check their pages and texts.

The desktop application is in the same workspace, but these commands leave it out: it
needs the [packages of its system](docs/installation.md#desktop-application). It has its
own:

```bash
cargo run -p benzaiten-app
cargo test -p benzaiten-app
cargo test --lib --features preview preview    # images of the pages
cargo fmt -p benzaiten-app
cargo clippy -p benzaiten-app --all-targets -- -D warnings
cargo check --lib --no-default-features    # the library, without the command line
```

The interface (`app/ui/`) has no build step: run the application again to see a change.

`nix develop` opens a shell with the Rust tools. Every push runs these checks
on Linux; pull requests to `main` and `main` itself also run the tests on Windows
and macOS (`.github/workflows/ci.yml`). The application has its own job there.
`.github/workflows/audit.yml` looks for
known vulnerabilities and unexpected licenses in the dependencies (`deny.toml`).

## Code map

The engine is a library. The command line and the desktop application both use it.

- `src/lib.rs`: the library.
- `src/options.rs`: what a user chooses, whatever the interface.
- `src/cli.rs`, `src/cli/`: command line, `--watch` and patterns such as `*.md`, behind
  the feature `cli`, which is on by default.
- `src/preview.rs`: images of the pages, behind the feature `preview`.
- `src/watch.rs`: files that a document depends on, and their changes.
- `src/document.rs`: settings, template and Markdown in one Typst source.
- `src/settings.rs`: checks of the settings, and their list for the forms of an interface.
- `src/choices.rs`: predefined choices of a template.
- `src/access.rs`: files that a document can read. `src/fix.rs`: option that would accept a
  refused file or image, for the messages.
- `src/disk.rs`: paths of the files of the disk, as Typst sees them.
- `src/meta.rs`: YAML metadata.
- `src/storage.rs`: storage folder of each OS.
- `src/template.rs`: template lookup and reading. `src/template/draft.rs`: working copy of
  a template that an interface changes.
- `src/yaml_edit.rs`: change of one setting in a YAML text, with its comments kept.
- `src/completion.rs`: shell completion.
- `src/pages.rs`: cover, last page, header and footer.
- `src/office/`: templates created from Word and LibreOffice documents. `docx.rs` and
  `odt.rs` read a `model.rs`, with common code in `read.rs`; `numbering.rs` and
  `lists.rs` read the lists; `metafile/` converts EMF and WMF images; `chart/` draws the
  charts; `docx/diagram.rs` reads SmartArt and `docx/vml.rs` old drawings; `theme.rs`,
  `preset.rs` and `formula.rs` read colors, shapes and formulas; `write.rs` writes the
  template.
- `src/directives.rs`: layout markers.
- `src/layout.rs`: block measurement in the real layout.
- `src/convert/`: Markdown to Typst markup (`mod.rs`), with its images, tables, code,
  anchors, formulas, diagrams, citations and merged chapters.
- `src/math.rs`, `src/math/latex.rs`: LaTeX to Typst formulas, with the commands of
  `templates/math/`.
- `src/math/macros.rs`: commands that formulas define.
- `src/mermaid.rs`: diagrams.
- `src/refs.rs`: references and lists of figures.
- `src/bibliography.rs`, `src/bibliography/bibtex.rs`: files of sources, read and
  cleaned before Typst.
- `src/lists.rs`: `lists` setting, turned into Typst rules.
- `src/standards.rs`: PDF/A and PDF/UA, and messages of the PDF export.
- `src/pdf_image.rs`: PDF images drawn again as SVG, for the PDF standards; `size.rs`
  checks their size first.
- `src/check.rs`, `src/check/`: limits of the SVG and PDF images, before they are read.
- `src/attachments.rs`: files attached to the PDF.
- `src/remote.rs`: download of remote images.
- `src/output.rs`: replacement of the PDF in one step.
- `src/html.rs`: HTML and Markdown in one stream of events.
- `src/escape.rs`: Typst escaping.
- `src/compile.rs`: Typst world (files, fonts) and PDF output.
- `src/source.rs`: Typst source kept from one compilation to the next, so that Typst
  reuses its layout.
- `assets/style.typ`: default style, identical to `examples/style.typ`.
- `templates/`: built-in templates. `report` uses the IBM Plex Sans font (OFL
  license, see `templates/report/fonts/LICENSE.txt`).

Desktop application, with [Tauri](https://tauri.app) (crate `benzaiten-app`):

- `app/src/worker.rs`: starts the engine in a process of its own, gives it the orders and
  stops it.
- `app/src/engine.rs`: this process, which converts and watches the files.
- `app/src/protocol.rs`: messages between the two, and to the interface.
- `app/src/editor.rs`: the template that is being changed. `app/samples/` holds the example
  documents of its preview.
- `app/src/pages.rs`: pages of the preview, as images.
- `app/src/commands.rs`: commands that the interface can call.
- `app/src/command_link.rs`: link to the `benzaiten` command, that a button makes on macOS.
- `app/src/path_variable.rs`, `app/windows/hooks.nsh`: folder of the command in the `PATH`,
  for the installer of Windows.
- `app/ui/`: interface, in HTML, CSS and JavaScript. `backend.js` is the only file that
  calls Rust, `i18n.js` holds the texts, `screens/` has one module per screen, `preview.js`
  the preview that they share, and `editor/` the forms of the templates.
- `app/tauri.conf.json`, `app/capabilities/`: window, content policy, installers, and
  what the interface is allowed to do.
- `app/icons/`: icons, all made from `icon.svg` and `icon-small.svg`, which has fewer
  details for the small sizes. After a change, run `scripts/make-icons.py`, which needs
  `rsvg-convert`. It also makes `app/ui/logo.png`.

The [design of the application](docs/superpowers/specs/2026-12-28-desktop-app-design.md)
and the one of the
[template editor](docs/superpowers/specs/2026-12-30-template-editor-design.md) explain the
choices.

## Publish a release

Set `version` in `Cargo.toml`, run `cargo build` to update `Cargo.lock`, commit,
then push the matching tag:

```bash
git tag v0.1.0
git push origin v0.1.0
```

`.github/workflows/release.yml` then builds the archives of the command and the
installers of the application, runs each one on its own system, and runs the tests on
Linux, Windows and macOS. Once everything has succeeded, it publishes the files with the
notes of that version in `CHANGELOG.md`. Started by hand, it does the same
without publishing.

To build them yourself: `scripts/build-release.sh` makes all the archives, on Linux
x86_64. `scripts/build-app.sh` makes the installers of the system it runs on.
