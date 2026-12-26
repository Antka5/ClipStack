//! Takes what can still be read out of a damaged history, one clip at a time.
//!
//! Every table and index of SQLite is a tree of its own, so what one has lost is often
//! still in another. The fingerprint of a clip tells whether its contents are the ones
//! that were copied: SQLite itself does not notice when only those have changed.

use crate::{
    Capture, Kind, Representation,
    classify::is_image,
    erasing::{CLEARING, cleared},
    hidden::is_hidden,
    store::STEPS,
    text, uti,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Result, Row, params};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// How much goes into the new history at once.
const CLIPS: usize = 100;
const BYTES: usize = 8_000_000;
/// A damaged tree can go round in circles.
const MOST_ROWS: usize = 10_000_000;
/// More than anybody will ever copy: a larger identifier is noise, and SQLite would go on
/// counting from there.
const MOST_IDS: i64 = i32::MAX as i64;

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Rescued {
    pub clips: u64,
    /// Nothing is missing: no clip, and no part of one.
    pub all: bool,
    /// Whether the settings could be read.
    pub settings: bool,
}

/// What the history says of a clip, besides its contents.
struct Facts {
    kind: Kind,
    title: String,
    print: Vec<u8>,
    app_id: Option<String>,
    app_name: Option<String>,
    source_url: Option<String>,
    first_at: i64,
    last_at: i64,
    copies: i64,
    pin: Option<i64>,
    bytes: i64,
    width: Option<u32>,
    height: Option<u32>,
}

impl Facts {
    fn read(r: &Row) -> Result<Facts> {
        Ok(Facts {
            kind: Kind::from_i64(r.get(0)?),
            title: r.get(1)?,
            print: r.get(2)?,
            app_id: r.get(3)?,
            app_name: r.get(4)?,
            source_url: r.get(5)?,
            first_at: r.get(6)?,
            last_at: r.get(7)?,
            copies: r.get(8)?,
            pin: r.get(9)?,
            bytes: r.get(10)?,
            width: r.get(11)?,
            height: r.get(12)?,
        })
    }
}

/// Copies clips and settings into a new history. What cannot be read is left out, and an
/// error means that the new one cannot be written. Nothing changes in the damaged one.
pub(crate) fn rescue(damaged: &Path, new: &mut Connection, now: i64) -> Result<Rescued> {
    let Ok(old) = Connection::open_with_flags(damaged, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return Ok(Rescued::default());
    };
    let (settings, last_too) = settings(&old, new)?;

    let (mut ids, known) = clips(&old);
    let reps = representations(&old);
    let prints = fingerprints(&old);
    ids.extend(reps.keys());
    let found = ids.len();
    ids.retain(|id| (1..MOST_IDS).contains(id));
    let known = known && ids.len() == found;
    // Its row may be lost, and the index still says which one was being overwritten.
    let leaving = "SELECT id FROM clips INDEXED BY sqlite_autoindex_clips_1 WHERE fingerprint = x''";
    if let Ok(id) = old.query_row(leaving, [], |r| r.get(0)) {
        ids.remove(&id);
    }
    // What was being cleared stays out, and there is nothing left to clear.
    let last = match (cleared(&old).unwrap_or(0), last_too) {
        // Settings that can be read, and that say nothing of it: the other one is wrong.
        (_, None) if settings => 0,
        (last, too) => last.max(too.unwrap_or(0)),
    };
    let sure = last_too.is_none_or(|too| too == last) && cleared(&old).is_ok_and(|header| header == last);
    // What a later version of the app has added stays behind.
    let version: i64 = old.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap_or(0);
    let mut done = Rescued { clips: 0, all: known && version <= STEPS.len() as i64, settings };

    let none = BTreeSet::new();
    // For the clips that have lost their date: that of the one before.
    let mut at = now;
    let mut ids = ids.into_iter().peekable();
    while ids.peek().is_some() {
        let tx = new.transaction()?;
        let mut bytes = 0;
        for id in ids.by_ref().take(CLIPS) {
            let parts = reps.get(&id).unwrap_or(&none);
            let (size, whole) = clip(&old, &tx, id, parts, prints.get(&id), id <= last, &mut at)?;
            done.clips += u64::from(size.is_some());
            done.all &= whole;
            bytes += size.unwrap_or(0);
            if bytes > BYTES {
                break;
            }
        }
        tx.commit()?;
    }
    // A new clip never takes the identifier of one that is gone.
    let next = old.query_row("SELECT seq FROM sqlite_sequence WHERE name = 'clips'", [], |r| r.get(0));
    let next = next.ok().filter(|n| (1..MOST_IDS).contains(n)).unwrap_or(0).max(last);
    new.execute("DELETE FROM sqlite_sequence WHERE name = 'clips'", [])?;
    new.execute("INSERT INTO sqlite_sequence SELECT 'clips', MAX(?1, COALESCE(MAX(id), 0)) FROM clips", [next])?;
    // Clearing deletes the damaged files too: none may stay behind with what was cleared.
    // Unless it is not certain which ones those are.
    done.all = if sure { done.all || last > 0 } else { done.all && last == 0 };
    Ok(done)
}

