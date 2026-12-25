//! Clips with a key or a card number, which are never written in the history.
//!
//! In the file each of them is an ordinary row with eight dots for a title, the app and the
//! time. All the rest is in tables that SQLite keeps in memory: what was copied, its real
//! fingerprint, the page it came from. From a plain fingerprint a card number could be
//! found again by trying them all, so the one in the file is random. Its beginning tells
//! such rows from the others: without the contents, after a crash, they mean nothing and go.

use crate::secrets::{self, Secret, Sort};
use crate::store::{Inserted, Store, disk_error, fill_in, forget_cleared};
use crate::{Capture, Kind, Representation, text, uti};
use rusqlite::{Connection, OptionalExtension, Result, TransactionBehavior, params};

/// How long a clip stays from when it was copied or last used.
pub const HELD_MS: i64 = 10 * 60_000;
/// What is shown in place of a secret, however long it is.
pub const DOTS: &str = "••••••••";

/// Only the last ones stay: who copies more than these in ten minutes is a program.
const MOST: i64 = 100;
/// With formats larger than this only the plain text is kept: it is all in memory.
const FORMATS: usize = 64_000;

/// The beginning of the fingerprint in the file, and the first that comes after all of them.
const MARK: &[u8] = b"copylatch hidden";
const AFTER: &[u8] = b"copylatch hiddeo";

/// Made each time a history is opened, and gone with the connection.
pub(crate) const TABLES: &str = "
PRAGMA temp_store = MEMORY;
CREATE TEMP TABLE held(
    clip INTEGER PRIMARY KEY,
    fingerprint BLOB NOT NULL UNIQUE,
    until INTEGER NOT NULL,
    card INTEGER NOT NULL,
    tail TEXT,
    lines INTEGER,
    page TEXT
);
CREATE TEMP TABLE held_reps(
    clip INTEGER NOT NULL,
    item INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    uti TEXT NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY(clip, item, seq)
);
CREATE TEMP TRIGGER let_go AFTER DELETE ON main.clips BEGIN
    DELETE FROM held WHERE clip = OLD.id;
    DELETE FROM held_reps WHERE clip = OLD.id;
END;
PRAGMA temp.secure_delete = ON;
";

/// What there is to say of a hidden clip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hidden {
    /// When it goes, by the clock given to `insert_hidden`.
    pub until: i64,
    pub secret: Secret,
}

/// Whether this is the fingerprint of a hidden clip.
pub(crate) fn is_hidden(print: &[u8]) -> bool {
    print.starts_with(MARK)
}

impl Store {
    /// Stores a copy without writing it: only that there was one, from which app and when.
    /// What is already in the history as an ordinary clip stays one, or "Keep" would last
    /// until the next copy: but only with its secret, not a clip with the same text alone. `clock` is when it was copied, in milliseconds of a clock that
    /// nobody can put back, the same for all these methods. `newer` is as in `insert_late`.
    pub fn insert_hidden(
        &mut self,
        c: &Capture,
        kind: Kind,
        secret: &Secret,
        now: i64,
        clock: i64,
        newer: &[i64],
    ) -> Result<Inserted> {
        let r = self.try_insert_hidden(c, kind, secret, now, clock, newer);
        self.noting(r)
    }

