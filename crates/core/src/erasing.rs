//! Takes clips off the disk a little at a time.
//!
//! Erasing means overwriting, and each byte is written about three times: zeros in the
//! log, zeros in the history, and what comes after moved into the gap. For a whole history
//! that takes seconds, and as much free space again. So it goes in steps: each one is
//! finished before the next begins, and the app has time for everything else in between.
//! With no space left at all, the first one takes that of a file kept for this.

use crate::Kind;
use crate::store::{DAMAGED_MS, DAY_MS, Retention, Store, disk_error, remove_if_there, remove_unfinished, sibling};
use rusqlite::{Connection, ErrorCode, MAIN_DB, OptionalExtension, Result, params};
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// The most that goes in a step. Many small clips take longer than their size says.
const CLIPS: usize = 100;
const BYTES: i64 = 8_000_000;
/// Pages of 4 KB given back to the disk in a step.
const PAGES: u32 = 2000;

/// Next to the history, so that clips can be erased also from a full disk.
pub(crate) const RESERVE: &str = "reserve";
/// More than a step ever needs.
const RESERVE_BYTES: u64 = 12_000_000;
/// It is made only where this much is left, and not with the last space of the user.
const ROOM_FOR_RESERVE: u64 = 4 * RESERVE_BYTES;
/// Without the reserve, copies are saved only with more than this: it leaves its own room
/// behind, and a little more.
const ROOM_FOR_COPIES: u64 = 2 * RESERVE_BYTES;

/// The fingerprint of the clip that is being overwritten, which no other clip can have. It
/// has lost everything else too, so nobody finds it, and no change can bring it back.
const LEAVING: &[u8] = &[];

/// Unpinned clips up to the number that this gives are being erased, and do not exist any
/// more for anybody. It is a number that SQLite leaves to the app at the very beginning of
/// the file: without that page nothing can be read, so what was cleared never comes back.
///
/// Nothing would notice another number there, and it would erase what nobody has cleared.
/// So the settings have it too, under `CLEARING`, and only both together are believed.
pub(crate) fn cleared(db: &Connection) -> Result<i64> {
    db.query_row("PRAGMA application_id", [], |r| r.get(0))
}
pub(crate) const CLEARING: &str = "clearing";

/// A step that changed nothing, and that would be tried again for ever.
fn stuck() -> rusqlite::Error {
    let error = rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_ERROR);
    rusqlite::Error::SqliteFailure(error, Some("nothing was erased".into()))
}

/// What the limits leave out: found once, erased in many steps.
pub(crate) struct Expired {
    limits: Retention,
    trusted: bool,
    /// Each clip with the time it was last used. Whoever uses it meanwhile saves it.
    clips: Vec<(i64, i64)>,
}

impl Store {
    /// Goes on from where the last run was stopped. Called while opening.
    pub(crate) fn resume_erasing(&self) -> Result<()> {
        let sql = "SELECT CAST(value AS INTEGER) FROM settings WHERE key = ?1";
        let (last, again) = (cleared(&self.db)?, self.db.query_row(sql, [CLEARING], |r| r.get(0)).optional()?);
        if last == again.unwrap_or(0) {
            self.clearing.set(last);
        } else {
            // One of them is wrong, and nobody can tell which. Better a clip that comes back
            // than one that is lost. With a full disk they stay as they are.
            let _ = self.set_clearing(0);
        }
        let sql = "SELECT id FROM clips WHERE fingerprint = ?1";
        self.leaving.set(self.db.query_row(sql, [LEAVING], |r| r.get(0)).optional()?.unwrap_or(0));
        Ok(())
    }

