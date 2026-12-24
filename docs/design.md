# Design

## Why another clipboard manager

Clipboard managers run all day, so memory matters more than usual. [Maccy](https://github.com/p0deje/Maccy), which inspired this project, loads its whole history when it starts and can keep decoded images around. Its users have reported high memory use for years ([#384](https://github.com/p0deje/Maccy/issues/384), [#1240](https://github.com/p0deje/Maccy/issues/1240)). Version 2.8.0 improved this for many of them.

A decoded 2560 × 1440 image takes about 14 MB, whatever the size of the file. That is why the design matters more than the language.

## Decisions

**Rust with AppKit, through [`objc2`](https://github.com/madsmtm/objc2).** The interface uses the system's own controls, already loaded by macOS. A web view would add whole processes, and a custom renderer would lose the native look. The price is that AppKit code is wordier than in Swift.

**SQLite is the only copy of the history.** The list keeps an identifier per clip and nothing else. Titles, icons and thumbnails are read when a row appears. `secure_delete` overwrites removed data and incremental vacuum returns the space to the disk.

**Several things copied together are one clip.** Some apps put many items on the pasteboard, each with its own text or picture. All of them are stored, searched, compared and pasted back. The list and the preview show the first picture.

**Work on images happens once, when they are copied.** A background thread converts TIFF to PNG and makes a 128-pixel thumbnail. The original is read again only to paste, save or preview it.

**Previews go through PNG.** An image is decoded with just the pixels its preview has on the screen, then encoded as PNG and given to AppKit. The detour costs up to 40 ms on an M3 and is there for a reason: when an image holds plain pixels, Core Graphics caches a copy of them that outlives the image, about 3 MB for each preview.

**A picture grows only under the mouse.** The preview follows the selection, and a large one next to every picture would cover what is behind it, also for someone who is only going down the list with the arrows. Pointing at a row, or at the small picture, makes it grow. After a key the mouse counts again only once it moves: the list may have scrolled under it. The picture is decoded once, at its final size, and the window takes a step every time the screen is redrawn, with the facts and the buttons attached to its edges. With Reduce Motion there are no steps.

**A screenshot copied as a file is a picture.** Tools like CleanShot X copy a temporary file together with its contents. Copylatch lists that copy as an image and pastes both, or only the picture once the file is gone. Finder adds just the icon of a file, so images copied there are listed as files. Copylatch never opens the file to look inside: on the desktop and in other protected folders, macOS would ask the user for permission.

**Windows are temporary.** Panel, preview and settings are created when they open and released when they close, then SQLite and `malloc` are asked to give memory back. Opening the panel takes about 30 ms.

**The panel opens where it was left, on any screen.** AppKit does the dragging: the app only looks at the window once the mouse button is up. It keeps the top left corner as a fraction of the screen, because the panel opens on the screen in use and a longer list moves the bottom. Width and height are kept one by one, so a panel made wider still grows with the list. A click that slips by a few points does not count, and a panel left partly outside the screen comes back in.

**Nothing is selected until the user chooses.** The panel opens with the list alone, because nobody has asked for a preview yet. Pointing at a clip, an arrow or a search selects one. Return and ⌘C do not wait for that and use the clip at the top, so the shortcut followed by Return still gives the last copy, or the first pinned clip. Whatever changes a clip does wait.

**Several clips are chosen in an order.** The panel keeps their identifiers in the order they were chosen, and each row shows its number. While there are some, the mouse only looks: it no longer moves the selection, or going from one clip to the next would lose the others. A plain click still uses just the clip under it. A search or a filter starts over, so that nothing out of sight is ever pasted or deleted.

**Several clips are pasted as one copy.** The pasteboard is written once, so ⌘V works as always and no permission is needed. Texts and links become one text, a line under the other, without formatting: every app would join styles in its own way. Images and files become files, as Finder copies them, because most apps take only the first of many pictures. Texts and files together are refused, and the preview says why: most apps would take one of the two sorts, and what is missing would go unnoticed. Images are written to temporary files one at a time, and those stay for as long as they are on the pasteboard. All together, clips have the limit that a single copy has, 100 MB. They do not become a new clip: they are already in the history, and like any clip that is used they move to the top.

**One by one, each clip is a promise.** macOS tells nobody that something was pasted, and watching the keyboard for ⌘V takes a permission. So the clip whose turn it is goes on the pasteboard with the list of its types and no contents. The app where it is pasted asks for them, Copylatch reads them from the history at that moment, and a moment later the next clip takes their place. Pictures and files can be in the middle of texts, because each one is a copy of its own.

- **Who asks may only be looking.** Some apps read the pasteboard when they come to the front, and some when a menu opens. Without a permission macOS says when a key was last pressed, not which one, and whether ⌘ is down. That is enough: a key with ⌘ or a click in a menu, just before the question, is a paste. In a password field macOS keeps the times to itself, and ⌘ alone decides. Anything else is a look, and the same clip is promised again: macOS keeps the answer, so nobody would ask a second time. The price is that a paste chosen in a menu with the keyboard counts as a look, and that clip comes again.
- **Each ⌘V gives one clip, whole.** Browsers take the same text in two forms, so the next clip waits a tenth of a second. Longer than that, and whoever pastes quickly would get the same one twice, so this timer is one that macOS does not put off to save energy. An app that needs more time asks for the rest when the next one is already there: with nothing pressed in between, it still gets the one it was pasting.
- **A busy app does it later.** One can press ⌘V three times while a slow page is still doing the first. The other two come when nothing has just been pressed, like the late questions above. macOS also counts the keys and the changes of ⌘, so Copylatch knows how many pastes are still due.
- **It is slow to read, too.** If the next clip comes before Chrome is done with one, Chrome starts again and takes the next instead. So an app that is behind gets more than a tenth of a second: half of what its last paste took, up to a quarter. Safari gives a page only what was there when it got the keys. If another clip has come since then it pastes nothing, and that clip waits for the next ⌘V. None is skipped.
- **Clipboard managers read all that is copied.** A [marker](http://nspasteboard.org) says that these contents are there only for a moment, and they leave them alone. One that ignores it asks again at every new promise: after three the clip stays there as it is, and ⌘V goes on pasting that one.
- **They stay on this Mac.** With Universal Clipboard another device could ask for them too, and that is not a paste.
- **It never leaves an empty pasteboard behind.** The last clip stays there. So does the one whose turn it was, if the user stops halfway from the menu bar icon or quits Copylatch. A new copy, or another clip from the panel, ends it too.

**Deleting several clips takes two presses.** There is no undo, and with ⇧↓ held down it is easy to choose more than one can see. The first ⌘⌫ asks in the preview, the second deletes. A key that repeats does not count, and anything else is a no. One clip still goes at once.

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
