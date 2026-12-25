//! The side preview, the text in images, and the place and size of the panel.

use super::FAILED;
use super::helpers::{
    Item, arranged, beside, clips, contrast, copy, cut, drawing, edge, find, frame, hold, inside, items, lined_up,
    look_at_board, newest, on_screen, painting, press, preview, resized, spin, titles, wait, wait_long, written,
};
use crate::app::app;
use crate::strings::tr;
use crate::views::Tile;
use copylatch_core::{Arrangement, Kind, Look, PanelPosition, Query, Settings, Theme, text, uti};
use objc2::rc::{Retained, autoreleasepool};
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityImageRole, NSBezierPath, NSBitmapImageFileType, NSButton, NSColor,
    NSEventModifierFlags, NSMenu, NSMenuDelegate, NSPasteboard, NSScrollView, NSTextField, NSTextSelectionDataSource,
    NSTextView, NSView, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::path::Path;

// MARK: Pictures

/// Pictures come in different ways from different apps, and the mouse makes them large.
pub(super) fn pictures(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    app().store().clear().expect("cleared");
    // In the middle, so the room for the preview does not depend on the pointer.
    let settings = Settings { position: copylatch_core::PanelPosition::Center, ..Settings::default() };
    app().apply(settings.clone());
    let count = |kind| app().store().rows(&Query::default(), Some(kind)).expect("rows").len();
    let offers = |t: &str| board.types().is_some_and(|all| all.iter().any(|o| o.to_string() == t));

    let shot = painting(2400, 1500, 3, NSBitmapImageFileType::PNG);
    let file = dir.join("Schermata 1@2x.png");
    std::fs::write(&file, &shot).expect("sample file");
    let url = format!("file://{}", file.display()).replace(' ', "%20");
    let shot: Item = &[(uti::FILE_URL, url.as_bytes()), (uti::PNG, &shot)];
    copy(mtm, board, "CleanShot X", &[shot]);
    let id = newest();
    let clip = app().store().clip(id).expect("clip").expect("exists");
    check!("a screenshot copied as a file is a picture", clip.kind == Kind::Image && clip.size == Some((2400, 1500)));
    check!("with its thumbnail", app().store().thumbnail(id).expect("thumb").is_some());
    check!("and found by the name of its file", titles("schermata").len() == 1);
    app().use_clip(id, false, true);
    check!("it is pasted as both", offers(uti::FILE_URL) && offers(uti::PNG));
    std::fs::remove_file(&file).expect("deleted");
    app().use_clip(id, false, true);
    check!("or just as a picture once the file is gone", !offers(uti::FILE_URL) && offers(uti::PNG));

    let icon = painting(64, 64, 1, NSBitmapImageFileType::TIFF);
    let finder: Item = &[(uti::FILE_URL, b"file:///nowhere/foto.png"), ("com.apple.icns", b"icon"), (uti::TIFF, &icon)];
    copy(mtm, board, "Finder", &[finder]);
    check!("an icon added by Finder is not the picture", (count(Kind::Image), count(Kind::File)) == (1, 1));
    let [one, two] = [2, 3].map(|seed| painting(64, 64, seed, NSBitmapImageFileType::TIFF));
    copy(mtm, board, "Mail", &[&[(uti::FILE_URL, b"file:///nowhere/logo.png"), (uti::TIFF, &one)]]);
    copy(mtm, board, "Mail", &[&[(uti::FILE_URL, b"file:///nowhere/logo.png")], &[(uti::TIFF, &two)]]);
    check!("a TIFF next to a file is, also as a separate item", (count(Kind::Image), count(Kind::File)) == (3, 1));
    app().store().clear().expect("cleared");
    app().apply(Settings { save_files: false, ..settings.clone() });
    copy(mtm, board, "Finder", &[finder]);
    copy(mtm, board, "Finder", &[finder, shot]);
    copy(mtm, board, "CleanShot X", &[shot]);
    check!("without files, screenshots are still kept", (count(Kind::Image), count(Kind::File)) == (1, 0));
    app().store().clear().expect("cleared");
    app().apply(Settings { save_images: false, ..settings.clone() });
    copy(mtm, board, "CleanShot X", &[shot]);
    check!("without images, only their file is", (count(Kind::Image), count(Kind::File)) == (0, 1));
    app().apply(settings);

    // Every preview, from the same place, without the mouse on it and with it.
    let show = |items: &[Item]| {
        copy(mtm, board, "CleanShot X", items);
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        let look = || {
            let place = preview(mtm).expect("the preview is open");
            let whole = app().with_panel(|p| p.windows().1).flatten().is_some_and(|w| cut(&w).is_empty());
            (place.size, whole && beside(place, frame()) && on_screen(mtm, place))
        };
        let (usual, usual_fits) = look();
        app().with_panel(|p| p.point_at(p.selected()));
        // Enough for those that grow to begin.
        spin(mtm, 0.3);
        let (pointed, pointed_fits) = look();
        app().close_panel();
        spin(mtm, 0.1);
        (usual, pointed, usual_fits && pointed_fits)
    };
    let (text, text_pointed, text_fits) = show(&[&[(uti::TEXT, b"solo testo")]]);
    let (icon, icon_pointed, icon_fits) = show(&[&[(uti::PNG, &painting(120, 80, 2, NSBitmapImageFileType::PNG))]]);
    let (shot, large, large_fits) = show(&[shot]);
    let (scroll, tall, tall_fits) = show(&[&[(uti::PNG, &painting(900, 4500, 5, NSBitmapImageFileType::PNG))]]);
    check!("pictures are small without the mouse", [icon, shot, scroll].iter().all(|s| s.width == text.width));
    check!(format!("and large under it ({} × {})", large.width, large.height), {
        large.width > shot.width && large.height > shot.height
    });
    check!("a small one is not blown up, nor a text", icon_pointed == icon && text_pointed == text);
    check!(format!("a tall one uses the height of the screen ({})", tall.height), tall.height > large.height);
    check!("previews stay on the screen, beside the panel, and whole", {
        text_fits && icon_fits && large_fits && tall_fits
    });
    app().apply(Settings::default());
}

