import Foundation
import Observation

/// One task row. Subtasks are the same type, nested.
///
/// This is a presentation fixture only: the eventual board state belongs to the
/// Rust core and will arrive through the FFI bridge. Keeping the shape here
/// explicit makes that swap local to `BoardModel`.
public struct Task: Identifiable, Hashable, Sendable {
    public let id: UUID
    public var text: String
    public var isDone: Bool
    public var children: [Task]
    /// The «Type new task...» placeholder row.
    public var isPlaceholder: Bool

    public init(
        id: UUID = UUID(),
        text: String,
        isDone: Bool = false,
        children: [Task] = [],
        isPlaceholder: Bool = false
    ) {
        self.id = id
        self.text = text
        self.isDone = isDone
        self.children = children
        self.isPlaceholder = isPlaceholder
    }

    public static func placeholder() -> Task {
        Task(text: Strings.placeholder, isPlaceholder: true)
    }
}

public enum ColumnID: String, CaseIterable, Identifiable, Sendable {
    case backlog
    case inProgress
    case review
    case done

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .backlog: Strings.columnTitles[0]
        case .inProgress: Strings.columnTitles[1]
        case .review: Strings.columnTitles[2]
        case .done: Strings.columnTitles[3]
        }
    }

    /// Design glyph (private-use code point from `design/tokens.md` §2).
    /// `nil` for «Готово»: the icon is not in the mock.
    public var glyph: String? {
        switch self {
        case .backlog: "\u{100223}"
        case .inProgress: "\u{100644}"
        case .review: "\u{1009A7}"
        case .done: nil
        }
    }
}

public struct BoardColumn: Identifiable, Sendable {
    public let id: ColumnID
    public var tasks: [Task]

    public init(id: ColumnID, tasks: [Task]) {
        self.id = id
        self.tasks = tasks
    }
}

/// Presentation state for the native board shell.
///
/// `@Observable` drives SwiftUI; the data is a fixture copied from the Sketch
/// so the native layer can be compared with `design/screens/board@2x.png`
/// before the Rust state bridge exists.
@MainActor
@Observable
public final class BoardModel {
    public var columns: [BoardColumn]
    public var selectedTaskID: UUID?
    public var isPaneVisible: Bool

    public init(
        columns: [BoardColumn],
        selectedTaskID: UUID? = nil,
        isPaneVisible: Bool = true
    ) {
        self.columns = columns
        self.selectedTaskID = selectedTaskID
        self.isPaneVisible = isPaneVisible
    }

    /// The selected task, including its subtasks. The pane shows no checkbox
    /// for this row itself; only its children get checkboxes.
    public var selectedTask: Task? {
        guard let selectedTaskID else { return nil }
        for column in columns {
            if let task = Self.find(selectedTaskID, in: column.tasks) {
                return task
            }
        }
        return nil
    }

    public func toggleDone(_ taskID: UUID) {
        for index in columns.indices {
            columns[index].tasks = Self.toggling(taskID, in: columns[index].tasks)
        }
    }

    public func select(_ taskID: UUID) {
        selectedTaskID = taskID
        isPaneVisible = true
    }

    private static func find(_ taskID: UUID, in tasks: [Task]) -> Task? {
        for task in tasks {
            if task.id == taskID {
                return task
            }
            if let child = find(taskID, in: task.children) {
                return child
            }
        }
        return nil
    }

    private static func toggling(_ taskID: UUID, in tasks: [Task]) -> [Task] {
        tasks.map { task in
            var task = task
            if task.id == taskID {
                task.isDone.toggle()
            } else {
                task.children = toggling(taskID, in: task.children)
            }
            return task
        }
    }
}

public extension BoardModel {
    /// The fixture visible in `design/screens/board@2x.png`.
    static func sample() -> BoardModel {
        let child = Task(
            text: "Second item that is being hisdfasdfsdfasdf",
            isDone: true
        )
        let parent = Task(
            text: "Donec id lobortis arcu, seddfasdfsadfasdfasdfsdfasfsfasdfasdf",
            children: [child]
        )
        let longText = "Lorem ipsum dolor something something long text"

        return BoardModel(
            columns: [
                BoardColumn(id: .backlog, tasks: [.placeholder()]),
                BoardColumn(
                    id: .inProgress,
                    tasks: [
                        Task(text: longText),
                        Task(text: longText),
                        parent,
                    ]
                ),
                BoardColumn(
                    id: .review,
                    tasks: [
                        Task(text: longText),
                        Task(text: longText),
                    ]
                ),
                BoardColumn(id: .done, tasks: []),
            ],
            selectedTaskID: parent.id
        )
    }
}
