use copylatch_core::{
    Capture, Keep, Kind, Query, Recovered, Representation, Retention, Settings, Store, Together,
    store::{Inserted, Pieces, Thumbnail},
    uti,
};
use rusqlite::{Connection, params};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const DAY: i64 = 86_400_000;

fn clip(uti: &str, data: &[u8], app: &str) -> (Capture, Kind) {
    Capture {
        reps: vec![Representation { item: 0, uti: uti.into(), data: data.to_vec() }],
        app_id: Some(format!("com.example.{}", app.to_lowercase())),
        app_name: Some(app.into()),
        source_url: None,
    }
    .normalize()
    .expect("worth keeping")
}

fn add(s: &mut Store, uti: &str, data: &[u8], app: &str, at: i64) -> i64 {
    let (c, k) = clip(uti, data, app);
    s.insert(&c, k, None, at).unwrap().id
}

fn text(s: &mut Store, t: &str, at: i64) -> i64 {
    add(s, uti::TEXT, t.as_bytes(), "Safari", at)
}

fn ids(s: &Store, q: &str) -> Vec<i64> {
    s.rows(&Query::parse(q), None).unwrap().iter().map(|r| r.id).collect()
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let p = std::env::temp_dir().join(format!("copylatch-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn newest_first_and_contents_survive() {
    let mut s = Store::in_memory().unwrap();
    let a = text(&mut s, "uno", 1);
    let b = text(&mut s, "due", 2);
    assert_eq!(ids(&s, ""), [b, a]);
    let reps = s.representations(a).unwrap();
    assert_eq!((reps[0].uti.as_str(), &reps[0].data[..]), (uti::TEXT, &b"uno"[..]));
    let c = s.clip(a).unwrap().unwrap();
    assert_eq!((c.title.as_str(), c.app_name.as_deref(), c.copies), ("uno", Some("Safari"), 1));
}

#[test]
fn copying_again_moves_to_top_and_counts() {
    let mut s = Store::in_memory().unwrap();
    let a = text(&mut s, "uno", 1);
    let b = text(&mut s, "due", 2);
    s.set_pinned(a, true).unwrap();
    let (c, k) = clip(uti::TEXT, b"uno", "Note");
    let again = s.insert(&c, k, None, 3).unwrap();
    assert_eq!((again.id, again.new), (a, false));
    let c = s.clip(a).unwrap().unwrap();
    assert_eq!((c.copies, c.first_at, c.last_at, c.pinned), (2, 1, 3, true));
    assert_eq!(c.app_name.as_deref(), Some("Note"));
    assert_eq!(s.representations(a).unwrap().len(), 1);
    s.set_pinned(a, false).unwrap();
    assert_eq!(ids(&s, ""), [a, b]);
}

#[test]
fn a_rewritten_clip_stays_where_it_was() {
    let mut s = Store::in_memory().unwrap();
    let page = Representation { item: 0, uti: uti::HTML.into(), data: b"<b>vecchio</b>".into() };
    let (mut c, k) = clip(uti::TEXT, b"vecchio", "Safari");
    c.reps.push(page);
    let a = s.insert(&c, k, None, 1).unwrap().id;
    let b = text(&mut s, "due", 2);
    assert_eq!((s.text_bytes(a).unwrap(), s.text_bytes(99).unwrap()), (7, 0));

    let (new, k) = clip(uti::TEXT, "https://example.com/perché".as_bytes(), "Altro");
    assert!(s.rewrite(a, &new, k).unwrap());
    let c = s.clip(a).unwrap().unwrap();
    assert_eq!((c.kind, c.title.as_str(), c.bytes), (Kind::Link, "https://example.com/perché", 27));
    assert_eq!((c.app_name.as_deref(), c.first_at, c.last_at, c.copies), (Some("Safari"), 1, 1, 1));
    assert_eq!(s.representations(a).unwrap(), new.reps);
    assert_eq!((ids(&s, ""), ids(&s, "perche"), ids(&s, "vecchio")), (vec![b, a], vec![a], vec![]));
    // The same text again changes nothing.
    assert!(s.rewrite(a, &new, k).unwrap());
    assert_eq!(ids(&s, ""), [b, a]);
}

#[test]
fn a_clip_rewritten_like_another_takes_its_place() {
    let mut s = Store::in_memory().unwrap();
    let [a, b, c] = ["uno", "due", "tre"].map(|t| text(&mut s, t, 1));
    s.set_pinned(b, true).unwrap();
    let (due, k) = clip(uti::TEXT, b"due", "Mail");
    assert!(s.rewrite(a, &due, k).unwrap());
    assert_eq!(ids(&s, ""), [a, c]);
    assert!(s.clip(a).unwrap().unwrap().pinned);
    // A name goes along like the pin, unless there is one already.
    s.set_name(c, "Tè").unwrap();
    let (tre, k) = clip(uti::TEXT, b"tre", "Mail");
    assert!(s.rewrite(a, &tre, k).unwrap());
    assert_eq!((s.clip(a).unwrap().unwrap().name.as_deref(), ids(&s, "te")), (Some("Tè"), vec![a]));
    let other = text(&mut s, "due", 2);
    s.set_name(other, "Altro").unwrap();
    assert!(s.rewrite(a, &due, k).unwrap());
    assert_eq!((s.clip(a).unwrap().unwrap().name.as_deref(), ids(&s, "altro")), (Some("Tè"), vec![]));
    // One that is gone changes nothing, not even the clip with the same text.
    assert!(!s.rewrite(b, &due, k).unwrap());
    assert_eq!(ids(&s, "due"), [a]);
}

#[test]
fn pins_stay_on_top_in_the_order_they_were_pinned() {
    let mut s = Store::in_memory().unwrap();
    let v: Vec<i64> = (1..=4).map(|i| text(&mut s, &format!("t{i}"), i)).collect();
    s.set_pinned(v[2], true).unwrap();
    s.set_pinned(v[0], true).unwrap();
    s.set_pinned(v[2], true).unwrap();
    assert_eq!(ids(&s, ""), [v[2], v[0], v[3], v[1]]);
}

#[test]
fn a_name_is_found_and_survives_a_new_copy() {
    let mut s = Store::in_memory().unwrap();
    let iban = text(&mut s, "IT60 X054 2811 1010 0000 0123 456", 1);
    let link = add(&mut s, uti::TEXT, b"https://example.com/a", "Safari", 2);
    let file = add(&mut s, uti::FILE_URL, b"file:///tmp/scan.pdf", "Finder", 3);
    let picture = |s: &mut Store, page: &str, at| {
        let (mut c, k) = clip(uti::PNG, b"img", "Safari");
        c.source_url = Some(page.into());
        s.insert(&c, k, None, at).unwrap().id
    };
    let image = picture(&mut s, "https://one.example/", 4);
    let name = |s: &Store, id| s.clip(id).unwrap().unwrap().name;
    let all = [(iban, "IBAN"), (link, "Orari"), (file, "Contratto d'affitto"), (image, "Perché no")];
    for (id, n) in all {
        assert_eq!(name(&s, id), None);
        s.set_name(id, n).unwrap();
        assert_eq!(name(&s, id).as_deref(), Some(n));
    }
    assert_eq!(
        [ids(&s, "iban"), ids(&s, "ORARI"), ids(&s, "affitto"), ids(&s, "perche")],
        [[iban], [link], [file], [image]]
    );
    // By the contents too, by both at once, and together with the filters.
    assert_eq!(
        [ids(&s, "x054"), ids(&s, "iban x054"), ids(&s, "affitto scan app:finder type:file")],
        [[iban], [iban], [file]]
    );
    assert!(ids(&s, "iban scan").is_empty() && ids(&s, "iban app:finder").is_empty());
    // It is not the title, nor what is pasted.
    assert_eq!(s.clip(file).unwrap().unwrap().title, "scan.pdf");
    assert_eq!(s.text(iban, 9).unwrap().as_deref(), Some("IT60 X054"));

    assert_eq!(text(&mut s, "IT60 X054 2811 1010 0000 0123 456", 5), iban);
    assert_eq!(picture(&mut s, "https://two.example/", 6), image);
    assert_eq!((name(&s, iban).as_deref(), name(&s, image).as_deref()), (Some("IBAN"), Some("Perché no")));
    assert_eq!([ids(&s, "iban"), ids(&s, "perche two.example one.example")], [[iban], [image]]);

    // One clean line, like a title. Without a name the title is back.
    s.set_name(iban, "  Conto\n\tdi casa ").unwrap();
    assert_eq!(name(&s, iban).as_deref(), Some("Conto di casa"));
    assert!(ids(&s, "iban").is_empty() && ids(&s, "conto") == [iban]);
    for nothing in ["", " \n\u{200B}"] {
        s.set_name(iban, "Conto").unwrap();
        s.set_name(iban, nothing).unwrap();
        assert_eq!((name(&s, iban), ids(&s, "conto").len(), ids(&s, "x054").len()), (None, 0, 1));
    }
}

#[test]
fn an_image_is_found_by_the_text_in_it() {
    let mut s = Store::in_memory().unwrap();
    let picture = |s: &mut Store, data: &[u8], page: &str, at| {
        let (mut c, k) = clip(uti::PNG, data, "Safari");
        c.source_url = Some(page.into());
        s.insert(&c, k, None, at).unwrap().id
    };
    let bill = picture(&mut s, b"bill", "https://one.example/", 1);
    let photo = picture(&mut s, b"photo", "https://one.example/", 2);
    let note = text(&mut s, "fattura in arrivo", 3);
    let found = |s: &Store, id| (s.is_read(id).unwrap(), s.has_image_text(id).unwrap(), s.image_text(id).unwrap());
    assert_eq!(found(&s, bill), (false, false, None));

    s.set_image_text(bill, Some("Fattura n. 4821\nPerché no\n請求書")).unwrap();
    s.set_image_text(photo, Some("")).unwrap();
    assert_eq!(found(&s, bill), (true, true, Some("Fattura n. 4821\nPerché no\n請求書".into())));
    assert_eq!(found(&s, photo), (true, false, None), "nothing in it, and no need to look again");
    assert_eq!(
        [ids(&s, "FATTURA"), ids(&s, "perche 4821"), ids(&s, "請求書")],
        [vec![note, bill], vec![bill], vec![bill]]
    );
    // Together with the page it comes from and with the filters.
    assert_eq!([ids(&s, "4821 one.example"), ids(&s, "fattura type:image app:safari")], [[bill], [bill]]);
    assert!(ids(&s, "4821 arrivo").is_empty());

    // Copied again, from elsewhere.
    assert_eq!(picture(&mut s, b"bill", "https://two.example/", 4), bill);
    assert_eq!([ids(&s, "4821 two.example"), ids(&s, "4821 one.example")], [[bill], [bill]]);
    assert!(found(&s, bill).0);

    s.delete(bill).unwrap();
    assert_eq!((found(&s, bill), ids(&s, "4821").len()), ((false, false, None), 0));
    // It was deleted while it was being read.
    s.set_image_text(bill, Some("too late")).unwrap();
    assert_eq!((found(&s, bill), ids(&s, "late").len()), ((false, false, None), 0));
}

#[test]
fn images_are_read_once_from_the_newest() {
    let mut s = Store::in_memory().unwrap();
    let [a, b, c] = [1, 2, 3].map(|at| add(&mut s, uti::PNG, &[at as u8], "Safari", at));
    text(&mut s, "not an image", 9);
    assert_eq!(s.unread_image().unwrap(), Some(c));
    s.set_image_text(c, Some("")).unwrap();
    assert_eq!(s.unread_image().unwrap(), Some(b));
    // One that fails lets the others go first, and is not tried for ever.
    s.set_image_text(b, None).unwrap();
    assert_eq!(s.unread_image().unwrap(), Some(a));
    s.set_image_text(a, Some("a")).unwrap();
    for _ in 0..2 {
        assert_eq!(s.unread_image().unwrap(), Some(b));
        s.set_image_text(b, None).unwrap();
    }
    assert_eq!((s.unread_image().unwrap(), s.is_read(b).unwrap()), (None, false));
}

#[test]
fn several_clips_change_together() {
    let mut s = Store::in_memory().unwrap();
    let v: Vec<i64> = (1..=5).map(|i| text(&mut s, &format!("t{i}"), i)).collect();
    // Used together, they go to the top in the order they were chosen.
    s.touch_all(&[v[1], v[3], v[0]], 100).unwrap();
    assert_eq!(ids(&s, ""), [v[1], v[3], v[0], v[4], v[2]]);
    // Pinned together too, but under the ones that were there.
    s.set_pinned(v[4], true).unwrap();
    s.pin_all(&[v[2], v[4], v[0]], true).unwrap();
    assert_eq!(ids(&s, ""), [v[4], v[2], v[0], v[1], v[3]]);
    s.pin_all(&[v[4], v[2], v[0]], false).unwrap();
    assert_eq!(ids(&s, ""), [v[1], v[3], v[0], v[4], v[2]]);
    s.delete_all(&[v[3], v[1], v[3]]).unwrap();
    assert_eq!(ids(&s, ""), [v[0], v[4], v[2]]);
    assert!(s.representations(v[1]).unwrap().is_empty());
}

#[test]
fn several_clips_add_up() {
    let mut s = Store::in_memory().unwrap();
    let a = text(&mut s, "uno", 1);
    let b = add(&mut s, uti::PNG, &[7; 1000], "Safari", 2);
    let c = text(&mut s, "https://example.com", 3);
    s.set_pinned(a, true).unwrap();
    let sum = s.sum(&[c, a]).unwrap();
    assert_eq!((sum.texts, sum.files, sum.pinned, sum.bytes), (2, 0, 1, 22));
    assert_eq!(sum.together(1000), Together::Text);
    let sum = s.sum(&[a, b]).unwrap();
    assert_eq!((sum.texts, sum.files, sum.bytes), (1, 1, 1003));
    assert_eq!(sum.together(5000), Together::Mixed);
    s.delete(b).unwrap();
    assert_eq!(s.sum(&[a, b]).unwrap().count(), 1, "one is gone");
}

#[test]
fn pins_can_be_put_in_another_order() {
    let dir = TempDir::new("pins");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    let v: Vec<i64> = (0..7).map(|i| text(&mut s, &format!("t{i}"), i)).collect();
    // Pinned from 0 to 5, with a gap where one was unpinned.
    v[..6].iter().for_each(|id| s.set_pinned(*id, true).unwrap());
    s.set_pinned(v[2], false).unwrap();
    let is = |s: &Store, order: [usize; 7]| assert_eq!(ids(s, ""), order.map(|i| v[i]));
    is(&s, [0, 1, 3, 4, 5, 6, 2]);

    s.move_pinned(v[1], v[4]).unwrap();
    is(&s, [0, 3, 4, 1, 5, 6, 2]);
    s.move_pinned(v[5], v[0]).unwrap();
    is(&s, [5, 0, 3, 4, 1, 6, 2]);
    s.move_pinned(v[3], v[0]).unwrap();
    is(&s, [5, 3, 0, 4, 1, 6, 2]);

    // On itself, with one that is not pinned, or with one that is gone.
    for (id, to) in [(v[0], v[0]), (v[0], v[6]), (v[6], v[0]), (v[0], 999), (999, v[0])] {
        s.move_pinned(id, to).unwrap();
        is(&s, [5, 3, 0, 4, 1, 6, 2]);
    }

    // A new pin still goes last, and all of it is there the next time.
    s.set_pinned(v[6], true).unwrap();
    s.touch(v[1], 50).unwrap();
    drop(s);
    is(&Store::open(&path).unwrap(), [5, 3, 0, 4, 1, 6, 2]);
}

/// Every pinned clip in every place, seen whole or through a search that hides half
/// of them: the others never change order.
#[test]
fn moving_a_pin_leaves_the_others_in_order() {
    let mut s = Store::in_memory().unwrap();
    let v: Vec<i64> =
        (0..6).map(|i| text(&mut s, &format!("{} {i}", if i % 2 == 0 { "seen" } else { "hidden" }), i)).collect();
    v.iter().for_each(|id| s.set_pinned(*id, true).unwrap());
    for q in ["", "seen"] {
        let shown = ids(&s, q).len();
        for (from, to) in (0..shown).flat_map(|a| (0..shown).map(move |b| (a, b))) {
            let (all, seen) = (ids(&s, ""), ids(&s, q));
            let id = seen[from];
            s.move_pinned(id, seen[to]).unwrap();
            assert_eq!(ids(&s, q)[to], id, "it goes where it was put");
            let others = |list: Vec<i64>| list.into_iter().filter(|i| *i != id).collect::<Vec<_>>();
            assert_eq!(others(ids(&s, "")), others(all), "{q:?}: from {from} to {to}");
        }
    }
}

#[test]
fn search_by_words_app_and_kind() {
    let mut s = Store::in_memory().unwrap();
    let a = add(&mut s, uti::TEXT, "Perché no?\nFattura marzo".as_bytes(), "Mail", 1);
    let b = add(&mut s, uti::TEXT, b"https://example.com/fattura", "Google Chrome", 2);
    let c = add(&mut s, uti::PNG, b"img", "Safari", 3);
    let d = add(&mut s, uti::FILE_URL, b"file:///tmp/Fattura%20100%25.pdf", "Finder", 4);
    assert_eq!(ids(&s, "PERCHE marzo"), [a]);
    assert_eq!(ids(&s, "fattura"), [d, b, a]);
    assert_eq!(ids(&s, "app:chrome fattura"), [b]);
    assert_eq!(ids(&s, "tipo:immagini"), [c]);
    assert_eq!(ids(&s, "100%"), [d]);
    assert_eq!(ids(&s, "fattura aprile"), [] as [i64; 0]);
    let by_mouse = s.rows(&Query::parse("fattura type:text"), Some(Kind::Link)).unwrap();
    assert_eq!(by_mouse.len(), 1);
    assert_eq!(by_mouse[0].id, b);
}

/// A time of a day in the time zone of this computer, and what day that is.
fn local(days_ago: u32, time: &str) -> (i64, String) {
    let ask = "SELECT 1000 * strftime('%s', day || ' ' || ?2, 'utc'), day
               FROM (SELECT date('now', 'localtime', ?1) AS day)";
    let db = rusqlite::Connection::open_in_memory().unwrap();
    db.query_row(ask, [format!("-{days_ago} days"), time.into()], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
}

#[test]
fn search_by_day() {
    let mut s = Store::in_memory().unwrap();
    let mut add = |days_ago, time| text(&mut s, &format!("{days_ago} giorni fa, {time}"), local(days_ago, time).0);
    let [old, month, week, yesterday, today] = [60, 20, 7, 1, 0].map(|days_ago| add(days_ago, "12:00"));
    // The first and the last second of a day, next to others.
    let [_, first, last, _] =
        [(101, "23:59:59"), (100, "00:00"), (100, "23:59:59"), (99, "00:00")].map(|(d, t)| add(d, t));
    assert_eq!(ids(&s, "data:oggi"), [today]);
    assert_eq!(ids(&s, "data:ieri"), [yesterday]);
    assert_eq!(ids(&s, "data:settimana"), [today, yesterday, week]);
    assert_eq!(ids(&s, "data:mese"), [today, yesterday, week, month]);
    assert_eq!(ids(&s, "data:mese app:safari 20"), [month]);
    let on = |days_ago| ids(&s, &format!("data:{}", local(days_ago, "12:00").1));
    assert_eq!([on(60), on(59), on(100)], [vec![old], vec![], vec![last, first]]);
}

#[test]
fn a_clip_belongs_to_the_first_and_to_the_last_day_it_was_copied() {
    let mut s = Store::in_memory().unwrap();
    let id = text(&mut s, "indirizzo", local(3, "12:00").0);
    s.touch(id, local(0, "12:00").0).unwrap();
    assert_eq!(ids(&s, "data:oggi"), [id]);
    assert_eq!(ids(&s, &format!("data:{}", local(3, "12:00").1)), [id]);
    assert_eq!(ids(&s, "data:ieri"), [] as [i64; 0]);
}

#[test]
fn search_is_safe_with_special_characters() {
    let mut s = Store::in_memory().unwrap();
    let a = text(&mut s, "100% di 'sconto' _ ; DROP TABLE clips", 1);
    text(&mut s, "altro", 2);
    for q in ["%", "'sconto'", "_", "; drop"] {
        assert_eq!(ids(&s, q), [a], "{q}");
    }
}

#[test]
fn images_keep_thumbnail_and_size() {
    let mut s = Store::in_memory().unwrap();
    let (c, k) = clip(uti::PNG, b"original", "Safari");
    let t = Thumbnail { png: b"small".to_vec(), width: 2560, height: 1440 };
    let id = s.insert(&c, k, Some(&t), 1).unwrap().id;
    assert_eq!(s.thumbnail(id).unwrap().unwrap(), b"small");
    assert_eq!(s.image(id).unwrap().unwrap().data, b"original");
    let clip = s.clip(id).unwrap().unwrap();
    assert_eq!((clip.size, clip.bytes), (Some((2560, 1440)), 13));
    assert!(s.insert(&c, k, Some(&t), 2).is_ok_and(|i| !i.new));
}

#[test]
fn a_picture_is_found_by_every_page_it_came_from() {
    let mut s = Store::in_memory().unwrap();
    let mut copy = |page: Option<&str>, at| {
        let (mut c, k) = clip(uti::PNG, b"same", "Safari");
        c.source_url = page.map(String::from);
        s.insert(&c, k, None, at).unwrap().id
    };
    let id = copy(Some("https://one.example/a"), 1);
    assert_eq!([copy(Some("https://two.example/b"), 2), copy(None, 3)], [id, id]);
    assert_eq!(s.clip(id).unwrap().unwrap().source_url.as_deref(), Some("https://two.example/b"));
    assert_eq!([ids(&s, "one.example"), ids(&s, "two.example")], [[id], [id]]);
}

#[test]
fn several_texts_are_shown_together() {
    let mut s = Store::in_memory().unwrap();
    let reps = ["uno", "due"].iter().zip(0..);
    let reps = reps.map(|(t, item)| Representation { item, uti: uti::TEXT.into(), data: t.as_bytes().to_vec() });
    let (c, k) = Capture { reps: reps.collect(), ..Default::default() }.normalize().unwrap();
    let id = s.insert(&c, k, None, 1).unwrap().id;
    assert_eq!(s.text(id, 100).unwrap().as_deref(), Some("uno\ndue"));
    assert_eq!(s.text(id, 5).unwrap().as_deref(), Some("uno\nd"));
}

#[test]
fn formatting_is_noticed() {
    let mut s = Store::in_memory().unwrap();
    let plain = text(&mut s, "semplice", 1);
    let rich = add(&mut s, uti::HTML, b"<b>ricco</b>", "Safari", 2);
    assert!(!s.is_formatted(plain).unwrap() && s.is_formatted(rich).unwrap());
}

#[test]
fn several_files_come_back_in_order() {
    let mut s = Store::in_memory().unwrap();
    let reps = (0..12)
        .map(|i| Representation { item: i, uti: uti::FILE_URL.into(), data: format!("file:///tmp/{i}").into_bytes() })
        .collect::<Vec<_>>();
    let (c, k) = Capture { reps: reps.clone(), ..Default::default() }.normalize().unwrap();
    let id = s.insert(&c, k, None, 1).unwrap().id;
    assert_eq!(s.representations(id).unwrap(), reps);
}

#[test]
fn expiry_by_kind_spares_pins() {
    let mut s = Store::in_memory().unwrap();
    let now = 100 * DAY;
    let old_text = text(&mut s, "vecchio", now - 40 * DAY);
    let old_img = add(&mut s, uti::PNG, b"a", "Safari", now - 40 * DAY);
    let pinned_img = add(&mut s, uti::PNG, b"b", "Safari", now - 40 * DAY);
    let new_img = add(&mut s, uti::PNG, b"c", "Safari", now - 29 * DAY);
    s.set_pinned(pinned_img, true).unwrap();
    let r = Retention { image_days: Some(30), ..Default::default() };
    assert_eq!(s.enforce(&r, now - DAY).unwrap(), 0);
    assert_eq!(s.enforce(&r, now).unwrap(), 1);
    assert_eq!(ids(&s, ""), [pinned_img, new_img, old_text]);
    assert!(s.clip(old_img).unwrap().is_none());
    assert_eq!(s.enforce(&Retention::default(), now).unwrap(), 0);
}

#[test]
fn space_limit_removes_the_oldest() {
    let mut s = Store::in_memory().unwrap();
    let v: Vec<i64> = (1..=5u8).map(|i| add(&mut s, uti::PNG, &[i; 100], "Safari", i64::from(i))).collect();
    s.set_pinned(v[0], true).unwrap();
    let r = Retention { max_bytes: Some(250), ..Default::default() };
    assert_eq!(s.enforce(&r, 10).unwrap(), 2);
    assert_eq!(ids(&s, ""), [v[0], v[4], v[3]]);
    assert_eq!(s.usage().unwrap(), (3, 300));
}

#[test]
fn a_clock_that_jumps_deletes_nothing_for_a_day() {
    let dir = TempDir::new("clock");
    let path = dir.0.join("history.sqlite");
    let (now, year, hour) = (1000 * DAY, 365 * DAY, DAY / 24);
    // Each check is a new launch: what the clock did is in the history.
    let check = |at: i64| {
        let r = Retention { text_days: Some(90), max_bytes: Some(8), ..Default::default() };
        Store::open(&path).unwrap().enforce(&r, at).unwrap()
    };
    let add = |t: &str, at: i64| text(&mut Store::open(&path).unwrap(), t, at);
    // The first time nobody knows whether the clock is right.
    add("uno", now - 100 * DAY);
    assert_eq!((check(now), check(now + DAY - 1), check(now + DAY)), (0, 0, 1));
    // Older versions find nothing new in the settings.
    assert_eq!(Store::open(&path).unwrap().settings().unwrap(), Settings::default());

    // A year ahead. The space has nothing to do with the clock.
    let now = now + DAY;
    add("due", now);
    assert_eq!((check(now + 30 * DAY), check(now + year)), (0, 0));
    add("tre", now + 1);
    add("sei", now + 2);
    assert_eq!(check(now + year + hour), 1);
    // Right again: believed at once, and the next jump starts a new day.
    assert_eq!((check(now + 31 * DAY), check(now + year + DAY)), (0, 0));
    // So does a second jump, ahead or back.
    assert_eq!((check(now + 2 * year), check(now + 2 * year + DAY - 1)), (0, 0));
    assert_eq!((check(now + 2 * year - hour), check(now + 2 * year - hour + DAY - 1)), (0, 0));
    // The new date has held for a day.
    assert_eq!(check(now + 2 * year + DAY), 2);

    // Back in time.
    add("quattro", now - 91 * DAY);
    assert_eq!((check(now), check(now + DAY - 1), check(now + DAY)), (0, 0, 1));
}

#[test]
fn clear_keeps_pins_and_removes_contents() {
    let mut s = Store::in_memory().unwrap();
    let a = text(&mut s, "resta", 1);
    let b = text(&mut s, "sparisce", 2);
    s.set_pinned(a, true).unwrap();
    assert_eq!(s.clear().unwrap(), 1);
    assert_eq!(ids(&s, ""), [a]);
    assert!(s.representations(b).unwrap().is_empty());
}

#[test]
fn text_preview_never_splits_a_character() {
    let mut s = Store::in_memory().unwrap();
    let id = text(&mut s, "èèèè", 1);
    assert_eq!(s.text(id, 5).unwrap().unwrap(), "èè");
    assert_eq!(s.text(id, 100).unwrap().unwrap(), "èèèè");
}

#[test]
fn deleted_space_returns_to_the_disk_and_leaves_no_trace() {
    let dir = TempDir::new("reclaim");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    let mut blob = b"SEGRETO-DA-CANCELLARE".repeat(100_000);
    let id = add(&mut s, uti::PNG, &blob, "Safari", 1);
    blob.clear();
    text(&mut s, "resta", 2);
    s.delete(id).unwrap();
    let size = std::fs::metadata(&path).unwrap().len();
    assert!(size < 200_000, "{size} bytes left");
    for f in std::fs::read_dir(&dir.0).unwrap() {
        let data = std::fs::read(f.unwrap().path()).unwrap();
        assert!(!data.windows(7).any(|w| w == b"SEGRETO"));
    }
}

#[test]
fn what_a_reader_leaves_in_the_log_goes_later() {
    let dir = TempDir::new("log");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    let later: [fn(&Store); 2] = [Store::release_memory, |s| {
        s.enforce(&Retention::default(), DAY).unwrap();
    }];
    for later in later {
        let id = text(&mut s, "SEGRETO", 1);
        let reader = Connection::open(&path).unwrap();
        reader.execute_batch("BEGIN; SELECT * FROM clips").unwrap();
        let start = Instant::now();
        s.delete(id).unwrap();
        assert!(start.elapsed() < Duration::from_secs(2), "nobody waits for the reader");
        let log = || std::fs::read(dir.0.join("history.sqlite-wal")).unwrap();
        assert!(log().windows(7).any(|w| w == b"SEGRETO"));
        reader.execute_batch("COMMIT").unwrap();
        later(&s);
        assert!(!log().windows(7).any(|w| w == b"SEGRETO"));
    }
}

#[test]
fn what_the_last_run_left_in_the_log_goes_too() {
    let dir = TempDir::new("log-left");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    let id = text(&mut s, "SEGRETO", 1);
    let reader = Connection::open(&path).unwrap();
    reader.execute_batch("BEGIN; SELECT * FROM clips").unwrap();
    s.delete(id).unwrap();
    drop(s);
    reader.execute_batch("COMMIT").unwrap();
    let left = || std::fs::read(dir.0.join("history.sqlite-wal")).unwrap().windows(7).any(|w| w == b"SEGRETO");
    let s = Store::open(&path).unwrap();
    assert!(left());
    s.release_memory();
    assert!(!left());
}

#[test]
fn history_and_settings_survive_a_restart() {
    let dir = TempDir::new("restart");
    let path = dir.0.join("history.sqlite");
    let wanted = Settings { sound: true, max_mb: 5, ..Default::default() };
    let id = {
        let mut s = Store::open(&path).unwrap();
        assert_eq!(s.settings().unwrap(), Settings::default());
        s.save_settings(&wanted).unwrap();
        text(&mut s, "ancora qui", 1)
    };
    let s = Store::open(&path).unwrap();
    assert_eq!(ids(&s, "ancora"), [id]);
    assert_eq!(s.settings().unwrap(), wanted);
}

/// The history as versions up to 0.4.0 make it. It never changes.
const VERSION_1: &str = "
PRAGMA auto_vacuum = INCREMENTAL;
PRAGMA journal_mode = WAL;
BEGIN;
CREATE TABLE clips(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind INTEGER NOT NULL,
    title TEXT NOT NULL,
    fingerprint BLOB NOT NULL UNIQUE,
    app_id TEXT,
    app_name TEXT,
    app_folded TEXT,
    source_url TEXT,
    first_at INTEGER NOT NULL,
    last_at INTEGER NOT NULL,
    copies INTEGER NOT NULL DEFAULT 1,
    pin INTEGER,
    bytes INTEGER NOT NULL,
    width INTEGER,
    height INTEGER
);
CREATE INDEX clips_by_time ON clips(last_at);
CREATE TABLE reps(
    clip INTEGER NOT NULL REFERENCES clips(id) ON DELETE CASCADE,
    item INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    uti TEXT NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY(clip, item, seq)
);
CREATE TABLE thumbs(clip INTEGER PRIMARY KEY REFERENCES clips(id) ON DELETE CASCADE, png BLOB NOT NULL);
CREATE TABLE search(clip INTEGER PRIMARY KEY REFERENCES clips(id) ON DELETE CASCADE, folded TEXT NOT NULL);
CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
PRAGMA user_version = 1;
COMMIT;
";

/// How those versions store the text "uno", then "due", and pin the first one.
fn fill_version_1(db: &Connection, print: impl Fn(&str) -> Vec<u8>) {
    for (at, t) in (1i64..).zip(["uno", "due"]) {
        db.execute(
            "INSERT INTO clips(kind, title, fingerprint, app_id, app_name, app_folded, source_url,
             first_at, last_at, bytes, width, height) VALUES(0,?1,?2,'com.example.mail','Mail','mail',NULL,?3,?3,3,NULL,NULL)",
            params![t, print(t), at],
        )
        .unwrap();
        let id = db.last_insert_rowid();
        db.execute("INSERT INTO search VALUES(?1, ?2)", params![id, t]).unwrap();
        db.execute("INSERT INTO reps VALUES(?1,0,0,'public.utf8-plain-text',?2)", params![id, t.as_bytes()]).unwrap();
    }
    db.execute("UPDATE clips SET pin = 1 WHERE id = 1", []).unwrap();
    db.execute("INSERT INTO settings VALUES('max_mb', '5')", []).unwrap();
}

fn version(path: &Path) -> i64 {
    Connection::open(path).unwrap().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap()
}

#[test]
fn a_history_of_version_1_gets_names_and_loses_nothing() {
    let dir = TempDir::new("upgrade");
    let path = dir.0.join("history.sqlite");
    let print = |t: &str| {
        let (c, k) = clip(uti::TEXT, t.as_bytes(), "Mail");
        c.fingerprint(k).to_vec()
    };
    {
        let db = Connection::open(&path).unwrap();
        db.execute_batch(VERSION_1).unwrap();
        fill_version_1(&db, print);
    }
    assert_eq!(version(&path), 1);
    {
        let (mut s, aside) = Store::open_or_recover(&path, 9, || None).unwrap();
        assert!(aside.is_none());
        assert_eq!((ids(&s, ""), ids(&s, "due app:mail")), (vec![1, 2], vec![2]));
        let c = s.clip(1).unwrap().unwrap();
        assert_eq!((c.title.as_str(), c.name, c.pinned, c.copies), ("uno", None, true, 1));
        assert_eq!(s.text(2, 100).unwrap().as_deref(), Some("due"));
        assert_eq!(s.settings().unwrap().max_mb, 5);
        s.set_name(1, "Primo").unwrap();
        assert_eq!(text(&mut s, "uno", 3), 1);
    }
    assert_eq!(version(&path), 3);
    {
        // Whoever goes back to an old version: it only looks for version 0, and goes on
        // as before. It copies "due" again, and "tre" for the first time.
        let db = Connection::open(&path).unwrap();
        db.execute("UPDATE clips SET last_at = 4, copies = copies + 1 WHERE fingerprint = ?1", [print("due")]).unwrap();
        db.execute(
            "INSERT INTO clips(kind, title, fingerprint, app_id, app_name, app_folded, source_url,
             first_at, last_at, bytes, width, height) VALUES(0,'tre',?1,NULL,NULL,NULL,NULL,5,5,3,NULL,NULL)",
            [print("tre")],
        )
        .unwrap();
        db.execute_batch(
            "INSERT INTO search VALUES(3, 'tre'); INSERT INTO reps VALUES(3,0,0,'public.utf8-plain-text',x'747265');",
        )
        .unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert_eq!((ids(&s, ""), ids(&s, "primo")), (vec![1, 3, 2], vec![1]));
    let names: Vec<_> = [1, 2, 3].map(|id| s.clip(id).unwrap().unwrap().name).into();
    assert_eq!(names, [Some("Primo".to_string()), None, None]);
}

#[test]
fn an_upgrade_that_fails_changes_nothing() {
    let dir = TempDir::new("half-upgrade");
    let path = dir.0.join("history.sqlite");
    let columns = || {
        let db = Connection::open(&path).unwrap();
        let columns = "SELECT group_concat(name) FROM pragma_table_info('clips')";
        db.query_row(columns, [], |r| r.get::<_, String>(0)).unwrap()
    };
    {
        let db = Connection::open(&path).unwrap();
        db.execute_batch(VERSION_1).unwrap();
        fill_version_1(&db, |t| t.into());
        // In the way of the second change, not of the first.
        db.execute_batch("ALTER TABLE clips ADD COLUMN name_folded TEXT").unwrap();
    }
    let before = columns();
    // Nor is the file taken for a damaged one.
    assert!(Store::open_or_recover(&path, 9, || None).is_err());
    assert_eq!((version(&path), columns()), (1, before));
    Connection::open(&path).unwrap().execute_batch("ALTER TABLE clips DROP COLUMN name_folded").unwrap();
    assert_eq!(ids(&Store::open(&path).unwrap(), ""), [1, 2]);
}

#[test]
fn a_history_of_version_1_gets_the_text_of_images_and_loses_nothing() {
    let dir = TempDir::new("upgrade-images");
    let path = dir.0.join("history.sqlite");
    let print = |t: &str| {
        let (c, k) = clip(uti::TEXT, t.as_bytes(), "Mail");
        c.fingerprint(k).to_vec()
    };
    {
        let db = Connection::open(&path).unwrap();
        db.execute_batch(VERSION_1).unwrap();
        fill_version_1(&db, print);
        // And an image.
        db.execute_batch(
            "INSERT INTO clips(kind, title, fingerprint, first_at, last_at, bytes) VALUES(2, '', x'00', 3, 3, 3);
             INSERT INTO search VALUES(3, 'https://example.com/'); INSERT INTO reps VALUES(3,0,0,'public.png',x'696d67');",
        )
        .unwrap();
    }
    assert_eq!(version(&path), 1);
    {
        let (mut s, aside) = Store::open_or_recover(&path, 9, || None).unwrap();
        assert!(aside.is_none());
        assert_eq!((ids(&s, ""), ids(&s, "due app:mail"), ids(&s, "example.com")), (vec![1, 3, 2], vec![2], vec![3]));
        let c = s.clip(1).unwrap().unwrap();
        assert_eq!((c.title.as_str(), c.pinned, c.copies), ("uno", true, 1));
        assert_eq!(s.text(2, 100).unwrap().as_deref(), Some("due"));
        assert_eq!(s.settings().unwrap().max_mb, 5);
        // The images already there are waiting to be read.
        assert_eq!(s.unread_image().unwrap(), Some(3));
        s.set_image_text(3, Some("Totale 12 €")).unwrap();
        assert_eq!(text(&mut s, "uno", 4), 1);
    }
    assert_eq!(version(&path), 3);
    {
        // Whoever goes back to an old version: it only looks for version 0, and goes on
        // as before. It copies the image again, and another one, and deletes a text.
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "PRAGMA foreign_keys = ON;
             UPDATE clips SET last_at = 5, copies = copies + 1 WHERE fingerprint = x'00';
             INSERT INTO clips(kind, title, fingerprint, first_at, last_at, bytes) VALUES(2, '', x'01', 6, 6, 3);
             INSERT INTO search VALUES(4, ''); INSERT INTO reps VALUES(4,0,0,'public.png',x'696d68');
             DELETE FROM clips WHERE id = 2;",
        )
        .unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert_eq!((ids(&s, ""), ids(&s, "totale")), (vec![1, 4, 3], vec![3]));
    // It goes on from where it was, without starting over.
    assert_eq!(s.unread_image().unwrap(), Some(4));
}

#[test]
fn an_upgrade_that_fails_at_the_last_step_undoes_the_others() {
    let dir = TempDir::new("last-step");
    let path = dir.0.join("history.sqlite");
    {
        let db = Connection::open(&path).unwrap();
        db.execute_batch(VERSION_1).unwrap();
        fill_version_1(&db, |t| t.into());
        // In the way of the table of the texts, which comes after the names.
        db.execute_batch("CREATE TABLE texts(other TEXT)").unwrap();
    }
    assert!(Store::open_or_recover(&path, 9, || None).is_err());
    let db = Connection::open(&path).unwrap();
    let names = "SELECT COUNT(*) FROM pragma_table_info('clips') WHERE name = 'name'";
    assert_eq!((version(&path), db.query_row(names, [], |r| r.get::<_, i64>(0)).unwrap()), (1, 0));
    db.execute_batch("DROP TABLE texts").unwrap();
    assert_eq!(ids(&Store::open(&path).unwrap(), ""), [1, 2]);
}

#[test]
fn a_history_from_the_future_is_left_as_it_is() {
    let dir = TempDir::new("future");
    let path = dir.0.join("history.sqlite");
    text(&mut Store::open(&path).unwrap(), "uno", 1);
    let later = "ALTER TABLE clips ADD COLUMN folder INTEGER; PRAGMA user_version = 7;";
    Connection::open(&path).unwrap().execute_batch(later).unwrap();
    let mut s = Store::open(&path).unwrap();
    text(&mut s, "due", 2);
    assert_eq!((ids(&s, "").len(), version(&path)), (2, 7));
}

#[test]
fn a_damaged_file_is_set_aside() {
    let dir = TempDir::new("damaged");
    let path = dir.0.join("history.sqlite");
    let junk = b"questo non e' un database, ma va conservato lo stesso".repeat(50);
    std::fs::write(&path, &junk).unwrap();
    let (mut s, found) = Store::open_or_recover(&path, 42, || None).unwrap();
    let found = found.unwrap();
    assert_eq!((found.clips, found.settings), (0, false));
    assert_eq!(std::fs::read(found.kept.unwrap()).unwrap(), junk);
    text(&mut s, "si riparte", 1);
    drop(s);
    let (s, found) = Store::open_or_recover(&path, 43, || None).unwrap();
    assert!(found.is_none());
    assert_eq!(ids(&s, "").len(), 1);
}

const CLIPS: i64 = 300;

fn page_of(i: i64) -> String {
    format!("https://example.com/{i}")
}

/// What the clip number `i` holds: a short text, a long one with its formatting, or an image.
fn contents(i: i64) -> Vec<(&'static str, Vec<u8>)> {
    let long = |word: &str| format!("{word} numero {i}, ").repeat(20 + i as usize * 3).into_bytes();
    match i % 5 {
        0 => vec![(uti::PNG, long("immagine"))],
        1 => vec![(uti::TEXT, long("testo")), (uti::HTML, long("<b>testo</b>"))],
        _ => vec![(uti::TEXT, format!("breve {i}").into_bytes())],
    }
}

/// A history with a bit of everything.
fn filled(path: &Path) {
    let mut s = Store::open(path).unwrap();
    s.save_settings(&Settings { max_mb: 250, ..Default::default() }).unwrap();
    for i in 1..=CLIPS {
        let reps = contents(i).into_iter().map(|(uti, data)| Representation { item: 0, uti: uti.into(), data });
        let app = Some("Safari".to_string());
        let c = Capture { reps: reps.collect(), app_id: app.clone(), app_name: app, source_url: Some(page_of(i)) };
        let (c, k) = c.normalize().unwrap();
        let png = format!("miniatura {i}").repeat(30).into_bytes();
        let thumb = (k == Kind::Image).then_some(Thumbnail { png, width: 40, height: 30 });
        assert_eq!(s.insert(&c, k, thumb.as_ref(), i * 1000).unwrap().id, i);
        if k == Kind::Image {
            s.set_image_text(i, Some(&format!("scritto dentro {i}"))).unwrap();
        }
    }
    s.set_name(7, "Il settimo").unwrap();
    s.set_pinned(9, true).unwrap();
    s.set_pinned(4, true).unwrap();
}

/// Whether a clip is as `filled` made it. The contents always have to be.
fn is_whole(s: &Store, id: i64) -> bool {
    let reps: Vec<_> = s.representations(id).unwrap().into_iter().map(|r| (r.uti, r.data)).collect();
    let made: Vec<_> = contents(id).into_iter().map(|(uti, data)| (uti.to_string(), data)).collect();
    // The formatting may be lost, or be all that is left, or have noise in it, which nothing
    // can tell. The rest is never wrong.
    assert!(reps.iter().all(|r| r.0 == uti::HTML || *r == made[0]), "clip {id}");
    let c = s.clip(id).unwrap().unwrap();
    reps == made
        && c.app_name.as_deref() == Some("Safari")
        && (c.first_at, c.last_at) == (id * 1000, id * 1000)
        && c.source_url == Some(page_of(id))
        && c.pinned == [4, 9].contains(&id)
        && c.name.as_deref() == (id == 7).then_some("Il settimo")
}

/// Puts noise in some of the pages, and tells which ones.
fn ruin(path: &Path, pages: impl IntoIterator<Item = u64>) {
    use std::os::unix::fs::FileExt;
    let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    for page in pages {
        let noise: Vec<u8> = (0..4096u64).map(|i| (((i + page) * 2_654_435_761) >> 13) as u8).collect();
        file.write_all_at(&noise, page * 4096).unwrap();
    }
}

/// The root pages of a table or index, counted from 0.
fn root(path: &Path, name: &str) -> u64 {
    let db = Connection::open(path).unwrap();
    db.query_row("SELECT rootpage FROM sqlite_master WHERE name = ?1", [name], |r| r.get::<_, i64>(0)).unwrap() as u64
        - 1
}

#[test]
fn what_can_be_read_of_a_damaged_history_is_saved() {
    let dir = TempDir::new("rescue");
    let good = dir.0.join("good.sqlite");
    filled(&good);
    let pages = std::fs::metadata(&good).unwrap().len() / 4096;
    let path = dir.0.join("history.sqlite");
    let mut most_lost = 0;
    let mut kept = 0;
    // Twenty pages in a row, everywhere but at the beginning, where every tree starts.
    for first in (20..pages - 20).step_by(pages as usize / 12) {
        std::fs::copy(&good, &path).unwrap();
        ruin(&path, first..first + 20);
        let (s, found) = Store::recover(&path, 1_000_000, None).unwrap();
        let rows = ids(&s, "");
        assert_eq!(rows.len() as u64, found.clips);
        let whole = rows.iter().filter(|id| is_whole(&s, **id)).count() as i64;
        // The file goes only if nothing is missing.
        assert!(found.kept.is_some() || whole == CLIPS, "{whole} clips after damage at page {first}");
        assert_eq!(found.kept.as_ref().is_some_and(|p| p.exists()), found.kept.is_some());
        kept += usize::from(found.kept.is_some());
        most_lost = most_lost.max(CLIPS - rows.len() as i64);
        assert!(!s.is_damaged());
        drop(s);
        // Nothing else is left behind.
        for f in names(&dir.0).iter().filter(|n| n.contains("damaged-")) {
            std::fs::remove_file(dir.0.join(f)).unwrap();
        }
        assert_eq!(names(&dir.0), ["good.sqlite", "history.sqlite"]);
    }
    assert!(kept > 0 && most_lost < CLIPS / 10, "{most_lost} clips lost of {CLIPS}");
}

#[test]
fn a_history_with_only_an_index_damaged_loses_nothing() {
    let dir = TempDir::new("rescue-index");
    let path = dir.0.join("history.sqlite");
    for name in ["clips_by_time", "sqlite_autoindex_clips_1", "sqlite_autoindex_reps_1", "search", "texts"] {
        let _ = std::fs::remove_file(&path);
        filled(&path);
        ruin(&path, [root(&path, name)]);
        let (s, found) = Store::recover(&path, 1_000_000, None).unwrap();
        assert_eq!(found, Recovered { clips: 300, kept: None, settings: true }, "{name}");
        assert!((1..=CLIPS).all(|id| is_whole(&s, id)), "{name}");
        assert_eq!((ids(&s, "")[..2].to_vec(), s.settings().unwrap().max_mb), (vec![9, 4], 250));
        assert_eq!((ids(&s, "settimo"), ids(&s, "example.com/10").len()), (vec![7], 3));
        // Copying goes on as usual.
        let mut s = s;
        assert_eq!(text(&mut s, "un altro", 2_000_000), CLIPS + 1);
        drop(s);
        assert_eq!(names(&dir.0), ["history.sqlite"]);
    }
}

#[test]
fn the_contents_are_saved_also_without_what_was_known_of_them() {
    let dir = TempDir::new("rescue-contents");
    let path = dir.0.join("history.sqlite");
    filled(&path);
    ruin(&path, [root(&path, "clips")]);
    let (s, found) = Store::recover(&path, 1_000_000, None).unwrap();
    assert!(found.clips == 300 && found.kept.is_some());
    assert!((1..=CLIPS).all(|id| !is_whole(&s, id)));
    assert_eq!(s.clip(3).unwrap().unwrap().title, "breve 3");
    assert_eq!(ids(&s, "breve 3").len(), 45, "they are found by their words");
}

#[test]
fn what_was_being_cleared_is_not_set_aside() {
    let dir = TempDir::new("rescue-clearing");
    let path = dir.0.join("history.sqlite");
    filled(&path);
    let mut s = Store::open(&path).unwrap();
    s.start_clearing().unwrap();
    let new = text(&mut s, "nuovo", 400_000);
    drop(s);
    ruin(&path, [root(&path, "thumbs")]);
    let pages = std::fs::metadata(&path).unwrap().len() / 4096;
    ruin(&path, pages / 2..pages / 2 + 10);
    let (s, found) = Store::recover(&path, 1_000_000, None).unwrap();
    assert!(found.kept.is_none() && !s.is_clearing());
    assert_eq!(ids(&s, ""), [9, 4, new]);
}

#[test]
fn what_was_cleared_does_not_come_back_with_a_recovery() {
    let dir = TempDir::new("rescue-cleared");
    let path = dir.0.join("history.sqlite");
    for name in ["settings", "search", "clips", "clips_by_time", "sqlite_autoindex_reps_1", "sqlite_sequence"] {
        let _ = std::fs::remove_file(&path);
        filled(&path);
        let s = Store::open(&path).unwrap();
        s.start_clearing().unwrap();
        s.clear_some().unwrap();
        assert!(s.is_clearing());
        drop(s);
        ruin(&path, [root(&path, name)]);
        let (mut s, found) = Store::recover(&path, 1_000_000, None).unwrap();
        // Without its row nobody knows that a clip was pinned.
        let pinned: &[i64] = if name == "clips" { &[] } else { &[9, 4] };
        assert_eq!((ids(&s, ""), found.clips), (pinned.to_vec(), pinned.len() as u64), "{name}");
        let new = text(&mut s, "nuovo", 2_000_000);
        assert!(new > CLIPS, "{new} after damage in {name}");
        while s.clear_some().unwrap() {}
        assert_eq!(ids(&s, ""), [pinned, &[new]].concat(), "{name}");
        drop(s);
        assert_eq!(names(&dir.0), ["history.sqlite"]);
    }
}

#[test]
fn an_empty_file_is_a_damaged_history() {
    let dir = TempDir::new("empty");
    let path = dir.0.join("history.sqlite");
    let last = Settings { max_mb: 500, ignored_apps: vec!["a.b".into()], ..Default::default() };
    std::fs::write(&path, "").unwrap();
    let (s, found) = Store::open_or_recover(&path, 42, || Some(last.clone())).unwrap();
    let found = found.expect("said to be damaged");
    assert!(found.clips == 0 && found.settings && found.kept.is_some());
    assert_eq!(s.settings().unwrap(), last);
    drop(s);
    // One that is not there is new.
    let other = dir.0.join("other.sqlite");
    assert!(Store::open_or_recover(&other, 42, || panic!("not damaged")).unwrap().1.is_none());
}

#[test]
fn a_recovery_left_halfway_is_deleted() {
    let dir = TempDir::new("rescue-left");
    let path = dir.0.join("history.sqlite");
    let leave = || {
        for end in ["", "-wal", "-shm"] {
            std::fs::write(dir.0.join(format!("history.recovering.sqlite{end}")), "SEGRETO").unwrap();
        }
    };
    drop(Store::open(&path).unwrap());
    // The damage was in a page that nobody reads now.
    leave();
    let (mut s, found) = Store::open_or_recover(&path, 42, || None).unwrap();
    assert!(found.is_none() && !trace(&dir.0, "SEGRETO"));
    text(&mut s, "uno", 1);
    leave();
    s.clear().unwrap();
    assert!(!trace(&dir.0, "SEGRETO"));
    // Also when the app goes and the history stays.
    leave();
    s.remove(&dir.0, Keep { history: true, settings: true }).unwrap();
    assert!(!trace(&dir.0, "SEGRETO"));
}

#[test]
fn damage_is_noticed_when_it_is_met() {
    let dir = TempDir::new("noticed");
    let path = dir.0.join("history.sqlite");
    filled(&path);
    ruin(&path, [root(&path, "clips")]);
    // Nobody can tell while opening it.
    let (s, found) = Store::open_or_recover(&path, 42, || None).unwrap();
    assert!(found.is_none() && !s.is_damaged());
    assert!(s.rows(&Query::default(), None).is_err() && s.is_damaged());
}

#[test]
fn a_list_from_a_damaged_history_is_right_or_noticed() {
    let dir = TempDir::new("noise-list");
    let good = dir.0.join("good.sqlite");
    filled(&good);
    let right = ids(&Store::open(&good).unwrap(), "");
    let pages = |name: &str| -> Vec<u64> {
        let db = Connection::open(&good).unwrap();
        let mut st = db.prepare("SELECT pageno - 1 FROM dbstat WHERE name = ?1").unwrap();
        st.query_map([name], |r| r.get::<_, i64>(0)).unwrap().map(|n| n.unwrap() as u64).collect()
    };
    let path = dir.0.join("history.sqlite");
    for name in ["clips", "clips_by_time", "clips_pinned"] {
        for page in pages(name) {
            std::fs::copy(&good, &path).unwrap();
            ruin(&path, [page]);
            let s = Store::open(&path).unwrap();
            if let Ok(rows) = s.rows(&Query::default(), None) {
                assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), right, "page {page} of {name}");
                // Whoever looks at those clips meets it.
                assert!(right.iter().any(|id| s.clip(*id).is_err()), "page {page} of {name}");
            }
            assert!(s.is_damaged(), "page {page} of {name}");
        }
    }
}