// MARK: Text in images

/// Reads all the images, without the pauses that there are when nobody uses the Mac.
fn read_all(mtm: MainThreadMarker) -> bool {
    wait_long(mtm, &|| {
        app().reader().read_others();
        !app().reader().is_busy() && app().store().unread_image().expect("images").is_none()
    })
}

/// Reads text in made-up images, with the real process that does it.
pub(super) fn reading(mtm: MainThreadMarker, board: &NSPasteboard) {
    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    let (white, black) = (NSColor::whiteColor(), NSColor::blackColor());
    let page = |lines: &[&str]| written(1600, 900, 32.0, Some(&white), &black, lines);
    let copy_png = |png: &[u8]| {
        copy(mtm, board, "CleanShot X", &[&[(uti::PNG, png)]]);
        app().store().rows(&Query::default(), None).expect("rows")[0].id
    };
    let found = |q: &str| -> Vec<i64> {
        app().store().rows(&Query::parse(q), None).expect("rows").iter().map(|r| r.id).collect()
    };
    let text_of = |id: i64| app().store().image_text(id).expect("text").unwrap_or_default();

    let bill = page(&["Perché la città è così bella?", "Fattura n. 4821 del 12 marzo"]);
    let mixed = page(&["Cannot open the file: permission denied", "会議は木曜日の午後に始まります"]);
    let (bill, mixed) = (copy_png(&bill), copy_png(&mixed));
    let photo = copy_png(&painting(1600, 1000, 1, NSBitmapImageFileType::PNG));
    check!("images are listed before anyone reads them", found("").len() == 3 && found("fattura").is_empty());
    app().reader().hold(false);
    let start = std::time::Instant::now();
    check!("the images that were already there are read", read_all(mtm));
    println!("     reading three images, the first time: {:.1} s", start.elapsed().as_secs_f64());
    check!("an image is found by its text, in Italian", found("PERCHE citta 4821") == [bill]);
    check!("in English", found("permission denied") == [mixed]);
    check!("and in Japanese", found("木曜日") == [mixed]);
    check!(
        "with its accents and its lines",
        text_of(bill) == "Perché la città è così bella?\nFattura n. 4821 del 12 marzo"
    );
    let store = |id| (app().store().is_read(id).expect("read"), app().store().has_image_text(id).expect("text"));
    check!("one without text is read and has none", store(photo) == (true, false));

    // The menu and the preview, on the image without text, then on the one with it.
    app().open_panel(false);
    let offers = |row: isize| {
        let menu = app().with_panel(|p| p.clip_menu(row)).expect("the panel is open");
        preview(mtm);
        let window = app().with_panel(|p| p.windows().1).flatten().expect("the preview is open");
        let buttons = find::<NSButton>(&window.contentView().expect("contents"));
        let button = buttons.iter().any(|b| b.title().to_string() == tr().copy_text);
        (items(&menu).iter().position(|i| i.0 == tr().copy_text), button)
    };
    check!("without text there is nothing to copy", offers(1) == (None, false));
    let (item, button) = offers(2);
    check!("with text, the menu and the preview offer it", item == Some(1) && button);
    let menu = app().with_panel(|p| p.clip_menu(3)).expect("the panel is open");
    menu.performActionForItemAtIndex(1);
    spin(mtm, 0.1);
    let types: Vec<String> = board.types().map(|t| t.iter().map(|t| t.to_string()).collect()).unwrap_or_default();
    let text = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
    check!(
        "it copies the text and not the image",
        text.as_ref() == Some(&text_of(bill)) && !types.iter().any(|t| t == uti::PNG)
    );
    check!("and closes the panel, without pasting", app().with_panel(|_| ()).is_none());
    look_at_board(mtm, "Notes");
    check!("the text does not become another clip", found("").len() == 3 && found("")[0] == bill);

    // From here on, what is copied is read by itself.
    app().open_panel(false);
    app().with_panel(|p| p.type_text("ricevuta 77"));
    let png = page(&["Ricevuta 77"]);
    let fresh = copy_png(&png);
    check!("a new image is there before its text", !store(fresh).0 && app().with_panel(|p| p.count()) == Some(0));
    let start = std::time::Instant::now();
    let listed = || app().with_panel(|p| p.count()) == Some(1);
    check!("which reaches the open search by itself", (0..20).any(|_| wait(mtm, &listed)));
    println!("     reading one image, and showing it: {:.1} s", start.elapsed().as_secs_f64());
    app().close_panel();
    copy_png(&painting(300, 200, 3, NSBitmapImageFileType::PNG));
    read_all(mtm);
    copy_png(&png);
    check!(
        "copied again it keeps the text, and is not read twice",
        !app().reader().is_busy() && found("ricevuta") == [fresh]
    );

    // Shapes that a single look would miss.
    let lines: Vec<String> = (1..=150).map(|i| format!("Riga {i} di una pagina molto lunga")).collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let long = copy_png(&written(1200, 6600, 26.0, Some(&white), &black, &lines));
    let menu =
        "lampada finestra treno giardino ponte carta fiume scala vento mercato porta libro strada notte mare pietra";
    let small = copy_png(&written(2560, 1440, 13.0, Some(&white), &black, &[menu, "Archivio 2024", menu]));
    let clear = copy_png(&written(800, 300, 26.0, None, &black, &["nero su trasparente"]));
    let glass = copy_png(&written(800, 300, 26.0, None, &white, &["bianco su trasparente"]));
    let mut broken = page(&["mai letto"]);
    broken.truncate(200);
    let broken = copy_png(&broken);
    check!("odd images are read too", read_all(mtm));
    let read = text_of(long);
    let all = lines.iter().filter(|l| read.lines().any(|r| r == **l)).count();
    check!(format!("a long page is read to the end, in order ({all} of 150)"), all > 145 && read.ends_with(lines[149]));
    check!(
        "small letters on a large screen are found, each line once",
        text_of(small) == format!("{menu}\nArchivio 2024\n{menu}")
    );
    check!("so is a text on nothing, dark or light", found("trasparente") == [glass, clear]);
    check!("a damaged image is not a problem", store(broken) == (true, false));

    app().apply(Settings { read_images: false, ..app().settings() });
    let ignored = copy_png(&page(&["non leggermi"]));
    app().reader().read_others();
    check!("turned off, nothing is read", !app().reader().is_busy() && !store(ignored).0);
    check!("but what was already read stays", found("fattura") == [bill]);
    app().apply(Settings { read_images: true, ..app().settings() });
    check!("turned on again, it catches up", read_all(mtm) && found("leggermi") == [ignored]);
    app().reader().hold(true);
    abandoned(&png);
    app().store().clear().expect("cleared");
    app().apply(Settings::default());
}

