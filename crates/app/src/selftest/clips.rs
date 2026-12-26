//! Selecting several clips, deleting them and taking it back.

use super::FAILED;
use super::helpers::{
    arranged, clips, copy, find, items, key_event, keyboard, look_at_board, name_field, painting, press, preview, says,
    see_preview, send, spin, titles, wait,
};
use crate::app::app;
use crate::strings::tr;
use crate::views;
use crate::views::ClipCell;
use crate::voice::heard;
use copylatch_core::{Arrangement, Capture, Kind, PanelPosition, Query, Representation, Settings, Store, uti};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSBackgroundStyle, NSBitmapImageFileType, NSButton, NSEvent, NSEventModifierFlags, NSEventType,
    NSMenuItem, NSPasteboard, NSScrollView, NSSearchField, NSTextField,
};
use objc2_foundation::{
    NSNotFound, NSNotification, NSPoint, NSProcessInfo, NSRange, NSRect, NSSize, NSString, ns_string,
};
use std::cell::Cell;
use std::path::Path;

// MARK: Selection

/// The panel opens with nothing selected, and waits for the user to choose.
pub(super) fn selecting(mtm: MainThreadMarker, board: &NSPasteboard) {
    let none = NSEventModifierFlags::empty();
    let (command, control) = (NSEventModifierFlags::Command, NSEventModifierFlags::Control);
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let count = || app().with_panel(|p| p.count());
    let selected = || {
        let id = app().with_panel(|p| p.selected()).flatten()?;
        Some(app().store().clip(id).expect("clip").expect("exists").title)
    };
    let is = |title: &str| selected().as_deref() == Some(title);
    // Waits for longer than a preview takes to open.
    let nothing = || {
        spin(mtm, 0.4);
        selected().is_none() && app().with_panel(|p| p.windows().1.is_none()) == Some(true)
    };
    let at_the_top = || {
        let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
        let list = page.subviews().iter().find_map(|v| v.downcast::<NSScrollView>().ok()).expect("the list");
        list.documentVisibleRect().origin.y == 0.0
    };
    let reopen = |from_icon: bool| {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(from_icon);
    };
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());

    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    (1..=30).for_each(|i| text(&format!("nota {i}")));
    for (from_icon, how) in [(true, "icon"), (false, "shortcut")] {
        reopen(from_icon);
        check!(format!("from the {how}, it opens with nothing selected"), nothing() && at_the_top());
    }

    // Moving into the list.
    press(mtm, 125, "\u{F701}", none);
    check!("down selects the first clip, with its preview", is("nota 30") && preview(mtm).is_some());
    reopen(false);
    press(mtm, 126, "\u{F700}", none);
    check!("up selects the last one", is("nota 1") && !at_the_top());
    press(mtm, 48, "\t", none);
    check!("another filter starts over", nothing() && at_the_top() && count() == Some(30));
    press(mtm, 45, "n", control);
    check!("control-N is like down", is("nota 30"));
    reopen(false);
    press(mtm, 35, "p", control);
    check!("control-P is like up", is("nota 1"));

    // Searching.
    app().with_panel(|p| p.type_text("nota 2"));
    check!("a search selects its first result", is("nota 29") && count() == Some(12) && preview(mtm).is_some());
    press(mtm, 48, "\t", none);
    check!("in another filter too", is("nota 29") && count() == Some(12) && preview(mtm).is_some());
    press(mtm, 53, "\u{1b}", none);
    check!("escape clears it and the selection", nothing() && at_the_top() && count() == Some(30));
    app().with_panel(|p| p.type_text("nota 2"));
    app().with_panel(|p| p.type_text(""));
    check!("so does deleting what was typed", nothing() && at_the_top() && count() == Some(30));

    // The list changes while it is open.
    text("arrivata");
    check!("a new copy selects nothing", nothing() && count() == Some(31));
    press(mtm, 125, "\u{F701}", none);
    text("https://example.com/pagina");
    check!("nor does it move the selection", is("arrivata"));
    press(mtm, 51, "\u{7f}", command);
    check!("after deleting a clip, the next one is selected", is("nota 30") && preview(mtm).is_some());

    // The window changes.
    reopen(false);
    let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
    let (at, size) = (window.frame().origin, window.frame().size);
    let larger = NSSize::new(size.width + 60.0, size.height - 40.0);
    window.setFrame_display(NSRect::new(NSPoint::new(at.x - 90.0, at.y + 20.0), larger), true);
    arranged(mtm);
    check!("moving and resizing the panel opens no preview", app().settings().panel.spot.is_some() && nothing());
    app().reset_panel();
    check!("nor does undoing it", app().settings().panel == Arrangement::default() && nothing());

    // Keys with nothing selected. The clip at the top is a link.
    let before = titles("");
    press(mtm, 35, "p", command);
    press(mtm, 31, "o", command);
    press(mtm, 51, "\u{7f}", command);
    let pinned = app().store().rows(&Query::default(), None).expect("rows").iter().any(|r| r.pinned);
    check!("pin, open and delete wait for a choice", nothing() && !pinned && titles("") == before);
    press(mtm, 36, "\r", none);
    let top = Some("https://example.com/pagina");
    check!("return uses the clip at the top", pasted().as_deref() == top && app().with_panel(|_| ()).is_none());
    reopen(false);
    [0, 1].iter().for_each(|_| press(mtm, 125, "\u{F701}", none));
    press(mtm, 36, "\r", none);
    check!("or the selected one", pasted().as_deref() == Some("nota 30") && app().with_panel(|_| ()).is_none());
    text("in cima");
    reopen(false);
    press(mtm, 125, "\u{F701}", none);
    press(mtm, 125, "\u{F701}", none);
    press(mtm, 8, "c", command);
    check!("command-C does the same", pasted().as_deref() == Some("nota 30"));
    app().close_panel();
    spin(mtm, 0.1);
    app().apply(Settings::default());
}

