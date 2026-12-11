//! The time log: append-only JSONL for pomodoro sessions and per-task time
//! entries, plus in-memory aggregates (total, today, pomodoros) as in v1.
//!
//! One file, `timelog.jsonl` in the data directory. Every effect appends one
//! line and flushes it, so a crash loses at most the line being written; the
//! file never gets rewritten. Loading takes the last line for each session id
//! (a session started line is superseded by its ended line). An entry
//! close fills the open record with the same (task, session); a later
//! open for the same (task, session) is a new record.
//! Broken lines — a partial write or hand-edited garbage — are skipped.
//!
//! `timer.json` (the state machine's persisted state) is written atomically:
//! temp file + rename, like `settings.json` and the `.ydoc`s.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use jiff::{Timestamp, tz::TimeZone};
use serde::{Deserialize, Serialize};

use crate::timer::{Outcome, SessionKind};

/// Time tracked on one task (v1 `yatt_store::TaskTime`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TaskTime {
    pub total_ms: i64,
    pub today_ms: i64,
    /// Completed work sessions in which this task had time.
    pub pomodoros: u32,
}

/// One pomodoro/stopwatch session. `ended_at`/`outcome` are `None` while it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,
    pub kind: SessionKind,
    pub planned_secs: Option<u32>,
    pub started_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<Outcome>,
}

/// One tracked interval on a task. `ended_at` is `None` while it is still running.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryRecord {
    pub task_id: String,
    pub session_id: String,
    pub started_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<Timestamp>,
}

/// One JSONL line. The `type` tag tells the two records apart.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum LogLine {
    Session(SessionRecord),
    Entry(EntryRecord),
}

/// The in-memory mirror of `timelog.jsonl`, plus the aggregates.
#[derive(Debug, Default)]
pub struct TimeLog {
    path: PathBuf,
    sessions: HashMap<String, SessionRecord>,
    entries: HashMap<String, Vec<EntryRecord>>,
}

impl TimeLog {
    /// Loads (or creates) the log. Broken lines are skipped; everything else
    /// loads. A missing file is an empty log.
    pub fn open(data_dir: &Path) -> Result<Self, std::io::Error> {
        fs::create_dir_all(data_dir)?;
        let path = data_dir.join("timelog.jsonl");
        let mut log = Self {
            path: path.clone(),
            sessions: HashMap::new(),
            entries: HashMap::new(),
        };
        let Ok(file) = File::open(&path) else {
            return Ok(log);
        };
        for line in BufReader::new(file).lines() {
            // A torn final line (crash mid-write) or garbage: skip the line,
            // keep the rest. This is the owner decision on a damaged log.
            let Ok(line) = line else { continue };
            let Ok(record) = serde_json::from_str::<LogLine>(&line) else {
                continue;
            };
            match record {
                LogLine::Session(session) => {
                    log.sessions.insert(session.id.clone(), session);
                }
                LogLine::Entry(entry) => {
                    // Mirrors the append path: an open entry is a new
                    // record; a close fills the open record with the
                    // same (task, session).
                    log.ingest_entry(entry);
                }
            }
        }
        Ok(log)
    }

    pub fn session(&self, id: &str) -> Option<&SessionRecord> {
        self.sessions.get(id)
    }

    /// Appends one line and flushes it. The file is only ever added to.
    fn append(line: &LogLine, path: &Path) -> Result<(), std::io::Error> {
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        let mut body = serde_json::to_string(line).map_err(std::io::Error::other)?;
        body.push('\n');
        file.write_all(body.as_bytes())?;
        file.flush()
    }

    fn append_session(&mut self, session: SessionRecord) -> Result<(), std::io::Error> {
        Self::append(&LogLine::Session(session.clone()), &self.path)?;
        self.sessions.insert(session.id.clone(), session);
        Ok(())
    }

    fn append_entry(&mut self, entry: EntryRecord) -> Result<(), std::io::Error> {
        Self::append(&LogLine::Entry(entry.clone()), &self.path)?;
        self.ingest_entry(entry);
        Ok(())
    }

    /// Loads one entry record from the log: an open entry is a new record;
    /// a close fills the open record with the same (task, session).
    fn ingest_entry(&mut self, entry: EntryRecord) {
        if entry.ended_at.is_none() {
            self.entries
                .entry(entry.task_id.clone())
                .or_default()
                .push(entry);
        } else if let Some(per_task) = self.entries.get_mut(&entry.task_id)
            && let Some(record) = per_task
                .iter_mut()
                .rev()
                .find(|e| e.session_id == entry.session_id && e.ended_at.is_none())
        {
            record.ended_at = entry.ended_at;
        }
    }

    pub fn session_started(
        &mut self,
        id: String,
        kind: SessionKind,
        planned_secs: Option<u32>,
        at: Timestamp,
    ) -> Result<(), std::io::Error> {
        self.append_session(SessionRecord {
            id,
            kind,
            planned_secs,
            started_at: at,
            ended_at: None,
            outcome: None,
        })
    }

