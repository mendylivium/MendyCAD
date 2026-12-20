#!/usr/bin/env bash
# Build the browser version on this computer. Nothing is uploaded.
#   bash web/local.sh tools    get the tools (wasm-bindgen)
#   bash web/local.sh kernel   the kernel alone, tested with Node (the quick check)
#   bash web/local.sh app      the page, into web/dist
#   bash web/local.sh serve    show web/dist at http://localhost:8000
#   bash web/local.sh lan      the same for phones in this Wi-Fi
# JOBS=1 uses less memory, JOBS=4 is faster. Needs the target of Rust:
#   rustup target add wasm32-unknown-unknown
# OCCT=0 builds with mendy-brep instead of OpenCASCADE: no C++ compiler is
# needed then (a 214 MB download).
set -euo pipefail
OCCT=${OCCT:-1}
web=$(cd "$(dirname "$0")" && pwd)
cd "$web"

step=${1:-}
case $step in
    tools|kernel|app) ;;
    serve) exec python3 "$web/serve.py" 127.0.0.1 ;;
    lan)
        ip=$(ip -4 route get 1.1.1.1 | sed -n 's/.* src \([0-9.]*\).*/\1/p')
        echo "On the phone, in the same Wi-Fi: http://$ip:8000    (Ctrl+C stops it)"
        exec python3 "$web/serve.py" "$ip"
        ;;
    *) sed -n '2,12s/^# //p' "$web/local.sh"; exit 1 ;;
esac

free=$(df --output=avail -BG . | tail -n 1 | tr -dc 0-9)
if [ "$free" -lt 3 ]; then
    echo "Only $free GB of disk is free; 3 GB are needed." >&2
    exit 1
fi

# Start from the versions of the desktop program.
[ -f Cargo.lock ] || cp ../Cargo.lock Cargo.lock
bindgen_version=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"/\1/p')
# Outside the project: the flags below cannot hold a path with a space in it.
tools=${MENDY_WASM_TOOLS:-$HOME/.cache/mendy-wasm}
python3 -I get_tools.py "$tools" "$bindgen_version" $([ "$OCCT" = 0 ] || echo cpp)
if [ "$step" = tools ]; then
    echo "The tools are ready in $tools"
    exit 0
fi

features=,own
if [ "$OCCT" != 0 ]; then
features=,occt
sdk=$tools/opt/wasi-sdk
sysroot=$sdk/share/wasi-sysroot
emulate="-D_WASI_EMULATED_PROCESS_CLOCKS -D_WASI_EMULATED_SIGNAL -D_WASI_EMULATED_MMAN -D_WASI_EMULATED_GETPID"
export CC_wasm32_unknown_unknown=$sdk/bin/clang
export CXX_wasm32_unknown_unknown=$sdk/bin/clang++
export AR_wasm32_unknown_unknown=$sdk/bin/llvm-ar
export CXXSTDLIB=c++
export CFLAGS_wasm32_unknown_unknown="--target=wasm32-wasip1 --sysroot=$sysroot $emulate"
export CXXFLAGS_wasm32_unknown_unknown="--target=wasm32-wasip1 --sysroot=$sysroot -fwasm-exceptions -fexceptions $emulate"
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="-L native=$sysroot/lib/wasm32-wasip1/eh -L native=$sysroot/lib/wasm32-wasip1 -l static=c++abi -l static=unwind -l static=c -C link-arg=-zstack-size=8388608"
fi
export CARGO_BUILD_JOBS=${JOBS:-2}
out=target/wasm32-unknown-unknown/release

if [ "$step" = kernel ]; then
    nice -n 19 cargo build --release --target wasm32-unknown-unknown --bin kernel-test --features "${features#,}"
    "$tools/wasm-bindgen-$bindgen_version" --target nodejs --out-dir node-test --out-name kernel-test $out/kernel-test.wasm
    node -e 'const r = require("./node-test/kernel-test.js").report(); console.log(r); process.exit(r.includes("PASSED") ? 0 : 1)'
else
    nice -n 19 cargo build --release --target wasm32-unknown-unknown --bin mendy-web --features "app$features"
    mkdir -p dist
    "$tools/wasm-bindgen-$bindgen_version" --target web --no-typescript --out-dir dist --out-name mendy-web $out/mendy-web.wasm
    cp index.html dist/
    cp ../packaging/linux/icons/256.png dist/icon.png
    python3 pack.py
    echo "Now run: bash web/local.sh serve"
fi
