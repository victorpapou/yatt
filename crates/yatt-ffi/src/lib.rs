//! UniFFI boundary between the Swift facade and `yatt-core`.
//!
//! Data flows one way: Swift sends `Command`s through `dispatch`, core
//! mutates the `Document`s and reports `columns_changed`; Swift then calls
//! `snapshot`/`children` and redraws. Only values cross the boundary.
//!
//! `Document` is not `Send`/`Sync`, so the `Board` lives in a thread-local:
//! it can only be opened and used on the thread that called `Core::open`
//! (the main thread). `Core` itself stays `Send + Sync` because it holds no
//! document state — every method borrows the thread-local board.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::sync::Arc;

use yatt_core::{
    Board, ColumnId as CoreColumn, Command as CoreCommand, Mode as CoreMode,
    Phase as CorePhase, TaskRow as CoreTaskRow, TimerSettings as CoreTimerSettings,
};

thread_local! {
    static BOARD: RefCell<Option<Board>> = const { RefCell::new(None) };
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnId {
    Backlog,
    InProgress,
    Review,
    Done,
}

#[derive(uniffi::Record, Clone, Debug)]
pub struct TaskRow {
    /// `SectionId` of the task inside its column document.
    pub id: String,
    /// ULID stored in the task content attrs; stable across columns.
    pub task_id: String,
    pub title: String,
    pub done: bool,
    pub depth: u32,
    pub parent: Option<String>,
    /// Local file paths of the task's images, in order.
    pub images: Vec<String>,
}

/// Pomodoro durations, cycle rule and the two auto-starts
/// (mirrors `yatt_core::TimerSettings`).
#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerSettings {
    pub work_secs: u32,
    pub short_break_secs: u32,
    pub long_break_secs: u32,
    pub long_break_every: u32,
    pub auto_start_breaks: bool,
    pub auto_start_work: bool,
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Pomodoro,
    Stopwatch,
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Work,
    ShortBreak,
    LongBreak,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct TaskTime {
    pub total_ms: i64,
    pub today_ms: i64,
    pub pomodoros: u32,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct TimerState {
    pub mode: Mode,
    pub phase: Phase,
    pub is_running: bool,
    pub remaining_ms: Option<i64>,
    /// Planned length of the current phase (the progress disc's total).
    pub planned_ms: Option<i64>,
    /// Time accrued in the current session (the stopwatch status text).
    pub elapsed_ms: i64,
    /// The tasks currently tracked (top-level of the working column).
    pub active_task_ids: Vec<String>,
}

/// One piece of a page body (mirrors `yatt_core::PageItem`).
#[derive(uniffi::Record, Clone, Debug)]
pub struct PageItem {
    pub block: String,
    pub text: String,
}

/// One block of a task page (mirrors `yatt_core::PageBlock`).
#[derive(uniffi::Record, Clone, Debug)]
pub struct PageBlock {
    pub id: String,
    pub kind: String,
    pub asset_id: String,
    pub name: String,
    pub path: String,
    pub text: String,
}

#[derive(uniffi::Enum, Clone, Debug)]
pub enum Command {
    /// Reorder a page block of task `id`: before `before`, or last.
    SetPageContent {
        id: String,
        items: Vec<PageItem>,
    },
    MoveBlock {
        id: String,
        block: String,
        before: Option<String>,
    },
    SetDone {
        id: String,
        done: bool,
    },
    Batch {
        commands: Vec<Command>,
    },
    Create {
        column: ColumnId,
        after: Option<String>,
        parent: Option<String>,
        title: String,
    },
    /// Imports the image file at `path` and adds it to the task.
    AddImage {
        id: String,
        path: String,
    },
    RemoveImage {
        id: String,
        asset_id: String,
    },
    Rename {
        id: String,
        title: String,
    },
    Toggle {
        id: String,
    },
    Delete {
        ids: Vec<String>,
    },
    Indent {
        id: String,
    },
    Outdent {
        id: String,
    },
    Move {
        ids: Vec<String>,
        to: ColumnId,
        after: Option<String>,
    },
    Place {
        ids: Vec<String>,
        to: ColumnId,
        before: Option<String>,
    },
    SetAutoMoveDone {
        enabled: bool,
    },
    SetWorkingColumn {
        column: ColumnId,
    },
    SetTimerSettings {
        settings: TimerSettings,
    },
    TimerStartPause,
    TimerStopwatch,
    TimerStop,
    TimerSkip,
    Undo,
    Redo,
}

#[derive(uniffi::Record, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub auto_move_done: bool,
    pub working_column: ColumnId,
    pub timer: TimerSettings,
}

#[derive(uniffi::Error, Debug)]
pub enum CoreError {
    NotFound,
    InvalidMove,
    InvalidCommand,
    Storage(String),
}

impl std::fmt::Display for CoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CoreError::NotFound => write!(f, "task not found"),
            CoreError::InvalidMove => write!(f, "invalid move"),
            CoreError::InvalidCommand => write!(f, "invalid command"),
            CoreError::Storage(message) => write!(f, "storage: {message}"),
        }
    }
}

