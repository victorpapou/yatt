import AppKit
import XCTest
import YattFFIBindings

@testable import YattApp
@testable import YattUI

/// Phase 4d: app-wide undo. The Edit menu («Отменить»/«Повторить») targets
/// the app delegate and routes every undo into the single Rust history stack,
/// from anywhere: a column editor, the inspector, the header, or no first
/// responder at all. The menu validation reads `Core.canUndo`/`canRedo`.
@MainActor
final class UndoMenuTests: XCTestCase {
    private var window: NSWindow?
    private var board: BoardView?

    override func setUp() {
        SharedBoardFixture.clearBoard()
        let board = BoardView(store: SharedBoardFixture.store)
        self.board = board
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1280, height: 800),
            styleMask: [.borderless], backing: .buffered, defer: false
        )
        window.contentView?.addSubview(board)
        board.frame = NSRect(x: 0, y: 0, width: 1280, height: 800)
        self.window = window
        board.layout()
    }

    override func tearDown() {
        SharedBoardFixture.clearBoard()
        board = nil
        window = nil
    }

    // MARK: - Owner scenario: edit in a column -> focus gone -> menu undo

    func test_menu_undo_reverts_an_edit_without_column_focus() throws {
        let store = SharedBoardFixture.store
        SharedBoardFixture.create("alpha")
        let board = try XCTUnwrap(board)
        let window = try XCTUnwrap(window)
        let backlogEditor = try XCTUnwrap(board.editorForProbe(.backlog))
        window.makeFirstResponder(backlogEditor)

        // The edit lands in the Rust stack (one Rename op).
        let row = try XCTUnwrap(store.snapshot(.backlog).first)
        try store.dispatch([.rename(id: row.id, title: "changed")])
        XCTAssertTrue(store.core.canUndo(), "the edit is undoable")
        XCTAssertFalse(
            store.core.canRedo(),
            "a new edit clears the redo stack"
        )

        // The focus leaves the columns entirely (inspector, header, …).
        window.makeFirstResponder(nil)
        XCTAssertTrue(
            board.editorForProbe(.backlog) !== window.firstResponder
        )

        // The menu path (app delegate -> board) still undoes the edit.
        board.performUndo(redo: false)
        XCTAssertEqual(
            store.snapshot(.backlog).map(\.title), ["alpha"],
            "the undo reverts the rename without column focus"
        )
        XCTAssertTrue(store.core.canRedo(), "the reverted edit is redoable")

        // «Повторить» re-applies it through the same path.
        board.performUndo(redo: true)
        XCTAssertEqual(store.snapshot(.backlog).map(\.title), ["changed"])
    }

    // MARK: - Owner scenario: menu move -> menu undo -> focus back

    func test_menu_undo_returns_focus_after_a_menu_move() throws {
        let store = SharedBoardFixture.store
        SharedBoardFixture.create("alpha")
        SharedBoardFixture.create("beta")
        SharedBoardFixture.create("gamma")
        let board = try XCTUnwrap(board)
        let window = try XCTUnwrap(window)
        let backlogEditor = try XCTUnwrap(board.editorForProbe(.backlog))
        let inProgressEditor = try XCTUnwrap(board.editorForProbe(.inProgress))

        window.makeFirstResponder(backlogEditor)
        // Caret inside «beta» so exactly one task moves.
        backlogEditor.setCaretForProbe(("alpha" as NSString).length + 1 + 1 + 2)
        let betaTaskId = store.snapshot(.backlog)[1].taskId

        // Move through the «Задача» menu (responder-chain path).
        let moveToInProgress = NSMenuItem(
            title: "В работе",
            action: #selector(ColumnTextView.menuMoveTo(_:)),
            keyEquivalent: ""
        )
        moveToInProgress.representedObject = ColumnId.inProgress
        backlogEditor.menuMoveTo(moveToInProgress)
        XCTAssertEqual(
            store.snapshot(.inProgress).map(\.taskId), [betaTaskId]
        )
        XCTAssertTrue(window.firstResponder === inProgressEditor)

        // The undo goes through the app-wide menu path (the focus is in a
        // column editor, so the editor restores the caret by TaskId).
        board.performUndo(redo: false)
        XCTAssertEqual(
            store.snapshot(.backlog).map(\.title), ["alpha", "beta", "gamma"],
            "the undo restores the task to Backlog"
        )
        XCTAssertTrue(
            window.firstResponder === backlogEditor,
            "the focus returns to the column the undo brought the task to"
        )
        // «beta» starts after the placeholder newline and «alpha».
        let start = ("alpha" as NSString).length + 1 + 1
        XCTAssertEqual(backlogEditor.selectedRange().location, start)
    }

    // MARK: - Menu validation inputs

    /// The shared `Core` holds ops from earlier test classes, so only the
    /// deterministic transitions are asserted: a mutation clears redo, an
    /// undo makes redo available, a redo clears it again.
    func test_can_undo_and_can_redo_follow_the_stack() {
        let store = SharedBoardFixture.store
        SharedBoardFixture.create("alpha")
        XCTAssertTrue(store.core.canUndo())
        XCTAssertFalse(store.core.canRedo())

        try? store.dispatch([.undo])
        XCTAssertTrue(store.core.canRedo())

        try? store.dispatch([.redo])
        XCTAssertTrue(store.core.canUndo())
        XCTAssertFalse(store.core.canRedo())
    }
}
