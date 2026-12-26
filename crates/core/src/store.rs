//! The history on disk. The app only ever keeps row identifiers in memory and
//! asks for the rest when a row becomes visible.

use crate::erasing::{Expired, RESERVE, give_reserve};
use crate::hidden::{self, Hidden};
use crate::{
    Capture, Kind, Query, Representation, Settings, Sum,
    classify::is_image,
    finding,
    rescue::{Rescued, rescue},
    secrets::{Secret, Sort},
    text,
};
use rusqlite::{Connection, MAIN_DB, OptionalExtension, Result, TransactionBehavior, params};
use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::fs::{OpenOptions, Permissions};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How many times the list was read.
#[cfg(feature = "self-test")]
pub static READS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// What an error says when there is no room left on the disk.
pub const FULL: rusqlite::ErrorCode = rusqlite::ErrorCode::DiskFull;
pub(crate) const DAY_MS: i64 = 86_400_000;
/// More than this between two checks of the limits, and the clock may be wrong.
const LONGEST_GAP_MS: i64 = 30 * DAY_MS;
/// How long a damaged history is kept.
pub(crate) const DAMAGED_MS: i64 = 30 * DAY_MS;
/// An image that could not be read this many times is left alone.
const MAX_TRIES: u32 = 3;

/// What each version of the history adds to the one before. A history of version 1
/// goes through all of them but the first.
///
/// Those already released never change. The versions before must be able to use what
/// a new one leaves, for whoever goes back: they fill `reps`, `search` and `thumbs`
/// without naming the columns, so only `clips` can have more of them.
pub(crate) const STEPS: [&str; 3] = [
    "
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
",
    // Away from `search`, which is written again when the contents change.
    "
ALTER TABLE clips ADD COLUMN name TEXT;
ALTER TABLE clips ADD COLUMN name_folded TEXT;
",
    // The text inside an image: empty when there is none, nothing when it could not be
    // read. Away from `search`, which is written again when the contents change.
    "
CREATE TABLE texts(
    clip INTEGER PRIMARY KEY REFERENCES clips(id) ON DELETE CASCADE,
    tries INTEGER NOT NULL,
    folded TEXT,
    text TEXT
);
",
];

pub struct Store {
    pub(crate) db: Connection,
    /// Whether what was deleted may still be in the log, because somebody was reading,
    /// now or in the last run.
    pub(crate) log_left: Cell<bool>,
    /// The last clip of those being cleared, or 0.
    pub(crate) clearing: Cell<i64>,
    /// The large clip that is being overwritten, or 0.
    pub(crate) leaving: Cell<i64>,
    /// How much of a large content is already zeros: its row, and the bytes.
    pub(crate) wiped: Cell<Option<(i64, i64)>>,
    pub(crate) expired: RefCell<Option<Expired>>,
    /// Something could not be read or written because the file is damaged.
    damaged: Cell<bool>,
    /// There may be hidden clips.
    pub(crate) holds: Cell<bool>,
}

/// Small preview made when the image was copied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thumbnail {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// A picture that is read a piece at a time: all together, a photo of 30 MB takes more
/// than 10 ms.
#[derive(Default)]
pub struct Pieces {
    pub data: Vec<u8>,
    /// Of all of it, as it was for the first piece.
    length: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inserted {
    pub id: i64,
    /// False when an existing clip was moved to the top instead.
    pub new: bool,
}

/// The little the list needs to know about every clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: i64,
    pub last_at: i64,
    pub pinned: bool,
}

/// Details of one clip, without its contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    pub id: i64,
    pub kind: Kind,
    pub title: String,
    /// Given by the user, to be shown in place of the title.
    pub name: Option<String>,
    pub app_id: Option<String>,
    pub app_name: Option<String>,
    pub source_url: Option<String>,
    pub first_at: i64,
    pub last_at: i64,
    pub copies: u32,
    pub pinned: bool,
    pub bytes: u64,
    pub size: Option<(u32, u32)>,
    /// It has a key or a card number, and is only in memory. The title is made of dots.
    pub hidden: Option<Hidden>,
}

/// How long and how much to keep. Pinned clips are never touched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Retention {
    pub text_days: Option<u32>,
    pub image_days: Option<u32>,
    pub file_days: Option<u32>,
    pub max_bytes: Option<u64>,
}

impl From<&Settings> for Retention {
    fn from(s: &Settings) -> Self {
        let some = |n: u32| (n > 0).then_some(n);
        Retention {
            text_days: some(s.text_days),
            image_days: some(s.image_days),
            file_days: some(s.file_days),
            max_bytes: some(s.max_mb).map(|m| u64::from(m) * 1_000_000),
        }
    }
}

/// What became of a damaged history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovered {
    /// How many clips are in the new one.
    pub clips: u64,
    /// The damaged file, kept for a while because something in it could not be read. With
    /// nothing missing it is gone.
    pub kept: Option<PathBuf>,
    /// Whether there still are settings, from the file or from elsewhere.
    pub settings: bool,
}

impl Recovered {
    /// Until when the damaged file stays, if it was set aside at this moment.
    pub fn until(at: i64) -> i64 {
        at + DAMAGED_MS
    }
}

