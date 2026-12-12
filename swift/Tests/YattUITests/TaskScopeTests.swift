import XCTest
import YattFFIBindings

@testable import YattUI

/// The inspector's editor: one task's title with its subtasks.
final class TaskScopeTests: XCTestCase {
    private let translator = EditTranslator(scope: .task(rootId: "r", column: .inProgress))

    private func row(_ id: String, _ title: String, depth: UInt32 = 0, parent: String? = nil) -> TaskRow {
        TaskRow(id: id, taskId: "t-" + id, title: title, done: false, depth: depth, parent: parent, images: [])
    }

    private var rows: [TaskRow] {
        [row("r", "task"), row("a", "one", depth: 1, parent: "r"), row("b", "two", depth: 1, parent: "r")]
    }

    func test_enter_in_the_title_adds_the_first_subtask() {
        let alone = [row("r", "task")]
        let decision = translator.translate(rows: alone, edit: Edit(range: NSRange(location: 4, length: 0), replacement: "\n"), caret: 4)
        XCTAssertEqual(decision, .dispatch(
            [.create(column: .inProgress, after: nil, parent: "r", title: "")],
            caretAfter: 5, expectedText: "task\n"))
    }

    func test_select_all_delete_keeps_the_task() {
        let decision = translator.translate(rows: rows, edit: Edit(range: NSRange(location: 0, length: 12), replacement: ""), caret: 0)
        XCTAssertEqual(decision, .dispatch(
            [.delete(ids: ["a", "b"])], caretAfter: 4, expectedText: "task"))
    }

    func test_shift_tab_stays_inside_the_page() {
        let decision = translator.indent(rows: rows, selection: NSRange(location: 6, length: 0), outdent: true)
        XCTAssertEqual(decision, .dispatch([], caretAfter: 6, expectedText: "task\none\ntwo"))
        let tab = translator.indent(rows: rows, selection: NSRange(location: 1, length: 0), outdent: false)
        XCTAssertEqual(tab, .dispatch([], caretAfter: 1, expectedText: "task\none\ntwo"))
    }

    func test_typing_in_the_title_is_local() {
        let decision = translator.translate(rows: rows, edit: Edit(range: NSRange(location: 4, length: 0), replacement: "!"), caret: 5)
        XCTAssertEqual(decision, .allowLocal(taskId: "t-r"))
    }
}
