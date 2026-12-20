#!/usr/bin/env bash
# The programs of the browser version, as the workflow builds them
# (.github/workflows/web.yml). Needs Rust with the target
# wasm32-unknown-unknown, and nothing else.
set -euo pipefail
cd "$(dirname "$0")"
# Start from the versions of the desktop program.
[ -f Cargo.lock ] || cp ../Cargo.lock Cargo.lock
cargo build --release --target wasm32-unknown-unknown --bin kernel-test
cargo build --release --target wasm32-unknown-unknown --bin mendy-web --features app