/// Copies one clip, or only if it is pinned when it was `cleared`. Returns how large it is,
/// if it was saved, and whether all of it was. `known` is its fingerprint in the index.
fn clip(
    old: &Connection,
    new: &Connection,
    id: i64,
    reps: &BTreeSet<i64>,
    known: Option<&Vec<u8>>,
    cleared: bool,
    at: &mut i64,
) -> Result<(Option<usize>, bool)> {
    let facts = old
        .prepare_cached(
            "SELECT kind, title, fingerprint, app_id, app_name, source_url, first_at, last_at, copies, pin, bytes,
             width, height FROM clips NOT INDEXED WHERE id = ?1",
        )
        .and_then(|mut st| st.query_row([id], Facts::read));
    // Nor is anything missing without the one that was being overwritten, or the hidden ones,
    // whose contents were never there.
    let empty = |f: &Facts| f.print.is_empty() || is_hidden(&f.print);
    if cleared && !facts.as_ref().is_ok_and(|f| f.pin.is_some()) || facts.as_ref().is_ok_and(empty) {
        return Ok((None, true));
    }
    let mut parts: Vec<(i64, Representation)> = Vec::new();
    for rep in reps {
        let part = old.prepare_cached("SELECT seq, item, uti, data FROM reps WHERE rowid = ?1").and_then(|mut st| {
            st.query_row([rep], |r| {
                Ok((r.get(0)?, Representation { item: r.get(1)?, uti: r.get(2)?, data: r.get(3)? }))
            })
        });
        parts.extend(part.ok());
    }
    let mut whole = parts.len() == reps.len();
    parts.sort_by_key(|(seq, _)| *seq);
    let mut c = Capture { reps: parts.into_iter().map(|(_, r)| r).collect(), ..Capture::default() };

    let Ok(f) = facts else {
        // Only the contents are left. They are the better half.
        let Some((c, kind)) = c.normalize() else { return Ok((None, false)) };
        let mut print = c.fingerprint(kind);
        if let Some(known) = known {
            let written = c.written_fingerprint();
            // It was made from these. Without them it says nothing of what is left, such as a format.
            let told = |r: &Representation| [uti::TEXT, uti::FILE_URL].contains(&&*r.uti) || is_image(&r.uti);
            if c.reps.iter().any(told) && !is_same(&c, &[print, written], known) {
                return Ok((None, false));
            }
            if *known == written {
                print = written;
            }
        }
        let bytes: usize = c.reps.iter().map(|r| r.data.len()).sum();
        let added = new.execute(
            "INSERT OR IGNORE INTO clips(id, kind, title, fingerprint, source_url, first_at, last_at, bytes)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7)",
            params![id, kind as i64, c.title(kind), &print[..], c.source_url, *at, bytes as i64],
        )?;
        if added == 0 {
            return Ok((None, false));
        }
        new.execute("INSERT INTO search VALUES(?1, ?2)", params![id, c.search_text(kind)])?;
        crate::store::fill(new, id, &c)?;
        return Ok((Some(bytes), false));
    };
    if c.reps.is_empty() || !is_same(&c, &[c.fingerprint(f.kind), c.written_fingerprint()], &f.print) {
        return Ok((None, false));
    }
    *at = f.first_at;
    (c.app_id, c.app_name, c.source_url) = (f.app_id, f.app_name, f.source_url);

    let thumb: Option<Vec<u8>> = one(old, "SELECT png FROM thumbs WHERE clip = ?1", id);
    let bytes = c.reps.iter().map(|r| r.data.len()).sum::<usize>() + thumb.as_ref().map_or(0, Vec::len);
    // Something else was there, and nothing else says so.
    whole &= bytes as i64 == f.bytes;
    // Versions up to 0.4.0 have no names.
    let name: Option<String> = one(old, "SELECT name FROM clips WHERE id = ?1", id);
    let added = new.execute(
        "INSERT OR IGNORE INTO clips(id, kind, title, fingerprint, app_id, app_name, app_folded, source_url, first_at,
         last_at, copies, pin, bytes, width, height, name, name_folded)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)",
        params![
            id,
            f.kind as i64,
            f.title,
            f.print,
            c.app_id,
            c.app_name,
            c.app_name.as_deref().map(text::fold),
            c.source_url,
            f.first_at,
            f.last_at,
            f.copies,
            f.pin,
            bytes as i64,
            f.width,
            f.height,
            name,
            name.as_deref().map(text::fold),
        ],
    )?;
    if added == 0 {
        return Ok((None, false));
    }
    // An image is also found by every page it came from, and only this knows them.
    let folded = one(old, "SELECT folded FROM search WHERE clip = ?1", id).filter(|_| f.kind == Kind::Image);
    new.execute("INSERT INTO search VALUES(?1, ?2)", params![id, folded.unwrap_or_else(|| c.search_text(f.kind))])?;
    if let Some(png) = thumb {
        new.execute("INSERT INTO thumbs VALUES(?1, ?2)", params![id, png])?;
    }
    // One that is missing is read again.
    if let Some(found) = one::<String>(old, "SELECT text FROM texts WHERE clip = ?1", id) {
        let folded = text::fold(text::prefix(&found, text::SEARCH_CHARS));
        new.execute("INSERT INTO texts VALUES(?1, 1, ?2, ?3)", params![id, folded, found])?;
    }
    crate::store::fill(new, id, &c)?;
    Ok((Some(bytes), whole))
}

