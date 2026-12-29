#!/usr/bin/env bash
# Every check that runs without the board: C++ and Rust host tests, the Rust
# Lua host against the C++ drawing, the emulator on every layout and scene.
# Needs a C/C++ compiler, make and stable Rust. Run from anywhere.
set -euo pipefail
cd "$(dirname "$0")/.."

echo "== C++ core tests"
make -s -C tests test

echo "== C++ drawing of the weather layout (reference)"
make -s -C tests build/render
(cd tests && build/render ../firmware/scripts/weather.lua build/weather.pbm fixtures/open-meteo.json)

echo "== Rust core"
(cd rust/core && cargo test -q && cargo clippy -q --all-targets -- -D warnings)

echo "== Rust Lua host (compared pixel for pixel with the C++ drawing)"
(cd rust/script && OT_EXPECTED_PBM="$PWD/../../tests/build/weather.pbm" cargo test -q && cargo clippy -q --all-targets -- -D warnings)

echo "== Emulator"
(cd rust/emulator && cargo build -q --release && cargo test -q && cargo clippy -q --all-targets -- -D warnings)
emu=rust/emulator/target/release/opentabula-emu
for layout in firmware/scripts/*.lua layouts/widgets/*.lua layouts/scenes/*.json layouts/preview/*.json; do
  echo "-- $layout"
  "$emu" check "$layout"
done

echo "== docs/api.md matches the Rust host"
"$emu" api | diff -u docs/api.md - || { echo "docs/api.md is out of date: run $emu api > docs/api.md"; exit 1; }

echo "== the sample feed on the website still reads"
"$emu" fetch layouts/sources/feed.lua --set url=https://mofosyne.github.io/opentabula/feeds/sample.xml \
  --http https://mofosyne.github.io/opentabula/feeds/sample.xml=site/feeds/sample.xml | grep -q '"items":\[{' \
  || { echo "site/feeds/sample.xml does not read as a feed"; exit 1; }

echo "== the starter packages on the website are fresh builds of layouts/widgets and sources"
starter="$(mktemp -d)"
python3 -I tools/starter-packages.py "$emu" "$starter"
for z in "$starter"/*.zip; do
  cmp -s "$z" "site/packages/$(basename "$z")" \
    || { rm -r "$starter"; echo "site/packages is out of date: run tools/starter-packages.py $emu site/packages"; exit 1; }
done
rm -r "$starter"
echo "== the sample package on the website is a fresh build of layouts/packages/hello"
tmp=$(mktemp -d)
"$emu" package build layouts/packages/hello -o "$tmp/hello.zip" > /dev/null
cmp -s "$tmp/hello.zip" site/packages/hello.zip \
  || { rm -r "$tmp"; echo "site/packages/hello.zip is out of date: run $emu package build layouts/packages/hello -o site/packages/hello.zip"; exit 1; }
rm -r "$tmp"

echo "== the pictures of the website's guide are fresh"
guide="$(mktemp -d)"
tools/guide-pictures.sh "$emu" "$guide"
diff -r "$guide" site/guide \
  || { rm -r "$guide"; echo "site/guide is out of date: run tools/guide-pictures.sh $emu site/guide"; exit 1; }
rm -r "$guide"

echo "== the example in docs/make-a-widget.md draws and makes a package"
example="$(mktemp -d)"
python3 -I tools/doc-example.py "$example"
"$emu" check "$example/draw.lua" && "$emu" package build "$example/package" -o "$example.zip" > /dev/null \
  || { echo "the example in docs/make-a-widget.md does not work"; exit 1; }
rm -r "$example" "$example.zip"

echo "all checks passed"
