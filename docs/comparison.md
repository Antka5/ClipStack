# Copylatch, Maccy and Spotlight

[Maccy](https://github.com/p0deje/Maccy) is an excellent app, and the one that inspired Copylatch. Since version 26, macOS has a clipboard history too. This page is for people choosing between the three.

## Memory

| | Copylatch | Maccy |
| --- | ---: | ---: |
| **200 texts** | | |
| Running, never opened | 11 MB | 42 MB |
| Window open | 32 MB | 56 MB |
| Closed again, after 10 openings | 27 MB | 52 MB |
| **999 clips, 100 of them images** | | |
| Running, never opened | 11 MB | 65 MB |
| Window open | 33 MB | 80 MB |
| Closed again, after 10 openings | 28 MB | 76 MB |

Version 0.6.0 of Copylatch and 2.8.0 of Maccy, the latest on 25 December 2026, when they were measured. Lower is better. [The run with these numbers](https://github.com/Antka5/Copylatch/actions/runs/51766551631).

### How it was measured

- **On a Mac nobody uses.** Both apps read all that is copied, so they were measured on a [GitHub runner](https://docs.github.com/en/actions/reference/runners/github-hosted-runners): a virtual Mac with an M1, 7 GB of memory and macOS 26.7.3, with a made-up Retina screen of 1512 × 982 points. A real Mac gives other numbers, but both apps had the same one.
- **Same history in both.** Both were running while a script copied everything, so each kept it in its own way. At that speed, on that Mac, Maccy missed some: then the last twenty were copied again, until both apps had them all. 200 is the number of clips Maccy keeps by default, 999 the most it allows. The texts are about 680 characters long. The images are 2560 × 1440 PNG files of about 140 KB, lighter than most real screenshots, one every ten clips.
- **Same number for both:** the memory footprint macOS gives for each process, the one Activity Monitor shows.
- **Same use for both**, one at a time. Start the app and wait six seconds. Then, ten times: click its icon in the menu bar, go down 40 clips, wait two seconds, read the memory, close it. Read it again five seconds after the last closing.
- **Default settings**, except for the size of Maccy's history. Both are the apps anyone can download or build, and had already been opened once, so that any one-time work was done.

"Window open" is the median of the ten openings, and the second history is the average of two runs. In all the openings together, the most was 34 MB for Copylatch and 80 for Maccy.

Both apps read the text in the images once, when they are copied, and had finished before measuring. Copylatch does it in another process, which is [not in the table](#copylatch-alone).

**To repeat it**, fork the repository and start the workflow [Compare memory](../.github/workflows/compare-memory.yml): it takes the latest Maccy, and shows the results in its summary. All the steps are in [one script](../scripts/compare-memory.swift). Memory varies by a few MB from one run to the next. If you get very different results, please [open an issue](https://github.com/Antka5/Copylatch/issues).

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

- **A longer history takes hardly any more, once the panel is closed.** After a lot of use Copylatch was at 34 MB with 1,000 texts and at 35 with 100,000. With the panel still open it was at 36 and 49.
- **Right after a very large copy it takes much more, for a few seconds:** 353 MB with a text of 90 MB, and 95 six seconds later. macOS keeps those 95 in the app until something else is copied. We did not measure Maccy in that case.
- **The text in images is read by another process**, which lasts a second or two. For a 2560 × 1440 screenshot it takes 130 to 190 MB, and gives everything back when it ends.

## The history in Spotlight

It is already on your Mac, from macOS 26 on: [press ⌘Space, then ⌘4](https://support.apple.com/guide/mac-help/search-your-clipboard-history-mchl40d5b86b/mac). It keeps texts, links, images and files, and you can search them. Since macOS 26.1 it keeps them [for 30 minutes, 8 hours or 7 days](https://www.macrumors.com/2025/11/04/more-spotlight-clipboard-settings-macos-26-1/), and then they are gone. We did not measure its memory: it is a part of Spotlight, not an app of its own.

## Which one to choose

**Choose Spotlight** if you only need what you copied today or this week. There is nothing to install.

Maccy and Copylatch both find an image by the text in it.

**Choose Maccy** if you want an app that many people have used for years, notarized by Apple and installable with Homebrew. It also searches with regular expressions and has actions for the Shortcuts app, and Copylatch does neither. Maccy speaks more than 30 languages, Copylatch ten.

**Choose Copylatch** if you want less memory in use than with Maccy, or a history with no fixed number of clips. It also pastes several clips one by one, shows the website a copy came from, when the browser provides it, filters by type and by app, and can keep text, images and files for different lengths of time.