/// Several clips, used together.
pub(super) fn choosing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let (none, shift) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Shift);
    let command = NSEventModifierFlags::Command;
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string()).unwrap_or_default();
    let offers = |t: &str| board.types().is_some_and(|all| all.iter().any(|o| o.to_string() == t));
    let is_open = || app().with_panel(|_| ()).is_some();
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let row_of = |title: &str| {
        let row = titles("").iter().position(|t| t == title).expect("a clip") as isize;
        // Past the titles of the sections above it.
        (row..row + 6)
            .find(|r| app().with_panel(|p| (0..=*r).filter(|r| p.is_clip(*r)).count() as isize) == Some(row + 1))
    };
    let click = |title: &str, flags| app().with_panel(|p| p.click(row_of(title).expect("a row"), flags));
    let names = |ids: Vec<i64>| -> Vec<String> {
        ids.iter().map(|id| views::clip_title(&app().store().clip(*id).expect("clip").expect("exists"))).collect()
    };
    let chosen = || names(app().with_panel(|p| p.chosen()).unwrap_or_default());
    // As the rows say, in the order of their numbers, which must be 1, 2, 3...
    let numbered = || {
        // Rows that have just changed come at the next turn.
        spin(mtm, 0.03);
        let cells = clips(&page());
        let labels =
            |c: &ClipCell| find::<NSTextField>(c).iter().map(|l| l.stringValue().to_string()).collect::<Vec<_>>();
        let mut all: Vec<(usize, String)> =
            cells.iter().map(|c| labels(c)).filter_map(|l| Some((l[2].parse().ok()?, l[0].clone()))).collect();
        all.sort();
        let in_order = all.iter().enumerate().all(|(i, (n, _))| i + 1 == *n);
        (if in_order { all } else { Vec::new() }).into_iter().map(|(_, title)| title).collect::<Vec<_>>()
    };
    let highlighted = || {
        spin(mtm, 0.03);
        clips(&page()).iter().filter(|c| c.backgroundStyle() == NSBackgroundStyle::Emphasized).count()
    };
    let told = |what: &str| {
        spin(mtm, 0.2);
        let side = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView());
        side.is_some_and(|v| says(&v, what))
    };
    let buttons = || {
        app().with_panel(|p| p.update_preview());
        let side = app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView()).expect("the preview");
        find::<NSButton>(&side)
    };
    let offered = || buttons().iter().map(|b| b.title().to_string()).collect::<Vec<_>>();
    let reopen = || {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(false);
        spin(mtm, 0.05);
    };
    let down = |flags| press(mtm, 125, "\u{F701}", flags);
    let up = |flags| press(mtm, 126, "\u{F700}", flags);
    let enter = |flags| press(mtm, 36, "\r", flags);
    let delete = || press(mtm, 51, "\u{7f}", command);
    let escape = || press(mtm, 53, "\u{1b}", none);

    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    (1..=4).for_each(|i| text(&format!("nota {i}")));
    text("con a capo\n");
    copy(mtm, board, "Safari", &[&[(uti::TEXT, b"ricco"), (uti::HTML, b"<b>ricco</b>")]]);
    text("https://example.com/pagina");
    let before = titles("");

    // With the mouse.
    reopen();
    let point = |title: &str| app().with_panel(|p| p.point_at_row(row_of(title).expect("a row")));
    point("nota 2");
    click("nota 2", command);
    check!("command-click keeps the clip under the mouse", chosen() == ["nota 2"] && numbered() == ["nota 2"]);
    point("nota 4");
    check!("the mouse does not take it away", chosen() == ["nota 2"] && highlighted() == 1);
    click("ricco", command);
    click("nota 3", command);
    point("nota 1");
    let three = ["nota 2", "ricco", "nota 3"];
    check!(
        "others join it, in the order of the clicks",
        chosen() == three && numbered() == three && highlighted() == 3
    );
    check!("the panel stays open", is_open());
    check!("the preview says how many they are", told(&(tr().selected)(3)) && told("ricco"));
    check!("and offers to copy them, but no action for only one", {
        offered() == [tr().copy, tr().one_by_one, tr().pin]
    });
    click("ricco", command);
    check!("another click takes one away", chosen() == ["nota 2", "nota 3"] && numbered() == ["nota 2", "nota 3"]);
    click("ricco", command);
    let menu = app().with_panel(|p| p.menu_of_chosen());
    let same = |a: Option<Vec<String>>, b: &[&str]| a.is_some_and(|a| a == b);
    check!("the menu is for all of them", same(menu, &[tr().copy, tr().one_by_one, tr().pin, &(tr().delete_clips)(3)]));

    let (changes, pastes) = (board.changeCount(), app().times_pasted());
    enter(none);
    check!("return joins the texts, in the order they were chosen", pasted() == "nota 2\nnota 3\nricco");
    check!("in one item, without a format", {
        board.pasteboardItems().is_some_and(|i| i.len() == 1)
            && !offers(uti::HTML)
            && board.changeCount() == changes + 1
    });
    check!("and closes the panel without pasting", !is_open() && app().times_pasted() == pastes);
    look_at_board(mtm, "Notes");
    let after = titles("");
    check!("they are not a new clip", after.len() == before.len());
    check!("but all move to the top, in that order", after[..3] == ["nota 2", "nota 3", "ricco"]);

    reopen();
    click("con a capo", command);
    click("https://example.com/pagina", command);
    click("nota 1", command);
    press(mtm, 8, "c", command);
    check!(
        "command-C too, and a line that ends stays one",
        pasted() == "con a capo\nhttps://example.com/pagina\nnota 1"
    );
    app().apply(Settings { paste_directly: true, ..app().settings() });
    reopen();
    let pastes = app().times_pasted();
    click("nota 4", command);
    click("nota 1", command);
    enter(shift);
    check!("they are pasted once", app().times_pasted() == pastes + 1 && pasted() == "nota 4\nnota 1");
    app().apply(Settings { paste_directly: false, ..app().settings() });
    reopen();
    click("nota 4", command);
    click("nota 1", command);
    click("nota 3", none);
    check!("a plain click uses that clip only", pasted() == "nota 3" && !is_open());
    reopen();
    click("nota 4", command);
    click("ricco", command);
    click("nota 1", command);
    click("ricco", none);
    check!("on a chosen one it uses them all, in their order", pasted() == "nota 4\nricco\nnota 1" && !is_open());
    reopen();
    click("nota 2", command);
    click("nota 1", command);
    heard::listen(true);
    let row =
        clips(&page()).into_iter().find(|c| c.accessibilityLabel().is_some_and(|l| l.to_string().contains("nota 2")));
    check!("and so does a press of VoiceOver", {
        row.is_some_and(|r| r.accessibilityPerformPress()) && wait(mtm, &|| !is_open()) && pasted() == "nota 2\nnota 1"
    });
    heard::listen(false);
    app().apply(Settings { paste_directly: true, ..app().settings() });
    reopen();
    click("nota 2", command);
    click("nota 1", command);
    let pastes = app().times_pasted();
    check!("the preview offers to paste them", offered() == [tr().paste, tr().one_by_one, tr().pin]);
    // SAFETY: what a click does, with no sender.
    unsafe { buttons()[0].performClick(None) };
    check!("and does it", pasted() == "nota 2\nnota 1" && !is_open() && app().times_pasted() == pastes + 1);
    app().apply(Settings { paste_directly: false, ..app().settings() });

    // With Shift, from the last chosen one to the one under the mouse.
    reopen();
    let list = titles("");
    let first = |n: &[usize]| n.iter().map(|i| list[*i].trim_end().to_string()).collect::<Vec<_>>();
    let click_nth = |n: usize, flags| click(&list[n], flags);
    click_nth(1, command);
    click_nth(4, shift);
    let four = first(&[1, 2, 3, 4]);
    check!("shift-click chooses all those in between", chosen() == four && numbered() == four && highlighted() == 4);
    check!("and the panel stays open", is_open());
    click_nth(4, shift);
    check!("on the last one it changes nothing", chosen() == four && is_open());
    click_nth(0, shift);
    check!("upwards it passes over those chosen already", chosen() == first(&[1, 2, 3, 4, 0]) && is_open());
    escape();
    click_nth(5, command);
    click_nth(3, shift);
    check!("and the order is that of the way", chosen() == first(&[5, 4, 3]));
    let all: Vec<_> = first(&[5, 4, 3]);
    click_nth(4, none);
    check!("a click then uses them all", pasted() == all.join("\n") && !is_open());
    reopen();
    click("ricco", command);
    enter(none);
    check!("one alone keeps its format", offers(uti::HTML));

    // Only where there is a format to remove.
    for (paste_directly, plain) in [(true, tr().paste_plain), (false, tr().copy_plain)] {
        app().apply(Settings { paste_directly, ..app().settings() });
        reopen();
        let has = |title: &str| {
            let row = row_of(title).expect("a row");
            let menu = app().with_panel(|p| p.clip_menu(row)).expect("the panel is open");
            [items(&menu).iter().any(|i| i.0 == plain), offered().iter().any(|b| b == plain)]
        };
        check!(format!("menu and preview offer \"{plain}\" for a text with a format"), has("ricco") == [true; 2]);
        let without = ["nota 1", "https://example.com/pagina"].map(has);
        check!("and not for one without, or for a link", without == [[false; 2]; 2]);
    }

    // With the keyboard. The clips from the top, to compare with.
    reopen();
    let list = titles("");
    let first = |n: &[usize]| n.iter().map(|i| list[*i].trim_end().to_string()).collect::<Vec<_>>();
    down(shift);
    check!("shift-down starts from the top", chosen() == first(&[0]));
    [0, 1].iter().for_each(|_| down(shift));
    check!("and goes on", chosen() == first(&[0, 1, 2]) && numbered() == first(&[0, 1, 2]));
    up(shift);
    check!("shift-up takes back the last one", chosen() == first(&[0, 1]) && numbered() == first(&[0, 1]));
    down(none);
    check!(
        "an arrow alone goes back to one clip",
        chosen() == first(&[2]) && numbered().is_empty() && highlighted() == 1
    );
    up(shift);
    up(shift);
    check!("upwards the order is the other way round", chosen() == first(&[2, 1, 0]));
    up(shift);
    check!("the selection stops at the top", chosen() == first(&[2, 1, 0]));
    escape();
    check!("escape lets them go, and the panel stays", chosen().is_empty() && highlighted() == 0 && is_open());
    down(none);
    down(shift);
    app().with_panel(|p| p.type_text("nota"));
    check!("a search starts over", chosen().len() == 1 && numbered().is_empty() && highlighted() == 1);
    escape();
    check!("and escape clears it", chosen().is_empty() && is_open());

    // Pinned, and still selected.
    let pinned = || {
        let rows = app().store().rows(&Query::default(), None).expect("rows");
        names(rows.iter().filter(|r| r.pinned).map(|r| r.id).collect())
    };
    click("nota 3", command);
    click("nota 1", command);
    click("ricco", command);
    let three = ["nota 3", "nota 1", "ricco"];
    press(mtm, 35, "p", command);
    check!("command-P pins them in that order", pinned() == three);
    check!("and they stay selected", chosen() == three && numbered() == three && highlighted() == 3);
    text("arrivata");
    check!("also when a new copy comes", chosen() == three && numbered() == three);
    press(mtm, 35, "p", command);
    check!("once more, and none is pinned", pinned().is_empty() && chosen() == three);
    click("ricco", command);
    press(mtm, 35, "p", command);
    click("ricco", command);
    press(mtm, 35, "p", command);
    check!("some pinned and some not become all pinned", pinned() == three);
    press(mtm, 35, "p", command);
    press(mtm, 31, "o", command);
    press(mtm, 1, "s", command);
    check!("open and save are not for several", is_open() && chosen() == three);

    // Deleted at once, and back in the same order.
    let before = titles("");
    let all_here = || titles("") == before;
    let gone = || titles("").len() == before.len() - 3 && !titles("").iter().any(|t| three.contains(&&**t));
    delete();
    check!("command-delete deletes them all at once", gone() && chosen().is_empty() && highlighted() == 0);
    delete();
    check!("once more, and nothing else goes", gone());
    press(mtm, 6, "z", command);
    check!("command-Z brings them all back", all_here());
    check!("still chosen, in the same order", chosen() == three && numbered() == three && highlighted() == 3);
    delete();
    app().close_panel();
    check!("they are gone once the panel closes", gone());

    // Pictures and files.
    let pictures = [5, 6].map(|seed| painting(300, 200, seed, NSBitmapImageFileType::PNG));
    for p in &pictures {
        copy(mtm, board, "Safari", &[&[(uti::PNG, p)]]);
    }
    let urls = ["file:///tmp/uno.pdf", "file:///tmp/due%20file.txt"];
    let items = urls.map(|u| [(uti::FILE_URL, u.as_bytes())]);
    copy(mtm, board, "Finder", &items.each_ref().map(|i| &i[..]));
    reopen();
    [0, 1, 2].iter().for_each(|_| down(shift));
    let count = titles("").len();
    enter(none);
    let given = || -> Vec<String> {
        let items = board.pasteboardItems().map(|i| i.to_vec()).unwrap_or_default();
        items
            .iter()
            .filter_map(|i| i.stringForType(&NSString::from_str(uti::FILE_URL)))
            .map(|s| s.to_string())
            .collect()
    };
    let files = given();
    check!("pictures and files go as files, in order", files.len() == 4 && files[..2] == urls);
    let paths = Capture {
        reps: files[2..]
            .iter()
            .map(|f| Representation { item: 0, uti: uti::FILE_URL.into(), data: f.as_bytes().into() })
            .collect(),
        ..Capture::default()
    }
    .files();
    let contents: Vec<_> = paths.iter().filter_map(|p| std::fs::read(p).ok()).collect();
    check!("the pictures are whole", contents.len() == 2 && contents[0] == pictures[1] && contents[1] == pictures[0]);
    let folders: Vec<&Path> = paths.iter().filter_map(|p| Path::new(p).parent()).collect();
    check!("in our own folder, with different names", {
        let [a, b] = [0, 1].map(|i| Path::new(&paths[i]).file_name());
        folders.iter().all(|f| f.starts_with(dir)) && a != b
    });
    look_at_board(mtm, "Finder");
    check!("they are not a new clip either", titles("").len() == count);
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
    for f in &folders {
        std::fs::File::open(f).and_then(|f| f.set_modified(long_ago)).expect("an older folder");
    }
    app().purge();
    check!("their files last as long as they can be pasted", paths.iter().all(|p| Path::new(p).exists()));
    text("altro");
    app().purge();
    check!("and no longer", !paths.iter().any(|p| Path::new(p).exists()));

    // Dragged.
    reopen();
    [0, 1, 2, 3].iter().for_each(|_| down(shift));
    let changes = board.changeCount();
    enter(none);
    check!("texts and pictures do not go together", is_open() && board.changeCount() == changes);
    check!("and the preview says so", told(tr().not_together));
    check!("with no button to try", offered() == [tr().one_by_one, tr().pin]);
    let four = chosen();
    click("altro", none);
    check!("a click on one of them does nothing either", {
        is_open() && board.changeCount() == changes && chosen() == four
    });
    let menu = app().with_panel(|p| p.menu_of_chosen());
    check!("the menu does not offer it", same(menu, &[tr().one_by_one, tr().pin, &(tr().delete_clips)(4)]));
    let row = row_of("altro").expect("a row");
    app().with_panel(|p| p.drag(row, board));
    check!("nor can they be dragged", board.types().is_none_or(|t| t.is_empty()));
    click("altro", command);
    app().with_panel(|p| p.drag(row + 1, board));
    check!("without the text they can", given().len() == 4 && given()[..2] == urls);
    app().with_panel(|p| p.drag(row, board));
    check!("a clip that is not selected leaves alone", pasted() == "altro");
    escape();
    click("nota 4", command);
    click("altro", command);
    app().with_panel(|p| p.drag(row, board));
    check!("texts leave as one", pasted() == "nota 4\naltro" && board.pasteboardItems().is_some_and(|i| i.len() == 1));

    // Only with a format.
    let rtf = br"{\rtf1\ansi solo {\b RTF}}";
    copy(mtm, board, "Notes", &[&[(uti::RTF, rtf)]]);
    copy(mtm, board, "Notes", &[&[(uti::HTML, b"<p>solo <i>HTML</i></p>")]]);
    reopen();
    [0, 1, 2].iter().for_each(|_| down(shift));
    enter(none);
    check!("a text without a plain one gets it", pasted() == "solo HTML\nsolo RTF\naltro");
    reopen();
    // Whether the menu and the preview of a row offer it, for a clip with a format.
    let plain = |row: isize| {
        let menu = app().with_panel(|p| p.clip_menu(row)).expect("the panel is open");
        let id = app().with_panel(|p| p.selected()).flatten().expect("a clip");
        let in_menu = menu.itemArray().iter().any(|i| i.title().to_string() == tr().copy_plain);
        let formatted = app().store().is_formatted(id).expect("an answer");
        (formatted, in_menu, offered().iter().any(|b| b == tr().copy_plain))
    };
    check!("alone, one with only HTML is offered as plain text too", plain(1) == (true, true, true));
    enter(shift);
    check!("and has no format then", pasted() == "solo HTML" && !offers(uti::HTML));
    reopen();
    check!("so is one with only RTF", plain(2) == (true, true, true));
    enter(shift);
    check!("which has none either", pasted() == "solo RTF" && !offers(uti::RTF));
    let word = Representation { item: 0, uti: uti::RTF.into(), data: rtf.to_vec() };
    check!("nor does it need the text that macOS adds", {
        crate::pasteboard::write(board, std::slice::from_ref(&word), true, false)
            && pasted() == "solo RTF"
            && !offers(uti::RTF)
    });
    app().close_panel();
    app().apply(Settings::default());
}

