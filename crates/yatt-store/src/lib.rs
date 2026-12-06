//! SQLite persistence for yatt: one WAL-mode file in Application Support.
//!
//! The in-memory [`yatt_core::Board`] and [`yatt_core::Timer`] are the live state;
//! the store writes the rows they change and the [`Effect`]s the timer emits.

mod notes;
mod schema;

pub use notes::NoteFiles;

use std::path::{Path, PathBuf};

use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row, params};
use uuid::Uuid;
use yatt_core::{Effect, Priority, ProjectId, Status, Task, TaskId, Timer};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Migration(#[from] rusqlite_migration::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("corrupt row: {0}")]
    Corrupt(String),
    #[error(
        "database was written by a newer version of yatt (db version {db_version}, this build knows {app_version})"
    )]
    DatabaseTooNew { db_version: i64, app_version: usize },
}

pub type Result<T> = std::result::Result<T, StoreError>;

const TIMER_KEY: &str = "timer";

/// Time tracked on one task.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TaskTime {
    pub total_ms: i64,
    pub today_ms: i64,
    /// Completed work sessions in which this task had time.
    pub pomodoros: u32,
}

/// One tracked interval on a task. `ended_at` is `None` while it is still running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeEntry {
    pub started_at: Timestamp,
    pub ended_at: Option<Timestamp>,
}

/// One tracked interval with its id, for editing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryRow {
    pub id: String,
    pub task: TaskId,
    pub started_at: Timestamp,
    pub ended_at: Option<Timestamp>,
}

pub struct Store {
    conn: Connection,
    /// Each task's note as a Markdown file (none for an in-memory store).
    notes: Option<NoteFiles>,
}

