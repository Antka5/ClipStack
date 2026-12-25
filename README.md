<div align="center">
  <img src="assets/icon.png" width="112" alt="">
  <h1>Copylatch</h1>
  <p>A light, native clipboard manager for the macOS menu bar.</p>
  <p><a href="README.it.md">Italiano</a> · <a href="https://github.com/Antka5/Copylatch/releases/latest">Download</a> · <a href="docs/roadmap.md">Roadmap</a></p>
</div>

<p align="center">
  <img src="docs/images/demo.gif" width="800" alt="Opening Copylatch with a shortcut, choosing an image and pasting it into a note, then searching for a text and pasting that too">
</p>

Copylatch remembers what you copy and gives it back with a shortcut. It is written in Rust on top of AppKit, with no web view, and it is built around one rule: **the history stays on disk, not in memory**.

Up to version 0.3.0 it was called ClipStack. To move from one of those, quit ClipStack, delete it from Applications and [install Copylatch](#install): your history and settings stay.

## Memory

Measured with `footprint`, the number Activity Monitor shows, on an M3 Pro with macOS 27.3. The history holds 1,000 clips, 100 of them 2560 × 1440 images.

| | |
| --- | ---: |
| Running, panel never opened | 15 MB |
| Panel open | 33 MB |
| Panel closed, after 10 to 40 openings | 26-30 MB |

Every pull request repeats this test. It fails if memory grows from one opening to the next.

The text in images is read by a separate process that lasts a second or two. For a 2560 × 1440 screenshot it takes 130 to 190 MB, and gives everything back when it ends.

In a separate test, with the same history and the same use, [Maccy](https://github.com/p0deje/Maccy) 2.8.0 takes 61 MB before it is opened and 80 MB after, Copylatch 15 MB and 35 MB. See [how they were compared, and when Maccy is the better choice](docs/comparison.md).

## Features

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/panel-dark.png">
  <img src="docs/images/panel-light.png" width="746" alt="The Copylatch panel, with the preview of a copied image next to it">
</picture>

- **Where it came from.** App, date, number of copies and, when the browser provides it, the website.
- **Quick filters.** Text, images, links and files, or type `app:safari` and `type:image` in the search.
- **Search by day.** The calendar at the end of the search has a menu with today, yesterday, the last 7 and the last 30 days. You can also type a date, such as `date:24/12`, and add words to it.
- **Search** that ignores case and accents, and marks the words it finds.
- **Names.** Call a clip "IBAN" or "Office address" with ⌘R, and the list shows that in place of its first words. The search finds both, and what you paste stays the same.
- **Images** grow when you point at them, and can be dragged into other apps or saved as files.
- **Fix it first.** ⌘E opens a text or a link in a small window. Correct it, then paste it or save it in place of the old one.
- **Text in images.** The search finds a screenshot by the text in it, and you can copy that text. macOS reads it on your Mac, and you can turn this off.
- **Several clips at once.** Choose them with ⌘-click, ⇧-click or ⇧↑ ⇧↓, then click one of them to paste them together, in the order you chose them. Texts and links go one under the other, images and files as files copied together in Finder. The two sorts do not mix.
- **Or one by one.** Choose them and press ⌥↩: each ⌘V pastes the next one, so you can fill in a form without going back to the panel. Here texts, images and files do mix. A number next to the menu bar icon says how many are left.
- **Colors.** A copied color code, such as `#FF8800`, shows its color in the list, and larger in the preview.
- **Share** a clip with AirDrop, Messages, Mail and the other apps in the share menu of macOS: right-click it and choose **Share…**
- **A panel that fits.** Drag it by any empty spot to move it, or by an edge to resize it, and it opens that way from then on. A button takes it back to its usual place and size.
- **Pinned clips** stay at the top, in the order you like: drag them up or down.
- **Limits by time and space.** You choose how many days to keep text, images and files, each on its own, and one maximum size for all of them. Pinned clips never expire.
- **Pause.** For the next copy only, for 15 minutes, for an hour, until tomorrow morning or until you resume. Unless you chose the last one, it starts saving again by itself.
- **No permissions.** Choosing a clip copies it, with or without formatting, and you paste it. It can also paste by itself, if you turn that on.
- **Quiet.** The menu bar icon blinks when something is saved, or when you choose a clip. If something cannot be saved it turns into a warning, and its menu says what. Sound and notifications are there, off by default. If you like sounds, choose one from a menu of nine, all short. Pasting several clips one by one, another sound tells you that you have reached the last.
- **Updates.** Once a day it looks for a new version and offers it: install, skip or decide later. You can also check by hand, or turn the daily check off.
- **VoiceOver.** The arrows read each clip, a search says how many there are, and every row offers what can be done with it.
- **Ten languages:** English, Italian, German, Spanish, French, Brazilian Portuguese, Dutch, Polish, Japanese and simplified Chinese. Copylatch follows your Mac, or you choose one in the settings.
- **Settings that move.** Export them to a file and import them again, on this Mac or another one.
- **Your look.** Light, dark or like the Mac, with the color, the lines per clip and the text size you prefer. The settings show a sample while you choose.

## Install

Copylatch needs macOS 14 or later, on Apple Silicon or Intel.

1. Download the `.dmg` from the [latest release](https://github.com/Antka5/Copylatch/releases/latest), open it and drag Copylatch onto Applications.
2. Open Copylatch from Applications. The app is not notarized by Apple yet, so macOS blocks it the first time: go to **System Settings → Privacy & Security** and choose **Open Anyway**.

That is all. Press ⇧⌘C, choose a clip, paste it with ⌘V.

From version 0.6.0 you can check that a download was made by GitHub from this code, with the [GitHub CLI](https://cli.github.com): `gh attestation verify Copylatch-0.6.0.dmg --repo Antka5/Copylatch`.

### Pasting without ⌘V

Copylatch can press ⌘V for you: turn on **Paste into the active app** in the settings and press **Allow…**. macOS has no small permission for this, so it warns that the app could control your whole Mac. Copylatch only uses it to press ⌘V.

The button opens the right page of System Settings: **System & App Protection Override** since macOS 27.3, **Accessibility** on older versions. If Copylatch is not in the list, press **+** and choose it. macOS may then let you choose which apps it can control: pick the ones you paste into.

### Uninstall

Open the settings, go to **About** and press **Uninstall Copylatch…**. It moves to the Trash, no longer opens at login and gives up its permission to paste. You choose whether to delete the history and the settings too: what you keep is there if you install it again.

If you drag Copylatch to the Trash yourself, both stay in `~/Library/Application Support/Copylatch`.

## Shortcuts

| Keys | Action |
| --- | --- |
| ⇧⌘C | Open or close Copylatch. You can change it in the settings |
| ⇧⌘C, C, C… | As with ⌘Tab: keep ⇧⌘ down and press C again to go back one copy at a time, then let go to choose. ⎋ closes without choosing |
| ↑ ↓ | Move |
| ↩ | Copy, or paste if you turned that on. With nothing selected, it uses the first clip |
| ⇧↩ | The same, as plain text |
| ⌘-click | Choose one more clip, or take it back |
| ⇧-click | With some chosen, add all those up to there. With none, the same as ⇧↩ |
| ⇧↑ ⇧↓ | Choose one more clip above or below, or go back |
| ⌥↩ | Paste the chosen clips one by one: each ⌘V gives the next. With ⇧ too, as plain text |
| ⌘C | Copy without pasting |
| ⌘1 … ⌘9 | Choose one of the first nine clips |
| ⇥ | Next filter |
| ⌘E | Edit a text or a link. In its window, ⌘↩ pastes it and ⌘S saves it |
| ⌘P | Pin or unpin, also several clips |
| ⌘R | Rename. Return keeps the name, Escape does not, and an empty one brings the title back |
| ⌥⌘↑ ⌥⌘↓ | Move a pinned clip up or down |
| ⌘S | Save the image |
| ⌘O | Open the link or the source page |
| ⌫ or ⌘⌫ | Delete the selected clip or clips. With text in the search, ⌫ always deletes the text, and so does ⌘⌫ while you type |
| ⌘Z | Undo the last deletion, also several times, until the panel closes |
| ⌃↩ | Open the menu of the clip, as a right click does |
| ⌘, | Settings |

The bottom of the panel shows the most useful ones at each moment, and the right-click menu of a clip shows the keys of its actions.

The gear in the panel opens a menu to check for updates, change the settings, quit Copylatch or stop pasting one by one. Right-click the menu bar icon to do the same, pause Copylatch or clear the history.

## Privacy

- Your clips never leave your Mac, unless you share one yourself, and the text in images is read there too. The only connection Copylatch makes is to GitHub, once a day, to look for a new version. It sends nothing about you or your clips, and you can turn it off in the settings.
- Content that password managers mark as confidential is never read or saved. Some password managers are also ignored by name, and you can add any app to that list.
- Access keys, tokens and card numbers appear as dots. They stay only in memory, never in the history, and go away after 10 minutes, unless you keep or pin them. Copylatch knows the most common kinds, not every one: a simple password looks like any other word. You can turn this off in the settings.
- The history is in `~/Library/Application Support/Copylatch`, in a folder only your user can open. It is **not encrypted**: anyone with access to your account can read it.
- Deleted clips are overwritten in the history file, not just marked as deleted, as soon as the panel closes.

## Build

You need [Rust](https://rustup.rs) and the Xcode Command Line Tools (`xcode-select --install`).

```bash
git clone https://github.com/Antka5/Copylatch.git
cd Copylatch
./scripts/bundle.sh
open dist/Copylatch.app
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for how the code is organized and tested, and [SECURITY.md](SECURITY.md) to report a security problem in private.

## Thanks

[Maccy](https://github.com/p0deje/Maccy) is the clipboard manager that inspired this one, and the requests of its users shaped the roadmap. Copylatch does not share code with it.

## License

[MIT](LICENSE). The licenses of the code of others inside the app are in `Copylatch.app/Contents/Resources/Licenses.txt`.