    pub fn session_ended(
        &mut self,
        id: &str,
        outcome: Outcome,
        at: Timestamp,
    ) -> Result<(), std::io::Error> {
        let Some(session) = self.sessions.get(id).cloned() else {
            return Ok(());
        };
        self.append_session(SessionRecord {
            ended_at: Some(at),
            outcome: Some(outcome),
            ..session
        })
    }

    pub fn entry_opened(
        &mut self,
        task_id: String,
        session_id: String,
        at: Timestamp,
    ) -> Result<(), std::io::Error> {
        self.append_entry(EntryRecord {
            task_id,
            session_id,
            started_at: at,
            ended_at: None,
        })
    }

    pub fn entry_closed(
        &mut self,
        task_id: &str,
        session_id: &str,
        at: Timestamp,
    ) -> Result<(), std::io::Error> {
        let Some(entry) = self
            .entries
            .get(task_id)
            .and_then(|per_task| per_task.iter().find(|e| e.session_id == session_id))
            .cloned()
        else {
            return Ok(());
        };
        self.append_entry(EntryRecord {
            ended_at: Some(at),
            ..entry
        })
    }

    /// Total, today's time and pomodoro count for a task. Open entries count
    /// up to `now` (v1 `Store::task_time`). A pomodoro counts for a task
    /// only if the task was in a completed work session for at least a
    /// minute in it (v1 rule).
    pub fn task_time(&self, task_id: &str, now: Timestamp) -> TaskTime {
        let now_ms = now.as_millisecond();
        let day_start = day_start_ms(now);
        let (total_ms, today_ms) = match self.entries.get(task_id) {
            None => (0, 0),
            Some(per_task) => {
                let mut total = 0i64;
                let mut today = 0i64;
                for entry in per_task {
                    let start = entry.started_at.as_millisecond();
                    let end = entry
                        .ended_at
                        .map_or(now_ms, Timestamp::as_millisecond);
                    if end > start {
                        total += end - start;
                    }
                    let overlap_start = start.max(day_start);
                    let overlap_end = end.min(now_ms);
                    if overlap_end > overlap_start {
                        today += overlap_end - overlap_start;
                    }
                }
                (total, today)
            }
        };
        // Per session, sum the task's entry lengths, then apply the rules
        // to completed work sessions only.
        let mut per_session: std::collections::HashMap<String, i64> =
            std::collections::HashMap::new();
        if let Some(per_task) = self.entries.get(task_id) {
            for entry in per_task {
                let len = (entry
                    .ended_at
                    .map_or(now_ms, Timestamp::as_millisecond)
                    - entry.started_at.as_millisecond())
                .max(0);
                *per_session.entry(entry.session_id.clone()).or_insert(0) += len;
            }
        }
        let mut pomodoros = 0u32;
        for (session_id, len) in per_session {
            let is_work_completed = self
                .sessions
                .get(&session_id)
                .is_some_and(|session| {
                    session.kind == SessionKind::Work
                        && session.outcome == Some(Outcome::Completed)
                });
            if is_work_completed && len >= 60_000 {
                pomodoros += 1;
            }
        }
        TaskTime {
            total_ms,
            today_ms,
            pomodoros,
        }
    }
}

