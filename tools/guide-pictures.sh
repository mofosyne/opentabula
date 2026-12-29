#!/usr/bin/env bash
# Draws the pictures of site/guide.html with the emulator: tools/guide-pictures.sh EMULATOR DIR
# (DIR is site/guide; tools/check.sh compares a fresh set with the ones kept there).
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p "$2"
"$1" render layouts/preview/guide.json -o "$2/screen.png" > /dev/null
"$1" render layouts/widgets/clock.lua --settings --menu main:0 -o "$2/menu.png" > /dev/null
