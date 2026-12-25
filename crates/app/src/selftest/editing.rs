//! Changing and writing texts, names, dates and the search field.

use super::helpers::{
    arranged, asked, clips, copy, find, frame, hold, inside, items, key_event, lined_up, marks, meddle, menu_opened_by,
    name_field, newest, on_screen, painting, pause, press, press_in, preview, release_json, says, send, spin, titles,
    unpin_all, wait, write,
};
use super::{FAILED, HIDDEN, QUIT, TOO_SOON};
use crate::app::{Leaving, app};
use crate::editor::Editor;
use crate::strings::{Language, tr};
use crate::update::Place;
use crate::voice::heard;
use crate::{strings, system, update, views};
use copylatch_core::{Capture, Kind, Look, PanelPosition, Query, Representation, Settings, Store, uti};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityMenuButtonRole, NSApplication, NSApplicationTerminateReply, NSBitmapImageFileType,
    NSButton, NSColorSpace, NSEvent, NSEventModifierFlags, NSEventType, NSPasteboard, NSProgressIndicator,
    NSScrollView, NSSearchField, NSSearchFieldCell, NSTextField, NSTextView, NSView, NSWindow,
};
use objc2_foundation::{
    NSArray, NSNotFound, NSNotification, NSObjectNSDelayedPerforming, NSPoint, NSRange, NSRect, NSRunLoopCommonModes,
    NSSize, NSString, ns_string,
};
use std::cell::Cell;
use std::path::Path;

// MARK: Editing

/// The same key, still down.
fn repeat_in(mtm: MainThreadMarker, window: Retained<NSWindow>, code: u16, chars: &str, flags: NSEventModifierFlags) {
    let event = key_event(&window, code, chars, flags, true);
    send(mtm, window, event);
}

/// Changes texts in their own window, to paste them or for good.
pub(super) fn editing(mtm: MainThreadMarker, board: &NSPasteboard) {
    let none = NSEventModifierFlags::empty();
    let (command, shift) = (NSEventModifierFlags::Command, NSEventModifierFlags::Shift);
    app().store().clear().expect("cleared");
    app().apply(Settings { paste_directly: true, position: PanelPosition::Center, ..Settings::default() });
    let long = "x".repeat(crate::editor::MAX_BYTES as usize + 1);
    let html = b"<b>Cara</b> Anna";
    let page = (uti::CHROMIUM_SOURCE, &b"https://example.com/a"[..]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, long.as_bytes())]]);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(300, 200, 3, NSBitmapImageFileType::PNG))]]);
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, b"file:///tmp/uno.pdf")]]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"https://example.com/")]]);
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"Cara Anna"), (uti::HTML, html), page]]);
    let ids = || app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect::<Vec<_>>();
    let clip = |id: i64| app().store().clip(id).expect("a clip");
    let all = ids();
    let possible: Vec<bool> = all.iter().map(|id| app().can_edit(&clip(*id).expect("exists"))).collect();
    check!("texts and links can be changed, unless they are endless", possible == [true, true, false, false, false]);

    app().open_panel(false);
    press(mtm, 14, "e", command);
    check!("command-E waits for a choice", app().editors().is_empty() && app().with_panel(|_| ()).is_some());
    let menu = |row: isize| app().with_panel(|p| p.clip_menu(row)).expect("the panel is open");
    let offered = |row: isize| items(&menu(row)).iter().any(|i| i.0 == tr().edit);
    check!("the menu of a text offers it, that of a file does not", offered(1) && !offered(3));
    app().with_panel(|p| p.select_first());
    preview(mtm);
    let side = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView()).expect("the preview");
    let buttons = |v: &NSView| find::<NSButton>(v).iter().map(|b| b.title().to_string()).collect::<Vec<_>>();
    check!("and so does the preview", buttons(&side).iter().any(|b| b == tr().edit));
    let panel = frame();

    // From the panel to the window of a clip, given its position in the list.
    let open = |nth: usize| {
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        (0..nth).for_each(|_| press(mtm, 125, "\u{F701}", none));
        press(mtm, 14, "e", command);
        app().editors().into_iter().rfind(|e| !e.is_closed()).expect("a text to change")
    };
    let write = |e: &Editor, s: &str| {
        let text = e.text();
        // SAFETY: what the keyboard does, where the caret is.
        let _: () =
            unsafe { msg_send![&*text, insertText: &*NSString::from_str(s), replacementRange: text.selectedRange()] };
    };
    let says = |e: &Editor| e.text().string().to_string();
    let closed = |e: &Editor| !e.window().isVisible() && wait(mtm, &|| app().editors().is_empty());
    let types = || board.types().map(|t| t.iter().map(|t| t.to_string()).collect::<Vec<_>>()).unwrap_or_default();
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string()).unwrap_or_default();
    let rich = || types().iter().any(|t| t == uti::HTML);
    let pastes = app().times_pasted();

    let e = open(0);
    let place = e.window().frame();
    check!("a window with the text takes the place of the panel", {
        app().with_panel(|_| ()).is_none() && says(&e) == "Cara Anna" && e.window().isVisible() && {
            place.origin.x == panel.origin.x && place.max().y == panel.max().y && on_screen(mtm, place)
        }
    });
    check!("ready to go on from its end", e.text().selectedRange().location == 9);
    let note = |e: &Editor| e.window().contentView().is_some_and(|v| self::says(&v, tr().edit_note));
    check!("it says that the formatting would go", note(&e));
    write(&e, ", ciao");
    let silent = app().last_sound() != Some("glass");
    app().apply(Settings { sound: true, sound_name: "glass".into(), ..app().settings() });
    press_in(mtm, e.window(), 36, "\r", command);
    check!("command-return pastes the new text", app().times_pasted() == pastes + 1 && pasted() == "Cara Anna, ciao");
    check!("without a sound, because it is there to be seen", silent && app().last_sound() != Some("glass"));
    check!("without the old formatting", !rich());
    check!("and closes the window", closed(&e));
    let now = ids();
    let new = clip(now[0]).expect("a clip");
    check!(
        "it is a clip like the others",
        now.len() == all.len() + 1 && now[1..] == all[..] && {
            new.title == "Cara Anna, ciao" && new.app_name.as_deref() == Some("Safari")
        }
    );
    check!("from the same page", new.source_url.as_deref() == Some("https://example.com/a"));

    let e = open(1);
    press_in(mtm, e.window(), 36, "\r", command);
    check!("a text left as it was keeps its formatting", rich() && pasted() == "Cara Anna" && ids().len() == now.len());

    // For good. The clip is now the first one.
    app().toggle_pin(&[all[0]]);
    let e = open(0);
    write(&e, "!");
    let before = (pasted(), app().times_pasted());
    press_in(mtm, e.window(), 1, "s", command);
    let kept = clip(all[0]).expect("a clip");
    check!("command-S changes the clip", kept.title == "Cara Anna!" && kept.pinned && ids()[0] == all[0]);
    check!("and nothing else", closed(&e) && (pasted(), app().times_pasted()) == before && ids().len() == now.len());
    check!("the formatting is gone", !app().store().is_formatted(all[0]).expect("an answer") && !note(&open(0)));
    app().editors().iter().for_each(|e| e.window().close());
    app().toggle_pin(&[all[0]]);

    // A link is a link as long as it looks like one.
    let e = open(2);
    write(&e, "pagina");
    press_in(mtm, e.window(), 1, "s", command);
    let kind = || clip(all[1]).map(|c| (c.kind, c.title));
    check!("a link can be changed", kind() == Some((Kind::Link, "https://example.com/pagina".into())));
    let e = open(2);
    write(&e, " da leggere");
    press_in(mtm, e.window(), 1, "s", command);
    check!("and becomes a text with other words", kind().is_some_and(|k| k.0 == Kind::Text));

    // Closing without having changed anything, or having.
    let e = open(0);
    press_in(mtm, e.window(), 53, "\u{1b}", none);
    check!("escape closes a text left as it was", closed(&e));
    let e = open(0);
    write(&e, "?");
    press_in(mtm, e.window(), 53, "\u{1b}", none);
    let asks = |e: &Editor| e.window().isVisible() && e.asks();
    check!("not one with changes: it asks first", asks(&e));
    press_in(mtm, e.window(), 53, "\u{1b}", none);
    check!("escape goes back to the text", !e.asks() && e.window().isVisible() && says(&e) == "Cara Anna!?");
    e.window().performClose(None);
    check!("the red button asks too", asks(&e));
    write(&e, "?");
    check!("writing goes on", !e.asks() && says(&e) == "Cara Anna!??");
    press_in(mtm, e.window(), 13, "w", command);
    check!("and so does command-W", asks(&e));
    press_in(mtm, e.window(), 13, "w", command);
    e.window().performClose(None);
    check!("which is not an answer, and neither is the red button", asks(&e));
    for (name, code, chars, flags) in
        [("return", 36, "\r", none), ("escape", 53, "\u{1b}", none), ("command-delete", 51, "\u{7f}", command)]
    {
        repeat_in(mtm, e.window(), code, chars, flags);
        check!(format!("nor is {name}, if it was already down"), asks(&e) && says(&e) == "Cara Anna!??");
        if !e.window().isVisible() {
            return;
        }
        e.window().performClose(None);
    }
    press_in(mtm, e.window(), 36, "\r", none);
    check!("return goes back to the text too", !e.asks() && e.window().isVisible() && says(&e) == "Cara Anna!??");
    repeat_in(mtm, e.window(), 53, "\u{1b}", none);
    check!("escape kept down does not ask again", !e.asks() && e.window().isVisible());
    e.window().performClose(None);
    let contents = e.window().contentView().expect("contents");
    let button = |title: &str| {
        let all = find::<NSButton>(&contents);
        let b = all.into_iter().find(|b| b.title().to_string() == title).expect("a button");
        (b.keyEquivalent().to_string(), b.convertRect_toView(b.bounds(), None).origin.x)
    };
    let (keep, discard) = (button(tr().keep_editing), button(tr().discard));
    check!("keeping is the button in blue, on the right", keep.0 == "\r" && discard.0.is_empty() && keep.1 > discard.1);
    press_in(mtm, e.window(), 51, "\u{7f}", command);
    let same = clip(all[0]).is_some_and(|c| c.title == "Cara Anna!");
    check!("command-delete throws the changes away", closed(&e) && same);

    let e = open(0);
    write(&e, "?");
    press_in(mtm, e.window(), 6, "z", command);
    check!("command-Z undoes", says(&e) == "Cara Anna!");
    press_in(mtm, e.window(), 6, "z", command | shift);
    check!("and with shift it does again", says(&e) == "Cara Anna!?");
    press_in(mtm, e.window(), 0, "a", command);
    write(&e, "  ");
    let contents = e.window().contentView().expect("contents");
    let enabled = |title: &str| {
        find::<NSButton>(&contents).iter().find(|b| b.title().to_string() == title).is_some_and(|b| b.isEnabled())
    };
    let before = (app().times_pasted(), ids());
    press_in(mtm, e.window(), 36, "\r", command);
    press_in(mtm, e.window(), 1, "s", command);
    check!("an empty text can only be left", {
        !enabled(tr().paste) && !enabled(tr().save_text) && enabled(tr().cancel) && e.window().isVisible()
    });
    check!("and does nothing", before == (app().times_pasted(), ids()));

    // One window for each text, while the history goes on.
    let again = open(0);
    check!("the same text comes back to its window", app().editors().len() == 1 && says(&again) == "  ");
    write(&e, "Cara Bea");
    let other = open(1);
    check!("another one has its own", app().editors().len() == 2 && other.clip() != e.clip());
    press_in(mtm, other.window(), 53, "\u{1b}", none);
    app().delete(&[all[0]]);
    let count = ids().len();
    press_in(mtm, e.window(), 1, "s", command);
    check!("a text is not lost with its clip", closed(&e) && ids().len() == count + 1 && titles("")[0] == "Cara Bea");

    app().apply(Settings { paste_directly: false, ..app().settings() });
    let (count, pastes) = (ids().len(), app().times_pasted());
    let e = open(0);
    write(&e, ", segreto");
    pause(true);
    press_in(mtm, e.window(), 36, "\r", command);
    check!("in a pause it is only copied", pasted() == "  Cara Bea, segreto" && ids().len() == count);
    pause(false);
    check!("and pasted only by those who want it", closed(&e) && app().times_pasted() == pastes);
    app().apply(Settings::default());
}

