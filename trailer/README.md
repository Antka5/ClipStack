# The trailer

A film of 53 seconds, in English and Italian. It is not a recording: a web page draws the panel again, with the measures, colors and words of the app, so the camera can move around it. The music and the sounds are made by a script, and the latch is the one of the app.

- `words.js`: all that is said, in the two languages. The words of the panel are those of `crates/app/src/strings`.
- `parts.js`, `style.css`: the panel, the preview, the tags, the keys and the windows.
- `film.js`: the seven scenes, and when things happen. A beat is half a second.
- `music.py`: the music, and a sound for each `cue` of `film.js`.
- `pictures.js`: the pictures of the web page, made with the same parts. `node pictures.mjs` draws them.
- `assets.swift`: takes the icons of the apps and the symbols from macOS. Its pictures are already in `assets`.

## Make it again

It needs Node, ffmpeg, the `webp` tools, Python with numpy and scipy, and the headless Chromium of Playwright. No window opens.

```bash
npm install
npx playwright-core install chromium-headless-shell
node render.mjs still 12.5 20 30     # single moments, in out/sheet.png
node render.mjs film en 1 1 23 31    # a piece, quickly and without sound
./film.sh en                         # the film, for the site and the README too: ten minutes
./film.sh it
```

To watch it while you change it, run `python3 -m http.server` in the main folder and open `/trailer/index.html`. Add `?lang=it` for Italian and `?t=12` to stop at a moment.

## Before changing it

- Everything follows from the time, so that several processes can draw a piece each. Use no timers and no chance: `film.js` moves things only with the timeline `T`, or in a function of `painters`.
- Show only what the latest version does, and only numbers that are in `docs/comparison.md`.
- Names, tickets and codes are made up. The key begins with `sk-demo` so that nobody takes it for a real one.

The letters are [Archivo](https://github.com/Omnibus-Type/Archivo), under the [SIL Open Font License](assets/Archivo-OFL.txt).
