import Foundation
import YattFFIBindings

/// Snapshot cache between the Rust `Core` and the AppKit board.
///
/// Swift never mutates task data itself: every structural change goes through
/// `dispatch`, and the board is redrawn only from `Core.snapshot(column)`.
/// The cache holds the last snapshot per column; views read it synchronously
/// (also right after `dispatch`, before the async listener callback arrives).
@MainActor
final class BoardStore {
    let core: Core

    private var snapshots: [ColumnId: [TaskRow]] = [:]
    /// Called with the columns whose cached snapshot changed.
    var onChange: (([ColumnId]) -> Void)?
    /// Captures the columns Rust touched during `dispatch` (the listener
    /// fires synchronously on the dispatch thread).
    private let listener: CoreListenerBridge?

    init(core: Core, listener: CoreListenerBridge? = nil) {
        self.core = core
        self.listener = listener
        reload(columns: ColumnId.all)
    }

    func snapshot(_ column: ColumnId) -> [TaskRow] {
        snapshots[column] ?? []
    }

    /// Re-read the given columns from Rust (the opening thread is the main
    /// thread; `Document` is not `Send`/`Sync`).
    func reload(columns: [ColumnId]) {
        var changed: [ColumnId] = []
        for column in columns {
            let rows = core.snapshot(column: column)
            if snapshots[column] != rows {
                snapshots[column] = rows
                changed.append(column)
            }
        }
        if !changed.isEmpty {
            onChange?(changed)
        } else {
            // The listener may still need to know a command was processed even
            // when the resulting snapshot is byte-identical.
            onChange?(columns)
        }
    }

    func reloadAll() {
        reload(columns: ColumnId.all)
    }

    /// The one setting so far, read from Rust on demand (main thread only).
    var autoMoveDone: Bool {
        core.settings().autoMoveDone
    }

    /// The full settings (phase 4c): the working column and the pomodoro
    /// durations ride along.
    var settings: Settings {
        core.settings()
    }

    /// Total time tracked on the task (phase 4c, the status menu rows).
    func taskTime(taskId: String) -> Int64 {
        core.taskTime(taskId: taskId).totalMs
    }

    /// One user action = one dispatch. A list with more than one command is
    /// wrapped in `Command.batch` so Rust opens a single history group.
    @discardableResult
    func dispatch(_ commands: [Command]) throws -> UInt64? {
        guard !commands.isEmpty else { return nil }
        let command: Command
        if commands.count == 1 {
            command = commands[0]
        } else {
            command = .batch(commands: commands)
        }
        listener?.beginCapture()
        let id = try core.dispatch(cmd: command)
        // Refresh synchronously, but only the columns Rust reported as
        // touched: the other columns' documents did not change, so their
        // views must not re-apply (a full text rebuild costs ~30 ms at 500
        // rows). The listener may not have fired (e.g. an identical no-op):
        // fall back to re-reading everything.
        let touched = listener?.endCapture() ?? []
        reload(columns: touched.isEmpty ? ColumnId.all : touched)
        return id
    }
}