impl Store {
    /// Opens (or creates) the database at `path`. Every commit is on disk before
    /// it returns, and an existing database is first copied to `backups/` next to
    /// it, once a day, so neither a bad migration nor a bad day loses the board.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let existed = path.metadata().is_ok_and(|m| m.len() > 0);
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // FULL: a commit survives a crash or power loss, not only the app quitting.
        conn.pragma_update(None, "synchronous", "FULL")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        if existed {
            let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
            if check != "ok" {
                return Err(StoreError::Corrupt(format!(
                    "{}: {check}; backups are in {}",
                    path.display(),
                    backup_dir(path).display()
                )));
            }
            backup_daily(&conn, path)?;
            backup_pending_migrations(&conn, path)?;
        }
        let mut store = Self::init(conn)?;
        let dir = std::env::var_os("YATT_NOTES")
            .map(PathBuf::from)
            .unwrap_or_else(|| path.parent().unwrap_or(Path::new(".")).join("notes"));
        // The mirror is a convenience: if it cannot start, the app still opens.
        if let Err(e) = store.attach_notes(&dir) {
            eprintln!("yatt: notes folder {}: {e}", dir.display());
            store.notes = None;
        }
        Ok(store)
    }

    /// Keeps notes as files in `dir` from now on: notes edited there win over
    /// the database, and every task without a file gets one.
    pub fn attach_notes(&mut self, dir: &Path) -> Result<()> {
        let files = NoteFiles::open(dir).map_err(io)?;
        self.notes = Some(files);
        let tasks = self.load_tasks()?;
        let notes = self.notes.as_ref().expect("just set");
        for t in &tasks {
            if t.deleted_at.is_none()
                && let Err(e) = notes.sync(t)
            {
                eprintln!("yatt: note file for {}: {e}", t.id.0);
            }
        }
        Ok(())
    }

    /// The folder the notes live in, if they are kept as files.
    pub fn notes_dir(&self) -> Option<&Path> {
        self.notes.as_ref().map(|n| n.dir())
    }

    fn sync_note(&self, t: &Task) -> Result<()> {
        if let Some(n) = &self.notes
            && let Err(e) = n.sync(t)
        {
            eprintln!("yatt: note file for {}: {e}", t.id.0);
        }
        Ok(())
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let db_version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let app_version = schema::migration_count() as i64;
        if db_version > app_version {
            eprintln!(
                "yatt: database user_version {db_version} is ahead of this build's {} migrations",
                schema::migration_count()
            );
            return Err(StoreError::DatabaseTooNew {
                db_version,
                app_version: schema::migration_count(),
            });
        }
        schema::migrations().to_latest(&mut conn)?;
        Ok(Self { conn, notes: None })
    }

    // ---- tasks ----

    pub fn load_tasks(&self) -> Result<Vec<Task>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, notes, status, position, project_id, priority, due_at, estimate_pomodoros,
                    created_at, updated_at, completed_at, deleted_at, color, icon, archived_at, status_before_done
             FROM tasks",
        )?;
        let rows = stmt.query_map([], task_from_row)?;
        let mut tasks: Vec<Task> = rows.map(|r| r?).collect::<Result<_>>()?;
        let mut tags: std::collections::HashMap<String, Vec<String>> = Default::default();
        let mut stmt = self.conn.prepare(
            "SELECT tt.task_id, t.name FROM task_tags tt JOIN tags t ON t.id = tt.tag_id
             WHERE t.deleted_at IS NULL ORDER BY tt.task_id, tt.position",
        )?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (task, name) = row?;
            tags.entry(task).or_default().push(name);
        }
        let mut steps: std::collections::HashMap<String, Vec<yatt_core::Subtask>> =
            Default::default();
        let mut stmt = self.conn.prepare(
            "SELECT task_id, title, done FROM subtasks WHERE deleted_at IS NULL
             ORDER BY task_id, position, created_at",
        )?;
        for row in stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })? {
            let (task, title, done) = row?;
            steps
                .entry(task)
                .or_default()
                .push(yatt_core::Subtask { title, done });
        }
        for t in &mut tasks {
            if let Some(body) = self.notes.as_ref().and_then(|n| n.body(t.id)) {
                t.notes = body;
            }
            let key = t.id.0.to_string();
            t.tags = tags.remove(&key).unwrap_or_default();
            t.subtasks = steps.remove(&key).unwrap_or_default();
        }
        Ok(tasks)
    }

    pub fn save_task(&self, t: &Task) -> Result<()> {
        save_task(&self.conn, t)?;
        self.sync_note(t)
    }

    pub fn save_tasks<'a>(&mut self, tasks: impl IntoIterator<Item = &'a Task>) -> Result<()> {
        let tasks: Vec<&Task> = tasks.into_iter().collect();
        let tx = self.conn.transaction()?;
        tasks.iter().try_for_each(|t| save_task(&tx, t))?;
        tx.commit()?;
        tasks.iter().try_for_each(|t| self.sync_note(t))
    }

    /// Drops tasks for good (emptying the trash). Their tracked time stays in
    /// the stats, just without a task.
    pub fn purge_tasks(&mut self, ids: &[TaskId]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for id in ids {
            let id = id.0.to_string();
            tx.execute(
                "UPDATE time_entries SET task_id = NULL WHERE task_id = ?1",
                [&id],
            )?;
            tx.execute("DELETE FROM subtasks WHERE task_id = ?1", [&id])?;
            tx.execute("DELETE FROM task_tags WHERE task_id = ?1", [&id])?;
            tx.execute("DELETE FROM tasks WHERE id = ?1", [&id])?;
        }
        tx.commit()?;
        if let Some(n) = &self.notes {
            for id in ids {
                let _ = n.purge(*id);
            }
        }
        Ok(())
    }

    // ---- timer ----

    pub fn load_timer(&self) -> Result<Option<Timer>> {
        let json: Option<String> = self
            .conn
            .query_row("SELECT value FROM kv WHERE key = ?1", [TIMER_KEY], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(json.map(|j| serde_json::from_str(&j)).transpose()?)
    }

    pub fn save_timer(&self, timer: &Timer) -> Result<()> {
        self.conn.execute(
            "INSERT INTO kv (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![TIMER_KEY, serde_json::to_string(timer)?],
        )?;
        Ok(())
    }

    /// Writes timer effects and the timer state in one transaction, so a crash
    /// never leaves entries and the timer disagreeing.
    pub fn apply_timer(&mut self, effects: &[Effect], timer: &Timer) -> Result<()> {
        let tx = self.conn.transaction()?;
        for e in effects {
            match *e {
                Effect::SessionStarted {
                    id,
                    kind,
                    planned_secs,
                    at,
                } => {
                    tx.execute(
                        "INSERT INTO focus_sessions (id, kind, planned_secs, started_at) VALUES (?1, ?2, ?3, ?4)",
                        params![id.0.to_string(), kind.as_str(), planned_secs, ms(at)],
                    )?;
                }
                Effect::SessionEnded { id, outcome, at } => {
                    tx.execute(
                        "UPDATE focus_sessions SET ended_at = ?2, outcome = ?3 WHERE id = ?1",
                        params![id.0.to_string(), ms(at), outcome.as_str()],
                    )?;
                }
                Effect::EntryOpened { task, session, at } => {
                    tx.execute(
                        "INSERT INTO time_entries (id, task_id, session_id, started_at, source)
                         SELECT ?1, ?2, ?3, ?4,
                                CASE kind WHEN 'stopwatch' THEN 'stopwatch' ELSE 'pomodoro' END
                         FROM focus_sessions WHERE id = ?3",
                        params![
                            Uuid::now_v7().to_string(),
                            task.0.to_string(),
                            session.0.to_string(),
                            ms(at)
                        ],
                    )?;
                }
                Effect::EntryClosed { task, session, at } => {
                    tx.execute(
                        "UPDATE time_entries SET ended_at = ?3
                         WHERE task_id = ?1 AND session_id = ?2 AND ended_at IS NULL",
                        params![task.0.to_string(), session.0.to_string(), ms(at)],
                    )?;
                }
                Effect::PhaseFinished { .. } => {}
            }
        }
        tx.execute(
            "INSERT INTO kv (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![TIMER_KEY, serde_json::to_string(timer)?],
        )?;
        tx.commit()?;
        Ok(())
    }

    // ---- stats ----

    /// Total, today's time and pomodoro count for a task. Open entries count up to `now`.
    pub fn task_time(
        &self,
        task: TaskId,
        day_start: Timestamp,
        now: Timestamp,
    ) -> Result<TaskTime> {
        let id = task.0.to_string();
        let (now, day) = (ms(now), ms(day_start));
        let (total_ms, today_ms): (i64, i64) = self.conn.query_row(
            "SELECT
                COALESCE(SUM(COALESCE(ended_at, ?2) - started_at), 0),
                COALESCE(SUM(MAX(0, COALESCE(ended_at, ?2) - MAX(started_at, ?3))), 0)
             FROM time_entries WHERE task_id = ?1",
            params![id, now, day],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        // A pomodoro counts for a task only if it was in work for at least a minute of it.
        let pomodoros: u32 = self.conn.query_row(
            "SELECT COUNT(*) FROM (SELECT s.id FROM focus_sessions s
             JOIN time_entries e ON e.session_id = s.id
             WHERE e.task_id = ?1 AND s.kind = 'work' AND s.outcome = 'completed'
             GROUP BY s.id
             HAVING SUM(COALESCE(e.ended_at, ?2) - e.started_at) >= 60000)",
            params![id, now],
            |r| r.get(0),
        )?;
        Ok(TaskTime {
            total_ms,
            today_ms,
            pomodoros,
        })
    }

    /// The task's latest time entries, newest first.
    pub fn recent_entries(&self, task: TaskId, limit: usize) -> Result<Vec<TimeEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT started_at, ended_at FROM time_entries WHERE task_id = ?1
             ORDER BY started_at DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![task.0.to_string(), limit as i64], |r| {
            Ok(TimeEntry {
                started_at: ts(r.get(0)?)?,
                ended_at: r.get::<_, Option<i64>>(1)?.map(ts).transpose()?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Every time entry of the task, newest first, with ids.
    pub fn entries(&self, task: TaskId) -> Result<Vec<EntryRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, started_at, ended_at FROM time_entries WHERE task_id = ?1
             ORDER BY started_at DESC",
        )?;
        let rows = stmt.query_map(params![task.0.to_string()], |r| {
            Ok(EntryRow {
                id: r.get(0)?,
                task,
                started_at: ts(r.get(1)?)?,
                ended_at: r.get::<_, Option<i64>>(2)?.map(ts).transpose()?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// One entry by id.
    pub fn entry(&self, id: &str) -> Result<Option<EntryRow>> {
        let mut stmt = self
            .conn
            .prepare("SELECT task_id, started_at, ended_at FROM time_entries WHERE id = ?1")?;
        let mut rows = stmt.query_map(params![id], |r| {
            let task: Option<String> = r.get(0)?;
            Ok((
                task,
                ts(r.get(1)?)?,
                r.get::<_, Option<i64>>(2)?.map(ts).transpose()?,
            ))
        })?;
        match rows.next().transpose()? {
            Some((Some(task), started_at, ended_at)) => Ok(Some(EntryRow {
                id: id.to_string(),
                task: TaskId(uuid(task)?),
                started_at,
                ended_at,
            })),
            _ => Ok(None),
        }
    }

    /// Moves an entry's start and end.
    pub fn set_entry(&self, id: &str, start: Timestamp, end: Option<Timestamp>) -> Result<()> {
        self.conn.execute(
            "UPDATE time_entries SET started_at = ?2, ended_at = ?3 WHERE id = ?1",
            params![id, ms(start), end.map(ms)],
        )?;
        Ok(())
    }

    /// Adds an entry written by hand.
    pub fn add_entry(
        &self,
        id: &str,
        task: TaskId,
        start: Timestamp,
        end: Timestamp,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO time_entries (id, task_id, started_at, ended_at, source)
             VALUES (?1, ?2, ?3, ?4, 'manual')",
            params![id, task.0.to_string(), ms(start), ms(end)],
        )?;
        Ok(())
    }

    /// Removes an entry.
    pub fn delete_entry(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM time_entries WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Wall-clock time worked in `[from, to)`. Parallel entries on several tasks
    /// are merged, so an hour on two tasks counts as one hour here.
    pub fn worked_ms(&self, from: Timestamp, to: Timestamp, now: Timestamp) -> Result<i64> {
        let (from, to, now) = (ms(from), ms(to), ms(now));
        let mut stmt = self.conn.prepare(
            "SELECT MAX(started_at, ?1), MIN(COALESCE(ended_at, ?3), ?2) FROM time_entries
             WHERE started_at < ?2 AND COALESCE(ended_at, ?3) > ?1
             ORDER BY 1",
        )?;
        let spans = stmt
            .query_map(params![from, to, now], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(merged_len(spans))
    }
}

/// How many daily copies `backups/` keeps.
const BACKUPS_KEPT: usize = 14;

fn backup_dir(db: &Path) -> std::path::PathBuf {
    db.with_file_name("backups")
}

/// Copies the database to `backups/<name>-<date>.sqlite` unless today's copy is
/// there already, and drops the oldest beyond [`BACKUPS_KEPT`].
fn backup_daily(conn: &Connection, db: &Path) -> Result<()> {
    let dir = backup_dir(db);
    std::fs::create_dir_all(&dir).map_err(io)?;
    let stem = db.file_stem().and_then(|s| s.to_str()).unwrap_or("yatt");
    let today = Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::system())
        .date();
    let target = dir.join(format!("{stem}-{today}.sqlite"));
    if !target.exists() {
        // A consistent copy of a live database, WAL included, written to a
        // temporary name first so a half-written copy never passes for a backup.
        let tmp = target.with_extension("sqlite-tmp");
        let _ = std::fs::remove_file(&tmp);
        conn.execute("VACUUM INTO ?1", [tmp.to_string_lossy()])?;
        std::fs::rename(&tmp, &target).map_err(io)?;
    }
    let prefix = format!("{stem}-");
    let mut copies: Vec<_> = std::fs::read_dir(&dir)
        .map_err(io)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension().is_some_and(|x| x == "sqlite")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&prefix))
        })
        .collect();
    // Dates sort as text.
    copies.sort();
    let extra = copies.len().saturating_sub(BACKUPS_KEPT);
    for old in &copies[..extra] {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

/// When migrations are pending, keeps one more timestamped copy first, so a
/// bad migration can be undone by hand even between the daily backups.
fn backup_pending_migrations(conn: &Connection, db: &Path) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version >= schema::migration_count() as i64 {
        return Ok(());
    }
    let dir = backup_dir(db);
    std::fs::create_dir_all(&dir).map_err(io)?;
    let stem = db.file_stem().and_then(|s| s.to_str()).unwrap_or("yatt");
    let target = dir.join(format!("{stem}-premigrate-{}.sqlite", stamp()));
    let tmp = target.with_extension("sqlite-tmp");
    let _ = std::fs::remove_file(&tmp);
    conn.execute("VACUUM INTO ?1", [tmp.to_string_lossy()])?;
    std::fs::rename(&tmp, &target).map_err(io)?;
    Ok(())
}

/// UTC timestamp for backup file names: `20261203-143052`.
fn stamp() -> String {
    Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::UTC)
        .strftime("%Y%m%d-%H%M%S")
        .to_string()
}

/// Renames the database and its `-wal` / `-shm` sidecars to timestamped names
/// in the same directory. Nothing is deleted: the old data stays as
/// `<name>-reset-<stamp>.sqlite` and can be moved back or inspected. The
/// caller must have closed the database first.
pub fn move_database_aside(db: &Path) -> Result<Vec<PathBuf>> {
    let dir = db.parent().unwrap_or_else(|| Path::new("."));
    let stem = db.file_stem().and_then(|s| s.to_str()).unwrap_or("yatt");
    let ext = db.extension().and_then(|s| s.to_str()).unwrap_or("sqlite");
    let base = format!("{stem}.{ext}");
    let stamp = stamp();
    let mut moved = Vec::new();
    for suffix in ["", "-wal", "-shm"] {
        let from = dir.join(format!("{base}{suffix}"));
        if !from.exists() {
            continue;
        }
        // Same-second repeats get a counter so nothing is overwritten.
        let mut to = dir.join(format!("{stem}-reset-{stamp}.{ext}{suffix}"));
        for n in 1.. {
            if !to.exists() {
                break;
            }
            to = dir.join(format!("{stem}-reset-{stamp}-{n}.{ext}{suffix}"));
        }
        std::fs::rename(&from, &to).map_err(io)?;
        moved.push(to);
    }
    Ok(moved)
}

fn io(e: std::io::Error) -> StoreError {
    StoreError::Corrupt(e.to_string())
}

fn merged_len(sorted: Vec<(i64, i64)>) -> i64 {
    let mut total = 0;
    let mut cur: Option<(i64, i64)> = None;
    for (s, e) in sorted {
        match cur {
            Some((cs, ce)) if s <= ce => cur = Some((cs, ce.max(e))),
            Some((cs, ce)) => {
                total += ce - cs;
                cur = Some((s, e));
            }
            None => cur = Some((s, e)),
        }
    }
    total + cur.map_or(0, |(s, e)| e - s)
}

fn save_task(conn: &Connection, t: &Task) -> Result<()> {
    conn.execute(
        "INSERT INTO tasks (id, title, notes, status, position, project_id, priority, due_at, estimate_pomodoros,
                            created_at, updated_at, completed_at, deleted_at, color, icon, archived_at, status_before_done)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
         ON CONFLICT(id) DO UPDATE SET
            title = excluded.title, notes = excluded.notes, status = excluded.status,
            position = excluded.position, project_id = excluded.project_id, priority = excluded.priority,
            due_at = excluded.due_at, estimate_pomodoros = excluded.estimate_pomodoros,
            updated_at = excluded.updated_at, completed_at = excluded.completed_at,
            deleted_at = excluded.deleted_at, color = excluded.color, icon = excluded.icon,
            archived_at = excluded.archived_at, status_before_done = excluded.status_before_done",
        params![
            t.id.0.to_string(),
            t.title,
            t.notes,
            t.status.as_str(),
            t.position,
            t.project_id.map(|p| p.0.to_string()),
            t.priority.as_i64(),
            t.due_at.map(ms),
            t.estimate_pomodoros,
            ms(t.created_at),
            ms(t.updated_at),
            t.completed_at.map(ms),
            t.deleted_at.map(ms),
            t.color,
            t.icon,
            t.archived_at.map(ms),
            t.status_before_done.map(|s| s.as_str()),
        ],
    )?;
    save_tags(conn, t)?;
    save_subtasks(conn, t)
}

/// Rewrites the task's subtasks (their order is their position).
fn save_subtasks(conn: &Connection, t: &Task) -> Result<()> {
    let id = t.id.0.to_string();
    conn.execute("DELETE FROM subtasks WHERE task_id = ?1", [&id])?;
    for (i, s) in t.subtasks.iter().enumerate() {
        conn.execute(
            "INSERT INTO subtasks (id, task_id, title, done, position, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![
                Uuid::now_v7().to_string(),
                id,
                s.title,
                s.done,
                format!("{i:06}"),
                ms(t.updated_at)
            ],
        )?;
    }
    Ok(())
}

