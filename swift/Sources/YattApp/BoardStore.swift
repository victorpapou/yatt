import Foundation
import YattFFIBindings

/// The search-as-filter of v1 (yatt-core `board.rs Filter::matches`), on the
/// Swift snapshot rows: a case-insensitive substring on the title (v2 tasks
/// carry no notes field). Exposed for the unit tests.
enum TaskFilter {
    static func visible(_ rows: [TaskRow], text: String?) -> [TaskRow] {
        guard let query = text?.trimmingCharacters(in: .whitespacesAndNewlines),
              !query.isEmpty
        else { return rows }
        let needle = query.lowercased()
        // The rows are in document order: a top-level match keeps everything
        // under it until the next top-level row (v1 filters the top-level
        // tasks of a column; the children ride with their parent).
        var kept: Set<String> = []
        for row in rows where row.parent == nil
            && row.title.lowercased().contains(needle)
        {
            kept.insert(row.id)
        }
        guard !kept.isEmpty else { return [] }
        var result: [TaskRow] = []
        var inside = false
        for row in rows {
            if row.parent == nil {
                inside = kept.contains(row.id)
            }
            if inside {
                result.append(row)
            }
        }
        return result
    }
}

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

    /// The search text narrowing the board (v1 `Filter.text`): `nil` or blank
    /// shows everything. Set through `setFilter`, applied in `visibleSnapshot`.
    private(set) var filterText: String?

    /// Replaces the search text; the board re-reads `visibleSnapshot` when it
    /// changed (the full snapshots stay unfiltered — undo focus and the
    /// inspector keep seeing every task).
    func setFilter(_ text: String?) {
        let trimmed = text?.trimmingCharacters(in: .whitespacesAndNewlines)
        let next = (trimmed?.isEmpty == false) ? trimmed : nil
        if next != filterText {
            filterText = next
            onChange?(ColumnId.all)
        }
    }

    /// The column's snapshot narrowed by the search text (v1 `Board::column`
    /// with `Filter::matches`): a top-level row matching the query keeps its
    /// whole subtree; other rows hide, their children ride with them.
    func visibleSnapshot(_ column: ColumnId) -> [TaskRow] {
        TaskFilter.visible(snapshots[column] ?? [], text: filterText)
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
