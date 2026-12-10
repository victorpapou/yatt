import XCTest
import YattFFIBindings

@testable import YattUI

/// Phase 2b: the pure-Swift edit translator. Each test names the §3 table row
/// (or edge case) it covers and checks the exact command list + caret.
final class EditTranslatorTests: XCTestCase {
    private let translator = EditTranslator(column: .backlog)

    // MARK: - Helpers

    private func row(
        _ id: String,
        _ title: String,
        depth: UInt32 = 0,
        parent: String? = nil,
        done: Bool = false
    ) -> TaskRow {
        TaskRow(id: id, taskId: id.uppercased(), title: title, done: done, depth: depth, parent: parent)
    }

    private func edit(_ location: Int, _ length: Int, _ replacement: String) -> Edit {
        Edit(range: NSRange(location: location, length: length), replacement: replacement)
    }

    private func assertBatchSafe(
        _ commands: [Command],
        file: StaticString = #filePath,
        line: UInt = #line
    ) {
        for command in commands {
            switch command {
            case .create, .rename, .toggle, .delete, .indent, .outdent, .move:
                break
            case .batch, .setAutoMoveDone, .undo, .redo:
                XCTFail("command not allowed inside Batch: \(command)", file: file, line: line)
            }
        }
    }

    private func assertDispatchSafe(
        _ decision: Decision,
        file: StaticString = #filePath,
        line: UInt = #line
    ) {
        if case let .dispatch(commands, _) = decision {
            assertBatchSafe(commands, file: file, line: line)
        }
    }

    // MARK: - Table: Enter