/// The reading process ends when the app does, even if it is killed.
fn abandoned(png: &[u8]) {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    let start = || {
        let program = std::env::current_exe().expect("this program");
        let pipes =
            Command::new(program).arg(crate::reader::ARGUMENT).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn();
        let mut child = pipes.expect("started");
        let mut input = child.stdin.take().expect("a pipe");
        input.write_all(&(png.len() as u64).to_le_bytes()).expect("sent");
        (child, input)
    };
    for (name, whole) in [("while it waits for the image", false), ("while it reads", true)] {
        let (mut child, mut input) = start();
        input.write_all(if whole { png } else { &png[..100] }).expect("sent");
        drop(input);
        let mut text = String::new();
        child.stdout.take().expect("a pipe").read_to_string(&mut text).expect("nothing");
        let failed = !child.wait().expect("ended").success();
        check!(format!("without the app the reading ends, {name}"), failed && text.is_empty());
    }
}

// MARK: Preview

/// A picture is large only while the mouse is on it, and gets there step by step.
pub(super) fn pointing(mtm: MainThreadMarker, board: &NSPasteboard) {
    const TITLE: isize = 0;
    app().store().clear().expect("cleared");
    copy(mtm, board, "Notes", &[&[(uti::TEXT, "Una riga dopo l'altra.\n".repeat(60).as_bytes())]]);
    for seed in [8, 9] {
        copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(2400, 1500, seed, NSBitmapImageFileType::PNG))]]);
    }
    let still = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
    let side = || app().with_panel(|p| p.preview()).flatten().expect("the preview is open");
    let point = |row: isize| app().with_panel(|p| p.point_at_row(row));
    // Without waiting for the delays, to look at what happens in between.
    let now = || app().with_panel(|p| p.update_preview());
    // From the top: a title, two pictures and a text.
    let look = |spot: u32| {
        app().close_panel();
        let panel = Arrangement { spot: Some((spot, 100_000)), ..Arrangement::default() };
        app().apply(Settings { panel, ..Settings::default() });
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        let small = preview(mtm).expect("the preview is open");
        check!("without the mouse a picture is small", side().is_large() == Some(false));
        point(1);
        now();
        let waits = side().is_large().is_none() && side().window().frame() == small;
        check!("under the mouse it starts from there", waits || still);
        let large = resized(mtm, true).expect("it gets large");
        check!("and gets large", large.size.width > small.size.width && large.size.height > small.size.height);
        (small, large)
    };
    let (small, large) = look(950_000);
    check!("on the left of the panel, the right edge stays", small.max().x == large.max().x);
    let (small, large) = look(50_000);
    check!("on its right, the left one", small.origin.x == large.origin.x);
    app().close_panel();
    app().open_panel(false);
    point(1);
    now();
    check!("with nothing selected, it starts small too", side().window().frame() == small || still);
    check!("and gets as large", resized(mtm, true) == Some(large));

    point(2);
    now();
    check!("another picture is large right away", side().is_large() == Some(true) && side().window().frame() == large);

    // From the list to the preview, and back out.
    point(TITLE);
    check!("away from it, a picture waits a little", side().is_large() == Some(true));
    let button = NSPoint::new(20.0, 20.0);
    app().with_panel(|p| p.point_at_preview(Some(button)));
    spin(mtm, 0.5);
    check!("on the preview it stays large, also over the buttons", side().is_large() == Some(true));
    app().with_panel(|p| p.point_at_preview(None));
    check!("without the mouse it goes back", resized(mtm, false) == Some(small));
    app().with_panel(|p| p.point_at_preview(Some(button)));
    spin(mtm, 0.5);
    check!("the buttons of a small one do nothing", side().is_large() == Some(false));
    let middle = side().content().expect("a picture").mid();
    app().with_panel(|p| p.point_at_preview(Some(middle)));
    check!("the picture itself does", resized(mtm, true) == Some(large));

    // The keyboard.
    press(mtm, 126, "\u{F700}", NSEventModifierFlags::empty());
    check!("with the arrows it is small again", wait(mtm, &|| side().is_large() == Some(false)));
    check!("at once", side().window().frame() == small);

    // The menu of a clip, which keeps the mouse for itself.
    point(1);
    check!("the mouse makes it large again", resized(mtm, true) == Some(large));
    app().with_panel(|p| p.menuDidClose(&NSMenu::new(mtm)));
    check!("after a menu it is small until the mouse moves", resized(mtm, false) == Some(small));

    // Halfway.
    point(1);
    now();
    side().grow(false);
    spin(mtm, 0.06);
    point(TITLE);
    now();
    check!("it can change its mind", resized(mtm, false) == Some(small));

    // A text is left alone, wherever it was scrolled.
    point(3);
    preview(mtm);
    let text = || side().window().contentView().and_then(|v| v.subviews().firstObject()).expect("a page");
    let before = text();
    point(TITLE);
    spin(mtm, 0.5);
    check!("a text stays as it is", text() == before);
    point(1);
    now();
    let start = side().window().frame().size;
    check!("after it, a picture starts small", start == small.size || still);
    app().close_panel();
    spin(mtm, 0.1);
    app().apply(Settings::default());
}

