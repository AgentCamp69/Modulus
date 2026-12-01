#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
output="${1:-$root/apps/web/src/engine/generated}"

cargo build --manifest-path "$root/Cargo.toml" -p modulus-browser-bridge --target wasm32-unknown-unknown --release
wasm-bindgen --target web --out-dir "$output" --out-name modulus_engine \
    "$root/target/wasm32-unknown-unknown/release/modulus_browser_bridge.wasm"
ls -l "$output"
