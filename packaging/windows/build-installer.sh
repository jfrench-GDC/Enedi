#!/usr/bin/env bash
# Make dist/Enedi-Windows-Setup.exe from the app in dist/Enedi. Runs in Git's bash on Windows.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' studio/Cargo.toml | head -1)"
BUILD="$(git rev-list --count HEAD)"
cargo enedi-assets ico brand/enedi/app-icon.svg dist/Enedi.ico

ISCC="/c/Program Files (x86)/Inno Setup 6/ISCC.exe"
if [[ ! -x "$ISCC" ]]; then
    choco install innosetup --no-progress --yes
fi
# Git's bash would read /D as a folder.
MSYS_NO_PATHCONV=1 "$ISCC" /Qp "/DAppVersion=$VERSION" "/DAppBuild=$BUILD" packaging/windows/enedi.iss
ls -l dist/Enedi-Windows-Setup.exe
