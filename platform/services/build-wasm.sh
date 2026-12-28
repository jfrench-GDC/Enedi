#!/bin/sh
# Build the wasm32 bridge the Neon function zips load.
# Run from the repository root.
set -eu
root=$(CDPATH= cd -- "$(dirname "$0")/../.." && pwd)
rustup target add wasm32-unknown-unknown >/dev/null
cargo build --locked --manifest-path "$root/platform/services/Cargo.toml" \
  --target wasm32-unknown-unknown --release
wasm="$root/platform/services/target/wasm32-unknown-unknown/release/enedi_platform.wasm"
cp "$wasm" "$root/platform/functions/shop/enedi_platform.wasm"
cp "$wasm" "$root/platform/functions/socialsync/enedi_platform.wasm"
echo "wrote $wasm"
