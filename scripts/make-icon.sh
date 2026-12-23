#!/bin/bash
# Rebuilds the app icon from assets/icon.svg. Only needed when the logo changes.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
set="$work/ClipStack.iconset"
mkdir "$set"
for size in 16 32 128 256 512; do
  for scale in 1 2; do
    pixels=$((size * scale))
    suffix=$([ "$scale" = 2 ] && echo "@2x" || true)
    sips -s format png --resampleHeightWidth "$pixels" "$pixels" assets/icon.svg \
      --out "$set/icon_${size}x${size}${suffix}.png" >/dev/null
  done
done
iconutil --convert icns "$set" --output crates/app/resources/ClipStack.icns
cp "$set/icon_128x128@2x.png" assets/icon.png