/// What stays on the disk when the app is removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keep {
    pub history: bool,
    pub settings: bool,
}

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        // Only for the user, also in a copy of the folder. SQLite gives the same
        // permissions to the files it adds.
        let new = OpenOptions::new().write(true).create_new(true).mode(0o600).open(path).is_ok();
        for (_, file) in files(path) {
            let _ = std::fs::set_permissions(file, Permissions::from_mode(0o600));
        }
        let open = || Store::prepare(Connection::open(path)?);
        let opened = open().or_else(|e| if give_reserve(path, &e) { open() } else { Err(e) });
        if new && opened.is_err() && is_empty(path) {
            // The next time it would look like one that has lost everything.
            let _ = std::fs::remove_file(path);
        }
        opened
    }

    pub fn in_memory() -> Result<Store> {
        Store::prepare(Connection::open_in_memory()?)
    }

    /// Opens the history. From a damaged one it takes what can be read, and then `settings`
    /// is asked for the last ones that were written somewhere else.
    pub fn open_or_recover(
        path: &Path,
        now: i64,
        settings: impl FnOnce() -> Option<Settings>,
    ) -> Result<(Store, Option<Recovered>)> {
        if path.with_extension(READY).exists() {
            // Stopped just before the end, the last time.
            put_in_place(path)?;
        }
        // Or halfway. It is full of clips that nobody would ever delete from there.
        remove_unfinished(path)?;
        if is_empty(path) {
            // SQLite would take it for a new one, and the app would begin from nothing.
            return Store::recover(path, now, settings().as_ref()).map(|(s, r)| (s, Some(r)));
        }
        // Without the settings the app cannot begin.
        match Store::open(path).and_then(|s| s.settings().map(|_| s)) {
            Err(e) if is_damage(&e) => Store::recover(path, now, settings().as_ref()).map(|(s, r)| (s, Some(r))),
            other => other.map(|s| (s, None)),
        }
    }

    /// Makes a new history with what can be read of a damaged one, which nobody must have
    /// open. The old file stays aside only if something is missing. After an error, or if
    /// the app is stopped halfway, it is still in its place.
    ///
    /// `settings` win over those in the file, which may have been spoiled too.
    pub fn recover(path: &Path, now: i64, settings: Option<&Settings>) -> Result<(Store, Recovered)> {
        let partial = path.with_extension(PARTIAL);
        let found = remove_with_log(&partial).and_then(|()| {
            let mut new = Store::open(&partial)?;
            let found = if is_empty(path) { Rescued::default() } else { rescue(path, &mut new.db, now)? };
            settings.map_or(Ok(()), |s| new.save_settings(s))?;
            // All of it in one file, which can be moved.
            new.empty_log_left()?;
            new.db.close().map_err(|(_, e)| e)?;
            Ok(found)
        });
        let found = found.inspect_err(|_| drop(remove_with_log(&partial)))?;
        let kept = (!found.all).then(|| path.with_extension(format!("damaged-{now}.sqlite")));
        if let Some(aside) = &kept {
            let used = |end: &str| end.is_empty() || std::fs::metadata(with_end(path, end)).is_ok_and(|m| m.len() > 0);
            for end in ["", "-wal"].into_iter().filter(|end| used(end)) {
                let (from, to) = (with_end(path, end), with_end(aside, end));
                std::fs::hard_link(&from, &to).or_else(|_| std::fs::copy(&from, &to).map(drop)).map_err(disk_error)?;
            }
        }
        // From here on the new one is the good one.
        std::fs::rename(&partial, path.with_extension(READY)).map_err(disk_error)?;
        put_in_place(path)?;
        Ok((Store::open(path)?, Recovered { clips: found.clips, kept, settings: found.settings || settings.is_some() }))
    }

    /// False once the app has given its folder back, to be uninstalled.
    pub fn is_on_disk(&self) -> bool {
        self.path().is_some()
    }

    pub(crate) fn path(&self) -> Option<&Path> {
        self.db.path().filter(|p| !p.is_empty()).map(Path::new)
    }

    /// Whether the file turned out to be damaged since it was opened. It can be only a part
    /// of it, so nothing says so before that part is needed.
    pub fn is_damaged(&self) -> bool {
        self.damaged.get()
    }

    /// Remembers that the file is damaged, if that is the error.
    pub(crate) fn noting<T>(&self, r: Result<T>) -> Result<T> {
        r.inspect_err(|e| self.damaged.set(self.damaged.get() || is_damage(e)))
    }

    fn prepare(mut db: Connection) -> Result<Store> {
        db.execute_batch(
            "PRAGMA auto_vacuum = INCREMENTAL;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA checkpoint_fullfsync = ON;
             PRAGMA foreign_keys = ON;
             PRAGMA secure_delete = ON;
             PRAGMA cache_size = -1024;
             PRAGMA journal_size_limit = 1000000;",
        )?;
        upgrade(&mut db)?;
        finding::index(&db);
        db.execute_batch(hidden::TABLES)?;
        db.set_prepared_statement_cache_capacity(12);
        let store = Store {
            db,
            log_left: Cell::new(true),
            clearing: Cell::default(),
            leaving: Cell::default(),
            wiped: Cell::default(),
            expired: RefCell::default(),
            damaged: Cell::default(),
            holds: Cell::default(),
        };
        store.resume_erasing()?;
        // Rows of dots from a crash. With a full disk or a locked file they go later.
        let _ = store.forget_hidden();
        Ok(store)
    }

    /// Stores a normalized capture. Copying the same thing again moves the clip
    /// to the top, counts the copy and keeps the pin, the name and the text read in an
    /// image.
    pub fn insert(&mut self, c: &Capture, kind: Kind, thumb: Option<&Thumbnail>, now: i64) -> Result<Inserted> {
        self.insert_late(c, kind, thumb, now, &[])
    }

    /// The same for a copy that took a while to read. `newer` are the clips that were
    /// copied or used after it: if it is one of those it is only counted, because what they
    /// say is more recent.
    pub fn insert_late(
        &mut self,
        c: &Capture,
        kind: Kind,
        thumb: Option<&Thumbnail>,
        now: i64,
        newer: &[i64],
    ) -> Result<Inserted> {
        let r = self.try_insert(c, kind, thumb, now, newer);
        self.noting(r)
    }

    fn try_insert(
        &mut self,
        c: &Capture,
        kind: Kind,
        thumb: Option<&Thumbnail>,
        now: i64,
        newer: &[i64],
    ) -> Result<Inserted> {
        let print = c.fingerprint(kind);
        let bytes = c.reps.iter().map(|r| r.data.len()).sum::<usize>() + thumb.map_or(0, |t| t.png.len());
        if self.is_full() {
            return Err(disk_error(std::io::ErrorKind::StorageFull.into()));
        }
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        forget_cleared(&tx, &print, self.clearing.get())?;
        let old: Option<i64> =
            tx.query_row("SELECT id FROM clips WHERE fingerprint = ?1", [&print[..]], |r| r.get(0)).optional()?;
        let id = match old {
            Some(id) if newer.contains(&id) => {
                tx.execute("UPDATE clips SET copies = copies + 1 WHERE id = ?1", [id])?;
                tx.commit()?;
                return Ok(Inserted { id, new: false });
            }
            Some(id) => {
                tx.execute(
                    "UPDATE clips SET last_at = ?2, copies = copies + 1, bytes = ?3, app_id = ?4, app_name = ?5,
                     app_folded = ?6, source_url = COALESCE(?7, source_url) WHERE id = ?1",
                    params![
                        id,
                        now,
                        bytes as i64,
                        c.app_id,
                        c.app_name,
                        c.app_name.as_deref().map(crate::text::fold),
                        c.source_url
                    ],
                )?;
                tx.execute("DELETE FROM reps WHERE clip = ?1", [id])?;
                if kind == Kind::Image {
                    // It may come from another page this time, or have another file name.
                    tx.execute(
                        "UPDATE search SET folded = folded || char(10) || ?2 WHERE clip = ?1 AND instr(folded, ?2) = 0",
                        params![id, c.search_text(kind)],
                    )?;
                }
                id
            }
            None => add(&tx, c, kind, &Words::of(c, kind), thumb, &print, bytes, now)?,
        };
        fill(&tx, id, c)?;
        hidden::drop_twin(&tx, &print)?;
        tx.commit()?;
        Ok(Inserted { id, new: old.is_none() })
    }

    /// Stores a text that nobody copied, after the other pinned clips, with a name unless it
    /// is empty. If it is there already, that clip gets the pin and the name, and nothing
    /// else changes. All of it is done, or nothing is.
    pub fn insert_pinned(&mut self, c: &Capture, kind: Kind, name: &str, now: i64) -> Result<Inserted> {
        let r = self.try_insert_pinned(c, kind, name, now);
        self.noting(r)
    }

    fn try_insert_pinned(&mut self, c: &Capture, kind: Kind, name: &str, now: i64) -> Result<Inserted> {
        let bytes = c.reps.iter().map(|r| r.data.len()).sum::<usize>();
        if self.is_full() {
            return Err(disk_error(std::io::ErrorKind::StorageFull.into()));
        }
        let there = self.there("clips");
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for print in [c.fingerprint(kind), c.written_fingerprint()] {
            forget_cleared(&tx, &print, self.clearing.get())?;
        }
        let (old, print) = same_text(&tx, c, kind, 0)?;
        let id = match old {
            Some(id) => id,
            None => {
                let id = add(&tx, c, kind, &Words::of(c, kind), None, &print, bytes, now)?;
                fill(&tx, id, c)?;
                id
            }
        };
        pin(&tx, id, &there)?;
        if !text::title(name).is_empty() {
            call(&tx, id, name, &there)?;
        }
        hidden::drop_twin(&tx, &c.fingerprint(kind))?;
        tx.commit()?;
        Ok(Inserted { id, new: old.is_none() })
    }

    /// Puts another text in a clip, which keeps its place, its pin and where it came
    /// from. False when the clip is not there any more, or was cleared. An error means that nothing changed.
    pub fn rewrite(&mut self, id: i64, c: &Capture, kind: Kind) -> Result<bool> {
        let r = self.try_rewrite(id, c, kind);
        self.noting(r)
    }

    fn try_rewrite(&mut self, id: i64, c: &Capture, kind: Kind) -> Result<bool> {
        let bytes = c.reps.iter().map(|r| r.data.len()).sum::<usize>();
        let there = format!("SELECT EXISTS(SELECT 1 FROM clips WHERE id = ?1 AND {})", self.there("clips"));
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !tx.query_row(&there, [id], |r| r.get::<_, bool>(0))? {
            return Ok(false);
        }
        for print in [c.fingerprint(kind), c.written_fingerprint()] {
            forget_cleared(&tx, &print, self.clearing.get())?;
        }
        let (twin, print) = same_text(&tx, c, kind, id)?;
        join_twin(&tx, id, twin)?;
        hidden::drop_twin(&tx, &c.fingerprint(kind))?;
        tx.execute(
            "UPDATE clips SET kind = ?2, title = ?3, fingerprint = ?4, bytes = ?5 WHERE id = ?1",
            params![id, kind as i64, c.title(kind), &print[..], bytes as i64],
        )?;
        tx.execute("UPDATE search SET folded = ?2 WHERE clip = ?1", params![id, c.search_text(kind)])?;
        tx.execute("DELETE FROM reps WHERE clip = ?1", [id])?;
        fill(&tx, id, c)?;
        tx.commit()?;
        // The text is written, whatever happens here. The next deletion cleans up again.
        let _ = self.reclaim();
        Ok(true)
    }

    /// Clips matching the search, pinned first, then most recent. `kind` is the
    /// filter chosen with the mouse and wins over the one typed in the query.
    pub fn rows(&self, q: &Query, kind: Option<Kind>) -> Result<Vec<Row>> {
        #[cfg(feature = "self-test")]
        READS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let r = self.read_rows(q, kind, || ());
        self.noting(r)
    }

    pub fn clip(&self, id: i64) -> Result<Option<Clip>> {
        match self.read_clip(id) {
            // Only a damaged list can still have one that is not there.
            Ok(None) => self.has(id).map(|_| None),
            r => self.noting(r),
        }
    }

    fn read_clip(&self, id: i64) -> Result<Option<Clip>> {
        self.db
            .prepare_cached(&format!(
                "SELECT id, kind, title, app_id, app_name, source_url, first_at, last_at, copies,
                 pin IS NOT NULL, bytes, width, height, name, until, card, tail, lines
                 FROM clips LEFT JOIN held ON clip = id WHERE id = ?1 AND {}",
                self.there("clips")
            ))?
            .query_row([id], |r| {
                let (w, h): (Option<u32>, Option<u32>) = (r.get(11)?, r.get(12)?);
                let until: Option<i64> = r.get(14)?;
                let hidden = match until {
                    Some(until) => {
                        let sort = if r.get(15)? { Sort::Card } else { Sort::Key };
                        Some(Hidden { until, secret: Secret { sort, tail: r.get(16)?, lines: r.get(17)? } })
                    }
                    None => None,
                };
                let title: String = r.get(2)?;
                let tail = hidden.as_ref().and_then(|h| h.secret.tail.as_deref()).unwrap_or_default();
                Ok(Clip {
                    id: r.get(0)?,
                    kind: Kind::from_i64(r.get(1)?),
                    title: title + tail,
                    name: r.get(13)?,
                    app_id: r.get(3)?,
                    app_name: r.get(4)?,
                    source_url: r.get(5)?,
                    first_at: r.get(6)?,
                    last_at: r.get(7)?,
                    copies: r.get(8)?,
                    pinned: r.get(9)?,
                    bytes: r.get::<_, i64>(10)? as u64,
                    size: w.zip(h),
                    hidden,
                })
            })
            .optional()
    }

    /// Of the clips that are still there.
    pub fn sum(&self, ids: &[i64]) -> Result<Sum> {
        let mut sum = Sum::default();
        let sql = format!("SELECT kind, pin IS NOT NULL, bytes FROM clips WHERE id = ?1 AND {}", self.there("clips"));
        let mut clip = self.db.prepare_cached(&sql)?;
        for id in ids {
            let found = clip.query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)?))).optional()?;
            if let Some((kind, pinned, bytes)) = found {
                sum.add(Kind::from_i64(kind), pinned, bytes as u64);
            }
        }
        Ok(sum)
    }

    pub fn thumbnail(&self, id: i64) -> Result<Option<Vec<u8>>> {
        if !self.has(id)? {
            return Ok(None);
        }
        self.db.prepare_cached("SELECT png FROM thumbs WHERE clip = ?1")?.query_row([id], |r| r.get(0)).optional()
    }

    /// Everything needed to put the clip back on the pasteboard.
    pub fn representations(&self, id: i64) -> Result<Vec<Representation>> {
        let r = self.read_representations(id);
        self.noting(r)
    }

    fn read_representations(&self, id: i64) -> Result<Vec<Representation>> {
        if !self.has(id)? {
            return Ok(Vec::new());
        }
        self.db
            .prepare_cached(&format!(
                "SELECT item, uti, data FROM {} WHERE clip = ?1 ORDER BY item, seq",
                self.contents_of(id)?
            ))?
            .query_map([id], |r| Ok(Representation { item: r.get(0)?, uti: r.get(1)?, data: r.get(2)? }))?
            .collect()
    }

    /// The address of the first file, as the pasteboard gave it.
    pub fn first_file(&self, id: i64) -> Result<Option<String>> {
        if !self.has(id)? {
            return Ok(None);
        }
        self.db
            .prepare_cached("SELECT data FROM reps WHERE clip = ?1 AND uti = 'public.file-url' ORDER BY item LIMIT 1")?
            .query_row([id], |r| Ok(String::from_utf8_lossy(&r.get::<_, Vec<u8>>(0)?).into_owned()))
            .optional()
    }

    /// The original picture, in the format it was copied.
    pub fn image(&self, id: i64) -> Result<Option<Representation>> {
        Ok(self.representations(id)?.into_iter().find(|r| is_image(&r.uti)))
    }

    /// Reads what follows of the same picture, up to `most` bytes. True when that was the
    /// end, and nothing when it is not there any more, or was copied again: with as many
    /// `copies` its contents are the same.
    pub fn read_image(&self, id: i64, copies: u32, read: &mut Pieces, most: usize) -> Result<Option<bool>> {
        let r = self.read_piece(id, copies, read, most);
        self.noting(r)
    }

    fn read_piece(&self, id: i64, copies: u32, read: &mut Pieces, most: usize) -> Result<Option<bool>> {
        // Asked every time, since the last piece was a while ago.
        let now = |r: &rusqlite::Row| r.get::<_, u32>(0);
        if !self.has(id)?
            || self.db.prepare_cached("SELECT copies FROM clips WHERE id = ?1")?.query_row([id], now)? != copies
        {
            return Ok(None);
        }
        let mut found = self.db.prepare_cached("SELECT rowid, uti FROM reps WHERE clip = ?1 ORDER BY item, seq")?;
        let mut found = found.query_map([id], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?;
        let found = found.find(|r| r.as_ref().map_or(true, |(_, uti)| is_image(uti))).transpose()?;
        let Some((rep, _)) = found else { return Ok(None) };
        let blob = self.db.blob_open(MAIN_DB, "reps", "data", rep, true)?;
        // Another length is damage, and what was read is of no use.
        let (from, all) = (read.data.len(), *read.length.get_or_insert(blob.len()));
        if all != blob.len() {
            return Ok(None);
        }
        let to = all.min(from + most);
        read.data.reserve_exact(all - from);
        read.data.resize(to, 0);
        blob.read_at_exact(&mut read.data[from..], from)?;
        Ok(Some(to == all))
    }

    /// The next image to read: the last one copied, and after all the others those that
    /// already failed.
    pub fn unread_image(&self) -> Result<Option<i64>> {
        self.db
            .prepare_cached(&format!(
                "SELECT c.id FROM clips c LEFT JOIN texts t ON t.clip = c.id
                 WHERE c.kind = ?1 AND t.text IS NULL AND COALESCE(t.tries, 0) < ?2 AND {}
                 ORDER BY COALESCE(t.tries, 0), c.last_at DESC, c.id DESC LIMIT 1",
                self.there("c")
            ))?
            .query_row(params![Kind::Image as i64, MAX_TRIES], |r| r.get(0))
            .optional()
    }

    /// Whether an image was already read, even if nothing was in it.
    pub fn is_read(&self, id: i64) -> Result<bool> {
        self.db
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM texts WHERE clip = ?1 AND text IS NOT NULL)")?
            .query_row([id], |r| r.get(0))
    }

    /// Keeps the text found in an image, which may be empty. Nothing means that it could
    /// not be read. The clip may be gone in the meantime.
    pub fn set_image_text(&self, id: i64, found: Option<&str>) -> Result<()> {
        let folded = found.map(|t| text::fold(text::prefix(t, text::SEARCH_CHARS)));
        let sql = format!(
            "INSERT INTO texts(clip, tries, folded, text) SELECT id, 1, ?2, ?3 FROM clips WHERE id = ?1 AND {}
             ON CONFLICT(clip) DO UPDATE SET tries = tries + 1, folded = excluded.folded, text = excluded.text",
            self.there("clips")
        );
        self.db.execute(&sql, params![id, folded, found]).map(drop)
    }

    /// The text inside an image, if there is any.
    pub fn image_text(&self, id: i64) -> Result<Option<String>> {
        if !self.has(id)? {
            return Ok(None);
        }
        self.db
            .prepare_cached("SELECT text FROM texts WHERE clip = ?1 AND text <> ''")?
            .query_row([id], |r| r.get(0))
            .optional()
    }

    /// The same question, without reading it.
    pub fn has_image_text(&self, id: i64) -> Result<bool> {
        if !self.has(id)? {
            return Ok(false);
        }
        self.db
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM texts WHERE clip = ?1 AND text <> '')")?
            .query_row([id], |r| r.get(0))
    }

    /// All the pictures of a clip.
    pub fn images(&self, id: i64) -> Result<Vec<Vec<u8>>> {
        Ok(self.representations(id)?.into_iter().filter(|r| is_image(&r.uti)).map(|r| r.data).collect())
    }

    /// The beginning of the text, so previews never load a whole book.
    pub fn text(&self, id: i64, max_bytes: u32) -> Result<Option<String>> {
        if !self.has(id)? {
            return Ok(None);
        }
        let mut texts = self.db.prepare_cached(&format!(
            "SELECT substr(data, 1, ?2) FROM {} WHERE clip = ?1 AND uti = 'public.utf8-plain-text' ORDER BY item",
            self.contents_of(id)?
        ))?;
        let texts: Vec<Vec<u8>> = texts.query_map(params![id, max_bytes], |r| r.get(0))?.collect::<Result<_>>()?;
        if texts.is_empty() {
            return Ok(None);
        }
        let mut data = texts.join(&b'\n');
        data.truncate(max_bytes as usize);
        // Cut in the middle of a character, it ends at the one before.
        if let Err(e) = std::str::from_utf8(&data)
            && e.error_len().is_none()
        {
            data.truncate(e.valid_up_to());
        }
        Ok(Some(String::from_utf8_lossy(&data).into_owned()))
    }

    /// How long the text is, in bytes, without reading it. Zero when there is none.
    pub fn text_bytes(&self, id: i64) -> Result<u64> {
        if !self.has(id)? {
            return Ok(0);
        }
        self.db
            .prepare_cached(&format!(
                "SELECT COALESCE(SUM(length(data)), 0) FROM {} WHERE clip = ?1 AND uti = 'public.utf8-plain-text'",
                self.contents_of(id)?
            ))?
            .query_row([id], |r| Ok(r.get::<_, i64>(0)? as u64))
    }

    /// Whether there is more than plain text, without reading it: it may be large.
    pub fn is_formatted(&self, id: i64) -> Result<bool> {
        if !self.has(id)? {
            return Ok(false);
        }
        self.db
            .prepare_cached(&format!(
                "SELECT EXISTS(SELECT 1 FROM {} WHERE clip = ?1 AND uti IN ('public.html', 'public.rtf'))",
                self.contents_of(id)?
            ))?
            .query_row([id], |r| r.get(0))
    }

    /// Marks a clip as just used, so it moves to the top.
    pub fn touch(&self, id: i64, now: i64) -> Result<()> {
        let sql = format!("UPDATE clips SET last_at = ?2 WHERE id = ?1 AND {}", self.there("clips"));
        self.db.execute(&sql, [id, now]).map(drop)
    }

    /// The same for several clips. They keep their order, with the first one at the top.
    pub fn touch_all(&self, ids: &[i64], now: i64) -> Result<()> {
        self.each(ids.iter().zip(0..), |(id, after)| self.touch(*id, now - after))
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) -> Result<()> {
        self.pin_all(&[id], pinned)
    }

    fn pin(&self, id: i64, pinned: bool) -> Result<()> {
        let there = self.there("clips");
        if pinned {
            self.reveal(id)?;
            return pin(&self.db, id, &there);
        }
        self.db.execute(&format!("UPDATE clips SET pin = NULL WHERE id = ?1 AND {there}"), [id]).map(drop)
    }

    /// Shows a name in place of the title of a clip. An empty one gives the title back.
    pub fn set_name(&self, id: i64, name: &str) -> Result<()> {
        call(&self.db, id, name, &self.there("clips"))
    }

    /// The first one goes above the others, under what is pinned already.
    pub fn pin_all(&self, ids: &[i64], pinned: bool) -> Result<()> {
        // The one that loses its pin would look like one of those being cleared.
        while !pinned && self.clear_some()? {}
        self.each(ids, |id| self.pin(*id, pinned))
    }

    /// Puts a pinned clip in the place of another one. The ones in between make room
    /// and keep their order, so only this clip moves, also past those that the caller
    /// does not know about. Nothing happens unless both are pinned.
    pub fn move_pinned(&self, id: i64, to: i64) -> Result<()> {
        let pin = |id: i64| -> Result<Option<i64>> {
            let found = self.db.query_row("SELECT pin FROM clips WHERE id = ?1", [id], |r| r.get(0)).optional()?;
            Ok(found.flatten())
        };
        let (Some(from), Some(to)) = (pin(id)?, pin(to)?) else { return Ok(()) };
        let sql = "UPDATE clips SET pin = CASE WHEN id = ?1 THEN ?3 WHEN ?2 < ?3 THEN pin - 1 ELSE pin + 1 END
                   WHERE pin BETWEEN min(?2, ?3) AND max(?2, ?3)";
        self.db.execute(sql, [id, from, to]).map(drop)
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        self.delete_all(&[id])
    }

    /// Changes several clips at once: all of them, or none if something goes wrong.
    pub(crate) fn each<T>(&self, all: impl IntoIterator<Item = T>, change: impl FnMut(T) -> Result<()>) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        all.into_iter().try_for_each(change)?;
        tx.commit()
    }

    /// Deletes the histories set aside before a moment, with their `-wal` and `-shm`.
    pub fn delete_damaged(&self, before: i64) -> Result<()> {
        let mut failed = None;
        for (at, file) in files(Path::new(self.db.path().unwrap_or_default())) {
            if at.is_some_and(|at| at < before) {
                failed = failed.or(std::fs::remove_file(file).err());
            }
        }
        failed.map_or(Ok(()), |e| Err(disk_error(e)))
    }

    /// Whether to believe the clock when it says that something is old. After a jump, or
    /// the first time, only once the new date has held for a day. One that is put right
    /// is believed at once, because the last check stays the one before the jump.
    pub(crate) fn trusts_clock(&self, now: i64) -> Result<bool> {
        let since = |key: &str| {
            self.db
                .query_row("SELECT CAST(value AS INTEGER) FROM settings WHERE key = ?1", [key], |r| r.get(0))
                .optional()
                .map(|at| at.map(|at: i64| now.saturating_sub(at)))
        };
        let save = |key: &str| {
            let sql = "INSERT INTO settings VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2";
            self.db.execute(sql, [key, &now.to_string()])
        };
        let (check, jump) = (since("last_limits_check")?, since("clock_jump")?);
        let usual = check.is_some_and(|ms| (0..=LONGEST_GAP_MS).contains(&ms));
        if usual || jump.is_some_and(|ms| (DAY_MS..=LONGEST_GAP_MS).contains(&ms)) {
            // In this order: stopped in between, an old jump would look a day old.
            self.db.execute("DELETE FROM settings WHERE key = 'clock_jump'", [])?;
            save("last_limits_check")?;
            return Ok(true);
        }
        if !jump.is_some_and(|ms| (0..DAY_MS).contains(&ms)) {
            save("clock_jump")?;
        }
        Ok(false)
    }

    /// Clips stored and bytes they take.
    pub fn usage(&self) -> Result<(u64, u64)> {
        let sql = format!("SELECT COUNT(*), COALESCE(SUM(bytes), 0) FROM clips WHERE {}", self.there("clips"));
        self.db.query_row(&sql, [], |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64)))
    }

    pub fn settings(&self) -> Result<Settings> {
        let map = self
            .db
            .prepare("SELECT key, value FROM settings")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        Ok(Settings::from_pairs(&map))
    }

    pub fn save_settings(&mut self, s: &Settings) -> Result<()> {
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (k, v) in s.to_pairs() {
            tx.execute("INSERT INTO settings VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", [k, &v])?;
        }
        tx.commit()
    }

    /// The last thing done with a history, when the app is removed: closes it and
    /// deletes what is not to be kept. `dir` is its folder, where everything else
    /// comes from clips too: damaged histories, files made for dragging.
    pub fn remove(self, dir: &Path, keep: Keep) -> std::result::Result<(), String> {
        let file = self.db.path().and_then(|p| Path::new(p).file_name()).map(|n| n.to_owned());
        // Both are in one file, so when one stays the other is deleted from inside.
        match (keep.history, keep.settings) {
            (true, settings) => self.finish_clearing(settings),
            (false, true) => self.delete_every_clip(),
            (false, false) => Ok(()),
        }
        .map_err(|e| e.to_string())?;
        self.db.close().map_err(|(_, e)| e.to_string())?;
        if keep.history {
            if let Some(file) = &file {
                remove_unfinished(&dir.join(file)).map_err(|e| e.to_string())?;
            }
            let unwanted = [Some(RESERVE), Some(LOCK), (!keep.settings).then_some(SETTINGS_COPY)];
            let removed = unwanted.into_iter().flatten().try_for_each(|name| remove_if_there(&dir.join(name)));
            return removed.map_err(|e| e.to_string());
        }
        // One file that cannot be deleted must not save the others.
        let mut failed = None;
        for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
            if keep.settings && Some(entry.file_name()) == file {
                continue;
            }
            let path = entry.path();
            let folder = entry.file_type().is_ok_and(|t| t.is_dir());
            let done = if folder { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
            failed = failed.or(done.err());
        }
        if !keep.settings {
            failed = failed.or(std::fs::remove_dir(dir).err());
        }
        failed.map_or(Ok(()), |e| Err(e.to_string()))
    }

    /// What was cleared is not a part of the history to keep.
    fn finish_clearing(&self, settings: bool) -> Result<()> {
        self.forget_hidden()?;
        while self.clear_some()? {}
        if !settings {
            self.db.execute("DELETE FROM settings", [])?;
        }
        self.reclaim()
    }

    fn delete_every_clip(&self) -> Result<()> {
        let ids = self.db.prepare("SELECT id FROM clips ORDER BY id DESC")?.query_map([], |r| r.get(0))?.collect();
        self.delete_all(&Result::<Vec<i64>>::from(ids)?)?;
        while self.clear_some()? {}
        Ok(())
    }

    /// Hands SQLite's caches back. Called when the panel closes.
    pub fn release_memory(&self) {
        self.db.flush_prepared_statement_cache();
        let _ = self.empty_log_left();
        let _ = self.db.execute_batch("PRAGMA shrink_memory");
    }

    /// Empties the log, if a deletion left something in it. When somebody else is using
    /// the history it does not wait: the next call tries again.
    pub(crate) fn empty_log_left(&self) -> Result<()> {
        if !self.log_left.get() {
            return Ok(());
        }
        self.db.busy_timeout(Duration::ZERO)?;
        let busy = self.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0));
        self.db.busy_timeout(Duration::from_secs(5))?;
        self.log_left.set(busy?);
        Ok(())
    }
}

