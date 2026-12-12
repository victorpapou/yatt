import AppKit
import XCTest
import YattFFIBindings

@testable import YattApp

/// Owner 2026-12-12: the subtasks block kept its height after items were
/// removed, leaving a hole above the body text.
@MainActor
final class PageHeightTests: XCTestCase {
    func test_the_subtasks_block_grows_and_shrinks_with_its_items() throws {
        SharedBoardFixture.clearBoard()
        defer { SharedBoardFixture.clearBoard() }
        SharedBoardFixture.create("task", in: .inProgress)
        let store = SharedBoardFixture.store
        let root = store.snapshot(.inProgress)[0]
        try store.dispatch([.create(column: .inProgress, after: nil, parent: root.id, title: "sub")])
        let pane = DetailPaneView()
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 400, height: 700),
            styleMask: [.titled], backing: .buffered, defer: false
        )
        window.contentView = pane
        func settle() {
            pane.show(taskId: root.taskId, column: .inProgress, store: store)
            for _ in 0..<3 {
                window.layoutIfNeeded()
                window.displayIfNeeded()
                RunLoop.main.run(until: Date().addingTimeInterval(0.05))
            }
        }
        settle()
        let editor = try XCTUnwrap(pane.pageEditor)
        func heights() -> (CGFloat, CGFloat) { (editor.frame.height, editor.superview!.frame.height) }
        let one = heights()
        for _ in 0..<6 {
            let parent = store.snapshot(.inProgress)[0].id
            try store.dispatch([.create(column: .inProgress, after: nil, parent: parent, title: "")])
        }
        settle()
        let seven = heights()
        XCTAssertEqual(seven.0 - one.0, 6 * 32, accuracy: 1, "\(one) \(seven)")
        XCTAssertEqual(seven.0, seven.1, accuracy: 1)
        let empty = store.snapshot(.inProgress).filter { $0.title.isEmpty }.map(\.id)
        try store.dispatch([.delete(ids: empty)])
        settle()
        XCTAssertEqual(heights().0, one.0, accuracy: 1, "\(one) \(heights())")
        XCTAssertEqual(heights().1, one.1, accuracy: 1, "\(one) \(heights())")
    }
}

/// Owner asked to hunt edge cases (2026-12-12): dragging a picture onto the
/// right half of the line above dropped it back where it was.
@MainActor
final class PictureDropTests: XCTestCase {
    func test_a_drop_depends_on_the_height_only() throws {
        SharedBoardFixture.clearBoard()
        defer { SharedBoardFixture.clearBoard() }
        SharedBoardFixture.create("task", in: .inProgress)
        let store = SharedBoardFixture.store
        let root = store.snapshot(.inProgress)[0]
        try store.dispatch([.setPageContent(id: root.id, items: [PageItem(block: "", text: "first line\nsecond")])])
        let body = PageBodyTextView.make(store: store, taskId: root.taskId)
        body.setFrameSize(NSSize(width: 300, height: 200))
        body.textContainer?.size = NSSize(width: 300, height: CGFloat.greatestFiniteMagnitude)
        body.reload()
        body.textLayoutManager?.ensureLayout(for: body.textLayoutManager!.documentRange)
        for x in [2.0, 250.0] {
            XCTAssertEqual(body.dropIndex(at: NSPoint(x: x, y: 4)), 0)
            XCTAssertEqual(body.dropIndex(at: NSPoint(x: x, y: 20)), "first line\n".utf16.count)
        }
    }
}