#[test]
fn the_settings_of_a_damaged_history_do_not_stop_the_app() {
    let dir = TempDir::new("noticed-settings");
    let path = dir.0.join("history.sqlite");
    filled(&path);
    ruin(&path, [root(&path, "settings")]);
    let (s, found) = Store::open_or_recover(&path, 42, || None).unwrap();
    assert_eq!(found, Some(Recovered { clips: 300, kept: None, settings: false }));
    assert_eq!(s.settings().unwrap(), Settings::default());
}

#[test]
fn settings_written_elsewhere_win_over_a_damaged_history() {
    let dir = TempDir::new("settings-elsewhere");
    let path = dir.0.join("history.sqlite");
    let last = Settings { max_mb: 500, ignored_apps: vec!["a.b".into()], ..Default::default() };
    for damaged in ["settings", "clips"] {
        let _ = std::fs::remove_file(&path);
        filled(&path);
        ruin(&path, [root(&path, damaged)]);
        let (s, found) = Store::recover(&path, 1, Some(&last)).unwrap();
        assert!(found.settings && s.settings().unwrap() == last);
        drop(s);
        // Nobody asks for them while the history is good, and there its own win.
        let (s, _) = Store::open_or_recover(&path, 2, || panic!("not damaged")).unwrap();
        assert_eq!(s.settings().unwrap(), last);
    }
}

