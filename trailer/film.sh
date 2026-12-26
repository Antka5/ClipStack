#!/bin/bash
# Makes the film in one language: ./film.sh en 1.3333 4
#   the second number is the size, 1 for 1920 × 1080, 1.3333 for 2560 × 1440
#   the third is how many moments make one picture: 4 blurs what moves, 1 is quick
set -euo pipefail
cd "$(dirname "$0")"
lang="${1:-en}"
node render.mjs film "$lang" "${2:-1.3333}" "${3:-4}"
python3 music.py "$lang"
ffmpeg -v error -y -i "out/silent-$lang.mp4" -i "out/sound-$lang.wav" -c:v copy -c:a aac -b:a 256k -shortest -movflags +faststart "out/copylatch-$lang.mp4"
# For social networks and pages: smaller, 1920 × 1080.
ffmpeg -v error -y -i "out/copylatch-$lang.mp4" -vf scale=1920:1080:flags=lanczos -c:v libx264 -preset medium -crf 20 -pix_fmt yuv420p -c:a copy -movflags +faststart "out/copylatch-$lang-1080.mp4"
# For the site.
mkdir -p ../site/public/video
ffmpeg -v error -y -i "out/copylatch-$lang.mp4" -vf scale=1920:1080:flags=lanczos -c:v libx264 -preset slow -crf 25 -tune animation -pix_fmt yuv420p -c:a aac -b:a 128k -movflags +faststart "../site/public/video/$lang.mp4"
ffmpeg -v error -y -ss 14 -i "out/copylatch-$lang.mp4" -frames:v 1 -vf scale=1800:-1:flags=lanczos "out/poster-$lang.png"
cwebp -quiet -q 85 -sharp_yuv "out/poster-$lang.png" -o "../site/public/video/$lang.webp"
# For the README, where GitHub plays pictures and not films: without sound.
mkdir -p "out/picture-$lang"
ffmpeg -v error -y -i "out/copylatch-$lang.mp4" -vf fps=12.5,scale=960:-1:flags=area "out/picture-$lang/%04d.png"
img2webp -loop 0 -min_size -lossy -q 60 -m 4 -d 80 "out/picture-$lang"/*.png -o "../docs/images/trailer-$lang.webp"
ls -lh "out/copylatch-$lang.mp4" "out/copylatch-$lang-1080.mp4" "../site/public/video/$lang".* "../docs/images/trailer-$lang.webp"
