# Design

## Why another clipboard manager

Clipboard managers run all day, so memory matters more than usual. [Maccy](https://github.com/p0deje/Maccy), which inspired this project, loads its whole history when it starts and can keep decoded images around. Its users have reported high memory use for years ([#384](https://github.com/p0deje/Maccy/issues/384), [#1240](https://github.com/p0deje/Maccy/issues/1240)). Version 2.8.0 improved this for many of them.

A decoded 2560 × 1440 image takes about 14 MB, whatever the size of the file. That is why the design matters more than the language.

## Decisions

**Rust with AppKit, through [`objc2`](https://github.com/madsmtm/objc2).** The interface uses the system's own controls, already loaded by macOS. A web view would add whole processes, and a custom renderer would lose the native look. The price is that AppKit code is wordier than in Swift.

**SQLite is the only copy of the history.** The list keeps an identifier per clip and nothing else. Titles, icons and thumbnails are read when a row appears. `secure_delete` overwrites removed data and incremental vacuum returns the space to the disk.

**Several things copied together are one clip.** Some apps put many items on the pasteboard, each with its own text or picture. All of them are stored, searched, compared and pasted back. The list and the preview show the first picture.

**Work on images happens once, when they are copied.** A background thread converts TIFF to PNG and makes a 128-pixel thumbnail. The original is read again only to paste, save or preview it.

**The text in images is read by another process.** Vision, the text recognition of macOS, takes more than 100 MB and does not give them all back. So the app calls its own program with a hidden argument, sends it one image and gets the text: when that process ends, all its memory is free again. For a 2560 × 1440 screenshot that is one to three seconds and 130 to 190 MB on an M3 Pro, while the app grows by 0.2 MB. With the same work inside the app, it went from 15 to 133 MB, and stayed at 70.

- The app never asks for Vision and is not linked to it. macOS may load its code all the same, as a part of AppKit, but that is shared by all apps and takes nothing: what weighs is reading.
- The image goes through a pipe and is never in a file. The pipe stays open while the text is read, so the process also ends when the app quits or is killed.
- One image at a time, in the background: slow cores, and everything else goes first.
- The first reading ever takes about half a minute, because macOS prepares the model. Nothing waits for it, and it is stopped only after ten minutes. A new build of Copylatch does not repeat it. An update of macOS should, because the prepared model is in a folder named after the build of macOS.

**An image is read in pieces.** Vision makes a large picture smaller before it looks for text. On a 2560 × 1440 screen with letters 13 pixels tall it found between none and 83% of the words, depending on the layout. In pieces of at most 1000 pixels it finds almost all of them. The pieces overlap, and `reading.rs` joins the lines cut between two of them. The whole picture is read too, for texts larger than a piece.

**The history knows what was read.** There is no queue to save: a table keeps the text of each image, empty when there is none, and an image without a row there is still to be read. That is how the images already in the history get their turn, from the newest, and how a restart goes on from where it was. They are read one at a time, a few seconds apart, only when nobody has touched the Mac for a minute and Low Power Mode is off. An image that cannot be read is tried three times. The table is separate from the one for the search, which is written again when a clip is copied again, and older versions of the app do not look at it.

**Previews go through PNG.** An image is decoded with just the pixels its preview has on the screen, then encoded as PNG and given to AppKit. The detour costs up to 40 ms on an M3 and is there for a reason: when an image holds plain pixels, Core Graphics caches a copy of them that outlives the image, about 3 MB for each preview.

**A picture grows only under the mouse.** The preview follows the selection, and a large one next to every picture would cover what is behind it, also for someone who is only going down the list with the arrows. Pointing at a row, or at the small picture, makes it grow. After a key the mouse counts again only once it moves: the list may have scrolled under it. The picture is decoded once, at its final size, and the window takes a step every time the screen is redrawn, with the facts and the buttons attached to its edges. With Reduce Motion there are no steps.

**A screenshot copied as a file is a picture.** Tools like CleanShot X copy a temporary file together with its contents. Copylatch lists that copy as an image and pastes both, or only the picture once the file is gone. Finder adds just the icon of a file, so images copied there are listed as files. Copylatch never opens the file to look inside: on the desktop and in other protected folders, macOS would ask the user for permission.

**Windows are temporary.** Panel, preview and settings are created when they open and released when they close, then SQLite and `malloc` are asked to give memory back. Opening the panel takes about 30 ms.

**The panel opens where it was left, on any screen.** AppKit does the dragging: the app only looks at the window once the mouse button is up. It keeps the top left corner as a fraction of the screen, because the panel opens on the screen in use and a longer list moves the bottom. Width and height are kept one by one, so a panel made wider still grows with the list. A click that slips by a few points does not count, and a panel left partly outside the screen comes back in.

**Nothing is selected until the user chooses.** The panel opens with the list alone, because nobody has asked for a preview yet. Pointing at a clip, an arrow or a search selects one. Return and ⌘C do not wait for that and use the clip at the top, so the shortcut followed by Return still gives the last copy, or the first pinned clip. Whatever changes a clip does wait.

**The selected row is a colored layer, not a drawing.** macOS draws a view with the GPU when it has more than 384 × 384 pixels, and what that takes counts as memory of the app. With the panel half as wide as a laptop screen, drawing the selection meant 107 MB while it was open instead of 37. Texts count too, with the room macOS leaves around them, so in a very wide panel they stop before the end of the row.

**The buttons in the footer fade as a whole.** Under the mouse, the background is the color of a layer, as in the list, and the button goes from a little transparent to opaque. AppKit cannot fade the color of an icon, and this way icon and background arrive together. With **Reduce Motion** they change at once. A press is read from the cell of the button, because it is the only part that AppKit tells when the mouse slides off the button and back.

**Checking twice a second.** macOS does not notify apps about new copies, so the change counter is read every half second, with some tolerance to save energy. It is also read when another app comes to the front: that way a copy made just before switching is credited to the right app. Apps empty the pasteboard and then fill it, and only the first step changes the counter: while it is empty, the copy counts as not finished and is looked at again.

**The permission to paste is granted in System Settings.** Since macOS 27.3 `AXIsProcessTrustedWithOptions` shows no dialog for most apps and does not add them to the list, so the button opens the page itself. Apple [renamed that page](https://support.apple.com/en-us/149699), which is why the interface never names it. Launched from a terminal, Copylatch inherits the terminal's permission: to test this, open the bundle from Finder.

**Updates are checked by signature, not by where they come from.** The app asks GitHub for the latest release, downloads the zip and accepts it only if it is signed with the same certificate as the running copy, has the announced version and is intact. Then it moves the old bundle away, puts the new one in its place and restarts. `curl`, `ditto`, `codesign` and `plutil`, all part of macOS, do the work in short separate processes, because the networking frameworks would stay in the app's memory for good. The daily check never takes the keyboard: someone may be typing, and Return would install the update.

**Some things keep the old name.** The app was called ClipStack up to 0.3.0. The bundle identifier and the certificate stay the same, because installed copies only accept updates that match both, and macOS ties the permission to paste and the preferences to the identifier. Copies up to 0.3.0 do not update by themselves any more: they only take files from the old address of the repository. The folder of the history takes the new name the first time Copylatch opens.

**Sounds are generated, not recorded.** `scripts/make-sounds.py` builds them from scratch, so there are no licenses to track and anyone can change them. They are short files inside the binary, about 280 KB in all, and only the last one played stays in memory.

**Languages are part of the code, and macOS keeps the choice.** Each language is a constant with the same fields, so a missing text is a compile error and no file is read at launch. The choice is saved as `AppleLanguages` in the preferences of the app, where System Settings puts the language of a single app: the two always agree, and from the next launch dates and the system's own dialogs follow too. The texts of Copylatch change right away, because its windows are built every time they open.

**Private content is recognized before reading it.** The list of types is checked for the [nspasteboard.org](http://nspasteboard.org) markers first. If one is there, the data is never requested. Some apps add the marker a moment after the contents, so the list is checked again after reading, before anything is stored.

**A panel that never activates the app.** The app you were using stays active, so ⌘V goes to the right place after you choose a clip.

## Where the website comes from

Chromium browsers write the page address on the pasteboard as `org.chromium.source-url`. Without it, Copylatch uses the address of the picture, from `public.url` or from the copied HTML. Not every browser provides one of these.