#[test]
fn a_recovery_stopped_halfway_goes_on_or_starts_again() {
    let dir = TempDir::new("rescue-stopped");
    let path = dir.0.join("history.sqlite");
    filled(&path);
    ruin(&path, [root(&path, "settings")]);
    // Before the new history was ready: that one is of no use.
    std::fs::write(dir.0.join("history.recovering.sqlite"), "a half").unwrap();
    std::fs::write(dir.0.join("history.recovering.sqlite-wal"), "a half").unwrap();
    drop(Store::open_or_recover(&path, 42, || None).unwrap());
    assert_eq!(names(&dir.0), ["history.sqlite"]);
    // After that: it takes its place, and the log of the old one goes with it.
    std::fs::rename(&path, dir.0.join("history.recovered.sqlite")).unwrap();
    std::fs::write(&path, "damaged").unwrap();
    std::fs::write(dir.0.join("history.sqlite-wal"), "damaged").unwrap();
    let (s, found) = Store::open_or_recover(&path, 43, || None).unwrap();
    assert!(found.is_none() && ids(&s, "").len() == 300);
}

#[test]
fn a_history_of_version_1_can_be_recovered_too() {
    let dir = TempDir::new("rescue-1");
    let path = dir.0.join("history.sqlite");
    let db = Connection::open(&path).unwrap();
    db.execute_batch(VERSION_1).unwrap();
    fill_version_1(&db, |t| clip(uti::TEXT, t.as_bytes(), "Safari").0.fingerprint(Kind::Text).to_vec());
    drop(db);
    let (s, found) = Store::recover(&path, 42, None).unwrap();
    assert_eq!((found.clips, found.kept, ids(&s, "")), (2, None, vec![1, 2]));
}

