#!/usr/bin/env bash
# Build Enedi.app and a DMG from this checkout.
#
#   packaging/macos/build-app.sh
#
# Optional environment:
#   PYTHON_STANDALONE  path to a python-build-standalone "install_only" .tar.gz to bundle
#                      (https://github.com/astral-sh/python-build-standalone/releases).
#                      Without it the app uses the Python it finds on the machine.
#   CODESIGN_IDENTITY  "Developer ID Application: …" to sign; ad-hoc signing otherwise.
#   NOTARY_PROFILE     notarytool keychain profile; notarizes and staples the DMG when set.
#   SKIP_DMG=1         stop after the .app.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
DIST="$ROOT/dist"
# Assemble and sign outside synced folders, which re-add Finder metadata codesign refuses.
WORK="$(mktemp -d -t enedi-build)"
trap 'rm -rf "$WORK"' EXIT
APP="$WORK/Enedi.app"
CONTENTS="$APP/Contents"
RESOURCES="$CONTENTS/Resources"
ENGINE_BUNDLE="$RESOURCES/engine"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/studio/Cargo.toml" | head -1)"
BUILD="$(git -C "$ROOT" rev-list --count HEAD 2>/dev/null || echo 1)"

echo "==> Building Studio $VERSION ($BUILD)"
(cd "$ROOT/studio" && cargo build --release)
echo "==> Building the native table host"
(cd "$ROOT/core" && cargo build --release --locked --bin enedi_host --features dictation)
echo "==> Building Studio for browsers (the table's player and GM pages)"
(cd "$ROOT/studio" && ./web/build.sh $(command -v wasm-opt >/dev/null && echo --opt))

mkdir -p "$DIST" "$CONTENTS/MacOS" "$ENGINE_BUNDLE"
cp "$ROOT/studio/target/release/studio" "$CONTENTS/MacOS/Enedi"
cp "$ROOT/core/target/release/enedi_host" "$CONTENTS/MacOS/enedi_host"

echo "==> Info.plist"
PLIST="$CONTENTS/Info.plist"
cp "$ROOT/studio/Info.plist" "$PLIST"
set_key() {
    /usr/libexec/PlistBuddy -c "Delete :$1" "$PLIST" >/dev/null 2>&1 || true
    /usr/libexec/PlistBuddy -c "Add :$1 $2 $3" "$PLIST"
}
set_key CFBundleExecutable string Enedi
set_key CFBundlePackageType string APPL
set_key CFBundleIconFile string Enedi
set_key CFBundleShortVersionString string "$VERSION"
set_key CFBundleVersion string "$BUILD"
set_key LSMinimumSystemVersion string 13.0
set_key NSHighResolutionCapable bool true
set_key LSApplicationCategoryType string public.app-category.role-playing-games

echo "==> Icon"
ICONSET="$WORK/Enedi.iconset"
rm -rf "$ICONSET" && mkdir -p "$ICONSET"
SOURCE_SVG="$ROOT/brand/enedi/app-icon.svg"
SOURCE_ICON="$WORK/app-icon.png"
"$ROOT/packaging/macos/rasterize-app-icon.sh" "$SOURCE_SVG" "$SOURCE_ICON" 1024
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$SOURCE_ICON" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" "$SOURCE_ICON" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$RESOURCES/Enedi.icns"
rm -rf "$ICONSET"

echo "==> Engine and content"
rsync -a --exclude '__pycache__' --exclude '*.pyc' "$ROOT/engine/dmcore" "$ENGINE_BUNDLE/"
cp "$ROOT/engine/requirements.txt" "$ENGINE_BUNDLE/"
cp "$ROOT/studio/build_catalog.py" "$ENGINE_BUNDLE/"
rsync -a --delete --exclude '.next' "$ROOT/studio/target/web/" "$ENGINE_BUNDLE/studio-web/"
python3 - "$ROOT/engine" "$ENGINE_BUNDLE" "$ROOT/packaging/content-allowlist.txt" <<'PY'
import shutil, sys
from fnmatch import fnmatch
from pathlib import Path

source, dest, allowlist = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
patterns = [line.strip() for line in allowlist.read_text().splitlines()
            if line.strip() and not line.lstrip().startswith("#")]
