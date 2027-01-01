#!/usr/bin/env bash
# Builds Studio for browsers into target/web. The table host (enedi_host) serves that
# folder at /play, /join and /gm. Extra arguments go to Rune's web-build.sh (e.g. --opt, --dev).
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=ensure-wasm-clang.sh
source ./web/ensure-wasm-clang.sh
# Cargo says where it keeps Rune's crate, and the script is in a folder above it.
crate=$(cargo metadata --format-version 1 --filter-platform wasm32-unknown-unknown |
  grep -oE '"manifest_path":"[^"]*/rune/Cargo\.toml"' | cut -d '"' -f 4)
rune=$(dirname "$crate")
while [ ! -f "$rune/scripts/web-build.sh" ]; do
  [ "$rune" != / ] && [ "$rune" != . ] || { echo "no scripts/web-build.sh above ${crate:-Rune}" >&2; exit 1; }
  rune=$(dirname "$rune")
done
"$rune/scripts/web-build.sh" studio --no-default-features --out target/web --no-html "$@"
cp web/index.html target/web/index.html