/// Writes texts that nobody copied: they are pinned, with a name or without.
pub(super) fn writing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let none = NSEventModifierFlags::empty();
    let (command, shift) = (NSEventModifierFlags::Command, NSEventModifierFlags::Shift);
    app().clear();
    app().apply(Settings { paste_directly: true, position: PanelPosition::Center, ..Settings::default() });
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"uno"), (uti::HTML, b"<b>uno</b>")]]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"due")]]);
    app().toggle_pin(&[newest()]);
    let (count, pastes) = (board.changeCount(), app().times_pasted());
    let editors = || app().editors().into_iter().filter(|e| !e.is_closed()).collect::<Vec<_>>();
    let open = || {
        app().open_panel(false);
        press(mtm, 45, "n", command);
        editors().pop().expect("a text to write")
    };
    let field = |e: &Editor| e.name_field().expect("a field for the name");
    let in_name = |e: &Editor| field(e).currentEditor().is_some();
    // Where the keyboard is, as an input method does.
    let write = |e: &Editor, s: &str| {
        let to = views::writer(&field(e)).unwrap_or_else(|| e.text());
        // SAFETY: a method of every text view.
        let _: () =
            unsafe { msg_send![&*to, insertText: &*NSString::from_str(s), replacementRange: to.selectedRange()] };
    };
    let key = |e: &Editor, code: u16, chars: &str, flags| press_in(mtm, e.window(), code, chars, flags);
    let text = |e: &Editor| e.text().string().to_string();
    let named = |e: &Editor| field(e).stringValue().to_string();
    let button = |e: &Editor, title: &str| {
        let page = e.window().contentView().expect("contents");
        find::<NSButton>(&page).into_iter().find(|b| b.title().to_string() == title)
    };
    let clips = || {
        let rows = app().store().rows(&Query::default(), None).expect("rows");
        let clip = |id: i64| app().store().clip(id).expect("a clip").expect("exists");
        rows.iter().map(|r| clip(r.id)).collect::<Vec<_>>()
    };
    let asks = |e: &Editor| e.window().isVisible() && e.asks();

    app().open_panel(false);
    let panel = frame();
    press(mtm, 45, "n", NSEventModifierFlags::Control);
    check!("control-N only moves down", editors().is_empty() && app().with_panel(|p| p.selected()).flatten().is_some());
    let e = open();
    let place = e.window().frame();
    check!("command-N opens an empty text where the panel was", {
        app().with_panel(|_| ()).is_none() && e.is_new() && text(&e).is_empty() && place.origin.x == panel.origin.x
    });
    check!("on the same top, on the screen", place.max().y == panel.max().y && on_screen(mtm, place));
    check!("called as what it is", e.window().title().to_string() == tr().new_text_title);
    check!("with the keyboard in the name", in_name(&e) && field(&e).frame().size.height > 0.0);
    let box_height = {
        // SAFETY: the field is in its window.
        let around = unsafe { field(&e).superview().and_then(|v| v.superview()) };
        around.map(|v| v.frame().size.height)
    };
    check!(format!("which is 26 points high ({box_height:?})"), box_height == Some(26.0));
    let labels = [field(&e).accessibilityLabel(), e.text().accessibilityLabel()].map(|l| l.map(|l| l.to_string()));
    check!("VoiceOver has a name for both", labels == [Some(tr().name.into()), Some(tr().text.into())]);
    check!("there is only one way to save it", {
        button(&e, tr().save_text).is_none() && button(&e, tr().copy).is_none() && button(&e, tr().paste).is_none()
    });
    let ready = |e: &Editor| button(e, tr().save_and_pin).is_some_and(|b| b.isEnabled());
    write(&e, "Risposta");
    key(&e, 36, "\r", command);
    key(&e, 1, "s", command);
    check!("a name alone is not a text", !ready(&e) && e.window().isVisible() && clips().len() == 2);
    key(&e, 48, "\t", none);
    check!("tab goes to the text", !in_name(&e) && named(&e) == "Risposta");
    write(&e, " \n ");
    check!("nor are blanks", !ready(&e));
    key(&e, 0, "a", command);
    write(&e, &" ".repeat(1000));
    let blank = !ready(&e);
    key(&e, 1, "s", command);
    check!("however many", blank && !ready(&e) && e.window().isVisible() && clips().len() == 2);
    write(&e, "🎂");
    check!("a letter after them is enough", ready(&e));
    key(&e, 0, "a", command);
    write(&e, "Buongiorno,");
    check!("words are", ready(&e));
    key(&e, 48, "\u{19}", shift);
    check!("shift-tab goes back", in_name(&e) && text(&e) == "Buongiorno,");
    key(&e, 124, "\u{F703}", none);
    write(&e, " pronta");
    key(&e, 36, "\r", none);
    check!("return goes on to the text", !in_name(&e) && e.window().isVisible() && named(&e) == "Risposta pronta");
    write(&e, "\nin allegato");
    key(&e, 6, "z", command);
    check!("command-Z is about the text", text(&e) != "Buongiorno,\nin allegato" && named(&e) == "Risposta pronta");
    // Both places have the same list of what can be undone.
    (0..12).for_each(|_| key(&e, 6, "z", command));
    let left = (text(&e), named(&e));
    check!("as many times as one likes", left == (String::new(), "Risposta pronta".into()));
    key(&e, 48, "\u{19}", shift);
    (0..12).for_each(|_| key(&e, 6, "z", command));
    key(&e, 0, "a", command);
    write(&e, "Risposta pronta");
    key(&e, 48, "\t", none);
    key(&e, 0, "a", command);
    write(&e, "Buongiorno,\nin allegato");

    let again = open();
    check!("the second time it is the same one", editors().len() == 1 && text(&again) == "Buongiorno,\nin allegato");
    app().apply(Settings { sound: true, sound_name: "glass".into(), flash_icon: true, ..app().settings() });
    let heard_before = app().last_sound();
    pause(true);
    crate::voice::heard::listen(true);
    key(&e, 1, "s", command);
    let said = crate::voice::heard::take();
    crate::voice::heard::listen(false);
    pause(false);
    let all = clips();
    check!("command-S closes it, also in a pause", !e.window().isVisible() && all.len() == 3);
    check!("it is the last of those pinned", {
        let [first, new, rest] = &all[..] else { panic!("three clips") };
        first.title == "due" && new.pinned && !rest.pinned && new.name.as_deref() == Some("Risposta pronta") && {
            new.title == "Buongiorno, in allegato" && new.app_name.is_none()
        }
    });
    check!("VoiceOver says so, once", said == [tr().did_save_and_pin]);
    check!("without a sound", app().last_sound() == heard_before);
    check!("nothing is copied or pasted", board.changeCount() == count && app().times_pasted() == pastes);

    // A sign as for a copy, but in a pause the icon says that.
    let e = open();
    key(&e, 48, "\t", none);
    write(&e, "senza nome");
    spin(mtm, 0.6);
    let rest = app().icon();
    key(&e, 36, "\r", command);
    check!("command-return does the same, and the icon blinks", {
        !e.window().isVisible() && rest == views::MenuIcon::Rest && app().icon() == views::MenuIcon::Copied
    });
    check!("without a name it shows its words", {
        clips().iter().any(|c| c.name.is_none() && c.pinned && views::clip_title(c) == "senza nome")
    });

    // One that is there already.
    let e = open();
    write(&e, "Numero");
    key(&e, 48, "\t", none);
    write(&e, "uno");
    key(&e, 1, "s", command);
    let all = clips();
    let one = all.iter().find(|c| c.title == "uno").expect("the clip");
    check!("a text of the history is pinned, not doubled", {
        all.len() == 4 && one.pinned && one.name.as_deref() == Some("Numero") && one.copies == 1
    });
    check!("and keeps its formatting", app().store().is_formatted(one.id).expect("an answer"));

    // One that has the same letters only in its code.
    copy(mtm, board, "Safari", &[&[(uti::HTML, b"<b>tre</b>")]]);
    let html = clips().iter().find(|c| !c.pinned).expect("the copy").id;
    let e = open();
    key(&e, 48, "\t", none);
    write(&e, "<b>tre</b>");
    key(&e, 1, "s", command);
    let all = clips();
    let kept = all.iter().find(|c| c.title == "<b>tre</b>").expect("what was written");
    check!("what was written is not taken for a clip with only a format", {
        let text = app().store().text(kept.id, 100).expect("a text");
        !e.window().isVisible() && kept.pinned && kept.id != html && text.as_deref() == Some("<b>tre</b>")
    });
    check!("which stays as it was", all.iter().any(|c| c.id == html && !c.pinned && c.title == "tre"));

    // One just deleted, which would go when the panel closes.
    app().open_panel(false);
    app().delete(&[one.id]);
    let e = open();
    key(&e, 48, "\t", none);
    write(&e, "uno");
    key(&e, 1, "s", command);
    spin(mtm, 0.1);
    check!("one that was deleted comes back", clips().iter().filter(|c| c.title == "uno" && c.pinned).count() == 1);

    // Closing.
    let e = open();
    key(&e, 53, "\u{1b}", none);
    check!("escape closes an empty one", !e.window().isVisible());
    let e = open();
    write(&e, "Solo il nome");
    key(&e, 53, "\u{1b}", none);
    check!("not one with a name, which asks", asks(&e));
    key(&e, 36, "\r", none);
    check!("return keeps it", !e.asks() && in_name(&e) && named(&e) == "Solo il nome");
    key(&e, 48, "\t", none);
    write(&e, "e un testo");
    e.window().performClose(None);
    check!("nor one with a text", asks(&e));
    key(&e, 53, "\u{1b}", none);
    let waits = !e.asks() && !app().settle_texts(crate::app::Leaving::Updating);
    check!("which is not lost by leaving: it asks again", waits && asks(&e));
    key(&e, 53, "\u{1b}", none);

    // When the disk refuses it.
    let before = clips().len();
    meddle(dir, "CREATE TRIGGER refuse BEFORE UPDATE ON clips BEGIN SELECT RAISE(ABORT, 'a test'); END");
    key(&e, 1, "s", command);
    let page = e.window().contentView().expect("contents");
    check!("a text that cannot be saved stays, with the reason", {
        e.window().isVisible() && text(&e) == "e un testo" && says(&page, tr().text_not_saved)
    });
    check!("and nothing is left half done", clips().len() == before);
    meddle(dir, "DROP TRIGGER refuse");
    key(&e, 1, "s", command);
    check!("then it is saved", !e.window().isVisible() && clips().len() == before + 1);

    // From the menus.
    app().icon_menu().performActionForItemAtIndex(0);
    let e = editors().pop().expect("a text to write");
    check!("the menu of the icon opens one without the panel", {
        e.is_new() && in_name(&e) && on_screen(mtm, e.window().frame())
    });
    key(&e, 53, "\u{1b}", none);
    app().open_panel(false);
    app().gear_menu().performActionForItemAtIndex(0);
    let e = editors().pop().expect("a text to write");
    check!("and so does the one of the gear", app().with_panel(|_| ()).is_none() && e.is_new());
    key(&e, 53, "\u{1b}", none);
    check!("they all go", wait(mtm, &|| app().editors().is_empty()));
    app().store().rows(&Query::default(), None).expect("rows").iter().for_each(|r| app().delete(&[r.id]));
    app().apply(Settings::default());
}

