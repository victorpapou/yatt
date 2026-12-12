import AppKit
import XCTest

@testable import YattApp
@testable import YattUI

/// The inspector page is the column editor showing one task and its subtasks.
@MainActor
final class TaskPageTests: XCTestCase {
    private func page() throws -> ColumnTextView {
        SharedBoardFixture.clearBoard()
        SharedBoardFixture.create("other", in: .inProgress)
        SharedBoardFixture.create("task", in: .inProgress)
        let store = SharedBoardFixture.store
        let root = try XCTUnwrap(store.snapshot(.inProgress).first { $0.title == "task" })
        try store.dispatch([.create(column: .inProgress, after: nil, parent: root.id, title: "sub")])
        let view = ColumnTextView(column: .backlog, store: store, pageTaskId: root.taskId)
        view.updateSize(width: 320, viewportHeight: 1)
        view.apply(rows: view.fetchRows())
        return view
    }

    func test_page_shows_only_the_task_and_its_subtasks() throws {
        defer { SharedBoardFixture.clearBoard() }
        let view = try page()
        XCTAssertEqual(view.string, "task\nsub")
        XCTAssertEqual(view.column, .inProgress)
    }

    func test_ordinary_text_is_saved_on_the_page() throws {
        defer { SharedBoardFixture.clearBoard() }
        let editor = try page()
        let store = SharedBoardFixture.store
        let taskId = try XCTUnwrap(editor.pageTaskId)
        let body = PageBodyTextView.make(store: store, taskId: taskId)
        body.reload()
        body.insertText("просто текст\nвторая строка", replacementRange: NSRange(location: 0, length: 0))
        body.flush()
        let again = PageBodyTextView.make(store: store, taskId: taskId)
        again.reload()
        XCTAssertEqual(again.string, "просто текст\nвторая строка")
    }

    func test_return_at_the_title_end_makes_a_first_subtask() throws {
        defer { SharedBoardFixture.clearBoard() }
        let view = try page()
        view.setSelectedRange(NSRange(location: 4, length: 0))
        view.insertNewline(nil)
        RunLoop.main.run(until: Date().addingTimeInterval(0.1))
        view.apply(rows: view.fetchRows())
        XCTAssertEqual(view.string, "task\n\nsub")
        XCTAssertTrue(view.fetchRows().dropFirst().allSatisfy { $0.depth == 1 })
    }
}
