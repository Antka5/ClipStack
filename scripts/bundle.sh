#!/bin/bash
# Builds dist/ClipStack.app, a disk image to install it from and a zip for updates.
#
#   ./scripts/bundle.sh              for this Mac
#   ./scripts/bundle.sh --universal  for Apple Silicon and Intel
#
# Set CODESIGN_IDENTITY to sign with a certificate, and CODESIGN_KEYCHAIN if it is
# not in your own keychain. Without it the app is signed ad hoc: it runs, but it
# cannot update itself and macOS forgets its permissions at every build.
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=14.0
# Keeps the name of whoever builds the app out of the binary.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=~"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=dist/ClipStack.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

if [ "${1:-}" = "--universal" ]; then
  cargo build --release --locked -p clipstack --target aarch64-apple-darwin --target x86_64-apple-darwin
  lipo -create -output "$app/Contents/MacOS/ClipStack" \
    target/aarch64-apple-darwin/release/clipstack target/x86_64-apple-darwin/release/clipstack
else
  cargo build --release --locked -p clipstack
  cp target/release/clipstack "$app/Contents/MacOS/ClipStack"
fi

sed "s/VERSION/$version/" crates/app/resources/Info.plist > "$app/Contents/Info.plist"
cp crates/app/resources/ClipStack.icns "$app/Contents/Resources/"
plutil -lint -s "$app/Contents/Info.plist"
codesign --force --options runtime --sign "${CODESIGN_IDENTITY:--}" \
  ${CODESIGN_KEYCHAIN:+--keychain "$CODESIGN_KEYCHAIN"} "$app"
codesign --verify --strict "$app"

zip="dist/ClipStack-$version.zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"

# The link to Applications lets people install by dragging the app onto it.
dmg="dist/ClipStack-$version.dmg"
image=dist/image
rm -rf "$dmg" "$image"
mkdir "$image"
ditto "$app" "$image/ClipStack.app"
ln -s /Applications "$image/Applications"
hdiutil create -volname ClipStack -srcfolder "$image" -format ULFO "$dmg" > /dev/null
rm -rf "$image"

echo "$app"
echo "$zip"
echo "$dmg"
