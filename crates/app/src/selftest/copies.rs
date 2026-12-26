//! What is copied, from which app, and what is never kept.

use super::helpers::{
    Item, OtherApp, PASSWORD_PAGE, copy, cut, find, items, look_at_board, made_anew, meddle, new_colors, origin,
    painting, pause, press, preview, says, see_preview, shoot, spin, titles, wait, wait_long, write_items,
};
use super::{FAILED, HELD, LATER, PATIENCE, STORING, UNSEEN};
use crate::app::app;
use crate::prefs::Prefs;
use crate::strings::{Language, tr};
use crate::trouble::Trouble;
use crate::views::MenuIcon;
use crate::{sounds, strings, system, views, voice};
use copylatch_core::{Kind, PanelPosition, Query, Settings, uti};
use objc2::rc::{Retained, autoreleasepool};
use objc2::{MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAppearance, NSApplication, NSBitmapImageFileType, NSButton, NSEventModifierFlags, NSMenu,
    NSPasteboard, NSPasteboardItem, NSPasteboardItemDataProvider, NSTextField, NSTextView,
};
use objc2_foundation::{NSArray, NSData, NSNotification, NSObject, NSObjectProtocol, NSString, ns_string};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

// MARK: Behaviour

/// Nothing is heard: the self-tests stop just before playing.
fn sounds(prefs: &Prefs) {
    for s in sounds::ALL.iter().chain([sounds::DONE]) {
        let seconds = s.load().map_or(0.0, |s| s.duration());
        check!(format!("sound {}: {seconds:.2} s", s.id), seconds > 0.02 && seconds < 2.0);
    }
    check!("their names are their own", sounds::ALL.iter().enumerate().all(|(i, s)| sounds::position(s.id) == i));
    let nearest = |id| sounds::ALL[sounds::position(id)].id;
    check!("those that are gone become the nearest", {
        ["maple", "drop", "paper", "glide", "bass", "felt", "bloom", "link"].map(nearest)
            == ["bubble", "dot", "latch", "latch", "pulse", "pulse", "pop", "pop"]
    });
    check!("an unknown sound becomes the first", sounds::position("from the future") == 0);

    check!("no sound to choose while they are off", !prefs.can_choose_sound() && app().last_sound().is_none());
    prefs.click_sound(true);
    check!("turning sounds on plays the current one", app().settings().sound && app().last_sound() == Some("pop"));
    let device = sounds::effects_device().map(|d| d.to_string());
    check!("on the device of the sound effects", app().last_device() == device);
    println!("     which this Mac {}", if device.is_some() { "has" } else { "does not have" });
    let mut id = "";
    let chosen = sounds::ALL.iter().enumerate().all(|(i, s)| {
        prefs.choose_sound(i);
        id = s.id;
        app().settings().sound_name == id && app().last_sound() == Some(id)
    });
    check!("choosing a sound saves and plays it", chosen);
    check!("the menu is on only with the sounds", prefs.can_choose_sound());
    prefs.click_sound(false);
    check!("turning them off keeps the choice", !prefs.can_choose_sound() && app().settings().sound_name == id);
}

