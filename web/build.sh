#!/usr/bin/env bash
# Runs inside ghcr.io/lzpel/cross-wasm32-unknown-unknown, which has the wasi-sdk
# and the settings for it (see .github/workflows/web.yml).
set -euo pipefail
cd "$(dirname "$0")"
rustup toolchain install stable --profile minimal --target wasm32-unknown-unknown
rustup default stable
# Start from the versions of the desktop program.
[ -f Cargo.lock ] || cp ../Cargo.lock Cargo.lock
cargo build --release --bin kernel-test
cargo build --release --bin mendy-web --features app