/// The settings are written here too, by the app, in the folder of the history.
pub const SETTINGS_COPY: &str = "settings.json";

/// Held by the app that is using the history, in the same folder.
pub const LOCK: &str = "lock";

/// The end of the name of a recovered history that has still to take its place.
const READY: &str = "recovered.sqlite";

/// And of one that is still being filled.
const PARTIAL: &str = "recovering.sqlite";

/// Deletes what a recovery has left when it was stopped.
pub(crate) fn remove_unfinished(path: &Path) -> Result<()> {
    remove_with_log(&path.with_extension(PARTIAL)).and_then(|()| remove_with_log(&path.with_extension(READY)))
}

fn is_empty(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() == 0)
}

/// The last step of a recovery. The log is that of the damaged one, and must not be put
/// in the new one.
fn put_in_place(path: &Path) -> Result<()> {
    for end in ["-wal", "-shm"] {
        remove_if_there(&with_end(path, end))?;
    }
    std::fs::rename(path.with_extension(READY), path).map_err(disk_error)
}

fn remove_with_log(path: &Path) -> Result<()> {
    ["", "-wal", "-shm"].iter().try_for_each(|end| remove_if_there(&with_end(path, end)))
}

pub(crate) fn remove_if_there(file: &Path) -> Result<()> {
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(disk_error(e)),
        _ => Ok(()),
    }
}

