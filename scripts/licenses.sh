#!/bin/bash
# Prints the licenses of the code of others that ends up in the app. bundle.sh puts
# them in Contents/Resources/Licenses.txt. Stops if a crate has no license to print.
set -euo pipefail
cd "$(dirname "$0")/.."
targets=(aarch64-apple-darwin x86_64-apple-darwin)

echo "Copylatch is made with the work of others. These are their licenses."
# Not the crates that only run while building: they are not in the app.
crates=$(cargo tree --locked -p copylatch -e normal,no-proc-macro "${targets[@]/#/--target=}" \
  --prefix none --no-dedupe --format '{p}|{l}' | grep -v -e '^copylatch' -e '^$' | sort -u)
while IFS='|' read -r crate license; do
  name=${crate% v*}
  case "$name" in
    objc2* | block2) files=assets/license-objc2.txt ;; # Not in their packages.
    *) files=$(find "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/"${crate/ v/-}" -maxdepth 1 \
      -iname 'licen[cs]e*' ! -iname '*apache*' | sort) ;;
  esac
  [ -n "$files" ] || { echo "No license found for $crate" >&2; exit 1; }
  printf '\n\n======== %s (%s)\n' "$crate" "$license"
  while read -r file; do printf '\n' && cat "$file"; done <<< "$files"
done <<< "$crates"

# The standard library. Its notices also list what other systems and its own tests
# need, so only the crates that come compiled for the Mac are kept.
rust=$(rustc --print sysroot)
printf '\n\n======== %s\n\n' "$(rustc --version)"
crates=$(find "$rust/lib/rustlib" -name '*.rlib' | sed -E 's|.*/lib(.*)-[0-9a-f]+\.rlib|\1|' | sort -u)
textutil -convert txt -stdout "$rust/share/doc/rust/COPYRIGHT-library.html" | awk '
  NR == FNR {keep[$0]; next}
  /^📦/ {name = $2; sub(/-[0-9].*/, "", name); gsub(/-/, "_", name); skip = !(name in keep)}
  !skip' <(echo "$crates") -
printf '\n======== MIT, for the standard library\n\n'
cat "$rust/share/doc/rust/licenses/MIT.txt"
