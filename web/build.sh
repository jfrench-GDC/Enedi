#!/usr/bin/env bash
# Build the marketing site's Wasm module into site/pkg.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WASM="$ROOT/web/target/wasm32-unknown-unknown/release/enedi_web.wasm"
if command -v rustup >/dev/null; then
  rustup target add wasm32-unknown-unknown
fi
if ! command -v wasm-bindgen >/dev/null; then
  cargo install wasm-bindgen-cli --version 0.2.130 --locked
fi
cargo build --locked --manifest-path "$ROOT/web/Cargo.toml" --target wasm32-unknown-unknown --release
mkdir -p "$ROOT/site/pkg"
wasm-bindgen --target web --out-dir "$ROOT/site/pkg" --out-name enedi_web "$WASM"
