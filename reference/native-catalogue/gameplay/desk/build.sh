#!/usr/bin/env bash
# Builds the desk command module into engine/dmcore/web so the classic pages can load it.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cargo build --locked --manifest-path "$root/desk/Cargo.toml" --target wasm32-unknown-unknown --release
wasm-bindgen --target no-modules --out-dir "$root/engine/dmcore/web" \
  "$root/desk/target/wasm32-unknown-unknown/release/enedi_desk.wasm"
mv "$root/engine/dmcore/web/enedi_desk.js" "$root/engine/dmcore/web/desk.js"
mv "$root/engine/dmcore/web/enedi_desk_bg.wasm" "$root/engine/dmcore/web/desk_bg.wasm"
printf '\nif (typeof window !== "undefined") window.wasm_bindgen = wasm_bindgen;\n' >> "$root/engine/dmcore/web/desk.js"
