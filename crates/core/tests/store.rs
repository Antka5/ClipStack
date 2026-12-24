use copylatch_core::{Capture, Kind, Query, Representation, Retention, Settings, Store, store::Thumbnail, uti};
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};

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
fn pins_stay_on_top_in_the_order_they_were_pinned() {
    let mut s = Store::in_memory().unwrap();
    let v: Vec<i64> = (1..=4).map(|i| text(&mut s, &format!("t{i}"), i)).collect();
    s.set_pinned(v[2], true).unwrap();
    s.set_pinned(v[0], true).unwrap();
    s.set_pinned(v[2], true).unwrap();
    assert_eq!(ids(&s, ""), [v[2], v[0], v[3], v[1]]);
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
fn a_history_of_version_1_gets_the_text_of_images_and_loses_nothing() {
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
        // And an image.
        db.execute_batch(
            "INSERT INTO clips(kind, title, fingerprint, first_at, last_at, bytes) VALUES(2, '', x'00', 3, 3, 3);
             INSERT INTO search VALUES(3, 'https://example.com/'); INSERT INTO reps VALUES(3,0,0,'public.png',x'696d67');",
        )
        .unwrap();
    }
    assert_eq!(version(&path), 1);
    {
        let (mut s, aside) = Store::open_or_recover(&path, 9).unwrap();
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
    assert_eq!(version(&path), 2);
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
fn an_upgrade_that_fails_changes_nothing() {
    let dir = TempDir::new("half-upgrade");
    let path = dir.0.join("history.sqlite");
    {
        let db = Connection::open(&path).unwrap();
        db.execute_batch(VERSION_1).unwrap();
        fill_version_1(&db, |t| t.into());
        // In the way of the new table.
        db.execute_batch("CREATE TABLE texts(other TEXT)").unwrap();
    }
    // Nor is the file taken for a damaged one.
    assert!(Store::open_or_recover(&path, 9).is_err());
    assert_eq!(version(&path), 1);
    Connection::open(&path).unwrap().execute_batch("DROP TABLE texts").unwrap();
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