/// Quitting, in any way, does not throw away a text that was changed.
pub(super) fn leaving(mtm: MainThreadMarker, board: &NSPasteboard) {
    let command = NSEventModifierFlags::Command;
    unpin_all();
    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    ["due", "uno"].iter().for_each(|s| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]));
    let edit = |nth: usize| {
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        (0..nth).for_each(|_| press(mtm, 125, "\u{F701}", NSEventModifierFlags::empty()));
        press(mtm, 14, "e", command);
        app().editors().into_iter().rfind(|e| !e.is_closed()).expect("a text to change")
    };
    let ns = NSApplication::sharedApplication(mtm);
    // SAFETY: a method of the app, with the type its protocol gives it.
    let ask = || -> NSApplicationTerminateReply { unsafe { msg_send![app(), applicationShouldTerminate: &*ns] } };
    let quit = || {
        spin(mtm, 0.05);
        QUIT.take()
    };
    // Where it has to happen, a slow Mac can take longer.
    let quits = || wait(mtm, &|| QUIT.take());
    let discard = |e: &Editor| press_in(mtm, e.window(), 51, "\u{7f}", command);
    let keep = |e: &Editor| press_in(mtm, e.window(), 53, "\u{1b}", NSEventModifierFlags::empty());

    let (one, two) = (edit(0), edit(1));
    ask();
    check!("texts left as they were do not stop anybody", quits() && !one.asks() && !two.asks());
    [&one, &two].iter().for_each(|e| e.text().setString(ns_string!("cambiato")));
    check!("quitting waits for the changed ones", ask() == NSApplicationTerminateReply::TerminateLater && !quit());
    check!("which ask, all of them", one.asks() && two.asks());
    keep(&one);
    check!("keeping one keeps them all, and Copylatch", !one.asks() && !two.asks() && !quit());
    discard(&one);
    check!("then closing one quits nothing", one.window().isVisible());
    ask();
    discard(&one);
    check!("with one answer it still waits", !one.window().isVisible() && two.asks() && !quit());
    press_in(mtm, two.window(), 1, "s", command);
    check!("with the last it quits, and what was saved is there", quits() && titles("") == ["uno", "cambiato"]);
    drop((one, two));
    spin(mtm, 0.6);

    // The others are still there to be written in, and nobody has asked about them.
    let write = |e: &Editor, text: &str| {
        e.text().setString(&NSString::from_str(text));
        e.text().didChangeText();
    };
    let (one, two) = (edit(0), edit(1));
    write(&one, "uno, cambiato");
    ask();
    write(&two, "due, cambiato");
    check!("writing in another text is going on with it", !one.asks() && !two.asks());
    one.window().close();
    two.window().close();
    check!("and then Copylatch stays", !quit());
    drop((one, two));
    spin(mtm, 0.6);
    let (one, two) = (edit(0), edit(1));
    write(&one, "uno, cambiato");
    ask();
    // In the same turn of the loop, and without a word from the keyboard.
    one.window().close();
    two.text().setString(ns_string!("due, cambiato"));
    check!("they are looked at again just before quitting", !quit() && two.window().isVisible());
    two.window().close();
    drop((one, two));
    spin(mtm, 0.6);

    // As macOS does it, which stops here until the answer.
    let e = edit(0);
    e.text().setString(ns_string!("cambiato ancora"));
    let keep_soon = |e: &Editor| {
        // SAFETY: the selector exists and takes one object argument.
        unsafe {
            let modes = NSArray::from_slice(&[NSRunLoopCommonModes]);
            e.performSelector_withObject_afterDelay_inModes(sel!(keepEditing:), None, 0.3, &modes);
        }
    };
    keep_soon(&e);
    let start = std::time::Instant::now();
    ns.terminate(None);
    let waited = start.elapsed().as_secs_f64();
    check!(format!("macOS waits for the answer: {waited:.1} s"), waited > 0.25 && e.window().isVisible() && !e.asks());

    e.window().close();
    drop(e);
    spin(mtm, 0.6);
    app().apply(Settings { paste_directly: true, ..app().settings() });
    let e = edit(0);
    write(&e, "da incollare");
    // SAFETY: as above.
    unsafe {
        let modes = NSArray::from_slice(&[NSRunLoopCommonModes]);
        e.performSelector_withObject_afterDelay_inModes(sel!(useText:), None, 0.2, &modes);
    }
    let pasted = app().times_pasted();
    TOO_SOON.set(false);
    ns.terminate(None);
    check!("a text used while macOS waits is pasted, and then it quits", {
        app().times_pasted() == pasted + 1 && quits() && !TOO_SOON.get()
    });
    drop(e);
    spin(mtm, 0.6);
    let (one, two) = (edit(0), edit(1));
    write(&one, "da incollare per primo");
    write(&two, "da incollare per secondo");
    ask();
    // Before the first has been pasted.
    // SAFETY: the method takes one object, or nothing.
    [&one, &two].iter().for_each(|e| unsafe { msg_send![&***e, useText: None::<&AnyObject>] });
    let there = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    check!("a second text does not take the place of the first", {
        there.as_deref() == Some("da incollare per primo") && two.window().isVisible() && !one.window().isVisible()
    });
    spin(mtm, 0.2);
    check!("and Copylatch waits for it", !quit() && two.asks());
    press_in(mtm, two.window(), 36, "\r", command);
    spin(mtm, 0.2);
    check!("which can be pasted after that", quits() && !TOO_SOON.get() && !two.window().isVisible());
    drop((one, two));
    spin(mtm, 0.6);
    app().apply(Settings { paste_directly: false, ..app().settings() });
    let e = edit(0);
    write(&e, "cambiato ancora");

    // An update has already put the new version in place.
    keep_soon(&e);
    app().restart();
    spin(mtm, 0.1);
    check!("an update asks too, and lets one go on", !quit() && e.window().isVisible() && !e.asks());
    e.window().close();
    check!("then it restarts once the text is closed", quits());
    drop(e);
    spin(mtm, 0.6);

    let e = edit(0);
    e.text().setString(ns_string!("cambiato di nuovo"));
    check!("uninstalling asks before it begins", !app().settle_texts(Leaving::Uninstalling) && e.asks());
    keep(&e);

    // An update asks before it touches anything. This one would fail, and say so.
    let u = app().updates();
    let nowhere = std::env::temp_dir().join("copylatch-self-test-nowhere/Copylatch.app");
    let url = format!("file://{}", nowhere.with_extension("zip").display());
    let new = release_json("99.0.0", "Copylatch-99.0.0.zip", &url);
    let offer = || u.offer(update::parse(new.as_bytes()).expect("valid"), Some(Place::trusting(&nowhere, "")), true);
    let install = || {
        u.told.take();
        u.window().expect("the new version").click(2);
        spin(mtm, 0.6);
    };
    let failed = || !u.told.borrow().is_empty();
    offer();
    // Forgets the threads of the updates before.
    u.leave();
    install();
    check!("an update asks before it is installed", e.asks() && !failed());
    keep(&e);
    spin(mtm, 0.6);
    check!("it is not, if one goes on writing, but it is still offered", !failed() && u.window().is_some());
    check!("and nothing works on it out of sight", !u.has_worked());
    install();
    let asked = e.asks();
    u.window().expect("the new version").click(1);
    spin(mtm, 0.1);
    check!("whoever then puts it off is not asked any more", asked && !e.asks() && u.window().is_none());
    offer();
    e.window().close();
    drop(e);
    spin(mtm, 0.6);
    check!("and the next time it waits for a click", !failed() && u.window().is_some());
    let e = edit(0);
    write(&e, "un altro cambiato");
    install();
    discard(&e);
    check!("without the text it goes on by itself", wait(mtm, &failed) && u.has_worked());
    drop(e);

    // What opens the new version waits for this one to quit, but not for long.
    let e = edit(0);
    write(&e, "scritto intanto");
    keep_soon(&e);
    u.left_behind.take();
    let w = u.window().expect("the new version");
    w.set_busy(true);
    w.set_replacing();
    let page = w.window().contentView().expect("contents");
    let shows = |text: &str, works: bool| {
        let all = find::<NSProgressIndicator>(&page);
        says(&page, text) && !all.is_empty() && all.iter().all(|s| s.isHiddenOrHasHiddenAncestor() != works)
    };
    check!("the window says that the update is on its way", shows(tr().installing, true));
    heard::listen(true);
    u.relaunch(&nowhere);
    spin(mtm, 0.1);
    check!("nothing waits for Copylatch to quit while one is writing", !quit() && u.left_behind.get() == 0);
    let nothing_to_cancel = || w.cancel_button().isHiddenOrHasHiddenAncestor();
    check!("the window says that it waits for the text", shows(tr().restart_waits, false) && nothing_to_cancel());
    check!("and so does VoiceOver", heard::take().iter().any(|s| s == tr().restart_waits));
    heard::listen(false);
    // Another text does not end the wait.
    let other = edit(1);
    other.window().close();
    spin(mtm, 0.1);
    check!("and goes on saying it as long as it is true", shows(tr().restart_waits, false) && !quit());
    drop(other);
    e.window().close();
    check!("then that the app will restart", shows(tr().installing, true) && !nothing_to_cancel());
    drop((page, w));
    let leave = || {
        // SAFETY: the method takes a notification, with no object, and returns nothing.
        unsafe {
            let news = NSNotification::notificationWithName_object(ns_string!("test"), None);
            let _: () = msg_send![app(), leaving: &*news];
        }
    };
    let restarts = quits();
    leave();
    leave();
    check!("only when it does, and once", restarts && u.left_behind.get() == 1);
    u.close();
    drop(e);
    spin(mtm, 0.6);
    app().apply(Settings::default());
}

