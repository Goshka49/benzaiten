# Installation

md2pdf comes as two programs: a desktop application, with an installer, and the `md2pdf`
command, in an archive. This page compares them, then covers what follows the download,
the other ways to install, and the shell completion.

- [Application or command](#application-or-command)
- [Install the download](#install-the-download)
- [If the system blocks the first run](#if-the-system-blocks-the-first-run)
- [Check the download](#check-the-download)
- [Update and uninstall](#update-and-uninstall)
- [Nix](#nix)
- [From source](#from-source)
- [Shell completion](#shell-completion)

## Application or command

Both have the same engine: with the same document and the same settings, they give the
same PDF.

| | Desktop application | Command |
| --- | --- | --- |
| What it is | A window, with a preview of the pages | One program, `md2pdf`, for a terminal |
| Files | `md2pdf-app-*`: `.exe`, `.dmg`, `.deb`, `.rpm` | `md2pdf-*`: `.tar.gz`, `.zip` on Windows |
| Installation | An installer, or a copy to Applications on macOS | None: extract the archive |
| Administrator rights | Only on Linux (`sudo`) | None, except to copy it to a system folder |
| System | Windows, macOS 11, Ubuntu 22.04, Debian 12 or a recent Fedora, or later | Windows, macOS, any Linux, also without a screen |
| Documents | One at a time | Several at once, or [merged](merge.md) into one PDF |
| After a change of the file | The preview follows, the PDF is exported with a button | [`--watch`](watch.md) writes the PDF again |
| Scripts, CI, standard input and output | No | Yes |
| Templates | Uses them | Uses and [creates](templates.md#create-your-company-template) them, also from Word or LibreOffice |
| Options | Template, contents, language, PDF standard, remote images, allowed folders | [All](../README.md#options), with `--style`, `--strict` and `--dry-run` |
| Shell completion | No | [Yes](#shell-completion) |
| [Nix](#nix) | No | Yes |
| [Checksum](#check-the-download) | In `SHA256SUMS` | In `SHA256SUMS` |

What is written in the header of a document or in `md2pdf.yaml` works in both.

- **Take the application** to write documents, see their pages and export them, without a
  terminal.
- **Take the command** to convert many files, to automate, to work on a server, or to
  create templates.
- **Take both** to create the templates of a team with the command and use them in the
  window. The installers do not include the command, and neither program needs the other.

Both read the same [storage folder](settings.md#storage-folder): a template created with
the command is in the list of the application, and the `md2pdf.yaml` of this folder
counts for both.

## Install the download

- **Application**: choose the [installer](../README.md#desktop-application) of your
  computer, then follow the [steps for each system](app.md#install).
- **Command**: choose the [archive](../README.md#command) of your computer and extract it.
  Copy the program to a folder of your `PATH` to call it from anywhere.

## If the system blocks the first run

Neither program is signed by a registered publisher, so the system may block the first
run:

| System | Application | Command |
| --- | --- | --- |
| Windows | "More info", then "Run anyway", when you run the installer | The same, when you run the program |
| macOS | "Open Anyway" in the settings ([all the steps](app.md#first-launch)) | `xattr -d com.apple.quarantine md2pdf` in the extracted folder |
| Linux | Nothing blocks it | Nothing blocks it |

## Check the download

`SHA256SUMS`, on the [releases page](https://github.com/Goshka49/md2pdf/releases),
holds the checksums of the installers and of the archives. In the folder of your file:

```bash
sha256sum --check --ignore-missing SHA256SUMS                # Linux
shasum -a 256 --check --ignore-missing SHA256SUMS            # macOS
```

In PowerShell, `Get-FileHash <file>` prints the value to compare with the one of the list.

## Update and uninstall

Neither program updates itself.

- **Application**: install the new version over the old one. To uninstall it, use
  Settings > Apps on Windows, move md2pdf from Applications to the Trash on macOS, or run
  `sudo apt remove md2pdf` or `sudo dnf remove md2pdf` on Linux.
- **Command**: replace the program by the one of the new archive, or delete it.

Your templates and settings are in the [storage folder](settings.md#storage-folder), which
stays.

## Nix

Nix installs the command, not the application.

On Linux and on Macs with an Apple chip, with flakes enabled:

```bash
# try it without installing
nix run github:Goshka49/md2pdf -- input.md
# install it
nix profile install github:Goshka49/md2pdf
```

In a NixOS or Home Manager flake, add the input
`md2pdf.url = "github:Goshka49/md2pdf"` and the package
`md2pdf.packages.${system}.default`. The first installation compiles the program.

## From source

### Command

With a recent stable Rust toolchain:

```bash
cargo build --release
# binary: target/release/md2pdf
```

### Desktop application

Windows needs the C++ build tools of Visual Studio, and macOS the command line tools of
Xcode (`xcode-select --install`). On Linux, install the development files of the web view
first:

```bash
# Debian, Ubuntu
sudo apt install build-essential curl libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev
# Fedora
sudo dnf install gcc curl webkit2gtk4.1-devel gtk3-devel librsvg2-devel
```

Then, on each system (in Git Bash on Windows):

```bash
scripts/build-app.sh
# installers: dist/md2pdf-app-<version>-<platform>
```

## Shell completion

This is for the command only. With completion installed, Tab after `-t` lists the
built-in templates and those of your [storage folder](settings.md#storage-folder). The
list is read as you type, so a new template appears at once. With `./` or another path,
Tab completes folders. Options and files are completed too.

`md2pdf` must be in your `PATH`. The Nix package installs the bash, zsh and fish
completions by itself. Otherwise, run the lines for your shell once, then open a
new terminal:

```bash
# bash
echo 'eval "$(md2pdf --completions bash)"' >> ~/.bashrc

# zsh
echo 'eval "$(md2pdf --completions zsh)"' >> ~/.zshrc

# fish
mkdir -p ~/.config/fish/completions
echo 'md2pdf --completions fish | source' > ~/.config/fish/completions/md2pdf.fish
```

In zsh, the line must come after `compinit`. If your `~/.zshrc` does not set up
completion yet, add `autoload -Uz compinit && compinit` before it.

In PowerShell, the first line creates the profile file if it is missing:

```powershell
if (!(Test-Path $PROFILE)) { New-Item -ItemType File -Path $PROFILE -Force }
Add-Content $PROFILE 'md2pdf --completions powershell | Out-String | Invoke-Expression'
```

`md2pdf --completions elvish` prints the script for Elvish.