/// Another file in the same folder.
pub(crate) fn sibling(path: &Path, name: &str) -> PathBuf {
    path.with_file_name(name)
}

fn with_end(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    name.into()
}

/// SQLite does not notice everything: noise can also be read as a number in the place of a
/// text, which nobody has ever written there.
fn is_damage(e: &rusqlite::Error) -> bool {
    use rusqlite::Error::{FromSqlConversionFailure, IntegralValueOutOfRange, InvalidColumnType, Utf8Error};
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    matches!(e.sqlite_error_code(), Some(DatabaseCorrupt | NotADatabase))
        || matches!(
            e,
            FromSqlConversionFailure(..) | IntegralValueOutOfRange(..) | InvalidColumnType(..) | Utf8Error(..)
        )
}

/// What macOS says about a file, as one of the errors of the history.
pub(crate) fn disk_error(e: std::io::Error) -> rusqlite::Error {
    let code = match e.kind() {
        std::io::ErrorKind::StorageFull => rusqlite::ffi::SQLITE_FULL,
        _ => rusqlite::ffi::SQLITE_IOERR,
    };
    rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), Some(e.to_string()))
}

/// The files of a history with their `-wal` and `-shm`: its own, and the damaged ones
/// with the time when they were set aside. No folders, no links, no other names.
fn files(history: &Path) -> Vec<(Option<i64>, PathBuf)> {
    let name = |part: Option<&OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    let (own, damaged) = (name(history.file_name()), format!("{}.damaged-", name(history.file_stem())));
    let all = history.parent().and_then(|dir| std::fs::read_dir(dir).ok()).into_iter().flatten().flatten();
    all.filter(|f| f.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|f| {
            let name = f.file_name().into_string().ok()?;
            let name = ["-wal", "-shm"].iter().find_map(|end| name.strip_suffix(end)).unwrap_or(&name);
            if name == own {
                return Some((None, f.path()));
            }
            let at = name.strip_prefix(&damaged)?.strip_suffix(".sqlite")?;
            let at = at.bytes().all(|b| b.is_ascii_digit()).then(|| at.parse().ok())??;
            Some((Some(at), f.path()))
        })
        .collect()
}