/// How high the text of a view comes out, as its own layout has it.
fn laid_out(view: &NSTextView) -> f64 {
    let layout = view.textLayoutManager().expect("the layout of a text");
    layout.ensureLayoutForRange(&layout.documentRange());
    layout.usageBoundsForTextContainer().size.height
}

/// The corners of a view, and how thick its edge is.
fn corners(view: &NSView) -> Option<(f64, f64)> {
    view.displayIfNeeded();
    let layer = view.layer()?;
    // SAFETY: properties of CALayer, with their types.
    unsafe {
        let whole: bool = msg_send![&*layer, masksToBounds];
        whole.then(|| (msg_send![&*layer, cornerRadius], msg_send![&*layer, borderWidth]))
    }
}

/// The preview shows all of a clip, with its parts in line and at the same distance.
pub(super) fn previewing(mtm: MainThreadMarker, board: &NSPasteboard) {
    const MESSAGE: &str = "Hi Marta, I moved the meeting to Thursday at ten. Please bring the signed copy with you. \
                           Talk to you tomorrow, Anna";
    const WORDS: [&str; 16] = [
        "a",
        "di",
        "the",
        "come",
        "Anna",
        "copia",
        "firmata",
        "meeting",
        "Thursday",
        "però",
        "12:30",
        "appuntamento",
        "I",
        "straightforward",
        "e-mail,",
        "casa.",
    ];
    let usual = Settings { position: PanelPosition::Center, ..Settings::default() };
    // Texts whose words fall everywhere on the line, and what other alphabets and code do.
    let mut seed = 7u32;
    let mut random = |below: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) % below
    };
    let mut texts: Vec<String> = (0..150)
        .map(|i| (0..6 + i % 60).map(|_| WORDS[random(WORDS.len() as u32) as usize]).collect::<Vec<_>>().join(" "))
        .collect();
    texts.extend([
        MESSAGE.into(),
        "Ciao".into(),
        String::new(),
        "Una riga\n\n\ne un'altra".into(),
        "fn main() {\n\tif true {\n\t\tprintln!(\"una riga di codice piuttosto lunga\");\n\t}\n}".into(),
        "https://example.com/articles/2026/12/a-very-long-address-without-spaces?with=many&parts=of&every=kind".into(),
        "~/Documents/Progetti/Una cartella/Relazione trimestrale definitiva (copia 2).pdf\n~/Desktop/foto.png".into(),
        "来週の木曜日の会議は十時に変更しました。署名した書類を持ってきてください。よろしくお願いします。".into(),
        "تم نقل الاجتماع إلى يوم الخميس في الساعة العاشرة، يرجى إحضار النسخة الموقعة معك".into(),
        "Ci vediamo 🎉👩‍👩‍👧 alle dieci 🇮🇹 davanti alla stazione, porta 📎📎📎 e anche il caffè ☕️ per tutti".into(),
        "l".repeat(3000),
        "l ".repeat(3000),
        "W".repeat(40),
    ]);
    let (mut cut, mut loose, mut tall, mut stuck) = (Vec::new(), 0, 0, 0);
    for text_size in Look::TEXT_SIZES {
        app().apply(Settings { look: Look { text_size, ..Look::default() }, ..usual.clone() });
        for text in &texts {
            autoreleasepool(|_| {
                let (view, size) = crate::preview::text_view(mtm, text).expect("a text");
                view.setFrameSize(size);
                view.layoutSubtreeIfNeeded();
                let needed = laid_out(&find::<NSTextView>(&view)[0]);
                // A longer one scrolls.
                if size.height < needed.min(crate::preview::MAX_CONTENT) {
                    cut.push(format!("{text_size}%, {needed} in {}: {}", size.height, text::prefix(text, 60)));
                }
                loose += usize::from(size.height >= needed + 1.0);
                let scrolls = view.downcast_ref::<NSScrollView>().is_some_and(|v| v.hasVerticalScroller());
                let longer = needed > crate::preview::MAX_CONTENT;
                tall += usize::from(longer);
                stuck += usize::from(scrolls != longer);
            });
        }
    }
    check!(format!("{} of {} texts are cut", cut.len(), texts.len() * Look::TEXT_SIZES.len()), cut.is_empty());
    cut.iter().take(5).for_each(|c| println!("     {c}"));
    check!(format!("and {loose} have empty room under them"), loose == 0);
    check!(format!("only the {tall} longer ones scroll, but for {stuck}"), tall > 0 && stuck == 0);

    // In the panel.
    app().store().clear().expect("cleared");
    app().apply(usual.clone());
    let page = || app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView()).expect("a page");
    let show = |items: &[Item]| {
        app().close_panel();
        copy(mtm, board, "Notes", items);
        app().open_panel(false);
        app().with_panel(|p| p.select_first());
        preview(mtm).expect("the preview is open");
        page()
    };
    let place = |view: &NSView| view.convertRect_toView(view.bounds(), None);
    let side = show(&[&[(uti::TEXT, MESSAGE.as_bytes())]]);
    let text = &find::<NSTextView>(&side)[0];
    let room = place(&text.enclosingScrollView().expect("its room"));
    check!("the end of a message is there", laid_out(text) <= room.size.height);
    // SAFETY: a text view always has its container.
    let padding = unsafe { text.textContainer() }.expect("a container").lineFragmentPadding();
    let facts = find::<NSTextField>(&side);
    let name = facts.iter().find(|f| f.stringValue().to_string() == tr().app).expect("the name of a fact");
    // Labels keep two points free on each side.
    check!("it begins over the facts", place(text).origin.x + padding == place(name).origin.x + 2.0);
    let gap = |views: &[Retained<NSButton>]| place(&views[1]).origin.x - place(&views[0]).max().x;
    check!("the buttons are as far apart as the filters", gap(&find::<NSButton>(&side)) == 6.0);

    let white = drawing(1200, 800, NSBitmapImageFileType::PNG, || {
        NSColor::whiteColor().set();
        NSBezierPath::fillRect(NSRect::new(NSPoint::ZERO, NSSize::new(1200.0, 800.0)));
    });
    let black = drawing(1200, 800, NSBitmapImageFileType::PNG, || {
        NSColor::blackColor().set();
        NSBezierPath::fillRect(NSRect::new(NSPoint::ZERO, NSSize::new(1200.0, 800.0)));
    });
    for (theme, png, own) in [(Theme::Light, &white, [255; 3]), (Theme::Dark, &black, [0; 3])] {
        app().apply(Settings { look: Look { theme, ..Look::default() }, ..usual.clone() });
        let side = show(&[&[(uti::PNG, png)]]);
        let picture = picture_of(&side);
        let pixel = picture.convertSizeFromBacking(NSSize::new(1.0, 1.0)).width;
        check!(format!("a picture has round corners, {theme:?}"), corners(&picture) == Some((8.0, pixel)));
        // SAFETY: the constant is AppKit's own.
        let image = unsafe { NSAccessibilityImageRole };
        check!("VoiceOver has its name, and knows what it is", {
            picture.isAccessibilityElement()
                && picture.accessibilityRole().is_some_and(|r| &*r == image)
                && picture.accessibilityLabel().is_some_and(|l| !l.is_empty())
        });
        check!("and an edge that stands out from it", edge(&picture, own).is_some_and(|e| contrast(e, own) >= 1.2));
    }
    app().apply(usual);
    // An eighth of the short side, as it is right now, up to 8 points.
    let round = |picture: &NSView| {
        let (size, pixel) = (picture.frame().size, picture.convertSizeFromBacking(NSSize::new(1.0, 1.0)).width);
        let radius = (size.width.min(size.height) / 8.0).min(8.0);
        corners(picture).is_some_and(|c| (c.0 - radius).abs() < 0.01 && c.1 == pixel)
    };
    for (width, height, radius) in [(16, 16, 2.0), (1240, 60, 1.5)] {
        let side = show(&[&[(uti::PNG, &painting(width, height, 1, NSBitmapImageFileType::PNG))]]);
        let picture = picture_of(&side);
        check!(format!("less round when it is small, {width} × {height}"), {
            corners(&picture).is_some_and(|c| c.0 == radius) && round(&picture)
        });
    }
    let before = picture_of(&page()).frame().size;
    app().with_panel(|p| p.point_at(p.selected()));
    resized(mtm, true).expect("it gets large");
    let large = picture_of(&page());
    check!("a strip gets rounder as it grows", large.frame().size.height > before.height && round(&large));

    // From a large picture to another one of a very different shape.
    let tall = painting(400, 2000, 2, NSBitmapImageFileType::PNG);
    let wide = painting(2000, 400, 3, NSBitmapImageFileType::PNG);
    show(&[&[(uti::PNG, &tall)]]);
    show(&[&[(uti::PNG, &wide)]]);
    app().with_panel(|p| p.point_at_row(2));
    resized(mtm, true).expect("the tall one gets large");
    app().with_panel(|p| p.point_at_row(1));
    app().with_panel(|p| p.update_preview());
    let moves = app().with_panel(|p| p.preview()).flatten().expect("the preview is open").halfway();
    let picture = picture_of(&page());
    let NSSize { width, height } = picture.frame().size;
    check!(format!("halfway a picture is not stretched, {width:.0} × {height:.0}"), {
        let still = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        (moves || still) && (width / height - 5.0).abs() < 0.05
    });
    check!("and has the corners of that size", round(&picture));
    resized(mtm, true).expect("the wide one is there");
    let NSSize { width, height } = picture_of(&page()).frame().size;
    check!(format!("then it is whole, {width} × {height}"), width.fract() == 0.0 && height == (width / 5.0).round());

    // From the end of what is on show to the buttons.
    app().with_panel(|p| p.extend(true));
    app().with_panel(|p| p.update_preview());
    let side = page();
    let last = |side: &NSView| {
        find::<NSTextField>(side).iter().map(|f| place(f).origin.y).fold(f64::INFINITY, f64::min)
            - place(&find::<NSButton>(side)[0]).max().y
    };
    let several = last(&side);
    let one = last(&show(&[&[(uti::TEXT, b"nota")]]));
    check!(format!("the buttons are as close to several clips ({several}) as to one ({one})"), {
        (several - one).abs() <= 2.0
    });
    app().close_panel();
    spin(mtm, 0.1);
    app().apply(Settings::default());
}

