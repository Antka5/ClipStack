//! The rows of the list, and which of them a search leaves.

use crate::store::{Row, STEPS, Store};
use crate::{Kind, Query, query::Days};
use rusqlite::fallible_streaming_iterator::FallibleStreamingIterator;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, Error, Result, Rows, ToSql, ffi, params, params_from_iter};
use std::cmp::Reverse;

/// Two indexes with a line only for the few clips that have a pin or a name: an ordinary
/// copy writes in neither. They hold nothing of their own, so they are not a step of the
/// history: without them everything is the same, only slower.
const INDEXES: &str = "
CREATE INDEX IF NOT EXISTS clips_pinned ON clips(pin) WHERE pin IS NOT NULL;
CREATE INDEX IF NOT EXISTS clips_named ON clips(id) WHERE name_folded IS NOT NULL;
";

/// Every clip by date, from the index alone.
const BY_DATE: &str = "SELECT id, last_at FROM clips ORDER BY last_at DESC, id DESC";
/// The pinned clips, and whether the table agrees with the index.
const PINNED: &str = "
SELECT p.id, c.last_at, c.pin IS p.pin FROM clips p LEFT JOIN clips c NOT INDEXED ON c.id = p.id
WHERE p.pin IS NOT NULL ORDER BY p.pin, c.last_at DESC, p.id DESC";
const NAMES: &str = "
SELECT id, name_folded FROM clips WHERE name_folded IS NOT NULL AND +id BETWEEN ?1 AND ?2 ORDER BY id";

/// Makes the indexes, if they can be made and the history is not of a later version.
pub(crate) fn index(db: &Connection) {
    let version = db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0));
    if version.is_ok_and(|v| v <= STEPS.len() as i64) {
        let _ = db.execute_batch(INDEXES);
    }
}

/// An index says something else than the table. SQLite has not noticed.
fn damage() -> Error {
    Error::SqliteFailure(ffi::Error::new(ffi::SQLITE_CORRUPT), None)
}

impl Store {
    /// Not inside a change: it begins a reading of its own, so that all of it is read as it
    /// is at one moment. `meanwhile` is for the tests.
    pub(crate) fn read_rows(&self, q: &Query, kind: Option<Kind>, meanwhile: impl FnOnce()) -> Result<Vec<Row>> {
        let _moment = self.db.unchecked_transaction()?;
        let kind = kind.or(q.kind);
        let rows = match (kind, &q.app, &q.days) {
            (None, None, None) => self.all_rows()?,
            _ => self.filtered(q, kind)?,
        };
        meanwhile();
        let rows = if q.terms.is_empty() { rows } else { self.with_words(rows, &q.terms)? };
        // The first is what Return uses without choosing. The pinned ones are right already.
        if let Some(first) = rows.iter().find(|r| !r.pinned) {
            let same = "SELECT EXISTS(SELECT 1 FROM clips NOT INDEXED WHERE id = ?1 AND last_at = ?2 AND pin IS NULL)";
            if !self.db.prepare_cached(same)?.query_row([first.id, first.last_at], |r| r.get::<_, bool>(0))? {
                return Err(damage());
            }
        }
        Ok(rows)
    }

    /// Pinned first, then most recent. The index of the dates is in this order already, and
    /// much smaller than the table.
    fn all_rows(&self) -> Result<Vec<Row>> {
        let (last, leaving) = (self.clearing.get(), self.leaving.get());
        let mut rows = Vec::new();
        // They are few, so each is looked for in the table too: nothing that was cleared may
        // come back because an index is wrong.
        let mut st = self.db.prepare_cached(PINNED)?;
        let mut pins = st.query([])?;
        while let Some(r) = pins.next()? {
            if !r.get::<_, bool>(2)? {
                return Err(damage());
            }
            let id = r.get(0)?;
            // Versions up to 0.6.0 can pin it also while it is being erased.
            if id != leaving {
                rows.push(Row { id, last_at: r.get(1)?, pinned: true });
            }
        }
        let sorted = |rows: &[Row]| {
            let mut ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
            ids.sort_unstable();
            ids
        };
        let pinned = sorted(&rows);
        let mut st = self.db.prepare_cached(BY_DATE)?;
        let mut others = st.query([])?;
        while let Some(r) = others.next()? {
            let id: i64 = r.get(0)?;
            if id > last && id != leaving && pinned.binary_search(&id).is_err() {
                rows.push(Row { id, last_at: r.get(1)?, pinned: false });
            }
        }
        // No clip is there twice.
        if sorted(&rows).windows(2).any(|two| two[0] == two[1]) {
            return Err(damage());
        }
        Ok(rows)
    }