/// Whether these contents, which have these fingerprints, are those that had `known`.
fn is_same(c: &Capture, prints: &[[u8; 32]], known: &[u8]) -> bool {
    // Up to 0.3.0 the fingerprint of several items was made in another way.
    prints.iter().any(|p| p == known) || c.reps.iter().any(|r| r.item != 0)
}

/// A value of a clip, if it is there and can be read.
fn one<T: rusqlite::types::FromSql>(old: &Connection, sql: &str, id: i64) -> Option<T> {
    let found = old.prepare_cached(sql).and_then(|mut st| st.query_row([id], |r| r.get::<_, Option<T>>(0)).optional());
    found.ok().flatten().flatten()
}

/// Every clip that something still knows of, and whether that must be all of them.
fn clips(old: &Connection) -> (BTreeSet<i64>, bool) {
    let (mut ids, mut known) = (BTreeSet::new(), false);
    for from in ["NOT INDEXED ORDER BY id", "INDEXED BY clips_by_time ORDER BY last_at"] {
        for order in ["", " DESC"] {
            known |= scan(old, &format!("SELECT id FROM clips {from}{order}"), |r| {
                ids.insert(r.get(0)?);
                Ok(())
            });
        }
    }
    (ids, known)
}

/// The fingerprint of each clip, for those that have lost their row.
fn fingerprints(old: &Connection) -> BTreeMap<i64, Vec<u8>> {
    let mut all = BTreeMap::new();
    let sql = "SELECT id, fingerprint FROM clips INDEXED BY sqlite_autoindex_clips_1 ORDER BY fingerprint";
    for order in ["", " DESC"] {
        scan(old, &format!("{sql}{order}"), |r| {
            all.entry(r.get(0)?).or_insert(r.get(1)?);
            Ok(())
        });
    }
    all
}

/// Where the contents of each clip are.
fn representations(old: &Connection) -> BTreeMap<i64, BTreeSet<i64>> {
    let mut all: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
    for from in ["NOT INDEXED ORDER BY rowid", "INDEXED BY sqlite_autoindex_reps_1 ORDER BY clip"] {
        for order in ["", " DESC"] {
            scan(old, &format!("SELECT clip, rowid FROM reps {from}{order}"), |r| {
                all.entry(r.get(0)?).or_default().insert(r.get(1)?);
                Ok(())
            });
        }
    }
    all
}

/// Copies the settings, with what the storage keeps next to them. Returns whether all
/// of them were there, and apart the last clip that was cleared.
fn settings(old: &Connection, new: &Connection) -> Result<(bool, Option<i64>)> {
    let (mut pairs, mut all) = (BTreeMap::<String, String>::new(), false);
    for order in ["", " DESC"] {
        all |= scan(old, &format!("SELECT key, value FROM settings ORDER BY key{order}"), |r| {
            pairs.insert(r.get(0)?, r.get(1)?);
            Ok(())
        });
    }
    let last = pairs.remove(CLEARING).map(|last| last.parse().unwrap_or(0));
    for (key, value) in pairs {
        new.execute("INSERT OR REPLACE INTO settings VALUES(?1, ?2)", [key, value])?;
    }
    Ok((all, last))
}

/// Goes through the rows up to the first that cannot be read. Returns whether there was
/// none. A row that makes no sense is skipped.
fn scan(old: &Connection, sql: &str, mut row: impl FnMut(&Row) -> Result<()>) -> bool {
    let Ok(mut st) = old.prepare(sql) else { return false };
    let Ok(mut rows) = st.query([]) else { return false };
    let mut all = true;
    for _ in 0..MOST_ROWS {
        match rows.next() {
            Ok(Some(r)) => all &= row(r).is_ok(),
            Ok(None) => return all,
            Err(_) => return false,
        }
    }
    false
}