    fn try_insert_hidden(
        &mut self,
        c: &Capture,
        kind: Kind,
        secret: &Secret,
        now: i64,
        clock: i64,
        newer: &[i64],
    ) -> Result<Inserted> {
        let usual = c.fingerprint(kind);
        let in_text = c.text().is_some_and(|t| secrets::find(&t).is_some());
        let reps = to_hold(c);
        let ordinary = format!("SELECT id FROM clips WHERE fingerprint = ?1 AND {}", self.there("clips"));
        let ordinary: Option<i64> = self.db.query_row(&ordinary, [&usual[..]], |r| r.get(0)).optional()?;
        if let Some(id) = ordinary
            && (in_text || [&c.reps, &reps].contains(&&self.representations(id)?))
        {
            return self.insert_late(c, kind, None, now, newer);
        }
        let print = if in_text { usual } else { c.whole_fingerprint() };
        if self.is_full() {
            return Err(disk_error(std::io::ErrorKind::StorageFull.into()));
        }
        self.holds.set(true);
        let tx = self.db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let old = "SELECT clip FROM held WHERE fingerprint = ?1";
        let old: Option<i64> = tx.query_row(old, [&print[..]], |r| r.get(0)).optional()?;
        let folded = c.app_name.as_deref().map(text::fold);
        if let Some(id) = old {
            tx.execute("UPDATE clips SET copies = copies + 1 WHERE id = ?1", [id])?;
            if !newer.contains(&id) {
                tx.execute(
                    "UPDATE clips SET last_at = ?2, app_id = ?3, app_name = ?4, app_folded = ?5 WHERE id = ?1",
                    params![id, now, c.app_id, c.app_name, folded],
                )?;
            }
            // This one may have been read late.
            tx.execute("UPDATE held SET until = MAX(until, ?2) WHERE clip = ?1", [id, clock + HELD_MS])?;
            tx.commit()?;
            return Ok(Inserted { id, new: false });
        }
        let random: Vec<u8> = tx.query_row("SELECT randomblob(16)", [], |r| r.get(0))?;
        // Not even how long it is.
        tx.execute(
            "INSERT INTO clips(kind, title, fingerprint, app_id, app_name, app_folded, first_at, last_at, bytes)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, 0)",
            params![kind as i64, DOTS, [MARK, &random].concat(), c.app_id, c.app_name, folded, now],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute("INSERT INTO search VALUES(?1, '')", [id])?;
        tx.execute(
            "INSERT INTO held VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                &print[..],
                clock + HELD_MS,
                secret.sort == Sort::Card,
                secret.tail,
                secret.lines,
                c.source_url
            ],
        )?;
        fill_in(&tx, "held_reps", id, reps.iter())?;
        tx.commit()?;
        Ok(Inserted { id, new: true })
    }