fn picture_of(side: &NSView) -> Retained<Tile> {
    find::<Tile>(side).pop().expect("a picture")
}

// MARK: Place and size

/// Pulls the panel by a point, and says where it ends up.
fn pull(mtm: MainThreadMarker, from: NSPoint, by: f64) -> NSRect {
    let before = frame();
    hold(mtm, from, NSSize::new(by, 0.0));
    (0..20).map(|_| arranged(mtm)).find(|now| *now != before).unwrap_or(before)
}

/// Moves and resizes the panel as macOS does for whoever drags it.
pub(super) fn arranging(mtm: MainThreadMarker, board: &NSPasteboard) {
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let mine = || app().settings().panel;
    let usual = Arrangement::default();
    let drag = |to: NSRect| {
        app().with_panel(|p| p.windows().0.setFrame_display(to, true));
        arranged(mtm)
    };
    let reopen = |from_icon: bool| {
        app().close_panel();
        spin(mtm, 0.05);
        app().open_panel(from_icon);
        app().with_panel(|p| p.select_first());
        spin(mtm, 0.05);
        frame()
    };
    let grown = |f: NSRect, width: f64, height: f64| {
        // From the bottom right corner: the top left one stays.
        let size = NSSize::new(f.size.width + width, f.size.height + height);
        NSRect::new(NSPoint::new(f.origin.x, f.origin.y - height), size)
    };
    let moved = |f: NSRect, x: f64, y: f64| NSRect::new(NSPoint::new(f.origin.x + x, f.origin.y + y), f.size);
    // The list takes what the window gives, and its rows take all of the list.
    let filled = || {
        let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
        let page = window.contentView().expect("contents");
        let list = page.subviews().iter().find_map(|v| v.downcast::<NSScrollView>().ok()).expect("the list");
        let (page, room) = (page.frame().size, list.frame().size);
        (page.width - room.width, page.height - room.height) == (16.0, 114.0)
            && wait(mtm, &|| {
                let rows = clips(&list);
                !rows.is_empty() && rows.iter().all(|c| c.frame().size.width == room.width)
            })
    };

    app().store().clear().expect("cleared");
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });
    ["uno", "due"].iter().for_each(|s| text(s));
    copy(mtm, board, "Safari", &[&[(uti::PNG, &painting(2400, 1500, 6, NSBitmapImageFileType::PNG))]]);
    app().open_panel(false);
    app().with_panel(|p| p.select_first());
    spin(mtm, 0.05);
    let first = frame();
    check!("the usual panel has nothing to undo", app().with_panel(|p| p.reset_button().is_none()) == Some(true));
    check!("and its list fills it", filled());
    check!("the search and the filters begin where the list does", lined_up());
    preview(mtm);
    drag(moved(first, 3.0, -2.0));
    check!("a click that slips changes nothing", mine() == usual && preview(mtm).is_some());
    let slipped = frame();
    app().with_panel(|p| p.windows().0.setFrame_display(grown(slipped, 90.0, 0.0), true));
    drag(slipped);
    check!("nor does an edge put back where it was", mine() == usual && preview(mtm).is_some());

    // The hand on it. From here on the frame is set instead, to know what to expect.
    let first = reopen(false);
    let (width, height) = (first.size.width, first.size.height);
    let moves = |x: f64, from_top: f64| {
        let page = app().with_panel(|p| p.windows().0.contentView()).flatten().expect("contents");
        page.hitTest(NSPoint::new(x, height - from_top)).expect("something there").mouseDownCanMoveWindow()
    };
    let filters = app().with_panel(|p| p.filters()).expect("the panel is open");
    let around = [4.0, (filters[0].max().x + filters[1].origin.x) / 2.0, width - 20.0];
    check!("its empty spots move it", around.iter().all(|x| moves(*x, 58.0)) && moves(30.0, height - 18.0));
    check!("what can be used does not", {
        !filters.iter().any(|f| moves(f.mid().x, 58.0)) && ![24.0, 125.0].iter().any(|y| moves(40.0, *y))
    });
    let pulled = pull(mtm, NSPoint::new(width - 1.0, height / 2.0), 100.0).size.width;
    check!("its edges can be pulled", pulled > width + 50.0 && mine().width == Some(pulled as u32));
    check!("the filters stay where they were", lined_up());
    // As a slow hand does. What is lost in rounding must not add up.
    let steps = |by: f64| {
        for _ in 0..75 {
            app().with_panel(|p| p.windows().0.setFrame_display(grown(frame(), by, 0.0), true));
        }
        lined_up()
    };
    check!("one point at a time too", steps(1.0) && steps(-1.0));
    arranged(mtm);
    app().reset_panel();

    // One edge.
    let first = reopen(false);
    let wide = drag(grown(first, 140.0, 0.0));
    check!(
        "a wider panel is remembered",
        mine() == Arrangement { width: Some(560), ..usual } && wide.size.width == 560.0
    );
    check!("the list grows with it", filled());
    let seen = preview(mtm);
    check!("the preview comes back next to it", seen.is_some_and(|p| beside(p, wide) && on_screen(mtm, p)));
    ["tre", "quattro", "cinque", "sei", "sette", "otto"].iter().for_each(|s| text(s));
    let longer = reopen(false);
    check!("a longer list still makes it taller", longer.size.width == 560.0 && longer.size.height > wide.size.height);
    check!("and it still opens in the middle", (longer.mid().x - first.mid().x).abs() <= 1.0);

    // Both, then another place.
    let large = drag(grown(longer, 20.0, 30.0));
    check!("a taller panel is remembered", mine().height == Some(large.size.height as u32) && mine().spot.is_none());
    let away = drag(moved(large, -90.0, 40.0));
    check!("and so is where it was left", mine().spot.is_some() && away == moved(large, -90.0, 40.0));
    check!("it opens there again", reopen(false) == away);
    check!("from the icon too", reopen(true) == away);
    app().store().clear().expect("cleared");
    ["uno", "due"].iter().for_each(|s| text(s));
    check!("with any number of clips", reopen(false) == away && filled());

    // Out of the screen.
    let screen = app().with_panel(|p| p.windows().0.screen()).flatten().expect("on a screen").frame();
    // Mostly inside: beyond the edge there may be another screen, which would take it.
    let out = NSPoint::new(screen.max().x - away.size.width * 0.9, screen.origin.y - away.size.height * 0.2);
    let corner = drag(NSRect::new(out, away.size));
    check!("left partly out, it comes back whole", on_screen(mtm, corner) && corner.size == away.size);
    let seen = preview(mtm);
    check!("the preview changes side", seen.is_some_and(|p| p.max().x <= corner.origin.x && on_screen(mtm, p)));
    check!("and there it stays", reopen(false) == corner);
    let cut = drag(NSRect::new(NSPoint::new(corner.origin.x, corner.origin.y - 300.0), {
        NSSize::new(corner.size.width, corner.size.height + 300.0)
    }));
    check!("pulled out, it ends at the edge", cut == corner);
    let all = drag(screen);
    let seen = preview(mtm);
    check!("it can fill the screen", all.size.width == screen.size.width && on_screen(mtm, all) && filled());
    check!("the preview is then over it", seen.is_some_and(|p| inside(p, all)));

    // Back to how it was.
    let button = app().with_panel(|p| p.reset_button()).flatten();
    check!("a button undoes all this", button.is_some());
    if let Some(b) = button {
        // SAFETY: a click with no sender is allowed.
        unsafe { b.performClick(None) };
    }
    spin(mtm, 0.3);
    check!("size and place are the usual ones", mine() == usual && frame() == first && filled());
    check!("and the button is gone", app().with_panel(|p| p.reset_button().is_none()) == Some(true));
    check!("with the preview next to it", preview(mtm).is_some_and(|p| beside(p, first)));

    // Closed in a hurry, or with odd settings.
    app().with_panel(|p| p.windows().0.setFrame_display(moved(first, 70.0, 0.0), true));
    let again = reopen(false);
    check!("closing right after a move still counts", again == moved(first, 70.0, 0.0));
    app().apply(Settings { panel: Arrangement { spot: None, width: Some(1), height: Some(1) }, ..app().settings() });
    let small = reopen(false);
    check!(format!("never too small ({} × {})", small.size.width, small.size.height), {
        filled()
            && lined_up()
            && small.size.width > 250.0
            && small.size.height > 200.0
            && small.size.width < first.size.width
    });

    // The settings tell the same story.
    drag(moved(small, 50.0, 0.0));
    let spot = mine().spot;
    app().open_settings();
    if let Some(p) = app().prefs() {
        spin(mtm, 0.1);
        check!("the settings say it opens where it was left", p.places() == (4, 3) && p.reset_button().is_some());
        let height = p.window().frame().size.height;
        p.choose_place(1);
        let other = app().settings();
        check!("another place can be chosen", other.position == PanelPosition::MenuBar && mine().spot.is_none());
        check!("which leaves its size alone", mine().width == Some(1) && p.reset_button().is_some());
        p.choose_place(3);
        check!("or the same one again", spot.is_some() && mine().spot == spot);
        if let Some(b) = p.reset_button() {
            // SAFETY: a click with no sender is allowed.
            unsafe { b.performClick(None) };
        }
        spin(mtm, 0.3);
        check!("and all undone", mine() == usual && p.places().1 == 1 && p.reset_button().is_none());
        check!("the page takes the room back", p.window().frame().size.height < height - 15.0);
        p.window().close();
    }
    spin(mtm, 0.1);
    app().open_settings();
    check!("then there are three places again", app().prefs().is_some_and(|p| p.places() == (3, 1)));
    if let Some(p) = app().prefs() {
        p.window().close();
    }
    spin(mtm, 0.1);
    app().apply(Settings::default());
}
