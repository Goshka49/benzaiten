#!/usr/bin/env bash
# Checks the installers of the desktop application on this machine: they install,
# hold the licences, the program starts and gives its version, and the benzaiten command
# that comes with it makes a PDF.
#
#   scripts/smoke-test-app.sh dist/benzaiten-app-<version>-<platform>.<dmg|exe|deb|rpm> [...]
#
# Meant for the workflows in .github/workflows/: on Linux and Windows, it installs
# the application for good (on Windows, it is then uninstalled). Runs on Linux, macOS (bash 3.2) and Windows (Git Bash).
set -euo pipefail

die() {
  echo "error: $*" >&2
  exit 1
}

[ $# -gt 0 ] || die "usage: $0 <installer> [...]"
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
version=$(sed -n '/^version = "/{s/^version = "\(.*\)"$/\1/p;q;}' "$root/Cargo.toml")

check_version() {
  local found
  found=$("$1" --version | tr -d '\r')
  case " $found " in
    *" $version "*) echo "ok: $found" ;;
    *) die "version is '$found', not '$version'" ;;
  esac
}

# check_command <program>: a path, or a name to find in PATH.
check_command() {
  local folder
  check_version "$1"
  folder=$(mktemp -d)
  printf '# Title\n\nText.\n' >"$folder/a.md"
  "$1" "$folder/a.md"
  [ "$(head -c 5 "$folder/a.pdf")" = %PDF- ] || die "no PDF from $1"
  rm -r "$folder"
  echo "ok: command"
}

check_licenses() {
  local name
  for name in LICENSE LICENSE-IBM-Plex LICENSE-MiTeX LICENSE-typst-assets; do
    [ -s "$1/$name.txt" ] || die "no $name.txt in $1"
  done
  echo "ok: licences"
}

check_deb() {
  sudo apt-get install -yq "$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
  check_licenses /usr/lib/Benzaiten/licenses
  check_version /usr/bin/benzaiten-app
  [ "$(command -v benzaiten)" = /usr/bin/benzaiten ] || die "benzaiten is not in PATH"
  check_command benzaiten
}

# Not installed: this system is not one of those that use it.
check_rpm() {
  if ! command -v rpm >/dev/null; then
    echo "skipped: no rpm to read $1"
    return
  fi
  local files program
  files=$(rpm -qlp "$1")
  for program in benzaiten benzaiten-app; do
    grep -qx "/usr/bin/$program" <<<"$files" || die "no $program in $1"
  done
  echo "ok: $1"
}

check_dmg() {
  local app
  mount=$(mktemp -d)
  trap 'hdiutil detach "$mount" -force >/dev/null || true' EXIT
  hdiutil attach "$1" -nobrowse -readonly -mountpoint "$mount" >/dev/null
  app=$mount/Benzaiten.app
  codesign --verify --deep --strict "$app"
  echo "ok: signature"
  check_licenses "$app/Contents/Resources/licenses"
  check_version "$app/Contents/MacOS/benzaiten-app"
  check_command "$app/Contents/MacOS/benzaiten"
}

# The PATH of the user, as it is written: a new terminal reads it.
user_path() {
  powershell.exe -NoProfile -Command \
    "(Get-Item HKCU:\\Environment).GetValue('Path', '', 'DoNotExpandEnvironmentNames')" |
    tr -d '\r'
}

check_exe() {
  local folder before after entry
  before=$(user_path)
  # Without this, Git Bash takes /S for a path.
  MSYS_NO_PATHCONV=1 "$1" /S
  folder=$(cygpath -u "$LOCALAPPDATA")/Benzaiten
  check_licenses "$folder/licenses"
  check_version "$folder/benzaiten-app.exe"
  check_command "$folder/bin/benzaiten.exe"
  if grep -aqi 'vcruntime140' "$folder/bin/benzaiten.exe"; then
    die "the command needs the runtime of Visual C++"
  fi

  entry=$(cygpath -w "$folder/bin")
  after=$(user_path)
  case ";$after;" in
    *";$entry;"*) echo "ok: in PATH" ;;
    *) die "$entry is not in the PATH of the user: $after" ;;
  esac
  # Installed again, as an update does: nothing twice.
  MSYS_NO_PATHCONV=1 "$1" /S
  [ "$(user_path)" = "$after" ] || die "PATH changed again: $(user_path)"

  # _?= makes it wait for the end; it then leaves its own file.
  MSYS_NO_PATHCONV=1 "$folder/uninstall.exe" /S "_?=$(cygpath -w "$folder")"
  [ ! -e "$folder/bin" ] || die "the command is still there"
  # The semicolon that ends some PATH is the only thing that can go.
  after=$(user_path)
  [ "${after%;}" = "${before%;}" ] || die "PATH is '$after', not '$before'"
  echo "ok: uninstalled"
}

for installer in "$@"; do
  [ -f "$installer" ] || die "no such file: $installer"
  echo "==> $installer"
  case "$installer" in
    *.deb) check_deb "$installer" ;;
    *.rpm) check_rpm "$installer" ;;
    *.dmg) check_dmg "$installer" ;;
    *.exe) check_exe "$installer" ;;
    *) die "unknown kind of installer: $installer" ;;
  esac
done