    /// Where the contents of a clip are.
    pub(crate) fn contents_of(&self, id: i64) -> Result<&'static str> {
        Ok(if self.is_hidden(id)? { "held_reps" } else { "reps" })
    }

    pub fn is_hidden(&self, id: i64) -> Result<bool> {
        if !self.holds.get() {
            return Ok(false);
        }
        let sql = "SELECT EXISTS(SELECT 1 FROM held WHERE clip = ?1)";
        self.db.prepare_cached(sql)?.query_row([id], |r| r.get(0))
    }

    /// False when there is certainly none, without asking the database.
    pub fn may_hold_hidden(&self) -> bool {
        self.holds.get()
    }

    /// Whoever has just used these clips may need them again.
    pub fn hold_longer(&self, ids: &[i64], clock: i64) -> Result<()> {
        if !self.holds.get() {
            return Ok(());
        }
        let mut st = self.db.prepare_cached("UPDATE held SET until = ?2 WHERE clip = ?1")?;
        ids.iter().try_for_each(|id| st.execute([*id, clock + HELD_MS]).map(drop))
    }

    /// The hidden clips whose time is up, and the rows that have lost their contents.
    pub fn expired_hidden(&self, clock: i64) -> Result<Vec<i64>> {
        if !self.holds.get() {
            return Ok(Vec::new());
        }
        let sql = "SELECT id FROM clips LEFT JOIN held ON clip = id
                   WHERE clips.fingerprint >= ?1 AND clips.fingerprint < ?2 AND (clip IS NULL OR until <= ?3
                       OR clip NOT IN (SELECT clip FROM held ORDER BY until DESC, clip DESC LIMIT ?4))";
        let mut st = self.db.prepare_cached(sql)?;
        let ids: Vec<i64> = st.query_map(params![MARK, AFTER, clock, MOST], |r| r.get(0))?.collect::<Result<_>>()?;
        if ids.is_empty() {
            let any = "SELECT EXISTS(SELECT 1 FROM held)";
            self.holds.set(self.db.query_row(any, [], |r| r.get(0))?);
        }
        Ok(ids)
    }

    /// The hidden clips copied in this app.
    pub fn hidden_from(&self, app: &str) -> Result<Vec<i64>> {
        self.db
            .prepare("SELECT clip FROM held JOIN clips ON id = clip WHERE app_id = ?1")?
            .query_map([app], |r| r.get(0))?
            .collect()
    }

    /// Frees the contents of these clips at once. It writes nothing on the disk, so it works
    /// also when the rows cannot be erased.
    pub fn let_go(&self, ids: &[i64]) -> Result<()> {
        if !self.holds.get() {
            return Ok(());
        }
        for table in ["held", "held_reps"] {
            let mut st = self.db.prepare_cached(&format!("DELETE FROM {table} WHERE clip = ?1"))?;
            ids.iter().try_for_each(|id| st.execute([id]).map(drop))?;
        }
        Ok(())
    }

    /// Frees all of them, and erases their rows. At launch those of a crash, and before
    /// quitting those that are there.
    pub fn forget_hidden(&self) -> Result<()> {
        self.let_go_all()?;
        let of_hidden = "fingerprint >= ?1 AND fingerprint < ?2";
        let any = format!("SELECT EXISTS(SELECT 1 FROM clips WHERE {of_hidden})");
        if self.db.query_row(&any, [MARK, AFTER], |r| r.get(0))? {
            // Until it works, they are for `expired_hidden`.
            self.holds.set(true);
            self.db.execute(&format!("DELETE FROM clips WHERE {of_hidden}"), [MARK, AFTER])?;
            self.log_left.set(true);
        }
        self.holds.set(false);
        Ok(())
    }

    pub(crate) fn let_go_all(&self) -> Result<()> {
        self.db.execute_batch("DELETE FROM held; DELETE FROM held_reps")
    }

    /// Makes hidden clips ordinary ones, because the user wants them: from here on they are
    /// in the file. All of them, or none if something goes wrong.
    pub fn keep_hidden(&self, ids: &[i64]) -> Result<()> {
        let kept = self.each(ids, |id| self.reveal(*id));
        self.noting(kept)
    }

    /// Writes a clip in the history, if it is a hidden one. The caller has begun a change.
    pub(crate) fn reveal(&self, id: i64) -> Result<()> {
        if !self.is_hidden(id)? {
            return Ok(());
        }
        if self.is_full() {
            return Err(disk_error(std::io::ErrorKind::StorageFull.into()));
        }
        let reps = self.representations(id)?;
        let sql = "SELECT page, kind FROM held JOIN clips ON id = clip WHERE clip = ?1";
        let (source_url, kind): (Option<String>, i64) = self.db.query_row(sql, [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let (c, kind) = (Capture { reps, source_url, ..Capture::default() }, Kind::from_i64(kind));
        let print = c.fingerprint(kind);
        let bytes: usize = c.reps.iter().map(|r| r.data.len()).sum();
        forget_cleared(&self.db, &print, self.clearing.get())?;
        let twin = "SELECT id FROM clips WHERE fingerprint = ?1";
        let twin = self.db.query_row(twin, [&print], |r| r.get(0)).optional()?;
        crate::store::join_twin(&self.db, id, twin)?;
        self.db.execute(
            "UPDATE clips SET title = ?2, fingerprint = ?3, source_url = ?4, bytes = ?5 WHERE id = ?1",
            params![id, c.title(kind), print, c.source_url, bytes as i64],
        )?;
        self.db.execute("UPDATE search SET folded = ?2 WHERE clip = ?1", params![id, c.search_text(kind)])?;
        crate::store::fill(&self.db, id, &c)?;
        self.let_go(&[id])
    }
}

/// What stays in memory of a copy: with large formats only the plain texts, and what an item
/// has when it has no plain text.
fn to_hold(c: &Capture) -> Vec<Representation> {
    let plain = |r: &Representation| r.uti == uti::TEXT;
    let formats: usize = c.reps.iter().filter(|r| !plain(r)).map(|r| r.data.len()).sum();
    let is_plain = |item| c.reps.iter().any(|r| r.item == item && plain(r));
    c.reps.iter().filter(|r| formats <= FORMATS || plain(r) || !is_plain(r.item)).cloned().collect()
}

/// An ordinary clip has just taken this fingerprint: the hidden one is not needed.
pub(crate) fn drop_twin(db: &Connection, print: &[u8]) -> Result<()> {
    db.execute("DELETE FROM clips WHERE id IN (SELECT clip FROM held WHERE fingerprint = ?1)", [print]).map(drop)
}