pub(super) fn behaviour(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let none = NSEventModifierFlags::empty();
    let command = NSEventModifierFlags::Command;
    let shift = NSEventModifierFlags::Shift;
    let mode = std::fs::metadata(dir).expect("folder").permissions().mode() & 0o777;
    check!("history folder is private", mode == 0o700);

    copy(mtm, board, "Notes", &[&[(uti::TEXT, "Prima nota".as_bytes())]]);
    check!("text is stored", titles("") == ["Prima nota"]);
    check!("source app is searchable", titles("app:notes").len() == 1 && titles("app:mail").is_empty());

    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"hunter2"), ("org.nspasteboard.ConcealedType", b"")]]);
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"temp"), ("org.nspasteboard.TransientType", b"")]]);
    check!("private content is not stored", titles("").len() == 1);

    app().apply(Settings { ignored_apps: vec!["com.apple.mail".into()], ..app().settings() });
    copy(mtm, board, "Mail", &[&[(uti::TEXT, b"dalla posta")]]);
    check!("ignored app is not stored", titles("").len() == 1);

    pause(true);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"in pausa")]]);
    pause(false);
    look_at_board(mtm, "Notes");
    check!("nothing is stored while paused, nor right after", titles("").len() == 1);

    let tiff = painting(1600, 1000, 1, NSBitmapImageFileType::TIFF);
    copy(mtm, board, "Safari", &[&[(uti::TIFF, &tiff), (uti::CHROMIUM_SOURCE, b"https://example.com/foto")]]);
    let image = app().store().rows(&Query::default(), Some(Kind::Image)).expect("rows");
    check!("image is stored", image.len() == 1);
    if let Some(r) = image.first() {
        let clip = app().store().clip(r.id).expect("clip").expect("exists");
        let data = app().store().image(r.id).expect("image").expect("exists");
        check!("image size is right", clip.size == Some((1600, 1000)));
        check!("TIFF is compressed to PNG", data.uti == uti::PNG && data.data.len() * 10 < tiff.len());
        check!("source page is kept", clip.source_url.as_deref() == Some("https://example.com/foto"));
        check!("thumbnail is made", app().store().thumbnail(r.id).expect("thumb").is_some_and(|t| t.len() < 40_000));
        let files = app().image_files(r.id, 0);
        let same = |f: &PathBuf| std::fs::read(f).is_ok_and(|d| d == data.data);
        check!("dragged image becomes a file", files.len() == 1 && files.iter().all(same));
    }

    let urls: Vec<String> = ["uno.pdf", "due file.txt"]
        .iter()
        .map(|n| {
            let path = dir.join(n);
            std::fs::write(&path, n).expect("sample file");
            format!("file://{}", path.display()).replace(' ', "%20")
        })
        .collect();
    copy(mtm, board, "Finder", &[&[(uti::FILE_URL, urls[0].as_bytes())], &[(uti::FILE_URL, urls[1].as_bytes())]]);
    check!("files are stored together", titles("tipo:file") == ["uno.pdf, due file.txt"]);

    let html = b"<b>Testo</b> ricco";
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"Testo ricco"), (uti::HTML, html)]]);

    // Panel and keyboard.
    app().open_panel(false);
    spin(mtm, 0.3);
    check!("panel shows every clip", app().with_panel(|p| p.count()) == Some(4));
    app().with_panel(|p| p.select_first());
    check!("preview is shown", preview(mtm).is_some());
    let first = app().with_panel(|p| p.selected()).flatten();
    press(mtm, 125, "\u{F701}", none);
    let second = app().with_panel(|p| p.selected()).flatten();
    check!("arrow moves the selection", first.is_some() && second.is_some() && first != second);
    press(mtm, 126, "\u{F700}", none);
    press(mtm, 126, "\u{F700}", none);
    let last = app().with_panel(|p| p.selected()).flatten();
    press(mtm, 125, "\u{F701}", none);
    check!("selection wraps around", last != first && app().with_panel(|p| p.selected()).flatten() == first);

    app().with_panel(|p| p.type_text("prima"));
    check!("search filters the list", app().with_panel(|p| p.count()) == Some(1));
    press(mtm, 53, "\u{1b}", none);
    check!("escape clears the search first", app().with_panel(|p| p.count()) == Some(4));
    press(mtm, 48, "\t", none);
    check!("tab moves to the text filter", app().with_panel(|p| p.count()) == Some(2));
    press(mtm, 48, "\t", shift);
    // Whoever runs the tests may move the mouse over the panel.
    let before = app().with_panel(|p| p.selected());
    app().with_panel(|p| (0..8).for_each(|row| p.hover(row)));
    check!("the real pointer does not disturb the tests", app().with_panel(|p| p.selected()) == before);

    press(mtm, 36, "\r", none);
    spin(mtm, 0.1);
    check!("by default choosing only copies", app().with_panel(|_| ()).is_none() && app().times_pasted() == 0);
    app().apply(Settings { paste_directly: true, ..app().settings() });
    app().open_panel(false);
    spin(mtm, 0.1);

    press(mtm, 36, "\r", shift);
    spin(mtm, 0.1);
    let types: Vec<String> = board.types().map(|t| t.iter().map(|t| t.to_string()).collect()).unwrap_or_default();
    check!(
        "shift-return copies plain text only",
        types.iter().any(|t| t == uti::TEXT) && !types.iter().any(|t| t == uti::HTML)
    );
    check!("choosing closes the panel and pastes", app().with_panel(|_| ()).is_none() && app().times_pasted() == 1);
    look_at_board(mtm, "Notes");
    check!("our own copy is not stored again", titles("").len() == 4);

    app().open_panel(false);
    spin(mtm, 0.1);
    press(mtm, 36, "\r", none);
    let rich = board.dataForType(&NSString::from_str(uti::HTML)).map(|d| d.to_vec());
    check!("return keeps the formatting", rich.as_deref() == Some(&html[..]));

    app().open_panel(false);
    spin(mtm, 0.1);
    press(mtm, 21, "4", command);
    let text = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    check!("command-4 uses the fourth clip", text.as_deref() == Some("Prima nota"));
    check!("a used clip moves to the top", titles("").first().map(String::as_str) == Some("Prima nota"));

    app().open_panel(false);
    spin(mtm, 0.1);
    app().with_panel(|p| p.select_first());
    press(mtm, 125, "\u{F701}", none);
    press(mtm, 35, "p", command);
    let pinned =
        |q: &str| app().store().rows(&Query::parse(q), None).expect("rows").iter().filter(|r| r.pinned).count();
    check!("command-P pins", pinned("") == 1 && titles("")[0] == "Testo ricco");
    press(mtm, 35, "p", command);
    check!("and unpins", pinned("") == 0);
    let before = titles("").len();
    press(mtm, 51, "\u{7f}", command);
    check!("command-delete removes the clip", titles("").len() == before - 1 && titles("ricco").is_empty());
    check!("another clip is selected", app().with_panel(|p| p.selected()).flatten().is_some());
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"arrivata adesso")]]);
    check!("an open panel updates itself", app().with_panel(|p| p.count()) == Some(before));
    press(mtm, 53, "\u{1b}", none);
    check!("escape closes", app().with_panel(|_| ()).is_none());

    let files = app().store().rows(&Query::default(), Some(Kind::File)).expect("rows")[0].id;
    app().use_clip(files, false, true);
    let back: Vec<String> = board
        .pasteboardItems()
        .map(|i| {
            i.iter()
                .filter_map(|i| i.stringForType(&NSString::from_str(uti::FILE_URL)))
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default();
    check!("all the files are pasted back", back == urls);

    let before = titles("").len();
    app().apply(Settings { max_mb: 1, text_days: 1, ..app().settings() });
    copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(300, 200, 9, NSBitmapImageFileType::PNG))]]);
    check!("changing a limit deletes nothing right away", titles("").len() == before + 1);

    app().open_settings();
    for tab in 0..4 {
        if let Some(p) = app().prefs() {
            p.select_tab(tab);
        }
        spin(mtm, 0.1);
    }
    check!("settings open", app().prefs().is_some_and(|p| p.window().isVisible()));
    if let Some(p) = app().prefs() {
        p.click_allow();
    }
    check!("the button asks for the permission to paste", app().permission_requests() == 1);
    if let Some(p) = app().prefs() {
        p.select_tab(0);
        let height = |on: bool| {
            app().apply(Settings { paste_directly: on, ..app().settings() });
            p.refresh();
            spin(mtm, 0.5);
            p.window().frame().size.height
        };
        let (on, off) = (height(true), height(false));
        check!(format!("the permission appears only when pasting is on ({on}, {off})"), on > off + 15.0);
    }
    if let Some(p) = app().prefs() {
        sounds(&p);
        p.window().close();
    }
    spin(mtm, 0.1);
    check!("settings are freed when closed", app().prefs().is_none());
}