skip = (".bak", ".lock", ".tmp")
copied = 0
for top in ("scenarios", "rulesets"):
    (dest / top).mkdir(parents=True, exist_ok=True)
    for path in sorted((source / top).rglob("*")):
        if not path.is_file() or path.name.startswith(".") or path.name.endswith(skip):
            continue
        rel = path.relative_to(source).as_posix()
        if any(fnmatch(rel, pattern) or fnmatch(rel, pattern.replace("/**", "/*")) for pattern in patterns):
            target = dest / rel
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(path, target)
            copied += 1
missing = [p for p in patterns if "*" not in p and not (source / p).exists()]
if missing:
    sys.exit(f"allowlist names files that do not exist: {missing}")
print(f"    {copied} content files")
PY

if [[ -n "${PYTHON_STANDALONE:-}" ]]; then
    echo "==> Bundled Python"
    tar -xzf "$PYTHON_STANDALONE" -C "$RESOURCES"
    "$RESOURCES/python/bin/python3" -m pip install --quiet --no-warn-script-location \
        -r "$ENGINE_BUNDLE/requirements.txt"
    # Built-in games run in this Python and need the Rust core as a module.
    "$RESOURCES/python/bin/python3" -m venv "$WORK/maturin"
    "$WORK/maturin/bin/pip" install --quiet "maturin>=1.7,<2"
    (cd "$ROOT/core" && "$WORK/maturin/bin/maturin" build --release --locked \
        --interpreter "$RESOURCES/python/bin/python3" --out "$WORK/wheels")
    "$RESOURCES/python/bin/python3" -m pip install --quiet --no-deps "$WORK"/wheels/*.whl
    find "$RESOURCES/python" -name '__pycache__' -type d -prune -exec rm -rf {} +
else
    echo "==> No PYTHON_STANDALONE: the app will use the Python 3 it finds on the machine"
fi

echo "==> Signing"
xattr -cr "$APP"
IDENTITY="${CODESIGN_IDENTITY:--}"
ENTITLEMENTS="$ROOT/packaging/macos/entitlements.plist"
if [[ -d "$RESOURCES/python" ]]; then
    # Libraries first, then the interpreter, which needs the app's entitlements so hardened
    # runtime lets it load extension modules.
    find "$RESOURCES/python" -type f \( -name '*.so' -o -name '*.dylib' \) -print0 |
        xargs -0 codesign --force --timestamp --options runtime --sign "$IDENTITY"
    find "$RESOURCES/python/bin" -type f -perm -111 -print0 |
        xargs -0 codesign --force --timestamp --options runtime --entitlements "$ENTITLEMENTS" --sign "$IDENTITY"
fi
# Signing the app does not sign the second program in it, and Apple refuses to notarize one it missed.
codesign --force --timestamp --options runtime --sign "$IDENTITY" "$CONTENTS/MacOS/enedi_host"
codesign --force --timestamp --options runtime \
    --entitlements "$ENTITLEMENTS" \
    --sign "$IDENTITY" "$APP"
codesign --verify --strict "$APP"

if [[ -d "$RESOURCES/python" ]]; then
    echo "==> Starting a built-in game from the app"
    "$ROOT/packaging/check-table.sh" "$CONTENTS/MacOS/enedi_host" "$ENGINE_BUNDLE" \
        "$RESOURCES/python/bin/python3"
fi

rm -rf "$DIST/Enedi.app"
ditto "$APP" "$DIST/Enedi.app"
if [[ "${SKIP_DMG:-0}" == "1" ]]; then
    echo "==> $DIST/Enedi.app"
    exit 0
fi

echo "==> DMG"
DMG="$DIST/Enedi-$VERSION.dmg"
STAGE="$WORK/dmg"
rm -f "$DMG" && mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "Enedi $VERSION" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
if [[ "$IDENTITY" != "-" ]]; then
    codesign --force --timestamp --sign "$IDENTITY" "$DMG"
fi

if [[ -n "${NOTARY_PROFILE:-}" ]]; then
    echo "==> Notarizing"
    xcrun notarytool submit "$DMG" --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple "$DMG"
fi

echo "==> $DMG"
