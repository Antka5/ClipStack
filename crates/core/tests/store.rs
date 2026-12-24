use copylatch_core::{Capture, Kind, Query, Representation, Retention, Settings, Store, store::Thumbnail, uti};
use std::path::PathBuf;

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
fn a_picture_is_found_by_its_text() {
    let mut s = Store::in_memory().unwrap();
    let mut picture = |name: &str, side: u32, at: i64| {
        let mut data = b"\x89PNG".to_vec();
        data.extend(name.as_bytes());
        let (c, k) = clip(uti::PNG, &data, "Preview");
        s.insert(&c, k, Some(&Thumbnail { png: b"small".into(), width: 400, height: side }), at).unwrap().id
    };
    let (old, new) = (picture("vecchia", 300, 1), picture("nuova", 300, 2));
    picture("riga", 2, 3);
    let words = text(&mut s, "una fattura", 4);
    assert_eq!(s.unread_picture(&[]).unwrap(), Some(new));
    assert_eq!(s.unread_picture(&[new]).unwrap(), Some(old));
    s.keep_picture_text(new, "Fattura n° 12\nTotale: 40 €\nCittà di Torino").unwrap();
    // Upper case, accents and lines do not count, and the app still does.
    for q in ["fattura", "totale fattura", "citta", "fattura app:preview", "fattura type:image"] {
        assert!(ids(&s, q).contains(&new), "{q}");
    }
    assert_eq!(ids(&s, "fattura"), [words, new]);
    assert_eq!(ids(&s, "fattura domani"), [0; 0]);
    assert_eq!(s.picture_text(new).unwrap().unwrap().lines().next(), Some("Fattura n° 12"));

    // One without words is not looked at again, one that is gone does not come back.
    s.keep_picture_text(old, "").unwrap();
    assert_eq!((s.unread_picture(&[]).unwrap(), s.picture_text(old).unwrap()), (None, None));
    s.delete(old).unwrap();
    s.keep_picture_text(old, "tardi").unwrap();
    assert_eq!((ids(&s, "tardi"), s.picture_text(old).unwrap()), (vec![], None));

    s.forget_picture_texts().unwrap();
    assert_eq!((ids(&s, "fattura"), s.unread_picture(&[]).unwrap()), (vec![words], Some(new)));
}

#[test]
fn another_process_can_look_at_the_pictures() {
    let dir = TempDir::new("pictures");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    let id = add(&mut s, uti::PNG, b"\x89PNGuno", "Preview", 1);
    let words = text(&mut s, "niente", 2);
    assert_eq!(Store::pictures(&path, id).unwrap(), [b"\x89PNGuno"]);
    assert!(Store::pictures(&path, words).unwrap().is_empty());
    // The history is free for the app right after, also to give space back.
    s.delete(id).unwrap();
    assert!(Store::pictures(&path, id).unwrap().is_empty());
    assert!(Store::pictures(&dir.0.join("nowhere.sqlite"), id).is_err());
}

#[test]
fn the_history_of_an_older_version_learns_to_keep_the_texts() {
    let dir = TempDir::new("older");
    let path = dir.0.join("history.sqlite");
    let mut s = Store::open(&path).unwrap();
    let id = add(&mut s, uti::PNG, b"\x89PNGuno", "Preview", 1);
    drop(s);
    rusqlite::Connection::open(&path).unwrap().execute_batch("DROP TABLE picture_texts").unwrap();
    let s = Store::open(&path).unwrap();
    s.keep_picture_text(id, "Ciao").unwrap();
    assert_eq!(ids(&s, "ciao"), [id]);
    // Which can delete a clip with a text without knowing about it.
    let old = rusqlite::Connection::open(&path).unwrap();
    old.execute_batch("PRAGMA foreign_keys = ON; DELETE FROM clips").unwrap();
    assert_eq!(s.picture_text(id).unwrap(), None);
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

#[test]
fn a_damaged_file_is_set_aside() {
    let dir = TempDir::new("damaged");
    let path = dir.0.join("history.sqlite");
    let junk = b"questo non e' un database, ma va conservato lo stesso".repeat(50);
    std::fs::write(&path, &junk).unwrap();
    let (mut s, aside) = Store::open_or_recover(&path, 42).unwrap();
    assert_eq!(std::fs::read(aside.unwrap()).unwrap(), junk);
    text(&mut s, "si riparte", 1);
    drop(s);
    let (s, aside) = Store::open_or_recover(&path, 43).unwrap();
    assert!(aside.is_none());
    assert_eq!(ids(&s, "").len(), 1);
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