/// Copies made of several steps or several things.
pub(super) fn odd_copies(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
    let kinds = |id: i64| -> Vec<(u32, String)> {
        app().store().representations(id).expect("contents").into_iter().map(|r| (r.item, r.uti)).collect()
    };
    let newest = || app().store().rows(&Query::default(), None).expect("rows").first().map(|r| r.id);

    // Only the first step changes the count of the pasteboard.
    board.clearContents();
    look_at_board(mtm, "Notes");
    board.setString_forType(ns_string!("in due tempi"), &NSString::from_str(uti::TEXT));
    look_at_board(mtm, "Notes");
    check!("a copy still being written is not missed", titles("") == ["in due tempi"]);
    board.clearContents();
    pause(true);
    board.setString_forType(ns_string!("in pausa"), &NSString::from_str(uti::TEXT));
    look_at_board(mtm, "Notes");
    pause(false);
    look_at_board(mtm, "Notes");
    check!("unless Copylatch is paused", titles("pausa").is_empty());

    // SAFETY: plain initializer.
    let slow: Retained<SlowApp> = unsafe { msg_send![SlowApp::alloc(mtm), init] };
    let promise = |kinds: &[&str], given: Item| {
        let item = NSPasteboardItem::new();
        let kinds: Vec<_> = kinds.iter().map(|k| NSString::from_str(k)).collect();
        item.setDataProvider_forTypes(
            objc2::runtime::ProtocolObject::from_ref(&*slow),
            &NSArray::from_retained_slice(&kinds),
        );
        for (kind, data) in given {
            item.setData_forType(&NSData::with_bytes(data), &NSString::from_str(kind));
        }
        board.clearContents();
        board.writeObjects(&NSArray::from_retained_slice(&[objc2::runtime::ProtocolObject::from_retained(item)]));
        look_at_board(mtm, "Safari");
    };
    promise(&[uti::TEXT], &[]);
    let read = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    check!("the slow app was asked", read.as_deref() == Some("hunter3"));
    check!("content found to be private while reading is not stored", titles("hunter3").is_empty());
    promise(&[uti::HTML], &[]);
    check!("nor is one whose page is found then to keep passwords", titles("hunter3").is_empty());
    promise(&[uti::TEXT, uti::CHROMIUM_SOURCE], &[]);
    let asked = crate::pasteboard::types(board).iter().any(|t| t == "org.nspasteboard.ConcealedType");
    check!("with an address that never comes, the contents are not even asked for", !asked);

    let before = titles("").len();
    promise(&[uti::RTF], &[(uti::TEXT, b"arrivata prima")]);
    check!("a copy replaced while it is read is thrown away", titles("").len() == before);
    look_at_board(mtm, "Notes");
    check!("and the one that took its place is stored", titles("")[0] == "arrivata dopo");

    let page = |url: &'static [u8]| (uti::CHROMIUM_SOURCE, url);
    copy(mtm, board, "Chrome", &[&[(uti::TEXT, b"hunter4"), page(PASSWORD_PAGE)]]);
    copy(mtm, board, "Chrome", &[&[(uti::TEXT, b"hunter4")], &[(uti::TEXT, b"hunter5"), page(PASSWORD_PAGE)]]);
    check!("a password copied from an extension is not stored", titles("hunter").is_empty());
    let other = page(b"chrome-extension://abcdefghijklmnopabcdefghijklmnop/index.html");
    copy(mtm, board, "Chrome", &[&[(uti::TEXT, b"da un'altra estensione"), other]]);
    check!("what other extensions copy is", titles("estensione").len() == 1);

    // Two pixels that macOS can read, but not in a format that is copied.
    let mut bmp = b"BM\x3e\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x02\0\0\0\x01\0\0\0\x01\0\x18\0".to_vec();
    bmp.resize(62, 0);
    let before = titles("").len();
    copy(mtm, board, "Preview", &[&[(uti::PNG, &bmp)]]);
    check!("an image that is not what it says is not stored", titles("").len() == before);
    copy(mtm, board, "Preview", &[&[(uti::PNG, &bmp), (uti::TEXT, b"https://example.com/finta")]]);
    let id = newest().expect("a clip");
    check!("and what comes with it is", titles("finta").len() == 1 && kinds(id) == [(0, uti::TEXT.to_string())]);
    let good = painting(64, 64, 5, NSBitmapImageFileType::TIFF);
    copy(mtm, board, "Preview", &[&[(uti::PNG, &bmp), (uti::TIFF, &good)]]);
    let image = app().store().image(newest().expect("a clip")).expect("image");
    check!("a good format next to a false one is used", image.is_some_and(|i| i.data.starts_with(b"\x89PNG")));
    let huge = crate::images::huge_tiff();
    copy(mtm, board, "Preview", &[&[(uti::TIFF, &huge)]]);
    let id = newest().expect("a clip");
    let same = app().store().image(id).expect("image").is_some_and(|r| r.uti == uti::TIFF && r.data == huge);
    check!("a huge TIFF is kept as it is", same && app().store().thumbnail(id).expect("thumb").is_none());
    app().open_panel(false);
    app().with_panel(|p| p.select_first());
    check!("and has a preview without the picture", preview(mtm).is_some());
    app().close_panel();
    spin(mtm, 0.05);

    let [one, two] = [1, 2].map(|seed| painting(300, 200, seed, NSBitmapImageFileType::TIFF));
    copy(mtm, board, "Preview", &[&[(uti::TIFF, &one)], &[(uti::TIFF, &two)]]);
    let both = newest().expect("a clip");
    let png = |item| (item, uti::PNG.to_string());
    check!("two pictures are kept, both compressed", kinds(both) == [png(0), png(1)]);
    app().use_clip(both, false, false);
    check!("and pasted back", board.pasteboardItems().is_some_and(|i| i.len() == 2));
    copy(mtm, board, "Preview", &[&[(uti::TIFF, &one)]]);
    check!("the first one alone is another clip", newest() != Some(both));

    let id = newest().expect("a clip");
    let files: Vec<PathBuf> = [both, id].iter().flat_map(|id| app().image_files(*id, 0)).collect();
    let names: Vec<_> = files.iter().filter_map(|f| f.file_name()).map(|n| n.to_string_lossy()).collect();
    let dated = |n: &str| n.starts_with(&format!("{} 20", tr().image));
    check!("dragged pictures are named after the date", names.len() == 3 && names.iter().all(|n| dated(n)));
    check!("and the second of a clip has a number", names[1].ends_with(" 2.png") && !names[2].ends_with(" 2.png"));
    let here = || files.iter().map(|f| f.exists()).collect::<Vec<_>>();
    app().delete(&[id]);
    check!("deleting a clip deletes its file too", here() == [true, true, false]);
    app().clear();
    check!("and so does clearing the history", titles("").is_empty() && here() == [false; 3]);

    // A row of the list can only give one thing: the others join it when the drag begins.
    let files = ["file:///tmp/uno.pdf", "file:///tmp/Cartella/", "file:///tmp/Makefile"];
    let items = files.map(|f| [(uti::FILE_URL, f.as_bytes())]);
    copy(mtm, board, "Finder", &items.each_ref().map(|i| &i[..]));
    copy(mtm, board, "Preview", &[&[(uti::TIFF, &one)], &[(uti::TIFF, &two)]]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"una")], &[(uti::TEXT, b"due")]]);
    app().open_panel(false);
    let dragged =
        |row| app().with_panel(|p| p.drag(row, board)).map(|()| board.pasteboardItems().map_or(0, |i| i.len()));
    check!(
        "dragging a text gives its text",
        dragged(1) == Some(1) && {
            board.stringForType(&NSString::from_str(uti::TEXT)).is_some_and(|s| s.to_string() == "una\ndue")
        }
    );
    check!("dragging two pictures gives two files", dragged(2) == Some(2));
    check!(
        "dragging three files gives them all",
        dragged(3) == Some(3) && {
            let items = board.pasteboardItems().expect("items");
            let urls = items.iter().filter_map(|i| i.stringForType(&NSString::from_str(uti::FILE_URL)));
            urls.map(|u| u.to_string()).eq(files)
        }
    );
    check!("and a title gives nothing", dragged(0) == Some(0));
    app().close_panel();
    spin(mtm, 0.05);
}

// MARK: Slow apps

define_class!(
    // SAFETY: NSObject has no subclassing requirements and SlowApp has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchSlowApp"]
    /// Hands over a password when asked, and only then says that it is one: with the
    /// marker for a text, with the address of the page for HTML. Asked for an address, it
    /// gives nothing. For RTF, another copy takes the place of its own.
    struct SlowApp;

    unsafe impl NSObjectProtocol for SlowApp {}

    unsafe impl NSPasteboardItemDataProvider for SlowApp {
        #[unsafe(method(pasteboard:item:provideDataForType:))]
        fn provide(&self, board: Option<&NSPasteboard>, item: &NSPasteboardItem, kind: &NSString) {
            let (marker, data) = match kind.to_string().as_str() {
                uti::CHROMIUM_SOURCE => return,
                uti::HTML => (uti::CHROMIUM_SOURCE, PASSWORD_PAGE),
                _ => ("org.nspasteboard.ConcealedType", &b""[..]),
            };
            item.setData_forType(&NSData::with_bytes(b"hunter3"), kind);
            if kind.to_string() == uti::RTF {
                return write_items(board.expect("a pasteboard"), &[&[(uti::TEXT, b"arrivata dopo")]]);
            }
            if let Some(b) = board {
                b.setData_forType(Some(&NSData::with_bytes(data)), &NSString::from_str(marker));
            }
        }
    }
);

/// Puts something on the pasteboard and does not look at it.
fn copy_only(board: &NSPasteboard, items: &[Item]) {
    std::thread::sleep(std::time::Duration::from_millis(2));
    autoreleasepool(|_| write_items(board, items));
}

