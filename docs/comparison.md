# Copylatch and Maccy

[Maccy](https://github.com/p0deje/Maccy) is an excellent app, and the one that inspired Copylatch. This page is for people choosing between the two.

## Memory

| | Copylatch | Maccy |
| --- | ---: | ---: |
| **200 texts** | | |
| Running, never opened | 15 MB | 43 MB |
| Window open | 35 MB | 59 MB |
| Closed again, after 10 openings | 33 MB | 64 MB |
| **999 clips, 100 of them images** | | |
| Running, never opened | 15 MB | 61 MB |
| Window open | 37 MB | 78 MB |
| Closed again, after 10 openings | 35 MB | 80 MB |

Measured on 23 December 2026 with Copylatch 0.1.2, then called ClipStack, and Maccy 2.8.0, on an M3 Pro with macOS 27.3. Lower is better.

### How it was measured

- **Same history in both.** 200 is the number of clips Maccy keeps by default, 999 the most it allows. The texts are about 680 characters long. The images are 2560 × 1440 PNG files of about 80 KB, lighter than most real screenshots.
- **Same number for both:** the memory footprint macOS gives for each process, the one Activity Monitor shows.
- **Same use for both.** Start the app and wait six seconds. Then, ten times: open it from the menu bar icon, move it to the same Retina screen, go down 40 clips, wait two seconds, read the memory, close it. Read it again five seconds after the last closing.
- **Default settings**, except for the size of Maccy's history. Both apps were started once before measuring, so that any one-time work was done.
- Both were copies signed again under another name, so that they could run next to the real ones with a history of their own. Maccy's copy ran without the sandbox. Nothing else was changed.

"Window open" is the median of the ten openings, and the second history is the average of two runs. In 3 of the 20 openings with images Maccy was at 179 to 189 MB, while Copylatch never went over 41 MB. Copylatch's numbers are a little higher than in the [README](../README.md#memory), which comes from a different test.

Memory varies by a few MB from one run to the next, and with other Macs, screens and histories. If you get different results, please [open an issue](https://github.com/Antka5/Copylatch/issues).

### Why they differ

Maccy loads the whole history when it starts and keeps it in memory. Copylatch keeps it on disk and reads a clip when its row appears. [design.md](design.md) has the details.

## Which one to choose

**Choose Maccy** if you want an app that many people have used for years, notarized by Apple and installable with Homebrew. It also finds text inside images, searches with regular expressions, lets you edit and name saved texts and put pinned clips in order, and has actions for the Shortcuts app. Copylatch does none of this yet. Maccy speaks more than 30 languages, Copylatch ten.

**Choose Copylatch** if you want the lightest one, or a history with no fixed number of clips. It also shows the website a copy came from, when the browser provides it, filters by type and by app, and can keep text, images and files for different lengths of time.
