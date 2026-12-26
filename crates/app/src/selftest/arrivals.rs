//! A copy that comes while the panel is open: what stays as it is, and what is written again.

use super::helpers::{
    answer_setting, by_hand, clips, copy, delete_all, down_row, drawing, find, in_maccy, list, make_maccy, marks,
    meddle, press, pull_row, reduce_motion, see_preview, spin, titles, wait, wait_long,
};
use super::rows::{glide, known};
use super::{ALERTS, FAILED, MACCY, MOTION, STEPS};
use crate::app::app;
use crate::strings::tr;
use crate::views::{ClipRow, Tile};
use crate::{system, views};
use copylatch_core::{Clip, PanelPosition, Query, Settings, uti};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBezierPath, NSBitmapImageFileType, NSButton, NSColor, NSEventModifierFlags, NSPasteboard,
    NSTextField, NSTextView, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

/// How far from the top of what one sees each clip on show is drawn.
type Drawn = Vec<(String, f64)>;

pub(super) fn arriving(mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) {
    let (none, command) = (NSEventModifierFlags::empty(), NSEventModifierFlags::Command);
    let text = |s: &str| copy(mtm, board, "Notes", &[&[(uti::TEXT, s.as_bytes())]]);
    let pasted = || board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string()).unwrap_or_default();
    let all = || {
        let rows = app().store().rows(&Query::default(), None).expect("rows");
        rows.iter().map(|r| app().store().clip(r.id).expect("read").expect("a clip")).collect::<Vec<Clip>>()
    };
    let clip = |title: &str| all().into_iter().find(|c| c.title == title).expect("a clip");
    let labels = |v: &NSView| find::<NSTextField>(v).iter().map(|f| f.stringValue().to_string()).collect::<Vec<_>>();
    let is_clip = |row: isize| app().with_panel(|p| p.is_clip(row)) == Some(true);
    let row_of = |title: &str| {
        let folded = if app().folds_pinned() { all().iter().filter(|c| c.pinned).count() } else { 0 };
        let nth = titles("").iter().position(|t| t == title).expect("a clip") - folded;
        (0..list().numberOfRows()).filter(|r| is_clip(*r)).nth(nth).expect("a row")
    };
    let seen = || list().enclosingScrollView().expect("a list").contentView().bounds();
    let scroll_to = |y: f64| {
        let scroll = list().enclosingScrollView().expect("a list");
        scroll.contentView().scrollToPoint(NSPoint::new(0.0, y));
        scroll.reflectScrolledClipView(&scroll.contentView());
        spin(mtm, 0.01);
    };
    let on_show = || clips(&list()).into_iter().filter(|c| list().rowForView(c) >= 0).collect::<Vec<_>>();
    let type_in = |q: &str| {
        app().with_panel(|p| p.type_text(q));
        spin(mtm, 0.01);
    };
    // Looks more often than `wait`, for what is a matter of moments.
    let wait_until = |what: &dyn Fn() -> bool| {
        (0..600).any(|_| {
            what() || {
                spin(mtm, 0.005);
                false
            }
        })
    };
    let selected = || app().with_panel(|p| p.selected()).flatten();
    let side = || app().with_panel(|p| p.preview()).flatten();
    let page = || app().with_panel(|p| p.windows().1).flatten().and_then(|w| w.contentView());
    let told = |what: &str| page().is_some_and(|p| labels(&p).iter().any(|l| l == what));
    let offers =
        |what: &str| page().is_some_and(|p| find::<NSButton>(&p).iter().any(|b| b.title().to_string() == what));

    let off = |a: f64, b: f64| (a - b).abs() > 0.01;

    // What is drawn, before the table is asked where any row is: an answer puts right what it had
    // only guessed. `wanted` are the clips from the top, `chosen` those with a number.
    let drawn = |wanted: &[Clip], chosen: &[i64], words: &[&str]| -> Option<Drawn> {
        spin(mtm, 0.01);
        let (t, seen) = (list(), seen());
        let rows = find::<ClipRow>(&t);
        let frames: Vec<NSRect> = rows.iter().map(|r| r.convertRect_toView(r.bounds(), Some(&t))).collect();
        let (mut y, mut nth, mut out, mut wrong) = (0.0, 0, Vec::new(), Vec::new());
        for row in 0..t.numberOfRows() {
            let high = match (is_clip(row), row) {
                (true, _) => 38.0,
                (false, 0) => 22.0,
                _ => 28.0,
            };
            let at = rows.iter().position(|r| t.rowForView(r) == row);
            let on_show = y < seen.max().y && y + high > seen.origin.y;
            if at.is_none() && on_show {
                wrong.push(format!("row {row} is not there"));
            }
            if let Some(f) = at.map(|i| frames[i]).filter(|f| off(f.origin.y, y) || off(f.size.height, high)) {
                wrong.push(format!("row {row} is drawn at {} and {} high, not at {y}", f.origin.y, f.size.height));
            }
            y += high;
            nth += usize::from(is_clip(row));
            let Some(at) = at.filter(|_| is_clip(row)) else { continue };
            let (cell, Some(c)) = (clips(&rows[at]), wanted.get(nth - 1)) else {
                wrong.push(format!("row {row} is of no clip"));
                continue;
            };
            let key = match (chosen.iter().position(|id| *id == c.id), nth) {
                (Some(i), _) => (i + 1).to_string(),
                (None, 1) if t.selectedRow() < 0 => "↩".into(),
                (None, 1..=9) => format!("⌘{nth}"),
                _ => String::new(),
            };
            let says = labels(&rows[at]);
            if says[..2] != [views::clip_title(c), views::clip_subtitle(c, system::now())] || says.last() != Some(&key)
            {
                wrong.push(format!("row {row} says {says:?}, not {:?} and {key}", c.title));
            }
            let spoken = cell[0].accessibilityLabel().map(|l| l.to_string()).unwrap_or_default();
            if !spoken.contains(&views::clip_title(c))
                || cell[0].accessibilityCustomActions().is_none_or(|a| a.is_empty())
            {
                wrong.push(format!("voiceover reads {spoken:?} in row {row}"));
            }
            let marked = words.iter().map(|w| c.title.matches(w).count()).sum::<usize>();
            if marks(&cell[0]).len() != marked {
                wrong.push(format!("row {row} has {} marks, not {marked}", marks(&cell[0]).len()));
            }
            if frames[at].origin.y >= seen.origin.y && frames[at].max().y <= seen.max().y {
                out.push((c.title.clone(), frames[at].origin.y - seen.origin.y));
            }
        }
        if nth != wanted.len() {
            wrong.push(format!("{nth} clips, not {}", wanted.len()));
        }
        wrong.iter().take(4).for_each(|w| println!("     {w}"));
        wrong.is_empty().then_some(out)
    };
    let right = || drawn(&all(), &[], &[]);
    let start = |notes: usize| {
        app().close_panel();
        app().finish_deleting();
        delete_all();
        app().finish_deleting();
        (1..=notes).rev().for_each(|i| text(&format!("nota {i}")));
    };
    let open = || {
        app().open_panel(false);
        spin(mtm, 0.03);
    };
    let days_ago = |notes: std::ops::RangeInclusive<usize>, days: i64| {
        let names: Vec<String> = notes.map(|i| format!("'nota {i}'")).collect();
        let sql =
            format!("UPDATE clips SET last_at = last_at - {} WHERE title IN ({})", days * 86_400_000, names.join(","));
        meddle(dir, &sql);
    };
    app().apply(Settings { position: PanelPosition::Center, ..Settings::default() });

    // One after the other, with nothing that has the list read again in between. The first one
    // brings the title of today, and the second takes away the title it was alone under.
    let several = |scrolled: f64| {
        start(40);
        days_ago(1..=10, 1);
        days_ago(11..=11, 3);
        days_ago(12..=40, 30);
        open();
        scroll_to(scrolled);
        let (mut good, mut still, mut stayed) = (true, true, true);
        let mut before = right().unwrap_or_default();
        for s in ["uno", "nota 11", "due", "nota 3", "nota 38", "tre"] {
            let (cells, top) = (on_show(), seen().origin.y);
            text(s);
            let new = on_show().iter().filter(|c| !known(&cells, c)).count();
            // One that comes, one that a title made room for, and two more at the edges.
            stayed &= cells.len() > 8 && new <= if scrolled > 0.0 { 3 } else { 1 };
            let after = right();
            good &= after.is_some();
            let after = after.unwrap_or_default();
            let where_it_was = |(name, y): &(String, f64)| after.iter().any(|(n, now)| n == name && !off(*now, *y));
            still &= if scrolled > 0.0 {
                before.iter().find(|b| b.0 != s).is_some_and(where_it_was)
            } else {
                top == 0.0 && seen().origin.y == 0.0 && after.first().is_some_and(|a| a.0 == s)
            };
            before = after;
        }
        (good, still, stayed)
    };
    let (good, still, stayed) = several(0.0);
    check!("with the list at the top, each copy goes in above, and all rows are right", good && still);
    check!("the rows on show stay", stayed);
    let (good, still, stayed) = several(400.0);
    check!("further down, all rows are drawn where they are", good);
    check!("nothing moves there", still);
    check!("and there too the rows stay", stayed);
    app().with_panel(|p| p.select_first());
    text("quattro");
    check!("the selected clip stays selected", selected() == Some(clip("tre").id) && right().is_some());

    // The time goes on for the others too, and for the clip in the preview.
    start(20);
    open();
    (0..2).for_each(|_| press(mtm, 125, "\u{F701}", none));
    see_preview(mtm);
    meddle(dir, "UPDATE clips SET last_at = last_at - 7200000, first_at = first_at - 7200000");
    let old = views::full_date(clip("nota 2").last_at);
    let was = told(&old);
    text("altro");
    check!("every row says again how long ago it was", right().is_some());
    check!("and the preview when", !was && wait(mtm, &|| told(&old)) && selected() == Some(clip("nota 2").id));
    let shown = || page().map(|p| find::<NSTextField>(&p)).unwrap_or_default();
    let before = shown();
    text("altro ancora");
    text("e un altro");
    spin(mtm, 0.3);
    let same = |a: &[Retained<NSTextField>], b: &[Retained<NSTextField>]| {
        a.len() > 3 && a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Retained::as_ptr(a) == Retained::as_ptr(b))
    };
    check!("a copy of something else leaves the preview alone", same(&before, &shown()));
    let first = views::full_date(clip("nota 2").first_at);
    text("nota 2");
    let again = clip("nota 2");
    let now = views::full_date(again.last_at);
    check!("the selected clip, copied again, goes to the top with its new date", {
        all()[0] == again && again.copies == 2 && now != old && selected() == Some(again.id) && right().is_some()
    });
    check!("the preview has it too, and how many copies there were", {
        wait(mtm, &|| told(&now) && told(&first) && told("2")) && side().and_then(|p| p.clip()) == Some(again.id)
    });

    // The selected clip is no longer there.
    // With all it had, or a recovery would find it again.
    let lose = |id: i64| meddle(dir, &format!("PRAGMA foreign_keys = ON; DELETE FROM clips WHERE id = {id}"));
    lose(again.id);
    text("dopo");
    let next = all()[0].id;
    check!("without the selected clip, the one in its line is selected", selected() == Some(next) && right().is_some());
    check!("and the preview is of that one", wait(mtm, &|| side().and_then(|p| p.clip()) == Some(next)));
    lose(clip("nota 20").id);
    text("al posto dell'ultima");
    check!("the oldest one can go meanwhile", titles("").last().is_some_and(|t| t == "nota 19") && right().is_some());

    // A clip that cannot be read, while the copy is of something the search leaves out.
    type_in("nota");
    let found = |q: &str| all().into_iter().filter(|c| c.title.contains(q)).collect::<Vec<_>>();
    see_preview(mtm);
    let bad = selected().expect("the first one");
    let spoil = |copies: &str| meddle(dir, &format!("UPDATE clips SET copies = {copies} WHERE id = {bad}"));
    spoil("'x'");
    text("fuori");
    let gone = wait(mtm, &|| side().is_none());
    let empty = on_show().iter().all(|c| !labels(c).contains(&"nota 1".to_string()));
    check!("a clip that cannot be read any more leaves no preview", gone && empty && selected() == Some(bad));
    spoil("1");
    text("fuori di nuovo");
    check!("once it can be read, both come back", {
        wait(mtm, &|| side().and_then(|p| p.clip()) == Some(bad)) && drawn(&found("nota"), &[], &["nota"]).is_some()
    });
    spoil("'x'");
    text("fuori un'altra volta");
    let gone = wait(mtm, &|| side().is_none());
    spoil("1");
    // Both at once: with the preview of the one below already open, the next comes without a wait.
    let since = Instant::now();
    app().with_panel(|p| [1, -1].map(|by| p.step(by)));
    text("fuori anche questo");
    let came = wait_until(&|| side().is_some());
    check!("but not sooner than any other, once it is selected again", {
        gone && came && selected() == Some(bad) && since.elapsed().as_secs_f64() >= 0.12
    });
    type_in("");
    type_in("nota");
    let cells = on_show();
    text("fuori ancora");
    check!("what the search leaves out changes nothing", {
        on_show().iter().all(|c| known(&cells, c)) && drawn(&found("nota"), &[], &["nota"]).is_some()
    });
    text("una nota nuova");
    check!("what it finds has its marks", {
        found("nota")[0].title == "una nota nuova"
            && drawn(&found("nota"), &[], &["nota"]).is_some()
            && selected() == Some(bad)
    });

    // No preview, and rightly so.
    start(12);
    open();
    text("uno");
    spin(mtm, 0.3);
    check!("with nothing selected a copy opens no preview", side().is_none());
    let since = Instant::now();
    press(mtm, 125, "\u{F701}", none);
    text("due");
    let came = wait_until(&|| side().is_some());
    check!("nor does it hurry the one that is about to open", came && since.elapsed().as_secs_f64() >= 0.12);
    let window = app().with_panel(|p| p.windows().0).expect("the panel is open");
    let usual = window.frame();
    // It steps aside while an edge is pulled, and comes back 0.15 seconds after.
    let since = Instant::now();
    window.setFrame_display(NSRect::new(usual.origin, NSSize::new(usual.size.width + 40.0, usual.size.height)), true);
    let away = side().is_none();
    text("tre");
    let came = wait_until(&|| side().is_some());
    check!("nor does it bring back one that stepped aside", {
        away && came && since.elapsed().as_secs_f64() >= 0.15 && right().is_some()
    });
    window.setFrame_display(usual, true);
    spin(mtm, 0.3);

    // The keys, after the numbers have changed.
    start(12);
    open();
    let before = right();
    text("nuovo");
    check!("the first one is for Return, and the ninth loses its number", before.is_some() && right().is_some());
    press(mtm, 25, "9", command);
    check!("command-9 uses the one that has that number now", pasted() == "nota 8");
    open();
    text("nuovissimo");
    press(mtm, 20, "3", command);
    check!("so does command-3", pasted() == "nuovo");
    open();
    text("prima di tutti");
    board.clearContents();
    press(mtm, 36, "\r", none);
    check!("and Return the first one", pasted() == "prima di tutti");

    // Several clips, not in the order of the list.
    start(12);
    open();
    let three = ["nota 5", "nota 2", "nota 7"];
    let ids = three.map(|t| clip(t).id);
    three.iter().for_each(|t| _ = app().with_panel(|p| p.click(row_of(t), command)));
    let listed = || {
        let says = page().map(|p| labels(&p)).unwrap_or_default();
        ["1", three[0], "2", three[1], "3", three[2]].iter().all(|w| says.contains(&w.to_string()))
            && says.iter().filter(|l| three.contains(&l.as_str())).eq(three.iter())
    };
    let chosen = || {
        let rows: Vec<isize> = (0..list().numberOfRows()).filter(|r| list().isRowSelected(*r)).collect();
        let mut wanted = three.map(row_of);
        wanted.sort_unstable();
        app().with_panel(|p| p.chosen()).as_deref() == Some(&ids[..])
            && rows == wanted
            && drawn(&all(), &ids, &[]).is_some()
    };
    let good = chosen() && wait(mtm, &listed);
    text("nuovo");
    check!("chosen clips stay chosen, with their numbers", good && chosen());
    spin(mtm, 0.3);
    check!("and in the preview", listed());
    text("nota 2");
    check!("also when one of them is copied again", chosen() && titles("")[0] == "nota 2");
    press(mtm, 36, "\r", none);
    check!("Return gives them in the order they were chosen", pasted() == three.join("\n"));

    // One alone, chosen with a click, whose preview was scrolled.
    let long = (0..200).map(|i| format!("parola {i}\n")).collect::<String>();
    start(12);
    text(&long);
    open();
    app().with_panel(|p| p.click(1, command));
    see_preview(mtm);
    let scrolled = || {
        let text = page().and_then(|p| find::<NSTextView>(&p).into_iter().next())?;
        Some((Retained::as_ptr(&text), text.enclosingScrollView()?.contentView().bounds().origin.y))
    };
    let view = page().and_then(|p| find::<NSTextView>(&p).into_iter().next()).expect("a text");
    let clip_view = view.enclosingScrollView().expect("it scrolls").contentView();
    clip_view.scrollToPoint(NSPoint::new(0.0, 100.0));
    let (was, before) = (scrolled(), shown());
    text("un altro ancora");
    spin(mtm, 0.3);
    check!("a copy leaves alone also the preview of one chosen with a click", {
        was.is_some_and(|w| w.1 == 100.0) && scrolled() == was && same(&before, &shown())
    });

    // With the pinned ones folded away.
    start(12);
    app().toggle_pin(&[clip("nota 4").id]);
    app().toggle_pin(&[clip("nota 9").id]);
    app().fold_pinned(true);
    days_ago(1..=12, 1);
    open();
    let others = || all().into_iter().filter(|c| !c.pinned).collect::<Vec<_>>();
    let folded = drawn(&others(), &[], &[]).is_some() && !is_clip(0);
    let good = ["uno", "nota 4", "due"].iter().all(|s| {
        text(s);
        drawn(&others(), &[], &[]).is_some() && !is_clip(0)
    });
    check!("under the title of the pinned ones too", folded && good && others()[0].title == "due");
    app().fold_pinned(false);
    open();
    text("tre");
    check!("and under the pinned ones themselves", right().is_some() && all()[2].title == "tre");
    all().iter().filter(|c| c.pinned).for_each(|c| app().toggle_pin(&[c.id]));

    // A picture, in a row that was of a text.
    let png = drawing(300, 300, NSBitmapImageFileType::PNG, || {
        NSColor::redColor().set();
        NSBezierPath::fillRect(NSRect::new(NSPoint::ZERO, NSSize::new(300.0, 300.0)));
    });
    copy(mtm, board, "Safari", &[&[(uti::PNG, &png)]]);
    let has_picture = |row: isize| {
        let Some(cell) = on_show().into_iter().find(|c| list().rowForView(c) == row) else { return false };
        let tile = find::<Tile>(&cell);
        let layer = tile.first().filter(|t| !t.isHiddenOrHasHiddenAncestor()).and_then(|t| t.layer());
        layer.is_some_and(|l| {
            // SAFETY: a property of CALayer, whose contents are an object.
            let contents: Option<Retained<AnyObject>> = unsafe { msg_send![&*l, contents] };
            contents.is_some()
        })
    };
    let picture = right().is_some() && has_picture(1);
    text("dopo la figura");
    check!("a picture comes with its picture, and keeps it", {
        picture && !has_picture(1) && has_picture(2) && right().is_some()
    });

    // With a clip in hand.
    by_hand(|| {
        let hand = pull_row(mtm, row_of("nota 2"), 12.0).expect("a drag");
        text("intanto");
        let given = hand.gives();
        check!("a clip in hand is still that one", {
            given.iter().flatten().any(|(_, data)| data == b"nota 2") && right().is_some()
        });
        hand.release();
        let three = ["nota 1", "nota 3", "nota 6"].map(|t| clip(t).id);
        three.iter().for_each(|id| app().toggle_pin(&[*id]));
        let order = || all().iter().filter(|c| c.pinned).map(|c| c.id).collect::<Vec<_>>();
        let before = order();
        app().with_panel(|p| p.select_first());
        spin(mtm, 0.05);
        let hand = pull_row(mtm, 1, 12.0).expect("a drag");
        let over = hand.over(down_row(3, 0.8));
        text("e intanto");
        check!("a pinned one can still be let go in another place", {
            over && hand.release() && order() == [before[1], before[2], before[0]] && right().is_some()
        });
        app().toggle_pin(&three);
    });

    // A clip that hides itself. In two pieces, so that nobody takes this file for one with a key.
    start(20);
    let key = format!("{}{}", "ghp_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P67d1c");
    let secret = || copy(mtm, board, "Terminal", &[&[(uti::TEXT, key.as_bytes())]]);
    secret();
    open();
    let id = all()[0].id;
    let reveals = || app().with_panel(|p| p.reveals(id)) == Some(true);
    let legible = || page().is_some_and(|p| find::<NSTextView>(&p).iter().any(|t| t.string().to_string() == key));
    let reveal = || {
        see_preview(mtm);
        let show =
            page().and_then(|p| find::<NSButton>(&p).into_iter().find(|b| b.action() == Some(sel!(showHidden:))));
        // SAFETY: a click with no sender is allowed.
        unsafe { show.expect("show").performClick(None) };
        reveals() && legible()
    };
    app().with_panel(|p| p.click(1, command));
    let was = reveal();
    scroll_to(10.0);
    secret();
    spin(mtm, 0.3);
    let alone = app().with_panel(|p| p.chosen()) == Some(vec![id]) && list().selectedRow() == 1;
    check!("a clip chosen with a click stays legible when it is copied again", was && alone && reveals() && legible());
    app().close_panel();
    open();
    press(mtm, 125, "\u{F701}", none);
    let was = reveal();
    // The title above it is cut, so its row goes and comes back.
    scroll_to(10.0);
    secret();
    let at_once = legible();
    spin(mtm, 0.3);
    check!(
        "a clip on show that is copied again stays legible",
        was && at_once && selected() == Some(id) && reveals() && legible()
    );
    text("altro");
    spin(mtm, 0.3);
    check!("also when something else is", selected() == Some(id) && reveals() && legible());
    app().delete(&[id]);
    let gone = selected() != Some(id) && !reveals() && !legible();
    press(mtm, 6, "z", command);
    check!("deleted and undone, it is hidden", gone && selected() == Some(id) && !reveals());
    press(mtm, 125, "\u{F701}", none);
    secret();
    check!("not once another one is selected", !reveals() && !legible());
    app().with_panel(|p| p.select_first());
    spin(mtm, 0.3);
    check!("nor when it is selected again", selected() == Some(id) && !reveals() && !legible());
    // Whatever selects something else, without waiting for the next preview.
    let point = |row: isize| _ = app().with_panel(|p| p.point_at_row(row));
    // What an arrow does, without the time that a key gives the preview to come.
    let down = || _ = app().with_panel(|p| p.step(1));
    let pick = |row: isize| _ = app().with_panel(|p| p.pick(row, command));
    let leaves: [(&str, &dyn Fn()); 5] = [
        ("an arrow", &down),
        ("the mouse", &|| point(row_of("nota 3"))),
        ("one more chosen with a click", &|| pick(row_of("nota 3"))),
        ("an arrow and then a copy", &|| {
            down();
            text("altro ancora");
        }),
        ("closing the panel", &|| app().close_panel()),
    ];
    for (what, leave) in leaves {
        app().close_panel();
        secret();
        open();
        app().with_panel(|p| p.select_first());
        let was = reveal();
        leave();
        check!(format!("{what} takes it off the screen at once"), was && !reveals() && !legible());
    }
    open();
    app().with_panel(|p| p.select_first());
    see_preview(mtm);
    check!("opened again, it is hidden", selected() == Some(id) && !reveals() && !legible());
    // Something else comes back to its very row, which the table does not tell.
    app().close_panel();
    text("da cancellare");
    open();
    app().with_panel(|p| p.select_first());
    let other = selected().expect("a clip");
    app().delete(&[other]);
    let was = selected() == Some(id) && reveal();
    let row = list().selectedRow();
    // Not with the keyboard, which gives the preview the time to come.
    app().undo();
    let same = selected() == Some(other) && list().selectedRow() == row;
    check!("what comes back to its row takes it off the screen at once", was && same && !reveals() && !legible());
    check!("and has its own preview", wait(mtm, &|| side().and_then(|p| p.clip()) == Some(other)));
    // Nowhere to lay out a page: the window goes instead.
    app().delete(&[other]);
    let window = app().with_panel(|p| p.windows().0).expect("a panel");
    let at = window.frame().origin;
    let hide = || {
        let button = find::<NSButton>(&page().expect("a preview"));
        let button = button.into_iter().find(|b| b.action() == Some(sel!(hideHidden:)));
        // SAFETY: a click with no sender is allowed.
        unsafe { button.expect("hide").performClick(None) };
    };
    for (what, leave) in [("another clip", &(|| point(row_of("nota 3"))) as &dyn Fn()), ("hiding it", &hide)] {
        app().with_panel(|p| p.select_first());
        let was = selected() == Some(id) && reveal();
        window.setFrameOrigin(NSPoint::new(-90_000.0, -90_000.0));
        let nowhere = window.screen().is_none();
        leave();
        check!(format!("with the panel off every screen, so does {what}"), was && nowhere && !reveals() && !legible());
        window.setFrameOrigin(at);
    }

    // While the rows are still on their way.
    let real = reduce_motion(false);
    start(20);
    open();
    let moving = || find::<ClipRow>(&list()).iter().any(|r| glide(r).is_some());
    MOTION.set(true);
    text("uno");
    let one = moving();
    text("due");
    let two = moving();
    MOTION.set(false);
    text("tre");
    check!("a copy that is there at once ends a movement", one && two && !moving() && right().is_some());
    start(20);
    days_ago(5..=20, 1);
    open();
    app().with_panel(|p| p.select_first());
    (0..4).for_each(|_| press(mtm, 125, "\u{F701}", none));
    see_preview(mtm);
    let old = views::full_date(clip("nota 5").last_at);
    let was = told(&old);
    let of_row = |row: isize| on_show().into_iter().find(|c| list().rowForView(c) == row);
    let its = of_row(list().selectedRow()).expect("its row");
    MOTION.set(true);
    text("nota 5");
    let moves = moving();
    MOTION.set(false);
    let now = views::full_date(clip("nota 5").last_at);
    check!("one that is seen to move keeps its row, with the new date", {
        was && moves
            && wait(mtm, &|| !moving())
            && right().is_some()
            && now != old
            && of_row(1).is_some_and(|c| Retained::as_ptr(&c) == Retained::as_ptr(&its))
            && labels(&its)[..2] == ["nota 5".to_string(), views::clip_subtitle(&clip("nota 5"), system::now())]
    });
    check!("and so does its preview", wait(mtm, &|| told(&now) && told("2")));

    // While the clips of Maccy come in, which nobody tells the list.
    let notes = "com.apple.Notes";
    let mut sql = in_maccy(1, 5, notes, "b", "scelto", uti::TEXT, "scelto");
    sql += &(2..=250)
        .map(|i| in_maccy(i, 100 + i, notes, "", &format!("riga {i}"), uti::TEXT, &format!("riga {i}")))
        .collect::<String>();
    sql += &in_maccy(251, 6, notes, "c", "La mia firma", uti::TEXT, "firma");
    make_maccy(dir, &sql);
    for moves in [false, true] {
        start(20);
        text("firma");
        app().toggle_pin(&[clip("firma").id]);
        text("scelto");
        ALERTS.take();
        open();
        app().with_panel(|p| p.select_first());
        press(mtm, 125, "\u{F701}", none);
        see_preview(mtm);
        let before = offers(tr().pin);
        STEPS.store(1, Relaxed);
        app().imports().start(false);
        let pinned =
            wait(mtm, &|| clip("scelto").pinned && clip("firma").name.is_some()) && app().imports().is_running();
        let (stale, cells) = (offers(tr().pin), on_show());
        MOTION.set(moves);
        text("altro");
        MOTION.set(false);
        check!("during an import the list is read again, also with its names", {
            pinned && !moving() && on_show().iter().all(|c| !known(&cells, c)) && right().is_some()
        });
        check!("and the preview says what can be done now", before && stale && wait(mtm, &|| offers(tr().unpin)));
        STEPS.store(u32::MAX, Relaxed);
        wait_long(mtm, &|| !app().imports().is_running() && ALERTS.with_borrow(|a| !a.is_empty()));
    }
    answer_setting(sel!(accessibilityDisplayShouldReduceMotion), real);
    ALERTS.take();
    MACCY.set(None);
    start(0);
    app().close_panel();
    app().open_history_again();
    app().apply(Settings::default());
    check!("the history is a good one for the steps that follow", !app().store().is_damaged());
}
