#!/bin/sh
# Rebuild the debug checker when its source, manifest, or lockfile is newer
# than the binary, then exec it.
#
# ENEDI_CHECK_BIN skips the rebuild so a test can point at a known binary.
# The first argument is the repository the command should inspect.
set -eu
if [ "$#" -lt 2 ]; then
    echo "usage: run.sh ROOT COMMAND [args...]" >&2
    exit 2
fi
root=$1
shift
if [ -n "${ENEDI_CHECK_BIN:-}" ]; then
    exec "$ENEDI_CHECK_BIN" --root "$root" "$@"
fi
src="$root/tools/enedi-check"
bin="$src/target/debug/enedi-check"
rebuild=0
if [ ! -x "$bin" ]; then
    rebuild=1
elif find "$src/src" "$src/Cargo.toml" "$src/Cargo.lock" -type f -newer "$bin" -print -quit 2>/dev/null | grep -q .; then
    rebuild=1
fi
if [ "$rebuild" = 1 ]; then
    echo "enedi-check: rebuilding" >&2
    cargo build --locked --manifest-path "$src/Cargo.toml"
fi
if [ ! -x "$bin" ]; then
    echo "enedi-check: binary missing after build" >&2
    exit 1
fi
exec "$bin" --root "$root" "$@"
