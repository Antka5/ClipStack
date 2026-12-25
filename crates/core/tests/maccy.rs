//! Histories of Maccy, made up here. Its real one is never opened.

use copylatch_core::maccy::{Closed, Found, Left, Maccy, Next, Ready};
use copylatch_core::{Kind, Query, Settings, Store, uti};
use rusqlite::{Connection, params};
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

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
        read_file(&self.file(), s)
    }

    fn read(&self) -> (Vec<Found>, Left) {
        self.read_with(&Settings::default())
    }
}

fn read_file(file: &Path, s: &Settings) -> (Vec<Found>, Left) {
    let mut all = Vec::new();
    let picture = |d: &[u8]| d.starts_with(b"img");
    let left = Maccy::open(file).unwrap().read(s, NOW, MOST, picture, |next| {
        if let Next::Clip(f) = next {
            all.push(*f);
        }
        true
    });
    (all, left.unwrap())
}

fn import(s: &mut Store, all: &[Found], most: Option<u64>) -> (u64, u64) {
    s.import(&all.iter().cloned().map(Ready::from).collect::<Vec<_>>(), most).unwrap()
}

/// Names, sizes and dates of what is in a folder.
fn listing(dir: &Path) -> Vec<(String, u64, SystemTime)> {
    let files = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap());
    let mut all: Vec<_> = files
        .map(|f| (f.file_name().into_string().unwrap(), f.metadata().unwrap()))
        .map(|(name, m)| (name, m.len(), m.modified().unwrap()))
        .collect();
    all.sort();
    all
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
    assert_eq!(import(&mut s, &all, None), (3, 0));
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
    assert_eq!(import(&mut s, &all, None), (4, 0));
    assert_eq!(stored(&s)[..3], ["recent", "Hello there", "XX00 0000"]);
    let c = s.clip(iban).unwrap().unwrap();
    assert_eq!((c.pinned, c.name.as_deref(), c.last_at, c.copies), (true, Some("My IBAN"), 2, 1));

    // Twice is the same as once, also for what was changed meanwhile.
    s.set_name(iban, "Mine").unwrap();
    let before = (stored(&s), s.clip(iban).unwrap());
    assert_eq!(import(&mut s, &all, None), (0, 0));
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
    assert_eq!(import(&mut s, &all, Some(1000)), (4, 2));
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
    import(&mut s, &all, None);
    s.start_clearing().unwrap();
    assert_eq!(import(&mut s, &all, None), (1, 0));
    while s.clear_some().unwrap() {}
    assert_eq!(stored(&s), ["again"]);
}

#[test]
fn it_stops_when_nobody_wants_more() {
    let m = Made::new("stop");
    (0..5).for_each(|i| _ = m.text(&format!("{i}"), i));
    let mut count = 0;
    let more = |next| {
        count += i32::from(matches!(next, Next::Clip(_)));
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
    let before = (std::fs::read(&copy).unwrap(), listing(&alone));
    assert_eq!(titles(&read_file(&copy, &Settings::default()).0), ["in the log"]);
    assert_eq!((std::fs::read(&copy).unwrap(), listing(&alone)), before);
}

#[test]
fn nothing_is_written_in_the_folder_of_maccy() {
    let m = Made::new("untouched");
    m.text("in the file", 2);
    m.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
    m.text("in the log", 1);
    // As Maccy leaves it when it stops at once: nobody has it open.
    let copy = |name: &str, ends: &[&str]| {
        let dir = m.dir.join(name);
        std::fs::create_dir(&dir).unwrap();
        for end in ends {
            let file = format!("Storage.sqlite{end}");
            std::fs::copy(m.dir.join(&file), dir.join(&file)).unwrap();
        }
        dir
    };
    let file = |dir: &Path| dir.join("Storage.sqlite");
    let dir = copy("stopped", &["", "-wal", "-shm"]);
    let before = listing(&dir);
    assert_eq!(titles(&read_file(&file(&dir), &Settings::default()).0), ["in the log", "in the file"]);
    assert_eq!(listing(&dir), before);

    // The last copies cannot be read without writing there, and nobody is told half of it.
    let dir = copy("half", &["", "-wal"]);
    let before = listing(&dir);
    assert_eq!(Maccy::open(&file(&dir)).err(), Some(Closed::Refused));
    assert_eq!(listing(&dir), before);
    // With nothing in the log there is nothing to miss.
    std::fs::write(dir.join("Storage.sqlite-wal"), "").unwrap();
    let before = listing(&dir);
    assert_eq!(titles(&read_file(&file(&dir), &Settings::default()).0), ["in the file"]);
    assert_eq!(listing(&dir), before);
}

#[test]
fn a_history_that_another_app_has_open_is_read_and_left_as_it_is() {
    let m = Made::new("another");
    m.text("first", 2);
    let dir = m.dir.join("open");
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("Storage.sqlite");
    m.db.execute("VACUUM INTO ?1", [file.to_str().unwrap()]).unwrap();
    let mut other =
        Command::new("/usr/bin/sqlite3").arg(&file).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut to = other.stdin.take().unwrap();
    // One more in the log, and then it stays open.
    to.write_all(
        b"PRAGMA journal_mode = WAL;
        INSERT INTO ZHISTORYITEM SELECT 9, 1, 1, 1, ZFIRSTCOPIEDAT, ZLASTCOPIEDAT + 60, ZAPPLICATION, NULL, '' FROM ZHISTORYITEM;
        INSERT INTO ZHISTORYITEMCONTENT VALUES(9, 2, 1, 9, 'public.utf8-plain-text', CAST('second' AS BLOB));
        SELECT 'ready';\n",
    )
    .unwrap();
    let mut lines = BufReader::new(other.stdout.take().unwrap()).lines();
    assert!(lines.any(|l| l.unwrap() == "ready"));
    let before = listing(&dir);
    assert_eq!(before.len(), 3);
    assert_eq!(titles(&read_file(&file, &Settings::default()).0), ["second", "first"]);
    assert_eq!(listing(&dir), before);
    drop(to);
    assert!(other.wait().unwrap().success());
}

thread_local! {
    static MEANWHILE: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
}

#[test]
fn a_clip_is_read_as_it_was_at_one_moment() {
    let m = Made::new("moment");
    let parts: [(&str, &[u8]); 2] = [(uti::PNG, b"img one"), (uti::PNG, b"img two")];
    m.add(Item { pin: Some("b"), title: "Mine", parts: &parts, ..USUAL });
    let other = Connection::open(m.file()).unwrap();
    let change = "UPDATE ZHISTORYITEM SET ZPIN = NULL; UPDATE ZHISTORYITEMCONTENT SET ZVALUE = CAST('img key' AS BLOB)";
    MEANWHILE.set(Some(Box::new(move || other.execute_batch(change).unwrap())));
    // Called with a picture that has just been read, when there is more to read.
    let picture = |d: &[u8]| {
        if let Some(happens) = MEANWHILE.take() {
            happens();
        }
        d.starts_with(b"img")
    };
    let mut all = Vec::new();
    let give = |next| {
        if let Next::Clip(f) = next {
            // Whoever waits here does not keep Maccy from tidying up its file.
            let busy = |r: &rusqlite::Row| r.get::<_, i64>(0);
            assert_eq!(m.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], busy).unwrap(), 0);
            all.push(*f);
        }
        true
    };
    Maccy::open(&m.file()).unwrap().read(&Settings::default(), NOW, MOST, picture, give).unwrap();
    let data: Vec<_> = all[0].capture.reps.iter().map(|r| &r.data[..]).collect();
    assert_eq!((all[0].pinned, data), (true, vec![&b"img one"[..], b"img two"]));
}