/// For whoever has cleared the history, what is still there is not.
pub(crate) fn forget_cleared(db: &Connection, print: &[u8], last: i64) -> Result<()> {
    let sql = "DELETE FROM clips WHERE fingerprint = ?1 AND pin IS NULL AND id <= ?2";
    db.execute(sql, params![print, last]).map(drop)
}

/// What a clip says of itself in the list and to the search.
pub(crate) struct Words {
    title: String,
    search: String,
}

impl Words {
    pub(crate) fn of(c: &Capture, kind: Kind) -> Words {
        Words { title: c.title(kind), search: c.search_text(kind) }
    }
}

/// Adds a clip, without its contents, and returns it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn add(
    db: &Connection,
    c: &Capture,
    kind: Kind,
    words: &Words,
    thumb: Option<&Thumbnail>,
    print: &[u8],
    bytes: usize,
    now: i64,
) -> Result<i64> {
    db.execute(
        "INSERT INTO clips(kind, title, fingerprint, app_id, app_name, app_folded, source_url,
         first_at, last_at, bytes, width, height) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8,?9,?10,?11)",
        params![
            kind as i64,
            words.title,
            print,
            c.app_id,
            c.app_name,
            c.app_name.as_deref().map(text::fold),
            c.source_url,
            now,
            bytes as i64,
            thumb.map(|t| t.width),
            thumb.map(|t| t.height),
        ],
    )?;
    let id = db.last_insert_rowid();
    db.execute("INSERT INTO search VALUES(?1, ?2)", params![id, words.search])?;
    if let Some(t) = thumb {
        db.execute("INSERT INTO thumbs VALUES(?1, ?2)", params![id, t.png])?;
    }
    Ok(id)
}

