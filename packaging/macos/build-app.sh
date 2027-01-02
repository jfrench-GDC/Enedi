#!/usr/bin/env bash
# Build Enedi.app and a DMG from this checkout.
#
#   packaging/macos/build-app.sh
#
# Optional environment:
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
(cd "$ROOT/studio" && cargo build --release --locked)
echo "==> Building the asset tools"
(cd "$ROOT/tools/enedi-assets" && cargo build --locked)
ASSETS="$ROOT/tools/enedi-assets/target/debug/enedi-assets"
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
"$ASSETS" icon "$SOURCE_SVG" "$SOURCE_ICON" 1024
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$SOURCE_ICON" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" "$SOURCE_ICON" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$RESOURCES/Enedi.icns"
rm -rf "$ICONSET"

echo "==> Content"
rsync -a --delete --exclude '.next' "$ROOT/studio/target/web/" "$ENGINE_BUNDLE/studio-web/"
"$ASSETS" content "$ROOT/engine" "$ENGINE_BUNDLE" "$ROOT/packaging/content-allowlist.txt"

cat >"$ENGINE_BUNDLE/build.json" <<JSON
{"version": "$VERSION", "build": $BUILD, "commit": "$(git -C "$ROOT" rev-parse HEAD)"}
JSON

echo "==> Signing"
xattr -cr "$APP"
IDENTITY="${CODESIGN_IDENTITY:--}"
ENTITLEMENTS="$ROOT/packaging/macos/entitlements.plist"
# Signing the app does not sign the second program in it, and Apple refuses to notarize one it missed.
codesign --force --timestamp --options runtime --sign "$IDENTITY" "$CONTENTS/MacOS/enedi_host"
codesign --force --timestamp --options runtime \
    --entitlements "$ENTITLEMENTS" \
    --sign "$IDENTITY" "$APP"
codesign --verify --strict "$APP"

echo "==> Starting a built-in game from the app"
"$ROOT/packaging/check-table.sh" "$CONTENTS/MacOS/enedi_host" "$ENGINE_BUNDLE"

rm -rf "$DIST/Enedi.app"
ditto "$APP" "$DIST/Enedi.app"
"$ASSETS" listing "$DIST/Enedi.app" "$DIST/contents-macOS.txt"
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
