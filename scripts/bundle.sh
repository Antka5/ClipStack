#!/bin/bash
# Builds dist/Copylatch.app, a disk image to install it from and a zip for updates.
#
#   ./scripts/bundle.sh              for this Mac
#   ./scripts/bundle.sh --universal  for Apple Silicon and Intel
#
# With --unsigned too it only builds the app, and leaves the rest to sign.sh. That is
# how releases are made: no code of others runs where the certificate is.
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=14.0
# Keeps the name of whoever builds the app out of the binary.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=~"

universal='' unsigned=''
for option in "$@"; do
  case "$option" in
    --universal) universal=1 ;;
    --unsigned) unsigned=1 ;;
    *) echo "Unknown option: $option" >&2; exit 1 ;;
  esac
done

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=dist/Copylatch.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

if [ "$universal" ]; then
  cargo build --release --locked -p copylatch --target aarch64-apple-darwin --target x86_64-apple-darwin
  lipo -create -output "$app/Contents/MacOS/Copylatch" \
    target/aarch64-apple-darwin/release/copylatch target/x86_64-apple-darwin/release/copylatch
else
  cargo build --release --locked -p copylatch
  cp target/release/copylatch "$app/Contents/MacOS/Copylatch"
fi

sed "s/VERSION/$version/" crates/app/resources/Info.plist > "$app/Contents/Info.plist"
cp crates/app/resources/Copylatch.icns "$app/Contents/Resources/"
./scripts/licenses.sh > "$app/Contents/Resources/Licenses.txt"
plutil -lint -s "$app/Contents/Info.plist"

[ "$unsigned" ] || ./scripts/sign.sh
