# Changelog

## 0.9.0

- The panel opens faster, and searches take less time.
- You can keep moving with the arrows while the preview of a picture loads.
- A key you have shown is hidden as soon as you select another clip.
- The menu of the pause button stays in sight with a second screen.

### Details

**Speed**

- Opening and closing the panel takes about 30% less work.
- With 20,000 clips the list is read about six times faster.
- While a picture loads, the preview can show the small one of the list.
- Large pictures take less memory while their preview is made.
- New copies usually leave a long text in the preview where you were reading.

**Fixes**

- A key that was shown stayed readable for as long as you went on typing, and for a moment with the arrows or the mouse.
- A picture that macOS could not decode could close the app.
- When clips are recovered from a damaged history, more of the damaged ones are left out.

## 0.8.1

- The bottom of the panel says what has just happened, what ⌘Z can still undo, and only the keys that do something.
- When a pinned clip goes under the folded title, the panel says so, and ⌘Z brings it back.
- When something cannot be saved, cleared or imported, Copylatch says so, and what to do.

### Details

- After a deletion the panel says how many clips it was.
- A pin, a name or a new order that the disk refuses is no longer lost in silence.
- The minutes left of a hidden key are right also while the panel stays open.
- An update that waits for a text you are writing says so.

## 0.8.0

- Coming from Maccy? Import its history, with dates, pinned clips, names and images.

### Details

- The button is in the empty panel and in **Settings → History**, only if Maccy is on the Mac.
- What Copylatch would not save stays out: passwords, keys and card numbers, ignored apps, and clips too old or too large. A message says how many.
- Maccy keeps its own history, and importing twice adds nothing.

## 0.7.0

- Copied keys, tokens and card numbers show as dots, are never written in the history, and go away after ten minutes.
- Write your own texts with ⌘N, give them a name, and find them among the pinned clips.
- Fold the pinned clips with a click on their title, or with ←, so recent copies come first.

### Details

**Keys and card numbers**

- **Show** in the preview shows one of them until you move on. **Keep**, or ⌘P, makes it an ordinary clip.
- Using one starts its ten minutes again. They all go when you quit or clear the history.
- When you paste one, it is marked like a password, so it does not go to your other devices.
- Only the most common kinds are known, and a simple password is not one of them. You can turn this off in **Settings → Privacy**.

**Your own texts**

- **New Text** is in the menu of the icon and in the one of the gear too. ⌘↩ or ⌘S saves and pins it.
- A text that is already there gets the pin and the name, instead of a copy.

**Pinned clips**

- The title says how many they are while they are folded. A search or a filter always finds them.

**Fixes**

- Saving a changed text no longer deletes a formatted clip whose code is that same text.
- Buttons, menus and VoiceOver act on the clip they were opened for, also if the list has changed meanwhile.

## 0.6.1

- An app that is slow or stuck no longer stops Copylatch when you copy from it.
- If the history gets damaged, Copylatch brings back all that can still be read, and your settings.
- Clearing a large history no longer blocks the panel, and works with a full disk too.
- Direct pasting only presses ⌘V in the app where you chose the clip.

### Details

**Copying**

- When an app takes more than three seconds to hand over what you copied, the panel says that the last copy was not saved. If it comes later, it is saved after all.
- Copying a very large text or picture takes less memory, and nearly all of it is given back at once.
- **Paste as Plain Text** also works with clips that have only a formatted text, and with several of them together.
- **Skip the Next Copy** is no longer ended by a text that a program puts there for a moment.

**The history**

- What you clear is gone from the list at once, and from the disk in small steps, also after a restart.
- A damaged history is kept for 30 days only if something could not be brought back, and you can delete it at once.
- Two copies of Copylatch no longer work on the same history: the second one opens the panel of the first and quits.
- Clips that are too old no longer count for the space limit, so they do not push out others.

**Pasting, settings and updates**

- If another app comes in front right after you choose a clip, the clip is only copied. Until ⌘V is pressed, no other clip can take its place.
- Importing the settings never removes apps from **Never save from**, and asks before it turns off updates or turns on direct pasting.
- An update replaces the app in one step, so a power cut no longer leaves your Mac without Copylatch. If another version has been installed in the meantime, that one stays.

## 0.6.0

- Choose several clips with the mouse, and bring back deleted ones with ⌘Z.
- The panel shows the useful keys, and where clips go when they move.
- Copylatch tells you when a copy, a deletion or a setting could not be saved.
- Texts, colors and settings are easier to read, also with Increase Contrast.
- The history is safer in a power cut and with a wrong clock.

### Details

**Choosing and deleting**

- ⌘Z brings back the clips you just deleted, while the panel is open, and so does a button at the bottom. **Never Save from** an app can be undone in the same way.
- ⌫ alone deletes the selected clips when the search is empty. In a search, ⌘⌫ deletes what you wrote. Keeping it down no longer deletes one clip after another.
- After choosing several clips, click one of them to use them all, or press **Copy** or **Paste** in the preview. ⇧-click chooses all the clips up to the one you click, once you have chosen one with ⌘-click.
- A small bump of the mouse no longer changes the selected clip, and neither does going to the buttons of the preview. With the wheel, the clip that comes under the pointer is selected.
- An arrow held down stops at the end of the list, and the preview follows the arrows at once.

