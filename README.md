<div align="center">
  <img src="assets/icon.png" width="112" alt="">
  <h1>Copylatch</h1>
  <p><b>Your clipboard history, on the disk and not in memory.</b><br>A thousand copies stay light, and a screenshot is found by the words in it.</p>
  <p><a href="https://github.com/Antka5/Copylatch/releases/latest"><b>Download</b></a> · Free · macOS 14 or later · <a href="README.it.md">Italiano</a></p>
</div>

<p align="center">
  <img src="docs/images/demo.gif" width="800" alt="Typing “platform” in Copylatch finds a picture of a train ticket, which is pasted into a note. Then three clips are chosen together and pasted one by one into a form">
</p>

Press ⇧⌘C, find what you copied, paste it.

- **Light.** With 999 clips, 100 of them images, version 0.6.0 took 28 MB after normal use, and [Maccy](https://github.com/p0deje/Maccy) 2.8.0 took 76. A long history hardly changes that: with the panel closed again, 1,000 texts and 100,000 differ by about 1 MB. [How they were measured, and when Maccy is the better choice](docs/comparison.md).
- **Finds screenshots by the words in them.** macOS reads them, on your Mac.
- **Pastes one by one.** Choose several clips and press ⌥↩: each ⌘V gives the next, so you can fill in a form without going back to the list.
- **Asks for no permission**, unless you want it to press ⌘V for you.
- **Private.** No account, no statistics. Passwords are left out when the app or the browser lets Copylatch recognize them, [which is not always](#privacy). The history is not encrypted.
- **Native.** Rust and AppKit, no web view. Ten languages, and VoiceOver.

> [!NOTE]
> **macOS blocks Copylatch the first time you open it**, because it is not notarized by Apple. That takes a paid membership, which this free project does not have. [How to open it](#install).

[All the features](docs/features.md) · [Shortcuts](#shortcuts) · [Roadmap](docs/roadmap.md) · [How it is built](docs/design.md)

## Install

Copylatch needs macOS 14 or later, on Apple Silicon or Intel.

1. Download the `.dmg` from the [latest release](https://github.com/Antka5/Copylatch/releases/latest), open it and drag Copylatch onto Applications.
2. Open Copylatch from Applications. macOS says that it cannot verify it: close the message, without moving the app to the Trash.
3. Go to **System Settings → Privacy & Security**, scroll down to Security and press **Open Anyway** next to Copylatch. It takes the password of an administrator, and you do it only once.

The warning is there to protect you, so go on only if you trust where the app comes from. You can read the code, or [build it yourself](#build). From version 0.6.0 you can also check that GitHub made your download from this code, with the [GitHub CLI](https://cli.github.com): `gh attestation verify Copylatch-0.6.0.dmg --repo Antka5/Copylatch`.

The first time, the panel opens under the icon in the menu bar. Copy something, press ⇧⌘C, choose it and paste it with ⌘V.

**Coming from Maccy?** Import its history, with dates, pinned clips, names and images: the button is in the empty panel and in **Settings → History**. macOS may ask whether Copylatch can read the data of Maccy, which keeps its own history.

Up to version 0.3.0 it was called ClipStack. To move from one of those, quit ClipStack, delete it from Applications and install Copylatch: your history and settings stay.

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
| ⌘N | Write a new text. In its window, ⌘↩ or ⌘S saves and pins it |
| ⌘P | Pin or unpin, also several clips |
| ⌘R | Rename. Return keeps the name, Escape does not, and an empty one brings the title back |
| ⌥⌘↑ ⌥⌘↓ | Move a pinned clip up or down |
| ← | On a pinned clip, fold the pinned ones under their title. → or ↩ there shows them again |
| ⌘S | Save the image |
| ⌘O | Open the link or the source page |
| ⌫ or ⌘⌫ | Delete the selected clip or clips. With text in the search, ⌫ always deletes the text, and so does ⌘⌫ while you type |
| ⌘Z | Undo the last deletion, also several times, until the panel closes |
| ⌃↩ | Open the menu of the clip, as a right click does |
| ⌘, | Settings |

The bottom of the panel shows the most useful ones at each moment, and the right-click menu of a clip shows the keys of its actions.

The gear in the panel opens a menu to write a new text, check for updates, change the settings, quit Copylatch or stop pasting one by one. Right-click the menu bar icon to do the same, pause Copylatch or clear the history.

## Privacy

- Copylatch never sends your clips anywhere, unless you share one yourself, and the text in images is read on your Mac too. The only connection Copylatch makes is to GitHub, once a day, to look for a new version. It sends nothing about you or your clips, and you can turn it off in the settings.
- Content that an app marks as confidential, as password managers do, is never read or saved. Some password managers are also ignored by name, and you can add any app to that list.
- The browser extensions of password managers cannot mark what they copy. In Chrome and similar browsers, Copylatch leaves out what the browser says was copied in the window of the 1Password, Bitwarden, LastPass, Dashlane, Proton Pass, NordPass, KeePassXC or Enpass extension. **A password copied from an extension in Safari or Firefox, or from what an extension shows inside a page, is saved like any other text**: copy it from the app of your password manager, or pause Copylatch for the next copy.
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

## How it is made

Copylatch is made by two people with a lot of help from Claude, the AI by Anthropic, which signs almost every change as co-author.

The tests drive the real app. They copy, open the panel, press its keys and look at what gets pasted, on a pasteboard and with a history of their own. Others open every window in all ten languages to find texts that do not fit, and measure the memory with a thousand clips. They run on every pull request, and [you can run them too](CONTRIBUTING.md#checks).

## Thanks

[Maccy](https://github.com/p0deje/Maccy) is the clipboard manager that inspired this one, and the requests of its users shaped the roadmap. Copylatch does not share code with it.

## License

[MIT](LICENSE). The licenses of the code of others inside the app are in `Copylatch.app/Contents/Resources/Licenses.txt`.