/// The local midnight before `now`, as epoch milliseconds. "Today" follows the
/// Mac's timezone, as in v1 (the engine held a `TimeZone`).
fn day_start_ms(now: Timestamp) -> i64 {
    match now.to_zoned(TimeZone::system()).start_of_day() {
        Ok(zoned) => zoned.timestamp().as_millisecond(),
        Err(_) => now.as_millisecond(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timer::{Outcome, SessionKind};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yatt-timelog-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn ts(secs: i64) -> Timestamp {
        Timestamp::from_second(1_800_000_000 + secs).unwrap()
    }

    #[test]
    fn append_and_reload_roundtrip() {
        let dir = temp_dir("roundtrip");
        let mut log = TimeLog::open(&dir).unwrap();
        log.session_started("s1".into(), SessionKind::Work, Some(1500), ts(0))
            .unwrap();
        log.entry_opened("a".into(), "s1".into(), ts(0)).unwrap();
        log.entry_closed("a", "s1", ts(600)).unwrap();
        log.session_ended("s1", Outcome::Completed, ts(1500))
            .unwrap();

        let reloaded = TimeLog::open(&dir).unwrap();
        let session = reloaded.session("s1").unwrap();
        assert_eq!(session.outcome, Some(Outcome::Completed));
        assert_eq!(reloaded.task_time("a", ts(700)).total_ms, 600_000);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_entry_counts_up_to_now() {
        let dir = temp_dir("open-entry");
        let mut log = TimeLog::open(&dir).unwrap();
        log.session_started("s1".into(), SessionKind::Work, Some(1500), ts(0))
            .unwrap();
        log.entry_opened("a".into(), "s1".into(), ts(0)).unwrap();
        // Still open: counts to `now`…
        assert_eq!(log.task_time("a", ts(100)).total_ms, 100_000);
        // …and only forward, never backward.
        assert_eq!(log.task_time("a", ts(50)).total_ms, 50_000);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn today_counts_overlap_within_the_day() {
        let dir = temp_dir("today");
        let mut log = TimeLog::open(&dir).unwrap();
        log.session_started("s1".into(), SessionKind::Work, Some(1500), ts(0))
            .unwrap();
        log.entry_opened("a".into(), "s1".into(), ts(0)).unwrap();
        log.entry_closed("a", "s1", ts(7200)).unwrap();
        log.session_ended("s1", Outcome::Completed, ts(7200)).unwrap();

        let reloaded = TimeLog::open(&dir).unwrap();
        // ts(0) is already after local midnight of its day, so the whole
        // 2-hour entry counts as "today".
        assert_eq!(reloaded.task_time("a", ts(7200)).total_ms, 7_200_000);
        assert_eq!(reloaded.task_time("a", ts(7200)).today_ms, 7_200_000);
        let _ = fs::remove_dir_all(&dir);
    }

#[test]
    fn pomodoro_counts_completed_work_sessions_of_a_minute_or_more() {
        let dir = temp_dir("pomodoros");
        let mut log = TimeLog::open(&dir).unwrap();
        // Completed work session with a 30-min entry on "a": one pomodoro.
        log.session_started("s1".into(), SessionKind::Work, Some(1500), ts(0))
            .unwrap();
        log.entry_opened("a".into(), "s1".into(), ts(0)).unwrap();
        log.entry_closed("a", "s1", ts(1800)).unwrap();
        log.session_ended("s1", Outcome::Completed, ts(1500)).unwrap();
        // Skipped work session: never counts.
        log.session_started("s2".into(), SessionKind::Work, Some(1500), ts(3600))
            .unwrap();
        log.entry_opened("a".into(), "s2".into(), ts(3600)).unwrap();
        log.entry_closed("a", "s2", ts(5400)).unwrap();
        log.session_ended("s2", Outcome::Skipped, ts(5400)).unwrap();
        // Completed break session: not work.
        log.session_started("s3".into(), SessionKind::ShortBreak, Some(300), ts(7200))
            .unwrap();
        log.entry_opened("a".into(), "s3".into(), ts(7200)).unwrap();
        log.entry_closed("a", "s3", ts(7500)).unwrap();
        log.session_ended("s3", Outcome::Completed, ts(7500)).unwrap();
        // A completed session the task spent less than a minute in: does not count.
        log.session_started("s4".into(), SessionKind::Work, Some(1500), ts(9000))
            .unwrap();
        log.entry_opened("a".into(), "s4".into(), ts(9000)).unwrap();
        log.entry_closed("a", "s4", ts(9059)).unwrap();
        log.session_ended("s4", Outcome::Completed, ts(9059)).unwrap();

        let reloaded = TimeLog::open(&dir).unwrap();
        assert_eq!(reloaded.task_time("a", ts(10_000)).pomodoros, 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn damaged_lines_are_skipped_and_the_rest_loads() {
        let dir = temp_dir("damaged");
        let mut log = TimeLog::open(&dir).unwrap();
        log.session_started("s1".into(), SessionKind::Work, Some(1500), ts(0))
            .unwrap();
        log.entry_opened("a".into(), "s1".into(), ts(0)).unwrap();
        log.entry_closed("a", "s1", ts(600)).unwrap();
        let path = dir.join("timelog.jsonl");
        let mut log = TimeLog::open(&dir).unwrap();
        log.entry_opened("b".into(), "s1".into(), ts(0)).unwrap();
        drop(log);
        let body = fs::read_to_string(&path).unwrap();
        let damaged = format!(
            "{body}{{\"type\":\"entry\",\"task_id\":\n{{\"type\":\"session\",\"id\":\"s9\""
        );
        fs::write(&path, damaged).unwrap();

        let reloaded = TimeLog::open(&dir).unwrap();
        assert!(reloaded.session("s1").is_some(), "the good lines survived");
        assert_eq!(reloaded.task_time("a", ts(700)).total_ms, 600_000);
        assert!(reloaded.session("s9").is_none(), "the torn line is dropped");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_close_supersedes_open() {
        let dir = temp_dir("last-wins");
        let mut log = TimeLog::open(&dir).unwrap();
        log.session_started("s1".into(), SessionKind::Work, Some(1500), ts(0))
            .unwrap();
        log.session_ended("s1", Outcome::Abandoned, ts(100)).unwrap();
        log.entry_opened("a".into(), "s1".into(), ts(0)).unwrap();
        log.entry_closed("a", "s1", ts(100)).unwrap();

        let reloaded = TimeLog::open(&dir).unwrap();
        let session = reloaded.session("s1").unwrap();
        assert_eq!(session.outcome, Some(Outcome::Abandoned));
        let entries = reloaded.entries.get("a").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].ended_at, Some(ts(100)));
        let _ = fs::remove_dir_all(&dir);
    }
}
