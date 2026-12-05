#!/usr/bin/env bash
# Builds the firmware. Use this instead of plain `cargo build`: the ESP-IDF
# build step watches sdkconfig.defaults but not our C files (the Lua host and
# Lua), so cargo alone can link old C code with new Rust code, which crashes.
set -euo pipefail
cd "$(dirname "$0")"
. ../../rust-trial/env.sh
# The version in the image's description is set when ESP-IDF configures: a new one counts too.
now=$( (git describe --always --dirty; cat ../script/csrc/* ../../firmware/lib/lua/src/*.[ch] components/lua_host/CMakeLists.txt) | sha256sum)
stamp=target/c-sources.sha256
if [ "$(cat "$stamp" 2>/dev/null || true)" != "$now" ]; then
  echo "C sources or version changed: rebuilding them"
  touch sdkconfig.defaults
fi
cargo build --release
echo "$now" > "$stamp"