/// Rewrites the task's tag list (tag names are shared, one row each).
fn save_tags(conn: &Connection, t: &Task) -> Result<()> {
    let id = t.id.0.to_string();
    conn.execute("DELETE FROM task_tags WHERE task_id = ?1", [&id])?;
    for (i, name) in t.tags.iter().enumerate() {
        conn.execute(
            "INSERT INTO tags (id, name, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)
             ON CONFLICT(name) DO UPDATE SET deleted_at = NULL",
            params![Uuid::now_v7().to_string(), name, ms(t.updated_at)],
        )?;
        conn.execute(
            "INSERT OR REPLACE INTO task_tags (task_id, tag_id, position)
             SELECT ?1, id, ?3 FROM tags WHERE name = ?2",
            params![id, name, i as i64],
        )?;
    }
    Ok(())
}

fn ms(t: Timestamp) -> i64 {
    t.as_millisecond()
}

fn ts(v: i64) -> rusqlite::Result<Timestamp> {
    Timestamp::from_millisecond(v).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

fn uuid(s: String) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(&s).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

fn task_from_row(r: &Row<'_>) -> rusqlite::Result<Result<Task>> {
    let status: String = r.get(3)?;
    let Some(status) = Status::parse(&status) else {
        return Ok(Err(StoreError::Corrupt(format!("task status {status:?}"))));
    };
    Ok(Ok(Task {
        id: TaskId(uuid(r.get(0)?)?),
        title: r.get(1)?,
        notes: r.get(2)?,
        status,
        position: r.get(4)?,
        project_id: r
            .get::<_, Option<String>>(5)?
            .map(uuid)
            .transpose()?
            .map(ProjectId),
        priority: Priority::from_i64(r.get(6)?),
        due_at: r.get::<_, Option<i64>>(7)?.map(ts).transpose()?,
        estimate_pomodoros: r.get(8)?,
        created_at: ts(r.get(9)?)?,
        updated_at: ts(r.get(10)?)?,
        completed_at: r.get::<_, Option<i64>>(11)?.map(ts).transpose()?,
        deleted_at: r.get::<_, Option<i64>>(12)?.map(ts).transpose()?,
        color: r.get(13)?,
        icon: r.get(14)?,
        archived_at: r.get::<_, Option<i64>>(15)?.map(ts).transpose()?,
        status_before_done: r
            .get::<_, Option<String>>(16)?
            .and_then(|s| Status::parse(&s)),
        tags: Vec::new(),
        subtasks: Vec::new(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use yatt_core::{Board, Command, History, Mode, Placement};

    fn t(secs: i64) -> Timestamp {
        Timestamp::from_second(1_800_000_000 + secs).unwrap()
    }

    #[test]
    fn archive_and_purge_roundtrip() {
        let mut store = Store::open_in_memory().unwrap();
        let mut task = Task::new(TaskId::new(), "x", Status::Done, "a0".into(), t(0));
        task.archived_at = Some(t(5));
        store.save_task(&task).unwrap();
        assert_eq!(store.load_tasks().unwrap()[0].archived_at, Some(t(5)));
        store.purge_tasks(&[task.id]).unwrap();
        assert!(store.load_tasks().unwrap().is_empty());
    }

    #[test]
    fn tasks_roundtrip() {
        let mut store = Store::open_in_memory().unwrap();
        let (mut board, mut h) = (Board::default(), History::default());
        let id = TaskId::new();
        let a = h
            .execute(
                &mut board,
                Command::Create {
                    id,
                    title: "Plan".into(),
                    status: Status::Backlog,
                    placement: Placement::Bottom,
                },
                t(0),
            )
            .unwrap();
        store
            .save_tasks(a.changed.iter().filter_map(|id| board.get(*id)))
            .unwrap();
        h.execute(
            &mut board,
            Command::Move {
                id,
                status: Status::Done,
                placement: Placement::Top,
            },
            t(10),
        )
        .unwrap();
        // The card's own colour and icon survive too.
        h.execute(
            &mut board,
            Command::SetLook {
                id,
                color: Some(3),
                icon: Some("star.fill".into()),
            },
            t(11),
        )
        .unwrap();
        store.save_task(board.get(id).unwrap()).unwrap();

        let loaded = store.load_tasks().unwrap();
        assert_eq!(loaded, vec![board.get(id).unwrap().clone()]);
        assert_eq!(loaded[0].color, Some(3));
    }

    #[test]
    fn parallel_tasks_get_full_time_but_day_total_is_merged() {
        let mut store = Store::open_in_memory().unwrap();
        let mut board = Board::default();
        let (a, b) = (TaskId::new(), TaskId::new());
        for (id, title) in [(a, "a"), (b, "b")] {
            board
                .apply(
                    Command::Create {
                        id,
                        title: title.into(),
                        status: Status::Backlog,
                        placement: Placement::Bottom,
                    },
                    t(0),
                )
                .unwrap();
            store.save_task(board.get(id).unwrap()).unwrap();
        }

        let mut timer = Timer::default();
        let mut fx = timer.add_task(a, t(0));
        fx.extend(timer.add_task(b, t(0)));
        fx.extend(timer.start(Mode::Pomodoro, t(0)));
        store.apply_timer(&fx, &timer).unwrap();
        let fx = timer.tick(t(1500));
        store.apply_timer(&fx, &timer).unwrap();

        for id in [a, b] {
            let time = store.task_time(id, t(0), t(2000)).unwrap();
            assert_eq!(
                time,
                TaskTime {
                    total_ms: 1_500_000,
                    today_ms: 1_500_000,
                    pomodoros: 1
                }
            );
        }
        assert_eq!(
            store.worked_ms(t(0), t(86_400), t(2000)).unwrap(),
            1_500_000
        );

        // Timer state survives a reopen.
        assert_eq!(store.load_timer().unwrap(), Some(timer));
    }

    #[test]
    fn open_entry_counts_up_to_now() {
        let mut store = Store::open_in_memory().unwrap();
        let mut board = Board::default();
        let a = TaskId::new();
        board
            .apply(
                Command::Create {
                    id: a,
                    title: "a".into(),
                    status: Status::Backlog,
                    placement: Placement::Bottom,
                },
                t(0),
            )
            .unwrap();
        store.save_task(board.get(a).unwrap()).unwrap();
        let mut timer = Timer::default();
        let mut fx = timer.add_task(a, t(0));
        fx.extend(timer.start(Mode::Stopwatch, t(0)));
        store.apply_timer(&fx, &timer).unwrap();
        assert_eq!(store.task_time(a, t(0), t(90)).unwrap().total_ms, 90_000);
        assert_eq!(
            store.recent_entries(a, 5).unwrap(),
            [TimeEntry {
                started_at: t(0),
                ended_at: None
            }]
        );
    }

    #[test]
    fn reopening_keeps_tasks_and_backs_up_once_a_day() {
        let dir = std::env::temp_dir().join(format!("yatt-store-{}", Uuid::now_v7()));
        let db = dir.join("yatt.sqlite");
        let mut board = Board::default();
        let id = TaskId::new();
        board
            .apply(
                Command::Create {
                    id,
                    title: "a".into(),
                    status: Status::Backlog,
                    placement: Placement::Bottom,
                },
                t(0),
            )
            .unwrap();
        board
            .apply(
                Command::SetNotes {
                    id,
                    notes: "заметка".into(),
                },
                t(1),
            )
            .unwrap();
        {
            let store = Store::open(&db).unwrap();
            store.save_task(board.get(id).unwrap()).unwrap();
            // A fresh database has nothing to back up.
            assert!(!backup_dir(&db).exists());
        }
        for _ in 0..2 {
            let store = Store::open(&db).unwrap();
            assert_eq!(store.load_tasks().unwrap()[0].notes, "заметка");
        }
        let backups: Vec<_> = std::fs::read_dir(backup_dir(&db)).unwrap().collect();
        assert_eq!(backups.len(), 1);
        let copy = Store::open(&backups[0].as_ref().unwrap().path()).unwrap();
        assert_eq!(copy.load_tasks().unwrap()[0].notes, "заметка");
        drop(copy);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn merge_overlapping_spans() {
        assert_eq!(merged_len(vec![(0, 10), (5, 15), (20, 30)]), 25);
        assert_eq!(merged_len(vec![]), 0);
    }

    #[test]
    fn subtasks_roundtrip_in_order() {
        let mut store = Store::open_in_memory().unwrap();
        let mut a = Task::new(TaskId::new(), "a", Status::Backlog, "a0".into(), t(0));
        a.subtasks = vec![
            yatt_core::Subtask {
                title: "one".into(),
                done: true,
            },
            yatt_core::Subtask {
                title: "two".into(),
                done: false,
            },
        ];
        store.save_task(&a).unwrap();
        a.subtasks.remove(0);
        store.save_task(&a).unwrap();
        let loaded = store.load_tasks().unwrap();
        assert_eq!(loaded[0].subtasks.len(), 1);
        assert_eq!(loaded[0].subtasks[0].title, "two");
        assert!(!loaded[0].subtasks[0].done);
    }

    #[test]
    fn tags_roundtrip_in_order() {
        let mut store = Store::open_in_memory().unwrap();
        let mut a = Task::new(TaskId::new(), "a", Status::Backlog, "a0".into(), t(0));
        a.tags = vec!["motion".into(), "marketing".into()];
        let mut b = Task::new(TaskId::new(), "b", Status::Backlog, "a1".into(), t(0));
        b.tags = vec!["marketing".into()];
        store.save_tasks([&a, &b]).unwrap();
        let mut loaded = store.load_tasks().unwrap();
        loaded.sort_by(|x, y| x.title.cmp(&y.title));
        assert_eq!(loaded[0].tags, ["motion", "marketing"]);
        assert_eq!(loaded[1].tags, ["marketing"]);
        a.tags = vec!["marketing".into()];
        store.save_task(&a).unwrap();
        let mut loaded = store.load_tasks().unwrap();
        loaded.sort_by(|x, y| x.title.cmp(&y.title));
        assert_eq!(loaded[0].tags, ["marketing"]);
    }

    #[test]
    fn review_migration_keeps_rows_and_accepts_the_new_status() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        schema::migrations().to_version(&mut conn, 3).unwrap();
        conn.execute(
            "INSERT INTO tasks (id, title, status, position, created_at, updated_at)
             VALUES ('a', 'old', 'in_progress', 'a0', 1, 1)",
            [],
        )
        .unwrap();
        assert!(
            conn.execute(
                "INSERT INTO tasks (id, title, status, position, created_at, updated_at)
                 VALUES ('b', 'x', 'review', 'a1', 1, 1)",
                [],
            )
            .is_err()
        );
        schema::migrations().to_latest(&mut conn).unwrap();
        conn.execute(
            "INSERT INTO tasks (id, title, status, position, created_at, updated_at)
             VALUES ('b', 'x', 'review', 'a1', 1, 1)",
            [],
        )
        .unwrap();
        let n: i64 = conn
            .query_row("SELECT count(*) FROM tasks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2);
        assert!(
            conn.execute(
                "INSERT INTO tasks (id, title, status, position, created_at, updated_at)
                 VALUES ('c', 'x', 'nonsense', 'a2', 1, 1)",
                [],
            )
            .is_err()
        );
        let ok: String = conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ok, "ok");
    }

    #[test]
    fn migrations_validate() {
        schema::migrations().validate().unwrap();
    }

    #[test]
    fn migration_count_never_shrinks() {
        // Migrations are append only: the count may grow, never shrink.
        // Bump this floor together with the list in schema.rs.
        const MIN_MIGRATIONS: usize = 6;
        assert!(schema::migration_count() >= MIN_MIGRATIONS);
    }

    #[test]
    fn database_from_a_newer_build_is_an_error() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        schema::migrations().to_latest(&mut conn).unwrap();
        conn.pragma_update(None, "user_version", 999).unwrap();
        let err = match Store::init(conn) {
            Ok(_) => panic!("a newer database must not open"),
            Err(e) => e,
        };
        assert!(matches!(
            err,
            StoreError::DatabaseTooNew {
                db_version: 999,
                app_version
            } if app_version == schema::migration_count()
        ));
    }

    #[test]
    fn pending_migrations_leave_a_timestamped_backup() {
        let dir = std::env::temp_dir().join(format!("yatt-store-{}", Uuid::now_v7()));
        let db = dir.join("yatt.sqlite");
        std::fs::create_dir_all(&dir).unwrap();
        {
            let mut conn = rusqlite::Connection::open(&db).unwrap();
            schema::migrations().to_version(&mut conn, 3).unwrap();
        }
        let store = Store::open(&db).unwrap();
        drop(store);
        let premigrate: Vec<_> = std::fs::read_dir(backup_dir(&db))
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains("-premigrate-"))
            .collect();
        assert_eq!(premigrate.len(), 1, "backups: {premigrate:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn move_database_aside_renames_db_and_sidecars() {
        let dir = std::env::temp_dir().join(format!("yatt-store-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("yatt.sqlite");
        std::fs::write(&db, b"db").unwrap();
        std::fs::write(dir.join("yatt.sqlite-wal"), b"wal").unwrap();
        std::fs::write(dir.join("yatt.sqlite-shm"), b"shm").unwrap();

        let moved = move_database_aside(&db).unwrap();
        assert_eq!(moved.len(), 3);
        assert!(!db.exists());
        assert!(!dir.join("yatt.sqlite-wal").exists());
        for path in &moved {
            let name = path.file_name().unwrap().to_string_lossy();
            assert!(name.starts_with("yatt-reset-"), "{name}");
            assert!(path.exists());
        }
        assert_eq!(std::fs::read(&moved[0]).unwrap(), b"db");
        // A second call finds nothing to move.
        assert!(move_database_aside(&db).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
