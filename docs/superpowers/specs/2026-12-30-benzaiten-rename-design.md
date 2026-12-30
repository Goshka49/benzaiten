# Rename md2pdf to Benzaiten: design

## Goal

md2pdf is a common name, already taken by other tools. The project becomes
**Benzaiten**, after the goddess of what flows: words, writing, music. Nobody but its author
uses md2pdf yet, so the change is made at once, without a transition.

Released as 0.8.0, after 0.7.0 and the template editor. Nothing else changes in this
version, so a difference in a PDF is a bug.

Not in this work: other features, a rewrite of the past. The changelog, the
releases already published and the dated designs keep the old name.

## Approaches

- **New name only** (chosen): the least code, and nothing to remove later. The author moves
  two or three files by hand, once.
- **New name, old one still understood**: a fallback for the command, the settings and the
  installers. It protects users who do not exist yet.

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
| Nix package | `md2pdf` | `benzaiten` |
| Typst helpers, `@md2pdf/math.typ`, `MD2PDF_COMPLETE` | `md2pdf` | `benzaiten` |

The new identifier makes the application forget the zoom and whether the options were
open. Nothing else is stored there.

## What the old name becomes

- `md2pdf.yaml` and the storage folder `md2pdf` are no longer read.
- There is no `md2pdf` command any more.
- The installers do not look for md2pdf: it is uninstalled by hand.

To move from md2pdf on macOS, with the new version installed:

```bash
mv ~/Library/"Application Support"/md2pdf ~/Library/"Application Support"/benzaiten
sudo rm /usr/local/bin/md2pdf
```

Do the same with `~/.config/md2pdf` if it exists. Rename each `md2pdf.yaml` to
`benzaiten.yaml`, there and next to the documents. Move the old application to the Trash,
then choose "Install the benzaiten command" in the new one.

## Logo

The logo is a drawing of the goddess, in gold, lotus red, cream and black. The icon is the
version of the author without the name, on cream, traced to SVG from its PNG of 512 px:
the SVG files that came with it lose most of the drawing. The files of the icon hold two
drawings: the whole scene from 128 px, and the portrait alone below, where the rest cannot
be read. The icon of macOS keeps its margin. The banner with the name opens the README, and
the logo is on the first screen of the application.

## Repository

1. Wait until 0.7.0 and its wiki are published, and the template editor is merged.
2. Rename the repository in its settings on GitHub, just before this work is merged.
   GitHub redirects the old address for the web, git and the API.
3. Never create another repository called `md2pdf` in this account: the redirection would
   stop.
4. Update the description, the wiki, and the address in the tools that use the repository.

## Steps

1. Names of the crates, of the command, of the settings, and of what is inside the code.
2. The application: texts in both languages, window titles, "Quit" menu, link on macOS.
3. The logo: icons of the three systems, first screen, README.
4. Installers, build scripts, workflows, Nix.
5. Documentation and changelog, with the move above in the changelog.

Each step passes the tests before the next one.

## Checks

- The PDFs of all the examples have the same pages before and after.
- The installers of each system pass their checks on GitHub, under the new name.
- A search for the old name only finds the history.
