#!/usr/bin/env bash
# Builds Studio for browsers into target/web. The table server (dmcore.serve) serves that
# folder at /play, /join and /gm. Extra arguments go to Rune's web-build.sh (e.g. --opt, --dev).
set -euo pipefail
cd "$(dirname "$0")/.."
# sqlite-wasm-rs needs a clang that can emit wasm32. Apple clang cannot.
# shellcheck source=wasm-cc.sh
source web/wasm-cc.sh
rune=$(cargo metadata --format-version 1 --filter-platform wasm32-unknown-unknown | python3 -c '
import json, pathlib, sys
m = json.load(sys.stdin)
crate = pathlib.Path(next(p["manifest_path"] for p in m["packages"] if p["name"] == "rune"))
print(next(d for d in crate.parents if (d / "scripts/web-build.sh").is_file()))')
"$rune/scripts/web-build.sh" studio --no-default-features --out target/web --no-html "$@"
cp web/index.html target/web/index.html
