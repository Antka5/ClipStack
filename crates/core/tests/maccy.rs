//! Histories of Maccy, made up here. Its real one is never opened.

use copylatch_core::maccy::{Closed, Found, Left, Maccy};
use copylatch_core::{Kind, Query, Settings, Store, uti};
use rusqlite::{Connection, params};
use std::path::PathBuf;

const DAY: i64 = 86_400_000;
const NOW: i64 = 1_790_000_000_000;
const FROM_2001: i64 = 978_307_200;
const MOST: usize = 1000;

struct Made {
    dir: PathBuf,
    db: Connection,
}

impl Drop for Made {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// What Maccy knows of a clip.
struct Item<'a> {
    app: &'a str,
    days_ago: i64,
    pin: Option<&'a str>,
    title: &'a str,
    parts: &'a [(&'a str, &'a [u8])],
}

const USUAL: Item = Item { app: "com.apple.Notes", days_ago: 1, pin: None, title: "", parts: &[] };

impl Made {
    fn new(name: &str) -> Made {
        // A name that an address would have to write in another way.
        let dir = std::env::temp_dir().join(format!("copylatch maccy? #{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = Connection::open(dir.join("Storage.sqlite")).unwrap();
        db.execute_batch(include_str!("maccy.sql")).unwrap();
        Made { dir, db }
    }

    fn file(&self) -> PathBuf {
        self.dir.join("Storage.sqlite")
    }

    fn add(&self, i: Item) -> i64 {
        let last = (NOW - i.days_ago * DAY) as f64 / 1000.0 - FROM_2001 as f64;
        let sql = "INSERT INTO ZHISTORYITEM VALUES(NULL, 1, 1, 3, ?1 - 60, ?1, ?2, ?3, ?4)";
        self.db.execute(sql, params![last, i.app, i.pin, i.title]).unwrap();
        let id = self.db.last_insert_rowid();
        for (uti, data) in i.parts {
            let sql = "INSERT INTO ZHISTORYITEMCONTENT VALUES(NULL, 2, 1, ?1, ?2, ?3)";
            self.db.execute(sql, params![id, uti, data]).unwrap();
        }
        id
    }

    fn text(&self, text: &str, days_ago: i64) -> i64 {
        self.add(Item { title: text, days_ago, parts: &[(uti::TEXT, text.as_bytes())], ..USUAL })
    }

    fn pin(&self, text: &str, pin: &str, title: &str) -> i64 {
        self.add(Item { pin: Some(pin), title, days_ago: 400, parts: &[(uti::TEXT, text.as_bytes())], ..USUAL })
    }

    fn read_with(&self, s: &Settings) -> (Vec<Found>, Left) {
        let mut all = Vec::new();
        let picture = |d: &[u8]| d.starts_with(b"img");
        let left = Maccy::open(&self.file()).unwrap().read(s, NOW, MOST, picture, |f| {
            all.push(f);
            true
        });
        (all, left.unwrap())
    }

    fn read(&self) -> (Vec<Found>, Left) {
        self.read_with(&Settings::default())
    }
}

fn titles(all: &[Found]) -> Vec<String> {
    all.iter().map(|f| f.capture.title(f.kind)).collect()
}

fn stored(s: &Store) -> Vec<String> {
    s.rows(&Query::default(), None).unwrap().iter().map(|r| s.clip(r.id).unwrap().unwrap().title).collect()
}

#[test]
fn clips_keep_what_maccy_knew_of_them() {
    let m = Made::new("facts");
    m.text("old", 5);
    m.text("new", 2);
    m.add(Item { days_ago: -3, parts: &[(uti::TEXT, b"from tomorrow")], ..USUAL });
    let (all, left) = m.read();
    assert_eq!((titles(&all), left), (vec!["from tomorrow".into(), "new".into(), "old".into()], Left::default()));
    assert_eq!((all[0].first_at, all[0].last_at), (NOW, NOW));

    let mut s = Store::in_memory().unwrap();
    assert_eq!(s.import(&all, None).unwrap(), (3, 0));
    let id = s.rows(&Query::parse("old"), None).unwrap()[0].id;
    let c = s.clip(id).unwrap().unwrap();
    assert_eq!((c.first_at, c.last_at, c.copies), (NOW - 5 * DAY - 60_000, NOW - 5 * DAY, 3));
    assert_eq!((c.app_id.as_deref(), c.pinned, c.name), (Some("com.apple.Notes"), false, None));
}

#[test]
fn pins_come_first_with_their_order_and_the_names_given_by_hand() {
    let m = Made::new("pins");
    m.text("recent", 0);
    m.pin("XX00 0000", "c", "My IBAN");
    m.pin("  Kind\n\tregards", ";", "··Kind⏎⇥regards");
    m.pin("Hello there", "b", "Hello");
    m.pin(&"long ".repeat(100), "d", "long long long...long");
    // Not a pin at all.
    m.add(Item { pin: Some(""), title: "Other", parts: &[(uti::TEXT, b"last")], ..USUAL });
    let (all, _) = m.read();
    let names: Vec<_> = all.iter().map(|f| (f.pinned, f.name.as_deref())).collect();
    let expected = [(true, None), (true, Some("My IBAN")), (true, None), (true, None), (false, None), (false, None)];
    assert_eq!(names, expected);
    assert_eq!(titles(&all)[..2], ["Hello there", "XX00 0000"]);
    assert_eq!(titles(&all)[3..], ["Kind regards", "recent", "last"]);

    // After those that are here, and one that is here gets what it did not have.
    let mut s = Store::in_memory().unwrap();
    let c = &all[4];
    let mine = s.insert(&c.capture, c.kind, None, 1).unwrap().id;
    s.set_pinned(mine, true).unwrap();
    let c = &all[1];
    let iban = s.insert(&c.capture, c.kind, None, 2).unwrap().id;
    assert_eq!(s.import(&all, None).unwrap(), (4, 0));
    assert_eq!(stored(&s)[..3], ["recent", "Hello there", "XX00 0000"]);
    let c = s.clip(iban).unwrap().unwrap();
    assert_eq!((c.pinned, c.name.as_deref(), c.last_at, c.copies), (true, Some("My IBAN"), 2, 1));

    // Twice is the same as once, also for what was changed meanwhile.
    s.set_name(iban, "Mine").unwrap();
    let before = (stored(&s), s.clip(iban).unwrap());
    assert_eq!(s.import(&all, None).unwrap(), (0, 0));
    assert_eq!((stored(&s), s.clip(iban).unwrap()), before);
}

#[test]
fn several_things_copied_together_are_one_clip() {
    let m = Made::new("items");
    let files: [(&str, &[u8]); 2] = [(uti::FILE_URL, b"file:///tmp/a.pdf"), (uti::FILE_URL, b"file:///tmp/b.pdf")];
    m.add(Item { app: "com.apple.finder", parts: &files, ..USUAL });
    m.add(Item { days_ago: 2, parts: &[(uti::TIFF, b"img large"), (uti::PNG, b"img small")], ..USUAL });
    let icon: [(&str, &[u8]); 2] = [(uti::FILE_URL, b"file:///tmp/c.png"), (uti::TIFF, b"img icon")];
    m.add(Item { app: "com.apple.finder", days_ago: 3, parts: &icon, ..USUAL });
    m.add(Item { days_ago: 4, parts: &[(uti::HTML, b"<b>x</b>"), (uti::TEXT, b"x")], ..USUAL });
    let (all, _) = m.read();
    let made: Vec<_> =
        all.iter().map(|f| (f.kind, f.capture.reps.iter().map(|r| r.item).collect::<Vec<_>>())).collect();
    let expected = [(Kind::File, vec![0, 1]), (Kind::Image, vec![0]), (Kind::File, vec![0]), (Kind::Text, vec![0, 0])];
    assert_eq!(made, expected);
    assert_eq!(all[1].capture.reps[0].data, b"img small");
}

#[test]
fn what_would_not_be_kept_stays_in_maccy_and_is_counted() {
    let m = Made::new("left");
    let text: (&str, &[u8]) = (uti::TEXT, b"secret");
    m.add(Item { pin: Some("b"), parts: &[text, ("org.nspasteboard.ConcealedType", b"")], ..USUAL });
    let page = b"chrome-extension://nngceckbapebfimnlniiiahkandclblb/popup";
    m.add(Item { parts: &[text, (uti::CHROMIUM_SOURCE, page)], ..USUAL });
    m.add(Item { app: "com.bitwarden.desktop", parts: &[text], ..USUAL });
    m.add(Item { parts: &[("com.example.private", b"x")], ..USUAL });
    m.add(Item { parts: &[(uti::PNG, b"not a picture")], ..USUAL });
    m.add(Item { parts: &[(uti::TEXT, &[b'a'; MOST + 1])], ..USUAL });
    m.add(Item { days_ago: 91, parts: &[(uti::PNG, b"img")], ..USUAL });
    m.add(Item { days_ago: 91, pin: Some("c"), parts: &[(uti::PNG, b"img pinned")], ..USUAL });
    m.text("old", 1000);
    let (all, left) = m.read();
    assert_eq!(all.iter().map(|f| f.kind).collect::<Vec<_>>(), [Kind::Image, Kind::Text]);
    assert_eq!(left, Left { private: 2, unwanted: 5 });

    let s = Settings { save_images: false, text_days: 365, ..Settings::default() };
    let (all, left) = m.read_with(&s);
    assert_eq!((all.len(), left), (0, Left { private: 2, unwanted: 7 }));
}

#[test]
fn clips_already_here_never_leave_their_place() {
    let m = Made::new("room");
    m.pin(&"p".repeat(500), "b", "");
    for i in 0..4 {
        m.text(&format!("{i}").repeat(300), i);
    }
    m.text("small", 9);
    let (all, _) = m.read();
    let mut s = Store::in_memory().unwrap();
    let c = &all[5];
    let mut mine = c.capture.clone();
    mine.reps[0].data = vec![b'm'; 300];
    let id = s.insert(&mine, c.kind, None, 1).unwrap().id;
    // The pin takes no room, two of the others fit, and then the small one.
    assert_eq!(s.import(&all, Some(1000)).unwrap(), (4, 2));
    let limits = copylatch_core::Retention { max_bytes: Some(1000), ..Default::default() };
    assert_eq!(s.enforce(&limits, NOW).unwrap(), 0);
    assert!(s.clip(id).unwrap().is_some());
}

#[test]
fn a_cleared_clip_can_come_back() {
    let m = Made::new("cleared");
    m.text("again", 3);
    let (all, _) = m.read();
    let mut s = Store::in_memory().unwrap();
    s.import(&all, None).unwrap();
    s.start_clearing().unwrap();
    assert_eq!(s.import(&all, None).unwrap(), (1, 0));
    while s.clear_some().unwrap() {}
    assert_eq!(stored(&s), ["again"]);
}

#[test]
fn it_stops_when_nobody_wants_more() {
    let m = Made::new("stop");
    (0..5).for_each(|i| _ = m.text(&format!("{i}"), i));
    let mut count = 0;
    let more = |_| {
        count += 1;
        count < 2
    };
    Maccy::open(&m.file()).unwrap().read(&Settings::default(), NOW, MOST, |_| true, more).unwrap();
    assert_eq!(count, 2);
}

#[test]
fn a_history_in_use_is_read_and_left_as_it_is() {
    let m = Made::new("in-use");
    // Only in the log until now, and with something else being written.
    m.text("in the log", 1);
    m.db.execute_batch("BEGIN IMMEDIATE; DELETE FROM ZHISTORYITEM;").unwrap();
    assert_eq!(titles(&m.read().0), ["in the log"]);
    m.db.execute_batch("ROLLBACK").unwrap();
    assert!(Maccy::open(&m.file()).unwrap().bytes() > 0);

    // Closed, and copied without its log.
    m.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
    let alone = m.dir.join("alone");
    std::fs::create_dir(&alone).unwrap();
    let copy = alone.join("a b?#.sqlite");
    std::fs::copy(m.file(), &copy).unwrap();
    let before = std::fs::read(&copy).unwrap();
    let mut all = Vec::new();
    let more = |f| {
        all.push(f);
        true
    };
    Maccy::open(&copy).unwrap().read(&Settings::default(), NOW, MOST, |_| true, more).unwrap();
    assert_eq!(titles(&all), ["in the log"]);
    assert_eq!(std::fs::read(&copy).unwrap(), before);
    assert_eq!(std::fs::read_dir(&alone).unwrap().count(), 1);
}

#[test]
fn a_file_that_is_something_else_is_refused_at_once() {
    let m = Made::new("other");
    let open = |file: &PathBuf| Maccy::open(file).err();
    assert_eq!(open(&m.dir.join("none.sqlite")), Some(Closed::Missing));
    let other = m.dir.join("other.sqlite");
    std::fs::write(&other, "a text that is not a history".repeat(100)).unwrap();
    assert_eq!(open(&other), Some(Closed::Unknown));
    m.db.execute_batch("ALTER TABLE ZHISTORYITEM RENAME COLUMN ZPIN TO ZPINNED").unwrap();
    assert_eq!(open(&m.file()), Some(Closed::Unknown));
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&other, std::fs::Permissions::from_mode(0o000)).unwrap();
    assert_eq!(open(&other), Some(Closed::Refused));
}

#[test]
fn odd_values_do_no_harm() {
    let m = Made::new("odd");
    let id = m.text("fine", 1);
    m.db.execute_batch(
        "INSERT INTO ZHISTORYITEM VALUES(NULL, 1, 1, NULL, NULL, NULL, NULL, NULL, NULL);
         INSERT INTO ZHISTORYITEMCONTENT VALUES(NULL, 2, 1, last_insert_rowid(), 'public.utf8-plain-text', 'as a text');
         INSERT INTO ZHISTORYITEM VALUES(NULL, 1, 1, -5, 9e300, -9e300, x'ff', 7, x'fffe');
         INSERT INTO ZHISTORYITEMCONTENT VALUES(NULL, 2, 1, last_insert_rowid(), 'public.utf8-plain-text', x'c3');
         INSERT INTO ZHISTORYITEMCONTENT VALUES(NULL, 2, 1, last_insert_rowid(), NULL, NULL);",
    )
    .unwrap();
    assert!(id > 0);
    let (all, _) = m.read();
    assert!(titles(&all).contains(&"fine".into()) && titles(&all).contains(&"as a text".into()));
    assert!(all.iter().all(|f| (1..=NOW).contains(&f.last_at) && f.first_at <= f.last_at && f.copies >= 1));
    Store::in_memory().unwrap().import(&all, None).unwrap();
}
