#!/usr/bin/env bash
# Start a built-in game with only what a packaged app carries, then stop it.
#
#   packaging/check-table.sh <enedi_host> <engine folder> <python>
#
# Fails when the package is missing something a table needs.
set -euo pipefail

HOST="${1:?enedi_host path}"
ENGINE="${2:?engine folder}"
PYTHON="${3:?python path}"
SAVES="$(mktemp -d "${TMPDIR:-/tmp}/enedi-table.XXXXXX")"
trap 'rm -rf "$SAVES"' EXIT

# No PATH or PYTHONPATH from this machine: a player's Mac has neither. Python must not
# write its cache into the signed app.
env -i HOME="$SAVES" PATH=/usr/bin:/bin PYTHONDONTWRITEBYTECODE=1 \
    DM_ENGINE_DIR="$ENGINE" DM_CONTENT="$ENGINE" DM_PYTHON="$PYTHON" DM_TABLE_MANUAL=1 \
    "$HOST" --db "$SAVES/table.sqlite" --campaign package-check \
    --scenario "$ENGINE/scenarios/nightmare_dicebound.yaml" --print-state >"$SAVES/state.json"
[[ -s "$SAVES/state.json" ]] || { echo "the table started but had no state" >&2; exit 1; }
echo "    the table started"
