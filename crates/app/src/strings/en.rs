//! English, the reference for the other languages.
//!
//! To add a language: copy this file, translate it, add it to `mod.rs` and to
//! `CFBundleLocalizations` in `Info.plist`. Use the words macOS uses in that
//! language. The self-test finds the texts that do not fit.
//!
//! Capitals, as in macOS: Title Case for the items of a menu, buttons, and the titles
//! of windows and sections. Only the first letter for all the rest: labels, check
//! boxes, choices in the settings, tips, notes, questions and what has happened. The
//! keys at the bottom of the panel have none. Brazilian Portuguese does the same, and
//! the other languages never use Title Case.

use super::{SoundNames, Strings, TintNames};

pub const STRINGS: Strings = Strings {
    // Sizes such as "1.5 MB", and what follows the names in the settings.
    decimal_comma: false,
    byte: 'B',
    colon: ":",

    // The panel. The five filters share one line. `app:` works in every language.
    search: "Search, or try app:safari",
    // The name of the calendar at the end of the search, which opens a menu.
    search_by_day: "Search by day",
    // What that menu types for today, yesterday, the last 7 and the last 30 days.
    // `query.rs` knows these words. "Another day" types today's date, to be changed.
    dates: ["date:today", "date:yesterday", "date:week", "date:month"],
    all: "All",
    text: "Text",
    images: "Images",
    links: "Links",
    files: "Files",
    pinned: "Pinned",
    today: "Today",
    yesterday: "Yesterday",
    last_week: "Last 7 Days",
    last_month: "Last 30 Days",
    another_day: "Another Day…",
    older: "Older",
    // The tips of the title "Pinned": a click shows its clips or hides them.
    show_clips: "Show",
    hide_clips: "Hide",
    no_results: "No results",
    nothing_yet: "Copy something to get started",
    // Under it, with the real keys in place of ⇧⌘C. One line.
    then_press: |shortcut| format!("Then press {shortcut} to find it here"),
    // At the bottom of the panel, next to their keys: ↩ copy ⇧↩ plain text ⌘P pin, or
    // ↩ copy ⌘P pin ⌘⌫ delete.
    key_copy: "copy",
    key_paste: "paste",
    key_plain: "plain text",
    key_pin: "pin",
    key_unpin: "unpin",
    // Up and down the list, before anything is selected: ↩ copy ↑↓ choose.
    key_choose: "choose",
    // On the title of the pinned clips, when it hides them: ↩ open ↑↓ choose.
    key_open: "open",
    // With several clips: ↩ copy ⌥↩ one by one ⌘⌫ delete.
    key_one_by_one: "one by one",
    key_delete: "delete",
    // While a clip gets a name: ↩ save ⎋ cancel.
    key_save: "save",
    key_cancel: "cancel",
    // With no clips, for those who have Maccy: ↩ import.
    key_import: "import",
    // The button after "Deleted", "Pinned" or "No longer saved: Safari", which take the place of the
    // keys. The word of the Edit menu.
    undo: "Undo",
    paused: "Paused: copies are not saved",
    // In its place, while clips are being pasted one by one. Also over the menu bar icon.
    still_to_paste: |n| format!("Still to paste: {n}"),
    pause: "Pause",
    resume: "Resume",
    // For how long to pause, in the menus, and then at the bottom of the panel.
    for_next_copy: "For the Next Copy Only",
    for_15_minutes: "For 15 Minutes",
    for_1_hour: "For 1 Hour",
    until_tomorrow: "Until Tomorrow Morning",
    until_resumed: "Until I Resume",
    paused_until: |time| format!("Paused until {time}"),
    paused_until_tomorrow: "Paused until tomorrow morning",
    paused_for_next_copy: "The next copy will not be saved",
    // The tip of the gear, which opens a menu.
    settings_and_more: "Settings and more",

    // The second line of a clip: "Safari · 3 min ago · example.com · copied 2 times".
    // "Image" is also the name of saved pictures.
    now: "now",
    minutes_ago: |n| format!("{n} min ago"),
    // After the app of a key, which goes away by itself: "Terminal · 9 min left".
    minutes_left: |n| format!("{n} min left"),
    copied_times: |n| format!("copied {n} times"),
    image: "Image",
    formatted_text: "Formatted text",
    another_device: "Another device",

    // The preview. "Website" is where the clip comes from. Three buttons fit on a line if short.
    app: "App",
    from: "Website",
    copied: "Copied",
    first_time: "First copied",
    copies: "Copies",
    dimensions: "Dimensions",
    size: "Size",
    pin: "Pin",
    unpin: "Unpin",
    save: "Save…",
    open_page: "Open Page",
    // A key or a card number, which is hidden and goes away by itself. The first is its title in
    // the list, when it is inside a longer text. "Time left" is followed by the next one, and then
    // three buttons: "Keep" writes it in the history.
    text_with_key: |n| if n == 1 { "Text with a key, 1 line".into() } else { format!("Text with a key, {n} lines") },
    time_left: "Time left",
    minutes: |n| format!("{n} min"),
    show: "Show",
    hide: "Hide",
    keep: "Keep",

    // The same with several clips, always two or more. The first ones are listed, and
    // "and 5 more" follows. Then one of the next two when they cannot be copied.
    // The last one is in their menu.
    selected: |n| format!("{n} clips selected"),
    and_more: |n| format!("and {n} more"),
    not_together: "Text and links cannot be copied together with images and files.",
    too_large: |size| format!("Together they are over {size}, too much for one copy."),
    delete_clips: |n| format!("Delete {n} Clips"),
    // A button for them, also in their menu: from then on each ⌘V gives the next one. It
    // comes after "Paste" or "Copy", below.
    one_by_one: "Paste One by One",

    // Right click on a clip. "Rename" is the word of the Finder. "Copy Text" is for an
    // image with a text in it, and is a button of the preview too, next to "Save…". So is
    // "as plain text", for a text that has a format.
    paste: "Paste",
    paste_plain: "Paste as Plain Text",
    copy: "Copy",
    copy_plain: "Copy as Plain Text",
    rename: "Rename",
    copy_text: "Copy Text",
    save_image: "Save Image…",
    share: "Share…",
    never_save_from: |app| format!("Never Save from {app}"),
    delete: "Delete",

    // Edit, in the menu above and in the preview, and the window it opens. The note is
    // there for formatted texts. The question comes before closing it with changes.
    edit: "Edit…",
    edit_text: "Edit Text",
    edit_note: "If you change it, the text loses its formatting.",
    save_text: "Save",
    discard_question: "Discard your changes?",
    discard: "Discard",
    keep_editing: "Keep Editing",

    // The menus of the gear and of the icon, and the window it opens, which has two fields. The
    // name is "Optional", in grey where it goes. The last one is a button, the blue one.
    new_text: "New Text…",
    new_text_title: "New Text",
    name: "Name",
    optional: "Optional",
    save_and_pin: "Save and Pin",

    // Right click on the menu bar icon. From "About" on, also the gear in the panel.
    // The first one is there while clips are being pasted one by one.
    stop_one_by_one: "Stop Pasting One by One",
    open_history: "Open History",
    clear_history: "Clear History…",
    about_copylatch: "About Copylatch",
    open_settings: "Settings…",
    look_for_updates: "Check for Updates…",
    quit: "Quit Copylatch",

    clear_question: "Clear the history?",
    clear_detail: "Pinned clips are kept. This cannot be undone.",
    clear: "Clear",
    cancel: "Cancel",

    // Only heard, with VoiceOver. A clip is read as "Link, example.com, Safari, 3 min
    // ago, copied 3 times, pinned", and what is done to it as "Pinned", or "Pinned, 3 clips".
    // The rest are names of parts of the panel and how many clips there are. "Copies are
    // saved again" is the end of a pause. "Deleted" is also at the bottom of the
    // panel. It is heard as "Deleted. ⌘Z to undo.", and then "Restored" with the clip.
    // So is "No longer saved: Safari", after "Never Save from Safari": a long name is
    // cut there, so it comes last if it can.
    preview: "Preview",
    filter: "Filter",
    found: |n| if n == 1 { "1 clip".into() } else { format!("{n} clips") },
    link: "Link",
    file: "File",
    is_pinned: "pinned",
    // The title "Pinned": "Pinned, 12 clips, folded", or "open". Then, when its clips are
    // shown, "Open" with the first of them.
    is_folded: "folded",
    is_open: "open",
    did_open: "Open",
    did_copy: "Copied",
    did_paste: "Pasted",
    did_pin: "Pinned",
    did_unpin: "Unpinned",
    did_save_and_pin: "Saved and pinned",
    did_delete: "Deleted",
    did_ignore: |app| format!("No longer saved: {app}"),
    did_restore: "Restored",
    did_resume: "Copies are saved again",
    undo_hint: "⌘Z to undo",
    // Read in place of a key: "Hidden key, ends with 3 f 9 a, Terminal, 9 min left". The first two
    // are also the text of a notification. Then what was done with it, after the buttons above.
    hidden_key: "Hidden key",
    hidden_card: "Hidden card number",
    ends_with: |end| format!("ends with {end}"),
    did_show: "Shown",
    did_hide: "Hidden",
    did_keep: "Kept",

    // Settings: the pages.
    general: "General",
    appearance: "Appearance",
    history: "History",
    privacy: "Privacy",
    about: "About",

    // Settings, General. "Open panel", "When you choose" and "When you copy" are followed
    // by a colon and by where, or what happens. "Where you left it" is there only after
    // dragging the panel, and "it" is the panel.
    language: "Language",
    automatic: "Automatic (same as the Mac)",
    shortcut: "Shortcut",
    shortcut_tip: "Click, then press the new shortcut",
    press_keys: "Press the keys…",
    // After a key that is not enough for a shortcut, in place of "Press the keys…".
    needs_modifier: "Add ⌘, ⌥ or ⌃",
    shortcut_taken: "This shortcut is already in use. Choose another one.",
    open: "Open panel",
    at_pointer: "At the mouse pointer",
    under_icon: "Under the menu bar icon",
    in_the_middle: "In the middle of the screen",
    where_left: "Where you left it",
    move_note: "Drag an empty spot of the panel to move it, or an edge to resize it.",
    // A button here and one in the panel, where this is its tip.
    reset_panel: "Reset Position and Size",
    on_selection: "When you choose",
    paste_directly: "Paste into the active app",
    may_paste: "Allowed to paste",
    may_not_paste: "Needs your permission to paste",
    allow: "Allow…",
    allow_note: "Opens System Settings. If Copylatch is not in the list, press + and choose it.",
    on_copy: "When you copy",
    blink: "Blink the menu bar icon",
    play_sound: "Play a sound",
    notify: "Show a notification",
    // Under it, before the button "Allow…", when macOS said no.
    may_not_notify: "macOS does not let Copylatch show notifications.",
    startup: "Startup",
    open_at_login: "Open at login",
    change_refused: "macOS refused the change",
    // Two buttons on one line, after "Settings file:". "Settings" is in the name of the file.
    // The long text is in the window that asks which file to import.
    settings_file: "Settings file",
    settings: "Settings",
    export: "Export…",
    import: "Import…",
    import_note: "The settings in the file replace the current ones, and the apps it never saves from are added to yours. New limits for the history apply after a few minutes.",
    // When the file turns off the updates or turns on pasting: what it does, with the name of
    // the setting, and two buttons. The first leaves those changes out.
    import_question: "Import everything in this file?",
    turns_off: |name| format!("The file turns off “{name}”."),
    turns_on: |name| format!("The file turns on “{name}”."),
    import_rest: "Import the Rest",
    import_all: "Import All",
    not_settings: "This file does not contain Copylatch settings",
    settings_not_exported: "The settings were not exported",

    // The sounds, in the menu next to "Play a sound".
    sounds: SoundNames {
        pulse: "Pulse",
        latch: "Latch",
        dot: "Dot",
        bubble: "Bubble",
        prism: "Prism",
        shimmer: "Shimmer",
        glass: "Glass",
        duet: "Duet",
    },

    // Settings, Appearance. "Same as the Mac" is a theme and a color.
    theme: "Theme",
    as_mac: "Same as the Mac",
    light: "Light",
    dark: "Dark",
    color: "Color",
    lines: "Lines per clip",
    text_size: "Text size",
    tints: TintNames {
        blue: "Blue",
        purple: "Purple",
        pink: "Pink",
        red: "Red",
        orange: "Orange",
        yellow: "Yellow",
        green: "Green",
        graphite: "Graphite",
    },

    // Settings, History. "Recognize text" is about the text inside images.
    also_save: "Also save",
    text_in_images: "Text in images",
    read_images: "Recognize text to search and copy it",
    read_images_note: "This happens on your Mac, and nothing is sent anywhere.",
    keep_text: "Keep text for",
    keep_images: "Keep images for",
    keep_files: "Keep files for",
    use_at_most: "Maximum space",
    limits_note: "New limits apply after a few minutes. Pinned clips are always kept.",
    in_use: "In use",
    clips: |n, size| if n == 1 { format!("1 clip, {size}") } else { format!("{n} clips, {size}") },
    one_day: "1 day",
    one_week: "1 week",
    one_month: "1 month",
    three_months: "3 months",
    six_months: "6 months",
    one_year: "1 year",
    forever: "Forever",
    no_limit: "No limit",

    // For those who have Maccy, another clipboard manager: a button in the empty panel, and one
    // in Settings, History, where after "Maccy:" it says only "Import…". Then what they become,
    // and an alert: how many clips came in, how many did not and why. Maccy's
    // history stays as it was. The rest is for when something goes wrong.
    import_from_maccy: "Import from Maccy…",
    importing: "Importing…",
    imported: |n| if n == 1 { "1 clip imported".into() } else { format!("{n} clips imported") },
    nothing_new: "No new clips to import",
    left_private: |n| format!("Passwords, keys and card numbers left out: {n}"),
    left_unwanted: |n| format!("Left out for their app, age, size or kind: {n}"),
    maccy_keeps: "Maccy still has its own history.",
    maccy_empty: "Maccy has no history to import",
    maccy_refused: "macOS did not let Copylatch read Maccy’s history",
    maccy_refused_detail: "Quit Copylatch, open it again and try once more.",
    maccy_unknown: "This version of Maccy is not supported",
    maccy_unknown_detail: "Update Maccy or Copylatch, then try again.",
    import_stopped: "The import stopped before the end",
    // Under it, after the reason, if it is known, and the numbers above.
    import_again: "You can import again: what is already here is not added twice.",
    disk_full: "There is not enough space on the disk.",

    // Settings, Privacy.
    ignored_apps: "Never save from",
    add: "Add…",
    remove: "Remove",
    confidential_note: "Content marked as confidential by password managers is never saved, whatever the app.",
    hide_secrets: "Hide keys and card numbers",
    hide_secrets_note: "They appear as dots, go away after 10 minutes and are never saved in the history, unless you keep or pin them.",

    // Settings, About.
    version: "Version",
    code: "View on GitHub",
    daily_check: "Check for updates automatically",
    uninstall: "Uninstall Copylatch…",

    // The question before uninstalling: two of these have a check box, and "Uninstall"
    // is a button. The last five are for when something goes wrong.
    uninstall_question: "Uninstall Copylatch?",
    uninstall_detail: "Copylatch moves to the Trash, no longer opens at login and gives up its permission to paste. What you delete cannot be recovered. What you keep is there if you install Copylatch again.",
    delete_history: "Delete the history, pinned clips too",
    delete_settings: "Delete the settings",
    uninstall_now: "Uninstall",
    uninstall_by_hand: "Copylatch cannot move itself to the Trash",
    by_hand_detail: "Quit Copylatch and move it to the Trash in Finder. Its history and settings are in a folder of their own: move that to the Trash too, unless you want to keep them.",
    show_folder: "Show Folder",
    not_all_deleted: "Copylatch is in the Trash, but not all of its data was deleted",
    left_detail: "Move this folder to the Trash to delete the rest.",

    // The window with a new version. Its three buttons share one line.
    software_update: "Software Update",
    new_version: "A new version of Copylatch is available",
    version_ready: |new, now| format!("Version {new} is ready to install. You have {now}."),
    install: "Install Update",
    later: "Remind Me Later",
    skip: "Skip This Version",
    download_page: "Open Download Page",
    installing: "Downloading and installing. Copylatch will restart by itself.",
    // In place of it, once the new version is there and only a text that was changed is in the way.
    restart_waits: "Copylatch will restart when you close the text you are writing.",
    up_to_date: "Copylatch is up to date",
    latest_version: |version| format!("Version {version} is the latest one."),
    close: "Close",

    // Problems.
    cannot_open_history: "Copylatch cannot open its history",
    image_not_saved: "The image was not saved",
    nothing_to_share: "There is nothing left to share",
    nothing_to_share_detail: "What you copied was moved, renamed or deleted.",
    update_not_installed: "The update was not installed",
    cannot_look: "Copylatch could not look for updates",
    check_connection: "Check your internet connection and try again.",
    bad_answer: "GitHub did not answer as expected. Try again later.",
    not_genuine: "The downloaded file is not a genuine Copylatch update, so it was thrown away.",
    cannot_replace: "macOS did not let Copylatch replace itself.",
    old_version_kept: |folder| {
        format!("Copylatch could not be put back in its place. The version you had is in this folder:\n{folder}")
    },

    // What did not work. The first four are the first line of the menu of the icon, and are
    // at the bottom of the panel, with little room. "Last copy" is the last thing copied.
    copy_not_saved: "The last copy was not saved",
    copy_too_large: |size| format!("The last copy was not saved: over {size}"),
    not_erased: "A deleted clip is still on the disk",
    settings_not_saved: "The settings were not saved",
    // Under "The settings were not saved", in a window. "They" are the settings.
    settings_not_saved_detail: "They work until you quit Copylatch, which keeps trying to save them. Make sure your disk is not full.",
    // A window, with what to do and the reason that macOS gives under it.
    not_cleared: "Not all of the history was cleared",
    not_cleared_detail: "Some clips are still on the disk. Make sure it is not full, then try again.",
    // For a moment, at the bottom of the panel or over the buttons of "Edit Text". The second
    // also over that of "New Text".
    copy_refused: "macOS did not accept this copy",
    text_not_saved: "The text was not saved",
    // At the bottom of the panel: a pin, a name or a new place that the disk refused.
    change_not_saved: "The change was not saved",
    // A window, when Copylatch opens or later. Under the first there is one of the next two:
    // `clips` is a number of them, "3 clips", and `day` a date. The second has the buttons
    // "Show Folder" and "Delete Now", which is about the damaged file. The last text goes
    // under "Copylatch cannot open its history".
    history_damaged: "The history was damaged",
    history_recovered: |clips| format!("Copylatch recovered all of it: {clips}."),
    history_partly: |clips, day| {
        format!(
            "Copylatch started a new one with what could be read: {clips}. The damaged file stays in its folder until {day}."
        )
    },
    delete_now: "Delete Now",
    // Under one of those two, when it is so.
    settings_started_over: "The settings started over too. Choose again the apps that Copylatch must never save from.",
    cannot_open_detail: "Copylatch has to quit. Make sure your disk is not full, then open it again.",
};
