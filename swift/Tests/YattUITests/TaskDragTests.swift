import AppKit
import XCTest
import YattFFIBindings

@testable import YattApp

/// Owner 2026-12-12: tasks are dragged between places; the blocks of a
/// column are its top-level tasks with everything under them.
@MainActor
final class TaskDragTests: XCTestCase {
    func test_blocks_are_whole_tasks_and_touch() throws {
        SharedBoardFixture.clearBoard()
        defer { SharedBoardFixture.clearBoard() }
        SharedBoardFixture.create("a", in: .inProgress)
        SharedBoardFixture.create("b", in: .inProgress)
        let store = SharedBoardFixture.store
        let a = store.snapshot(.inProgress)[0]
        try store.dispatch([.create(column: .inProgress, after: nil, parent: a.id, title: "sub")])

        let editor = ColumnTextView(column: .inProgress, store: store)
        editor.updateSize(width: 300, viewportHeight: 500)
        editor.apply(rows: editor.fetchRows())
        let blocks = editor.blocks()

        XCTAssertEqual(blocks.count, 2)
        XCTAssertEqual(blocks[0].frame.minY, editor.blocksTop, accuracy: 1)
        XCTAssertEqual(blocks[0].frame.maxY, blocks[1].frame.minY, accuracy: 1)
        XCTAssertEqual(blocks[0].frame.height, 2 * blocks[1].frame.height, accuracy: 1)
    }