/// Apps that take their time to hand over what they have copied, or never do.
pub(super) fn slow_apps(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let text = |s: &str| copy_only(board, &[&[(uti::TEXT, s.as_bytes())]]);
    let look = || autoreleasepool(|_| app().check_pasteboard(origin("Excel")));
    // Time for the thread to do all it can: to answer, or to ask an app that is slow.
    let answered = || {
        look();
        std::thread::sleep(std::time::Duration::from_millis(500));
    };
    // As the timer does, until something happens.
    let soon = |what: &dyn Fn() -> bool| {
        (0..200).any(|_| {
            look();
            what() || {
                spin(mtm, 0.05);
                false
            }
        })
    };
    let late = || app().troubles().has(Trouble::Late);
    let footer = || app().with_panel(|p| p.footer_text()).unwrap_or_default();
    let quiet = || soon(&|| app().pending() == 0);
    text("prima");
    check!("a copy is stored by itself", soon(&|| titles("") == ["prima"]));

    PATIENCE.set(0.5);
    let beeps = app().beeps();
    let slow = OtherApp::copies(board, "text", 3.0, "lenta");
    let start = std::time::Instant::now();
    look();
    app().open_panel(false);
    let took = start.elapsed().as_secs_f64();
    let open = app().with_panel(|_| ()).is_some() && app().pending() == 1;
    check!(format!("an app that takes 3 s does not stop the panel, which opened in {:.0} ms", took * 1000.0), {
        open && took < 2.0 && titles("") == ["prima"]
    });
    check!("nothing is said at once", !late() && footer() != tr().copy_not_saved);
    check!("then that the copy was not saved", soon(&late) && footer() == tr().copy_not_saved);
    check!("in the tip too, without a warning or a sound", {
        app().tip().contains(tr().copy_not_saved) && app().icon() != MenuIcon::NotSaved && app().beeps() == beeps
    });
    check!("when it comes it is stored", soon(&|| titles("") == ["lenta", "prima"]));
    check!("and nothing is said any more", !late() && footer() != tr().copy_not_saved && quiet());
    app().close_panel();
    spin(mtm, 0.05);
    drop(slow);

    let mut stuck = vec![OtherApp::copies(board, "text", 1000.0, "mai")];
    answered();
    text("dopo");
    check!(
        "another copy does not wait for an app that hangs",
        soon(&|| titles("")[0] == "dopo") && app().pending() == 1
    );
    for _ in 0..3 {
        stuck.push(OtherApp::copies(board, "text", 1000.0, "mai"));
        answered();
    }
    check!("up to four of them are waited for", app().waiting() == 4 && !late());
    text("quinta");
    look();
    check!("with those, the next copy is not saved, and one can tell", late() && app().waiting() == 4);
    stuck.clear();
    check!("once they have quit nobody waits for them", wait_long(mtm, &|| app().pending() == 0));
    text("sesta");
    check!("and copies are saved again", soon(&|| titles("")[0] == "sesta") && !late());

    let page = OtherApp::copies(board, "page", 1.5, std::str::from_utf8(PASSWORD_PAGE).expect("an address"));
    let said = Cell::new(false);
    let read = soon(&|| {
        said.set(said.get() || late());
        app().pending() == 0
    });
    check!("of what may be a password nothing is said, nor stored", read && !said.get() && titles("hunter").is_empty());
    drop(page);

    let slow = OtherApp::copies(board, "text", 1.0, "cancellata");
    look();
    app().clear();
    check!("what was being read when the history was cleared is not stored", quiet() && titles("").is_empty());
    drop(slow);

    // "Skip the next copy", with a text that one has to read to know whether it is empty.
    let skip = || app().pause_until(Settings::UNTIL_NEXT_COPY);
    PATIENCE.set(3.0);
    text("da saltare");
    skip();
    text("da saltare davvero");
    look();
    text("da salvare");
    look();
    check!(
        "the copy after the one left out is not lost",
        soon(&|| !app().paused() && app().pending() == 0) && {
            // Whether the first one was read before the second took its place is a matter of luck.
            titles("").is_empty() || titles("") == ["da salvare"]
        }
    );
    PATIENCE.set(0.5);
    skip();
    let slow = OtherApp::copies(board, "text", 1.0, "da saltare piano");
    look();
    app().clear();
    check!("also a slow one, and after the history was cleared", soon(&|| !app().paused()) && titles("").is_empty());
    drop(slow);
    skip();
    let slow = OtherApp::copies(board, "text", 1000.0, "mai");
    look();
    check!("without an answer the pause goes on", app().paused() && app().pending() == 1);
    text("segreto");
    look();
    check!("and the next copy waits", app().paused() && titles("segreto").is_empty());
    check!("then it is the one left out", soon(&|| !app().paused()) && titles("segreto").is_empty());
    text("ultima");
    check!("and the one after it is stored", soon(&|| titles("") == ["ultima"]) && titles("segreto").is_empty());
    drop(slow);
    check!("nobody waits any more", wait_long(mtm, &|| app().pending() == 0));
    PATIENCE.set(3.0);

    skip();
    let program = OtherApp::copies(board, "passing", 0.0, "di passaggio");
    look();
    check!("a text that turns out to be there for a moment does not end the pause", quiet() && app().paused());
    drop(program);
    text("segreto");
    check!("the next one is still left out", soon(&|| !app().paused()) && titles("segreto").is_empty());
    check!("nobody is left", quiet());

    let add = |kind: &str, data: &[u8]| {
        board.setData_forType(Some(&NSData::with_bytes(data)), &NSString::from_str(kind));
    };
    skip();
    text("di passaggio");
    answered();
    add("org.nspasteboard.TransientType", b"");
    check!("not even when it says so after the last look", quiet() && app().paused());
    pause(false);

    text("hunter7");
    answered();
    add(uti::CHROMIUM_SOURCE, PASSWORD_PAGE);
    check!("nor is a password stored if its page comes after the last look", quiet() && titles("hunter").is_empty());
    text("da una pagina");
    answered();
    add(uti::CHROMIUM_SOURCE, b"https://example.com/tardi");
    let newest = || app().store().rows(&Query::default(), None).expect("rows").first().map(|r| r.id);
    let page = |id: i64| app().store().clip(id).expect("clip").and_then(|c| c.source_url);
    check!(
        "an ordinary page is, with its address",
        quiet() && titles("pagina") == ["da una pagina"] && {
            newest().and_then(page).as_deref() == Some("https://example.com/tardi")
        }
    );

    for unseen in [("count", 0), ("item", 2), ("formats", 2), ("flags", 2)] {
        *UNSEEN.lock().expect("a lock") = Some(unseen);
        copy_only(board, &[&[(uti::TEXT, b"meta visibile")], &[(uti::TEXT, b"meta nascosta")]]);
        look();
        let read = quiet();
        *UNSEEN.lock().expect("a lock") = None;
        check!(format!("a copy that cannot be looked at whole is not stored: {}", unseen.0), {
            read && titles("meta").is_empty()
        });
    }

    // While one is being stored, somebody copies in an app to be ignored, now in front.
    app().apply(Settings { ignored_apps: vec!["com.apple.mail".into()], ..app().settings() });
    text("lunga da scrivere");
    answered();
    let other = app().board().retain();
    STORING.set(Some(Box::new(move || write_items(&other, &[&[(uti::TEXT, b"riservata")]]))));
    look();
    check!("a copy is stored while another one comes", titles("")[0] == "lunga da scrivere");
    autoreleasepool(|_| app().check_pasteboard(origin("Mail")));
    check!("which belongs to the app that is there then", quiet() && titles("riservata").is_empty());

    text("da riusare");
    let id = soon(&|| titles("")[0] == "da riusare").then(newest).flatten().expect("a clip");
    let copies = || app().store().clip(id).expect("clip").expect("exists").copies;
    skip();
    text("saltata");
    answered();
    app().use_clip(id, false, false);
    check!("a clip chosen before the answer is not taken for a copy", {
        soon(&|| !app().paused()) && quiet() && copies() == 1 && titles("saltata").is_empty()
    });

    // The same from another app, which says it when the thread has already answered.
    for (kind, late) in [
        ("late", uti::CHROMIUM_SOURCE),
        ("late", "org.nspasteboard.ConcealedType"),
        ("late, two", uti::CHROMIUM_SOURCE),
    ] {
        let program = OtherApp::copies(board, kind, 1.0, late);
        look();
        std::thread::sleep(std::time::Duration::from_millis(1500));
        check!(format!("a password is not stored if another app says it late: {kind}, {late}"), {
            quiet() && titles("hunter").is_empty()
        });
        drop(program);
    }

    app().apply(Settings { save_images: false, ..app().settings() });
    let picture = painting(8, 8, 3, NSBitmapImageFileType::PNG);
    copy_only(board, &[&[(uti::TEXT, b"https://example.com/foto"), (uti::PNG, &picture)]]);
    answered();
    app().apply(Settings { save_images: true, ..app().settings() });
    add(uti::CHROMIUM_SOURCE, b"https://example.com/pagina");
    check!(
        "what is read again is saved as it was to be saved then",
        quiet() && {
            let clip = newest().and_then(|id| app().store().clip(id).expect("clip")).expect("exists");
            clip.kind == Kind::Link && clip.source_url.as_deref() == Some("https://example.com/pagina")
        }
    );

    // The first of two copies of the same text is ready after the second.
    let clip = |id: i64| app().store().clip(id).expect("clip").expect("exists");
    // This one has been read, and takes its time to be ready.
    let held = || {
        HELD.store(board.changeCount(), Relaxed);
        answered();
    };
    text("uguale");
    held();
    copy_only(board, &[&[(uti::TEXT, b"uguale"), (uti::HTML, b"<b>uguale</b>")]]);
    let id = soon(&|| titles("")[0] == "uguale").then(newest).flatten().expect("a clip");
    // As if minutes had gone by.
    let later = system::now() + 120_000;
    app().store().touch(id, later).expect("moved");
    HELD.store(0, Relaxed);
    check!("an older copy that took minutes does not take back a newer one", {
        quiet() && clip(id).copies == 2 && clip(id).last_at == later && app().store().is_formatted(id).expect("read")
    });
    text("uguale");
    held();
    app().use_clip(id, false, false);
    let used = clip(id).last_at;
    HELD.store(0, Relaxed);
    check!("nor a clip that was chosen meanwhile", {
        quiet() && clip(id).copies == 3 && clip(id).last_at == used && app().store().is_formatted(id).expect("read")
    });
    copy_only(board, &[&[(uti::TEXT, b"uguale")]]);
    check!(
        "a copy made after it does",
        soon(&|| clip(id).copies == 4) && !app().store().is_formatted(id).expect("read")
    );

    let old: Vec<u8> =
        [0xff, 0xfe].into_iter().chain("in UTF-16, però".encode_utf16().flat_map(u16::to_le_bytes)).collect();
    copy(mtm, board, "Notes", &[&[("public.utf16-external-plain-text", &old)]]);
    check!("a text that only comes in UTF-16 is stored", titles("")[0] == "in UTF-16, però");
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
}