impl std::error::Error for CoreError {}

#[uniffi::export(with_foreign)]
pub trait CoreListener: Send + Sync {
    fn columns_changed(&self, columns: Vec<ColumnId>, version: u64, origin: Option<u64>);
    fn phase_finished(&self, phase: Phase, next: Phase);
}

/// Handle to the core. Holds no document state itself — the `Board` lives in
/// a thread-local opened by `Core::open` — so it is `Send + Sync` and safe to
/// hand to UniFFI. Every call must happen on the opening (main) thread.
#[derive(uniffi::Object)]
pub struct Core {
    listener: Arc<dyn CoreListener>,
}

#[uniffi::export]
impl Core {
    #[uniffi::constructor]
    pub fn open(data_dir: String, listener: Arc<dyn CoreListener>) -> Result<Arc<Self>, CoreError> {
        BOARD.with(|cell| {
            let mut slot = cell.borrow_mut();
            if slot.is_some() {
                return Err(CoreError::Storage("core already open".into()));
            }
            let board = Board::open(std::path::Path::new(&data_dir)).map_err(map_error)?;
            *slot = Some(board);
            Ok(Arc::new(Self { listener }))
        })
    }

    pub fn settings(&self) -> Settings {
        BOARD.with(|cell| {
            cell.borrow()
                .as_ref()
                .map(|board| {
                    let s = board.settings();
                    Settings {
                        auto_move_done: s.auto_move_done,
                        working_column: column_id(s.working_column),
                        timer: TimerSettings {
                            work_secs: s.timer.work_secs,
                            short_break_secs: s.timer.short_break_secs,
                            long_break_secs: s.timer.long_break_secs,
                            long_break_every: s.timer.long_break_every,
                            auto_start_breaks: s.timer.auto_start_breaks,
                            auto_start_work: s.timer.auto_start_work,
                        },
                    }
                })
                .unwrap_or(Settings {
                    auto_move_done: true,
                    working_column: ColumnId::InProgress,
                    timer: TimerSettings {
                        work_secs: 25 * 60,
                        short_break_secs: 5 * 60,
                        long_break_secs: 15 * 60,
                        long_break_every: 4,
                        auto_start_breaks: true,
                        auto_start_work: false,
                    },
                })
        })
    }

    /// Total, today's time and pomodoro count for a task.
    pub fn task_time(&self, task_id: String) -> TaskTime {
        with_board(|board| {
            let t = board.task_time(&task_id);
            TaskTime {
                total_ms: t.total_ms,
                today_ms: t.today_ms,
                pomodoros: t.pomodoros,
            }
        })
        .unwrap_or(TaskTime {
            total_ms: 0,
            today_ms: 0,
            pomodoros: 0,
        })
    }

    /// Advances the timer machine: heartbeat (gap cut) plus tick (phases
    /// whose deadline passed). `true` when something changed enough to
    /// redraw. The caller drives this from a frequent main-thread timer.
    pub fn tick_timer(&self) -> bool {
        // Storage errors here surface through the listener events; a tick
        // that cannot run simply reports "nothing changed".
        let changed = with_board(|board| board.tick_timer().unwrap_or(false))
            .unwrap_or(false);
        self.drain_events();
        changed
    }

    /// The Mac is going to sleep (or the screen locked): finish what ended
    /// before now, then pause there.
    pub fn system_sleep(&self) {
        let _ = with_board(|board| board.system_sleep());
        self.drain_events();
    }

    /// A snapshot of the timer at the current clock.
    pub fn timer_snapshot(&self) -> TimerState {
        with_board(|board| {
            let s = board.timer_snapshot();
            TimerState {
                mode: mode_from_core(s.mode),
                phase: phase_from_core(s.phase),
                is_running: s.is_running,
                remaining_ms: s.remaining_ms,
                planned_ms: s.planned_ms,
                elapsed_ms: s.elapsed_ms,
                active_task_ids: s.active_task_ids,
            }
        })
        .unwrap_or(TimerState {
            mode: Mode::Pomodoro,
            phase: Phase::Idle,
            is_running: false,
            remaining_ms: None,
            planned_ms: None,
            elapsed_ms: 0,
            active_task_ids: Vec::new(),
        })
    }

