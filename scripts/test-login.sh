#!/bin/bash
# Tries opening at login with made-up apps, also in the case that macOS 27 refuses.
# Usage: scripts/test-login.sh target/release/copylatch   (built with --features self-test)
#
# macOS says with a banner that they were added. Everything is taken away at the end.
set -euo pipefail
program=$1
name="test.copylatch.$$"
agent="$HOME/Library/LaunchAgents/$name.login.plist"
dir=$(mktemp -d)
clean() {
  launchctl bootout "gui/$UID/$name.login" 2> /dev/null || true
  rm -f "$agent"
  rm -rf "$dir"
}
trap clean EXIT

# What opens is not Copylatch, which would touch the real history, but this.
printf '#include <stdio.h>\nint main(void) { return fclose(fopen("%s/opened", "w")); }\n' "$dir" > "$dir/opens.c"
cc -o "$dir/opens" "$dir/opens.c"

make() { # folder
  mkdir -p "$1/Contents/MacOS"
  cp "$dir/opens" "$1/Contents/MacOS/opens"
  cp "$program" "$1/Contents/MacOS/copylatch"
  sed "s/VERSION/1/; s/io.github.antka5.clipstack/$name/; s/<string>Copylatch<\/string>/<string>opens<\/string>/" \
    crates/app/resources/Info.plist > "$1/Contents/Info.plist"
}
sign() { # folder, and what macOS will recognize it by
  codesign --force --sign - --identifier "$name" "${@:2}" "$1/Contents/MacOS/copylatch" "$1" 2> /dev/null
}
step() { "$1/Contents/MacOS/copylatch" --self-test --login "$2"; }

# As version 0.1.0: every build is another app.
make "$dir/Old.app"
sign "$dir/Old.app"
step "$dir/Old.app" accepted
# An update in the same place, signed as all those after it, which is then moved.
sign "$dir/Old.app" -r="designated => identifier \"$name\""
step "$dir/Old.app" off
mv "$dir/Old.app" "$dir/New.app"
step "$dir/New.app" again

plutil -lint -s "$agent"
launchctl bootstrap "gui/$UID" "$agent"
for _ in $(seq 50); do [ -e "$dir/opened" ] && break; sleep 0.2; done
if [ ! -e "$dir/opened" ]; then
  echo "FAIL the agent opens the app"
  exit 1
fi
echo "ok   the agent opens the app"

mv "$dir/New.app" "$dir/Moved & renamed.app"
step "$dir/Moved & renamed.app" moved
plutil -lint -s "$agent"
step "$dir/Moved & renamed.app" off
