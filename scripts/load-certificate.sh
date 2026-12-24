#!/bin/bash
# For GitHub Actions only: puts the certificate from SIGNING_P12 (base64) and
# SIGNING_PASSWORD in a temporary keychain, and makes the next steps sign with it.
set -euo pipefail
keychain="$RUNNER_TEMP/signing.keychain-db"
p12="$RUNNER_TEMP/signing.p12"
password=$(openssl rand -hex 16)

security create-keychain -p "$password" "$keychain"
security set-keychain-settings -t 3600 "$keychain"
security unlock-keychain -p "$password" "$keychain"
base64 --decode <<< "$SIGNING_P12" > "$p12"
security import "$p12" -k "$keychain" -P "$SIGNING_PASSWORD" -T /usr/bin/codesign
rm "$p12"
security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" > /dev/null
# Not every version of codesign looks in a keychain missing from this list.
security list-keychains -d user -s "$keychain" "$HOME/Library/Keychains/login.keychain-db"

echo "CODESIGN_KEYCHAIN=$keychain" >> "$GITHUB_ENV"
# The name inside the certificate, which stays the same.
echo "CODESIGN_IDENTITY=ClipStack Release Signing" >> "$GITHUB_ENV"
