#!/usr/bin/env bash
# Builds the installers of the desktop application, for the system it runs on.
#
#   scripts/build-app.sh                      this system (macOS: both processors)
#   scripts/build-app.sh <target> [...]       only these Rust targets
#
# Result: dist/benzaiten-app-<version>-<platform>.<dmg|exe|deb|rpm>. Each one also
# holds the benzaiten command, built here for the same system. Needs a Rust
# toolchain, curl, and the packages of docs/installation.md on Linux. The command
# line of Tauri is downloaded to target/release-tools, at a fixed version with a
# fixed checksum.
#
# Runs on Linux, macOS (bash 3.2) and Windows (Git Bash).
set -euo pipefail

# To update, take the files of the tag tauri-cli-v<version> from
# https://github.com/tauri-apps/tauri/releases and compute their SHA-256.
TAURI_VERSION=2.13.1

die() {
  echo "error: $*" >&2
  exit 1
}

# Not every macOS has sha256sum.
sha256_of() {
  if command -v sha256sum >/dev/null; then
    sha256sum <"$1" | cut -d ' ' -f 1
  else
    shasum -a 256 <"$1" | cut -d ' ' -f 1
  fi
}

# The programs of Windows do not read the paths of Git Bash.
native_path() {
  if command -v cygpath >/dev/null; then cygpath -m "$1"; else echo "$1"; fi
}

platform_of() {
  case "$1" in
    x86_64-unknown-linux-gnu) echo linux-x86_64 ;;
    aarch64-unknown-linux-gnu) echo linux-arm64 ;;
    x86_64-apple-darwin) echo macos-x86_64 ;;
    aarch64-apple-darwin) echo macos-arm64 ;;
    x86_64-pc-windows-msvc) echo windows-x86_64 ;;
  esac
}

case "${1:-}" in
  -h | --help)
    sed -n '2,/^set /{/^#/s/^# \{0,1\}//p;}' "$0"
    exit
    ;;
esac

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)
    known=(x86_64-unknown-linux-gnu)
    tauri_file=cargo-tauri-x86_64-unknown-linux-gnu.tgz
    tauri_sha256=a7ce5f42f83c7c6d943b64497969a36d496ca7a10f5be1c4e231e4c29684a245
    ;;
  Linux-aarch64)
    known=(aarch64-unknown-linux-gnu)
    tauri_file=cargo-tauri-aarch64-unknown-linux-gnu.tgz
    tauri_sha256=2b90893a29fee1ea98a45220aac18fea5cd3ad3e01250269292942cf86a4e115
    ;;
  Darwin-arm64)
    known=(aarch64-apple-darwin x86_64-apple-darwin)
    tauri_file=cargo-tauri-aarch64-apple-darwin.zip
    tauri_sha256=226c0e0983c7f94df459997f673a8a118c63771b0175f6acf5a21b9307f2f468
    ;;
  Darwin-x86_64)
    known=(x86_64-apple-darwin aarch64-apple-darwin)
    tauri_file=cargo-tauri-x86_64-apple-darwin.zip
    tauri_sha256=e6e9fbb485e76150007e0977da7739195d1ff001b1eb9d0c59449871db4f9bc7
    ;;
  MINGW*-x86_64 | MSYS*-x86_64)
    known=(x86_64-pc-windows-msvc)
    tauri_file=cargo-tauri-x86_64-pc-windows-msvc.zip
    tauri_sha256=b4ecddd30c3150e0c9ca829a2b65d8c56e03adfb94bb9bb2437cafb2c0b32f3c
    ;;
  *) die "no installer is made for this system ($(uname -s) $(uname -m))" ;;
esac

# Each folder of bundles has one file, whose extension is kept.
case "$(uname -s)" in
  Linux) bundles=(deb rpm) ;;
  Darwin) bundles=(dmg) ;;
  *) bundles=(nsis) ;;
esac

targets=("$@")
[ $# -gt 0 ] || targets=("${known[@]}")
for target in "${targets[@]}"; do
  case " ${known[*]} " in
    *" $target "*) ;;
    *) die "unknown target '$target' (on this system: ${known[*]})" ;;
  esac
done
for tool in cargo curl; do
  command -v "$tool" >/dev/null || die "'$tool' is not installed"
done

cd "$(dirname "${BASH_SOURCE[0]}")/.."
root=$PWD
version=$(sed -n '/^version = "/{s/^version = "\(.*\)"$/\1/p;q;}' Cargo.toml)
[ -n "$version" ] || die "no version in Cargo.toml"
target_dir=${CARGO_TARGET_DIR:-$root/target}
tools=$target_dir/release-tools
tauri_dir=$tools/tauri-cli-$TAURI_VERSION

