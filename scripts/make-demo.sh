#!/bin/bash
# Records docs/images/demo.gif from the real app, with made-up clips.
# Needs ffmpeg, and the Screen Recording permission for the terminal.
# A made-up desktop covers part of the screen for about ten seconds.
set -euo pipefail
cd "$(dirname "$0")/.."

frames="$(mktemp -d)"
trap 'rm -rf "$frames"' EXIT
cargo build --release --locked -p clipstack --features self-test
# Blue is the accent colour of a new Mac.
target/release/clipstack --self-test -AppleAccentColor 4 --demo "$frames"
# One palette for the whole animation. Only the parts that change are stored.
# The light dithering keeps the wallpaper smooth.
ffmpeg -v error -y -f concat -i "$frames/frames.txt" -fps_mode vfr -filter_complex \
  "scale=1200:-1:flags=lanczos,split[a][b];[a]palettegen=stats_mode=full[p];[b][p]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle" \
  docs/images/demo.gif
ls -lh docs/images/demo.gif