// MARK: Copies that are not kept

/// Pauses chosen from the menus, and how they end.
pub(super) fn pausing(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
    let t = tr();
    let (menu, title) = (app().pause_menu(), |i: &(String, String, String)| i.0.clone());
    let choices = [t.for_next_copy, t.for_15_minutes, t.for_1_hour, t.until_tomorrow, t.until_resumed];
    check!("a pause can last as one likes", items(&menu).iter().map(title).eq(choices));
    let pause = app().icon_menu().itemAtIndex(2).expect("an item");
    let same = pause.submenu().is_some_and(|m| items(&m) == items(&menu));
    check!("also from the menu of the icon", same && pause.title().to_string() == t.pause);

    app().open_panel(false);
    let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let (minute, until) = (60_000, || app().settings().paused_until);
    for (index, minutes) in [(1, 15), (2, 60)] {
        let now = system::now();
        menu.performActionForItemAtIndex(index as isize);
        let text = (t.paused_until)(&views::time(until()));
        check!(
            format!("{}: {text}", choices[index]),
            says(&page, &text) && { app().paused() && (0..minute).contains(&(until() - now - minutes * minute)) }
        );
    }
    menu.performActionForItemAtIndex(3);
    let night = (until() - system::now()) / minute;
    check!(format!("until tomorrow is {night} minutes away"), (2 * 60 - 1..=27 * 60).contains(&night));
    app().pause_until(system::now() + 13 * 60 * minute);
    check!("far away, it says tomorrow", says(&page, t.paused_until_tomorrow));
    menu.performActionForItemAtIndex(4);
    app().resume_if_due();
    check!("the last one does not end by itself", app().paused() && says(&page, t.paused));
    let icon = app().icon_menu();
    check!("the menu of the icon says how to end it", title(&items(&icon)[2]) == t.resume);
    icon.performActionForItemAtIndex(2);
    check!("and does", !app().paused() && !says(&page, t.paused));

    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"prima")]]);
    app().pause_until(system::now() + minute);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"durante")]]);
    app().resume_if_due();
    check!("a pause lasts until its end", app().paused());
    // The time passes, and the panel opens just before the timer notices.
    app().apply(Settings { paused_until: system::now(), ..app().settings() });
    look_at_board(mtm, "Notes");
    check!("then nothing copied meanwhile gets in", titles("") == ["prima"]);
    app().resume_if_due();
    look_at_board(mtm, "Notes");
    check!("not even once it is over", !app().paused() && titles("") == ["prima"]);
    copy(mtm, board, "Notes", &[&[(uti::TEXT, b"dopo")]]);
    check!("and what comes next does", titles("") == ["dopo", "prima"]);
    app().close_panel();
    spin(mtm, 0.05);
}