// MARK: Dates

/// Finds clips by the day they were copied, from the menu of the calendar in the search
/// and by typing.
pub(super) fn dates(mtm: MainThreadMarker, dir: &Path) {
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
    let now = system::now();
    let noon = |days| system::day_start(now, days) + 12 * 3_600_000;
    // Past the pasteboard, which only knows the present.
    let mut store = Store::open(&dir.join("history.sqlite")).expect("the history");
    let clips = [
        ("adesso", now),
        ("ieri", noon(1)),
        ("la fattura", noon(5)),
        ("un preventivo", noon(20)),
        ("vecchio", noon(60)),
    ];
    for (text, at) in clips {
        let reps = vec![Representation { item: 0, uti: uti::TEXT.into(), data: text.into() }];
        let (clip, kind) = Capture { reps, ..Capture::default() }.normalize().expect("a clip");
        store.insert(&clip, kind, None, at).expect("stored");
    }
    drop(store);

    app().open_panel(false);
    let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let search = find::<NSSearchField>(&page).pop().expect("the search field");
    let menu = app().with_panel(|p| p.date_menu()).expect("the panel is open");
    let t = tr();
    let days = [t.copied, t.today, t.yesterday, t.last_week, t.last_month, t.another_day];
    check!("the calendar has a menu with the days", items(&menu).iter().map(|i| i.0.as_str()).eq(days));
    let typed = || search.stringValue().to_string();
    let count = || app().with_panel(|p| p.count());
    let choose = |index: isize| {
        menu.performActionForItemAtIndex(index);
        (typed(), count())
    };
    for (i, found) in [1, 1, 3, 4].into_iter().enumerate() {
        let date = t.dates[i];
        // Each one takes the place of the one before.
        check!(format!("choosing one types {date}"), choose(i as isize + 1) == (format!("{date} "), Some(found)));
    }
    check!("the first result is selected", app().with_panel(|p| p.selected()).flatten().is_some());
    // What comes before the selection, and what is selected.
    let caret = || {
        let r = search.currentEditor().expect("the field has the keyboard").selectedRange();
        let typed: Vec<u16> = typed().encode_utf16().collect();
        let part = |units: &[u16]| String::from_utf16_lossy(units);
        (part(&typed[..r.location]), part(&typed[r.location..r.location + r.length]))
    };
    check!("ready for a word after it", caret() == (typed(), String::new()));
    app().with_panel(|p| p.type_text(&format!("{}fattura", typed())));
    check!("which can be typed", count() == Some(1));
    check!("and stays with another date", choose(3) == (format!("{} fattura ", t.dates[2]), Some(1)));
    choose(5);
    let (before, day) = caret();
    check!(format!("another day starts from {before}{day}, to type over"), {
        typed() == format!("{before}{day} fattura ") && t.dates[0].starts_with(&before) && day == views::short_day(now)
    });
    press(mtm, 53, "\u{1b}", NSEventModifierFlags::empty());
    check!("escape clears all of it", (typed(), count()) == (String::new(), Some(5)));
    // From the calendar while a name is being written: the keyboard goes back to the search.
    app().with_panel(|p| p.select_first());
    press(mtm, 15, "r", NSEventModifierFlags::Command);
    let naming = name_field().is_some();
    choose(5);
    let back = name_field().is_none() && search.currentEditor().is_some();
    check!("also in place of a name, another day is there to type over", naming && back && caret() == (before, day));
    press(mtm, 53, "\u{1b}", NSEventModifierFlags::empty());
    // The panel knows the order of day and month in the region of the Mac.
    app().with_panel(|p| p.type_text(&format!("date:{}", views::short_day(noon(60)))));
    check!("a date can be typed too", count() == Some(1));
    app().with_panel(|p| p.type_text(&format!("date:{}", &views::file_stamp(noon(5))[..10])));
    check!("with the year as well", count() == Some(1));
    app().close_panel();
    spin(mtm, 0.05);

    // The second line: a narrow row cuts its end, so how many copies comes last.
    let mut clip = app().store().clip(app().store().rows(&Query::default(), None).expect("rows")[0].id);
    let clip = clip.as_mut().expect("the history").as_mut().expect("a clip");
    clip.app_name = Some("Safari".into());
    clip.source_url = Some("https://example.com/a".into());
    clip.copies = 2;
    let line = views::clip_subtitle(clip, clip.last_at);
    check!(format!("when comes right after the app: {line}"), {
        line == format!("Safari · {} · example.com · {}", tr().now, (tr().copied_times)(2))
    });
    // Noon in Greenwich, on 30 August, 30 December 2026 and 2 January 2027. The first one is
    // moved to noon of that day here, because east of there it may be the 31st already.
    let [august, december, january] = [1_788_091_200_000, 1_798_632_000_000, 1_798_891_200_000];
    let near = [0, 1, -1].map(|days| system::day_start(august, days) + 12 * 3_600_000);
    let august = near.into_iter().find(|at| views::file_stamp(*at).starts_with("2026-08-30")).expect("30 August");
    let before = strings::language();
    for l in Language::ALL {
        strings::speak(Some(l));
        let [same, last, full] =
            [views::when(august, december), views::when(august, january), views::full_date(august)];
        // Japanese may write 30/08/26.
        let year = |s: &str| s.contains("26");
        check!(format!("{} says the year only of other years: {same}, {last}, {full}", l.name()), {
            same.contains("30") && !year(&same) && year(&last) && year(&full)
        });
    }
    strings::speak(Some(before));
}

