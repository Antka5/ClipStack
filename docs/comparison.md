# Copylatch, Maccy and Spotlight

[Maccy](https://github.com/p0deje/Maccy) is an excellent app, and the one that inspired Copylatch. Since version 26, macOS has a clipboard history too. This page is for people choosing between the three.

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

**These numbers are of version 0.1.2 of Copylatch**, then called ClipStack, and of Maccy 2.8.0. They were measured on 23 December 2026 on an M3 Pro with macOS 27.3. Lower is better.

### How it was measured

- **Same history in both.** 200 is the number of clips Maccy keeps by default, 999 the most it allows. The texts are about 680 characters long. The images are 2560 × 1440 PNG files of about 80 KB, lighter than most real screenshots.
- **Same number for both:** the memory footprint macOS gives for each process, the one Activity Monitor shows.
- **Same use for both.** Start the app and wait six seconds. Then, ten times: open it from the menu bar icon, move it to the same Retina screen, go down 40 clips, wait two seconds, read the memory, close it. Read it again five seconds after the last closing.
- **Default settings**, except for the size of Maccy's history. Both apps were started once before measuring, so that any one-time work was done.
- Both were copies signed again under another name, so that they could run next to the real ones with a history of their own. Maccy's copy ran without the sandbox. Nothing else was changed.

"Window open" is the median of the ten openings, and the second history is the average of two runs. In 3 of the 20 openings with images Maccy was at 179 to 189 MB, while Copylatch never went over 41 MB.

Memory varies by a few MB from one run to the next, and with other Macs, screens and histories. If you get different results, please [open an issue](https://github.com/Antka5/Copylatch/issues).

The workflow [Compare memory](../.github/workflows/compare-memory.yml) does the same on GitHub with the latest Maccy, and [one script](../scripts/compare-memory.swift) has all the steps. The next measurements will come from there, so that anyone can repeat them.

### Why they differ

Maccy loads the whole history when it starts and keeps it in memory. Copylatch keeps it on disk and reads a clip when its row appears. [design.md](design.md) has the details.

### Copylatch alone

These are only of Copylatch, version 0.6.0, on an M3 Pro with macOS 27.3. They were measured on 25 December 2026. The history holds 1,000 clips, 100 of them 2560 × 1440 images.

| | |
| --- | ---: |
| Running, panel never opened | 13 MB |
| Panel open on an image, at most | 38 MB |
| Panel closed, after 10 to 40 openings | 28-31 MB |

Every pull request repeats this test. It fails if memory grows from one opening to the next.

- **A longer history takes hardly any more.** After a lot of use, with the panel closed again, Copylatch was at 34 MB with 1,000 texts and at 35 with 100,000.
- **Right after a very large copy it takes much more, for a few seconds:** 353 MB with a text of 90 MB, and 95 six seconds later. macOS keeps those 95 in the app until something else is copied. We did not measure Maccy in that case.
- **The text in images is read by another process**, which lasts a second or two. For a 2560 × 1440 screenshot it takes 130 to 190 MB, and gives everything back when it ends.

## The history in Spotlight

It is already on your Mac, from macOS 26 on: [press ⌘Space, then ⌘4](https://support.apple.com/guide/mac-help/search-your-clipboard-history-mchl40d5b86b/mac). It keeps texts, links, images and files, and you can search them. Since macOS 26.1 it keeps them [for 30 minutes, 8 hours or 7 days](https://www.macrumors.com/2025/11/04/more-spotlight-clipboard-settings-macos-26-1/), and then they are gone. We did not measure its memory: it is a part of Spotlight, not an app of its own.

## Which one to choose

**Choose Spotlight** if you only need what you copied today or this week. There is nothing to install.

Maccy and Copylatch both find an image by the text in it.

**Choose Maccy** if you want an app that many people have used for years, notarized by Apple and installable with Homebrew. It also searches with regular expressions and has actions for the Shortcuts app, and Copylatch does neither. Maccy speaks more than 30 languages, Copylatch ten.

**Choose Copylatch** if you want less memory in use than with Maccy, or a history with no fixed number of clips. It also pastes several clips one by one, shows the website a copy came from, when the browser provides it, filters by type and by app, and can keep text, images and files for different lengths of time.