    pub fn snapshot(&self, column: ColumnId) -> Vec<TaskRow> {
        with_board(|board| {
            board
                .snapshot(to_core_column(column))
                .into_iter()
                .map(task_row)
                .collect()
        })
        .unwrap_or_default()
    }

    /// Whether the shared history stack has something to undo.
    pub fn can_undo(&self) -> bool {
        with_board(|board| board.can_undo()).unwrap_or(false)
    }

    /// Whether the shared history stack has something to redo.
    pub fn can_redo(&self) -> bool {
        with_board(|board| board.can_redo()).unwrap_or(false)
    }

    pub fn children(&self, id: String) -> Vec<TaskRow> {
        with_board(|board| {
            board
                .children(&id)
                .into_iter()
                .map(task_row)
                .collect()
        })
        .unwrap_or_default()
    }

    /// The task `id` and its descendants.
    pub fn subtree(&self, id: String) -> Vec<TaskRow> {
        with_board(|board| board.subtree(&id).into_iter().map(task_row).collect())
            .unwrap_or_default()
    }

    /// The blocks of the task's page.
    pub fn page(&self, id: String) -> Vec<PageBlock> {
        with_board(|board| {
            board
                .page(&id)
                .into_iter()
                .map(|b| PageBlock {
                    id: b.id,
                    kind: b.kind,
                    asset_id: b.asset_id,
                    name: b.name,
                    path: b.path,
                    text: b.text,
                })
                .collect()
        })
        .unwrap_or_default()
    }

    pub fn task_markdown(&self, id: String, with_ids: bool) -> Option<String> {
        with_board(|board| board.task_markdown(&id, with_ids)).unwrap_or_default()
    }

    pub fn dispatch(&self, cmd: Command) -> Result<u64, CoreError> {
        let command_id = with_board(|board| board.dispatch(to_core_command(cmd)))?
            .map_err(map_error)?;
        self.drain_events();
        Ok(command_id)
    }

    pub fn flush(&self) -> Result<(), CoreError> {
        with_board(|board| board.flush())?.map_err(map_error)
    }
}

impl Core {
    fn drain_events(&self) {
        let events = with_board(Board::drain_events).unwrap_or_default();
        for event in events {
            self.listener.columns_changed(
                event
                    .columns
                    .into_iter()
                    .map(column_id)
                    .collect(),
                event.version,
                event.origin,
            );
            if let Some((from, to)) = event.phase_finished {
                self.listener
                    .phase_finished(phase_from_core(from), phase_from_core(to));
            }
        }
    }
}

fn with_board<R>(f: impl FnOnce(&mut Board) -> R) -> Result<R, CoreError> {
    BOARD.with(|cell| {
        let mut slot = cell.borrow_mut();
        slot
            .as_mut()
            .map(f)
            .ok_or_else(|| CoreError::Storage("core is not open on this thread".into()))
    })
}

fn to_core_column(column: ColumnId) -> CoreColumn {
    match column {
        ColumnId::Backlog => CoreColumn::Backlog,
        ColumnId::InProgress => CoreColumn::InProgress,
        ColumnId::Review => CoreColumn::Review,
        ColumnId::Done => CoreColumn::Done,
    }
}

fn column_id(column: CoreColumn) -> ColumnId {
    match column {
        CoreColumn::Backlog => ColumnId::Backlog,
        CoreColumn::InProgress => ColumnId::InProgress,
        CoreColumn::Review => ColumnId::Review,
        CoreColumn::Done => ColumnId::Done,
    }
}

fn task_row(row: CoreTaskRow) -> TaskRow {
    TaskRow {
        id: row.id,
        task_id: row.task_id,
        title: row.title,
        done: row.done,
        depth: row.depth,
        parent: row.parent,
        images: row.images,
    }
}