// MARK: Deleting

/// Deleting can be taken back as long as the panel is open, and is for good after that.
pub(super) fn undoing(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let shift = NSEventModifierFlags::Shift;
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    // What is in the file, whatever the app says about it.
    let on_disk = || -> Vec<String> {
        let store = Store::open(&dir.join("history.sqlite")).expect("the history");
        let rows = store.rows(&Query::default(), None).expect("rows");
        rows.iter().map(|r| views::clip_title(&store.clip(r.id).expect("clip").expect("exists"))).collect()
    };
    let there = |title: &str| on_disk().iter().any(|t| t == title);
    let is_open = || app().with_panel(|_| ()).is_some();
    let page = || app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
    let shown = || -> Vec<String> {
        spin(mtm, 0.03);
        // As they are on the screen, from the top.
        let mut cells = clips(&page());
        let top = |c: &ClipCell| -c.convertRect_toView(c.bounds(), None).origin.y;
        cells.sort_by(|a, b| top(a).total_cmp(&top(b)));
        cells.iter().map(|c| find::<NSTextField>(c)[0].stringValue().to_string()).collect()
    };
    let name_of = |id: i64| views::clip_title(&app().store().clip(id).expect("clip").expect("exists"));
    let chosen =
        || -> Vec<String> { app().with_panel(|p| p.chosen()).unwrap_or_default().into_iter().map(name_of).collect() };
    let open = || {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(false);
        spin(mtm, 0.05);
    };
    let down = |flags| press(mtm, 125, "\u{F701}", flags);
    let delete = || press(mtm, 51, "\u{7f}", command);
    let undo = || press(mtm, 6, "z", command);
    let close = || {
        app().close_panel();
        spin(mtm, 0.05);
    };
    let start = || {
        close();
        // Also the pinned ones.
        app().delete(
            &app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect::<Vec<_>>(),
        );
        app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
        ["quattro", "tre", "due", "uno"].into_iter().for_each(text);
        open();
    };

    // 1. The new copy finds the old row: it must not go away with it.
    start();
    down(none);
    delete();
    check!("a deleted clip leaves the list", shown() == ["due", "tre", "quattro"]);
    text("uno");
    check!("copied again, it is back", shown() == ["uno", "due", "tre", "quattro"]);
    close();
    check!("and it stays there once the panel closes", on_disk() == ["uno", "due", "tre", "quattro"]);
    let png = painting(300, 200, 21, NSBitmapImageFileType::PNG);
    let picture = || copy(mtm, board, "Safari", &[&[(uti::PNG, &png)]]);
    picture();
    open();
    down(none);
    delete();
    picture();
    close();
    let pictures = app().store().rows(&Query::default(), Some(Kind::Image)).expect("rows");
    check!("so does a picture, with its contents", {
        pictures.len() == 1 && app().store().image(pictures[0].id).expect("image").is_some_and(|i| i.data == png)
    });

    // The clip that comes back takes the row of the one that was selected.
    start();
    picture();
    open();
    down(none);
    delete();
    app().with_panel(|p| p.set_filter(1));
    app().with_panel(|p| p.select_first());
    see_preview(mtm);
    undo();
    let selected = app().with_panel(|p| p.selected()).flatten();
    let side = || app().with_panel(|p| p.preview()).flatten().and_then(|p| p.clip());
    check!("undone from another filter, the preview is of the clip that came back", {
        selected == app().store().rows(&Query::default(), None).expect("rows").first().map(|r| r.id)
            && wait(mtm, &|| side() == selected)
    });

    // 2. No way out forgets to erase.
    let leave: [(&str, &dyn Fn()); 7] = [
        ("closing the panel", &|| press(mtm, 53, "\u{1b}", none)),
        ("using another clip", &|| press(mtm, 36, "\r", none)),
        ("pasting one by one", &|| {
            down(shift);
            press(mtm, 36, "\r", NSEventModifierFlags::Option);
        }),
        ("changing a text", &|| {
            press(mtm, 14, "e", command);
            app().editors().iter().for_each(|e| e.window().close());
        }),
        ("opening the settings", &|| {
            press(mtm, 43, ",", command);
            app().prefs().expect("the settings").window().close();
        }),
        ("clearing the history", &|| {
            app().close_panel();
            app().clear();
        }),
        // Without a turn of the loop: there are no others when the app quits or the Mac
        // turns off, even with the panel open.
        ("quitting", &|| {
            // SAFETY: the method takes a notification, with no object, and returns nothing.
            unsafe {
                let news = NSNotification::notificationWithName_object(ns_string!("test"), None);
                let _: () = msg_send![app(), leaving: &*news];
            }
            check!("quitting does not wait to erase", !there("uno"));
        }),
    ];
    for (how, leave) in leave {
        start();
        app().toggle_pin(&[app().store().rows(&Query::parse("uno"), None).expect("rows")[0].id]);
        app().with_panel(|p| p.select_first());
        delete();
        leave();
        spin(mtm, 0.1);
        check!(format!("after {how}, a deleted clip is gone from the disk, also if pinned"), !there("uno"));
        app().queue().stop();
    }

    // A disk that is full, or a file that is locked. Copies still work here, so that one can
    // come back.
    let refuse = |on: bool| {
        let sql = if on {
            "CREATE TRIGGER refuse BEFORE DELETE ON clips BEGIN SELECT RAISE(ABORT, 'a test'); END;
             CREATE TRIGGER refuse_too BEFORE UPDATE ON clips BEGIN SELECT RAISE(ABORT, 'a test'); END"
        } else {
            "DROP TRIGGER refuse; DROP TRIGGER refuse_too"
        };
        let done = std::process::Command::new("/usr/bin/sqlite3").arg(dir.join("history.sqlite")).arg(sql).status();
        assert!(done.is_ok_and(|s| s.success()), "the history can be changed from outside");
    };
    let fail = || {
        refuse(true);
        down(none);
        delete();
        close();
        refuse(false);
    };
    start();
    fail();
    check!("a clip that could not be erased is still on the disk", there("uno"));
    open();
    check!("but it does not come back in the list", shown() == ["due", "tre", "quattro"]);
    undo();
    check!("not even with command-Z", shown() == ["due", "tre", "quattro"] && !app().can_undo());
    close();
    check!("and the next closing erases it", on_disk() == ["due", "tre", "quattro"]);
    start();
    fail();
    open();
    down(none);
    delete();
    let later = || std::time::Instant::now() + std::time::Duration::from_secs(11 * 60);
    app().erase_if_due(std::time::Instant::now());
    check!("the timer does not try every time", there("uno"));
    app().erase_if_due(later());
    check!("then it erases that one, and only that one", on_disk() == ["due", "tre", "quattro"]);
    undo();
    check!("what was deleted later can still come back", shown() == ["due", "tre", "quattro"]);
    start();
    fail();
    open();
    text("uno");
    check!("copied again, it is back in the list", shown() == ["uno", "due", "tre", "quattro"]);
    close();
    app().erase_if_due(later());
    check!("and nothing erases it any more", on_disk() == ["uno", "due", "tre", "quattro"]);
    let find_id = |t: &str| app().store().rows(&Query::parse(t), None).expect("rows")[0].id;
    start();
    fail();
    app().apply(Settings { paste_directly: true, ..app().settings() });
    app().set_erase_due();
    app().use_clips(&[find_id("due")], false, true);
    app().erase_if_due(std::time::Instant::now());
    check!("it does not try while a paste is on its way", there("uno"));
    app().erase_if_due(std::time::Instant::now() + std::time::Duration::from_secs(1));
    check!("but right after", !there("uno"));
    // Changed in its own window, which stays open when the panel closes.
    for written in [false, true] {
        start();
        let uno = find_id("uno");
        fail();
        if !written {
            refuse(true);
        }
        app().rewrite(Some(uno), "uno, cambiato");
        if !written {
            refuse(false);
        }
        open();
        let (seen, title) = (shown().len(), if written { "uno, cambiato" } else { "uno" });
        close();
        check!(format!("a deleted clip comes back changed only if that is written: {written}"), {
            seen == if written { 4 } else { 3 } && there(title) == written
        });
    }

    // 3. Everything is as it was.
    start();
    let id = |t: &str| app().store().rows(&Query::parse(t), None).expect("rows")[0].id;
    let pins = [id("quattro"), id("due"), id("tre")];
    pins.iter().for_each(|p| app().toggle_pin(&[*p]));
    app().rename(pins[1], "Mio");
    app().with_panel(|p| p.reload());
    let all = ["quattro", "Mio", "tre", "uno"];
    check!("three pinned clips, one with a name", shown() == all);
    app().with_panel(|p| p.select_first());
    down(none);
    let before = app().store().clip(pins[1]).expect("clip");
    delete();
    check!("a pinned one with a name goes too", shown() == ["quattro", "tre", "uno"]);
    undo();
    check!("command-Z brings it back in its place", shown() == all && chosen() == ["Mio"]);
    check!("with its pin, its name and its dates", app().store().clip(pins[1]).expect("clip") == before);
    close();
    check!("and it stays", on_disk() == all);

    // 4. From the last thing done to the first.
    start();
    app().apply(Settings { ignored_apps: vec!["com.apple.mail".into()], ..app().settings() });
    let ignored = || app().settings().ignored_apps;
    down(none);
    delete();
    delete();
    let menu = app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
    let never = items(&menu).iter().position(|i| i.0 == (tr().never_save_from)("Notes")).expect("in the menu");
    menu.performActionForItemAtIndex(never as isize);
    check!("two clips deleted and an app ignored", {
        shown() == ["tre", "quattro"] && ignored() == ["com.apple.mail", "com.apple.Notes"]
    });
    undo();
    check!("command-Z takes the app out of the list first", {
        ignored() == ["com.apple.mail"] && shown() == ["tre", "quattro"]
    });
    undo();
    check!("then comes the second clip", shown() == ["due", "tre", "quattro"] && chosen() == ["due"]);
    undo();
    check!("then the first", shown() == ["uno", "due", "tre", "quattro"] && chosen() == ["uno"]);
    undo();
    check!("and then nothing", shown().len() == 4 && ignored().len() == 1 && is_open());

    // 5. One press, one deletion.
    down(none);
    delete();
    (0..5).for_each(|_| keyboard(mtm, NSEventType::KeyDown, 51, "\u{7f}", command, true));
    check!("keeping command-delete down deletes one clip", shown().len() == 3);
    let pinned = || app().store().rows(&Query::default(), None).expect("rows").iter().filter(|r| r.pinned).count();
    press(mtm, 35, "p", command);
    (0..3).for_each(|_| keyboard(mtm, NSEventType::KeyDown, 35, "p", command, true));
    check!("and command-P pins once", pinned() == 1);

    // The text while one is writing it, the clip once one has gone to it.
    let field = || find::<NSSearchField>(&page()).remove(0);
    let typed = || field().stringValue().to_string();
    let write = |s: &str| {
        let e = field().currentEditor().expect("the search has the keyboard");
        // SAFETY: a method of every text view. No range means where the caret is.
        let _: () = unsafe {
            msg_send![&*e, insertText: &*NSString::from_str(s), replacementRange: NSRange::new(NSNotFound as usize, 0)]
        };
        spin(mtm, 0.03);
    };
    start();
    write("ue");
    check!("a search selects what it finds", typed() == "ue" && shown() == ["due"] && chosen() == ["due"]);
    text("altre due");
    check!("a new copy does not count as a choice", shown() == ["altre due", "due"] && chosen() == ["due"]);
    delete();
    check!("command-delete empties the search, and no clip goes", typed().is_empty() && shown().len() == 5);
    (0..5).for_each(|_| keyboard(mtm, NSEventType::KeyDown, 51, "\u{7f}", command, true));
    delete();
    check!("nor does any if one insists", shown().len() == 5);
    write("nota");
    write(" x");
    press(mtm, 123, "\u{F702}", command);
    if let Some(e) = field().currentEditor() {
        e.setSelectedRange(NSRange::new(4, 0));
    }
    delete();
    check!("only what is before the caret", typed() == " x");
    app().with_panel(|p| p.type_text(""));
    let choices: [(&str, &dyn Fn()); 4] = [
        ("an arrow", &|| {
            down(none);
            press(mtm, 126, "\u{F700}", none);
        }),
        ("command-up", &|| press(mtm, 126, "\u{F700}", command)),
        ("the mouse", &|| _ = app().with_panel(|p| p.point_at_row(1))),
        ("the menu", &|| _ = app().with_panel(|p| p.clip_menu(1))),
    ];
    for (how, choose) in choices {
        app().with_panel(|p| p.type_text(""));
        write("e");
        let (before, first) = (shown(), chosen());
        choose();
        delete();
        check!(format!("after {how} it is about the clip"), {
            typed() == "e" && first == before[..1] && shown() == before[1..]
        });
        undo();
    }

    // Two things to undo with the same key: the last one goes first.
    start();
    write("e");
    down(none);
    down(none);
    let (before, second) = (shown(), chosen());
    delete();
    write("n");
    check!("one deletes a clip, then writes", typed() == "en" && shown().is_empty());
    undo();
    check!("command-Z takes back the text first", typed() == "e" && shown().len() == before.len() - 1);
    undo();
    check!("then the clip, and the search stays", typed() == "e" && shown() == before && chosen() == second);
    undo();
    check!("then the text written before", typed().is_empty() && shown().len() == 4);
    down(none);
    delete();
    write("quattro");
    press(mtm, 53, "\u{1b}", none);
    undo();
    check!("a search that was closed does not come back", typed().is_empty() && shown().len() == 4);
    // With one of our windows active, macOS offers the key to the panel before the menu.
    down(none);
    delete();
    let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
    let event = key_event(&window, 6, "z", command, false).expect("an event");
    check!("the Edit menu does not get there first", window.performKeyEquivalent(&event) && shown().len() == 4);

    // The same after an app is ignored, with the key and with the button.
    let press_button = || {
        let button = app().with_panel(|p| p.notice_button()).flatten().expect("the button");
        // SAFETY: a click with no sender is allowed.
        unsafe { button.performClick(None) };
    };
    let ways: [(&str, &dyn Fn()); 2] = [("command-Z", &undo), ("the button", &press_button)];
    for (how, take_back) in ways {
        start();
        write("e");
        let before = ignored();
        let menu = app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
        let never = items(&menu).iter().position(|i| i.0 == (tr().never_save_from)("Notes")).expect("in the menu");
        menu.performActionForItemAtIndex(never as isize);
        let more = ignored().len() > before.len();
        take_back();
        check!(format!("{how} takes back the app that was ignored, not the search before it"), {
            more && ignored() == before && typed() == "e"
        });
    }
    start();

    // Out of sight.
    app().with_panel(|p| p.select_first());
    delete();
    check!("the clip is still on the disk", shown() == ["due", "tre", "quattro"] && there("uno"));
    app().with_panel(|p| p.type_text("tre"));
    undo();
    check!("a search that would hide the clip goes away", {
        typed().is_empty() && shown().len() == 4 && chosen() == ["uno"]
    });
    delete();
    app().with_panel(|p| p.set_filter(2));
    undo();
    check!("and so does a filter", shown().len() == 4 && chosen() == ["uno"]);
    (1..=30).for_each(|i| text(&format!("nota {i}")));
    app().with_panel(|p| p.select_first());
    press(mtm, 126, "\u{F700}", none);
    delete();
    app().with_panel(|p| p.select_first());
    undo();
    check!("one far away is scrolled to", chosen() == ["quattro"] && shown().iter().any(|t| t == "quattro"));

    // What the footer says.
    start();
    let says = || app().with_panel(|p| p.footer_text()).unwrap_or_default();
    let button = || app().with_panel(|p| p.notice_button()).flatten();
    let opened = says();
    down(none);
    let usual = says();
    delete();
    check!("the footer says that it is deleted, with a button", {
        says() == tr().did_delete && button().is_some_and(|b| b.title().to_string().starts_with(tr().undo))
    });
    text("intanto");
    app().with_panel(|p| p.point_at_row(3));
    spin(mtm, 0.3);
    check!("a new copy and the mouse leave it there", says() == tr().did_delete && button().is_some());
    keyboard(mtm, NSEventType::KeyDown, 51, "\u{7f}", command, true);
    check!("and so does a key still down", button().is_some());
    // SAFETY: a click with no sender is allowed.
    unsafe { button().expect("the button").performClick(None) };
    check!("the button brings the clip back", chosen() == ["uno"] && says() == usual && button().is_none());
    delete();
    down(none);
    check!("the next key takes it away", says() == usual && button().is_none());
    undo();
    check!("and one can still undo", shown().len() == 5);
    delete();
    let click = |at: NSPoint, kind| {
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, at, none, 0.0, app().with_panel(|p| p.windows().0.windowNumber()).unwrap_or(0), None, 0, 1, 1.0,
        );
        app().with_panel(|p| p.windows().0).expect("the panel is open").sendEvent(&event.expect("an event"));
    };
    let gear = app().with_panel(|p| p.gear()).flatten().expect("the gear");
    gear.setEnabled(false);
    click(gear.convertRect_toView(gear.bounds(), None).mid(), NSEventType::LeftMouseDown);
    check!("a click somewhere else too", says() == usual);
    delete();
    text("due");
    check!("not the one of a clip that was copied again", shown().contains(&"due".to_string()));
    close();
    open();
    check!("nothing is left of it at the next opening", says() == opened && !app().can_undo());
    down(none);
    let first = shown().remove(0);
    delete();
    text(&first);
    check!("copied again, there is nothing to undo", says() == usual && !app().can_undo());

    start();
    down(none);
    delete();
    delete();
    text("uno");
    check!("the button stays if what comes back is something else", says() == tr().did_delete && button().is_some());
    press_button();
    check!("and does its own work", shown() == ["uno", "due", "tre", "quattro"] && !app().can_undo());
    app().with_panel(|p| p.select_first());
    down(shift);
    delete();
    text("uno");
    check!("one of two copied again leaves the button for the other", {
        shown() == ["uno", "tre", "quattro"] && button().is_some()
    });
    text("due");
    check!("which goes away with the last one", says() == opened && button().is_none());

    // An app, by name.
    let menu = || {
        let menu = app().with_panel(|p| p.clip_menu(1)).expect("the panel is open");
        let line = |i: Retained<NSMenuItem>| if i.isSeparatorItem() { "-".into() } else { i.title().to_string() };
        menu.itemArray().iter().map(line).collect::<Vec<_>>()
    };
    let never = (tr().never_save_from)("Notes");
    check!("never save stays away from delete", menu().ends_with(&[never.clone(), "-".into(), tr().delete.into()]));
    app().with_panel(|p| p.point_at_row(1));
    app().never_save_from("com.apple.Notes", "Notes");
    check!("the footer says that too", says() == (tr().did_ignore)("Notes") && button().is_some());
    check!("and the menu does not offer it again", {
        let menu = menu();
        !menu.contains(&never)
            && menu.ends_with(&["-".into(), tr().delete.into()])
            && !menu.ends_with(&["-".into(), "-".into(), tr().delete.into()])
    });
    undo();
    check!("until it is undone", menu().contains(&never));

    // A long name leaves room for the button, whatever the width.
    let long = "Un’applicazione dal nome davvero molto lungo, di quelle che non finiscono mai";
    app().never_save_from("com.example.long", long);
    let fits = || {
        let (b, main) = (button().expect("the button"), app().with_panel(|p| p.windows().0).expect("the panel"));
        let right = b.convertRect_toView(b.bounds(), None).max().x;
        let first = app().with_panel(|p| p.footer_buttons()).expect("the panel is open");
        let icons = first.iter().map(|b| b.convertRect_toView(b.bounds(), None).origin.x).fold(f64::INFINITY, f64::min);
        right <= icons && right > main.frame().size.width - 160.0
    };
    let main = app().with_panel(|p| p.windows().0).expect("the panel is open");
    let mut wider = main.frame();
    let narrow = fits();
    wider.size.width += 120.0;
    main.setFrame_display(wider, true);
    check!("a long name leaves room for the button", narrow && fits());
    arranged(mtm);
    app().reset_panel();

    // The text of a clip deleted while it was being changed.
    start();
    down(none);
    let id = app().with_panel(|p| p.selected()).flatten().expect("a clip");
    delete();
    app().rewrite(Some(id), "uno, cambiato");
    close();
    check!("a changed text is not lost with its clip", there("uno, cambiato") && on_disk().len() == 4);
    close();
    app().delete(&app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect::<Vec<_>>());
    app().apply(Settings::default());
}

