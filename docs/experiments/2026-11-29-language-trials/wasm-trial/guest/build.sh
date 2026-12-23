#!/bin/sh
# Builds build/engine.wasm: Lua and the script host as one WebAssembly module.
set -e
cd "$(dirname "$0")/.."
sdk="$PWD/.tools/wasi-sdk/wasi-sdk-34.0-x86_64-linux"
lua=../../../../firmware/lib/lua/src
core=../../../../firmware/lib/core/src
out=build/guest
mkdir -p "$out"
# Lua raises errors with setjmp/longjmp: legacy WebAssembly exception handling,
# which is what WAMR supports.
eh="-mllvm -wasm-enable-sjlj -mllvm -wasm-use-legacy-eh=true"
common="-Os -DLUAI_MAXCCALLS=100 -D_WASI_EMULATED_SIGNAL $eh"
for source in "$lua"/*.c; do
    name=$(basename "$source" .c)
    case $name in liolib|loslib|loadlib|linit|ldblib|lcorolib) continue ;; esac
    # No clock inside the sandbox: a fixed hash seed and sort pivot.
    "$sdk/bin/clang" --target=wasm32-wasip1 $common "-Dluai_makeseed(L)=0x5eedu" "-Dl_randomizePivot()=0u" \
        -c "$source" -o "$out/$name.o"
done
"$sdk/bin/clang" --target=wasm32-wasip1 -Os -c guest/no_wasi.c -o "$out/no_wasi.o"
for source in "$core/script.cpp" guest/engine.cpp; do
    name=$(basename "$source" .cpp)
    "$sdk/bin/clang++" --target=wasm32-wasip1 $common -std=c++17 -fno-exceptions -I"$core" -I"$lua" -Iguest \
        -c "$source" -o "$out/$name.o"
done
# ${MAX_MEMORY:=2 MB} is the most the module may ever use.
"$sdk/bin/clang++" --target=wasm32-wasip1 $common -fno-exceptions "$out"/*.o -o build/engine.wasm \
    -nostartfiles -Wl,--no-entry -Wl,--export=ot_draw -Wl,--allow-multiple-definition -Wl,-z,stack-size=65536 \
    -Wl,--max-memory=${MAX_MEMORY:-2097152} $LINK_EXTRA -lsetjmp -lwasi-emulated-signal -Wl,--strip-all
ls -l build/engine.wasm