    /// Whether a clip can be shown and used. Whoever gives something of a clip asks this first:
    /// in a damaged history its contents can be there without it, and nothing says whose they
    /// were. It is an error if the list still has it.
    pub(crate) fn has(&self, id: i64) -> Result<bool> {
        let sql = format!("SELECT EXISTS(SELECT 1 FROM clips WHERE id = ?1 AND {})", self.there("clips"));
        let there = self.db.prepare_cached(&sql).and_then(|mut st| st.query_row([id], |r| r.get::<_, bool>(0)));
        self.noting(there.and_then(|there| if !there && self.is_only_listed(id)? { Err(damage()) } else { Ok(there) }))
    }

    /// Whether the index of the dates has a clip that is not in the table. Both change
    /// together, so it is damage, never a clip that has just gone.
    fn is_only_listed(&self, id: i64) -> Result<bool> {
        let sql = "SELECT EXISTS(SELECT 1 FROM clips INDEXED BY clips_by_time WHERE +id = ?1)
                   AND NOT EXISTS(SELECT 1 FROM clips NOT INDEXED WHERE id = ?1)";
        self.db.prepare_cached(sql)?.query_row([id], |r| r.get(0))
    }

    fn filtered(&self, q: &Query, kind: Option<Kind>) -> Result<Vec<Row>> {
        let mut sql = format!("SELECT c.id, c.last_at, c.pin IS NOT NULL FROM clips c WHERE {}", self.there("c"));
        let mut args: Vec<Box<dyn ToSql>> = Vec::new();
        if let Some(app) = &q.app {
            sql.push_str(" AND instr(c.app_folded, ?) > 0");
            args.push(Box::new(app.clone()));
        }
        if let Some(k) = kind {
            sql.push_str(" AND c.kind = ?");
            args.push(Box::new(k as i64));
        }
        if let Some(days) = &q.days {
            // SQLite knows the time zone of the Mac, daylight saving included.
            let (test, value) = match days {
                Days::Ago(n) => ("= date('now', 'localtime', ?)", format!("-{n} days")),
                Days::Last(n) => (">= date('now', 'localtime', ?)", format!("-{n} days")),
                Days::On(date) => ("LIKE ?", date.clone()),
            };
            // A clip copied yesterday and used again today belongs to both days.
            let day = |at: &str| format!("date(c.{at} / 1000, 'unixepoch', 'localtime') {test}");
            sql.push_str(&format!(" AND ({} OR {})", day("first_at"), day("last_at")));
            args.push(Box::new(value.clone()));
            args.push(Box::new(value));
        }
        sql.push_str(" ORDER BY c.pin IS NULL, c.pin, c.last_at DESC, c.id DESC");
        self.db
            .prepare(&sql)?
            .query_map(params_from_iter(args), |r| Ok(Row { id: r.get(0)?, last_at: r.get(1)?, pinned: r.get(2)? }))?
            .collect()
    }

    /// Those that have all the words, in the same order. The texts, the names and what was read
    /// in the images are gone through side by side, so only one clip is in memory.
    fn with_words(&self, mut rows: Vec<Row>, terms: &[String]) -> Result<Vec<Row>> {
        let words = Word::all(terms);
        // The places of the rows, in the order of the clips.
        let mut order: Vec<usize> = (0..rows.len()).collect();
        order.sort_unstable_by_key(|i| rows[*i].id);
        let (Some(first), Some(last)) = (order.first(), order.last()) else { return Ok(rows) };
        let range = params![rows[*first].id, rows[*last].id];
        let mut texts =
            self.db.prepare_cached("SELECT clip, folded FROM search WHERE clip BETWEEN ?1 AND ?2 ORDER BY clip")?;
        let mut names = self.db.prepare_cached(NAMES)?;
        let mut images = self.db.prepare_cached(
            "SELECT clip, folded FROM texts WHERE clip BETWEEN ?1 AND ?2 AND folded <> '' ORDER BY clip",
        )?;
        let mut texts = Side::new(texts.query(range)?)?;
        let mut others = [Side::new(names.query(range)?)?, Side::new(images.query(range)?)?];
        let mut found = vec![false; rows.len()];
        for i in order {
            found[i] = has_all(rows[i].id, &words, &mut texts, &mut others)?;
        }
        let mut found = found.into_iter();
        rows.retain(|_| found.next() == Some(true));
        Ok(rows)
    }
}

fn has_all(id: i64, words: &[Word], texts: &mut Side, others: &mut [Side; 2]) -> Result<bool> {
    let Some(text) = texts.of(id)? else { return Ok(false) };
    let [names, images] = others;
    let (name, image) = (names.of(id)?.unwrap_or_default(), images.of(id)?.unwrap_or_default());
    Ok(words.iter().all(|w| [text, name, image].into_iter().any(|t| w.is_in(t))))
}