/// The pause that ends with the next copy, and what counts as one.
pub(super) fn skipping(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    app().apply(Settings { ignored_apps: vec!["com.apple.mail".into()], ..Settings::default() });
    let text = |from: &str, text: &str| copy(mtm, board, from, &[&[(uti::TEXT, text.as_bytes())]]);
    let marked = |marker: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, b"segnata"), (marker, b"")]]);
    let skip = || app().pause_menu().performActionForItemAtIndex(0);
    let waiting = || {
        app().open_panel(false);
        let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
        let (says, waits) = (says(&page, tr().paused_for_next_copy), app().paused());
        app().close_panel();
        check!("the panel agrees", says == waits);
        waits
    };
    text("Notes", "prima");
    let first = app().store().rows(&Query::default(), None).expect("rows")[0].id;

    skip();
    app().resume_if_due();
    check!("the next copy can be left out", waiting());
    let kept = app().store().settings().expect("settings").paused_until;
    check!("also after a restart", kept == Settings::UNTIL_NEXT_COPY);
    app().use_clip(first, false, false);
    look_at_board(mtm, "Notes");
    check!("choosing a clip is not a copy", waiting());
    board.clearContents();
    look_at_board(mtm, "Notes");
    check!("nor is emptying the pasteboard", waiting());
    board.setString_forType(ns_string!("segreto"), &NSString::from_str(uti::TEXT));
    look_at_board(mtm, "Notes");
    check!("filling it is, and ends the pause", !app().paused() && titles("") == ["prima"]);
    check!("opening the panel does not bring the copy back", !waiting() && titles("") == ["prima"]);
    text("Notes", "dopo");
    check!("the one after it is stored", titles("") == ["dopo", "prima"]);

    skip();
    for marker in ["org.nspasteboard.TransientType", "org.nspasteboard.AutoGeneratedType"] {
        marked(marker);
    }
    text("Notes", "");
    check!("what programs do by themselves is not a copy", waiting());
    marked("org.nspasteboard.ConcealedType");
    check!("a password is", !waiting());
    skip();
    copy(mtm, board, "Chrome", &[&[(uti::TEXT, b""), (uti::CHROMIUM_SOURCE, PASSWORD_PAGE)]]);
    check!("also one from an extension", !waiting());
    skip();
    text("Mail", "dalla posta");
    check!("and so is what an ignored app copies", !waiting() && titles("").len() == 2);

    skip();
    app().icon_menu().performActionForItemAtIndex(2);
    text("Notes", "ripensamento");
    check!("one can change their mind", !waiting() && titles("")[0] == "ripensamento");
    app().apply(Settings::default());
    spin(mtm, 0.05);
}