// MARK: Search field

/// What is really drawn in a search field, from left to right: where each part begins and
/// ends. macOS says where it would put them, whatever their cell answers.
fn drawn_in(field: &NSSearchField) -> Vec<(f64, f64)> {
    /// Parts further from each other than this, in points, are two. Letters are closer.
    const APART: f64 = 8.0;
    let all = field.bounds();
    let bitmap = field.bitmapImageRepForCachingDisplayInRect(all).expect("a bitmap");
    field.cacheDisplayInRect_toBitmapImageRep(all, &bitmap);
    let scale = bitmap.pixelsWide() as f64 / all.size.width;
    let light = |x: isize, y: isize| {
        let color = bitmap.colorAtX_y(x, y).expect("a pixel");
        let color = color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()).expect("a color");
        (color.redComponent() + color.greenComponent() + color.blueComponent()) / 3.0 * color.alphaComponent()
    };
    let pixels = |points: f64| (points * scale) as isize;
    let middle = pixels(all.size.height / 2.0);
    // Without its round ends. There is nothing between the magnifying glass and the text.
    let paper = light(pixels(40.0), middle);
    let ink = |x: isize| (middle - pixels(5.0)..middle + pixels(5.0)).any(|y| (light(x, y) - paper).abs() > 0.1);
    let mut parts: Vec<(f64, f64)> = Vec::new();
    for x in (pixels(8.0)..pixels(all.size.width - 8.0)).filter(|x| ink(*x)) {
        let (from, to) = (x as f64 / scale, (x + 1) as f64 / scale);
        match parts.last_mut().filter(|p| from - p.1 < APART) {
            Some(last) => last.1 = to,
            None => parts.push((from, to)),
        }
    }
    parts
}

