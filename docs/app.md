# Desktop application

The application converts a Markdown file to PDF in a window, without a terminal. It
uses the same engine and the same templates as the `md2pdf` command, and gives the
same PDF. The texts of the window are in English or in French, like your system.

- [Install](#install)
- [First launch](#first-launch)
- [Open a document](#open-a-document)
- [Choose a template](#choose-a-template)
- [Options](#options)
- [Preview](#preview)
- [Messages](#messages)
- [Export](#export)
- [Limits](#limits)

## Install

Download the installer for your computer from the
[releases page](https://github.com/Goshka49/md2pdf/releases):

| Computer | Installer |
| --- | --- |
| Windows | `md2pdf-app-<version>-windows-x86_64.exe` |
| Mac with an Apple chip (M1 and later) | `md2pdf-app-<version>-macos-arm64.dmg` |
| Mac with an Intel chip | `md2pdf-app-<version>-macos-x86_64.dmg` |
| Debian, Ubuntu | `md2pdf-app-<version>-linux-x86_64.deb` |
| Fedora | `md2pdf-app-<version>-linux-x86_64.rpm` |
| The same on ARM | `md2pdf-app-<version>-linux-arm64.deb` or `.rpm` |

- **Windows**: run the installer. It installs for you only and does not need
  administrator rights. If Microsoft WebView2 is missing, which is rare, the installer
  downloads it.
- **macOS** (11 or later): open the `.dmg` file and drag md2pdf to Applications.
- **Linux**: Ubuntu 22.04 or Debian 12, or later, or a recent Fedora. In the folder of
  the download:

  ```bash
  sudo apt install ./md2pdf-app-<version>-linux-x86_64.deb    # Debian, Ubuntu
  sudo dnf install ./md2pdf-app-<version>-linux-x86_64.rpm    # Fedora
  ```

The application does not install the `md2pdf` command, and does not need it. Both can
be on the same computer.

## First launch

The application is not signed by a registered publisher, so Windows and macOS ask you to
confirm once. Only do it for a file that comes from the releases page. You can
[check the download](installation.md#check-the-download) first.

**Windows**: when "Windows protected your PC" appears, choose "More info", then "Run
anyway".

**macOS**:

1. Open md2pdf. macOS says that it cannot check it: close the message.
2. Open System Settings > Privacy & Security, and scroll down to the message about
   md2pdf.
3. Choose "Open Anyway", then confirm.

The next launches do not ask again. Apple describes these steps in [Open a Mac app from an
unknown developer](https://support.apple.com/en-euro/102445).

## Open a document

Choose "Open a Markdown file", or drop the file on the window. The pages appear at once:
nothing else is required.

The document is only read, never changed. Edit it in the editor of your choice: the
preview follows each time you save.

## Choose a template

"Chosen by the document" uses the template that the document or its
[`md2pdf.yaml`](settings.md#shared-settings-md2pdfyaml) names, or else the standard one.
You can choose another one for this conversion:

- a built-in template;
- one of your templates, from the [storage folder](settings.md#storage-folder);
- the folder of a template, with "Other folder…".

## Options

"More options" holds a few settings. Without a change, those of the document apply.

| Option | See |
| --- | --- |
| Table of contents | [Settings](settings.md) |
| Language | [Settings](settings.md) |
| PDF standard | [PDF standards](pdf-standards.md) |
| Download the images of the web | [Remote images](remote-images.md) |
| Other allowed folders | [Files that a document can read](settings.md#files-that-a-document-can-read) |

A document has the same rights as with the command: it reads its own folder and the ones
that you allow, and does not use the network unless you ask for its remote images.

## Preview

The preview shows the pages of the PDF. It is made again when the document, an image, the
settings or the template change. If the new version has an error, the last good pages
stay, marked "Not up to date".

A long conversion has a "Cancel" button. The document stays open: choose "Convert again",
or change an option, to start it again. You can also open another document at any time,
without waiting. A document that needs too much memory stops its conversion, not the
application.

## Messages

Errors and warnings are listed under the pages, with the line of the Markdown when it is
known. They are in English. Some come with a button that solves the problem, for example
"Allow this folder" when an image is outside the folder of the document.

## Export

"Export PDF" asks where to save the file, next to the document by default. You can then
open the PDF or show it in its folder. The application refuses to replace the document
or a file that it uses.

## Limits

- One document at a time. To convert several files, or to [merge](merge.md) them, use the
  command.
- Templates are chosen here, but created with the command for now: see
  [Templates](templates.md).
- No automatic update: install the new version over the old one.
