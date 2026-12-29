#!/usr/bin/env bash
# Installs what the desktop application needs to build on a GitHub-hosted Linux
# runner. The same packages are in docs/installation.md.
set -euo pipefail

sudo apt-get update -q
sudo apt-get install -yq --no-install-recommends \
  libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev
