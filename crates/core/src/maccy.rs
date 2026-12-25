//! Reads the history of Maccy, one clip at a time, and stores what is worth keeping.
//!
//! The file belongs to another app: it is only read, and nothing in it is taken for
//! granted. Its tables are those that Core Data makes for Maccy 2.

use crate::store::{Thumbnail, add, call, disk_error, fill, forget_cleared, pin};
use crate::{
    Capture, Kind, Representation, Settings, Store,
    classify::{is_image, keeps_passwords},
    store::DAY_MS,
    text, uti,
};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Result, Row, Transaction, TransactionBehavior, params};
use std::collections::HashMap;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// Core Data counts the seconds from 2001.
const FROM_2001: f64 = 978_307_200.0;
/// More than any name or type needs. Contents have a limit of their own.
const MOST_WORDS: usize = 100_000;

/// Why nothing can be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closed {
    /// There is no history.
    Missing,
    /// macOS does not let us look.
    Refused,
    /// It is not made as we know it.
    Unknown,
}

/// A clip of Maccy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub capture: Capture,
    pub kind: Kind,
    /// Maccy has none: it is for whoever can draw.
    pub thumb: Option<Thumbnail>,
    pub first_at: i64,
    pub last_at: i64,
    pub copies: i64,
    pub pinned: bool,
    /// Given by hand.
    pub name: Option<String>,
}

impl Found {
    pub fn bytes(&self) -> usize {
        self.capture.reps.iter().map(|r| r.data.len()).sum::<usize>() + self.thumb.as_ref().map_or(0, |t| t.png.len())
    }
}

/// How many clips stay in Maccy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Left {
    /// Passwords, keys and cards.
    pub private: u64,
    /// Those that would not be kept here: for their app, age, size or kind.
    pub unwanted: u64,
}

pub struct Maccy {
    db: Connection,
    file: PathBuf,
}

impl Maccy {
    /// The first look at the folder of Maccy. macOS may ask the user, and waits for the answer.
    pub fn open(file: &Path) -> std::result::Result<Maccy, Closed> {
        // SQLite does not tell one reason from another.
        if let Err(e) = std::fs::File::open(file) {
            return Err(if e.kind() == ErrorKind::NotFound { Closed::Missing } else { Closed::Refused });
        }
        let db = connect(file).map_err(|_| Closed::Unknown)?;
        let maccy = Maccy { db, file: file.into() };
        // Everything that is needed is there, or nothing begins.
        let known = [ORDER, ITEM, PARTS, VALUE].iter().try_for_each(|sql| maccy.db.prepare(sql).map(drop));
        known.map_err(|_| Closed::Unknown)?;
        Ok(maccy)
    }

    /// What it takes on the disk.
    pub fn bytes(&self) -> u64 {
        ["", "-wal"].iter().filter_map(|end| std::fs::metadata(with_end(&self.file, end)).ok()).map(|m| m.len()).sum()
    }

    /// Hands over the clips that these settings would keep, the pinned ones first and then from
    /// the most recent. Stops when `give` says no. `known` tells a picture from something else,
    /// and a clip larger than `most` is left out.
    pub fn read(
        &self,
        s: &Settings,
        now: i64,
        most: usize,
        known: fn(&[u8]) -> bool,
        mut give: impl FnMut(Found) -> bool,
    ) -> Result<Left> {
        let mut left = Left::default();
        // Only their numbers: with a reading open for long, Maccy could not tidy up its file.
        let ids: Vec<i64> = self.db.prepare(ORDER)?.query_map([], |r| r.get(0))?.collect::<Result<_>>()?;
        for id in ids {
            match self.clip(id, s, now, most, known)? {
                Verdict::Keep(found) => {
                    if !give(*found) {
                        break;
                    }
                }
                Verdict::Private => left.private += 1,
                Verdict::Unwanted => left.unwanted += 1,
                Verdict::Gone => {}
            }
        }
        Ok(left)
    }

    fn clip(&self, id: i64, s: &Settings, now: i64, most: usize, known: fn(&[u8]) -> bool) -> Result<Verdict> {
        let item = self.db.prepare_cached(ITEM)?.query_row([id], |r| {
            let at = |n: usize| -> Result<Option<i64>> {
                let seconds: Option<f64> = r.get(n)?;
                Ok(seconds.map(|t| ((t + FROM_2001) * 1000.0) as i64).filter(|t| *t > 0))
            };
            Ok((words(r, 0)?, at(1)?, at(2)?, r.get::<_, Option<i64>>(3)?, words(r, 4)?, words(r, 5)?))
        });
        let Some((app_id, first, last, copies, pin, title)) = item.optional()? else { return Ok(Verdict::Gone) };
        let parts: Vec<(i64, String, i64)> = self
            .db
            .prepare_cached(PARTS)?
            .query_map([id], |r| Ok((r.get(0)?, words(r, 1)?.unwrap_or_default(), r.get(2)?)))?
            .collect::<Result<_>>()?;
        if parts.iter().any(|(_, t, _)| uti::PRIVATE.contains(&&**t)) {
            return Ok(Verdict::Private);
        }
        if app_id.as_ref().is_some_and(|id| s.ignored_apps.contains(id)) {
            return Ok(Verdict::Unwanted);
        }

        // Maccy does not say which item a content is of. The second of a kind is of the second.
        let mut seen: HashMap<&str, u32> = HashMap::new();
        let mut parts: Vec<(u32, usize, i64, &str, usize)> = parts
            .iter()
            .filter_map(|(part, uti, size)| {
                let wanted = [uti::CHROMIUM_SOURCE].into_iter().chain(uti::STORED);
                let order = wanted.into_iter().position(|t| t == uti)?;
                let nth = seen.entry(uti).or_default();
                *nth += 1;
                Some((*nth - 1, order, *part, uti.as_str(), usize::try_from(*size).unwrap_or(0)))
            })
            .collect();
        parts.sort_unstable();
        // The picture that Finder adds to a file is its icon.
        let icon = app_id.as_deref() == Some("com.apple.finder") && parts.iter().any(|p| p.3 == uti::FILE_URL);

        let mut c = Capture { app_id, ..Capture::default() };
        let mut total = 0;
        for (item, _, part, uti, size) in parts {
            // One format of each picture is enough, and the best one comes first.
            let has_image = || c.reps.iter().any(|r| r.item == item && is_image(&r.uti));
            if is_image(uti) && (icon || !s.save_images || has_image()) {
                continue;
            }
            if size > most - total {
                return Ok(Verdict::Unwanted);
            }
            let data: Option<Vec<u8>> = self
                .db
                .prepare_cached(VALUE)?
                .query_row([part], |r| Ok(bytes(r.get_ref(0)?).map(<[u8]>::to_vec)))
                .optional()?
                .flatten();
            let Some(data) = data.filter(|d| !is_image(uti) || known(d)) else { continue };
            if uti == uti::CHROMIUM_SOURCE && keeps_passwords(&data) {
                return Ok(Verdict::Private);
            }
            total += data.len();
            c.reps.push(Representation { item, uti: uti.into(), data });
        }

        let Some((capture, kind)) = c.normalize() else { return Ok(Verdict::Unwanted) };
        let pinned = pin.is_some_and(|p| !p.is_empty());
        // Whoever pinned something wants it, whatever it is.
        if !pinned && is_secret(&capture, s) {
            return Ok(Verdict::Private);
        }
        let last_at = last.or(first).unwrap_or(now).min(now);
        let days = match kind {
            Kind::Image => s.image_days,
            Kind::File => s.file_days,
            Kind::Text | Kind::Link => s.text_days,
        };
        let old = days > 0 && last_at < now.saturating_sub(i64::from(days) * DAY_MS);
        if kind == Kind::File && !s.save_files || old && !pinned {
            return Ok(Verdict::Unwanted);
        }
        let name = title.filter(|t| pinned && is_name(t, &capture, kind));
        let (first_at, copies) = (first.unwrap_or(last_at).min(last_at), copies.unwrap_or(1).clamp(1, i32::MAX.into()));
        Ok(Verdict::Keep(Box::new(Found { capture, kind, thumb: None, first_at, last_at, copies, pinned, name })))
    }
}

enum Verdict {
    Keep(Box<Found>),
    Private,
    Unwanted,
    /// Deleted a moment ago.
    Gone,
}

/// Pinned clips by their key, letters first, as Maccy has them. Then the most recent.
const ORDER: &str = "SELECT Z_PK FROM ZHISTORYITEM ORDER BY COALESCE(ZPIN, '') = '',
    CASE WHEN ZPIN <> '' THEN ZPIN NOT GLOB '[a-zA-Z]*' END, NULLIF(ZPIN, ''), ZLASTCOPIEDAT DESC, Z_PK DESC";
const ITEM: &str = "SELECT ZAPPLICATION, CAST(ZFIRSTCOPIEDAT AS REAL), CAST(ZLASTCOPIEDAT AS REAL),
    CAST(ZNUMBEROFCOPIES AS INTEGER), ZPIN, ZTITLE FROM ZHISTORYITEM WHERE Z_PK = ?1";
/// The length is known without reading what may be a hundred megabytes.
const PARTS: &str = "SELECT Z_PK, ZTYPE, COALESCE(octet_length(ZVALUE), 0) FROM ZHISTORYITEMCONTENT
    WHERE ZITEM = ?1 ORDER BY Z_PK";
const VALUE: &str = "SELECT ZVALUE FROM ZHISTORYITEMCONTENT WHERE Z_PK = ?1";

fn connect(file: &Path) -> Result<Connection> {
    let mut flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = if with_end(file, "-wal").exists() {
        Connection::open_with_flags(file, flags)?
    } else {
        // Without its log a history cannot be opened just to be read, unless SQLite is told that
        // nobody is changing it. With one, this would miss the last copies.
        let path = file.as_os_str().as_bytes().iter().map(|b| match b {
            b if b.is_ascii_alphanumeric() || b"/-_.".contains(b) => char::from(*b).to_string(),
            b => format!("%{b:02X}"),
        });
        flags |= OpenFlags::SQLITE_OPEN_URI;
        Connection::open_with_flags(format!("file:{}?immutable=1", path.collect::<String>()), flags)?
    };
    db.execute_batch("PRAGMA trusted_schema = OFF; PRAGMA cache_size = -1024;")?;
    Ok(db)
}

fn with_end(file: &Path, end: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(end);
    name.into()
}

fn bytes(v: ValueRef<'_>) -> Option<&[u8]> {
    match v {
        ValueRef::Text(b) | ValueRef::Blob(b) => Some(b),
        _ => None,
    }
}

/// A short text, also when it is not quite one.
fn words(r: &Row, n: usize) -> Result<Option<String>> {
    let short = bytes(r.get_ref(n)?).filter(|b| b.len() < MOST_WORDS);
    Ok(short.map(|b| String::from_utf8_lossy(b).into_owned()))
}

/// Whether a title was written by hand. Maccy makes its own from the beginning of the text,
/// with signs in place of some spaces, and takes away the middle of a long one.
fn is_name(title: &str, c: &Capture, kind: Kind) -> bool {
    let bare = |s: &str| {
        let real = |c: &char| !c.is_whitespace() && !c.is_control() && !text::is_invisible(*c) && !"·⏎⇥".contains(*c);
        s.replace("file://", "").chars().filter(real).collect::<String>()
    };
    if text::title(title).is_empty() {
        return false;
    }
    let begins = title.split("...").next().unwrap_or_default();
    let whole = match kind {
        // For a picture it is the text in it, usually on many lines.
        Kind::Image => return !title.trim().contains('\n'),
        Kind::File => c.files().join(""),
        Kind::Text | Kind::Link => c.text().map(String::from).or_else(|| c.markup_text()).unwrap_or_default(),
    };
    !bare(&whole).starts_with(&bare(begins))
}

fn is_secret(_: &Capture, _: &Settings) -> bool {
    false
}

impl Store {
    /// Stores some clips of Maccy, all of them or none. One that is here already stays as it is,
    /// and gets the pin and the name if it had none. With `most` bytes of unpinned clips there is
    /// no room for more: those already here never leave it to these. Returns how many are new,
    /// and how many did not fit.
    pub fn import(&mut self, clips: &[Found], most: Option<u64>) -> Result<(u64, u64)> {
        let r = self.try_import(clips, most);
        self.noting(r)
    }

    fn try_import(&mut self, clips: &[Found], most: Option<u64>) -> Result<(u64, u64)> {
        // The space kept for erasing is not for this.
        if self.is_full() {
            return Err(disk_error(ErrorKind::StorageFull.into()));
        }
        let (there, clearing) = (self.there("clips"), self.clearing.get());
        let most = most.map_or(i64::MAX, |m| i64::try_from(m).unwrap_or(i64::MAX));
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let sum = format!("SELECT COALESCE(SUM(bytes), 0) FROM clips WHERE pin IS NULL AND {there}");
        let mut used: i64 = tx.query_row(&sum, [], |r| r.get(0))?;
        let (mut new, mut over) = (0, 0);
        for f in clips {
            let print = f.capture.fingerprint(f.kind);
            forget_cleared(&tx, &print, clearing)?;
            let old = "SELECT id FROM clips WHERE fingerprint = ?1";
            let id = match tx.query_row(old, [&print[..]], |r| r.get(0)).optional()? {
                Some(id) => id,
                None => {
                    let bytes = f.bytes();
                    if !f.pinned {
                        if used.saturating_add(bytes as i64) > most {
                            over += 1;
                            continue;
                        }
                        used += bytes as i64;
                    }
                    new += 1;
                    add_found(&tx, f, &print, bytes)?
                }
            };
            if f.pinned {
                pin(&tx, id, &there)?;
                let named = "SELECT name IS NOT NULL FROM clips WHERE id = ?1";
                if let Some(name) = &f.name
                    && !tx.query_row(named, [id], |r| r.get(0))?
                {
                    call(&tx, id, name, &there)?;
                }
            }
        }
        tx.commit()?;
        Ok((new, over))
    }
}

fn add_found(tx: &Transaction, f: &Found, print: &[u8], bytes: usize) -> Result<i64> {
    let id = add(tx, &f.capture, f.kind, f.thumb.as_ref(), print, bytes, f.last_at)?;
    tx.execute("UPDATE clips SET first_at = ?2, copies = ?3 WHERE id = ?1", params![id, f.first_at, f.copies])?;
    fill(tx, id, &f.capture)?;
    Ok(id)
}