**The panel**

- The first time you open it, Copylatch shows its panel under the menu bar icon, and says which shortcut opens it again.
- The bottom of the panel shows the keys that are useful at that moment. The first clip shows ↩ when Return would use it.
- The right-click menu shows keys and, since macOS 26, symbols. **Copy as Plain Text** has the same name everywhere, and is there only when a text has a format to remove.
- Clips that you delete, bring back, pin or move show where they go. With **Reduce Motion** they are there at once.
- A new copy no longer moves the list under your pointer.
- To search by day there is a calendar button at the end of the search.
- The list says when you copied something before where, so a narrow panel no longer cuts it. This year's dates have no year.
- The search, the filters and the buttons are in line with the list, and the titles of the sections stand out. Chosen clips that touch are one block.
- The selected clip and the small texts are easier to read with every accent color, and with **Increase Contrast**. The filter **All** is gray, so the color shows what is selected or filtered.
- The preview shows the whole text: the last line of some was hidden. Its pictures have round corners and a thin edge.
- Clearer words in every language, closer to those of macOS.

**Menu bar, sounds and notifications**

- The menu bar icon is easier to notice after a copy: the carabiner opens and fills for a moment. While Copylatch is paused it has two bars, and pasting one by one no longer moves the icons next to it.
- Nine sounds instead of seventeen, all different and as loud as Pop, played on the device you chose for sound effects. If yours is gone, you hear the nearest one. The last clip pasted one by one has a sound of its own.
- Notifications go away after five seconds instead of keeping what you copied in Notification Center, and the settings tell you when macOS does not allow them.
- With a trackpad, you feel a light tap when a pinned clip you are dragging finds a new place.
- You can stop pasting one by one from the gear in the panel too.

**When something goes wrong**

- The icon, its menu and the panel say when a copy, a deletion or a setting could not be saved, until it works again.
- A damaged history, a shortcut used by another app and a missing permission to paste are explained instead of failing in silence.
- The text editor stays open if your text could not be saved, and quitting asks before losing your changes. When you close a text with changes, Return and Escape go back to it.
- Return no longer clears the history, and Escape leaves every question in every language. After a question, the app you were using has the keyboard back.

**Safety and privacy**

- Copies are skipped when Chrome or a similar browser says that they come from a supported password manager extension.
- Files that only pretend to be images are no longer opened, and huge TIFF images no longer fill the memory.
- A Mac with the wrong date no longer deletes the history at once: limits by age wait for a day.
- The history is safer in a power cut and with two copies of the app open, and only you can read its files. **Clear History** also deletes damaged histories that were set aside.
- You can check that a download really comes from this project, with `gh attestation verify`. The licenses of the open source code Copylatch is made with are inside the app.

**Settings and updates**

- Names and controls line up on every page, in groups, with clearer names. The settings open on the page you left, and **Privacy** shows the names of password managers instead of codes.
- The shortcut looks like a field, and says what is missing when it cannot use a key.
- An update that stalls stops by itself after about half a minute, and you can cancel it while it downloads. Its window no longer stays above the others, and quitting Copylatch is safe at any moment.
- Without a connection, Copylatch says so in your language.

**VoiceOver**

- It says how often a clip was copied, its ⌘ number, and when a pause ends. It also reads the empty panel, and each thing that could not be saved.

## 0.5.2

- The list is easier to read: icons, pictures and colors are now all as large and in the same place, so the texts start one under the other. Pictures are cut to a square in the list, and the preview still shows them whole.
- A clip from another device, or from an app that is no longer on your Mac, has a symbol of its own.

## 0.5.1

- **Open at login** works again if you have used Copylatch since the first version. After the app was moved or installed again, macOS refused with "Operation not permitted".

## 0.5.0

- Find an image by the text inside it, and copy that text from its menu or its preview. macOS reads it on your Mac, a moment after you copy the image, and the images already in the history follow while you are not using the Mac. You can turn it off in the settings.
- Select several clips with ⌘-click or ⇧↑ ⇧↓, and paste, pin, drag or delete them together. Texts and links are pasted one under the other, images and files as files.
- Paste several clips one by one: choose them, press ⌥↩, and each ⌘V gives the next. A number next to the menu bar icon says how many are left.
- Edit a text or a link before pasting it: press ⌘E, change it, then paste it or save it in place of the old one.
- Give a clip a name: choose **Rename** from its menu or press ⌘R. The name takes the place of the title in the list, and the search finds both the name and the contents.
- Put your pinned clips in the order you like: drag them up or down, or press ⌥⌘↑ and ⌥⌘↓. ⌘1 … ⌘9 follow the new order.
- The shortcut also works like ⌘Tab: keep ⇧⌘ down, press C again to go back one copy at a time, and let go to choose.
- Search by day: the magnifying glass has a menu with today, yesterday, the last 7 and the last 30 days. You can also type a date, such as `date:24/12`.
- After a search, the words found are marked in the list, so you can tell similar clips apart at a glance.
- Pause for the next copy only, for 15 minutes, for an hour or until tomorrow morning: Copylatch starts saving again by itself, and the panel says when. A pause now lasts also when the Mac restarts.
- Share a clip with AirDrop, Messages, Mail and the other apps in the share menu of macOS: right-click it and choose **Share…**
- Color codes such as `#FF8800` show their color in the list, and larger in the preview.
- Copylatch works with VoiceOver: the arrows read each clip, a search says how many there are, and pinning, deleting and copying say that they happened. ⌃↩ opens the menu of the selected clip from the keyboard.
- Export your settings to a file and import them again, on this Mac or another one: the two buttons are at the end of **General** in the settings.
- Uninstall Copylatch from **About** in the settings: it moves to the Trash, and you choose whether to delete the history and the settings too.

