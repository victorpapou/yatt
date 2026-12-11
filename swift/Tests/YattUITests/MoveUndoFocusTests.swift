import AppKit
import XCTest
import YattFFIBindings

@testable import YattApp
@testable import YattUI

/// Phase 3a, owner rule (2026-12-12, AGENTS §2): after a cross-column move
/// and its undo the section is recreated with a fresh SectionId while the
/// TaskId survives — so the focus and caret must return to the same task,
/// matched by TaskId, and the selection must not be lost.
@MainActor
final class MoveUndoFocusTests: XCTestCase {
    /// FFI `Core` is a per-process singleton ("core already open"), so the
    /// whole class shares one store; each test works on its own rows and
    /// clears the board in `tearDown`.
    private static var sharedStore: (store: BoardStore, directory: URL)?
    private var directory: URL?
    private var store: BoardStore?
    private var view: ColumnTextView?
    private var window: NSWindow?

    override func setUp() {
        if let shared = Self.sharedStore {
            store = shared.store
            directory = shared.directory
        } else {
            let directory = FileManager.default.temporaryDirectory
                .appendingPathComponent("YattMoveUndo-\(UUID().uuidString)", isDirectory: true)
            try! FileManager.default.createDirectory(
                at: directory, withIntermediateDirectories: true
            )
            let core = try! Core.open(dataDir: directory.path, listener: CoreListenerBridge())
            let store = BoardStore(core: core)
            Self.sharedStore = (store, directory)
            self.store = store
            self.directory = directory
        }
        let view = ColumnTextView(column: .backlog, store: store!)
        self.view = view

        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 320, height: 800),
            styleMask: [.borderless], backing: .buffered, defer: false
        )
        window.contentView?.addSubview(view)
        view.frame = NSRect(x: 0, y: 0, width: 320, height: 800)
        self.window = window
        // The real board wires `BoardStore.onChange` to the views; the test
        // mirrors that so `dispatch` re-applies snapshots synchronously.
        store?.onChange = { [weak self] (columns: [ColumnId]) in
            guard let self, let store = self.store else { return }
            guard columns.contains(.backlog) else { return }
            self.view?.apply(rows: store.snapshot(.backlog))
        }
        store?.reloadAll()
    }

    override func tearDown() {
        // Leave an empty board for the next test of the shared store.
        let rows = store?.snapshot(.backlog) ?? []
        if !rows.isEmpty {
            try? store?.dispatch([.delete(ids: rows.map(\.id))])
        }
        view = nil
        window = nil
        store = nil
    }

    // MARK: - Helpers

    private func create(_ title: String) throws {
        try store?.dispatch([
            .create(column: .backlog, after: nil, parent: nil, title: title)
        ])
    }

    /// UTF-16 offset of the paragraph start for the row at `index`.
    private func paragraphStart(index: Int, rows: [TaskRow]) -> Int {
        rows.prefix(index).reduce(0) { $0 + ($1.title as NSString).length + 1 }
    }

    /// Move the caret into the row at `index`, `offset` UTF-16 units inside
    /// its title.
    private func placeCaret(index: Int, offset: Int) {
        let rows = store?.snapshot(.backlog) ?? []
        view?.setCaretForProbe(paragraphStart(index: index, rows: rows) + offset)
        window?.makeFirstResponder(view)
    }

    // MARK: - Owner test: move, ⌘Z, focus and caret return by TaskId

    func test_move_then_undo_returns_focus_to_same_task_by_taskId() throws {
        try create("alpha")
        try create("beta")
        try create("gamma")
        let rows = try XCTUnwrap(store?.snapshot(.backlog))
        XCTAssertEqual(rows.count, 3)
        let betaTaskId = rows[1].taskId
        let betaSectionId = rows[1].id

        view?.apply(rows: rows)
        // The caret is inside «beta», 2 characters into the title.
        placeCaret(index: 1, offset: 2)

        // Move «beta» to «В работе»: the caret clamps to a neighbor row.
        try store?.dispatch([.move(ids: [betaSectionId], to: .inProgress, after: nil)])
        let afterMove = try XCTUnwrap(store?.snapshot(.backlog))
        XCTAssertEqual(afterMove.count, 2, "the task left Backlog")
        XCTAssertFalse(afterMove.contains { $0.taskId == betaTaskId })

        // ⌘Z: the task returns with a fresh SectionId.
        view?.performUndoForProbe(redo: false)
        let afterUndo = try XCTUnwrap(store?.snapshot(.backlog))
        XCTAssertEqual(afterUndo.count, 3)
        let restored = try XCTUnwrap(
            afterUndo.first { $0.taskId == betaTaskId },
            "the TaskId must survive the move and the undo"
        )
        XCTAssertNotEqual(restored.id, betaSectionId, "SectionId is recreated")

        // Focus and caret are back in the same task, matched by TaskId.
        let selection = try XCTUnwrap(view?.selectedRange())
        let start = paragraphStart(
            index: afterUndo.firstIndex { $0.taskId == betaTaskId }!, rows: afterUndo
        )
        let end = start + (restored.title as NSString).length
        XCTAssertTrue(
            selection.location >= start && selection.location <= end,
            "caret \(selection.location) must be inside the restored task (\(start)…\(end))"
        )
        XCTAssertEqual(window?.firstResponder, view, "the editor keeps first responder")
    }

    /// The other direction of the rule: when the task under the caret
    /// survives the undo, the caret (and its offset) stays inside it.
    func test_undo_that_keeps_the_task_preserves_the_caret_offset() throws {
        try create("alpha")
        try create("beta")
        view?.apply(rows: store?.snapshot(.backlog) ?? [])
        placeCaret(index: 1, offset: 2)

        let rows = try XCTUnwrap(store?.snapshot(.backlog))
        let beta = try XCTUnwrap(rows.first { $0.title == "beta" })
        try store?.dispatch([.rename(id: beta.id, title: "changed")])
        view?.apply(rows: store?.snapshot(.backlog) ?? [])

        view?.performUndoForProbe(redo: false)
        let afterUndo = try XCTUnwrap(store?.snapshot(.backlog))
        XCTAssertEqual(afterUndo[1].title, "beta")
        let selection = try XCTUnwrap(view?.selectedRange())
        XCTAssertEqual(
            selection.location, paragraphStart(index: 1, rows: afterUndo) + 2,
            "the caret stays 2 units into the same task (by TaskId)"
        )
    }
}