/// Keys and card numbers: in dots, in memory, and for ten minutes.
pub(super) fn hiding(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path, shots: Option<&Path>) {
    const MINUTE: i64 = 60_000;
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let usual = || Settings { position: PanelPosition::Center, ..Settings::default() };
    // In two pieces, so that nobody takes this file for one with a key in it.
    let key = |end: &str| format!("{}{}{end}", "ghp_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6");
    let card = format!("4539 1488 {}", "0343 6467");
    let from = |app: &str, s: &str| copy(mtm, board, app, &[&[(uti::TEXT, s.as_bytes())]]);
    let text = |s: &str| from("Terminal", s);
    let start = || {
        app().close_panel();
        spin(mtm, 0.05);
        LATER.store(0, Relaxed);
        app().apply(usual());
        // Also what is pinned, which would stay the first.
        app().delete(
            &app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect::<Vec<_>>(),
        );
        app().store().clear().expect("cleared");
    };
    let first = || {
        let rows = app().store().rows(&Query::default(), None).expect("rows");
        rows.first().map(|r| app().store().clip(r.id).expect("clip").expect("exists"))
    };
    let is_hidden = || first().is_some_and(|c| c.hidden.is_some());
    let count = || app().store().rows(&Query::default(), None).expect("rows").len();
    let written = |s: &str| {
        let files = std::fs::read_dir(dir).expect("the folder").flatten().filter(|f| f.path().is_file());
        files
            .map(|f| std::fs::read(f.path()).unwrap_or_default())
            .any(|d| d.windows(s.len()).any(|w| w == s.as_bytes()))
    };
    let marked = || crate::pasteboard::marked(&crate::pasteboard::types(board));
    let pasted = || board.stringForType(ns_string!("public.utf8-plain-text")).map(|s| s.to_string());
    let side = || app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView());
    // All that the preview has written, also where VoiceOver does not go.
    let seen = || {
        let page = side().expect("a preview");
        let texts = find::<NSTextView>(&page).into_iter().map(|t| t.string().to_string());
        texts.chain(find::<NSTextField>(&page).into_iter().map(|t| t.stringValue().to_string())).collect::<Vec<_>>()
    };
    let shows = |s: &str| seen().iter().any(|t| t == s);
    let push = |title: &str| {
        let button = find::<NSButton>(&side().expect("a preview")).into_iter().find(|b| b.title().to_string() == title);
        // SAFETY: nothing is passed on.
        button.inspect(|b| unsafe { b.performClick(None) }).is_some()
    };
    let open = || {
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        see_preview(mtm);
    };
    let dots = |end: &str| format!("{}{end}", copylatch_core::hidden::DOTS);

    // What is seen, and what is not.
    start();
    let one = key("3f9a");
    text(&one);
    let clip = first().expect("a clip");
    check!("a key is hidden", clip.hidden.is_some() && clip.title.starts_with(&dots("")) && !clip.title.contains(&one));
    check!("a notification does not even have its end", {
        let said = crate::app::notification(&clip);
        said == tr().hidden_key && !said.contains("3f9a")
    });
    check!("nothing of it is on the disk", !written(&one) && !written("3f9a"));
    check!("the row says how long it has", {
        views::clip_subtitle(&clip, system::now()) == format!("Terminal · {}", (tr().minutes_left)(10))
    });
    LATER.store(MINUTE + 1000, Relaxed);
    check!("which gets shorter", views::clip_subtitle(&clip, system::now()).ends_with(&(tr().minutes_left)(9)));
    LATER.store(0, Relaxed);
    voice::heard::listen(true);
    open();
    voice::heard::take();
    let spoken = voice::describe(clip.id).expect("words");
    check!("voiceover has its last letters one by one", {
        let end = (tr().ends_with)("3 f 9 a");
        spoken == format!("{}, {end}, Terminal, {}", tr().hidden_key, (tr().minutes_left)(10))
    });
    check!("the preview has dots", shows(&clip.title) && !shows(&one));
    check!("show is a button", push(tr().show) && shows(&one));
    check!("voiceover does not find the text", {
        let page = side().expect("a preview");
        let view = find::<NSTextView>(&page).pop().expect("the text");
        view.isAccessibilityHidden() && voice::heard::take() == [tr().did_show]
    });
    check!("and so is hide", push(tr().hide) && !shows(&one) && voice::heard::take() == [tr().did_hide]);
    let menu = || {
        let menu = app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
        items(&menu).into_iter().map(|i| i.0).collect::<Vec<_>>()
    };
    let has = |title: &str| menu().iter().any(|t| t == title);
    check!("the menu has them too", has(tr().show) && has(tr().keep) && has(tr().pin));
    check!("and nothing that would write it elsewhere", !has(tr().edit) && !has(tr().rename) && !has(tr().share));
    press(mtm, 14, "e", command);
    press(mtm, 15, "r", command);
    check!("nor do the keys", app().editors().is_empty() && app().with_panel(|p| p.name_field()).flatten().is_none());
    push(tr().show);
    app().close_panel();
    open();
    check!("closing the panel hides it again", !shows(&one));
    text("altro");
    app().with_panel(|p| p.select_first());
    app().with_panel(|p| p.step(1));
    see_preview(mtm);
    push(tr().show);
    let was_shown = shows(&one);
    press(mtm, 126, "\u{F700}", none);
    press(mtm, 125, "\u{F701}", none);
    see_preview(mtm);
    check!("and so does going to another clip", was_shown && shows(&clip.title) && !shows(&one));
    // The colors of the Mac, or the size of the panel, make the preview again.
    let resize = || {
        let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
        let mut to = window.frame();
        to.size.height -= 20.0;
        window.setFrame_display(to, false);
    };
    let on_show = || app().with_panel(|p| p.preview()).flatten();
    let secret = app().with_panel(|p| p.selected()).flatten().expect("the key");
    let other = app().store().rows(&Query::default(), None).expect("rows")[0].id;
    for (what, change) in [("colors", &new_colors as &dyn Fn()), ("size", &resize)] {
        for revealed in [true, false] {
            push(if revealed { tr().show } else { tr().hide });
            let (before, old) = (shows(&one), on_show().expect("a preview"));
            change();
            let again = made_anew(mtm, &old);
            check!(format!("a new {what} leaves a key as it was, revealed: {revealed}"), {
                before == revealed && again && shows(&one) == revealed && shows(&clip.title) != revealed
            });
        }
        push(tr().show);
        let before = shows(&one);
        change();
        app().with_panel(|p| p.select_clip(other));
        let at_once = side().is_none() || !shows(&one);
        see_preview(mtm);
        let away = !shows(&one);
        app().with_panel(|p| p.select_clip(secret));
        see_preview(mtm);
        check!(format!("and one that is no longer selected goes back to dots, new {what}"), {
            before && at_once && away && shows(&clip.title) && !shows(&one)
        });
    }
    check!("a search does not find it", titles("ghp").is_empty() && titles("3f9a").is_empty());

    // Used, it is marked, and has its time again.
    LATER.store(9 * MINUTE, Relaxed);
    app().use_clip(clip.id, false, false);
    check!("the pasteboard has it, for no other history", marked() && pasted().as_deref() == Some(&*one));
    LATER.store(18 * MINUTE, Relaxed);
    app().let_expired_go();
    check!("using it gives it more time", app().store().clip(clip.id).expect("read").is_some());
    LATER.store(20 * MINUTE, Relaxed);
    app().let_expired_go();
    check!("then it goes", wait(mtm, &|| app().store().clip(clip.id).expect("read").is_none()) && count() == 1);
    app().use_clip(first().expect("the other").id, false, false);
    check!("an ordinary clip has no marker", !marked());

    // With the panel open.
    start();
    text("prima");
    text(&one);
    open();
    LATER.store(11 * MINUTE, Relaxed);
    app().let_expired_go();
    check!("a selected one does not go under the hand", count() == 2 && app().deleted().is_empty());
    app().with_panel(|p| p.step(1));
    app().let_expired_go();
    check!("it goes from an open panel once another is selected", {
        wait(mtm, &|| count() == 1) && app().with_panel(|p| p.count()) == Some(1)
    });
    start();
    text(&one);
    open();
    LATER.store(11 * MINUTE, Relaxed);
    app().close_panel();
    check!("or as soon as the panel closes", wait(mtm, &|| count() == 0));

    // A menu, a button and VoiceOver are about the clip they were opened for.
    let (two, three) = (key("2222"), key("3333"));
    let kept = |id: i64| app().store().clip(id).expect("read").is_some_and(|c| c.hidden.is_none());
    let begin = || {
        start();
        [&three, &two, &one].into_iter().for_each(|k| text(k));
        open();
        app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect::<Vec<i64>>()
    };
    let next = || app().with_panel(|p| p.step(1));
    let choose = |menu: &NSMenu, title: &str| {
        let place = items(menu).iter().position(|i| i.0 == title).expect("the item");
        menu.performActionForItemAtIndex(place as isize);
    };
    let menu_of_first = || app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
    let ids = begin();
    let menu = menu_of_first();
    next();
    choose(&menu, tr().keep);
    check!("a menu keeps its own clip", kept(ids[0]) && !kept(ids[1]));
    choose(&menu, tr().delete);
    check!("and deletes only that", app().deleted().into_iter().collect::<Vec<_>>() == [ids[0]]);
    let beeps = app().beeps();
    voice::heard::take();
    [tr().keep, tr().pin, tr().copy, tr().delete].into_iter().for_each(|t| choose(&menu, t));
    check!("once it has gone it only beeps", {
        app().beeps() == beeps + 4 && !kept(ids[1]) && app().deleted().len() == 1 && voice::heard::take().is_empty()
    });
    let ids = begin();
    let menu = menu_of_first();
    next();
    choose(&menu, tr().show);
    see_preview(mtm);
    check!("show goes back to its clip", shows(&one) && app().with_panel(|p| p.chosen()) == Some(vec![ids[0]]));
    let ids = begin();
    push(tr().show);
    let menu = menu_of_first();
    next();
    choose(&menu, tr().hide);
    see_preview(mtm);
    check!("hide never shows", !shows(&one) && app().with_panel(|p| p.reveals(ids[0])) == Some(false));
    let ids = begin();
    next();
    // The preview comes a moment later.
    push(tr().keep);
    check!("a button keeps the clip of its preview", kept(ids[0]) && !kept(ids[1]));
    let ids = begin();
    let actions = app().with_panel(|p| p.spoken_actions(ids[0])).expect("the panel is open");
    let keep = actions.iter().find(|a| a.name().to_string() == tr().keep).expect("the action");
    // SAFETY: the block is alive as long as its action.
    unsafe { &*keep.handler() }.call(());
    next();
    check!("voiceover keeps the one it asked for", wait(mtm, &|| kept(ids[0]) || kept(ids[1])) && kept(ids[0]));

    // A copy that takes minutes to come.
    let slow = |s: &str, meanwhile: &dyn Fn()| {
        copy_only(board, &[&[(uti::TEXT, s.as_bytes())]]);
        HELD.store(board.changeCount(), Relaxed);
        app().check_pasteboard(origin("Terminal"));
        meanwhile();
        HELD.store(0, Relaxed);
        wait(mtm, &|| app().pending() == 0);
    };
    let hides = |hide_secrets| app().apply(Settings { hide_secrets, ..usual() });
    start();
    slow(&one, &|| hides(false));
    check!("hiding turned off meanwhile is for the next copy", is_hidden() && !written(&one));
    start();
    hides(false);
    slow(&one, &|| hides(true));
    check!("turned on meanwhile it is for this one too", is_hidden() && !written(&one));
    start();
    slow(&one, &|| LATER.store(4 * MINUTE, Relaxed));
    check!("its time is counted from the copy", {
        first().and_then(|c| c.hidden).is_some_and(|h| views::minutes_left(&h) == 6)
    });

    // Addresses are saved too.
    let address = format!("https://me:{}@example.com/", key("4444"));
    let page = format!("https://example.com/?token={}", key("4444"));
    start();
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"Pannello"), (uti::URL, address.as_bytes())]]);
    check!("a key in the copied address hides the clip", is_hidden() && !written(&key("4444")));
    start();
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"una riga"), (uti::CHROMIUM_SOURCE, page.as_bytes())]]);
    check!("one in the page only leaves out the page", {
        first().is_some_and(|c| c.hidden.is_none() && c.title == "una riga" && c.source_url.is_none())
            && !written(&key("4444"))
    });
    let picture = painting(20, 20, 7, NSBitmapImageFileType::PNG);
    start();
    copy(mtm, board, "Safari", &[&[(uti::PNG, &picture), (uti::URL, page.as_bytes()), (uti::TEXT, page.as_bytes())]]);
    check!("and so does one in the address of a picture", {
        first().is_some_and(|c| c.kind == Kind::Image && c.source_url.is_none()) && !written(&key("4444"))
    });

    // Without a plain text.
    let bare = key("7777");
    let rtf = format!("{{\\rtf1\\ansi {{\\b {bare}}}}}");
    for (kind, data) in [(uti::HTML, format!("<p><b>{bare}</b></p>")), (uti::RTF, rtf)] {
        start();
        copy(mtm, board, "Notes", &[&[(kind, data.as_bytes())]]);
        open();
        check!(format!("show has the text of {kind}"), is_hidden() && push(tr().show) && shows(&bare));
    }

    // Kept, pinned, or not a key.
    start();
    text(&one);
    open();
    check!("keep is a button", push(tr().keep) && first().is_some_and(|c| c.hidden.is_none() && c.title == one));
    check!("which says so", voice::heard::take().last().map(String::as_str) == Some(tr().did_keep));
    LATER.store(11 * MINUTE, Relaxed);
    app().let_expired_go();
    text(&one);
    check!("a kept one stays, and is not hidden again", count() == 1 && !is_hidden());
    start();
    text(&one);
    open();
    press(mtm, 35, "p", command);
    check!("so does a pinned one", first().is_some_and(|c| c.pinned && c.hidden.is_none() && c.title == one));
    start();
    for ordinary in ["9f86d081884c7d659a2feaa0c55ad015a3bf4f1b", "https://example.com/?id=4111", "ghp_", "1234 5678"] {
        text(ordinary);
        check!(format!("ordinary: {ordinary}"), !is_hidden());
    }
    text(&card);
    check!(
        "a card number is hidden",
        first().is_some_and(|c| views::hidden_name(c.hidden.as_ref().expect("hidden")) == tr().hidden_card)
    );
    text(&format!("export HOST=example.com\nexport TOKEN={one}\n"));
    check!("and a text with a key in it", first().is_some_and(|c| views::clip_title(&c) == (tr().text_with_key)(2)));
    let html = format!("<p>{}</p>", key("5678"));
    copy(mtm, board, "Terminal", &[&[(uti::HTML, html.as_bytes())]]);
    check!("also with nothing but a format", is_hidden() && !written(&key("5678")));
    app().apply(Settings { hide_secrets: false, ..usual() });
    text(&key("9999"));
    check!("not when the user does not want to", !is_hidden());

    // The ways it goes.
    start();
    text(&one);
    app().clear();
    check!("clearing the history takes it", wait(mtm, &|| count() == 0));
    text("resta");
    text(&one);
    let hidden = first().expect("a clip").id;
    open();
    app().never_save_from("com.apple.Terminal", "Terminal");
    check!("never save takes it from the list, and not the others", {
        app().deleted().contains(&hidden) && app().with_panel(|p| p.count()) == Some(1)
    });
    press(mtm, 6, "z", command);
    check!("undo brings it back", app().deleted().is_empty() && app().with_panel(|p| p.count()) == Some(2));
    app().never_save_from("com.apple.Terminal", "Terminal");
    app().close_panel();
    check!("without it, it is gone", {
        wait(mtm, &|| app().store().clip(hidden).expect("read").is_none()) && count() == 1
    });
    start();
    text(&one);
    app().apply(Settings { ignored_apps: vec!["com.apple.Terminal".into()], ..usual() });
    check!("so it is from the settings", wait(mtm, &|| count() == 0));
    start();
    text("resta");
    text(&one);
    // SAFETY: it is what macOS says when the app quits.
    unsafe {
        let news = NSNotification::notificationWithName_object(ns_string!("test"), None);
        let _: () = msg_send![app(), leaving: &*news];
    }
    check!("quitting takes it, and only it", titles("") == ["resta"]);
    check!("nothing was ever written", !written(&key("5678")) && !written(&card));

    // The disk refuses.
    start();
    text(&one);
    open();
    voice::heard::take();
    let beeps = app().beeps();
    meddle(dir, "CREATE TRIGGER refuse BEFORE INSERT ON reps BEGIN SELECT RAISE(ABORT, 'a test'); END");
    push(tr().keep);
    check!("a key that cannot be kept is not lost in silence", {
        is_hidden() && app().beeps() == beeps + 1 && voice::heard::take() == [tr().text_not_saved]
    });
    meddle(dir, "DROP TRIGGER refuse");
    voice::heard::listen(false);

    // Several, one by one: none goes away in the middle.
    start();
    let keys = ["cccc", "bbbb", "aaaa"].map(key);
    keys.iter().for_each(|k| text(k));
    let ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    app().use_in_turn(&ids, false, false);
    LATER.store(11 * MINUTE, Relaxed);
    app().let_expired_go();
    check!("whoever waits for its turn does not go", count() == 3 && app().queue().left() == 3);
    let paste = || {
        let before = app().queue().left();
        app().set_pressing(1);
        let got = pasted();
        wait(mtm, &|| app().queue().left() < before);
        got.unwrap_or_default()
    };
    check!("and each paste gives the next one", paste() == keys[2] && paste() == keys[1]);
    LATER.store(22 * MINUTE, Relaxed);
    app().let_expired_go();
    wait(mtm, &|| count() == 1);
    check!("also after as long again", count() == 1 && app().queue().left() == 1);
    app().queue().stop();
    check!("stopped, the last one is marked", marked() && pasted().as_deref() == Some(&*keys[0]));
    check!("and what was overdue goes at once", wait(mtm, &|| count() == 0));

    // How it looks, in every language.
    let before = strings::language();
    let ns = NSApplication::sharedApplication(mtm);
    for l in Language::ALL {
        let shots = shots.filter(|_| [Language::English, Language::German, Language::Japanese].contains(&l));
        start();
        app().set_language(Some(l));
        from("Notes", "Lunch on Friday at 12:30?");
        text(&format!("export HOST=example.com\nexport TOKEN={one}\n"));
        from("Safari", &card);
        text(&one);
        for (name, look) in [("light", "NSAppearanceNameAqua"), ("dark", "NSAppearanceNameDarkAqua")] {
            ns.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(look)).as_deref());
            open();
            spin(mtm, 0.1);
            let windows = || {
                let (main, side) = app().with_panel(|p| p.windows()).expect("the panel is open");
                [Some(main), side].into_iter().flatten().collect::<Vec<_>>()
            };
            check!(
                format!("{} has room for a hidden clip, {name}", l.name()),
                windows().iter().all(|w| cut(w).is_empty())
            );
            let shoot = |what: &str| {
                if let Some(dir) = shots {
                    spin(mtm, 0.4);
                    shoot(&windows(), &dir.join(format!("hidden-{what}-{}-{name}.png", l.code())));
                }
            };
            shoot("panel");
            push(tr().show);
            shoot("shown");
            app().close_panel();
            if let Some(dir) = shots {
                app().open_settings();
                let page = app().prefs().expect("the settings");
                page.select_tab(3);
                spin(mtm, 0.4);
                super::helpers::shoot(&[page.window()], &dir.join(format!("hidden-settings-{}-{name}.png", l.code())));
                page.window().close();
            }
        }
    }
    app().set_language(before.into());
    ns.setAppearance(NSAppearance::appearanceNamed(ns_string!("NSAppearanceNameAqua")).as_deref());
    start();
    app().apply(Settings::default());
}