/// The names of the files in a folder, in order.
fn names(dir: &Path) -> Vec<String> {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut names: Vec<String> = files.map(|f| f.file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

#[test]
fn clearing_deletes_damaged_histories_too() {
    let dir = TempDir::new("clear-damaged");
    for end in ["42.sqlite", "42.sqlite-wal", "42.sqlite-shm", "43.sqlite"] {
        std::fs::write(dir.0.join(format!("history.damaged-{end}")), "SEGRETO").unwrap();
    }
    // Not ours, whatever the name looks like.
    let others = ["history.damaged-42.sqlite.bak", "history.damaged-by-hand.sqlite", "history.damaged-.sqlite"];
    for name in others {
        std::fs::write(dir.0.join(name), "").unwrap();
    }
    std::fs::create_dir(dir.0.join("history.damaged-44.sqlite")).unwrap();
    std::os::unix::fs::symlink(dir.0.join(others[0]), dir.0.join("history.damaged-45.sqlite")).unwrap();
    let s = Store::open(&dir.0.join("history.sqlite")).unwrap();
    s.clear().unwrap();
    let mut left = others.to_vec();
    left.extend(["history.damaged-44.sqlite", "history.damaged-45.sqlite"]);
    left.extend(["history.sqlite", "history.sqlite-shm", "history.sqlite-wal"]);
    left.sort();
    assert_eq!(names(&dir.0), left);
}

#[test]
fn damaged_histories_go_after_thirty_days() {
    let dir = TempDir::new("old-damaged");
    let now = 1000 * DAY;
    let damaged = |at: i64| format!("history.damaged-{at}.sqlite");
    let (old, recent) = (damaged(now - 30 * DAY - 1), damaged(now - 30 * DAY));
    for name in [&old, &format!("{old}-wal"), &recent, "history.damaged-by-hand"] {
        std::fs::write(dir.0.join(name), "").unwrap();
    }
    let s = Store::open(&dir.0.join("history.sqlite")).unwrap();
    s.enforce(&Retention::default(), now - DAY).unwrap();
    s.enforce(&Retention::default(), now).unwrap();
    // Not even these believe a clock that jumps.
    s.enforce(&Retention::default(), now + 365 * DAY).unwrap();
    drop(s);
    assert_eq!(names(&dir.0), [&recent, "history.damaged-by-hand", "history.sqlite", "reserve"]);
}

#[test]
fn only_the_user_can_read_the_history() {
    let dir = TempDir::new("mode");
    let path = dir.0.join("history.sqlite");
    let modes = || -> Vec<u32> {
        let mode = |n: &String| std::fs::metadata(dir.0.join(n)).unwrap().permissions().mode() & 0o777;
        names(&dir.0).iter().map(mode).collect()
    };
    let mut s = Store::open(&path).unwrap();
    text(&mut s, "uno", 1);
    assert_eq!(modes(), [0o600; 3]);

    // As versions up to 0.5.2 leave them, with the log still there.
    std::fs::write(dir.0.join("history.damaged-42.sqlite"), "").unwrap();
    for name in names(&dir.0) {
        std::fs::set_permissions(dir.0.join(name), PermissionsExt::from_mode(0o644)).unwrap();
    }
    let again = Store::open(&path).unwrap();
    assert_eq!((modes(), ids(&again, "").len()), (vec![0o600; 4], 1));

    // Nothing else is touched.
    let (folder, other) = (dir.0.join("history.folder"), dir.0.join("other"));
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(&other, "").unwrap();
    std::fs::set_permissions(&other, PermissionsExt::from_mode(0o644)).unwrap();
    std::os::unix::fs::symlink(&other, dir.0.join("history.damaged-43.sqlite")).unwrap();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let before = mode(&folder);
    Store::open(&path).unwrap();
    assert_eq!((mode(&folder), mode(&other)), (before, 0o644));
}

#[test]
fn saving_waits_for_another_copy_of_the_app() {
    let dir = TempDir::new("two-copies");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    let id = text(&mut s, "uno", 1);
    let (c, k) = clip(uti::TEXT, b"due", "Safari");
    let mut busy = |save: &mut dyn FnMut(&mut Store)| {
        let other = Connection::open(&path).unwrap();
        other.execute_batch("BEGIN IMMEDIATE; UPDATE clips SET copies = copies + 1").unwrap();
        let other = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            other.execute_batch("COMMIT").unwrap();
        });
        save(&mut s);
        other.join().unwrap();
    };
    busy(&mut |s| assert!(s.rewrite(id, &c, k).unwrap()));
    busy(&mut |s| s.save_settings(&Settings::default()).unwrap());
    busy(&mut |s| assert!(!s.insert(&c, k, None, 2).unwrap().new));
}

