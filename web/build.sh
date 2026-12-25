#!/usr/bin/env bash
# Build the browser desks and the marketing site as one Wasm module.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET="${1:-all}"
WASM="$ROOT/web/target/wasm32-unknown-unknown/release/enedi_web.wasm"
cargo build --locked --manifest-path "$ROOT/web/Cargo.toml" --target wasm32-unknown-unknown --release
mkdir -p "$ROOT/engine/dmcore/web/pkg" "$ROOT/site/pkg"
wasm-bindgen --target web --out-dir "$ROOT/engine/dmcore/web/pkg" --out-name enedi_web "$WASM"
if [[ "$TARGET" == "all" || "$TARGET" == "site" ]]; then
  cp -R "$ROOT/engine/dmcore/web/pkg/." "$ROOT/site/pkg/"
fi
if [[ "$TARGET" == "site" ]]; then
  :
fi
