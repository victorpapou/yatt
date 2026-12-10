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

use yatt_core::{Board, ColumnId as CoreColumn, Command as CoreCommand, TaskRow as CoreTaskRow};

thread_local! {
    static BOARD: RefCell<Option<Board>> = const { RefCell::new(None) };
}

#[derive(uniffi::Enum, Clone, Copy, Debug)]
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
}

#[derive(uniffi::Enum, Clone, Debug)]
pub enum Command {
    Batch {
        commands: Vec<Command>,
    },
    Create {
        column: ColumnId,
        after: Option<String>,
        parent: Option<String>,
        title: String,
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
    SetAutoMoveDone {
        enabled: bool,
    },
    Undo,
    Redo,
}

#[derive(uniffi::Record, Clone, Copy, Debug)]
pub struct Settings {
    pub auto_move_done: bool,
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
                    }
                })
                .unwrap_or(Settings {
                    auto_move_done: true,
                })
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
        Command::Rename { id, title } => CoreCommand::Rename { id, title },
        Command::Toggle { id } => CoreCommand::Toggle { id },
        Command::Delete { ids } => CoreCommand::Delete { ids },
        Command::Indent { id } => CoreCommand::Indent { id },
        Command::Outdent { id } => CoreCommand::Outdent { id },
        Command::Move { ids, to, after } => CoreCommand::Move {
            ids,
            to: to_core_column(to),
            after,
        },
        Command::SetAutoMoveDone { enabled } => CoreCommand::SetAutoMoveDone { enabled },
        Command::Undo => CoreCommand::Undo,
        Command::Redo => CoreCommand::Redo,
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
    }

    impl CoreListener for RecordingListener {
        fn columns_changed(&self, columns: Vec<ColumnId>, version: u64, origin: Option<u64>) {
            self.calls.lock().unwrap().push((columns, version, origin));
        }
    }

    /// End-to-end smoke over the exact FFI surface: open → dispatch →
    /// listener callback → snapshot → flush → reopen keeps the task.
    #[test]
    fn ffi_roundtrip() {
        let dir = std::env::temp_dir().join(format!("yatt-ffi-test-{}", std::process::id()));
        let listener = Arc::new(RecordingListener {
            calls: Mutex::new(Vec::new()),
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
}