    fn set_clearing(&self, last: i64) -> Result<()> {
        let last = i32::try_from(last).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(0, last))?;
        let tx = self.db.unchecked_transaction()?;
        tx.pragma_update(None, "application_id", last)?;
        if last == 0 {
            tx.execute("DELETE FROM settings WHERE key = ?1", [CLEARING])?;
        } else {
            tx.execute("INSERT OR REPLACE INTO settings VALUES(?1, ?2)", params![CLEARING, last.to_string()])?;
        }
        tx.commit()?;
        self.clearing.set(last.into());
        Ok(())
    }

    /// The clips that there are for whoever looks, as a condition on this table.
    pub(crate) fn there(&self, clips: &str) -> String {
        let (last, leaving) = (self.clearing.get(), self.leaving.get());
        format!("(({clips}.pin IS NOT NULL OR {clips}.id > {last}) AND {clips}.id <> {leaving})")
    }

    /// Erases the first of these clips, as many as fit in a step, and returns how many are
    /// gone. It can be none, with a large one: it takes several steps by itself.
    pub fn erase_some(&self, ids: &[i64]) -> Result<usize> {
        let erased = self.with_reserve(|| self.try_erase_some(ids));
        self.noting(erased)
    }

    fn try_erase_some(&self, ids: &[i64]) -> Result<usize> {
        let Some(first) = ids.first() else { return Ok(0) };
        // The one that was begun comes before any other, and whatever has changed since.
        if self.leaving.get() != 0 {
            return self.leave_some().map(|_| 0);
        }
        if self.make_room()? {
            return Ok(0);
        }
        let (mut count, mut bytes) = (0, 0);
        for id in ids.iter().take(CLIPS) {
            let sql = "SELECT bytes FROM clips WHERE id = ?1";
            let size = self.db.prepare_cached(sql)?.query_row([id], |r| r.get::<_, i64>(0)).optional()?.unwrap_or(0);
            // Those before it are a step of their own, also when they are gone already.
            if count > 0 && bytes + size > BYTES {
                break;
            }
            bytes += size;
            count += 1;
        }
        if bytes > BYTES {
            self.start_leaving(*first)?;
            return self.leave_some().map(|_| 0);
        }
        self.each(&ids[..count], |id| self.db.execute("DELETE FROM clips WHERE id = ?1", [id]).map(drop))?;
        self.reclaim_some()?;
        Ok(count)
    }

    /// Takes everything from a clip but its contents, which are too large for a step.
    fn start_leaving(&self, id: i64) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        for table in ["search", "texts", "thumbs"] {
            tx.execute(&format!("DELETE FROM {table} WHERE clip = ?1"), [id])?;
        }
        let there = tx.execute(
            "UPDATE clips SET fingerprint = ?2, title = '', app_id = NULL, app_name = NULL, app_folded = NULL,
             source_url = NULL, first_at = 0, last_at = 0, pin = NULL, bytes = 0, name = NULL, name_folded = NULL
             WHERE id = ?1",
            params![id, LEAVING],
        )?;
        if there == 0 {
            return Err(stuck());
        }
        tx.commit()?;
        self.leaving.set(id);
        self.wiped.set(None);
        Ok(())
    }

    /// One more step for the clip that is leaving. True when it is gone.
    fn leave_some(&self) -> Result<bool> {
        let id = self.leaving.get();
        if self.make_room()? {
            return Ok(false);
        }
        // Its next contents, as many as fit.
        let (mut reps, mut bytes, mut all) = (Vec::new(), 0, true);
        let mut st = self.db.prepare_cached("SELECT rowid, length(data) FROM reps WHERE clip = ?1 ORDER BY rowid")?;
        let mut rows = st.query([id])?;
        while let Some(r) = rows.next()? {
            let (rep, size): (i64, i64) = (r.get(0)?, r.get(1)?);
            if !reps.is_empty() && (bytes + size > BYTES || reps.len() == CLIPS) {
                all = false;
                break;
            }
            reps.push(rep);
            bytes += size;
        }
        drop(rows);
        drop(st);
        if bytes > BYTES {
            self.wipe_some(reps[0], bytes)?;
            return Ok(false);
        }
        let mut gone = 0;
        if all {
            gone = self.db.execute("DELETE FROM clips WHERE id = ?1", [id])?;
        } else {
            self.each(reps, |rep| {
                gone += self.db.execute("DELETE FROM reps WHERE rowid = ?1", [rep])?;
                Ok(())
            })?;
        }
        if gone == 0 {
            return Err(stuck());
        }
        if all {
            self.leaving.set(0);
        }
        self.reclaim_some()?;
        Ok(all)
    }

    /// Overwrites a piece of a content larger than a step, or takes it away once it is all
    /// zeros. In one go it would need as much room again in the log.
    fn wipe_some(&self, rep: i64, size: i64) -> Result<()> {
        let from = self.wiped.get().filter(|(same, _)| *same == rep).map_or(0, |(_, done)| done);
        if from < size {
            let zeros = vec![0; (size - from).min(BYTES) as usize];
            let tx = self.db.unchecked_transaction()?;
            let mut contents = tx.blob_open(MAIN_DB, "reps", "data", rep, false)?;
            contents.write_at(&zeros, from as usize)?;
            contents.close()?;
            tx.commit()?;
            self.wiped.set(Some((rep, from + zeros.len() as i64)));
        } else {
            // Nothing to hide any more, and zeros again would take the same room.
            self.db.execute_batch("PRAGMA secure_delete = FAST")?;
            let gone = self.db.execute("DELETE FROM reps WHERE rowid = ?1", [rep]);
            self.db.execute_batch("PRAGMA secure_delete = ON")?;
            if gone? == 0 {
                return Err(stuck());
            }
            self.wiped.set(None);
        }
        self.log_left.set(true);
        self.empty_log_left()
    }

    /// Erases clips to the last one.
    pub fn delete_all(&self, ids: &[i64]) -> Result<()> {
        let mut left = ids;
        while !left.is_empty() {
            left = &left[self.erase_some(left)?..];
        }
        self.with_reserve(|| self.reclaim())
    }

    // MARK: The whole history

    /// Empties the history, keeping what is pinned: from now on nobody finds the other
    /// clips, and `clear_some` erases them. Damaged histories go too.
    pub fn start_clearing(&self) -> Result<()> {
        // First, and whatever happens to the rest: it works also with a full disk.
        let hidden = self.let_go_all();
        let unfinished = self.path().map_or(Ok(()), remove_unfinished);
        let damaged = self.delete_damaged(i64::MAX);
        let started = self.with_reserve(|| {
            let last = self.db.query_row("SELECT COALESCE(MAX(id), 0) FROM clips", [], |r| r.get(0))?;
            self.set_clearing(last)
        });
        self.noting(started)?;
        hidden.and(unfinished).and(damaged)
    }

    /// One more step. False when there is nothing left to clear.
    pub fn clear_some(&self) -> Result<bool> {
        if self.leaving.get() != 0 {
            let step = self.with_reserve(|| self.leave_some());
            return self.noting(step).map(|_| true);
        }
        if !self.is_clearing() {
            return Ok(false);
        }
        // From the end of the file, where the least has to be moved.
        let sql = "SELECT id FROM clips WHERE pin IS NULL AND id <= ?1 ORDER BY id DESC LIMIT ?2";
        let ids: Vec<i64> = self
            .db
            .prepare_cached(sql)?
            .query_map(params![self.clearing.get(), CLIPS as i64], |r| r.get(0))?
            .collect::<Result<_>>()?;
        if !ids.is_empty() {
            let before = self.db.total_changes();
            let gone = self.erase_some(&ids)?;
            return if gone > 0 && self.db.total_changes() == before { Err(stuck()) } else { Ok(true) };
        }
        if self.with_reserve(|| self.reclaim_some())? {
            return Ok(true);
        }
        self.with_reserve(|| self.set_clearing(0))?;
        self.make_reserve();
        Ok(false)
    }

    pub fn is_clearing(&self) -> bool {
        self.clearing.get() > 0
    }

    /// Gives back what is not erased yet.
    pub fn stop_clearing(&self) -> Result<()> {
        self.clearing.set(0);
        self.set_clearing(0)
    }

    /// The same as `start_clearing`, to the end. Returns how many clips there were.
    pub fn clear(&self) -> Result<u64> {
        let before = self.usage()?.0;
        let started = self.start_clearing();
        let kept = self.usage()?.0;
        while self.clear_some()? {}
        started.map(|()| before - kept)
    }

    // MARK: Limits

    /// Applies the limits, one step at a time. Returns how many clips were removed, and
    /// nothing once there is no more to do.
    pub fn enforce_some(&self, r: &Retention, now: i64) -> Result<Option<usize>> {
        let step = self.try_enforce_some(r, now);
        if !matches!(step, Ok(Some(_))) {
            self.expired.take();
        }
        self.noting(step)
    }

    fn try_enforce_some(&self, r: &Retention, now: i64) -> Result<Option<usize>> {
        if self.is_clearing() {
            // Those are leaving anyway.
            return Ok(None);
        }
        if self.leaving.get() != 0 {
            return self.with_reserve(|| self.leave_some()).map(|gone| Some(gone.into()));
        }
        let mut expired = self.expired.borrow_mut();
        if expired.as_ref().is_none_or(|e| e.limits != *r) {
            let trusted = self.with_reserve(|| self.trusts_clock(now))?;
            *expired = Some(Expired { limits: *r, trusted, clips: self.over(r, now, trusted)? });
        }
        let Some(Expired { trusted, clips, .. }) = expired.as_mut() else { return Ok(None) };
        let still = "SELECT EXISTS(SELECT 1 FROM clips WHERE id = ?1 AND last_at = ?2 AND pin IS NULL)";
        let mut still = self.db.prepare_cached(still)?;
        let mut ids = Vec::new();
        while ids.len() < CLIPS
            && let Some((id, at)) = clips.pop()
        {
            if still.query_row([id, at], |r| r.get(0))? {
                ids.push((id, at));
            }
        }
        drop(still);
        if !ids.is_empty() {
            let gone = self.erase_some(&ids.iter().map(|(id, _)| *id).collect::<Vec<_>>())?;
            clips.extend(ids.drain(gone..).rev());
            return Ok(Some(gone));
        }
        if self.with_reserve(|| self.reclaim_some())? {
            return Ok(Some(0));
        }
        self.empty_log_left()?;
        if *trusted {
            self.delete_damaged(now - DAMAGED_MS)?;
        }
        self.make_reserve();
        Ok(None)
    }

    /// The same, to the end. Returns how many clips were removed.
    pub fn enforce(&self, r: &Retention, now: i64) -> Result<usize> {
        let mut n = 0;
        while let Some(some) = self.enforce_some(r, now)? {
            n += some;
        }
        Ok(n)
    }

    /// The clips that are too old, or too many. The first to go comes last.
    fn over(&self, r: &Retention, now: i64, trusted: bool) -> Result<Vec<(i64, i64)>> {
        // Before this moment, for each kind.
        let since = |days: Option<u32>| {
            days.filter(|_| trusted).map_or(i64::MIN, |d| now.saturating_sub(i64::from(d) * DAY_MS))
        };
        let old = format!(
            "last_at < CASE kind WHEN {} THEN {} WHEN {} THEN {} ELSE {} END",
            Kind::Image as i64,
            since(r.image_days),
            Kind::File as i64,
            since(r.file_days),
            since(r.text_days),
        );
        // Newest first, keep adding sizes: what goes over the limit is out. Those that are too
        // old leave their room to the others.
        let too_many = format!(
            "SELECT id, last_at FROM (
                 SELECT id, last_at, SUM(bytes) OVER (ORDER BY last_at DESC, id DESC) AS total
                 FROM clips WHERE pin IS NULL AND NOT ({old})) WHERE total > ?1 ORDER BY last_at DESC, id DESC"
        );
        let too_old = format!("SELECT id, last_at FROM clips WHERE pin IS NULL AND ({old}) ORDER BY last_at DESC");
        let read = |r: &rusqlite::Row| Ok((r.get(0)?, r.get(1)?));
        let mut over = Vec::new();
        if let Some(max) = r.max_bytes {
            let max = i64::try_from(max).unwrap_or(i64::MAX);
            over = self.db.prepare(&too_many)?.query_map([max], read)?.collect::<Result<_>>()?;
        }
        for row in self.db.prepare(&too_old)?.query_map([], read)? {
            over.push(row?);
        }
        Ok(over)
    }

    // MARK: Space

    fn free_pages(&self) -> Result<u32> {
        self.db.query_row("PRAGMA freelist_count", [], |r| r.get(0))
    }

    /// Before erasing more, gives back the space of a large clip. False when there is none.
    fn make_room(&self) -> Result<bool> {
        let free = self.free_pages()?;
        if free <= PAGES {
            return Ok(false);
        }
        self.reclaim_some()?;
        Ok(self.free_pages()? < free)
    }

    /// Gives freed space back to the disk, a step of it. Returns whether there is more, and
    /// that it can be given back.
    fn reclaim_some(&self) -> Result<bool> {
        let free = self.free_pages()?;
        // incremental_vacuum frees one page each time it is asked, so it must be run to the end.
        let mut st = self.db.prepare_cached(&format!("PRAGMA incremental_vacuum({PAGES})"))?;
        let mut rows = st.query([])?;
        while rows.next()?.is_some() {}
        drop(rows);
        self.log_left.set(true);
        self.empty_log_left()?;
        let left = self.free_pages()?;
        Ok(left > 0 && left < free)
    }

    /// All of it.
    pub(crate) fn reclaim(&self) -> Result<()> {
        while self.reclaim_some()? {}
        Ok(())
    }

    /// Does something that frees space, and that first needs a little of it.
    fn with_reserve<T>(&self, work: impl Fn() -> Result<T>) -> Result<T> {
        work().or_else(|e| if self.path().is_some_and(|p| give_reserve(p, &e)) { work() } else { Err(e) })
    }

    /// Whether a copy has to be refused. After the reserve was used, what is left of it is
    /// for erasing: copies would take it all, and nothing could ever be erased again.
    pub(crate) fn is_full(&self) -> bool {
        self.path().is_some_and(|p| !sibling(p, RESERVE).exists() && room(p).is_some_and(|r| r < ROOM_FOR_COPIES))
    }

    /// Puts the reserve there, if it is not and there is plenty of space.
    fn make_reserve(&self) {
        let Some(path) = self.path() else { return };
        let file = sibling(path, RESERVE);
        let there = std::fs::metadata(&file).is_ok_and(|m| m.len() == RESERVE_BYTES);
        if there || room(path).is_none_or(|r| r < ROOM_FOR_RESERVE) {
            return;
        }
        let write = || {
            remove_if_there(&file)?;
            let mut out =
                OpenOptions::new().write(true).create_new(true).mode(0o600).open(&file).map_err(disk_error)?;
            // Real bytes: a file that only says how large it is takes no space.
            let some = [0x5A; 100_000];
            (0..RESERVE_BYTES / some.len() as u64).try_for_each(|_| out.write_all(&some)).map_err(disk_error)
        };
        if write().is_err() {
            let _ = std::fs::remove_file(&file);
        }
    }
}

/// Deletes the reserve if this error comes from a full disk. Returns whether to try again.
pub(crate) fn give_reserve(history: &Path, e: &rusqlite::Error) -> bool {
    // With no space for the log or its index, SQLite cannot even open the history.
    let space = [ErrorCode::DiskFull, ErrorCode::CannotOpen, ErrorCode::SystemIoFailure];
    e.sqlite_error_code().is_some_and(|c| space.contains(&c))
        && room(history).is_some_and(|r| r < RESERVE_BYTES)
        && std::fs::remove_file(sibling(history, RESERVE)).is_ok()
}

/// Bytes left for the user on the disk of the history.
pub fn room(history: &Path) -> Option<u64> {
    let dir = std::ffi::CString::new(history.parent()?.as_os_str().as_bytes()).ok()?;
    let mut s = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: a path that ends with zero, and a place for the answer, which is read only
    // when there is one.
    let s = unsafe { (libc::statvfs(dir.as_ptr(), s.as_mut_ptr()) == 0).then(|| s.assume_init()) }?;
    Some(u64::from(s.f_bavail) * s.f_frsize as u64)
}
