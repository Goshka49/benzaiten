# Installation

Benzaiten comes as two programs: a desktop application, with an installer, and the `benzaiten`
command, which comes with the application or alone in an archive. This page compares them, then covers what follows the download,
the other ways to install, and the shell completion.

- [Application or command](#application-or-command)
- [Install the download](#install-the-download)
- [The command of the application](#the-command-of-the-application)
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
| What it is | A window, with a preview of the pages | One program, `benzaiten`, for a terminal |
| Files | `benzaiten-app-*`: `.exe`, `.dmg`, `.deb`, `.rpm` | In those of the application, or alone in `benzaiten-*`: `.tar.gz`, `.zip` on Windows |
| Installation | An installer, or a copy to Applications on macOS | [With the application](#the-command-of-the-application), or none: extract the archive |
| Administrator rights | Only on Linux (`sudo`) | None, except to copy it to a system folder |
| System | Windows, macOS 11, Ubuntu 22.04, Debian 12 or a recent Fedora, or later | Windows, macOS 11 or later, any Linux, also without a screen |
| Documents | One at a time | Several at once, or [merged](merge.md) into one PDF |
| After a change of the file | The preview follows, the PDF is exported with a button | [`--watch`](watch.md) writes the PDF again |
| Scripts, CI, standard input and output | No | Yes |
| Templates | Uses, [creates and changes](app.md#create-and-change-your-templates) them, with forms and a preview | Uses and [creates](templates.md#create-your-company-template) them |
| Options | Template, contents, language, PDF standard, remote images, allowed folders | [All](../README.md#options), with `--style`, `--strict` and `--dry-run` |
| Shell completion | No | [Yes](#shell-completion) |
| [Nix](#nix) | No | Yes |
| [Checksum](#check-the-download) | In `SHA256SUMS` | In `SHA256SUMS` |

What is written in the header of a document or in `benzaiten.yaml` works in both.

- **Install the application** on your own computer. Use the window to write documents, see
  their pages, export them and change your templates, and the command that comes with it
  for many files or for scripts.
- **Take the archive** for the command alone: on a server, in CI, or on a Linux that the
  installers do not cover.

Both read the same [storage folder](settings.md#storage-folder): a template created with
the command is in the list of the application, and the `benzaiten.yaml` of this folder
counts for both.

## Install the download

- **Application**: choose the [installer](../README.md#desktop-application) of your
  computer, then follow the [steps for each system](app.md#install).
- **Command**: choose the [archive](../README.md#command) of your computer and extract it.
  Copy the program to a folder of your `PATH` to call it from anywhere.

## The command of the application

| System | Where the command is | To use it |
| --- | --- | --- |
| Windows | `%LOCALAPPDATA%\Benzaiten\bin`, which the installer adds to the `PATH` of your user | Open a new terminal |
| Debian, Ubuntu, Fedora | `/usr/bin/benzaiten` | Nothing to do |
| macOS | In the application, with a link in `/usr/local/bin` | Choose "Install the benzaiten command", once |

On macOS, the button is at the bottom of the first screen, without an open document. macOS
asks for the password of an administrator, unless you can already write in
`/usr/local/bin`. The application must be in Applications first. The button shows again if
you move the application.

The command is updated and removed with the application. On macOS, the link stays: remove
it with `sudo rm /usr/local/bin/benzaiten`.

If you installed the archive before, there are two commands, and the terminal takes the
first one of the `PATH`: `benzaiten --version` gives its version. On Windows and Linux, delete
the program that you had copied. On macOS, the button reads "Replace the installed benzaiten
command", and does it.

## If the system blocks the first run

Neither program is signed by a registered publisher, so the system may block the first
run:

| System | Application | Command |
| --- | --- | --- |
| Windows | "More info", then "Run anyway", when you run the installer | The same, when you run the program |
| macOS | "Open Anyway" in the settings ([all the steps](app.md#first-launch)) | `xattr -d com.apple.quarantine benzaiten` in the extracted folder |
| Linux | Nothing blocks it | Nothing blocks it |

If macOS blocks the [command of the application](#the-command-of-the-application), run
`xattr -d com.apple.quarantine /Applications/Benzaiten.app/Contents/MacOS/benzaiten`.

## Check the download

`SHA256SUMS`, on the [releases page](https://github.com/Goshka49/benzaiten/releases),
holds the checksums of the installers and of the archives. In the folder of your file:

```bash
sha256sum --check --ignore-missing SHA256SUMS                # Linux
shasum -a 256 --check --ignore-missing SHA256SUMS            # macOS
```

In PowerShell, `Get-FileHash <file>` prints the value to compare with the one of the list.

## Update and uninstall

Neither program updates itself.

- **Application**: install the new version over the old one. To uninstall it, use
  Settings > Apps on Windows, move Benzaiten from Applications to the Trash on macOS, or run
  `sudo apt remove benzaiten` or `sudo dnf remove benzaiten` on Linux. Its command [goes with
  it](#the-command-of-the-application).
- **Command alone**: replace the program by the one of the new archive, or delete it.

Your templates and settings are in the [storage folder](settings.md#storage-folder), which
stays.

## Nix

Nix installs the command, not the application.

On Linux and on Macs with an Apple chip, with flakes enabled:

```bash
# try it without installing
nix run github:Goshka49/benzaiten -- input.md
# install it
nix profile install github:Goshka49/benzaiten
```

In a NixOS or Home Manager flake, add the input
`benzaiten.url = "github:Goshka49/benzaiten"` and the package
`benzaiten.packages.${system}.default`. The first installation compiles the program.

## From source

### Command

With a recent stable Rust toolchain:

```bash
cargo build --release
# binary: target/release/benzaiten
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
# installers: dist/benzaiten-app-<version>-<platform>
```

## Shell completion

This is for the command only. With completion installed, Tab after `-t` lists the
built-in templates and those of your [storage folder](settings.md#storage-folder). The
list is read as you type, so a new template appears at once. With `./` or another path,
Tab completes folders. Options and files are completed too.

`benzaiten` must be in your `PATH`. The Nix package installs the bash, zsh and fish
completions by itself. Otherwise, run the lines for your shell once, then open a
new terminal:

```bash
# bash
echo 'eval "$(benzaiten --completions bash)"' >> ~/.bashrc

# zsh
echo 'eval "$(benzaiten --completions zsh)"' >> ~/.zshrc

# fish
mkdir -p ~/.config/fish/completions
echo 'benzaiten --completions fish | source' > ~/.config/fish/completions/benzaiten.fish
```

In zsh, the line must come after `compinit`. If your `~/.zshrc` does not set up
completion yet, add `autoload -Uz compinit && compinit` before it.

In PowerShell, the first line creates the profile file if it is missing:

```powershell
if (!(Test-Path $PROFILE)) { New-Item -ItemType File -Path $PROFILE -Force }
Add-Content $PROFILE 'benzaiten --completions powershell | Out-String | Invoke-Expression'
```

`benzaiten --completions elvish` prints the script for Elvish.