/// Whether something of this is in any file of the folder.
fn trace(dir: &Path, words: &str) -> bool {
    let has = |f: &String| std::fs::read(dir.join(f)).unwrap().windows(words.len()).any(|w| w == words.as_bytes());
    names(dir).iter().any(has)
}

#[test]
fn a_cleared_history_is_empty_at_once_and_erased_little_by_little() {
    let dir = TempDir::new("steps");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    for i in 1..=250 {
        text(&mut s, &format!("SEGRETO {i}"), i);
    }
    let image = add(&mut s, uti::PNG, b"SEGRETO in una immagine", "Safari", 251);
    let (first, second) = (text(&mut s, "fissato", 252), text(&mut s, "fissato anche lui", 253));
    s.pin_all(&[first, second], true).unwrap();
    s.start_clearing().unwrap();
    assert_eq!((ids(&s, ""), ids(&s, "segreto")), (vec![first, second], vec![]));
    assert_eq!((s.usage().unwrap().0, s.unread_image().unwrap()), (2, None));
    assert!(s.clear_some().unwrap() && s.clip(image).unwrap().is_none());
    assert!(trace(&dir.0, "SEGRETO"), "not all of it in a step");

    // What is copied meanwhile stays, also if it was there before.
    let new = text(&mut s, "nuovo", 300);
    let again = text(&mut s, "SEGRETO 7", 301);
    assert!(again > new);
    assert_eq!((s.clip(again).unwrap().unwrap().copies, s.text(again, 100).unwrap().unwrap()), (1, "SEGRETO 7".into()));
    // After a restart it goes on, and nobody sees the others come back.
    drop(s);
    let s = Store::open(&path).unwrap();
    assert!(s.is_clearing());
    assert_eq!(ids(&s, ""), [first, second, again, new]);
    // A clip that is not pinned any more is not one of those.
    s.set_pinned(first, false).unwrap();
    assert!(!s.is_clearing());
    assert_eq!(ids(&s, ""), [second, again, new, first]);
    s.delete(again).unwrap();
    assert!(!trace(&dir.0, "SEGRETO"));
}