/// The parts of the search field: in line with the list, and still doing their work.
pub(super) fn in_the_search(mtm: MainThreadMarker, board: &NSPasteboard) {
    const NONE: NSEventModifierFlags = NSEventModifierFlags::empty();
    app().store().clear().expect("cleared");
    let usual = Settings { position: PanelPosition::Center, ..Settings::default() };
    ["uno", "due"].iter().for_each(|s| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]));
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let field = || find::<NSSearchField>(&page()).remove(0);
    let calendar = || app().with_panel(|p| p.calendar()).flatten();
    let at = |v: &NSView| v.convertRect_toView(v.bounds(), None);
    let part = |r: NSRect| field().convertRect_toView(r, None);
    // Where the caret is before the first letter, and where the titles begin.
    let writing = || {
        let editor = field().currentEditor().and_then(|e| e.downcast::<NSTextView>().ok());
        // SAFETY: the container of a text view that is still there.
        editor.map(|e| at(&e).origin.x + unsafe { e.textContainer() }.map_or(0.0, |c| c.lineFragmentPadding()))
    };
    let title = || at(&find::<NSTextField>(&clips(&page())[0])[0]).origin.x + 2.0;

    let mut wrong = Vec::new();
    for lines in Look::LINES {
        for text_size in Look::TEXT_SIZES {
            let look = Look { lines, text_size, ..Look::default() };
            app().apply(Settings { look, ..usual.clone() });
            app().open_panel(false);
            wait(mtm, &|| clips(&page()).len() == 2);
            let (text, wanted) = (writing(), title());
            if text != Some(wanted) {
                wrong.push(format!("{lines} lines at {text_size}%: text at {text:?}, not {wanted}"));
            }
            app().close_panel();
        }
    }
    check!("what one searches is written in line with the titles", wrong.is_empty());
    wrong.iter().for_each(|w| println!("     {w}"));

    app().apply(usual.clone());
    app().open_panel(false);
    spin(mtm, 0.1);
    let days = calendar();
    check!("the search has a calendar", days.is_some());
    if let Some(days) = &days {
        let gear = app().with_panel(|p| p.gear()).flatten().expect("the gear");
        let named = days.accessibilityLabel().is_some_and(|l| l.to_string() == tr().search_by_day);
        // SAFETY: the constant is AppKit's own.
        let menu = days.accessibilityRole().is_some_and(|r| *r == *unsafe { NSAccessibilityMenuButtonRole });
        check!("which says what it is for, and that it opens a menu", named && menu);
        let on_top = page().hitTest(at(days).mid()).is_some_and(|v| v.isDescendantOf(days));
        check!("it can be clicked, inside the field", on_top && inside(at(days), at(&field())));
        check!("over the buttons at the bottom", (at(days).mid().x - at(&gear).mid().x).abs() <= 1.0);
        if HIDDEN.with(Cell::get) {
            println!("skip: the menu would show up on this screen");
        } else {
            // SAFETY: a click with no sender is allowed.
            let open = || unsafe { days.performClick(None) };
            let wanted = [tr().today, tr().yesterday, tr().last_week, tr().last_month, tr().another_day];
            check!("a click opens its menu", menu_opened_by(&open) == wanted);
        }
    }
    // The magnifying glass has no arrow: it is there only to be seen.
    check!("the magnifying glass has no menu", field().searchMenuTemplate().is_none());

    let typed = || (field().stringValue().to_string(), app().with_panel(|p| p.count()));
    let type_uno = || [(32, "u"), (45, "n"), (31, "o")].iter().for_each(|(code, s)| press(mtm, *code, s, NONE));
    let before = writing();
    type_uno();
    check!("typing finds clips", typed() == ("uno".into(), Some(1)));
    check!("the text stays in its place", before.is_some() && writing() == before);
    // Whatever the width. The clear button is drawn where it is clicked below.
    let clear = || {
        let cell = field().cell().and_then(|c| c.downcast::<NSSearchFieldCell>().ok()).expect("its cell");
        part(cell.cancelButtonRectForBounds(field().bounds()))
    };
    let near = |a: f64, b: f64| (a - b).abs() <= 1.0;
    let apart = || {
        let (drawn, clear, left) = (drawn_in(&field()), clear(), at(&field()).origin.x);
        let days = calendar().map(|b| at(&b));
        let [glass, text, button] = drawn[..] else { return false };
        // The first letter begins a little after the point where it could.
        near(left + glass.0, 20.0)
            && near(left + text.0, title() + 1.0)
            && near(left + (button.0 + button.1) / 2.0, clear.mid().x)
            && days.is_some_and(|d| clear.max().x <= d.origin.x)
    };
    check!("glass, text, clear button and calendar are in their places", apart());
    let usual_frame = frame();
    let wide = NSRect::new(usual_frame.origin, NSSize::new(usual_frame.size.width + 150.0, usual_frame.size.height));
    app().with_panel(|p| p.windows().0.setFrame_display(wide, true));
    check!("in a wider panel too", apart() && lined_up() && writing() == before);
    app().with_panel(|p| p.windows().0.setFrame_display(usual_frame, true));
    arranged(mtm);
    press(mtm, 53, "\u{1b}", NONE);
    let ready = || writing() == before && app().with_panel(|_| ()).is_some();
    check!("escape clears it, and one can type again", typed() == (String::new(), Some(2)) && ready());
    type_uno();
    let found = typed().1 == Some(1);
    hold(mtm, clear().mid(), NSSize::ZERO);
    let empty = || typed() == (String::new(), Some(2)) && ready();
    check!("and so does its button", found && wait(mtm, &empty));

    // What VoiceOver finds: the same as in any search field of the Mac.
    let native = NSSearchField::new(mtm);
    let spoken = |f: &NSSearchField| {
        f.setStringValue(ns_string!("uno"));
        let name = |what: &str| {
            let part = asked(f.cell().as_deref()?, what)?;
            asked(&part, "AXDescription")?.downcast::<NSString>().ok().map(|s| s.to_string())
        };
        [name("AXSearchButton"), name("AXClearButton")]
    };
    let names = spoken(&field());
    check!("VoiceOver finds its usual buttons", names == spoken(&native) && names[1].is_some());
    app().close_panel();
    spin(mtm, 0.05);
    app().apply(Settings::default());
}

