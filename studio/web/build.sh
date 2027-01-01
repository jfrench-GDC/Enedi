#!/usr/bin/env bash
# Builds Studio for browsers into target/web. The table host (enedi_host) serves that
# folder at /play, /join and /gm. `--opt` also shrinks it with wasm-opt, and `--dev` builds
# faster for local work. Rune's own web-build.sh does the same job, but needs Python.
set -euo pipefail
usage="usage: build.sh [--opt] [--dev]"
opt=false
dev=false
for word in "$@"; do
  case "$word" in
    --opt) opt=true ;;
    --dev) dev=true ;;
    *) echo "$usage" >&2; exit 2 ;;
  esac
done
cd "$(dirname "$0")/.."
# shellcheck source=ensure-wasm-clang.sh
source ./web/ensure-wasm-clang.sh

# wasm-bindgen only reads a build made for its own version.
version=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"$/\1/p')
if [ "$(wasm-bindgen --version 2>/dev/null)" != "wasm-bindgen $version" ]; then
  echo "Install the matching tool: cargo install wasm-bindgen-cli --version $version --locked" >&2
  exit 2
fi

# Cargo says where it keeps its output and Rune's crate.
told=$(cargo metadata --locked --format-version 1 --filter-platform wasm32-unknown-unknown)
target=$(grep -oE '"target_directory":"[^"]*"' <<< "$told" | cut -d '"' -f 4)
crate=$(grep -oE '"manifest_path":"[^"]*/rune/Cargo\.toml"' <<< "$told" | cut -d '"' -f 4)
fonts=$(dirname "$crate")/assets/web

if $dev; then
  profile=web-dev
  build=(--profile web-dev --config 'profile.web-dev.inherits="dev"' --config 'profile.web-dev.debug=0'
    --config 'profile.web-dev.package."*".opt-level=1')
else
  profile=release
  build=(--release)
  export CARGO_PROFILE_RELEASE_OPT_LEVEL=${CARGO_PROFILE_RELEASE_OPT_LEVEL:-s} \
    CARGO_PROFILE_RELEASE_LTO=${CARGO_PROFILE_RELEASE_LTO:-thin} CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 \
    CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_STRIP=debuginfo
  # Panic messages carry source paths. Keep the builder's home folder out of a public page.
  export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/home --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"
fi
cargo build --locked -p studio --bin studio --target wasm32-unknown-unknown --no-default-features "${build[@]}"

# Everything is made beside the finished folder first, so a page that loads during a build
# never gets files from two builds.
out=target/web
next=$out/.next
rm -rf "$next"
mkdir -p "$next"
names=(--remove-name-section)
if $dev; then names=(); fi
wasm-bindgen --target web --out-dir "$next" --out-name app ${names[@]+"${names[@]}"} \
  "$target/wasm32-unknown-unknown/$profile/studio.wasm"
if $opt && ! $dev; then
  wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext \
    --enable-reference-types --enable-exception-handling "$next/app_bg.wasm" -o "$next/app_bg.opt.wasm"
  mv "$next/app_bg.opt.wasm" "$next/app_bg.wasm"
fi
# The page draws with a cut of Inter that is built in, then fetches the full faces.
cp "$fonts/Inter-Regular.ttf" "$fonts/Inter-Medium.ttf" "$fonts/Inter-SemiBold.ttf" "$next/"
cp web/index.html "$next/index.html"
for entry in "$next"/*; do
  if [ -d "$entry" ]; then rm -rf "${out:?}/$(basename "$entry")"; fi
  mv -f "$entry" "$out/"
done
rmdir "$next"
echo "Built $profile in studio/$out: $(wc -c < "$out/app_bg.wasm") bytes, $(gzip -c "$out/app_bg.wasm" | wc -c) with gzip"