/// Pins a clip after the others, if it is `there`. One that is pinned already stays in its place.
pub(crate) fn pin(db: &Connection, id: i64, there: &str) -> Result<()> {
    let sql = "UPDATE clips SET pin = (SELECT COALESCE(MAX(pin), 0) + 1 FROM clips) WHERE id = ?1 AND pin IS NULL";
    db.execute(&format!("{sql} AND {there}"), [id]).map(drop)
}

/// Gives a name to a clip that is `there`, or takes it away with an empty one.
pub(crate) fn call(db: &Connection, id: i64, name: &str, there: &str) -> Result<()> {
    let name = Some(text::title(name)).filter(|n| !n.is_empty());
    let folded = name.as_deref().map(text::fold);
    let sql = format!("UPDATE clips SET name = ?2, name_folded = ?3 WHERE id = ?1 AND {there}");
    db.execute(&sql, params![id, name, folded]).map(drop)
}

/// The clip that has the text of `c`, unless it is `not`, and the fingerprint to store it with.
fn same_text(db: &Connection, c: &Capture, kind: Kind, not: i64) -> Result<(Option<i64>, [u8; 32])> {
    let find = |print: &[u8]| -> Result<Option<i64>> {
        let sql = "SELECT id FROM clips WHERE fingerprint = ?1 AND id <> ?2";
        db.query_row(sql, params![print, not], |r| r.get(0)).optional()
    };
    let [usual, other] = [c.fingerprint(kind), c.written_fingerprint()];
    Ok(match find(&usual)? {
        Some(id) if plain_text(db, id)? == c.text().unwrap_or_default().as_bytes() => (Some(id), usual),
        Some(_) => (find(&other)?, other),
        None => (find(&other)?, usual),
    })
}

