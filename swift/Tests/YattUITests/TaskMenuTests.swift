import AppKit
import XCTest
import YattFFIBindings

@testable import YattApp
@testable import YattUI

/// Phase 3b: the native «Задача» menu. The owner scenario: a move through the
/// menu item moves the focus to the target column onto the moved task (by
/// TaskId) — and ⌘Z pressed in the target column returns both the task and
/// the focus. Menu validation disables what cannot run.
@MainActor
final class TaskMenuTests: XCTestCase {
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

    // MARK: - Owner scenario: menu move -> focus target column -> ⌘Z back

    func test_menu_move_focuses_target_column_and_undo_returns_focus() throws {
        let store = SharedBoardFixture.store
        SharedBoardFixture.create("alpha")
        SharedBoardFixture.create("beta")
        SharedBoardFixture.create("gamma")
        let board = try XCTUnwrap(board)
        let window = try XCTUnwrap(window)
        let backlogEditor = try XCTUnwrap(board.editorForProbe(.backlog))
        let inProgressEditor = try XCTUnwrap(board.editorForProbe(.inProgress))

        let rows = store.snapshot(.backlog)
        XCTAssertEqual(rows.count, 3)
        let betaTaskId = rows[1].taskId

        window.makeFirstResponder(backlogEditor)
        // Caret inside «beta» (paragraph 2: the placeholder is paragraph 0),
        // 2 units into the title.
        backlogEditor.setCaretForProbe(("alpha" as NSString).length + 1 + 1 + 2)

        let moveToInProgress = NSMenuItem(
            title: "В работе",
            action: #selector(ColumnTextView.menuMoveTo(_:)),
            keyEquivalent: ""
        )
        moveToInProgress.representedObject = ColumnId.inProgress
        backlogEditor.menuMoveTo(moveToInProgress)

        // The task left Backlog and sits in «В работе» with the same TaskId.
        XCTAssertEqual(store.snapshot(.backlog).map(\.title), ["alpha", "gamma"])
        let target = store.snapshot(.inProgress)
        XCTAssertEqual(target.map(\.taskId), [betaTaskId])
        // The focus moved to the target column onto the moved task.
        XCTAssertTrue(
            window.firstResponder === inProgressEditor,
            "the focus must follow the moved task to the target column"
        )
        XCTAssertEqual(
            inProgressEditor.selectedRange().location, 0,
            "the caret sits in the moved task"
        )

        // ⌘Z in the target column: the task and the focus come back.
        inProgressEditor.performUndoForProbe(redo: false)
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

    // MARK: - Validation

    func test_menu_move_items_validate_by_column_and_focus() throws {
        SharedBoardFixture.create("alpha")
        let board = try XCTUnwrap(board)
        let window = try XCTUnwrap(window)
        let backlogEditor = try XCTUnwrap(board.editorForProbe(.backlog))
        window.makeFirstResponder(backlogEditor)
        // Caret inside «alpha» (paragraph 1; offset 0 is the placeholder).
        backlogEditor.setCaretForProbe(1)

        func moveItem(_ column: ColumnId) -> NSMenuItem {
            let item = NSMenuItem(
                title: column.presentation.title,
                action: #selector(ColumnTextView.menuMoveTo(_:)),
                keyEquivalent: ""
            )
            item.representedObject = column
            return item
        }

        // The current column cannot be the move target.
        XCTAssertFalse(backlogEditor.validateMenuItem(moveItem(.backlog)))
        XCTAssertTrue(backlogEditor.validateMenuItem(moveItem(.done)))

        // Neighbor move at the board edge: ← is disabled, → works.
        let neighbor = NSMenuItem(
            title: "Переместить в соседнюю колонку",
            action: #selector(ColumnTextView.menuMoveToNeighbor(_:)),
            keyEquivalent: ""
        )
        neighbor.tag = 0
        XCTAssertFalse(backlogEditor.validateMenuItem(neighbor), "no column before Backlog")
        neighbor.tag = 1
        XCTAssertTrue(backlogEditor.validateMenuItem(neighbor))

        // Without the focused editor no task-scoped item is enabled.
        window.makeFirstResponder(nil)
        XCTAssertFalse(backlogEditor.validateMenuItem(moveItem(.done)))
    }

    func test_menu_items_disable_on_the_placeholder_line() throws {
        let board = try XCTUnwrap(board)
        let window = try XCTUnwrap(window)
        let backlogEditor = try XCTUnwrap(board.editorForProbe(.backlog))
        window.makeFirstResponder(backlogEditor)
        // The empty column: the caret sits on the «Type new task» line.
        backlogEditor.setCaretForProbe(0)

        let toggle = NSMenuItem(
            title: "Отметить выполненной",
            action: #selector(ColumnTextView.menuToggleDone(_:)),
            keyEquivalent: ""
        )
        XCTAssertFalse(backlogEditor.validateMenuItem(toggle))

        SharedBoardFixture.create("alpha")
        // Caret inside «alpha» (paragraph 1; offset 0 is the placeholder).
        backlogEditor.setCaretForProbe(1)
        XCTAssertTrue(backlogEditor.validateMenuItem(toggle))
    }

    /// Owner correction 2026-12-12 (3): the ⇥ / ⇧⇥ items are disabled while
    /// an input method composes marked text, and whenever the first
    /// responder is not the column editor.
    func test_indent_items_disable_on_marked_text_and_non_editor_focus() throws {
        SharedBoardFixture.create("alpha")
        let board = try XCTUnwrap(board)
        let window = try XCTUnwrap(window)
        let backlogEditor = try XCTUnwrap(board.editorForProbe(.backlog))
        window.makeFirstResponder(backlogEditor)
        // Caret inside «alpha» (paragraph 1; offset 0 is the placeholder).
        backlogEditor.setCaretForProbe(1)

        func indentItem(_ title: String, shift: Bool) -> NSMenuItem {
            let item = NSMenuItem(
                title: title,
                action: #selector(ColumnTextView.menuIndentRight(_:)),
                keyEquivalent: "\t"
            )
            if shift {
                item.keyEquivalentModifierMask = [.shift]
                item.action = #selector(ColumnTextView.menuIndentLeft(_:))
            }
            return item
        }
        let right = indentItem("Сдвинуть вправо", shift: false)
        let left = indentItem("Сдвинуть влево", shift: true)

        // Without marked text both items work.
        XCTAssertTrue(backlogEditor.validateMenuItem(right))
        XCTAssertTrue(backlogEditor.validateMenuItem(left))

        // Marked text (IME composition) blocks the structure changes.
        backlogEditor.setMarkedText(
            "ф", selectedRange: NSRange(location: 1, length: 0),
            replacementRange: NSRange(location: NSNotFound, length: 0)
        )
        XCTAssertTrue(backlogEditor.hasMarkedText())
        XCTAssertFalse(backlogEditor.validateMenuItem(right))
        XCTAssertFalse(backlogEditor.validateMenuItem(left))
        // Non-indent items still work while composing.
        let toggle = NSMenuItem(
            title: "Отметить выполненной",
            action: #selector(ColumnTextView.menuToggleDone(_:)),
            keyEquivalent: ""
        )
        XCTAssertTrue(backlogEditor.validateMenuItem(toggle))
        backlogEditor.unmarkText()
        XCTAssertTrue(backlogEditor.validateMenuItem(right))

        // The first responder is not the column editor.
        window.makeFirstResponder(nil)
        XCTAssertFalse(backlogEditor.validateMenuItem(right))
        XCTAssertFalse(backlogEditor.validateMenuItem(left))
    }

    func test_menu_delete_removes_the_task_under_the_caret() throws {
        SharedBoardFixture.create("alpha")
        SharedBoardFixture.create("beta")
        let board = try XCTUnwrap(board)
        let window = try XCTUnwrap(window)
        let backlogEditor = try XCTUnwrap(board.editorForProbe(.backlog))
        window.makeFirstResponder(backlogEditor)
        // Caret at the start of «beta» (paragraph 2; the placeholder owns 0).
        backlogEditor.setCaretForProbe(("alpha" as NSString).length + 1 + 1)

        backlogEditor.menuDelete(nil)
        XCTAssertEqual(
            SharedBoardFixture.store.snapshot(.backlog).map(\.title), ["alpha"],
            "an empty selection deletes the task under the caret"
        )
    }

    // MARK: - Menu structure (verifiable without assistive access)

    func test_menu_items_match_the_owner_spec() {
        let items = TaskMenu.makeTaskItems(target: nil)
        let titles = items.map(\.title)
        XCTAssertEqual(
            titles,
            [
                "Отметить выполненной",
                "Сдвинуть вправо",
                "Сдвинуть влево",
                "Переместить в",
                "Переместить в предыдущую колонку",
                "Переместить в следующую колонку",
                "Добавить картинку…",
                "Удалить",
            ],
            "owner correction 2026-12-12: the neighbor items are titled by direction"
        )

        // Key equivalents: none for done (owner 2026-12-12: ⌘⏎ is freed for the
        // description), ⇥, ⇧⇥, ⌘⌥←, ⌘⌥→, ⌘⌫ (the separator and the
        // checkbox carry no task shortcuts).
        let keys = items.map { $0.keyEquivalent + ":\($0.keyEquivalentModifierMask.rawValue)" }
        let command = NSEvent.ModifierFlags.command.rawValue
        let shift = NSEvent.ModifierFlags.shift.rawValue
        let both = NSEvent.ModifierFlags([.command, .option]).rawValue
        XCTAssertEqual(
            keys.prefix(8),
            [
                ":0",
                "\t:0",
                "\t:\(shift)",
                // The submenu item itself has no shortcut (the default
                // empty key keeps the default .command mask).
                ":\(command)",
                "\(String(UnicodeScalar(NSLeftArrowFunctionKey)!)):\(both)",
                "\(String(UnicodeScalar(NSRightArrowFunctionKey)!)):\(both)",
                ":0",
                "\u{8}:\(command)",
            ]
        )

        // «Переместить в» submenu: the four columns in display order.
        let submenu = try! XCTUnwrap(items[3].submenu).items
        XCTAssertEqual(submenu.map(\.title), ["Бэклог", "В работе", "На ревью", "Готово"])
        XCTAssertEqual(
            submenu.map { $0.representedObject as? ColumnId },
            ColumnId.all
        )
        // The neighbor items carry the direction in the tag.
        XCTAssertEqual(items[4].tag, 0)
        XCTAssertEqual(items[5].tag, 1)

        // The settings checkbox follows the separator.
        let settings = TaskMenu.makeSettingsItem(target: nil)
        XCTAssertEqual(settings.title, "Переносить выполненные в „Готово“")
    }
}