if [ ! -e "$tauri_dir/.complete" ]; then
  echo "==> Downloading $tauri_file"
  rm -rf "$tauri_dir"
  mkdir -p "$tauri_dir"
  curl -fsSL --retry 3 -o "$tauri_dir/$tauri_file" \
    "https://github.com/tauri-apps/tauri/releases/download/tauri-cli-v$TAURI_VERSION/$tauri_file"
  [ "$(sha256_of "$tauri_dir/$tauri_file")" = "$tauri_sha256" ] ||
    die "wrong checksum for $tauri_file"
  case "$(uname -s)" in
    Linux) tar -xzf "$tauri_dir/$tauri_file" -C "$tauri_dir" ;;
    Darwin) unzip -q "$tauri_dir/$tauri_file" -d "$tauri_dir" ;;
    # Git Bash may have no unzip, but the tar of Windows reads zip.
    *)
      "$(cygpath -u "$SYSTEMROOT")/System32/tar.exe" \
        -xf "$(cygpath -w "$tauri_dir/$tauri_file")" -C "$(cygpath -w "$tauri_dir")"
      ;;
  esac
  rm "$tauri_dir/$tauri_file"
  touch "$tauri_dir/.complete"
fi

if command -v rustup >/dev/null; then
  rustup target add "${targets[@]}"
fi
cargo fetch --locked

# The program embeds the fonts of typst-assets: their licences go with it. The
# file is only in the cargo registry, so tauri.conf.json cannot name it.
assets_version=$(sed -n '/^name = "typst-assets"$/{n;s/^version = "\(.*\)"$/\1/p;q;}' Cargo.lock)
cargo_home=${CARGO_HOME:-$HOME/.cargo}
if command -v cygpath >/dev/null; then cargo_home=$(cygpath -u "$cargo_home"); fi
assets_notice=$(find "$cargo_home/registry/src" -mindepth 3 -maxdepth 3 \
  -path "*/typst-assets-$assets_version/NOTICE" | head -n 1)
[ -n "$assets_notice" ] || die "NOTICE of typst-assets $assets_version not found"
cp "$assets_notice" "$tools/LICENSE-typst-assets.txt"

# The same for the command as for the application (minimumSystemVersion).
export MACOSX_DEPLOYMENT_TARGET=11.0

# build_command <target>: builds the benzaiten command, and writes the settings that
# add it to the installers.
#
# On Linux and macOS, it goes next to the program: /usr/bin, and Contents/MacOS
# where it is signed. On Windows, it has a folder of its own, which is the one added
# to PATH: the uninstaller must not be a command of the terminal.
build_command() {
  local target=$1 place
  local release_dir=$target_dir/$target/release
  case "$target" in
    *windows*)
      # The runtime of Visual C++ is not on every Windows.
      CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static" \
        cargo build --release --locked --target "$target" --bin benzaiten
      cp "$release_dir/benzaiten.exe" "$tools/benzaiten.exe"
      place=",
      \"$(native_path "$tools/benzaiten.exe")\": \"bin/benzaiten.exe\"
    }"
      ;;
    *)
      cargo build --release --locked --target "$target" --bin benzaiten
      # Tauri looks for the name of the target, and removes it.
      cp "$release_dir/benzaiten" "$tools/benzaiten-$target"
      place="
    },
    \"externalBin\": [\"$tools/benzaiten\"]"
      ;;
  esac
  cat >"$tools/tauri.release.json" <<EOF
{
  "bundle": {
    "resources": {
      "$(native_path "$tools/LICENSE-typst-assets.txt")": "licenses/LICENSE-typst-assets.txt"$place
  }
}
EOF
}

mkdir -p dist
for target in "${targets[@]}"; do
  name=benzaiten-app-$version-$(platform_of "$target")
  bundle_dir=$target_dir/$target/release/bundle
  echo "==> Building $name"
  # An installer of an earlier version would be taken for the new one.
  rm -rf "$bundle_dir"
  build_command "$target"
  (cd app && "$tauri_dir/cargo-tauri" build --target "$target" \
    --bundles "$(IFS=, && echo "${bundles[*]}")" \
    --config "$(native_path "$tools/tauri.release.json")" -- --locked)

  for bundle in "${bundles[@]}"; do
    extension=$bundle
    [ "$bundle" != nsis ] || extension=exe
    files=("$bundle_dir/$bundle"/*."$extension")
    [ ${#files[@]} -eq 1 ] && [ -f "${files[0]}" ] ||
      die "expected one .$extension file in $bundle_dir/$bundle"
    cp "${files[0]}" "dist/$name.$extension"
  done
done

echo "==> Done"
ls -lh dist/benzaiten-app-*