/// All the plain text of a clip, as it was copied. Empty when there is none.
fn plain_text(db: &Connection, id: i64) -> Result<Vec<u8>> {
    let mut texts =
        db.prepare_cached("SELECT data FROM reps WHERE clip = ?1 AND uti = 'public.utf8-plain-text' ORDER BY item")?;
    let texts: Vec<Vec<u8>> = texts.query_map([id], |r| r.get(0))?.collect::<Result<_>>()?;
    Ok(texts.join(&b'\n'))
}

/// Another clip with that same text leaves its pin and its name, and goes.
pub(crate) fn join_twin(db: &Connection, id: i64, twin: Option<i64>) -> Result<()> {
    db.execute(
        "UPDATE clips SET pin = COALESCE(clips.pin, twin.pin), name = COALESCE(clips.name, twin.name),
         name_folded = COALESCE(clips.name_folded, twin.name_folded)
         FROM (SELECT pin, name, name_folded FROM clips WHERE id = ?2) AS twin
         WHERE clips.id = ?1",
        params![id, twin],
    )?;
    db.execute("DELETE FROM clips WHERE id = ?1", [twin]).map(drop)
}

/// Writes the contents of a clip.
pub(crate) fn fill(db: &Connection, id: i64, c: &Capture) -> Result<()> {
    fill_in(db, "reps", id, c.reps.iter())
}