/// ⌫ alone deletes clips too, but never while it may still be about the search.
pub(super) fn deleting(mtm: MainThreadMarker, board: &NSPasteboard) {
    const BACK: u16 = 51;
    const FORWARD: u16 = 117;
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let shift = NSEventModifierFlags::Shift;
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let field = || {
        let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
        find::<NSSearchField>(&page).remove(0)
    };
    let typed = || field().stringValue().to_string();
    let writing = || field().currentEditor().expect("the search has the keyboard");
    let write = |s: &str| {
        let range = NSRange::new(NSNotFound as usize, 0);
        // SAFETY: a method of every text view. No range means where the caret is.
        let _: () = unsafe { msg_send![&*writing(), insertText: &*NSString::from_str(s), replacementRange: range] };
        spin(mtm, 0.03);
    };
    let chosen = || app().with_panel(|p| p.chosen()).unwrap_or_default();
    let selected = || {
        let id = app().with_panel(|p| p.selected()).flatten()?;
        Some(app().store().clip(id).expect("clip").expect("exists").title)
    };
    let is = |title: &str| selected().as_deref() == Some(title);
    let point = |row: isize| _ = app().with_panel(|p| p.point_at_row(row));
    let down = |flags| press(mtm, 125, "\u{F701}", flags);
    let undo = || press(mtm, 6, "z", command);
    // The time is that of the event: the tests need not wait.
    let clock = Cell::new(0.0);
    let hit = |code: u16, flags: NSEventModifierFlags, after: f64, repeated: bool| {
        clock.set(clock.get() + after);
        let s = NSString::from_str(if code == BACK { "\u{7f}" } else { "\u{F728}" });
        // As a real keyboard does.
        let flags = if code == FORWARD { flags | NSEventModifierFlags::Function } else { flags };
        let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown, NSPoint::ZERO, flags, clock.get(), window.windowNumber(), None, &s, &s, repeated, code,
        );
        send(mtm, window, event);
    };
    // Long after anything else, and one right after the other.
    let delete = |code| hit(code, none, 10.0, false);
    let tap = |code| hit(code, none, 0.2, false);
    let keep = |code| (0..5).for_each(|_| hit(code, none, 0.05, true));
    let all = ["uno", "due", "tre", "quattro"];
    let start = || {
        app().close_panel();
        spin(mtm, 0.02);
        app().store().clear().expect("cleared");
        app().apply(Settings::default());
        all.iter().rev().for_each(|s| text(s));
        app().open_panel(false);
        spin(mtm, 0.05);
        clock.set(NSProcessInfo::processInfo().systemUptime());
    };

    for (key, code) in [("delete", BACK), ("forward delete", FORWARD)] {
        // What it deletes, and how it comes back.
        start();
        delete(code);
        check!(format!("{key} with nothing selected deletes nothing"), titles("") == all && selected().is_none());
        point(2);
        delete(code);
        check!(format!("{key} deletes the clip under the mouse"), titles("") == ["uno", "tre", "quattro"]);
        check!("and the footer says it", { app().with_panel(|p| p.notice_button()).flatten().is_some() && is("tre") });
        keep(code);
        check!(format!("{key} kept down deletes one"), {
            titles("").len() == 3 && app().with_panel(|p| p.notice_button()).flatten().is_some()
        });
        tap(code);
        check!("pressed again, it deletes the next one", titles("") == ["uno", "quattro"] && is("quattro"));
        undo();
        check!("command-Z brings back the last one", titles("") == ["uno", "tre", "quattro"] && is("tre"));
        undo();
        check!("and then the first", titles("") == all && is("due"));
        app().with_panel(|p| p.select_first());
        down(none);
        delete(code);
        check!(format!("{key} deletes the clip chosen with the arrows"), titles("") == ["uno", "tre", "quattro"]);
        undo();
        app().with_panel(|p| p.select_first());
        down(shift);
        delete(code);
        check!(format!("{key} deletes several clips"), titles("") == ["tre", "quattro"] && chosen().is_empty());
        keep(code);
        check!("also when kept down, the button to undo stays", {
            app().with_panel(|p| p.notice_button()).flatten().is_some()
        });
        tap(code);
        check!("and then nothing else", titles("") == ["tre", "quattro"]);
        undo();
        check!("they come back together", titles("") == all && chosen().len() == 2);

        // With a text it is about the text, wherever the mouse is.
        start();
        write("tre");
        if code == FORWARD {
            writing().setSelectedRange(NSRange::new(0, 0));
        }
        let left = if code == BACK { ["tr", "t", ""] } else { ["re", "e", ""] };
        for left in left {
            point(1);
            tap(code);
            check!(format!("{key} edits the search: “{left}”"), typed() == left && titles("") == all);
        }
        check!("once it is empty nothing is selected", selected().is_none());
        // The mouse is bumped, and the row under it is selected.
        point(1);
        check!("the mouse selects a clip", is("uno"));
        (0..6).for_each(|_| tap(code));
        check!(format!("{key} pressed many times to empty the search deletes no clip"), titles("") == all);
        delete(code);
        check!("but it does after a pause", titles("") == all[1..]);
        undo();

        // The same with one long press, also when the first repeat takes its time.
        write("t");
        if code == FORWARD {
            writing().setSelectedRange(NSRange::new(0, 0));
        }
        delete(code);
        check!("one press empties a short search", typed().is_empty());
        point(1);
        hit(code, none, 2.0, true);
        keep(code);
        check!(format!("{key} kept down to empty the search deletes no clip"), titles("") == all && is("uno"));
        tap(code);
        check!("nor does letting go and pressing again", titles("") == all);

        // Whatever emptied the search, the taps that were meant for it may still come.
        let escape = || press(mtm, 53, "\u{1b}", none);
        // As the clear button and Cut do, without the pasteboard.
        let cut = || {
            writing().setSelectedRange(NSRange::new(0, 3));
            write("");
        };
        // The clip that comes back is not among the results, so the search goes away.
        let bring_back = || {
            point(1);
            press(mtm, 51, "\u{7f}", command);
            app().with_panel(|p| p.set_filter(2));
            undo();
        };
        for (how, empty) in [("escape", &escape as &dyn Fn()), ("cutting", &cut), ("undoing", &bring_back)] {
            start();
            write("tre");
            empty();
            check!(format!("{how} empties the search"), typed().is_empty() && titles("") == all);
            point(1);
            // One pressed before, that arrives late, does not make the pause shorter.
            hit(code, none, -0.8, false);
            hit(code, none, 0.9, false);
            (0..6).for_each(|_| tap(code));
            keep(code);
            check!(format!("{key} right after {how} deletes no clip"), titles("") == all && is("uno"));
            delete(code);
            check!("but it does after a pause", titles("") == all[1..]);
        }

        // While an input method is composing, the key is its own.
        start();
        let (nowhere, caret) = (NSRange::new(NSNotFound as usize, 0), NSRange::new(1, 0));
        // SAFETY: a method of every text view.
        let _: () = unsafe {
            msg_send![&*writing(), setMarkedText: ns_string!("か"), selectedRange: caret, replacementRange: nowhere]
        };
        point(1);
        delete(code);
        check!(format!("{key} leaves clips alone while composing"), titles("") == all);
        app().with_panel(|p| p.type_text(""));
        point(1);
        tap(code);
        check!("also right after", titles("") == all);

        // While a name is being written, too.
        start();
        point(1);
        press(mtm, 15, "r", command);
        check!("a name is being written", name_field().is_some());
        (0..3).for_each(|_| delete(code));
        check!(format!("{key} in an empty name deletes no clip"), titles("").len() == 4 && name_field().is_some());
        press(mtm, 53, "\u{1b}", none);

        // Other modifiers make it another key, unless they are down for the shortcut.
        let control = NSEventModifierFlags::Control;
        for flags in [shift, control, NSEventModifierFlags::Option] {
            point(2);
            hit(code, flags, 10.0, false);
        }
        check!(format!("{key} with other modifiers deletes no clip"), titles("") == all);
        app().close_panel();
        app().open_panel(false);
        for held in [command | shift, control | NSEventModifierFlags::Option] {
            app().with_panel(|p| p.hold(8, held));
            point(1);
            hit(code, held, 10.0, false);
            check!(format!("{key} works with the shortcut still down"), titles("") == all[1..]);
            app().with_panel(|p| p.modifiers(none));
            undo();
        }
    }
    app().close_panel();
    spin(mtm, 0.05);
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
}