    func test_enter_mid_task_renames_left_and_creates_right() {
        let rows = [row("a", "hello"), row("b", "world")]
        let decision = translator.translate(rows: rows, edit: edit(2, 0, "\n"), caret: 2)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: "he"),
                .create(column: .backlog, after: "a", parent: nil, title: "llo"),
            ],
            caretAfter: 3 // start of the new task
        )
        XCTAssertEqual(decision, expected)
        assertDispatchSafe(decision)
    }

    func test_enter_at_end_creates_empty_task() {
        let rows = [row("a", "hello")]
        let decision = translator.translate(rows: rows, edit: edit(5, 0, "\n"), caret: 5)
        let expected: Decision = .dispatch(
            [.create(column: .backlog, after: "a", parent: nil, title: "")],
            caretAfter: 6
        )
        XCTAssertEqual(decision, expected)
    }

    func test_enter_at_start_moves_text_to_new_task() {
        let rows = [row("a", "hello")]
        let decision = translator.translate(rows: rows, edit: edit(0, 0, "\n"), caret: 0)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: ""),
                .create(column: .backlog, after: "a", parent: nil, title: "hello"),
            ],
            caretAfter: 1
        )
        XCTAssertEqual(decision, expected)
    }

    func test_enter_in_subtask_creates_sibling_subtask() {
        let rows = [row("p", "parent"), row("s", "sub", depth: 1, parent: "p")]
        // "parent\nsub", caret after "s".
        let decision = translator.translate(rows: rows, edit: edit(8, 0, "\n"), caret: 8)
        let expected: Decision = .dispatch(
            [
                .rename(id: "s", title: "s"),
                .create(column: .backlog, after: "s", parent: "p", title: "ub"),
            ],
            caretAfter: 9
        )
        XCTAssertEqual(decision, expected)
    }

    // MARK: - Table: Backspace

    func test_backspace_at_start_of_second_task_joins_and_deletes() {
        let rows = [row("a", "a"), row("b", "b")]
        // Deletes the newline at offset 1.
        let decision = translator.translate(rows: rows, edit: edit(1, 1, ""), caret: 2)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: "ab"),
                .delete(ids: ["b"]),
            ],
            caretAfter: 1 // seam
        )
        XCTAssertEqual(decision, expected)
        assertDispatchSafe(decision)
    }

    func test_backspace_in_empty_task_deletes_it() {
        let rows = [row("a", "a"), row("b", "")]
        let decision = translator.translate(rows: rows, edit: edit(1, 1, ""), caret: 2)
        let expected: Decision = .dispatch(
            [.delete(ids: ["b"])],
            caretAfter: 1
        )
        XCTAssertEqual(decision, expected)
    }

    func test_backspace_at_start_of_first_task_does_nothing() {
        let rows = [row("a", "a"), row("b", "b")]
        let decision = translator.translate(rows: rows, edit: edit(0, 0, ""), caret: 0)
        XCTAssertEqual(decision, .dispatch([], caretAfter: 0))
    }

    // MARK: - Table: deleting a selection

    func test_delete_selection_mid_a_to_mid_c() {
        let rows = [row("a", "aa"), row("b", "bb"), row("c", "cc")]
        // "aa\nbb\ncc": from offset 1 (mid A) to offset 7 (mid C).
        let decision = translator.translate(rows: rows, edit: edit(1, 6, ""), caret: 1)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: "ac"),
                .delete(ids: ["b"]),
                .delete(ids: ["c"]),
            ],
            caretAfter: 1
        )
        XCTAssertEqual(decision, expected)
        assertDispatchSafe(decision)
    }

    func test_delete_selection_includes_selected_subtasks() {
        let rows = [
            row("a", "aa"),
            row("b", "bb"),
            row("b1", "bb1", depth: 1, parent: "b"),
            row("c", "cc"),
        ]
        // "aa\nbb\nbb1\ncc": mid A (1) to mid C (11).
        let decision = translator.translate(rows: rows, edit: edit(1, 10, ""), caret: 1)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: "ac"),
                .delete(ids: ["b"]),
                .delete(ids: ["b1"]),
                .delete(ids: ["c"]),
            ],
            caretAfter: 1
        )
        XCTAssertEqual(decision, expected)
    }

    func test_delete_whole_column_keeps_first_task_empty() {
        let rows = [row("a", "a"), row("b", "b"), row("c", "c")]
        // "a\nb\nc" length 5, whole column selected.
        let decision = translator.translate(rows: rows, edit: edit(0, 5, ""), caret: 0)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: ""),
                .delete(ids: ["b"]),
                .delete(ids: ["c"]),
            ],
            caretAfter: 0
        )
        XCTAssertEqual(decision, expected)
    }

    func test_selection_starting_inside_subtask() {
        let rows = [
            row("p", "p"),
            row("s", "sub", depth: 1, parent: "p"),
            row("q", "q"),
        ]
        // "p\nsub\nq": from offset 4 (inside "sub") to offset 7 (end of q).
        let decision = translator.translate(rows: rows, edit: edit(4, 3, ""), caret: 4)
        let expected: Decision = .dispatch(
            [
                .rename(id: "s", title: "su"),
                .delete(ids: ["q"]),
            ],
            caretAfter: 4
        )
        XCTAssertEqual(decision, expected)
    }

    func test_selection_ending_inside_subtask() {
        let rows = [
            row("p", "p"),
            row("s", "sub", depth: 1, parent: "p"),
        ]
        // "p\nsub": from offset 1 (end of p) into "sub" after its first letter.
        let decision = translator.translate(rows: rows, edit: edit(1, 2, ""), caret: 1)
        let expected: Decision = .dispatch(
            [
                .rename(id: "p", title: "pub"),
                .delete(ids: ["s"]),
            ],
            caretAfter: 1
        )
        XCTAssertEqual(decision, expected)
    }

    // MARK: - Table: multiline insert

    func test_multiline_insert_splits_into_one_batch() {
        let rows = [row("a", "hello")]
        let decision = translator.translate(rows: rows, edit: edit(2, 0, "x\ny\nz"), caret: 2)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: "hex"),
                // Reverse creation keeps the final order A, y, zllo.
                .create(column: .backlog, after: "a", parent: nil, title: "zllo"),
                .create(column: .backlog, after: "a", parent: nil, title: "y"),
            ],
            caretAfter: 7
        )
        XCTAssertEqual(decision, expected)
        assertDispatchSafe(decision)
    }

    func test_multiline_insert_preserves_empty_lines() {
        let rows = [row("a", "hello")]
        let decision = translator.translate(rows: rows, edit: edit(2, 0, "a\n\nb"), caret: 2)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: "hea"),
                .create(column: .backlog, after: "a", parent: nil, title: "bllo"),
                .create(column: .backlog, after: "a", parent: nil, title: ""),
            ],
            caretAfter: 6
        )
        XCTAssertEqual(decision, expected)
    }

    // MARK: - Table: Tab / Shift+Tab / ⌘⏎

    func test_tab_indents_current_task() {
        let rows = [row("a", "a"), row("b", "b")]
        let decision = translator.indent(
            rows: rows,
            selection: NSRange(location: 2, length: 0),
            outdent: false
        )
        XCTAssertEqual(decision, .dispatch([.indent(id: "b")], caretAfter: 2))
    }

    func test_shift_tab_outdents_subtask() {
        let rows = [row("a", "a"), row("b", "b", depth: 1, parent: "a")]
        let decision = translator.indent(
            rows: rows,
            selection: NSRange(location: 2, length: 0),
            outdent: true
        )
        XCTAssertEqual(decision, .dispatch([.outdent(id: "b")], caretAfter: 2))
    }

    func test_shift_tab_on_top_level_task_does_nothing() {
        let rows = [row("a", "a")]
        let decision = translator.indent(
            rows: rows,
            selection: NSRange(location: 0, length: 0),
            outdent: true
        )
        XCTAssertEqual(decision, .dispatch([], caretAfter: 0))
    }

    func test_tab_on_first_task_does_nothing() {
        let rows = [row("a", "a")]
        let decision = translator.indent(
            rows: rows,
            selection: NSRange(location: 0, length: 0),
            outdent: false
        )
        XCTAssertEqual(decision, .dispatch([], caretAfter: 0))
    }

    func test_command_enter_toggles_done() {
        let rows = [row("a", "a"), row("b", "b")]
        let decision = translator.toggleDone(rows: rows, selection: NSRange(location: 0, length: 0))
        XCTAssertEqual(decision, .dispatch([.toggle(id: "a")], caretAfter: 0))
    }

    // MARK: - Local edits

    func test_typing_inside_one_title_stays_local() {
        let rows = [row("a", "hello"), row("b", "world")]
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(1, 0, "X"), caret: 1),
            .allowLocal(rename: "a")
        )
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(5, 0, "X"), caret: 5),
            .allowLocal(rename: "a")
        )
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(7, 1, "X"), caret: 7),
            .allowLocal(rename: "b")
        )
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(7, 1, ""), caret: 7),
            .allowLocal(rename: "b")
        )
    }

    func test_replacing_selection_inside_one_title_stays_local() {
        let rows = [row("a", "hello")]
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(1, 3, "y"), caret: 1),
            .allowLocal(rename: "a")
        )
    }

    func test_empty_edit_is_a_noop() {
        let rows = [row("a", "hello")]
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(2, 0, ""), caret: 2),
            .dispatch([], caretAfter: 2)
        )
    }

    // MARK: - Empty column / placeholder

    func test_empty_column_typing_creates_first_task() {
        let decision = translator.translate(rows: [], edit: edit(0, 0, "abc"), caret: 0)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.create(column: .backlog, after: nil, parent: nil, title: "abc")],
                caretAfter: 3
            )
        )
    }

    func test_empty_column_enter_creates_one_empty_task() {
        let decision = translator.translate(rows: [], edit: edit(0, 0, "\n"), caret: 0)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.create(column: .backlog, after: nil, parent: nil, title: "")],
                caretAfter: 0
            )
        )
    }

    func test_empty_column_multiline_creates_tasks_in_order() {
        let decision = translator.translate(rows: [], edit: edit(0, 0, "a\nb"), caret: 0)
        XCTAssertEqual(
            decision,
            .dispatch(
                [
                    .create(column: .backlog, after: nil, parent: nil, title: "a"),
                    .create(column: .backlog, after: nil, parent: nil, title: "b"),
                ],
                caretAfter: 3
            )
        )
    }

    func test_empty_column_backspace_does_nothing() {
        XCTAssertEqual(
            translator.translate(rows: [], edit: edit(0, 0, ""), caret: 0),
            .dispatch([], caretAfter: 0)
        )
    }

    // MARK: - Batch safety

    func test_every_decision_only_dispatches_batch_safe_commands() {
        let rows = [row("a", "aa"), row("b", "bb"), row("c", "cc")]
        let decisions: [Decision] = [
            translator.translate(rows: rows, edit: edit(1, 0, "x"), caret: 1),
            translator.translate(rows: rows, edit: edit(1, 0, "\n"), caret: 1),
            translator.translate(rows: rows, edit: edit(2, 1, ""), caret: 2),
            translator.translate(rows: rows, edit: edit(0, 8, ""), caret: 0),
            translator.translate(rows: rows, edit: edit(1, 0, "x\ny"), caret: 1),
            translator.indent(rows: rows, selection: NSRange(location: 2, length: 0), outdent: false),
            translator.indent(rows: rows, selection: NSRange(location: 2, length: 0), outdent: true),
            translator.toggleDone(rows: rows, selection: NSRange(location: 0, length: 0)),
        ]
        for decision in decisions {
            assertDispatchSafe(decision)
        }
    }
}
