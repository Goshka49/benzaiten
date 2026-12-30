# Rename md2pdf to Benzaiten: design

## Goal

md2pdf is a common name, already taken by other tools. The project becomes
**Benzaiten**, after the goddess of what flows: words, writing, music. The people who use
md2pdf today lose nothing: their templates, their settings and their scripts still work.

Released as 0.8.0, after 0.7.0 and the template editor. Nothing else changes in this
version, so a difference in a PDF is a bug.

Not in this work: a new icon, other features, a rewrite of the past. The changelog, the
releases already published and the dated designs keep the old name.

## Approaches

- **New name, old one still understood** (chosen): a small fallback for the command and
  for the places of the settings. Nothing is moved or written in the old places without
  a request.
- **Move the files of the user at the first start**: one place to read, but a move that
  stops halfway loses templates, and a 0.7.0 still installed no longer finds them.
- **New name only**: less code, but scripts break and each user moves files by hand.

The repository on GitHub is renamed too.

## Names

| What | Before | After |
| --- | --- | --- |
| Name shown | md2pdf | Benzaiten |
| Command | `md2pdf` | `benzaiten` |
| Crates | `md2pdf`, `md2pdf-app` | `benzaiten`, `benzaiten-app` |
| Identifier of the application | `io.github.goshka49.md2pdf` | `io.github.goshka49.benzaiten` |
| Settings file | `md2pdf.yaml` | `benzaiten.yaml` |
| Storage folder | `<base>/md2pdf` | `<base>/benzaiten` |
| Release files | `md2pdf-*`, `md2pdf-app-*` | `benzaiten-*`, `benzaiten-app-*` |
| Nix package | `md2pdf` | `benzaiten`, with `md2pdf` as an alias |
| Typst helpers, `@md2pdf/math.typ`, `MD2PDF_COMPLETE` | `md2pdf` | `benzaiten` |

The new identifier makes the application forget the zoom and whether the options were
open. Nothing else is stored there.

## Settings and templates

- Storage folders are read in this order: the new name in each base folder, then the old
  name in each base folder. On macOS that makes four. New templates go to the first one.
- A template is changed where it is: the editor saves one of the old folder in the old
  folder.
- `--new-template <name>` and the editor refuse a name that exists in any storage folder.
  Otherwise the new template would silently hide the old one.
- In a folder, `benzaiten.yaml` comes before `md2pdf.yaml`. The nearest folder still wins:
  a near `md2pdf.yaml` comes before a far `benzaiten.yaml`. Files are not merged.
- When both files are in the same folder, a note says that `md2pdf.yaml` is ignored.
- `--watch` follows both names, since either can appear.
- The rule on links and on `allow` is the same for both names.

## The old command

`md2pdf` becomes a very small program that starts the `benzaiten` next to it, with the
same arguments, input, outputs and exit code. A second copy of the engine would double the
size of the installers.

- It writes one line on the error output, only when that output is a terminal: scripts
  and logs see nothing new.
- It writes nothing for `--completions`, which shells run each time they start. The script
  it returns completes `benzaiten`.
- It is in the installers and in the Nix package, not in the archives: who takes an
  archive copies the program by hand, and the old copy still works.
- It goes away in a later version, told in the changelog beforehand.

## Installers

To the systems, Benzaiten is another application. Without the following, both would be
installed.

- **Windows**: before copying files, the installer looks for the uninstaller of md2pdf in
  `HKCU\...\Uninstall\md2pdf`, runs it silently and waits for its end. It takes the old
  folder out of the `PATH`, and does not touch `%APPDATA%\md2pdf`, where the templates are.
  A failure is written in the details and does not stop the installation.
- **Debian, Ubuntu**: the package declares `Conflicts`, `Replaces` and `Provides: md2pdf`.
- **Fedora**: the package declares `Obsoletes` and `Provides: md2pdf`.
- **macOS**: a disk image cannot remove the old application. The documentation asks to
  move it to the Trash. "Install the command" makes the link `benzaiten`, and also replaces
  the link `md2pdf` when it leads into an application, with one password for both. A
  `md2pdf` installed in another way is left alone.

## Repository

1. Wait until 0.7.0 and its wiki are published, and the template editor is merged.
2. Rename the repository in its settings on GitHub, just before this work is merged.
   GitHub redirects the old address for the web, git and the API.
3. Never create another repository called `md2pdf` in this account: the redirection would
   stop.
4. Update the description, the wiki, and the address in the tools that use the repository.

## Steps

1. Storage folders and settings files, with the fallback, under the old name of the crate.
2. Names of the crates, of the command, and of what is inside the code.
3. The old command.
4. The application: texts in both languages, window titles, "Quit" menu, link on macOS.
5. Installers, build scripts, workflows, Nix.
6. Documentation, with a page "From md2pdf to Benzaiten", and the changelog.

Each step passes the tests before the next one.

## Checks

- The PDFs of all the examples have the same pages before and after.
- Tests for each rule of "Settings and templates" and of "The old command".
- On GitHub, install 0.7.0, add a template, install the new version, then check on
  Windows and Debian: one application left, one entry in the `PATH`, the template still
  listed, both commands working. For Fedora, read what the package declares, and try the
  update in a container.
- On macOS, tests of the links in a temporary folder, then one try on a real Mac.
- A search for the old name only finds the fallback, the history and the page about the
  change.
