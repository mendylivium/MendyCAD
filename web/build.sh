#!/usr/bin/env bash
# Runs inside ghcr.io/lzpel/cross-wasm32-unknown-unknown, which has the wasi-sdk
# and the settings for it (see .github/workflows/web.yml).
set -euo pipefail
cd "$(dirname "$0")"
# The image's own toolchain cannot be updated in place: its files are in a
# lower layer of the image ("Invalid cross-device link"). So Rust goes next
# to the build, where the cache of the workflow keeps it.
export RUSTUP_HOME="$PWD/target/rustup"
rustup toolchain install stable --profile minimal --target wasm32-unknown-unknown --no-self-update
rustup default stable
# Start from the versions of the desktop program.
[ -f Cargo.lock ] || cp ../Cargo.lock Cargo.lock
cargo build --release --bin kernel-test
cargo build --release --bin mendy-web --features app
