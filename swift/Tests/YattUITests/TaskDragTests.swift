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
}
