#!/bin/bash
# Signs dist/Copylatch.app, made by bundle.sh, and puts it in a disk image and in a
# zip for updates. Uses only tools of macOS, because the certificate is at hand.
#
# Set CODESIGN_IDENTITY to sign with a certificate, and CODESIGN_KEYCHAIN if it is
# not in your own keychain. Without it the app is signed ad hoc: it runs, but it
# cannot update itself and macOS forgets its permissions at every build.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=dist/Copylatch.app

codesign --force --options runtime --sign "${CODESIGN_IDENTITY:--}" \
  ${CODESIGN_KEYCHAIN:+--keychain "$CODESIGN_KEYCHAIN"} "$app"
codesign --verify --strict "$app"

zip="dist/Copylatch-$version.zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"

# The link to Applications lets people install by dragging the app onto it.
dmg="dist/Copylatch-$version.dmg"
image=dist/image
rm -rf "$dmg" "$image"
mkdir "$image"
ditto "$app" "$image/Copylatch.app"
ln -s /Applications "$image/Applications"
hdiutil create -volname Copylatch -srcfolder "$image" -format ULFO "$dmg" > /dev/null
rm -rf "$image"

echo "$app"
echo "$zip"
echo "$dmg"
