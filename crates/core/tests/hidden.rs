//! A key or a card number is never in the file of the history, nor in what is next to it.

use copylatch_core::{
    Capture, Keep, Kind, Query, Representation, Retention, Secret, Settings, Sort, Store,
    hidden::{DOTS, HELD_MS},
    secrets, uti,
};
use std::path::{Path, PathBuf};

/// The clock of the app when each test begins.
const CLOCK: i64 = 5_000_000;
const PAGE: &str = "https://keys.example.com/new";

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let p = std::env::temp_dir().join(format!("copylatch-hidden-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }

    fn history(&self) -> PathBuf {
        self.0.join("history.sqlite")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Made up, and different for each number.
fn key(n: usize) -> String {
    format!("ghp_{:0>8}aB3dE5fG7hJ9kL1mN2pQ4rS6tU8v", n)
}

fn copied(text: &str) -> (Capture, Kind, Secret) {
    let secret = secrets::find(text).expect("a secret");
    let html = format!("<code>{text}</code>");
    let reps = [(uti::TEXT, text), (uti::HTML, &html), (uti::CHROMIUM_SOURCE, PAGE)];
    let reps = reps.map(|(uti, data)| Representation { item: 0, uti: uti.into(), data: data.into() });
    let app = |s: &str| Some(s.to_string());
    let c = Capture { reps: reps.into(), app_id: app("com.example.term"), app_name: app("Terminal"), source_url: None };
    let (c, kind) = c.normalize().unwrap();
    (c, kind, secret)
}

fn hide(s: &mut Store, text: &str, at: i64) -> i64 {
    let (c, kind, secret) = copied(text);
    s.insert_hidden(&c, kind, &secret, at, CLOCK + at, &[]).unwrap().id
}

fn ordinary(s: &mut Store, text: &str, at: i64) -> i64 {
    let reps = vec![Representation { item: 0, uti: uti::TEXT.into(), data: text.into() }];
    let (c, kind) = Capture { reps, ..Capture::default() }.normalize().unwrap();
    s.insert(&c, kind, None, at).unwrap().id
}

fn ids(s: &Store, q: &str) -> Vec<i64> {
    s.rows(&Query::parse(q), None).unwrap().iter().map(|r| r.id).collect()
}

fn is_there(dir: &Path, what: &str) -> bool {
    let files = std::fs::read_dir(dir).unwrap().flatten();
    files.map(|f| std::fs::read(f.path()).unwrap()).any(|f| f.windows(what.len()).any(|w| w == what.as_bytes()))
}

#[test]
fn only_dots_reach_the_file() {
    let dir = TempDir::new("dots");
    let mut s = Store::open(&dir.history()).unwrap();
    let old = ordinary(&mut s, "una nota", 1);
    let all: Vec<i64> = (0..300).map(|n| hide(&mut s, &key(n), 2)).collect();
    let print = copied(&key(7)).0.fingerprint(Kind::Text);

    let clip = s.clip(all[7]).unwrap().unwrap();
    assert_eq!(clip.title, format!("{DOTS}tU8v"));
    assert_eq!((clip.app_name.as_deref(), clip.source_url, clip.bytes), (Some("Terminal"), None, 0));
    let hidden = clip.hidden.unwrap();
    assert_eq!((hidden.until, hidden.secret.sort), (CLOCK + 2 + HELD_MS, Sort::Key));
    assert_eq!(s.text(all[7], 100).unwrap().unwrap(), key(7));
    assert_eq!(s.text_bytes(all[7]).unwrap(), key(7).len() as u64);
    assert!(s.is_formatted(all[7]).unwrap() && s.representations(all[7]).unwrap().len() == 2);

    // Listed, but nothing that is in it finds it.
    assert_eq!((ids(&s, "").len(), ids(&s, "app:terminal").len()), (301, 300));
    assert!(ids(&s, "ghp").is_empty() && ids(&s, "tU8v").is_empty() && ids(&s, "keys").is_empty());
    assert!(s.clip(old).unwrap().unwrap().hidden.is_none());

    // In the log, and after it has gone into the file.
    let nowhere = |s: &Store| {
        let there = |what: &str| is_there(&dir.0, what);
        s.release_memory();
        !there("ghp_") && !there("tU8v") && !there("aB3dE5") && !there("keys.example")
    };
    assert!(!is_there(&dir.0, "ghp_") && nowhere(&s) && is_there(&dir.0, "una nota"));
    let bytes = std::fs::read(dir.history()).unwrap();
    assert!(!bytes.windows(32).any(|w| w == print), "a card number could be found again from it");
    s.delete_all(&all).unwrap();
    assert!(nowhere(&s));
}

#[test]
fn it_goes_when_its_time_is_up() {
    let mut s = Store::in_memory().unwrap();
    let (a, b) = (hide(&mut s, &key(1), 0), hide(&mut s, &key(2), 1000));
    let end = CLOCK + HELD_MS;
    assert!(s.expired_hidden(end - 1).unwrap().is_empty());
    assert_eq!(s.expired_hidden(end).unwrap(), [a]);
    // Used, or copied again, it starts over.
    s.hold_longer(&[a], CLOCK + 2000).unwrap();
    assert_eq!(s.expired_hidden(end + 1999).unwrap(), [b]);
    assert_eq!(hide(&mut s, &key(2), 5000), b);
    assert_eq!((s.clip(b).unwrap().unwrap().copies, ids(&s, "")), (2, vec![b, a]));
    assert_eq!(s.expired_hidden(end + 2000).unwrap(), [a]);

    // Without its contents a row goes at once.
    s.let_go(&[b]).unwrap();
    assert!(s.representations(b).unwrap().is_empty() && s.text(b, 100).unwrap().is_none());
    assert_eq!(s.expired_hidden(CLOCK).unwrap(), [b]);
    s.delete_all(&[a, b]).unwrap();
    assert!(s.expired_hidden(i64::MAX).unwrap().is_empty() && ids(&s, "").is_empty());
}

#[test]
fn only_the_last_ones_stay() {
    let mut s = Store::in_memory().unwrap();
    let all: Vec<i64> = (0..130).map(|n| hide(&mut s, &key(n), n as i64)).collect();
    let mut over = s.expired_hidden(CLOCK).unwrap();
    over.sort_unstable();
    assert_eq!(over, all[..30]);
    // Large formats are not worth the memory.
    let (mut c, kind, secret) = copied(&key(200));
    c.reps[1].data.resize(100_000, b' ');
    let id = s.insert_hidden(&c, kind, &secret, 1, CLOCK, &[]).unwrap().id;
    let kinds: Vec<String> = s.representations(id).unwrap().into_iter().map(|r| r.uti).collect();
    assert_eq!(kinds, [uti::TEXT]);
}

#[test]
fn kept_it_is_an_ordinary_clip() {
    let dir = TempDir::new("kept");
    let mut s = Store::open(&dir.history()).unwrap();
    let (a, b) = (hide(&mut s, &key(1), 1), hide(&mut s, &key(2), 2));
    let gone = hide(&mut s, &key(3), 3);
    s.keep_hidden(&[a]).unwrap();
    s.pin_all(&[b], true).unwrap();
    for (id, n, pinned) in [(a, 1, false), (b, 2, true)] {
        let clip = s.clip(id).unwrap().unwrap();
        assert_eq!((clip.title, clip.pinned, clip.hidden), (key(n), pinned, None));
        assert_eq!(clip.source_url.as_deref(), Some(PAGE));
        assert!(clip.bytes > 40 && s.representations(id).unwrap().len() == 2);
        assert_eq!(ids(&s, &key(n)), [id]);
        // Copied again it stays one, with the time and everything.
        assert_eq!(hide(&mut s, &key(n), 10), id);
        assert_eq!(s.clip(id).unwrap().unwrap().hidden, None);
    }
    assert_eq!(s.expired_hidden(i64::MAX).unwrap(), [gone]);
    // As after a crash: nothing is done before.
    drop(s);
    let s = Store::open(&dir.history()).unwrap();
    assert_eq!(ids(&s, ""), [b, a]);
    assert_eq!(s.text(a, 100).unwrap().unwrap(), key(1));
    // Unpinned it does not hide again.
    s.set_pinned(b, false).unwrap();
    assert_eq!(s.clip(b).unwrap().unwrap().title, key(2));
}

#[test]
fn the_same_text_is_never_there_twice() {
    let mut s = Store::in_memory().unwrap();
    // Already in the history when hiding began.
    let old = ordinary(&mut s, &key(1), 1);
    assert_eq!(hide(&mut s, &key(1), 2), old);
    // Hidden, and then saved by hand or with hiding turned off.
    let hidden = hide(&mut s, &key(2), 3);
    let new = ordinary(&mut s, &key(2), 4);
    assert!(new != hidden && ids(&s, "") == [new, old]);
    hide(&mut s, &key(3), 5);
    let reps = vec![Representation { item: 0, uti: uti::TEXT.into(), data: key(3).into() }];
    let (c, kind) = Capture { reps, ..Capture::default() }.normalize().unwrap();
    assert!(s.rewrite(old, &c, kind).unwrap());
    assert_eq!(ids(&s, ""), [new, old]);
    assert!(s.expired_hidden(i64::MAX).unwrap().is_empty());
}

#[test]
fn clearing_takes_the_contents_at_once() {
    let mut s = Store::in_memory().unwrap();
    let id = hide(&mut s, &key(1), 1);
    s.start_clearing().unwrap();
    assert!(s.representations(id).unwrap().is_empty() && ids(&s, "").is_empty());
    // One copied meanwhile is a new one, and is not cleared.
    let new = hide(&mut s, &key(1), 2);
    while s.clear_some().unwrap() {}
    assert_eq!(ids(&s, ""), [new]);
    // Without a disk to write to, at least what was in memory has gone.
    s.start_clearing().unwrap();
    s.stop_clearing().unwrap();
    assert_eq!(s.expired_hidden(CLOCK).unwrap(), [new]);
}

#[test]
fn nothing_is_left_after_quitting_or_a_crash() {
    let dir = TempDir::new("left");
    let mut s = Store::open(&dir.history()).unwrap();
    let old = ordinary(&mut s, "una nota", 1);
    hide(&mut s, &key(1), 2);
    drop(s);
    let mut s = Store::open(&dir.history()).unwrap();
    assert_eq!(ids(&s, ""), [old]);
    hide(&mut s, &key(1), 3);
    s.forget_hidden().unwrap();
    assert_eq!(ids(&s, ""), [old]);
    hide(&mut s, &key(1), 4);
    s.remove(&dir.0, Keep { history: true, settings: true }).unwrap();
    let raw = rusqlite::Connection::open(dir.history()).unwrap();
    assert_eq!(raw.query_row("SELECT COUNT(*) FROM clips", [], |r| r.get(0)), Ok(1));
}

#[test]
fn a_recovery_does_not_miss_them() {
    let dir = TempDir::new("recovered");
    let mut s = Store::open(&dir.history()).unwrap();
    let old = ordinary(&mut s, "una nota", 1);
    hide(&mut s, &key(1), 2);
    drop(s);
    let (s, what) = Store::recover(&dir.history(), 3, Some(&Settings::default())).unwrap();
    assert_eq!((ids(&s, ""), what.clips, what.kept), (vec![old], 1, None));
}

#[test]
fn it_is_known_by_its_app() {
    let mut s = Store::in_memory().unwrap();
    let a = hide(&mut s, &key(1), 1);
    ordinary(&mut s, "una nota", 2);
    assert_eq!(s.hidden_from("com.example.term").unwrap(), [a]);
    assert!(s.hidden_from("com.example.other").unwrap().is_empty());
    // The limits do not touch what is there for a moment.
    assert_eq!(s.enforce(&Retention { text_days: Some(1), ..Default::default() }, 3).unwrap(), 0);
}

#[test]
fn an_older_copy_does_not_take_a_hidden_clip_back() {
    let mut s = Store::in_memory().unwrap();
    let id = hide(&mut s, &key(1), 5);
    let (mut c, kind, secret) = copied(&key(1));
    c.app_name = Some("Mail".into());
    let of = |s: &Store| s.clip(id).unwrap().map(|c| (c.app_name.unwrap(), c.last_at, c.copies));
    s.insert_hidden(&c, kind, &secret, 9, CLOCK, &[id]).unwrap();
    assert_eq!(of(&s), Some(("Terminal".into(), 5, 2)));
    s.insert_hidden(&c, kind, &secret, 4, CLOCK, &[]).unwrap();
    assert_eq!(of(&s), Some(("Mail".into(), 4, 3)));
}

#[test]
fn a_key_next_to_a_known_text_is_hidden_too() {
    let dir = TempDir::new("next");
    let mut s = Store::open(&dir.history()).unwrap();
    let old = ordinary(&mut s, "una nota", 1);
    // The second item has no plain text.
    let both = |n: usize| {
        let html = format!("<b>{}</b>", key(n));
        let rep = |item, uti: &str, data: &str| Representation { item, uti: uti.into(), data: data.into() };
        let reps = vec![rep(0, uti::TEXT, "una nota"), rep(1, uti::HTML, &html)];
        Capture { reps, ..Capture::default() }.normalize().unwrap()
    };
    let secret = secrets::find(&key(1)).unwrap();
    let hide = |s: &mut Store, n| {
        let (c, kind) = both(n);
        s.insert_hidden(&c, kind, &secret, 2, CLOCK, &[]).unwrap().id
    };
    let new = hide(&mut s, 1);
    assert!(new != old && s.is_hidden(new).unwrap() && !is_there(&dir.0, "ghp_"));
    assert_eq!(s.representations(old).unwrap().len(), 1);
    // Another key is another clip, and a kept one is found again.
    assert_ne!(hide(&mut s, 2), new);
    s.keep_hidden(&[new]).unwrap();
    assert_eq!(hide(&mut s, 1), new);
    assert!(!s.is_hidden(new).unwrap());
}

#[test]
fn a_slow_copy_does_not_shorten_the_time() {
    let mut s = Store::in_memory().unwrap();
    let id = hide(&mut s, &key(1), 5000);
    assert_eq!(hide(&mut s, &key(1), 1000), id);
    assert!(s.expired_hidden(CLOCK + HELD_MS + 4999).unwrap().is_empty());
}

/// `ciao` with a link whose address has a key in it.
fn link(n: usize) -> (Capture, Kind, Secret) {
    let address = format!("https://example.com/?token={}", key(n));
    let rep = |uti: &str, data: &str| Representation { item: 0, uti: uti.into(), data: data.into() };
    let reps = vec![rep(uti::TEXT, "ciao"), rep(uti::URL, &address)];
    let (c, kind) = Capture { reps, ..Capture::default() }.normalize().unwrap();
    (c, kind, secrets::find(&address).unwrap())
}

#[test]
fn a_key_in_the_address_of_a_known_text_is_hidden_too() {
    let dir = TempDir::new("address");
    let mut s = Store::open(&dir.history()).unwrap();
    let old = ordinary(&mut s, "ciao", 1);
    let hide = |s: &mut Store, n| {
        let (c, kind, secret) = link(n);
        s.insert_hidden(&c, kind, &secret, 2, CLOCK, &[]).unwrap().id
    };
    let (one, two) = (hide(&mut s, 1), hide(&mut s, 2));
    assert!(one != two && ![one, two].contains(&old) && !is_there(&dir.0, "ghp_"));
    assert_eq!((hide(&mut s, 1), s.representations(two).unwrap()), (one, link(2).0.reps));
    // The text alone is another clip, and takes neither away.
    assert_eq!(ordinary(&mut s, "ciao", 3), old);
    assert!(s.is_hidden(one).unwrap() && s.is_hidden(two).unwrap());
    s.keep_hidden(&[one]).unwrap();
    assert_eq!(hide(&mut s, 1), one);
    assert!(!s.is_hidden(one).unwrap() && s.is_hidden(two).unwrap());
    // With the first one kept, the other is still not written.
    assert_eq!((hide(&mut s, 2), is_there(&dir.0, &key(2))), (two, false));
}

#[test]
fn a_kept_clip_is_whole_also_with_large_formats() {
    let dir = TempDir::new("large");
    let mut s = Store::open(&dir.history()).unwrap();
    let html = format!("<b>{}</b>{}", key(1), " ".repeat(64_001));
    let rep = |item, uti: &str, data: &str| Representation { item, uti: uti.into(), data: data.into() };
    let reps = vec![rep(0, uti::TEXT, "ciao"), rep(0, uti::RTF, "{ciao}"), rep(1, uti::HTML, &html)];
    let (c, kind) = Capture { reps, ..Capture::default() }.normalize().unwrap();
    let id = s.insert_hidden(&c, kind, &secrets::find(&key(1)).unwrap(), 1, CLOCK, &[]).unwrap().id;
    s.keep_hidden(&[id]).unwrap();
    // The format of a text can be done without, and what has nothing else cannot.
    let kept = vec![c.reps[0].clone(), c.reps[2].clone()];
    assert_eq!(s.representations(id).unwrap(), kept);
    drop(s);
    let (s, _) = Store::recover(&dir.history(), 1000, None).unwrap();
    assert_eq!(s.representations(id).unwrap(), kept);
}
