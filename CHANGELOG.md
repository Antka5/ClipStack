# Changelog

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