    func test_dragging_the_second_task_above_the_first_moves_it() throws {
        SharedBoardFixture.clearBoard()
        defer { SharedBoardFixture.clearBoard() }
        SharedBoardFixture.create("a", in: .inProgress)
        SharedBoardFixture.create("b", in: .inProgress)
        let store = SharedBoardFixture.store
        let editor = ColumnTextView(column: .inProgress, store: store)
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 300, height: 500))
        scroll.documentView = editor
        let window = NSWindow(
            contentRect: scroll.frame, styleMask: [.titled], backing: .buffered, defer: false
        )
        window.contentView = scroll
        editor.updateSize(width: 300, viewportHeight: 500)
        editor.apply(rows: editor.fetchRows())
        window.layoutIfNeeded()
        let blocks = editor.blocks()
        let second = blocks[1]

        func mouse(_ type: NSEvent.EventType, _ point: NSPoint) -> NSEvent {
            NSEvent.mouseEvent(
                with: type, location: editor.convert(point, to: nil), modifierFlags: [],
                timestamp: 0, windowNumber: window.windowNumber, context: nil,
                eventNumber: 0, clickCount: 1, pressure: 1
            )!
        }
        let start = NSPoint(x: 30, y: second.frame.midY)
        let end = NSPoint(x: 30, y: blocks[0].frame.minY + 4)
        NSApplication.shared.postEvent(mouse(.leftMouseDragged, end), atStart: false)
        NSApplication.shared.postEvent(mouse(.leftMouseUp, end), atStart: false)
        TaskDrag(store: store, editors: [(.inProgress, editor)])
            .run(taskId: second.taskId, from: .inProgress, event: mouse(.leftMouseDown, start))
        RunLoop.main.run(until: Date().addingTimeInterval(0.6))

        XCTAssertEqual(store.snapshot(.inProgress).map(\.title), ["b", "a"])
        XCTAssertFalse(editor.subviews.contains { $0 is DragStage })
    }

    func test_letting_go_over_another_column_moves_the_task_there() throws {
        SharedBoardFixture.clearBoard()
        defer { SharedBoardFixture.clearBoard() }
        SharedBoardFixture.create("a", in: .inProgress)
        let store = SharedBoardFixture.store
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 600, height: 500),
            styleMask: [.titled], backing: .buffered, defer: false
        )
        var editors: [(ColumnId, ColumnTextView)] = []
        for (index, column) in [ColumnId.inProgress, .review].enumerated() {
            let editor = ColumnTextView(column: column, store: store)
            let scroll = NSScrollView(frame: NSRect(x: index * 300, y: 0, width: 300, height: 500))
            scroll.documentView = editor
            window.contentView!.addSubview(scroll)
            editor.updateSize(width: 300, viewportHeight: 500)
            editor.apply(rows: editor.fetchRows())
            editors.append((column, editor))
        }
        window.layoutIfNeeded()
        let editor = editors[0].1
        let block = editor.blocks()[0]
        func mouse(_ type: NSEvent.EventType, _ point: NSPoint) -> NSEvent {
            NSEvent.mouseEvent(
                with: type, location: point, modifierFlags: [], timestamp: 0,
                windowNumber: window.windowNumber, context: nil,
                eventNumber: 0, clickCount: 1, pressure: 1
            )!
        }
        let start = editor.convert(NSPoint(x: 30, y: block.frame.midY), to: nil)
        // Only the release is over the other column.
        NSApplication.shared.postEvent(mouse(.leftMouseUp, NSPoint(x: start.x + 300, y: start.y)), atStart: false)
        TaskDrag(store: store, editors: editors)
            .run(taskId: block.taskId, from: .inProgress, event: mouse(.leftMouseDown, start))
        RunLoop.main.run(until: Date().addingTimeInterval(0.6))

        XCTAssertEqual(store.snapshot(.review).map(\.title), ["a"])
        XCTAssertEqual(store.snapshot(.inProgress).map(\.title), [])
    }

    func test_command_arrows_throw_the_task_around() throws {
        SharedBoardFixture.clearBoard()
        defer { SharedBoardFixture.clearBoard() }
        SharedBoardFixture.create("a", in: .inProgress)
        SharedBoardFixture.create("b", in: .inProgress)
        let store = SharedBoardFixture.store
        let editor = ColumnTextView(column: .inProgress, store: store)
        editor.updateSize(width: 300, viewportHeight: 500)
        editor.apply(rows: editor.fetchRows())
        editor.setSelectedRange(NSRange(location: 3, length: 0))  // in «b»
        func press(_ key: UInt16) {
            editor.keyDown(with: NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [.command, .numericPad, .function],
                timestamp: 0, windowNumber: 0, context: nil, characters: "",
                charactersIgnoringModifiers: "", isARepeat: false, keyCode: key
            )!)
        }
        let titles = { store.snapshot(.inProgress).map(\.title) }

        press(126)
        XCTAssertEqual(titles(), ["b", "a"])
        XCTAssertEqual(editor.selectedRange().location, 1)
        press(126)  // already at the top
        XCTAssertEqual(titles(), ["b", "a"])
        press(125)
        XCTAssertEqual(titles(), ["a", "b"])
        press(124)
        XCTAssertEqual(store.snapshot(.review).map(\.title), ["b"])
        XCTAssertEqual(titles(), ["a"])
    }

    func test_sending_a_task_back_returns_it_to_its_place() throws {
        SharedBoardFixture.clearBoard()
        defer { SharedBoardFixture.clearBoard() }
        for title in ["a", "b", "c"] { SharedBoardFixture.create(title, in: .inProgress) }
        SharedBoardFixture.create("x", in: .review)
        let store = SharedBoardFixture.store
        func editor(_ column: ColumnId) -> ColumnTextView {
            let editor = ColumnTextView(column: column, store: store)
            editor.updateSize(width: 300, viewportHeight: 500)
            editor.apply(rows: editor.fetchRows())
            return editor
        }
        func press(_ key: UInt16, on editor: ColumnTextView, caret: Int) {
            editor.setSelectedRange(NSRange(location: caret, length: 0))
            editor.keyDown(with: NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [.command],
                timestamp: 0, windowNumber: 0, context: nil, characters: "",
                charactersIgnoringModifiers: "", isARepeat: false, keyCode: key
            )!)
        }
        let titles = { (column: ColumnId) in store.snapshot(column).map(\.title) }

        press(124, on: editor(.inProgress), caret: 3)  // «b» to review
        XCTAssertEqual(titles(.review), ["x", "b"])
        press(123, on: editor(.review), caret: 3)  // and back
        XCTAssertEqual(titles(.inProgress), ["a", "b", "c"])
        XCTAssertEqual(titles(.review), ["x"])
    }
}
