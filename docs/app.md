# Desktop application

The application converts a Markdown file to PDF in a window, without a terminal. It
uses the same engine and the same templates as the `benzaiten` command, and gives the
same PDF. To choose between the two, see [Application or
command](installation.md#application-or-command). The texts of the window are in English
or in French, like your system.

- [Install](#install)
- [First launch](#first-launch)
- [Open a document](#open-a-document)
- [Choose a template](#choose-a-template)
- [Options](#options)
- [Preview](#preview)
- [Messages](#messages)
- [Export](#export)
- [Create and change your templates](#create-and-change-your-templates)
- [Limits](#limits)

## Install

Download the installer for your computer from the
[releases page](https://github.com/Goshka49/benzaiten/releases):

| Computer | Installer |
| --- | --- |
| Windows | `benzaiten-app-<version>-windows-x86_64.exe` |
| Mac with an Apple chip (M1 and later) | `benzaiten-app-<version>-macos-arm64.dmg` |
| Mac with an Intel chip | `benzaiten-app-<version>-macos-x86_64.dmg` |
| Debian, Ubuntu | `benzaiten-app-<version>-linux-x86_64.deb` |
| Fedora | `benzaiten-app-<version>-linux-x86_64.rpm` |
| The same on ARM | `benzaiten-app-<version>-linux-arm64.deb` or `.rpm` |

- **Windows**: run the installer. It installs for you only and does not need
  administrator rights. If Microsoft WebView2 is missing, which is rare, the installer
  downloads it.
- **macOS** (11 or later): open the `.dmg` file and drag Benzaiten to Applications.
- **Linux**: Ubuntu 22.04 or Debian 12, or later, or a recent Fedora. In the folder of
  the download:

  ```bash
  sudo apt install ./benzaiten-app-<version>-linux-x86_64.deb    # Debian, Ubuntu
  sudo dnf install ./benzaiten-app-<version>-linux-x86_64.rpm    # Fedora
  ```

The `benzaiten` command comes with the application, for [what it does
better](installation.md#application-or-command). It is ready in a new terminal on Windows
and Linux. On macOS, choose "Install the benzaiten command" at the bottom of the first
screen: see [all the details](installation.md#the-command-of-the-application).

## First launch

The application is not signed by a registered publisher, so Windows and macOS ask you to
confirm once. Only do it for a file that comes from the releases page. You can
[check the download](installation.md#check-the-download) first.

**Windows**: when "Windows protected your PC" appears, choose "More info", then "Run
anyway".

**macOS**:

1. Open Benzaiten. macOS says that it cannot check it: close the message.
2. Open System Settings > Privacy & Security, and scroll down to the message about
   Benzaiten.
3. Choose "Open Anyway", then confirm.

The next launches do not ask again. Apple describes these steps in [Open a Mac app from an
unknown developer](https://support.apple.com/en-euro/102445).

## Open a document

Choose "Open a Markdown file" (Ctrl+O, or ⌘O on macOS), or drop the file on the window:
`.md`, `.markdown` or `.txt`. The pages appear at once: nothing else is required.

The document is only read, never changed. Edit it in the editor of your choice: the
preview follows each time you save.

## Choose a template

"Chosen by the document" uses the template that the document or its
[`benzaiten.yaml`](settings.md#shared-settings-benzaitenyaml) names, or else the standard one.
You can choose another one for this conversion:

- a built-in template;
- one of your templates, from the [storage folder](settings.md#storage-folder);
- the folder of a template, with "Other folder…".

A template added to the storage folder appears in the list when you come back to the
window. The "Templates" screen [creates and changes](#create-and-change-your-templates)
them.

## Options

"More options" holds a few settings. Without a change, those of the document apply.

| Option | Choices | See |
| --- | --- | --- |
| Table of contents | As in the document, yes, no | [Settings](settings.md#title-and-metadata) |
| Language | Detected, or one of the list | [Language](settings.md#language) |
| PDF standard | As in the document, PDF/A-2b, PDF/UA-1, or PDF/A-2a with PDF/UA-1 | [PDF standards](pdf-standards.md) |
| Download web images | Off, on | [Remote images](remote-images.md) |
| Other allowed folders | "Add a folder…" | [Files that a document can read](settings.md#files-that-a-document-can-read) |

These options go back to their first values when you open another document. The template
stays. For another language or standard, use the `lang` and `pdf-standard`
[settings](settings.md) in the document.

A document has the same rights as with the command: it reads its own folder and the ones
that you allow, and does not use the network unless you ask for its remote images.

## Preview

The preview shows the pages of the PDF. It is made again when the document, an image, the
settings or the template change. If the new version has an error, the last good pages
stay, marked "Not up to date".

After a second, a conversion shows a "Cancel" button. The document stays open, without its
pages, and the preview no longer follows the file: choose "Convert again", or change an
option, to start again. You can also close the document or open another one at any time,
which stops the conversion too.

The conversion runs in a process of its own. If a document needs too much memory or is too
complex, only this process stops: the window stays open, tells it, and offers "Convert
again".

## Messages

Errors, warnings and notes are listed under the pages, with the line of the Markdown when
it is known. They are in English. Two have a button that solves the problem: "Allow this
folder" when a file is outside the folder of the document, and "Download the images" for
those of the web. There is no such button for a whole disk or your personal folder: add
the folder in the options if you want it.

## Export

"Export PDF" (Ctrl+S, or ⌘S on macOS) asks where to save the file, next to the document by
default. You can then open the PDF or show it in its folder. The application refuses to
replace the document or a file that it uses. If the PDF cannot be written, for example on
a full disk, the one that was there is kept.

## Create and change your templates

The "Templates" screen, at the top of the window, needs neither code nor YAML. What it
writes is an ordinary [template](templates.md): the command uses it too.

**Create.** Give a name, and choose what to start from: a blank template with a cover, a
header, a footer and a last page, a copy of one of yours, or [a Word or LibreOffice
document](templates.md#start-from-a-word-or-libreoffice-document), whose look is taken
over. The built-in templates cannot be changed.

**Change.** Open a template of the list, or the folder of another one. The settings are
in sections:

| Section | Holds |
| --- | --- |
| Identity | Company, contact, legal notice, logo, main color, band on the left, watermark |
| Text | Font, size, color, spacing |
| Headings | Numbering, and the look of each level |
| Page | Format, margins, letterhead |
| Header and footer | Three areas each, with buttons to insert the title, the page number, the logo... |
| Cover and last page | None, a standard one, an image or a PDF, or your own text |
| Table of contents, Tables, Alerts | Their look |
| Files as text | `template.yaml` and the other texts, for what has no form: [choices](templates.md#offer-predefined-choices), [lists](lists.md), Typst code |

"Default" means that the template says nothing: "Reset" goes back to it. "Add a file…"
and "Add a font file…" copy an image, a PDF or a font in the template, so that its folder can
be given to someone else.

**See.** The pages follow each change. They show an example, or your own document if you
choose it in "Preview with". The settings of a document come before those of the template:
a color set in the document does not change here.

**Save.** Nothing changes in your template before "Save" (Ctrl+S, or ⌘S on macOS). The
comments that you wrote in `template.yaml` stay. If something is not saved, the
application asks before it closes. It also asks when a value was not accepted (in red), as
"Save" cannot keep it, and before it replaces a file that another program has changed in the
meantime.

## Limits

- One document at a time. To convert several files, or to [merge](merge.md) them, use the
  command.
- Templates cannot be renamed or deleted here: "Show in folder" gives their place.
- The options `--style`, `--strict` and `--dry-run` are only in the command.
- No automatic update: install the new version over the old one.