#[test]
fn clearing_can_be_given_up() {
    let mut s = Store::in_memory().unwrap();
    let id = text(&mut s, "uno", 1);
    s.start_clearing().unwrap();
    s.stop_clearing().unwrap();
    assert_eq!(ids(&s, ""), [id]);
    assert!(!s.clear_some().unwrap());
    assert_eq!(s.clear().unwrap(), 1);
}

#[test]
fn a_large_clip_is_erased_in_pieces() {
    let dir = TempDir::new("pieces");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    let blob = b"SEGRETO-DA-CANCELLARE".repeat(1_500_000);
    let large = add(&mut s, uti::PNG, &blob, "Safari", 1);
    let small = text(&mut s, "resta", 2);
    s.release_memory();
    erase_watching_the_log(&s, &dir.0, &[large]);
    assert!(s.clip(large).unwrap().is_none());
    s.delete_all(&[]).unwrap();
    assert!(!trace(&dir.0, "SEGRETO") && std::fs::metadata(&path).unwrap().len() < 200_000);

    // Copied again halfway, it is another clip, and whole.
    let large = add(&mut s, uti::PNG, &blob, "Safari", 3);
    s.erase_some(&[large]).unwrap();
    let again = add(&mut s, uti::PNG, &blob, "Safari", 4);
    s.delete(large).unwrap();
    assert_eq!(ids(&s, ""), [again, small]);
    assert!(s.representations(again).unwrap()[0].data == blob);
    // Stopped halfway, it does not come back full of zeros, and the rest goes too.
    s.erase_some(&[again]).unwrap();
    drop(s);
    let s = Store::open(&path).unwrap();
    assert_eq!(ids(&s, ""), [small]);
    s.enforce(&Retention::default(), 5).unwrap();
    assert!(!trace(&dir.0, "SEGRETO"));
}

/// A picture for each of these sizes, all in one clip.
fn pictures(s: &mut Store, sizes: &[usize], at: i64) -> i64 {
    let word = b"SEGRETO-DA-CANCELLARE";
    let rep = |(item, size): (usize, &usize)| Representation {
        item: item as u32,
        uti: uti::PNG.into(),
        data: word.repeat(size / word.len()),
    };
    let c = Capture { reps: sizes.iter().enumerate().map(rep).collect(), ..Capture::default() };
    let (c, k) = c.normalize().unwrap();
    s.insert(&c, k, None, at).unwrap().id
}

#[test]
fn a_clip_of_many_pictures_is_erased_in_pieces_too() {
    let dir = TempDir::new("pieces-many");
    let mut s = Store::open(&dir.0.join("history.sqlite")).unwrap();
    // None of them is large, or one is among small ones.
    for sizes in [vec![3_000_000; 5], vec![1000, 20_000_000, 1000]] {
        let id = pictures(&mut s, &sizes, 1);
        erase_watching_the_log(&s, &dir.0, &[id]);
        s.enforce(&Retention::default(), 2).unwrap();
        assert!(ids(&s, "").is_empty() && !trace(&dir.0, "SEGRETO"));
    }
    // The first ones leave a gap, where the others are moved.
    let many: Vec<i64> = (0..24).map(|i| pictures(&mut s, &[1_900_000 + i * 21], i as i64)).collect();
    erase_watching_the_log(&s, &dir.0, &many);
}

/// Erases clips, and looks all the time at how large the log becomes: with a full disk
/// there are only the 12 MB of the reserve.
fn erase_watching_the_log(s: &Store, dir: &Path, ids: &[i64]) {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    let (log, done) = (dir.join("history.sqlite-wal"), AtomicBool::new(false));
    // Not what copying has left there.
    let other = Connection::open(dir.join("history.sqlite")).unwrap();
    other.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
    assert_eq!(std::fs::metadata(&log).unwrap().len(), 0);
    let most = std::thread::scope(|scope| {
        let watch = scope.spawn(|| {
            let mut most = 0;
            while !done.load(Relaxed) {
                most = most.max(std::fs::metadata(&log).unwrap().len());
            }
            most
        });
        let erased = s.delete_all(ids);
        done.store(true, Relaxed);
        erased.unwrap();
        watch.join().unwrap()
    });
    assert!((1_000_000..11_000_000).contains(&most), "{most} bytes in the log");
}

#[test]
fn a_large_clip_and_a_small_one_are_deleted_together() {
    let mut s = Store::in_memory().unwrap();
    for small_first in [true, false] {
        let mut ids = [text(&mut s, "dodici byte.", 1), pictures(&mut s, &[9_000_000], 2)];
        if !small_first {
            ids.reverse();
        }
        let mut left = &ids[..];
        for _ in 0..10 {
            left = &left[s.erase_some(left).unwrap()..];
        }
        assert!(left.is_empty(), "{left:?} of {ids:?} are still there");
        assert_eq!(s.usage().unwrap(), (0, 0));
    }
}

#[test]
fn a_step_that_erases_nothing_is_an_error() {
    let dir = TempDir::new("stuck");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    pictures(&mut s, &[9_000_000], 1);
    text(&mut s, "uno", 2);
    let other = Connection::open(&path).unwrap();
    other.execute_batch("CREATE TRIGGER t BEFORE DELETE ON clips BEGIN SELECT RAISE(IGNORE); END").unwrap();
    s.start_clearing().unwrap();
    // Whoever waits for the last step would wait for ever.
    assert!((0..20).any(|_| s.clear_some().is_err()));
    assert!((0..20).any(|_| s.clear_some().is_err()));
    other.execute_batch("DROP TRIGGER t").unwrap();
    while s.clear_some().unwrap() {}
    assert_eq!((s.usage().unwrap().0, s.is_clearing()), (0, false));
}

/// Changes one bit of the number that says which clips are cleared.
fn change_the_header(path: &Path) {
    use std::os::unix::fs::FileExt;
    let file = std::fs::OpenOptions::new().read(true).write(true).open(path).unwrap();
    let mut byte = [0];
    file.read_exact_at(&mut byte, 70).unwrap();
    file.write_all_at(&[byte[0] ^ 0x02], 70).unwrap();
}

#[test]
fn a_wrong_number_in_the_header_erases_nothing() {
    let dir = TempDir::new("header");
    let path = dir.0.join("history.sqlite");
    filled(&path);
    change_the_header(&path);
    let whole = |s: &Store| assert_eq!((s.is_clearing(), ids(s, "").len() as i64), (false, CLIPS));
    let s = Store::open(&path).unwrap();
    whole(&s);
    assert!(!s.clear_some().unwrap());
    drop(s);
    // Also when it is something else that is damaged, and all is copied.
    change_the_header(&path);
    ruin(&path, [root(&path, "texts")]);
    let (s, found) = Store::recover(&path, 1_000_000, None).unwrap();
    assert!(found.clips == 300 && found.kept.is_none());
    whole(&s);

    // It may be the real one that has changed. Then nobody knows which ones were cleared.
    s.start_clearing().unwrap();
    drop(s);
    change_the_header(&path);
    let s = Store::open(&path).unwrap();
    whole(&s);
    s.start_clearing().unwrap();
    drop(s);
    change_the_header(&path);
    let (s, found) = Store::recover(&path, 1_000_000, None).unwrap();
    assert_eq!(ids(&s, ""), [9, 4]);
    assert!(found.kept.is_some(), "not even the file says for certain what was cleared");
}

#[test]
fn a_clip_half_erased_does_not_come_back_with_a_recovery() {
    let dir = TempDir::new("rescue-half");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    let large = pictures(&mut s, &[3_000_000; 5], 1);
    let small = text(&mut s, "resta", 2);
    assert_eq!(s.erase_some(&[large]).unwrap(), 0);
    drop(s);
    ruin(&path, [root(&path, "clips")]);
    let (s, found) = Store::recover(&path, 1_000_000, None).unwrap();
    assert_eq!((ids(&s, ""), found.clips, s.usage().unwrap()), (vec![small], 1, (1, 5)));
}

#[test]
fn a_clip_half_erased_is_gone_whatever_happens_to_it() {
    let dir = TempDir::new("half");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    let large = add(&mut s, uti::PNG, &b"SEGRETO".repeat(3_000_000), "Safari", 1);
    let small = text(&mut s, "resta", 2);
    let r = Retention { max_bytes: Some(1000), ..Default::default() };
    assert_eq!(s.enforce_some(&r, 1000).unwrap(), Some(0), "one step is not enough");
    let gone = |s: &Store| {
        assert_eq!(ids(s, ""), [small]);
        assert!(s.clip(large).unwrap().is_none() && s.representations(large).unwrap().is_empty());
        assert_eq!((s.usage().unwrap(), s.unread_image().unwrap()), ((1, 5), None));
    };
    gone(&s);
    // The one who had it in front may still try.
    s.set_pinned(large, true).unwrap();
    s.touch(large, 5000).unwrap();
    s.set_name(large, "SEGRETO").unwrap();
    let (c, k) = clip(uti::TEXT, b"cambiato", "Note");
    assert!(!s.rewrite(large, &c, k).unwrap());
    gone(&s);
    // It goes to the end also after a restart, and with no limits any more.
    drop(s);
    let s = Store::open(&path).unwrap();
    gone(&s);
    s.enforce(&Retention::default(), 2000).unwrap();
    gone(&s);
    drop(s);
    assert!(!trace(&dir.0, "SEGRETO") && std::fs::metadata(&path).unwrap().len() < 200_000);
}

#[test]
fn what_is_too_old_leaves_its_room_to_the_others() {
    let mut s = Store::in_memory().unwrap();
    s.enforce(&Retention::default(), 9 * DAY).unwrap();
    let old = text(&mut s, &"t".repeat(600), 1);
    let image = add(&mut s, uti::PNG, &[7; 600], "Safari", DAY);
    let r = Retention { image_days: Some(7), max_bytes: Some(1000), ..Default::default() };
    // Until the clock is believed, the image stays, and it counts.
    let trusted = 10 * DAY + 1;
    assert_eq!(s.enforce(&r, trusted).unwrap(), 1);
    assert_eq!(ids(&s, ""), [old], "not {image}");
}

#[test]
fn a_cleared_text_that_is_still_open_becomes_a_new_clip() {
    let mut s = Store::in_memory().unwrap();
    let (open, twin) = (text(&mut s, "aperto", 1), text(&mut s, "gemello", 2));
    s.set_name(twin, "Un nome cancellato").unwrap();
    s.start_clearing().unwrap();
    let (c, k) = clip(uti::TEXT, b"gemello", "Note");
    assert!(!s.rewrite(open, &c, k).unwrap());
    // What is still there gives nothing to the others either.
    let new = text(&mut s, "nuovo", 3);
    assert!(s.rewrite(new, &c, k).unwrap());
    assert!(s.clip(new).unwrap().unwrap().name.is_none());
    while s.clear_some().unwrap() {}
    assert_eq!((ids(&s, ""), s.text(new, 100).unwrap().as_deref()), (vec![new], Some("gemello")));
}

#[test]
fn limits_are_applied_in_steps_to_what_is_still_old() {
    let mut s = Store::in_memory().unwrap();
    let all: Vec<i64> = (1..=250).map(|i| text(&mut s, &format!("riga {i:03}"), i)).collect();
    let r = Retention { max_bytes: Some(80), ..Default::default() };
    assert_eq!(s.enforce_some(&r, 1000).unwrap(), Some(100));
    // One that is used in the meantime, and one that is pinned.
    s.touch(all[150], 900).unwrap();
    s.set_pinned(all[160], true).unwrap();
    assert_eq!(s.enforce_some(&r, 1000).unwrap(), Some(100));
    // With other limits it is all looked at again.
    let r = Retention { max_bytes: Some(400), ..Default::default() };
    assert_eq!(s.enforce_some(&r, 1000).unwrap(), None);
    assert_eq!(ids(&s, "").len(), 50);
    assert!(ids(&s, "").starts_with(&[all[160], all[150]]));
}

/// A small disk of its own, that nobody sees. Gone with the test.
struct Disk(TempDir);

