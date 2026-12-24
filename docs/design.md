# Design

## Why another clipboard manager

Clipboard managers run all day, so memory matters more than usual. [Maccy](https://github.com/p0deje/Maccy), which inspired this project, loads its whole history when it starts and can keep decoded images around. Its users have reported high memory use for years ([#384](https://github.com/p0deje/Maccy/issues/384), [#1240](https://github.com/p0deje/Maccy/issues/1240)). Version 2.8.0 improved this for many of them.

A decoded 2560 × 1440 image takes about 14 MB, whatever the size of the file. That is why the design matters more than the language.

## Decisions

**Rust with AppKit, through [`objc2`](https://github.com/madsmtm/objc2).** The interface uses the system's own controls, already loaded by macOS. A web view would add whole processes, and a custom renderer would lose the native look. The price is that AppKit code is wordier than in Swift.

**SQLite is the only copy of the history.** The list keeps an identifier per clip and nothing else. Titles, icons and thumbnails are read when a row appears. `secure_delete` overwrites removed data and incremental vacuum returns the space to the disk.

**The history is upgraded where it is.** Each version of it adds a step to the one before, and the missing steps run together when the app opens: either all of them are done, or nothing has changed. They only add things that older versions of the app do not look at, so one can go back to them and lose nothing. The name of a clip has columns of its own for this reason, and because the text for the search is written again when the contents change.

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

**A day is something you type.** The menu of the magnifying glass writes `date:yesterday` in the search instead of keeping a filter of its own, so one can see it, change it, add words to it and clear it with Escape. The words work in every language, and day and month follow the region of the Mac: 24/12 or 12/24. SQLite turns times into days, in the time zone of the Mac. A clip belongs to the day it was first copied and to the last one it was used, the only two it remembers.

**A text is changed in a window of its own.** The panel goes away as soon as it loses the keyboard, and whoever is fixing a text may have to look something up meanwhile. The window opens where the panel was and, like the panel, leaves the app in use active, so the text is pasted there. It only holds plain text: after a change, nobody could tell which words should still be bold. Pasting a changed text adds a clip, as copying it would, and leaves the old one alone. Saving changes the clip itself, which keeps its place, its pin and where it came from. Changes are thrown away only after asking, inside the window: a dialog would activate Copylatch.

**Several clips are chosen in an order.** The panel keeps their identifiers in the order they were chosen, and each row shows its number. While there are some, the mouse only looks: it no longer moves the selection, or going from one clip to the next would lose the others. A plain click still uses just the clip under it. A search or a filter starts over, so that nothing out of sight is ever pasted or deleted.

**Several clips are pasted as one copy.** The pasteboard is written once, so ⌘V works as always and no permission is needed. Texts and links become one text, a line under the other, without formatting: every app would join styles in its own way. Images and files become files, as Finder copies them, because most apps take only the first of many pictures. Texts and files together are refused, and the preview says why: most apps would take one of the two sorts, and what is missing would go unnoticed. Images are written to temporary files one at a time, and those stay for as long as they are on the pasteboard. All together, clips have the limit that a single copy has, 100 MB. They do not become a new clip: they are already in the history, and like any clip that is used they move to the top.

**Deleting several clips takes two presses.** There is no undo, and with ⇧↓ held down it is easy to choose more than one can see. The first ⌘⌫ asks in the preview, the second deletes. A key that repeats does not count, and anything else is a no. One clip still goes at once.

**The selected row is a colored layer, not a drawing.** macOS draws a view with the GPU when it has more than 384 × 384 pixels, and what that takes counts as memory of the app. With the panel half as wide as a laptop screen, drawing the selection meant 107 MB while it was open instead of 37. Texts count too, with the room macOS leaves around them, so in a very wide panel they stop before the end of the row.

**A name is written where it will be read.** The field is in the list, over the title, as in the Finder. In place of the search it looked like a search, far from its clip. In the preview it would need the keyboard, and the panel closes when another window takes it. Here the keyboard never leaves the panel, so the app in use stays active and input methods work as they do in the search. Meanwhile the list stands still, and what is copied shows up right after. Every way out keeps the name, also closing the panel, except Escape. A name does not keep a clip from expiring: that is what pins are for.

**The buttons in the footer fade as a whole.** Under the mouse, the background is the color of a layer, as in the list, and the button goes from a little transparent to opaque. AppKit cannot fade the color of an icon, and this way icon and background arrive together. With **Reduce Motion** they change at once. A press is read from the cell of the button, because it is the only part that AppKit tells when the mouse slides off the button and back.

**Checking twice a second.** macOS does not notify apps about new copies, so the change counter is read every half second, with some tolerance to save energy. It is also read when another app comes to the front: that way a copy made just before switching is credited to the right app. Apps empty the pasteboard and then fill it, and only the first step changes the counter: while it is empty, the copy counts as not finished and is looked at again.

**A pause is a setting with an end.** The time when it ends is saved with the settings, so a restart or an update does not cut it short, and the timer that looks for new copies also looks at it. Until then the count of the pasteboard is left alone. When the pause ends, by itself or by hand, the count of that moment becomes the last one seen: what was copied in the meantime never gets in.

**The next copy is the next thing the user copies.** A pause can also last for one copy, such as a code or a private address. A password or something from an ignored app is a copy too, although it would have stayed out anyway: whoever asked is counting copies, not what Copylatch does with them. Choosing a clip from the panel is not, and neither is what programs do by themselves: emptying the pasteboard, also with an empty text, or using it for a moment, which they mark. Like the others, this pause lasts through a restart: a copy missing from the history is a smaller mistake than a secret in it.

**The permission to paste is granted in System Settings.** Since macOS 27.3 `AXIsProcessTrustedWithOptions` shows no dialog for most apps and does not add them to the list, so the button opens the page itself. Apple [renamed that page](https://support.apple.com/en-us/149699), which is why the interface never names it. Launched from a terminal, Copylatch inherits the terminal's permission: to test this, open the bundle from Finder.

**Updates are checked by signature, not by where they come from.** The app asks GitHub for the latest release, downloads the zip and accepts it only if it is signed with the same certificate as the running copy, has the announced version and is intact. Then it moves the old bundle away, puts the new one in its place and restarts. `curl`, `ditto`, `codesign` and `plutil`, all part of macOS, do the work in short separate processes, because the networking frameworks would stay in the app's memory for good. The daily check never takes the keyboard: someone may be typing, and Return would install the update.

**Uninstalling deletes data last.** History and settings go only once the app is in the Trash, because until then something can still fail and nothing should be lost for that. The permission to paste goes first: a few seconds after an app is in the Trash, macOS no longer knows which one `tccutil` is talking about. When the app cannot move itself, as from a disk image or in a folder of another user, it says so before asking anything. History and settings are in the same file, so keeping only one means deleting the other from inside it. Return does not confirm, because the history cannot be recovered.

**Some things keep the old name.** The app was called ClipStack up to 0.3.0. The bundle identifier and the certificate stay the same, because installed copies only accept updates that match both, and macOS ties the permission to paste and the preferences to the identifier. Copies up to 0.3.0 do not update by themselves any more: they only take files from the old address of the repository. The folder of the history takes the new name the first time Copylatch opens.

**Sounds are generated, not recorded.** `scripts/make-sounds.py` builds them from scratch, so there are no licenses to track and anyone can change them. They are short files inside the binary, about 280 KB in all, and only the last one played stays in memory.

**Languages are part of the code, and macOS keeps the choice.** Each language is a constant with the same fields, so a missing text is a compile error and no file is read at launch. The choice is saved as `AppleLanguages` in the preferences of the app, where System Settings puts the language of a single app: the two always agree, and from the next launch dates and the system's own dialogs follow too. The texts of Copylatch change right away, because its windows are built every time they open.

**An imported file changes only what it says.** The file holds the same pairs of names and values that are kept next to the history, plus the language and opening at login, which macOS keeps for the app. When something is missing, unknown or damaged, that setting stays as it is, so files from older and newer versions work too. Limits and shortcuts are taken only if the settings window could have chosen them: a limit of two days, which is in no menu, would delete clips while the window shows something else, and a shortcut without modifiers would stop a letter from being typed. The last check for updates, the skipped version and a pause stay out, because they are about one copy of the app.

**Private content is recognized before reading it.** The list of types is checked for the [nspasteboard.org](http://nspasteboard.org) markers first. If one is there, the data is never requested. Some apps add the marker a moment after the contents, so the list is checked again after reading, before anything is stored.

**A panel that never activates the app.** The app you were using stays active, so ⌘V goes to the right place after you choose a clip.

## Where the website comes from

Chromium browsers write the page address on the pasteboard as `org.chromium.source-url`. Without it, Copylatch uses the address of the picture, from `public.url` or from the copied HTML. Not every browser provides one of these.
