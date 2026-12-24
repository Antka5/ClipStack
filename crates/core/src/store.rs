//! The history on disk. The app only ever keeps row identifiers in memory and
//! asks for the rest when a row becomes visible.

use crate::{Capture, Kind, Query, Representation, Settings, classify::is_image, query::Days};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Result, ToSql, params, params_from_iter};
use std::path::{Path, PathBuf};

const DAY_MS: i64 = 86_400_000;

const SCHEMA: &str = "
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
";

/// The texts found in the pictures, also those with none, so that nobody looks twice.
/// Added after 0.4.0, which opens the same history and does not mind: that is why the
/// version stays the same.
const PICTURE_TEXTS: &str = "
CREATE TABLE IF NOT EXISTS picture_texts(
    clip INTEGER PRIMARY KEY REFERENCES clips(id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    folded TEXT NOT NULL
);
";

/// Pixels. Under this no letter can be told from another.
const SMALLEST_TEXT: u32 = 12;

pub struct Store {
    db: Connection,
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

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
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

    fn prepare(db: Connection) -> Result<Store> {
        db.execute_batch(
            "PRAGMA auto_vacuum = INCREMENTAL;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA secure_delete = ON;
             PRAGMA cache_size = -1024;
             PRAGMA journal_size_limit = 1000000;",
        )?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version == 0 {
            db.execute_batch(&format!("BEGIN; {SCHEMA} COMMIT;"))?;
        }
        db.execute_batch(PICTURE_TEXTS)?;
        db.set_prepared_statement_cache_capacity(12);
        Ok(Store { db })
    }

    /// Stores a normalized capture. Copying the same thing again moves the clip
    /// to the top, counts the copy and keeps the pin.
    pub fn insert(&mut self, c: &Capture, kind: Kind, thumb: Option<&Thumbnail>, now: i64) -> Result<Inserted> {
        let print = c.fingerprint(kind);
        let bytes = c.reps.iter().map(|r| r.data.len()).sum::<usize>() + thumb.map_or(0, |t| t.png.len());
        let tx = self.db.transaction()?;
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
            None => {
                tx.execute(
                    "INSERT INTO clips(kind, title, fingerprint, app_id, app_name, app_folded, source_url,
                     first_at, last_at, bytes, width, height) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8,?9,?10,?11)",
                    params![
                        kind as i64,
                        c.title(kind),
                        &print[..],
                        c.app_id,
                        c.app_name,
                        c.app_name.as_deref().map(crate::text::fold),
                        c.source_url,
                        now,
                        bytes as i64,
                        thumb.map(|t| t.width),
                        thumb.map(|t| t.height),
                    ],
                )?;
                let id = tx.last_insert_rowid();
                tx.execute("INSERT INTO search VALUES(?1, ?2)", params![id, c.search_text(kind)])?;
                if let Some(t) = thumb {
                    tx.execute("INSERT INTO thumbs VALUES(?1, ?2)", params![id, t.png])?;
                }
                id
            }
        };
        fill(&tx, id, c)?;
        tx.commit()?;
        Ok(Inserted { id, new: old.is_none() })
    }

    /// Puts another text in a clip, which keeps its place, its pin and where it came
    /// from. False when the clip is not there any more.
    pub fn rewrite(&mut self, id: i64, c: &Capture, kind: Kind) -> Result<bool> {
        let print = c.fingerprint(kind);
        let bytes = c.reps.iter().map(|r| r.data.len()).sum::<usize>();
        let tx = self.db.transaction()?;
        // Another clip with that same text leaves its pin and goes.
        let twin: Option<(i64, Option<i64>)> = tx
            .query_row("SELECT id, pin FROM clips WHERE fingerprint = ?1 AND id <> ?2", params![&print[..], id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        if let Some((twin, _)) = twin {
            tx.execute("DELETE FROM clips WHERE id = ?1", [twin])?;
        }
        let there = tx.execute(
            "UPDATE clips SET kind = ?2, title = ?3, fingerprint = ?4, bytes = ?5, pin = COALESCE(pin, ?6)
             WHERE id = ?1",
            params![id, kind as i64, c.title(kind), &print[..], bytes as i64, twin.and_then(|(_, pin)| pin)],
        )?;
        if there == 0 {
            return Ok(false);
        }
        tx.execute("UPDATE search SET folded = ?2 WHERE clip = ?1", params![id, c.search_text(kind)])?;
        tx.execute("DELETE FROM reps WHERE clip = ?1", [id])?;
        fill(&tx, id, c)?;
        tx.commit()?;
        self.reclaim()?;
        Ok(true)
    }

    /// Clips matching the search, pinned first, then most recent. `kind` is the
    /// filter chosen with the mouse and wins over the one typed in the query.
    pub fn rows(&self, q: &Query, kind: Option<Kind>) -> Result<Vec<Row>> {
        let mut sql = String::from("SELECT c.id, c.last_at, c.pin IS NOT NULL FROM clips c");
        let mut args: Vec<Box<dyn ToSql>> = Vec::new();
        if !q.terms.is_empty() {
            sql.push_str(" JOIN search s ON s.clip = c.id LEFT JOIN picture_texts t ON t.clip = c.id");
        }
        sql.push_str(" WHERE 1");
        for t in &q.terms {
            sql.push_str(" AND (instr(s.folded, ?) > 0 OR instr(t.folded, ?) > 0)");
            args.push(Box::new(t.clone()));
            args.push(Box::new(t.clone()));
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
                 pin IS NOT NULL, bytes, width, height FROM clips WHERE id = ?1",
            )?
            .query_row([id], |r| {
                let (w, h): (Option<u32>, Option<u32>) = (r.get(11)?, r.get(12)?);
                Ok(Clip {
                    id: r.get(0)?,
                    kind: Kind::from_i64(r.get(1)?),
                    title: r.get(2)?,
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

    /// The pictures of a clip, for a process that only wants to look at them. It takes
    /// them and closes the history: the app never waits for it.
    pub fn pictures(path: &Path, id: i64) -> Result<Vec<Vec<u8>>> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let store = Store { db: Connection::open_with_flags(path, flags)? };
        let all = store.representations(id)?;
        Ok(all.into_iter().filter(|r| is_image(&r.uti)).map(|r| r.data).collect())
    }

    /// The newest picture in which nobody has looked for a text, apart from `but`.
    pub fn unread_picture(&self, but: &[i64]) -> Result<Option<i64>> {
        let mut pictures = self.db.prepare(
            "SELECT id FROM clips WHERE kind = ?1 AND min(width, height) >= ?2
             AND id NOT IN (SELECT clip FROM picture_texts) ORDER BY last_at DESC, id DESC",
        )?;
        let mut ids = pictures.query_map(params![Kind::Image as i64, SMALLEST_TEXT], |r| r.get(0))?;
        ids.find(|id| !id.as_ref().is_ok_and(|id| but.contains(id))).transpose()
    }

    /// Keeps the text found in a picture, or that there is none.
    pub fn keep_picture_text(&self, id: i64, text: &str) -> Result<()> {
        // The clip may have been deleted in the meantime.
        self.db
            .execute(
                "INSERT OR REPLACE INTO picture_texts SELECT id, ?2, ?3 FROM clips WHERE id = ?1",
                params![id, text, crate::text::fold(text)],
            )
            .map(drop)
    }

    pub fn picture_text(&self, id: i64) -> Result<Option<String>> {
        self.db
            .prepare_cached("SELECT text FROM picture_texts WHERE clip = ?1 AND text <> ''")?
            .query_row([id], |r| r.get(0))
            .optional()
    }

    pub fn forget_picture_texts(&self) -> Result<()> {
        self.db.execute("DELETE FROM picture_texts", [])?;
        self.reclaim()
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

    pub fn set_pinned(&self, id: i64, pinned: bool) -> Result<()> {
        let sql = if pinned {
            "UPDATE clips SET pin = (SELECT COALESCE(MAX(pin), 0) + 1 FROM clips) WHERE id = ?1 AND pin IS NULL"
        } else {
            "UPDATE clips SET pin = NULL WHERE id = ?1"
        };
        self.db.execute(sql, [id]).map(drop)
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM clips WHERE id = ?1", [id])?;
        self.reclaim()
    }

    /// Empties the history, keeping what is pinned.
    pub fn clear(&self) -> Result<usize> {
        let n = self.db.execute("DELETE FROM clips WHERE pin IS NULL", [])?;
        self.reclaim()?;
        Ok(n)
    }

    /// Applies the limits and returns how many clips were removed.
    pub fn enforce(&self, r: &Retention, now: i64) -> Result<usize> {
        let mut n = 0;
        let ages = [
            (Kind::Text, r.text_days),
            (Kind::Link, r.text_days),
            (Kind::Image, r.image_days),
            (Kind::File, r.file_days),
        ];
        for (kind, days) in ages {
            if let Some(d) = days {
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
        let tx = self.db.transaction()?;
        for (k, v) in s.to_pairs() {
            tx.execute("INSERT INTO settings VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2", [k, &v])?;
        }
        tx.commit()
    }

    /// Hands SQLite's caches back. Called when the panel closes.
    pub fn release_memory(&self) {
        self.db.flush_prepared_statement_cache();
        let _ = self.db.execute_batch("PRAGMA shrink_memory");
    }

    /// Gives freed space back to the disk right away.
    fn reclaim(&self) -> Result<()> {
        // incremental_vacuum frees one page per step, so it must be run to the end.
        let mut st = self.db.prepare_cached("PRAGMA incremental_vacuum")?;
        let mut rows = st.query([])?;
        while rows.next()?.is_some() {}
        drop(rows);
        self.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).optional().map(drop)
    }
}

/// Writes the contents of a clip.
fn fill(db: &Connection, id: i64, c: &Capture) -> Result<()> {
    let mut row = db.prepare_cached("INSERT INTO reps VALUES(?1,?2,?3,?4,?5)")?;
    for (seq, r) in c.reps.iter().enumerate() {
        row.execute(params![id, r.item, seq as i64, r.uti, r.data])?;
    }
    Ok(())
}