// MARK: Names

/// Gives clips a name, in the list.
pub(super) fn naming(mtm: MainThreadMarker, board: &NSPasteboard) {
    let none = NSEventModifierFlags::empty();
    let command = NSEventModifierFlags::Command;
    let rename = || press(mtm, 15, "r", command);
    let enter = || press(mtm, 36, "\r", none);
    let escape = || press(mtm, 53, "\u{1b}", none);
    let is_open = || app().with_panel(|_| ()).is_some();
    let name = |id: i64| app().store().clip(id).expect("clip").expect("exists").name;
    let named = |id: i64, n: &str| name(id).as_deref() == Some(n);
    let written = || name_field().map(|f| f.stringValue().to_string());
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let shown = |s: &str| clips(&page()).iter().any(|c| says(c, s));
    let selected = || app().with_panel(|p| p.selected()).flatten();
    let searching = || {
        let field = find::<NSSearchField>(&page()).remove(0);
        name_field().is_none() && field.currentEditor().is_some()
    };
    let select = |nth: usize| {
        app().with_panel(|p| p.select_first());
        (0..nth).for_each(|_| press(mtm, 125, "\u{F701}", none));
    };

    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let iban = "IT60 X054 2811 1010 0000 0123 456";
    let png = painting(1600, 1000, 5, NSBitmapImageFileType::PNG);
    let page_of = |url: &'static str| (uti::CHROMIUM_SOURCE, url.as_bytes());
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, b"file:///tmp/scan.pdf")]]);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &png), page_of("https://one.example/")]]);
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"https://example.com/a")]]);
    copy(mtm, board, "Mail", &[&[(uti::TEXT, iban.as_bytes()), (uti::HTML, b"<b>IT60</b>")]]);
    let all: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();

    app().open_panel(false);
    rename();
    check!("command-R waits for a choice", name_field().is_none() && is_open());
    let menu = app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
    let item = items(&menu).iter().position(|i| i.0 == tr().rename).expect("in the menu of a clip");
    menu.performActionForItemAtIndex(item as isize);
    check!("the menu of a clip opens a field", written().as_deref() == Some("") && selected() == Some(all[0]));
    let field = name_field().expect("a field");
    check!("which shows the title it would replace", {
        field.placeholderString().is_some_and(|s| s.to_string() == iban) && field.currentEditor().is_some()
    });
    let title = find::<NSTextField>(&clips(&page())[0]).into_iter().find(|l| says(l, "")).expect("the title");
    let at = |v: &NSView| v.convertRect_toView(v.bounds(), None);
    check!("right where that was", at(&field) == at(&title));
    let usual = frame();
    let wide = NSRect::new(usual.origin, NSSize::new(usual.size.width + 90.0, usual.size.height));
    app().with_panel(|p| p.windows().0.setFrame_display(wide, true));
    check!("also when the panel is resized", {
        at(&field) == at(&title) && at(&field).size.width > 380.0 && name_field().is_some()
    });
    app().with_panel(|p| p.windows().0.setFrame_display(usual, true));
    arranged(mtm);
    write("I");
    write("BAN");
    check!(
        "typing does not search",
        written().as_deref() == Some("IBAN") && app().with_panel(|p| p.count()) == Some(4)
    );
    enter();
    check!("return gives the name", named(all[0], "IBAN") && shown("IBAN") && !shown(iban));
    check!("the panel stays, and one can search again", is_open() && searching() && selected() == Some(all[0]));
    app().with_panel(|p| p.type_text("iban"));
    check!("the name is found", selected() == Some(all[0]) && app().with_panel(|p| p.count()) == Some(1));
    app().with_panel(|p| p.type_text("x054"));
    check!("and so is what is in the clip", selected() == Some(all[0]));

    // With something in the search, and its mark in the title.
    app().with_panel(|p| p.type_text("iban"));
    let marked = || {
        spin(mtm, 0.05);
        marks(&clips(&page())[0]).len()
    };
    let before = marked();
    rename();
    check!("the marks of a search leave with the title", before == 1 && marked() == 0);
    escape();
    check!("and come back with it", marked() == 1);
    app().with_panel(|p| p.type_text("x054"));
    rename();
    check!("the name is there to be changed", written().as_deref() == Some("IBAN"));
    write("Conto");
    escape();
    check!("escape leaves it as it was", named(all[0], "IBAN") && shown("IBAN") && is_open() && searching());
    let search = find::<NSSearchField>(&page()).remove(0);
    let caret = search.currentEditor().map(|e| e.selectedRange());
    check!("and the search too", search.stringValue().to_string() == "x054" && caret == Some(NSRange::new(4, 0)));
    app().with_panel(|p| p.type_text(""));

    // Every other type.
    for (nth, n) in [(1, "Orari"), (2, "Logo"), (3, "Contratto")] {
        select(nth);
        rename();
        write(n);
        press(mtm, 48, "\t", none);
        check!(format!("{n}: tab gives the name too"), named(all[nth], n) && shown(n) && searching());
    }
    check!("the filter stays the same", app().with_panel(|p| p.count()) == Some(4));
    app().close_panel();

    // What gets pasted.
    app().use_clip(all[0], false, true);
    let board_has = |t: &str| board.dataForType(&NSString::from_str(t)).map(|d| d.to_vec());
    check!("the clip itself is pasted", {
        board_has(uti::TEXT).as_deref() == Some(iban.as_bytes())
            && board_has(uti::HTML).as_deref() == Some(&b"<b>IT60</b>"[..])
    });
    copy(mtm, board, "Notes", &[&[(uti::TEXT, iban.as_bytes())]]);
    copy(mtm, board, "Safari", &[&[(uti::PNG, &png), page_of("https://two.example/")]]);
    check!("copied again they keep their names", named(all[0], "IBAN") && named(all[2], "Logo"));
    check!("and are found by them", titles("iban").len() == 1 && titles("logo two.example").len() == 1);

    // An input method, whose Return ends a word and not the name.
    app().open_panel(false);
    select(0);
    rename();
    let compose = |s: &str| {
        let e = name_field().and_then(|f| f.currentEditor()).expect("a field");
        // SAFETY: a method of every text view, called as an input method does.
        let _: () = unsafe {
            msg_send![
                &*e,
                setMarkedText: &*NSString::from_str(s),
                selectedRange: NSRange::new(NSString::from_str(s).length(), 0),
                replacementRange: NSRange::new(NSNotFound as usize, 0)
            ]
        };
    };
    compose("じゅうしょ");
    let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
    let left = |code, chars: &str| {
        let event = key_event(&window, code, chars, none, false).expect("an event");
        app().with_panel(|p| p.key(&event)) == Some(false)
    };
    check!("while a word is composed, its keys go to the input method", {
        left(36, "\r") && left(53, "\u{1b}") && left(48, "\t") && left(125, "\u{F701}") && name_field().is_some()
    });
    write("住所");
    enter();
    check!("then return gives the name", named(all[2], "住所") && shown("住所"));
    rename();
    compose("なまえ");
    app().close_panel();
    check!("closing the panel keeps what was written", named(all[2], "なまえ"));

    // While a name is written, the rest waits.
    app().open_panel(false);
    select(1);
    rename();
    write("Banca");
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"arrivata adesso")]]);
    check!("a new copy waits", written().as_deref() == Some("Banca") && app().with_panel(|p| p.count()) == Some(4));
    press(mtm, 35, "p", command);
    press(mtm, 51, "\u{7f}", command);
    let clip = app().store().clip(all[0]).expect("clip").expect("still there");
    check!("no key does anything to the clip", !clip.pinned && written().as_deref() == Some(""));
    write("Banca");
    app().with_panel(|p| p.hover(3));
    enter();
    check!("then it is in the list, and the same clip is selected", {
        app().with_panel(|p| p.count()) == Some(5) && selected() == Some(all[0]) && named(all[0], "Banca")
    });

    // Clicks go straight to what is under the mouse: a hidden window has no keyboard,
    // and macOS would take them as a request for it.
    let click = |v: &NSView| {
        let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
        let from = at(v).mid();
        let event = |kind| {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind, from, none, 0.0, window.windowNumber(), None, 0, 1, 1.0,
            )
            .expect("an event")
        };
        NSApplication::sharedApplication(mtm).postEvent_atStart(&event(NSEventType::LeftMouseUp), false);
        page().hitTest(from).expect("something there").mouseDown(&event(NSEventType::LeftMouseDown));
        spin(mtm, 0.2);
    };
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    let last = pasted();
    rename();
    let field = name_field().expect("a field");
    click(&field);
    let caret = name_field().and_then(|f| f.currentEditor()).map(|e| e.selectedRange());
    check!("a click in the field moves the caret", caret == Some(NSRange::new(5, 0)));
    write(" mia");
    click(&clips(&page())[3]);
    check!("one on another clip ends the name, and does nothing else", {
        named(all[0], "Banca mia") && is_open() && searching() && pasted() == last && selected() == Some(all[0])
    });
    rename();
    write("Banca");
    app().with_panel(|p| p.windows().0.makeFirstResponder(Some(&find::<NSSearchField>(&page())[0])));
    spin(mtm, 0.1);
    check!("so does going to the search", named(all[0], "Banca") && searching());
    rename();
    write("Conto");
    app().with_panel(|p| p.set_filter(1));
    check!("and another filter", named(all[0], "Conto") && searching());
    app().with_panel(|p| p.set_filter(0));

    // Without a name.
    select(2);
    check!("the clip with a name is selected", selected() == Some(all[0]));
    rename();
    press(mtm, 0, "a", command);
    press(mtm, 51, "\u{7f}", none);
    enter();
    check!("an empty field gives the title back", name(all[0]).is_none() && shown(iban));
    app().close_panel();

    // In every look, and with the field out of sight.
    for lines in Look::LINES {
        for text_size in Look::TEXT_SIZES {
            app().apply(Settings { look: Look { lines, text_size, ..Look::default() }, ..app().settings() });
            app().open_panel(false);
            select(2);
            rename();
            write("Ågjy");
            let field = name_field().expect("a field");
            let needed = field.sizeThatFits(NSSize::new(1000.0, 1000.0)).height;
            let row = clips(&page()).into_iter().find(|c| at(c).origin.y <= at(&field).origin.y).expect("its row");
            // SAFETY: the superview is alive as long as the field.
            let around = unsafe { field.superview() }.expect("a box");
            let fits = needed <= field.frame().size.height && inside(at(&around), at(&row));
            check!(format!("{lines} lines at {text_size}%: the field fits its row"), fits);
            escape();
            app().close_panel();
        }
    }
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    (1..=30).for_each(|i| copy(mtm, board, "Notes", &[&[(uti::TEXT, format!("nota {i}").as_bytes())]]));
    app().open_panel(false);
    select(0);
    let first = selected().expect("a clip");
    rename();
    write("Lontano");
    let list = page().subviews().iter().find_map(|v| v.downcast::<NSScrollView>().ok()).expect("the list");
    let scroll = |y: f64| {
        list.contentView().scrollToPoint(NSPoint::new(0.0, y));
        list.reflectScrolledClipView(&list.contentView());
        spin(mtm, 0.2);
    };
    scroll(800.0);
    scroll(0.0);
    write("!");
    enter();
    check!("scrolling loses nothing", name(first).is_some_and(|n| n.starts_with("Lontano")) && searching());
    app().close_panel();
    spin(mtm, 0.1);
    app().apply(Settings::default());
}
