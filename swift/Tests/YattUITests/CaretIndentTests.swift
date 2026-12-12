import AppKit
import XCTest

@testable import YattApp
@testable import YattUI

/// Owner 2026-12-12: after moving a task with subtasks away (caret in a
/// subtask) the empty column drew its caret one nesting step to the right.
@MainActor
final class CaretIndentTests: XCTestCase {
    func test_caret_returns_to_the_top_level_when_the_column_empties() throws {
        SharedBoardFixture.clearBoard()
        defer { SharedBoardFixture.clearBoard() }
        SharedBoardFixture.create("task", in: .inProgress)
        let store = SharedBoardFixture.store
        let root = store.snapshot(.inProgress)[0]
        try store.dispatch([.create(column: .inProgress, after: nil, parent: root.id, title: "sub")])
        let view = ColumnTextView(column: .inProgress, store: store)
        view.frame = NSRect(x: 0, y: 0, width: 320, height: 200)
        view.apply(rows: store.snapshot(.inProgress))
        view.setSelectedRange(NSRange(location: (view.string as NSString).length, length: 0))
        let top = (view.typingAttributes[.paragraphStyle] as? NSParagraphStyle)?.headIndent ?? 0

        view.apply(rows: [])
        let empty = (view.typingAttributes[.paragraphStyle] as? NSParagraphStyle)?.headIndent ?? 0
        XCTAssertLessThan(empty, top)
    }
}
