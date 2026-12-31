#!/usr/bin/env bash
# Installs WebKit for the browser tests on Ubuntu 24.04. Ubuntu's own WebKitGTK cannot
# suspend WebAssembly, which Studio needs, so this takes the build that Playwright
# publishes and drives it with Ubuntu's WebKitWebDriver.
set -euo pipefail

build=2405
sum=bd2d7c00456cbf4457fa6c11b32537816cf8f6ce741d66fc22750df6e41cf54c
folder="${RUNNER_TEMP:-/tmp}/webkit-$build"

sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  webkit2gtk-driver xvfb unzip \
  gstreamer1.0-libav gstreamer1.0-plugins-bad gstreamer1.0-plugins-base gstreamer1.0-plugins-good \
  libavif16 libenchant-2-2 libevent-2.1-7t64 libflite1 libgles2 libgstreamer-gl1.0-0 libgtk-4-1 \
  libharfbuzz-icu0 libhyphen0 libmanette-0.2-0 libsecret-1-0 libvpx9 libwebpdemux2 libwoff1 \
  libx264-164 libxslt1.1

mkdir -p "$folder"
curl -fsSL --retry 5 -o "$folder.zip" \
  "https://cdn.playwright.dev/builds/webkit/$build/webkit-ubuntu-24.04.zip"
echo "$sum  $folder.zip" | sha256sum --check
unzip -q "$folder.zip" 'minibrowser-gtk/*' -d "$folder"
echo "WEBKIT=$folder/minibrowser-gtk/MiniBrowser" >> "$GITHUB_ENV"
