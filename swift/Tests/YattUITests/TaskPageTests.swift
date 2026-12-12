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

    func test_a_picture_stays_inside_the_text() throws {
        defer { SharedBoardFixture.clearBoard() }
        let editor = try page()
        let store = SharedBoardFixture.store
        let taskId = try XCTUnwrap(editor.pageTaskId)
        let bitmap = try XCTUnwrap(NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: 20, pixelsHigh: 10, bitsPerSample: 8,
            samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
        ))
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).png")
        try XCTUnwrap(bitmap.representation(using: .png, properties: [:])).write(to: url)

        let body = PageBodyTextView.make(store: store, taskId: taskId)
        body.reload()
        body.insertText("до\nпосле", replacementRange: NSRange(location: 0, length: 0))
        body.flush()
        body.setSelectedRange(NSRange(location: 2, length: 0))
        body.insertPictures(paths: [url.path])

        func shape() -> [String] {
            let id = store.snapshot(.inProgress).first { $0.taskId == taskId }!.id
            return store.core.page(id: id).map { $0.kind == "image" ? "картинка" : $0.text }
        }
        XCTAssertEqual(shape(), ["до", "картинка", "после"])
        body.movePicture(at: 3, to: 0)
        XCTAssertEqual(shape(), ["картинка", "до\nпосле"])
        body.insertText("", replacementRange: NSRange(location: 0, length: 2))
        body.flush()
        XCTAssertEqual(shape(), ["до\nпосле"])
    }

    func test_lists_continue_and_are_stored_as_markdown() throws {
        defer { SharedBoardFixture.clearBoard() }
        let editor = try page()
        let store = SharedBoardFixture.store
        let taskId = try XCTUnwrap(editor.pageTaskId)
        let body = PageBodyTextView.make(store: store, taskId: taskId)
        body.reload()
        func type(_ text: String) {
            for character in text {
                if character == "\n" {
                    body.insertNewline(nil)
                } else {
                    body.insertText(String(character), replacementRange: body.selectedRange())
                }
            }
        }
        type("- one\ntwo\n\n1. a\nb\n\n- [ ] do\nnext")
        body.flush()
        let id = store.snapshot(.inProgress).first { $0.taskId == taskId }!.id
        XCTAssertEqual(
            store.core.page(id: id).map(\.text),
            ["- one\n- two\n1. a\n2. b\n- [ ] do\n- [ ] next"]
        )
        let again = PageBodyTextView.make(store: store, taskId: taskId)
        again.reload()
        XCTAssertEqual(again.string, body.string)
    }

    /// The pane is redrawn late, so the editor itself must have the new text
    /// before it places the caret.
    func test_repeated_returns_keep_the_caret_on_the_new_line() throws {
        defer { SharedBoardFixture.clearBoard() }
        let view = try page()
        view.setSelectedRange(NSRange(location: (view.string as NSString).length, length: 0))
        for _ in 0..<4 {
            view.insertNewline(nil)
            RunLoop.main.run(until: Date().addingTimeInterval(0.1))
            XCTAssertEqual(view.selectedRange().location, (view.string as NSString).length)
        }
        XCTAssertEqual(view.string, "task\nsub\n\n\n\n")
    }

    func test_tab_nests_a_list_item_and_it_survives_a_reload() throws {
        defer { SharedBoardFixture.clearBoard() }
        let editor = try page()
        let store = SharedBoardFixture.store
        let taskId = try XCTUnwrap(editor.pageTaskId)
        let body = PageBodyTextView.make(store: store, taskId: taskId)
        body.reload()
        func type(_ text: String) {
            for character in text {
                if character == "\n" {
                    body.insertNewline(nil)
                } else {
                    body.insertText(String(character), replacementRange: body.selectedRange())
                }
            }
        }
        type("- a\nb")
        body.insertTab(nil)
        body.insertTab(nil)  // no deeper than one under the item above
        type("\n[] c")  // a checkbox typed after the continued bullet
        type("\n\n\nd")
        body.flush()
        let id = store.snapshot(.inProgress).first { $0.taskId == taskId }!.id
        XCTAssertEqual(store.core.page(id: id).map(\.text), ["- a\n  - b\n  - [ ] c\nd"])
        let again = PageBodyTextView.make(store: store, taskId: taskId)
        again.reload()
        XCTAssertEqual(again.string, body.string)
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