pub(crate) fn fill_in<'a>(
    db: &Connection,
    table: &str,
    id: i64,
    reps: impl Iterator<Item = &'a Representation>,
) -> Result<()> {
    let mut row = db.prepare_cached(&format!("INSERT INTO {table} VALUES(?1,?2,?3,?4,?5)"))?;
    for (seq, r) in reps.enumerate() {
        row.execute(params![id, r.item, seq as i64, r.uti, r.data])?;
    }
    Ok(())
}

/// Brings a history to the last version, or makes a new one: all the way, or not at
/// all. One that comes from a later version of the app stays as it is.
fn upgrade(db: &mut Connection) -> Result<()> {
    let version = |db: &Connection| db.query_row("PRAGMA user_version", [], |r| Ok(r.get::<_, u32>(0)? as usize));
    if version(db)? >= STEPS.len() {
        return Ok(());
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Asked again, now that nobody else can write.
    for step in STEPS.iter().skip(version(&tx)?) {
        tx.execute_batch(step)?;
    }
    tx.pragma_update(None, "user_version", STEPS.len() as u32)?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_checkpoint_waits_for_the_disk() {
        let s = Store::in_memory().unwrap();
        assert_eq!(s.db.query_row("PRAGMA checkpoint_fullfsync", [], |r| r.get::<_, i64>(0)), Ok(1));
    }
}
