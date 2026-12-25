//! The history on disk. The app only ever keeps row identifiers in memory and
//! asks for the rest when a row becomes visible.

use crate::{Capture, Kind, Query, Representation, Settings, Sum, classify::is_image, query::Days, text};
use rusqlite::{Connection, OptionalExtension, Result, ToSql, TransactionBehavior, params, params_from_iter};
use std::cell::Cell;
use std::ffi::OsStr;
use std::fs::{OpenOptions, Permissions};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

const DAY_MS: i64 = 86_400_000;
/// More than this between two checks of the limits, and the clock may be wrong.
const LONGEST_GAP_MS: i64 = 30 * DAY_MS;
/// How long a damaged history is kept.
const DAMAGED_MS: i64 = 30 * DAY_MS;
/// An image that could not be read this many times is left alone.
const MAX_TRIES: u32 = 3;

/// What each version of the history adds to the one before. A history of version 1
/// goes through all of them but the first.
///
/// Those already released never change. The versions before must be able to use what
/// a new one leaves, for whoever goes back: they fill `reps`, `search` and `thumbs`
/// without naming the columns, so only `clips` can have more of them.
const STEPS: [&str; 3] = [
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
    db: Connection,
    /// Whether what was deleted may still be in the log, because somebody was reading,
    /// now or in the last run.
    log_left: Cell<bool>,
}

