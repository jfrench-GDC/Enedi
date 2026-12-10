#!/usr/bin/env bash
# Download the newest python-build-standalone CPython 3.13 for Apple silicon.
#   packaging/macos/fetch-python.sh python.tar.gz
set -euo pipefail
OUT="${1:-python.tar.gz}"
URL="$(gh api repos/astral-sh/python-build-standalone/releases/latest \
    --jq '.assets[] | select(.name | test("^cpython-3\\.13\\.[0-9]+\\+[0-9]+-aarch64-apple-darwin-install_only\\.tar\\.gz$")) | .browser_download_url' | head -1)"
if [[ -z "$URL" ]]; then
    echo "No CPython 3.13 Apple silicon build in the latest release." >&2
    exit 1
fi
echo "==> $URL"
curl -fsSL -o "$OUT" "$URL"
