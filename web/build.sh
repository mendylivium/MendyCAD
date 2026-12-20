#!/usr/bin/env bash
# The programs of the browser version, as the workflow builds them
# (.github/workflows/web.yml). Runs inside
# ghcr.io/lzpel/cross-wasm32-unknown-unknown, which has the C++ compiler that
# OpenCASCADE needs (the wasi-sdk) and the settings for it.
set -euo pipefail
cd "$(dirname "$0")"
# The image's own toolchain cannot be updated in place: its files are in a
# lower layer of the image ("Invalid cross-device link"). So Rust goes next
# to the build, where the cache of the workflow keeps it.
export RUSTUP_HOME="$PWD/target/rustup"
rustup toolchain install stable --profile minimal --target wasm32-unknown-unknown --no-self-update
rustup default stable
# The image's flags for the linker are used instead of those in .cargo, so the
# bigger stack is asked for here as well.
stack="-C link-arg=-zstack-size=8388608"
if [ -n "${RUSTFLAGS:-}" ]; then export RUSTFLAGS="$RUSTFLAGS $stack"; fi
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="${CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS:-} $stack"
# Start from the versions of the desktop program.
[ -f Cargo.lock ] || cp ../Cargo.lock Cargo.lock
cargo build --release --target wasm32-unknown-unknown --bin kernel-test --features occt
cargo build --release --target wasm32-unknown-unknown --bin mendy-web --features app,occt