/// Texts of clips, one at a time and in the order of the clips.
struct Side<'a>(Rows<'a>);

impl<'a> Side<'a> {
    fn new(mut rows: Rows<'a>) -> Result<Side<'a>> {
        rows.advance()?;
        Ok(Side(rows))
    }

    /// The text of this clip, which comes after those already asked for.
    fn of(&mut self, id: i64) -> Result<Option<&[u8]>> {
        while let Some(r) = self.0.get()
            && r.get::<_, i64>(0)? < id
        {
            self.0.advance()?;
        }
        let Some(r) = self.0.get() else { return Ok(None) };
        if r.get::<_, i64>(0)? != id {
            return Ok(None);
        }
        match r.get_ref(1)? {
            ValueRef::Text(t) => Ok(Some(t)),
            // Nobody has ever written anything else there.
            other => Err(Error::InvalidColumnType(1, "folded".into(), other.data_type())),
        }
    }
}

/// From the most common in what people copy.
const COMMON: &[u8] = b" eaiotnrslcdupm.g/hv-fb0127:q3zw4_586y9xkj";

/// A word to look for, starting from its rarest letter.
struct Word<'a> {
    word: &'a [u8],
    letter: u8,
    at: usize,
}

impl Word<'_> {
    /// The longest first: it is the one that most clips do not have.
    fn all(terms: &[String]) -> Vec<Word<'_>> {
        let mut terms: Vec<&[u8]> = terms.iter().map(|t| t.as_bytes()).filter(|t| !t.is_empty()).collect();
        terms.sort_unstable_by_key(|t| (Reverse(t.len()), *t));
        let rare = |b: &u8| COMMON.iter().position(|c| c == b).unwrap_or(COMMON.len());
        let rarest = |word: &[u8]| word.iter().enumerate().max_by_key(|(_, b)| rare(b)).map(|(at, b)| (at, *b));
        terms.into_iter().filter_map(|word| rarest(word).map(|(at, letter)| Word { word, letter, at })).collect()
    }

    fn is_in(&self, text: &[u8]) -> bool {
        // Where the word can begin.
        let Some(room) = text.len().checked_sub(self.word.len()) else { return false };
        let mut from = 0;
        while let Some(n) = find(&text[self.at + from..=self.at + room], self.letter) {
            from += n;
            if text[from..].starts_with(self.word) {
                return true;
            }
            from += 1;
        }
        false
    }
}