/// Small preview made when the image was copied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thumbnail {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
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
        let _ = OpenOptions::new().write(true).create_new(true).mode(0o600).open(path);
        for (_, file) in files(path) {
            let _ = std::fs::set_permissions(file, Permissions::from_mode(0o600));
        }
        Store::prepare(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Store> {
        Store::prepare(Connection::open_in_memory()?)
    }

    /// Opens the history. A damaged file is set aside, never deleted, and a new
    /// one is started. Returns where the damaged file went.
    pub fn open_or_recover(path: &Path, now: i64) -> Result<(Store, Option<PathBuf>)> {
        let error = match Store::open(path) {
            Ok(s) => return Ok((s, None)),
            Err(e) => e,
        };
        use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
        if !matches!(error.sqlite_error_code(), Some(DatabaseCorrupt | NotADatabase)) {
            return Err(error);
        }
        let aside = path.with_extension(format!("damaged-{now}.sqlite"));
        std::fs::rename(path, &aside).map_err(|_| error)?;
        for suffix in ["-wal", "-shm"] {
            let mut extra = path.as_os_str().to_owned();
            extra.push(suffix);
            let _ = std::fs::remove_file(PathBuf::from(extra));
        }
        Ok((Store::open(path)?, Some(aside)))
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
        db.set_prepared_statement_cache_capacity(12);
        Ok(Store { db, log_left: Cell::new(true) })
    }

    /// Stores a normalized capture. Copying the same thing again moves the clip
    /// to the top, counts the copy and keeps the pin, the name and the text read in an
    /// image.
    pub fn insert(&mut self, c: &Capture, kind: Kind, thumb: Option<&Thumbnail>, now: i64) -> Result<Inserted> {
        let print = c.fingerprint(kind);
        let bytes = c.reps.iter().map(|r| r.data.len()).sum::<usize>() + thumb.map_or(0, |t| t.png.len());
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let old: Option<i64> =
            tx.query_row("SELECT id FROM clips WHERE fingerprint = ?1", [&print[..]], |r| r.get(0)).optional()?;
        let id = match old {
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
            None => add(&tx, c, kind, thumb, &print, bytes, now)?,
        };
        fill(&tx, id, c)?;
        tx.commit()?;
        Ok(Inserted { id, new: old.is_none() })
    }

    /// Stores a text that nobody copied, after the other pinned clips, with a name unless it
    /// is empty. If it is there already, that clip gets the pin and the name, and nothing
    /// else changes. All of it is done, or nothing is.
    pub fn insert_pinned(&mut self, c: &Capture, kind: Kind, name: &str, now: i64) -> Result<Inserted> {
        let written = c.text().unwrap_or_default();
        let bytes = c.reps.iter().map(|r| r.data.len()).sum::<usize>();
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let find = |print: &[u8]| -> Result<Option<i64>> {
            tx.query_row("SELECT id FROM clips WHERE fingerprint = ?1", [print], |r| r.get(0)).optional()
        };
        let [usual, other] = [c.fingerprint(kind), c.written_fingerprint()];
        let twin = find(&usual)?;
        let old = match twin {
            Some(id) if plain_text(&tx, id)? == written.as_bytes() => Some(id),
            _ => find(&other)?,
        };
        let id = match old {
            Some(id) => id,
            None => {
                let print = if twin.is_some() { &other } else { &usual };
                let id = add(&tx, c, kind, None, print, bytes, now)?;
                fill(&tx, id, c)?;
                id
            }
        };
        pin(&tx, id)?;
        if !text::title(name).is_empty() {
            call(&tx, id, name)?;
        }
        tx.commit()?;
        Ok(Inserted { id, new: old.is_none() })
    }

    /// Puts another text in a clip, which keeps its place, its pin and where it came
    /// from. False when the clip is not there any more. An error means that nothing changed.
    pub fn rewrite(&mut self, id: i64, c: &Capture, kind: Kind) -> Result<bool> {
        let print = c.fingerprint(kind);
        let bytes = c.reps.iter().map(|r| r.data.len()).sum::<usize>();
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Another clip with that same text leaves its pin and its name, and goes.
        tx.execute(
            "UPDATE clips SET pin = COALESCE(clips.pin, twin.pin), name = COALESCE(clips.name, twin.name),
             name_folded = COALESCE(clips.name_folded, twin.name_folded)
             FROM (SELECT pin, name, name_folded FROM clips WHERE fingerprint = ?2 AND id <> ?1) AS twin
             WHERE clips.id = ?1",
            params![id, &print[..]],
        )?;
        tx.execute("DELETE FROM clips WHERE fingerprint = ?2 AND id <> ?1", params![id, &print[..]])?;
        let there = tx.execute(
            "UPDATE clips SET kind = ?2, title = ?3, fingerprint = ?4, bytes = ?5 WHERE id = ?1",
            params![id, kind as i64, c.title(kind), &print[..], bytes as i64],
        )?;
        if there == 0 {
            return Ok(false);
        }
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
        let mut sql = String::from("SELECT c.id, c.last_at, c.pin IS NOT NULL FROM clips c");
        let mut args: Vec<Box<dyn ToSql>> = Vec::new();
        if !q.terms.is_empty() {
            sql.push_str(" JOIN search s ON s.clip = c.id LEFT JOIN texts t ON t.clip = c.id");
        }
        sql.push_str(" WHERE 1");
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

    pub fn clip(&self, id: i64) -> Result<Option<Clip>> {
        self.db
            .prepare_cached(
                "SELECT id, kind, title, app_id, app_name, source_url, first_at, last_at, copies,
                 pin IS NOT NULL, bytes, width, height, name FROM clips WHERE id = ?1",
            )?
            .query_row([id], |r| {
                let (w, h): (Option<u32>, Option<u32>) = (r.get(11)?, r.get(12)?);
                Ok(Clip {
                    id: r.get(0)?,
                    kind: Kind::from_i64(r.get(1)?),
                    title: r.get(2)?,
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
                })
            })
            .optional()
    }

    /// Of the clips that are still there.
    pub fn sum(&self, ids: &[i64]) -> Result<Sum> {
        let mut sum = Sum::default();
        let mut clip = self.db.prepare_cached("SELECT kind, pin IS NOT NULL, bytes FROM clips WHERE id = ?1")?;
        for id in ids {
            let found = clip.query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)?))).optional()?;
            if let Some((kind, pinned, bytes)) = found {
                sum.add(Kind::from_i64(kind), pinned, bytes as u64);
            }
        }
        Ok(sum)
    }

    pub fn thumbnail(&self, id: i64) -> Result<Option<Vec<u8>>> {
        self.db.prepare_cached("SELECT png FROM thumbs WHERE clip = ?1")?.query_row([id], |r| r.get(0)).optional()
    }

    /// Everything needed to put the clip back on the pasteboard.
    pub fn representations(&self, id: i64) -> Result<Vec<Representation>> {
        self.db
            .prepare_cached("SELECT item, uti, data FROM reps WHERE clip = ?1 ORDER BY item, seq")?
            .query_map([id], |r| Ok(Representation { item: r.get(0)?, uti: r.get(1)?, data: r.get(2)? }))?
            .collect()
    }

    /// The address of the first file, as the pasteboard gave it.
    pub fn first_file(&self, id: i64) -> Result<Option<String>> {
        self.db
            .prepare_cached("SELECT data FROM reps WHERE clip = ?1 AND uti = 'public.file-url' ORDER BY item LIMIT 1")?
            .query_row([id], |r| Ok(String::from_utf8_lossy(&r.get::<_, Vec<u8>>(0)?).into_owned()))
            .optional()
    }

    /// The original picture, in the format it was copied.
    pub fn image(&self, id: i64) -> Result<Option<Representation>> {
        Ok(self.representations(id)?.into_iter().find(|r| is_image(&r.uti)))
    }

    /// The next image to read: the last one copied, and after all the others those that
    /// already failed.
    pub fn unread_image(&self) -> Result<Option<i64>> {
        self.db
            .prepare_cached(
                "SELECT c.id FROM clips c LEFT JOIN texts t ON t.clip = c.id
                 WHERE c.kind = ?1 AND t.text IS NULL AND COALESCE(t.tries, 0) < ?2
                 ORDER BY COALESCE(t.tries, 0), c.last_at DESC, c.id DESC LIMIT 1",
            )?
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
        self.db
            .execute(
                "INSERT INTO texts(clip, tries, folded, text) SELECT id, 1, ?2, ?3 FROM clips WHERE id = ?1
                 ON CONFLICT(clip) DO UPDATE SET tries = tries + 1, folded = excluded.folded, text = excluded.text",
                params![id, folded, found],
            )
            .map(drop)
    }

    /// The text inside an image, if there is any.
    pub fn image_text(&self, id: i64) -> Result<Option<String>> {
        self.db
            .prepare_cached("SELECT text FROM texts WHERE clip = ?1 AND text <> ''")?
            .query_row([id], |r| r.get(0))
            .optional()
    }

    /// The same question, without reading it.
    pub fn has_image_text(&self, id: i64) -> Result<bool> {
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
        let mut texts = self.db.prepare_cached(
            "SELECT substr(data, 1, ?2) FROM reps WHERE clip = ?1 AND uti = 'public.utf8-plain-text' ORDER BY item",
        )?;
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
        self.db
            .prepare_cached(
                "SELECT COALESCE(SUM(length(data)), 0) FROM reps WHERE clip = ?1 AND uti = 'public.utf8-plain-text'",
            )?
            .query_row([id], |r| Ok(r.get::<_, i64>(0)? as u64))
    }

    /// Whether there is more than plain text, without reading it: it may be large.
    pub fn is_formatted(&self, id: i64) -> Result<bool> {
        self.db
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM reps WHERE clip = ?1 AND uti IN ('public.html', 'public.rtf'))",
            )?
            .query_row([id], |r| r.get(0))
    }

    /// Marks a clip as just used, so it moves to the top.
    pub fn touch(&self, id: i64, now: i64) -> Result<()> {
        self.db.execute("UPDATE clips SET last_at = ?2 WHERE id = ?1", [id, now]).map(drop)
    }

    /// The same for several clips. They keep their order, with the first one at the top.
    pub fn touch_all(&self, ids: &[i64], now: i64) -> Result<()> {
        self.each(ids.iter().zip(0..), |(id, after)| self.touch(*id, now - after))
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) -> Result<()> {
        if pinned {
            return pin(&self.db, id);
        }
        self.db.execute("UPDATE clips SET pin = NULL WHERE id = ?1", [id]).map(drop)
    }

    /// Shows a name in place of the title of a clip. An empty one gives the title back.
    pub fn set_name(&self, id: i64, name: &str) -> Result<()> {
        call(&self.db, id, name)
    }

    /// The first one goes above the others, under what is pinned already.
    pub fn pin_all(&self, ids: &[i64], pinned: bool) -> Result<()> {
        self.each(ids, |id| self.set_pinned(*id, pinned))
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

    pub fn delete_all(&self, ids: &[i64]) -> Result<()> {
        self.each(ids, |id| self.db.execute("DELETE FROM clips WHERE id = ?1", [id]).map(drop))?;
        self.reclaim()
    }

    /// Changes several clips at once: all of them, or none if something goes wrong.
    fn each<T>(&self, all: impl IntoIterator<Item = T>, change: impl FnMut(T) -> Result<()>) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        all.into_iter().try_for_each(change)?;
        tx.commit()
    }

    /// Empties the history, keeping what is pinned. Damaged histories go too.
    pub fn clear(&self) -> Result<usize> {
        // First, and whatever happens to the rest: it works also with a full disk.
        let damaged = self.delete_damaged(i64::MAX);
        let n = self.db.execute("DELETE FROM clips WHERE pin IS NULL", [])?;
        self.reclaim()?;
        damaged.map(|()| n)
    }

    /// Deletes the histories set aside before a moment, with their `-wal` and `-shm`.
    fn delete_damaged(&self, before: i64) -> Result<()> {
        let mut failed = None;
        for (at, file) in files(Path::new(self.db.path().unwrap_or_default())) {
            if at.is_some_and(|at| at < before) {
                failed = failed.or(std::fs::remove_file(file).err());
            }
        }
        let code = rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_IOERR_DELETE);
        failed.map_or(Ok(()), |e| Err(rusqlite::Error::SqliteFailure(code, Some(e.to_string()))))
    }

    /// Whether to believe the clock when it says that something is old. After a jump, or
    /// the first time, only once the new date has held for a day. One that is put right
    /// is believed at once, because the last check stays the one before the jump.
    fn trusts_clock(&self, now: i64) -> Result<bool> {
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

    /// Applies the limits and returns how many clips were removed.
    pub fn enforce(&self, r: &Retention, now: i64) -> Result<usize> {
        let mut n = 0;
        let trusted = self.trusts_clock(now)?;
        let ages = [
            (Kind::Text, r.text_days),
            (Kind::Link, r.text_days),
            (Kind::Image, r.image_days),
            (Kind::File, r.file_days),
        ];
        for (kind, days) in ages {
            if let Some(d) = days.filter(|_| trusted) {
                n += self.db.execute(
                    "DELETE FROM clips WHERE pin IS NULL AND kind = ?1 AND last_at < ?2",
                    [kind as i64, now - i64::from(d) * DAY_MS],
                )?;
            }
        }
        if let Some(max) = r.max_bytes {
            // Newest first, keep adding sizes: what goes over the limit is out.
            n += self.db.execute(
                "DELETE FROM clips WHERE id IN (SELECT id FROM (
                    SELECT id, SUM(bytes) OVER (ORDER BY last_at DESC, id DESC) AS total
                    FROM clips WHERE pin IS NULL) WHERE total > ?1)",
                [i64::try_from(max).unwrap_or(i64::MAX)],
            )?;
        }
        if n > 0 {
            self.reclaim()?;
        } else {
            self.empty_log_left()?;
        }
        if trusted {
            self.delete_damaged(now - DAMAGED_MS)?;
        }
        Ok(n)
    }

    /// Clips stored and bytes they take.
    pub fn usage(&self) -> Result<(u64, u64)> {
        self.db.query_row("SELECT COUNT(*), COALESCE(SUM(bytes), 0) FROM clips", [], |r| {
            Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64))
        })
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
        let unwanted = match (keep.history, keep.settings) {
            (true, true) => return Ok(()),
            (false, true) => Some("DELETE FROM clips"),
            (true, false) => Some("DELETE FROM settings"),
            (false, false) => None,
        };
        if let Some(sql) = unwanted {
            self.db.execute(sql, []).and_then(|_| self.reclaim()).map_err(|e| e.to_string())?;
        }
        self.db.close().map_err(|(_, e)| e.to_string())?;
        if keep.history {
            return Ok(());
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

    /// Hands SQLite's caches back. Called when the panel closes.
    pub fn release_memory(&self) {
        self.db.flush_prepared_statement_cache();
        let _ = self.empty_log_left();
        let _ = self.db.execute_batch("PRAGMA shrink_memory");
    }

    /// Gives freed space back to the disk right away.
    fn reclaim(&self) -> Result<()> {
        // incremental_vacuum frees one page per step, so it must be run to the end.
        let mut st = self.db.prepare_cached("PRAGMA incremental_vacuum")?;
        let mut rows = st.query([])?;
        while rows.next()?.is_some() {}
        drop(rows);
        self.log_left.set(true);
        self.empty_log_left()
    }

    /// Empties the log, if a deletion left something in it. When somebody else is using
    /// the history it does not wait: the next call tries again.
    fn empty_log_left(&self) -> Result<()> {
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

/// Adds a clip, without its contents, and returns it.
fn add(
    db: &Connection,
    c: &Capture,
    kind: Kind,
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
            c.title(kind),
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
    db.execute("INSERT INTO search VALUES(?1, ?2)", params![id, c.search_text(kind)])?;
    if let Some(t) = thumb {
        db.execute("INSERT INTO thumbs VALUES(?1, ?2)", params![id, t.png])?;
    }
    Ok(id)
}

/// Pins a clip after the others. One that is pinned already stays in its place.
fn pin(db: &Connection, id: i64) -> Result<()> {
    let sql = "UPDATE clips SET pin = (SELECT COALESCE(MAX(pin), 0) + 1 FROM clips) WHERE id = ?1 AND pin IS NULL";
    db.execute(sql, [id]).map(drop)
}

/// Gives a clip a name, or takes it away with an empty one.
fn call(db: &Connection, id: i64, name: &str) -> Result<()> {
    let name = Some(text::title(name)).filter(|n| !n.is_empty());
    let folded = name.as_deref().map(text::fold);
    db.execute("UPDATE clips SET name = ?2, name_folded = ?3 WHERE id = ?1", params![id, name, folded]).map(drop)
}

/// All the plain text of a clip, as it was copied. Empty when there is none.
fn plain_text(db: &Connection, id: i64) -> Result<Vec<u8>> {
    let mut texts =
        db.prepare_cached("SELECT data FROM reps WHERE clip = ?1 AND uti = 'public.utf8-plain-text' ORDER BY item")?;
    let texts: Vec<Vec<u8>> = texts.query_map([id], |r| r.get(0))?.collect::<Result<_>>()?;
    Ok(texts.join(&b'\n'))
}

/// Writes the contents of a clip.
fn fill(db: &Connection, id: i64, c: &Capture) -> Result<()> {
    let mut row = db.prepare_cached("INSERT INTO reps VALUES(?1,?2,?3,?4,?5)")?;
    for (seq, r) in c.reps.iter().enumerate() {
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