fn to_core_command(cmd: Command) -> CoreCommand {
    match cmd {
        Command::Batch { commands } => CoreCommand::Batch {
            commands: commands.into_iter().map(to_core_command).collect(),
        },
        Command::Create {
            column,
            after,
            parent,
            title,
        } => CoreCommand::Create {
            column: to_core_column(column),
            after,
            parent,
            title,
        },
        Command::SetPageContent { id, items } => CoreCommand::SetPageContent {
            id,
            items: items
                .into_iter()
                .map(|i| yatt_core::PageItem { block: i.block, text: i.text })
                .collect(),
        },
        Command::MoveBlock { id, block, before } => CoreCommand::MoveBlock { id, block, before },
        Command::SetDone { id, done } => CoreCommand::SetDone { id, done },
        Command::Rename { id, title } => CoreCommand::Rename { id, title },
        Command::AddImage { id, path } => CoreCommand::AddImage { id, path },
        Command::RemoveImage { id, asset_id } => CoreCommand::RemoveImage { id, asset_id },
        Command::Toggle { id } => CoreCommand::Toggle { id },
        Command::Delete { ids } => CoreCommand::Delete { ids },
        Command::Indent { id } => CoreCommand::Indent { id },
        Command::Outdent { id } => CoreCommand::Outdent { id },
        Command::Move { ids, to, after } => CoreCommand::Move {
            ids,
            to: to_core_column(to),
            after,
        },
        Command::Place { ids, to, before } => CoreCommand::Place {
            ids,
            to: to_core_column(to),
            before,
        },
        Command::SetAutoMoveDone { enabled } => CoreCommand::SetAutoMoveDone { enabled },
        Command::SetWorkingColumn { column } => CoreCommand::SetWorkingColumn {
            column: to_core_column(column),
        },
        Command::SetTimerSettings { settings } => CoreCommand::SetTimerSettings {
            settings: to_core_timer_settings(settings),
        },
        Command::TimerStartPause => CoreCommand::TimerStartPause,
        Command::TimerStopwatch => CoreCommand::TimerStopwatch,
        Command::TimerStop => CoreCommand::TimerStop,
        Command::TimerSkip => CoreCommand::TimerSkip,
        Command::Undo => CoreCommand::Undo,
        Command::Redo => CoreCommand::Redo,
    }
}

fn to_core_timer_settings(settings: TimerSettings) -> CoreTimerSettings {
    CoreTimerSettings {
        work_secs: settings.work_secs,
        short_break_secs: settings.short_break_secs,
        long_break_secs: settings.long_break_secs,
        long_break_every: settings.long_break_every,
        auto_start_breaks: settings.auto_start_breaks,
        auto_start_work: settings.auto_start_work,
    }
}

fn mode_from_core(mode: CoreMode) -> Mode {
    match mode {
        CoreMode::Pomodoro => Mode::Pomodoro,
        CoreMode::Stopwatch => Mode::Stopwatch,
    }
}

fn phase_from_core(phase: CorePhase) -> Phase {
    match phase {
        CorePhase::Idle => Phase::Idle,
        CorePhase::Work => Phase::Work,
        CorePhase::ShortBreak => Phase::ShortBreak,
        CorePhase::LongBreak => Phase::LongBreak,
    }
}

fn map_error(error: yatt_core::CoreError) -> CoreError {
    match error {
        yatt_core::CoreError::NotFound => CoreError::NotFound,
        yatt_core::CoreError::InvalidMove => CoreError::InvalidMove,
        yatt_core::CoreError::InvalidCommand => CoreError::InvalidCommand,
        yatt_core::CoreError::Storage(message) => CoreError::Storage(message),
    }
}

uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// One `columns_changed` notification as delivered through the listener.
    type ListenerCall = (Vec<ColumnId>, u64, Option<u64>);

    struct RecordingListener {
        calls: Mutex<Vec<ListenerCall>>,
        phases: Mutex<Vec<(Phase, Phase)>>,
    }

    impl CoreListener for RecordingListener {
        fn columns_changed(&self, columns: Vec<ColumnId>, version: u64, origin: Option<u64>) {
            self.calls.lock().unwrap().push((columns, version, origin));
        }

        fn phase_finished(&self, phase: Phase, next: Phase) {
            self.phases.lock().unwrap().push((phase, next));
        }
    }

    /// End-to-end smoke over the exact FFI surface: open → dispatch →
    /// listener callback → snapshot → flush → reopen keeps the task.
    #[test]
    fn ffi_roundtrip() {
        let dir = std::env::temp_dir().join(format!("yatt-ffi-test-{}", std::process::id()));
        let listener = Arc::new(RecordingListener {
            calls: Mutex::new(Vec::new()),
            phases: Mutex::new(Vec::new()),
        });
        let core = Core::open(dir.to_string_lossy().into_owned(), listener.clone()).unwrap();
        assert!(core.settings().auto_move_done);
        core.dispatch(Command::SetAutoMoveDone { enabled: false })
            .unwrap();
        assert!(!core.settings().auto_move_done);

        let id = core
            .dispatch(Command::Create {
                column: ColumnId::Backlog,
                after: None,
                parent: None,
                title: "smoke".into(),
            })
            .unwrap();
        assert!(id > 0);

        let rows = core.snapshot(ColumnId::Backlog);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "smoke");
        assert!(rows[0].task_id.len() == 26);

        assert!(!listener.calls.lock().unwrap().is_empty());

        core.dispatch(Command::Toggle { id: rows[0].id.clone() })
            .unwrap();
        assert!(core.snapshot(ColumnId::Backlog)[0].done);

        core.flush().unwrap();
        drop(core);

        // Reopen on a fresh thread-local slot is impossible in-process, so
        // verify persistence through yatt-core's own roundtrip test; here we
        // only assert the file landed on disk.
        assert!(dir.join("columns/backlog.ydoc").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Phase 4b: the timer commands, `SetWorkingColumn`, `SetTimerSettings`,
    /// the `taskTime`/`timerSnapshot` accessors and the settings surface.
    #[test]
    fn ffi_timer_surface() {
        let dir = std::env::temp_dir()
            .join(format!("yatt-ffi-timer-{}", std::process::id()));
        let listener = Arc::new(RecordingListener {
            calls: Mutex::new(Vec::new()),
            phases: Mutex::new(Vec::new()),
        });
        let core = Core::open(dir.to_string_lossy().into_owned(), listener).unwrap();

        // Settings defaults mirror the core defaults.
        let s = core.settings();
        assert_eq!(s.working_column, ColumnId::InProgress);
        assert_eq!(s.timer.work_secs, 25 * 60);
        assert_eq!(s.timer.long_break_every, 4);
        assert!(s.timer.auto_start_breaks);
        assert!(!s.timer.auto_start_work);

        // SetWorkingColumn moves the tracked top-level tasks.
        core.dispatch(Command::SetWorkingColumn {
            column: ColumnId::Backlog,
        })
        .unwrap();
        assert_eq!(core.settings().working_column, ColumnId::Backlog);

        // SetTimerSettings with tiny (clamped) durations.
        core
            .dispatch(Command::SetTimerSettings {
                settings: TimerSettings {
                    work_secs: 1,
                    short_break_secs: 1,
                    long_break_secs: 1,
                    long_break_every: 1,
                    auto_start_breaks: true,
                    auto_start_work: false,
                },
            })
            .unwrap();
        assert_eq!(core.settings().timer.work_secs, 60);
        assert_eq!(core.settings().timer.long_break_every, 2);

        // Create a task in the (new) working column and start the timer.
        let _ = core
            .dispatch(Command::Create {
                column: ColumnId::Backlog,
                after: None,
                parent: None,
                title: "a".into(),
            })
            .unwrap();
        let rows = core.snapshot(ColumnId::Backlog);
        assert_eq!(rows.len(), 1);
        let task_id = rows[0].task_id.clone();
        core.dispatch(Command::TimerStartPause).unwrap();

        // The timer snapshot: Pomodoro, Work phase (a pomodoro starts
        // immediately), running, with the (clamped) work duration planned.
        let snap = core.timer_snapshot();
        assert_eq!(snap.mode, Mode::Pomodoro);
        assert_eq!(snap.phase, Phase::Work);
        assert!(snap.is_running);
        // The plan is the (clamped) work duration; the clock has already
        // advanced a few ms since the snapshot, so only the upper bound is
        // stable.
        assert!(snap.remaining_ms.unwrap() <= 60_000);

        // TaskTime for the tracked task: the open entry counts up to the
        // real clock (a few ms so far); unknown task is zero.
        let tt = core.task_time(task_id.clone());
        assert!(tt.total_ms < 60_000, "open entry counts up to now");
        assert_eq!(tt.pomodoros, 0);
        assert_eq!(core.task_time("01M9KKJKNSR42KV6E7Q10X7FV3".into()).total_ms, 0);

        // TimerStop pauses the run.
        core.dispatch(Command::TimerStop).unwrap();
        let snap = core.timer_snapshot();
        assert!(!snap.is_running);
        assert_eq!(snap.mode, Mode::Pomodoro);

        // TimerStopwatch switches the mode.
        core.dispatch(Command::TimerStopwatch).unwrap();
        let snap = core.timer_snapshot();
        assert_eq!(snap.mode, Mode::Stopwatch);

        // A tick on a stopped timer reports no change; with the timer
        // running it also reports no change until a phase deadline passes
        // (the open entry accrues silently).
        assert!(!core.tick_timer());
        core.dispatch(Command::TimerStartPause).unwrap();
        assert!(!core.tick_timer());

        std::fs::remove_dir_all(&dir).ok();
    }
}