/// The first place of a byte. macOS looks at many at a time.
fn find(bytes: &[u8], byte: u8) -> Option<usize> {
    // SAFETY: it reads only these bytes, and gives nothing or a place among them.
    let found = unsafe { libc::memchr(bytes.as_ptr().cast(), byte.into(), bytes.len()) };
    (!found.is_null()).then(|| found as usize - bytes.as_ptr() as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Capture, Representation, Secret, Sort, uti};

    /// Rows as version 0.8.1 read them.
    fn old(s: &Store, q: &Query, kind: Option<Kind>) -> Vec<Row> {
        let mut sql = String::from("SELECT c.id, c.last_at, c.pin IS NOT NULL FROM clips c");
        let mut args: Vec<Box<dyn ToSql>> = Vec::new();
        if !q.terms.is_empty() {
            sql.push_str(" JOIN search s ON s.clip = c.id LEFT JOIN texts t ON t.clip = c.id");
        }
        sql.push_str(" WHERE ");
        sql.push_str(&s.there("c"));
        for t in &q.terms {
            args.push(Box::new(t.clone()));
            let n = args.len();
            let places = ["s.folded", "c.name_folded", "t.folded"].map(|p| format!("instr({p}, ?{n}) > 0"));
            sql.push_str(&format!(" AND ({})", places.join(" OR ")));
        }
        if let Some(app) = &q.app {
            sql.push_str(" AND instr(c.app_folded, ?) > 0");
            args.push(Box::new(app.clone()));
        }
        if let Some(k) = kind.or(q.kind) {
            sql.push_str(" AND c.kind = ?");
            args.push(Box::new(k as i64));
        }
        if let Some(days) = &q.days {
            let (test, value) = match days {
                Days::Ago(n) => ("= date('now', 'localtime', ?)", format!("-{n} days")),
                Days::Last(n) => (">= date('now', 'localtime', ?)", format!("-{n} days")),
                Days::On(date) => ("LIKE ?", date.clone()),
            };
            let day = |at: &str| format!("date(c.{at} / 1000, 'unixepoch', 'localtime') {test}");
            sql.push_str(&format!(" AND ({} OR {})", day("first_at"), day("last_at")));
            args.push(Box::new(value.clone()));
            args.push(Box::new(value));
        }
        sql.push_str(" ORDER BY c.pin IS NULL, c.pin, c.last_at DESC, c.id DESC");
        let mut st = s.db.prepare(&sql).unwrap();
        st.query_map(params_from_iter(args), |r| Ok(Row { id: r.get(0)?, last_at: r.get(1)?, pinned: r.get(2)? }))
            .unwrap()
            .collect::<Result<_>>()
            .unwrap()
    }

    #[test]
    fn a_word_is_found_as_the_language_does() {
        let mut seed = 7u64;
        let mut some = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let letters = ["a", "e", "z", "è", "京", "東", "\0", "👍", " ", "7"];
        for _ in 0..200_000 {
            let mut make = |most: usize| (0..some(most)).map(|_| letters[some(letters.len())]).collect::<String>();
            let (text, word) = (make(14), make(4));
            assert_eq!(
                (word.is_empty() || Word::all(std::slice::from_ref(&word))[0].is_in(text.as_bytes())),
                text.contains(&word),
                "{word:?} in {text:?}"
            );
        }
    }

    #[test]
    fn the_same_rows_as_before() {
        let dir = std::env::temp_dir().join(format!("copylatch-test-{}-finding", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (mut found, mut leaving, mut clearing) = (0, 0, 0);
        for round in 0..24u64 {
            let path = dir.join(format!("{round}.sqlite"));
            let mut s = Store::open(&path).unwrap();
            let other = rusqlite::Connection::open(&path).unwrap();
            let mut seed = 0x9E37_79B9 + round * 7919;
            let mut some = move |n: usize| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                (seed % n as u64) as usize
            };
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
            let words = ["fattura", "marzo", "fine", "perché", "東京", "a", "Zebra", "riga 7", "%_'\"", "nota"];
            for step in 0..260 {
                let any = (some(60) + 1) as i64;
                let at = now - some(40) as i64 * 21_600_000;
                let mut say = |n: usize| (0..=some(n)).map(|_| words[some(words.len())]).collect::<Vec<_>>().join(" ");
                let clip = |uti: &str, data: Vec<u8>, app: &str| {
                    let reps = vec![Representation { item: 0, uti: uti.into(), data }];
                    Capture { reps, app_name: Some(app.into()), ..Capture::default() }.normalize().unwrap()
                };
                if round % 6 == 0 && step % 100 == 50 {
                    let (c, k) = clip(uti::TEXT, "fine zebra ".repeat(1_000_000).into_bytes(), "Notes");
                    let id = s.insert(&c, k, None, at).unwrap().id;
                    s.erase_some(&[id]).unwrap();
                    assert_eq!(s.leaving.get(), id);
                }
                match step * 7 % 13 + usize::from(step > 60) * 2 * (step % 2) {
                    0..=4 => {
                        let (c, k) = clip(uti::TEXT, say(8).into_bytes(), ["Safari", "Notes"][step % 2]);
                        s.insert(&c, k, None, at).unwrap();
                    }
                    5 => {
                        let (c, k) = clip(uti::PNG, say(3).into_bytes(), "Preview");
                        let id = s.insert(&c, k, None, at).unwrap().id;
                        s.set_image_text(id, Some(&say(5))).unwrap();
                    }
                    6 => s.set_name(any, &say(2)).unwrap(),
                    7 => s.set_pinned(any, step % 3 > 0).unwrap(),
                    8 => s.touch(any, at).unwrap(),
                    9 => s.delete(any).unwrap(),
                    10 => {
                        let (c, k) = clip(uti::TEXT, say(4).into_bytes(), "Terminal");
                        let secret = Secret { sort: Sort::Key, tail: None, lines: None };
                        s.insert_hidden(&c, k, &secret, at, at, &[]).unwrap();
                    }
                    11 if step % 5 == 0 => s.start_clearing().unwrap(),
                    11 => drop(s.clear_some().unwrap()),
                    12 => {
                        let (c, k) = clip(uti::TEXT, say(4).into_bytes(), "Notes");
                        s.rewrite(any, &c, k).unwrap();
                    }
                    13 => {
                        let sql = "UPDATE clips SET name = 'x', name_folded = 'zebra fine', last_at = ?2 WHERE id = ?1";
                        other.execute(sql, [any, at]).unwrap();
                    }
                    _ => {
                        other.execute("UPDATE search SET folded = folded || ' marzo' WHERE clip = ?1", [any]).unwrap();
                    }
                }
                // As one types it, a letter more or less at a time.
                let full = [
                    "fattura marzo",
                    "fine zeb",
                    "riga 7 app:notes a",
                    "type:image perche no",
                    "東京 a",
                    "%_'",
                    "a a fine zebra marzo a",
                    "date:today fine",
                    "date:week a",
                ];
                let full: Vec<char> = full[some(9)].chars().collect();
                let mut len = some(full.len());
                for _ in 0..6 {
                    let q = Query::parse(&full[..len].iter().collect::<String>());
                    let kind = [None, None, Some(Kind::Text), Some(Kind::Image)][some(4)];
                    let rows = s.rows(&q, kind).unwrap();
                    assert_eq!(rows, old(&s, &q, kind), "round {round}, step {step}, {q:?}, {kind:?}");
                    found += rows.len();
                    leaving += usize::from(s.leaving.get() != 0);
                    clearing += usize::from(s.is_clearing());
                    len = if some(5) == 0 { len.saturating_sub(1) } else { (len + 1).min(full.len()) };
                }
            }
        }
        println!("{found} rows; searches with a large clip leaving {leaving}, while clearing {clearing}");
        assert!(found > 50_000 && leaving > 50 && clearing > 500);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn few(names: &[&str]) -> (std::path::PathBuf, Store) {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("copylatch-test-{}-few-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Store::open(&dir.join("history.sqlite")).unwrap();
        for (i, t) in names.iter().enumerate() {
            let reps = vec![Representation { item: 0, uti: uti::TEXT.into(), data: t.as_bytes().to_vec() }];
            let (c, k) = Capture { reps, ..Capture::default() }.normalize().unwrap();
            s.insert(&c, k, None, i as i64 + 1).unwrap();
        }
        (dir, s)
    }

    /// Makes an index say something else than its table, in a way that SQLite does not notice:
    /// what is written while the index looks like another one stays there.
    fn lie(dir: &std::path::Path, index: &str, real: &str, other: &str, change: &str) {
        let db = Connection::open(dir.join("history.sqlite")).unwrap();
        let set = |sql: &str| {
            db.execute_batch("PRAGMA writable_schema = ON").unwrap();
            db.execute("UPDATE sqlite_schema SET sql = ?2 WHERE name = ?1", [index, sql]).unwrap();
            db.execute_batch("PRAGMA writable_schema = RESET").unwrap();
        };
        set(other);
        db.execute_batch(change).unwrap();
        set(real);
    }

    fn sql_of(s: &Store, name: &str) -> String {
        s.db.query_row("SELECT sql FROM sqlite_schema WHERE name = ?1", [name], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_wrong_index_of_the_pins_brings_nothing_back() {
        let (dir, s) = few(&["uno", "due", "tre", "quattro"]);
        s.set_pinned(3, true).unwrap();
        let real = sql_of(&s, "clips_pinned");
        s.start_clearing().unwrap();
        drop(s);
        // The index has the second clip in the place of the third.
        lie(
            &dir,
            "clips_pinned",
            &real,
            "CREATE INDEX clips_pinned ON clips(abs(1)) WHERE id = 2",
            "REINDEX clips_pinned",
        );
        let s = Store::open(&dir.join("history.sqlite")).unwrap();
        assert_eq!(old(&s, &Query::default(), None).len(), 1);
        assert!(s.rows(&Query::default(), None).is_err() && s.is_damaged());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_wrong_index_of_the_dates_is_noticed() {
        // Another clip comes first, or the first has another date.
        for change in ["(CASE id WHEN 1 THEN 9 ELSE last_at END)", "(CASE id WHEN 3 THEN 9 ELSE last_at END)"] {
            let (dir, s) = few(&["uno", "due", "tre"]);
            let real = sql_of(&s, "clips_by_time");
            drop(s);
            lie(
                &dir,
                "clips_by_time",
                &real,
                &format!("CREATE INDEX clips_by_time ON clips({change})"),
                "REINDEX clips_by_time",
            );
            let s = Store::open(&dir.join("history.sqlite")).unwrap();
            assert!(s.rows(&Query::default(), None).is_err() && s.is_damaged(), "{change}");
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    /// Four clips, with another one in the place of the second in the index of the dates.
    fn misled(clip: u8) -> (std::path::PathBuf, Store) {
        use std::os::unix::fs::FileExt;
        let (dir, s) = few(&["uno", "due", "tre", "quattro"]);
        let root = "SELECT rootpage FROM sqlite_schema WHERE name = 'clips_by_time'";
        let root: i64 = s.db.query_row(root, [], |r| r.get(0)).unwrap();
        drop(s);
        let path = dir.join("history.sqlite");
        let file = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
        let (mut page, start) = ([0; 4096], (root as u64 - 1) * 4096);
        file.read_exact_at(&mut page, start).unwrap();
        // The date 2 and the clip 2, each in a byte.
        let at = page.windows(5).position(|b| b == [3, 1, 1, 2, 2]).unwrap();
        file.write_all_at(&[clip], start + at as u64 + 4).unwrap();
        (dir, Store::open(&path).unwrap())
    }

    #[test]
    fn a_clip_that_the_index_has_twice_is_noticed() {
        let (dir, s) = misled(4);
        assert!(s.rows(&Query::default(), None).is_err() && s.is_damaged());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_clip_that_is_only_in_the_index_is_harmless_and_noticed() {
        let (dir, s) = misled(5);
        let listed = |s: &Store| s.rows(&Query::default(), None).unwrap().iter().map(|r| r.id).collect::<Vec<_>>();
        assert_eq!((listed(&s), s.is_damaged()), (vec![4, 3, 5, 1], false));
        // A search asks for its words, and it has none.
        assert_eq!(s.rows(&Query::parse("u"), None).unwrap().iter().map(|r| r.id).collect::<Vec<_>>(), [4, 1]);
        // Whatever is done to it changes nothing.
        let all = || {
            let sql =
                "SELECT group_concat(id || title || last_at || COALESCE(pin, '-') || COALESCE(name, '-') || copies)
                       FROM clips NOT INDEXED";
            s.db.query_row(sql, [], |r| r.get::<_, String>(0)).unwrap()
        };
        let before = all();
        s.pin_all(&[5], true).unwrap();
        s.set_name(5, "Nome").unwrap();
        s.touch(5, 9).unwrap();
        s.delete(5).unwrap();
        assert_eq!((all(), s.is_damaged()), (before, false));
        // The list reads it to show it, and the recovery begins.
        assert!(s.clip(5).is_err() && s.is_damaged());
        drop(s);
        let (s, _) = Store::recover(&dir.join("history.sqlite"), 9, None).unwrap();
        assert_eq!(listed(&s), [4, 3, 2, 1]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Takes the second clip out of the table, and out of nothing else.
    fn lose_second(dir: &std::path::Path, s: Store) -> Store {
        use std::os::unix::fs::FileExt;
        let root: i64 =
            s.db.query_row("SELECT rootpage FROM sqlite_schema WHERE name = 'clips'", [], |r| r.get(0)).unwrap();
        drop(s);
        let path = dir.join("history.sqlite");
        let file = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
        let (mut page, start) = ([0; 4096], (root as u64 - 1) * 4096);
        file.read_exact_at(&mut page, start).unwrap();
        // A leaf, how many clips it has, and from the ninth byte the place of each.
        assert_eq!((page[0], page[3], page[4]), (13, 0, 4));
        page[4] = 3;
        page.copy_within(12..16, 10);
        file.write_all_at(&page, start).unwrap();
        Store::open(&path).unwrap()
    }

    #[test]
    fn contents_that_have_lost_their_clip_are_not_given() {
        type Refuses = fn(&Store) -> bool;
        let readers: [(&str, Refuses); 10] = [
            ("representations", |s| s.representations(2).is_err()),
            ("text", |s| s.text(2, 100).is_err()),
            ("text_bytes", |s| s.text_bytes(2).is_err()),
            ("is_formatted", |s| s.is_formatted(2).is_err()),
            ("first_file", |s| s.first_file(2).is_err()),
            ("image", |s| s.image(2).is_err()),
            ("images", |s| s.images(2).is_err()),
            ("thumbnail", |s| s.thumbnail(2).is_err()),
            ("image_text", |s| s.image_text(2).is_err()),
            ("has_image_text", |s| s.has_image_text(2).is_err()),
        ];
        let (dir, s) = few(&["uno", "due", "tre", "quattro"]);
        let mut s = lose_second(&dir, s);
        let count =
            |table: &str| s.db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!((count("clips NOT INDEXED"), count("reps"), count("search")), (3, 4, 4));
        let found = |s: &Store, q: &str| {
            s.rows(&Query::parse(q), None).map(|rows| rows.iter().map(|r| r.id).collect::<Vec<_>>())
        };
        // Below the first it is still in the list, and in a search.
        assert_eq!((found(&s, "").unwrap(), found(&s, "u").unwrap()), (vec![4, 3, 2, 1], vec![4, 2, 1]));
        assert!(!s.is_damaged());
        for (name, refuses) in readers {
            assert!(refuses(&s) && s.is_damaged(), "{name}");
            // Each of them notes it by itself.
            drop(s);
            s = Store::open(&dir.join("history.sqlite")).unwrap();
        }
        assert!(found(&s, "due").is_err() && s.is_damaged(), "the first of a search");
        drop(s);
        let (s, _) = Store::recover(&dir.join("history.sqlite"), 9, None).unwrap();
        assert_eq!((found(&s, "due").unwrap(), s.text(2, 100).unwrap().as_deref()), (vec![2], Some("due")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_first_that_a_search_finds_is_that_of_the_table() {
        let (dir, s) = few(&["zebra uno", "zebra due", "tre"]);
        // Some day of 2023, wherever this runs.
        (1..=3).for_each(|id| s.touch(id, 1_700_000_000_000 + id * 10).unwrap());
        let real = sql_of(&s, "clips_by_time");
        drop(s);
        let wrong = "CREATE INDEX clips_by_time ON clips((CASE id WHEN 1 THEN 1700000000025 ELSE last_at END))";
        lie(&dir, "clips_by_time", &real, wrong, "REINDEX clips_by_time");
        let s = Store::open(&dir.join("history.sqlite")).unwrap();
        let ids = |q: &str| s.rows(&Query::parse(q), None).map(|rows| rows.iter().map(|r| r.id).collect::<Vec<_>>());
        // With a filter the rows come from the table, not from this index, and are right.
        let day =
            "SELECT 'date:' || date(last_at / 1000, 'unixepoch', 'localtime') || ' zebra' FROM clips WHERE id = 1";
        let day: String = s.db.query_row(day, [], |r| r.get(0)).unwrap();
        for q in ["type:text zebra", &day] {
            assert_eq!((ids(q).unwrap(), s.is_damaged()), (vec![2, 1], false), "{q}");
        }
        // Without one they come from the index. The first of the whole list is right, and the
        // first with the word is not.
        assert_eq!((ids("").unwrap()[0], s.is_damaged()), (3, false));
        assert!(ids("zebra").is_err() && s.is_damaged());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_large_clip_that_an_older_version_pins_while_it_goes_is_not_shown() {
        let (dir, mut s) = few(&["uno", "due"]);
        let reps = vec![Representation { item: 0, uti: uti::TEXT.into(), data: vec![b'a'; 20_000_000] }];
        let (c, k) = Capture { reps, ..Capture::default() }.normalize().unwrap();
        let large = s.insert(&c, k, None, 9).unwrap().id;
        s.erase_some(&[large]).unwrap();
        assert_eq!(s.leaving.get(), large);
        // As 0.6.0 does, which shows it as an empty row.
        let pin = "UPDATE clips SET pin = (SELECT COALESCE(MAX(pin), 0) + 1 FROM clips) WHERE id = ?1 AND pin IS NULL";
        assert_eq!(s.db.execute(pin, [large]), Ok(1));
        drop(s);
        let s = Store::open(&dir.join("history.sqlite")).unwrap();
        assert_eq!(s.leaving.get(), large);
        for q in ["", "u", "type:text"] {
            let q = Query::parse(q);
            assert_eq!(s.rows(&q, None).unwrap(), old(&s, &q, None));
            assert_eq!(s.rows(&q, None).unwrap().len(), 2);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_clip_that_has_gone_is_not_damage() {
        let (dir, mut s) = few(&["uno", "due", "tre", "quattro"]);
        let gone = |s: &Store, id: i64| {
            assert!(s.clip(id).unwrap().is_none(), "{id}");
            assert_eq!((s.representations(id).unwrap(), s.text(id, 9).unwrap()), (vec![], None), "{id}");
            assert!(!s.is_damaged(), "{id}");
        };
        s.delete(1).unwrap();
        gone(&s, 1);
        gone(&s, 99);
        // One that is being erased a piece at a time.
        let reps = vec![Representation { item: 0, uti: uti::TEXT.into(), data: vec![b'a'; 20_000_000] }];
        let (c, k) = Capture { reps, ..Capture::default() }.normalize().unwrap();
        let large = s.insert(&c, k, None, 9).unwrap().id;
        s.erase_some(&[large]).unwrap();
        assert_eq!(s.leaving.get(), large);
        while s.leaving.get() != 0 {
            gone(&s, large);
            s.erase_some(&[large]).unwrap();
        }
        gone(&s, large);
        s.start_clearing().unwrap();
        gone(&s, 3);
        while s.clear_some().unwrap() {
            gone(&s, 3);
        }
        gone(&s, 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_indexes_are_used() {
        let (dir, s) = few(&["uno", "due"]);
        let plan = |sql: &str| -> String {
            let mut st = s.db.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
            let none = vec![0; st.parameter_count()];
            let steps = st.query_map(params_from_iter(none), |r| r.get::<_, String>(3)).unwrap();
            steps.collect::<Result<Vec<_>>>().unwrap().join("; ")
        };
        assert_eq!(plan(BY_DATE), "SCAN clips USING COVERING INDEX clips_by_time");
        let pinned = plan(PINNED);
        assert!(pinned.starts_with("SEARCH p USING COVERING INDEX clips_pinned"), "{pinned}");
        assert!(pinned.contains("SEARCH c USING INTEGER PRIMARY KEY"), "{pinned}");
        assert_eq!(plan(NAMES), "SCAN clips USING INDEX clips_named");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_damaged_table_is_noticed_also_without_pins() {
        use std::os::unix::fs::FileExt;
        let (dir, s) = few(&["uno", "due", "tre"]);
        let root: i64 =
            s.db.query_row("SELECT rootpage FROM sqlite_schema WHERE name = 'clips'", [], |r| r.get(0)).unwrap();
        drop(s);
        let path = dir.join("history.sqlite");
        let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.write_all_at(&[0xA7; 4096], (root as u64 - 1) * 4096).unwrap();
        let s = Store::open(&path).unwrap();
        assert!(s.rows(&Query::default(), None).is_err() && s.is_damaged());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_is_not_a_text_is_damage() {
        for change in [
            "UPDATE search SET folded = x'00' WHERE clip = 1",
            "UPDATE clips SET name_folded = x'00' WHERE id = 1",
            "INSERT INTO texts VALUES(1, 1, x'00', 'a')",
        ] {
            let (dir, s) = few(&["uno", "due"]);
            assert_eq!(s.rows(&Query::parse("u"), None).unwrap().len(), 2);
            s.db.execute(change, []).unwrap();
            assert!(s.rows(&Query::parse("u"), None).is_err() && s.is_damaged(), "{change}");
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    #[test]
    fn an_answer_is_of_one_moment() {
        let (dir, s) = few(&["uno", "due"]);
        let other = Connection::open(dir.join("history.sqlite")).unwrap();
        let q = Query::parse("zebra");
        let name = || {
            other.execute("UPDATE clips SET name = 'Zebra', name_folded = 'zebra' WHERE id = 1", []).map(drop).unwrap()
        };
        assert_eq!(s.read_rows(&q, None, name).unwrap(), []);
        assert_eq!(s.rows(&q, None).unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_same_rows_without_the_indexes() {
        let (dir, s) = few(&["uno", "due", "tre", "fine"]);
        s.set_pinned(2, true).unwrap();
        s.set_name(3, "Fine").unwrap();
        let all = || ["", "fine", "due"].map(|q| s.rows(&Query::parse(q), None).unwrap());
        let with = all();
        s.db.execute_batch("DROP INDEX clips_pinned; DROP INDEX clips_named").unwrap();
        assert_eq!(all(), with);
        assert_eq!(with[1].len(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_later_history_gets_no_index() {
        let (dir, s) = few(&["uno"]);
        s.db.execute_batch("DROP INDEX clips_pinned; DROP INDEX clips_named; PRAGMA user_version = 7").unwrap();
        drop(s);
        let s = Store::open(&dir.join("history.sqlite")).unwrap();
        let count = "SELECT COUNT(*) FROM sqlite_schema WHERE name IN ('clips_pinned', 'clips_named')";
        assert_eq!(s.db.query_row(count, [], |r| r.get::<_, i64>(0)), Ok(0));
        assert_eq!(s.rows(&Query::default(), None).unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn many_words_and_a_long_one() {
        let many = Query::parse(&"uno due tre e ".repeat(1_250)).terms;
        // Each is looked for once, from its rarest letter.
        let words: Vec<_> = Word::all(&many).iter().map(|w| (w.word, w.letter)).collect();
        assert_eq!(words, [(&b"due"[..], b'u'), (b"tre", b'r'), (b"uno", b'u'), (b"e", b'e')]);
        let long = vec!["d".repeat(50_000)];
        assert!(!Word::all(&long)[0].is_in(b"due"));
        let (dir, s) = few(&["uno due tre", "due"]);
        let found = |terms| s.rows(&Query { terms, ..Query::default() }, None).unwrap().len();
        assert_eq!((found(many), found(long)), (1, 0));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn clips_far_from_each_other_are_found() {
        let (dir, s) = few(&["uno zebra", "due", "tre zebra", "quattro"]);
        s.set_pinned(1, true).unwrap();
        s.db.execute_batch(
            "PRAGMA foreign_keys = OFF; UPDATE clips SET id = id + 5000000000 WHERE id > 1;
            UPDATE search SET clip = clip + 5000000000 WHERE clip > 1; PRAGMA foreign_keys = ON",
        )
        .unwrap();
        for q in ["", "zebra", "e", "due"] {
            let q = Query::parse(q);
            assert_eq!(s.rows(&q, None).unwrap(), old(&s, &q, None));
        }
        assert_eq!(s.rows(&Query::parse("zebra"), None).unwrap().len(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