#[test]
fn it_stops_if_maccy_opens_a_history_that_nobody_was_using() {
    let m = Made::new("opened");
    (0..3).for_each(|i| _ = m.text(&format!("{i}"), i));
    m.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
    // Also when it has already closed again, and its log is gone.
    for closes in [false, true] {
        let copy = m.dir.join(format!("copy-{closes}.sqlite"));
        std::fs::copy(m.file(), &copy).unwrap();
        let mut other = None;
        let mut count = 0;
        let give = |next| {
            if let Next::Clip(_) = next {
                count += 1;
                let db = Connection::open(&copy).unwrap();
                db.execute_batch("UPDATE ZHISTORYITEM SET ZPIN = 'b'").unwrap();
                other = Some(db).filter(|_| !closes);
            }
            true
        };
        let read = Maccy::open(&copy).unwrap().read(&Settings::default(), NOW, MOST, |_| true, give);
        assert!(read.is_err() && count == 1, "closes: {closes}");
        assert_eq!(copy.with_extension("sqlite-wal").exists(), !closes);
    }
}

#[test]
fn a_page_that_cannot_be_read_may_be_of_a_password_manager() {
    let m = Made::new("pages");
    let with = |page: &[u8]| m.add(Item { parts: &[(uti::TEXT, b"x"), (uti::CHROMIUM_SOURCE, page)], ..USUAL });
    with(b"https://example.com");
    with(b"");
    with(b"\xff");
    with(&vec![b'a'; uti::MAX_ADDRESS + 1]);
    for odd in ["NULL", "7"] {
        let id = with(b"-");
        let sql =
            format!("UPDATE ZHISTORYITEMCONTENT SET ZVALUE = {odd} WHERE ZITEM = {id} AND ZTYPE LIKE '%source-url'");
        assert_eq!(m.db.execute(&sql, []).unwrap(), 1);
    }
    let (all, left) = m.read();
    assert_eq!((all.len(), left), (1, Left { private: 5, unwanted: 0 }));
    assert_eq!(all[0].capture.source_url.as_deref(), Some("https://example.com"));
}

#[test]
fn a_large_clip_is_announced_before_it_is_read() {
    let m = Made::new("sizes");
    m.text(&"a".repeat(700), 1);
    m.text("small", 2);
    let mut told = Vec::new();
    let give = |next| {
        told.push(match next {
            Next::Soon(bytes) => (false, bytes),
            Next::Clip(f) => (true, f.bytes()),
        });
        true
    };
    Maccy::open(&m.file()).unwrap().read(&Settings::default(), NOW, MOST, |_| true, give).unwrap();
    assert_eq!(told, [(false, 700), (true, 700), (false, 5), (true, 5)]);
}

#[test]
fn a_page_left_out_is_not_found_by_searching() {
    let m = Made::new("left-out");
    let parts: [(&str, &[u8]); 2] = [(uti::PNG, b"img"), (uti::CHROMIUM_SOURCE, b"https://example.com/abc")];
    m.add(Item { parts: &parts, ..USUAL });
    let mut clip = Ready::from(m.read().0.remove(0));
    clip.leave_out(|c, _| c.source_url = None);
    let mut s = Store::in_memory().unwrap();
    s.import(&[clip], None).unwrap();
    assert_eq!(s.rows(&Query::default(), None).unwrap().len(), 1);
    assert!(s.rows(&Query::parse("example"), None).unwrap().is_empty());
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
    import(&mut Store::in_memory().unwrap(), &all, None);
}