## 0.4.1

- Choosing a clip from the panel now confirms that it was copied, just like a new copy: with the sound, the notification and the blink of the icon, whichever you turned on under **On copy** in the settings.

## 0.4.0

- ClipStack is now called **Copylatch**, because many other apps had the same name. Your history, settings and permissions stay as they are.
- In Applications, the app keeps the name ClipStack after this update. To change it, quit the app and rename it in Finder.
- Images in the preview are small, and grow when you point at them.

## 0.3.0

- Make ClipStack yours: the new **Appearance** page in the settings has a light or dark theme, eight colors, one to three lines for each clip and five text sizes. A sample shows the result while you choose.
- Drag the panel by any empty spot to move it, or by an edge to resize it: from then on it opens that way. The ↺ button, in the panel and in the settings, takes it back to its usual place and size.
- The panel opens with nothing selected and no preview. Point at a clip or press an arrow to choose one; Return right after opening still uses the first clip.
- The list is a little more compact: the same panel shows 11 clips instead of 9. The filters are in the middle, under the search field.
- The gear in the panel now opens a menu: About ClipStack, Check for Updates, Settings and Quit. ⌘, still opens the settings right away. The menu of the menu bar icon has About ClipStack too.
- The pause and settings buttons at the bottom of the panel are larger and light up under the mouse. While ClipStack is paused, the button is colored.
- Several texts or pictures copied together are all kept, and no longer replace an earlier copy that begins the same way. Dragging a clip with several files or pictures gives all of them, not only the first.
- Passwords marked as private a moment after being copied are no longer saved, and a copy is no longer missed while another app is still writing it.
- ⌘1 … ⌘9 and the other shortcuts work on French and Russian keyboards.
- If your Mac always shows scroll bars, as it does with a mouse, the one in the panel no longer covers the end of each clip.
- Long dates and names have more room in the preview, and files without an extension no longer look like folders.

## 0.2.0

- Sixteen new sounds for when you copy something, eight modern and eight natural, besides Pop. Turn on **Play a sound** in the settings and choose one from the menu next to it: you hear it right away. Sounds are still off unless you want them.
- A new icon: a carabiner that holds your clips together. The one in the menu bar opens for a moment when you copy something.
- ClipStack now speaks ten languages: German, Spanish, French, Brazilian Portuguese, Dutch, Polish, Japanese and simplified Chinese join English and Italian. It follows the language of your Mac, or you choose another one at the top of the settings. If a translation sounds wrong, tell us on GitHub.
- Search filters work in all of them, for example `typ:bilder` or `tipo:archivos`.
- Point at an image and you now see it large, so you can read what is in it. The images in the list are a little larger too.
- Screenshots copied with CleanShot X and similar tools are now listed as images, with their preview. Until now they were listed as files, and the ones already in the history stay that way.
- In the window with a new version, long buttons are no longer cut short.

## 0.1.2

- ClipStack no longer needs any permission. Choosing a clip copies it, and you paste it with ⌘V. If you want ClipStack to paste by itself, turn on **Paste into the active app** in the settings: only then it asks. If you already used ClipStack, your setting stays as it was.
- There is now a disk image to install from: open it and drag ClipStack onto Applications. Updates keep working as before.

## 0.1.1

- ClipStack looks for a new version once a day and offers it in a window: install it, skip it or decide later. You can also check by hand from the menu or the settings, and turn the daily check off.
- The **Allow…** button in the settings works on macOS 27.3, where the system no longer shows its own dialog. It now opens the right page of System Settings.
- Releases are signed with a certificate of our own, so updates can be checked before they are installed. Coming from 0.1.0, remove ClipStack from the list of apps allowed to paste and add it again. Later updates should keep the permission.

## 0.1.0

First release.

- History of text, formatted text, links, images and files, stored on disk.
- Panel with search, filters, pins and a preview that shows where each clip came from.
- Direct paste, with or without formatting.
- Drag images into other apps or save them as files.
- Limits by time and space, for each kind of content.
- Confidential content and ignored apps are never saved.
- English and Italian.