impl Disk {
    fn new(name: &str) -> Disk {
        let dir = TempDir::new(name);
        let (image, place) = (dir.0.join("disk.dmg"), dir.0.join("disk"));
        std::fs::create_dir(&place).unwrap();
        let hdiutil = |args: &[&str], last: &Path| {
            let done = std::process::Command::new("/usr/bin/hdiutil").args(args).arg(last).output().unwrap();
            assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        };
        hdiutil(&["create", "-quiet", "-size", "120m", "-fs", "APFS", "-volname", "Copylatch test"], &image);
        let place = place.to_str().unwrap();
        hdiutil(&["attach", "-quiet", "-nobrowse", "-noautoopen", "-mountpoint", place], &image);
        Disk(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.0.join("disk").join(name)
    }

    /// Leaves no space at all.
    fn fill(&self) {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().append(true).create(true).open(self.path("others")).unwrap();
        let mut size = 1_000_000;
        while size >= 1 {
            while file.write_all(&vec![1; size]).is_ok() {}
            size /= 10;
        }
        let _ = file.sync_all();
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        let detach = |how: &[&str]| {
            let mut command = std::process::Command::new("/usr/bin/hdiutil");
            command.args(["detach", "-quiet"]).args(how).arg(self.path("")).status().is_ok_and(|s| s.success())
        };
        let _ = detach(&[]) || detach(&["-force"]);
    }
}

#[test]
fn a_full_disk_can_be_cleared_also_after_a_restart() {
    let disk = Disk::new("full");
    let path = disk.path("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    s.enforce(&Retention::default(), 1).unwrap();
    assert_eq!(std::fs::metadata(disk.path("reserve")).unwrap().len(), 12_000_000);
    for i in 1..=1000 {
        text(&mut s, &format!("SEGRETO {i} {}", "lorem ipsum ".repeat(300)), i);
    }
    let large = add(&mut s, uti::PNG, &b"SEGRETO grande".repeat(1_800_000), "Safari", 2000);
    let pinned = text(&mut s, "fissato", 2001);
    s.set_pinned(pinned, true).unwrap();
    disk.fill();
    let (c, k) = clip(uti::TEXT, "una copia ".repeat(1000).as_bytes(), "Note");
    let refused = |s: &mut Store| s.insert(&c, k, None, 3000).is_err();
    // The log may have a little room of its own.
    assert!((0..5000).any(|_| refused(&mut s)), "the disk is full");
    assert!(disk.path("reserve").exists(), "copies do not use the reserve");
    drop(s);
    // Closing has left some space, and somebody else takes it.
    disk.fill();

    let mut s = Store::open(&path).expect("it opens");
    assert!(!disk.path("reserve").exists());
    assert!(refused(&mut s), "what is left is for erasing");
    s.delete(large).expect("the largest one goes");
    let before = std::fs::metadata(&path).unwrap().len();
    s.clear().expect("and all the others");
    assert_eq!(ids(&s, ""), [pinned]);
    let after = std::fs::metadata(&path).unwrap().len();
    assert!(after < 300_000 && before > 4_000_000, "{before} {after}");
    assert!(!trace(&disk.0.0.join("disk"), "SEGRETO"));
    assert!(!refused(&mut s), "and copies are saved again");
    std::fs::remove_file(disk.path("others")).unwrap();
    s.enforce(&Retention::default(), 2).unwrap();
    assert!(disk.path("reserve").exists());
}

/// A folder as the app leaves it, to be removed with `keep`. Returns what is left.
fn removed(name: &str, keep: Keep) -> (TempDir, Vec<String>) {
    let dir = TempDir::new(name);
    let mut s = Store::open(&dir.0.join("history.sqlite")).unwrap();
    s.save_settings(&Settings { max_mb: 5, ..Default::default() }).unwrap();
    let id = text(&mut s, "SEGRETO", 1);
    s.set_pinned(id, true).unwrap();
    std::fs::write(dir.0.join("history.damaged-42.sqlite"), "SEGRETO").unwrap();
    for name in ["settings.json", "reserve", "lock"] {
        std::fs::write(dir.0.join(name), "{}").unwrap();
    }
    std::fs::create_dir_all(dir.0.join("Drag/1")).unwrap();
    std::fs::write(dir.0.join("Drag/1/a.png"), "SEGRETO").unwrap();
    s.remove(&dir.0, keep).unwrap();
    let left = names(&dir.0);
    (dir, left)
}

#[test]
fn removing_the_app_leaves_nothing() {
    let (dir, _) = removed("remove-all", Keep::default());
    assert!(!dir.0.exists());
}

#[test]
fn removing_the_app_can_keep_only_the_settings() {
    let (dir, left) = removed("remove-history", Keep { settings: true, history: false });
    assert_eq!(left, ["history.sqlite"]);
    let path = dir.0.join("history.sqlite");
    assert!(!std::fs::read(&path).unwrap().windows(7).any(|w| w == b"SEGRETO"));
    let s = Store::open(&path).unwrap();
    assert!(ids(&s, "").is_empty());
    assert_eq!(s.settings().unwrap().max_mb, 5);
}

#[test]
fn removing_the_app_can_keep_the_history() {
    let (dir, left) = removed("remove-settings", Keep { settings: false, history: true });
    assert_eq!(left, ["Drag", "history.damaged-42.sqlite", "history.sqlite"]);
    let s = Store::open(&dir.0.join("history.sqlite")).unwrap();
    assert_eq!(ids(&s, "segreto").len(), 1);
    assert_eq!(s.settings().unwrap(), Settings::default());

    let (dir, _) = removed("remove-nothing", Keep { settings: true, history: true });
    let s = Store::open(&dir.0.join("history.sqlite")).unwrap();
    assert_eq!((ids(&s, "").len(), s.settings().unwrap().max_mb), (1, 5));
}

#[test]
fn ten_thousand_clips_stay_fast() {
    let mut s = Store::in_memory().unwrap();
    for i in 0..10_000 {
        text(&mut s, &format!("riga {i} {}", "lorem ipsum dolor sit amet ".repeat(20)), i);
    }
    let t = std::time::Instant::now();
    assert_eq!(ids(&s, "").len(), 10_000);
    assert_eq!(ids(&s, "riga 9999 amet").len(), 1);
    let ms = t.elapsed().as_millis();
    // Generous: debug builds on a busy CI machine.
    assert!(ms < 1_500, "{ms} ms");
}

#[test]
fn a_copy_stored_late_does_not_move_a_clip_back() {
    let mut s = Store::in_memory().unwrap();
    let (one, two) = (clip(uti::TEXT, b"uno", "A"), clip(uti::TEXT, b"due", "A"));
    s.insert(&one.0, one.1, None, 10_000).unwrap();
    s.insert(&two.0, two.1, None, 9_000).unwrap();
    s.insert_late(&one.0, one.1, None, 8_000, &[1]).unwrap();
    let ids = |s: &Store| s.rows(&Query::default(), None).unwrap().iter().map(|r| r.id).collect::<Vec<_>>();
    assert_eq!(ids(&s), [1, 2]);
    // A clock that was years ahead and has been put right.
    s.insert(&one.0, one.1, None, 100_000_000).unwrap();
    s.insert(&one.0, one.1, None, 11_000).unwrap();
    assert_eq!(s.clip(1).unwrap().unwrap().last_at, 11_000);
}

#[test]
fn an_older_copy_stored_late_is_only_counted() {
    let mut s = Store::in_memory().unwrap();
    let (mut rich, kind) = clip(uti::TEXT, b"uno", "Nuova");
    rich.reps.push(Representation { item: 0, uti: uti::HTML.into(), data: b"<b>uno</b>".into() });
    rich.source_url = Some("https://example.com/nuova".into());
    let id = s.insert(&rich, kind, None, 71_001).unwrap().id;
    let bytes = s.clip(id).unwrap().unwrap().bytes;
    let (mut plain, kind) = clip(uti::TEXT, b"uno", "Vecchia");
    plain.source_url = Some("https://example.com/vecchia".into());
    // However long it took to read.
    assert_eq!(s.insert_late(&plain, kind, None, 11_000, &[id]).unwrap(), Inserted { id, new: false });
    let c = s.clip(id).unwrap().unwrap();
    assert_eq!((c.last_at, c.copies, c.bytes), (71_001, 2, bytes));
    assert_eq!((c.app_name.as_deref(), c.source_url), (Some("Nuova"), rich.source_url.clone()));
    assert_eq!(s.representations(id).unwrap(), rich.reps);
    // A newer one says it all again, also if the clock was put right by a second.
    s.insert(&plain, kind, None, 70_000).unwrap();
    assert_eq!(s.clip(id).unwrap().unwrap().app_name.as_deref(), Some("Vecchia"));
    assert!(!s.is_formatted(id).unwrap());
}

#[test]
fn a_written_text_is_pinned_once() {
    let mut s = Store::in_memory().unwrap();
    let written = |t: &str| {
        let reps = vec![Representation { item: 0, uti: uti::TEXT.into(), data: t.into() }];
        Capture { reps, app_id: None, app_name: None, source_url: None }.normalize().unwrap()
    };
    let old = text(&mut s, "copiato", 1);
    let first = text(&mut s, "primo", 2);
    s.set_pinned(first, true).unwrap();
    let (c, k) = written("Buongiorno,\nin allegato");
    let new = s.insert_pinned(&c, k, " Risposta\n", 3).unwrap();
    assert!(new.new);
    // After the others, and found by its name and by its words.
    assert_eq!(ids(&s, ""), [first, new.id, old]);
    assert_eq!((ids(&s, "risposta"), ids(&s, "allegato")), (vec![new.id], vec![new.id]));
    let clip = s.clip(new.id).unwrap().unwrap();
    assert_eq!((clip.name.as_deref(), clip.app_name, clip.copies, clip.last_at), (Some("Risposta"), None, 1, 3));
    assert_eq!(s.text(new.id, 100).unwrap().unwrap(), "Buongiorno,\nin allegato");
    // The one that is there gets the pin, and stays as it was.
    let (c, k) = written("copiato");
    assert_eq!(s.insert_pinned(&c, k, "", 4).unwrap().id, old);
    let clip = s.clip(old).unwrap().unwrap();
    assert_eq!((clip.pinned, clip.name, clip.copies, clip.last_at), (true, None, 1, 1));
    assert_eq!(clip.app_name.as_deref(), Some("Safari"));
    s.insert_pinned(&c, k, "Mio", 5).unwrap();
    // Without a name the one it had stays, and so does its place.
    s.insert_pinned(&c, k, " ", 6).unwrap();
    assert_eq!(s.clip(old).unwrap().unwrap().name.as_deref(), Some("Mio"));
    assert_eq!(ids(&s, ""), [first, new.id, old]);
}

#[test]
fn a_written_text_is_not_the_code_of_a_format() {
    let mut s = Store::in_memory().unwrap();
    let code = "<b>uno</b>";
    let html = add(&mut s, uti::HTML, code.as_bytes(), "Safari", 1);
    let (c, k) = clip(uti::TEXT, code.as_bytes(), "Notes");
    let new = s.insert_pinned(&c, k, "Mio", 2).unwrap();
    assert!(new.new && new.id != html);
    assert_eq!(s.text(new.id, 100).unwrap().as_deref(), Some(code));
    let other = s.clip(html).unwrap().unwrap();
    assert_eq!((other.pinned, other.name, s.is_formatted(html).unwrap()), (false, None, true));
    // Found again, also once the other one has gone.
    assert_eq!(s.insert_pinned(&c, k, "", 3).unwrap().id, new.id);
    s.delete(html).unwrap();
    assert_eq!(s.insert_pinned(&c, k, "", 4).unwrap().id, new.id);
    assert_eq!(ids(&s, ""), [new.id]);
}

#[test]
fn changing_a_text_leaves_a_format_with_that_code() {
    let mut s = Store::in_memory().unwrap();
    let code = "<b>uno</b>";
    let html = add(&mut s, uti::HTML, code.as_bytes(), "Safari", 1);
    let old = text(&mut s, "altro", 2);
    let (c, k) = clip(uti::TEXT, code.as_bytes(), "Notes");
    assert!(s.rewrite(old, &c, k).unwrap());
    assert_eq!(ids(&s, ""), [old, html]);
    assert_eq!((s.text(old, 100).unwrap().as_deref(), s.is_formatted(html).unwrap()), (Some(code), true));
    // A third one with the same text takes the place of the first only.
    let third = text(&mut s, "terzo", 3);
    assert!(s.rewrite(third, &c, k).unwrap());
    assert_eq!(ids(&s, ""), [third, html]);
}

#[test]
fn a_text_written_while_clearing_is_a_new_one() {
    let mut s = Store::in_memory().unwrap();
    let old = text(&mut s, "firma", 1);
    text(&mut s, "altro", 2);
    s.start_clearing().unwrap();
    let (c, k) = clip(uti::TEXT, b"firma", "Notes");
    let new = s.insert_pinned(&c, k, "Mia", 3).unwrap();
    assert!(new.new && new.id != old);
    while s.clear_some().unwrap() {}
    assert_eq!(ids(&s, ""), [new.id]);
    assert_eq!(s.clip(new.id).unwrap().unwrap().name.as_deref(), Some("Mia"));
}

#[test]
fn a_recovery_keeps_a_written_text_like_the_code_of_a_format() {
    let dir = TempDir::new("rescue-written");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    let html = add(&mut s, uti::HTML, b"<b>uno</b>", "Safari", 1);
    let (c, k) = clip(uti::TEXT, b"<b>uno</b>", "Notes");
    let new = s.insert_pinned(&c, k, "Mio", 2).unwrap().id;
    drop(s);
    let (s, found) = Store::recover(&path, 1_000, None).unwrap();
    assert_eq!((ids(&s, ""), found.clips), (vec![new, html], 2));
    assert_eq!(s.clip(new).unwrap().unwrap().name.as_deref(), Some("Mio"));
}

#[test]
fn contents_are_compared_also_without_the_rest_of_the_clip() {
    let dir = TempDir::new("rescue-noise");
    let good = dir.0.join("good.sqlite");
    filled(&good);
    let path = dir.0.join("history.sqlite");
    // Every clip has lost its row, and one of them has noise in its text.
    for (id, of) in [(126, "text"), (3, "short text"), (110, "image")] {
        std::fs::copy(&good, &path).unwrap();
        let spoil = "UPDATE reps SET data = CAST(substr(data, 1, 2) || 'x' || substr(data, 4) AS BLOB) WHERE clip = ?1";
        Connection::open(&path).unwrap().execute(spoil, [id]).unwrap();
        ruin(&path, [root(&path, "clips")]);
        let (s, found) = Store::recover(&path, 1_000_000, None).unwrap();
        assert!(found.kept.is_some() && found.clips == 299 && s.clip(id).unwrap().is_none(), "{of}");
    }
}

#[test]
fn the_address_of_a_file_is_compared_too() {
    let dir = TempDir::new("rescue-address");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    let [good, wrong] = ["one", "two"].map(|name| {
        let address = format!("file:///tmp/{name}.txt");
        add(&mut s, uti::FILE_URL, address.as_bytes(), "Finder", 1)
    });
    drop(s);
    let other = "UPDATE reps SET data = CAST('file:///tmp/six.txt' AS BLOB) WHERE clip = ?1";
    assert_eq!(Connection::open(&path).unwrap().execute(other, [wrong]), Ok(1));
    ruin(&path, [root(&path, "clips")]);
    let (s, found) = Store::recover(&path, 1_000_000, None).unwrap();
    assert_eq!(found.clips, 1);
    assert!(s.clip(good).unwrap().is_some() && s.clip(wrong).unwrap().is_none());
}

#[test]
fn half_an_index_of_fingerprints_is_better_than_none() {
    let dir = TempDir::new("rescue-prints");
    let path = dir.0.join("history.sqlite");
    filled(&path);
    // The leaves of the index, in its order: one in the middle is lost.
    let db = Connection::open(&path).unwrap();
    let sql =
        "SELECT pageno - 1 FROM dbstat WHERE name = 'sqlite_autoindex_clips_1' AND pagetype = 'leaf' ORDER BY path";
    let leaves: Vec<i64> = db.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    assert!(leaves.len() >= 3, "{leaves:?}");
    let prints = "SELECT id FROM clips ORDER BY fingerprint";
    let order: Vec<i64> =
        db.prepare(prints).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    // Texts at both ends of the index, with a letter changed.
    let text = |id: &&i64| *id % 5 != 0;
    let ends = [*order.iter().find(text).unwrap(), *order.iter().rfind(text).unwrap()];
    for id in ends {
        db.execute("UPDATE reps SET data = CAST('X' || substr(data, 2) AS BLOB) WHERE clip = ?1", [id]).unwrap();
    }
    drop(db);
    ruin(&path, [root(&path, "clips"), leaves[1] as u64]);
    let (s, found) = Store::recover(&path, 1_000_000, None).unwrap();
    assert_eq!(found.clips, 298);
    assert!(ends.iter().all(|id| s.clip(*id).unwrap().is_none()));
}

#[test]
fn a_written_text_and_the_format_with_that_code_are_both_recovered() {
    let dir = TempDir::new("rescue-both");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    let code = "<b>ciao</b>";
    let format = add(&mut s, uti::HTML, code.as_bytes(), "Safari", 1);
    let (c, k) = clip(uti::TEXT, code.as_bytes(), "Safari");
    let written = s.insert_pinned(&c, k, "", 2).unwrap().id;
    drop(s);
    assert_ne!(format, written);
    ruin(&path, [root(&path, "clips")]);
    let (s, found) = Store::recover(&path, 1_000_000, None).unwrap();
    assert_eq!(found.clips, 2);
    assert_eq!(s.representations(format).unwrap()[0].uti, uti::HTML);
    assert_eq!(s.representations(written).unwrap()[0].uti, uti::TEXT);
}

#[test]
fn a_format_that_is_left_alone_is_recovered() {
    let dir = TempDir::new("rescue-format");
    let path = dir.0.join("history.sqlite");
    filled(&path);
    // The fingerprint is still there, and is that of the text.
    let lost = "DELETE FROM reps WHERE clip = 126 AND uti = 'public.utf8-plain-text'";
    assert_eq!(Connection::open(&path).unwrap().execute(lost, []), Ok(1));
    ruin(&path, [root(&path, "clips")]);
    let (s, found) = Store::recover(&path, 1_000_000, None).unwrap();
    let reps = s.representations(126).unwrap();
    assert_eq!((found.clips, reps.len()), (300, 1));
    assert_eq!(reps[0].data, contents(126)[1].1);
}

#[test]
fn several_things_without_the_rest_of_the_clip_are_recovered_as_they_are() {
    let dir = TempDir::new("rescue-several");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    let reps = ["one", "two"].iter().zip(0..);
    let reps = reps.map(|(t, item)| Representation { item, uti: uti::TEXT.into(), data: t.as_bytes().to_vec() });
    let (c, k) = Capture { reps: reps.collect(), ..Default::default() }.normalize().unwrap();
    let id = s.insert(&c, k, None, 1).unwrap().id;
    drop(s);
    // Up to 0.2.0 only the first of them was in the fingerprint.
    let (first, _) = clip(uti::TEXT, b"one", "Safari");
    let old = "UPDATE clips SET fingerprint = ?1";
    assert_eq!(Connection::open(&path).unwrap().execute(old, [first.fingerprint(k)]), Ok(1));
    ruin(&path, [root(&path, "clips")]);
    let (mut s, _) = Store::recover(&path, 9, None).unwrap();
    assert_eq!(s.representations(id).unwrap(), c.reps);
    // It has the fingerprint of both now: the first one copied by itself is another clip.
    assert!(s.insert(&first, k, None, 10).unwrap().new);
    assert_eq!(s.representations(id).unwrap(), c.reps);
}

#[test]
fn a_hidden_text_that_is_written_by_hand_is_an_ordinary_one() {
    let mut s = Store::in_memory().unwrap();
    let key = "ghp_0123456789abcdefghijABCDEFGHIJ012345";
    let (c, k) = clip(uti::TEXT, key.as_bytes(), "Terminal");
    let secret = copylatch_core::secrets::find(key).expect("a key");
    let hidden = s.insert_hidden(&c, k, &secret, 1, 1, &[]).unwrap().id;
    assert!(s.is_hidden(hidden).unwrap());
    let new = s.insert_pinned(&c, k, "Mia", 2).unwrap().id;
    assert_eq!((ids(&s, ""), s.is_hidden(new).unwrap()), (vec![new], false));
    assert_eq!(s.text(new, 100).unwrap().as_deref(), Some(key));
}

/// Pictures copied together, one in each item.
fn together(all: &[&[u8]]) -> Capture {
    let rep =
        |(item, data): (usize, &&[u8])| Representation { item: item as u32, uti: uti::PNG.into(), data: data.to_vec() };
    Capture { reps: all.iter().enumerate().map(rep).collect(), ..Default::default() }
}

fn put(s: &mut Store, c: &Capture, at: i64) -> i64 {
    s.insert(c, Kind::Image, None, at).unwrap().id
}

/// What comes out a piece of ten bytes at a time, and how many there were.
fn in_pieces(s: &Store, id: i64) -> Option<(Vec<u8>, usize)> {
    let copies = s.clip(id).unwrap()?.copies;
    let mut read = Pieces::default();
    for n in 1.. {
        if s.read_image(id, copies, &mut read, 10).unwrap()? {
            return Some((read.data, n));
        }
    }
    None
}

#[test]
fn a_picture_read_in_pieces_is_whole() {
    let mut s = Store::in_memory().unwrap();
    for (length, pieces) in [(1, 1), (10, 1), (11, 2), (20, 2), (25, 3)] {
        let data: Vec<u8> = (0..length).map(|i| i as u8 + length as u8).collect();
        let id = put(&mut s, &together(&[&data]), length);
        assert_eq!(in_pieces(&s, id), Some((data, pieces)));
    }
    let large: Vec<u8> = (0..1_000_000u32).flat_map(u32::to_le_bytes).collect();
    let id = put(&mut s, &together(&[b"the first", &large]), 100);
    assert_eq!(in_pieces(&s, id).unwrap().0, b"the first");
    let id = put(&mut s, &together(&[&large]), 101);
    let mut read = Pieces::default();
    while s.read_image(id, 1, &mut read, 700_000).unwrap() == Some(false) {}
    assert!(read.data == large);
    let words = text(&mut s, "only words", 102);
    assert_eq!((in_pieces(&s, words), in_pieces(&s, 9999)), (None, None));
}

#[test]
fn a_picture_that_changes_halfway_is_given_up() {
    let bytes: Vec<u8> = (0..60).collect();
    // The same bytes, and so the same clip, but the first picture ends somewhere else.
    let split = |at: usize| together(&[&bytes[..at], &bytes[at..]]);
    for (before, after) in [(40, 5), (40, 30), (30, 40), (15, 55)] {
        let mut s = Store::in_memory().unwrap();
        let id = put(&mut s, &split(before), 1);
        let mut read = Pieces::default();
        assert_eq!(s.read_image(id, 1, &mut read, 10).unwrap(), Some(false));
        assert_eq!(put(&mut s, &split(after), 2), id);
        assert_eq!(s.read_image(id, 1, &mut read, 10).unwrap(), None, "{before} then {after}");
        assert_eq!(in_pieces(&s, id).unwrap().0, bytes[..after]);
    }
    // Copied again just as it was: only whoever asks can know that it is the same.
    let mut s = Store::in_memory().unwrap();
    let id = put(&mut s, &split(15), 1);
    let mut read = Pieces::default();
    assert_eq!(s.read_image(id, 1, &mut read, 10).unwrap(), Some(false));
    assert_eq!(put(&mut s, &split(15), 2), id);
    assert_eq!(s.read_image(id, 1, &mut read, 10).unwrap(), None);
    // A pin or a name change nothing.
    let mut read = Pieces::default();
    assert_eq!(s.read_image(id, 2, &mut read, 10).unwrap(), Some(false));
    s.set_pinned(id, true).unwrap();
    assert_eq!(s.read_image(id, 2, &mut read, 10).unwrap(), Some(true));
    assert_eq!(read.data, bytes[..15]);
}

#[test]
fn a_picture_that_goes_halfway_is_given_up() {
    let dir = TempDir::new("in-pieces");
    let mut s = Store::open(&dir.0.join("history.sqlite")).unwrap();
    let [gone, pinned] = [1u8, 2].map(|n| put(&mut s, &together(&[&[n; 25]]), n.into()));
    s.set_pinned(pinned, true).unwrap();
    let (mut a, mut b) = (Pieces::default(), Pieces::default());
    assert_eq!(s.read_image(gone, 1, &mut a, 10).unwrap(), Some(false));
    assert_eq!(s.read_image(pinned, 1, &mut b, 10).unwrap(), Some(false));
    s.start_clearing().unwrap();
    // Nothing is erased yet, and for whoever looks it is already gone.
    assert!(s.clip(gone).unwrap().is_none());
    assert_eq!(s.read_image(gone, 1, &mut a, 10).unwrap(), None);
    assert_eq!(s.read_image(pinned, 1, &mut b, 100).unwrap(), Some(true));
    assert_eq!(b.data, [2; 25]);
}

#[test]
fn two_pictures_are_never_read_as_one() {
    let dir = TempDir::new("in-pieces-of-two");
    let file = dir.0.join("history.sqlite");
    let mut s = Store::open(&file).unwrap();
    let id = put(&mut s, &together(&[&[1; 25]]), 1);
    // Spoiled, it has another picture, as long as its own.
    let data = vec![2u8; 25];
    Connection::open(&file).unwrap().execute("UPDATE reps SET data = ?1", [&data]).unwrap();
    let mut read = Pieces::default();
    assert_eq!(s.read_image(id, 1, &mut read, 10).unwrap(), Some(false));
    assert_eq!(put(&mut s, &together(&[&[1; 25]]), 2), id);
    assert_eq!(s.read_image(id, 1, &mut read, 10).unwrap(), None);
    assert_eq!(in_pieces(&s, id).unwrap().0, [1; 25]);
}
