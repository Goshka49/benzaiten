#!/usr/bin/env bash
# Checks the installers of the desktop application on this machine: they install,
# hold the licences, and the program starts and gives its version.
#
#   scripts/smoke-test-app.sh dist/md2pdf-app-<version>-<platform>.<dmg|exe|deb|rpm> [...]
#
# Meant for the workflows in .github/workflows/: on Linux and Windows, it installs
# the application for good. Runs on Linux, macOS (bash 3.2) and Windows (Git Bash).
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

check_licenses() {
  local name
  for name in LICENSE LICENSE-IBM-Plex LICENSE-MiTeX LICENSE-typst-assets; do
    [ -s "$1/$name.txt" ] || die "no $name.txt in $1"
  done
  echo "ok: licences"
}

check_deb() {
  sudo apt-get install -yq "$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
  check_licenses /usr/lib/md2pdf/licenses
  check_version /usr/bin/md2pdf-app
}

# Not installed: this system is not one of those that use it.
check_rpm() {
  if ! command -v rpm >/dev/null; then
    echo "skipped: no rpm to read $1"
    return
  fi
  local files
  files=$(rpm -qlp "$1")
  case "$files" in
    */usr/bin/md2pdf-app*) echo "ok: $1" ;;
    *) die "no program in $1" ;;
  esac
}

check_dmg() {
  local app
  mount=$(mktemp -d)
  trap 'hdiutil detach "$mount" -force >/dev/null || true' EXIT
  hdiutil attach "$1" -nobrowse -readonly -mountpoint "$mount" >/dev/null
  app=$mount/md2pdf.app
  codesign --verify --deep --strict "$app"
  echo "ok: signature"
  check_licenses "$app/Contents/Resources/licenses"
  check_version "$app/Contents/MacOS/md2pdf-app"
}

check_exe() {
  local folder
  # Without this, Git Bash takes /S for a path.
  MSYS_NO_PATHCONV=1 "$1" /S
  folder=$(cygpath -u "$LOCALAPPDATA")/md2pdf
  check_licenses "$folder/licenses"
  check_version "$folder/md2pdf-app.exe"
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
