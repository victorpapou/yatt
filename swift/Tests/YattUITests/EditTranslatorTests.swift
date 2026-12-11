import XCTest
import YattFFIBindings

@testable import YattUI

/// Phase 2b: the pure-Swift edit translator. Each test names the §3 table row,
/// edge case, or owner rule it covers and checks the exact command list,
/// caret and `expectedText`.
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
            case .batch, .setAutoMoveDone, .setWorkingColumn, .setTimerSettings,
                .timerStartPause, .timerStopwatch, .timerStop, .timerSkip, .undo, .redo:
                XCTFail("command not allowed inside Batch: \(command)", file: file, line: line)
            }
        }
    }

    private func assertDispatchSafe(
        _ decision: Decision,
        file: StaticString = #filePath,
        line: UInt = #line
    ) {
        if case let .dispatch(commands, _, _) = decision {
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
            caretAfter: 3, // start of the new task
            expectedText: "he\nllo\nworld\n"
        )
        XCTAssertEqual(decision, expected)
        assertDispatchSafe(decision)
    }

    func test_enter_at_end_creates_empty_task() {
        let rows = [row("a", "hello")]
        let decision = translator.translate(rows: rows, edit: edit(5, 0, "\n"), caret: 5)
        let expected: Decision = .dispatch(
            [.create(column: .backlog, after: "a", parent: nil, title: "")],
            caretAfter: 6,
            expectedText: "hello\n\n"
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
            caretAfter: 1,
            expectedText: "\nhello\n"
        )
        XCTAssertEqual(decision, expected)
    }

    func test_enter_in_subtask_creates_sibling_subtask() {
        let rows = [row("p", "parent"), row("s", "sub", depth: 1, parent: "p")]
        // "parent\nsub", caret after the first letter of "sub".
        let decision = translator.translate(rows: rows, edit: edit(8, 0, "\n"), caret: 8)
        let expected: Decision = .dispatch(
            [
                .rename(id: "s", title: "s"),
                .create(column: .backlog, after: "s", parent: "p", title: "ub"),
            ],
            caretAfter: 9,
            expectedText: "parent\ns\nub\n"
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
            caretAfter: 1, // seam
            expectedText: "ab\n"
        )
        XCTAssertEqual(decision, expected)
        assertDispatchSafe(decision)
    }

    func test_backspace_in_empty_task_deletes_it() {
        let rows = [row("a", "a"), row("b", "")]
        let decision = translator.translate(rows: rows, edit: edit(1, 1, ""), caret: 2)
        let expected: Decision = .dispatch(
            [.delete(ids: ["b"])],
            caretAfter: 1,
            expectedText: "a\n"
        )
        XCTAssertEqual(decision, expected)
    }

    func test_backspace_at_start_of_first_task_does_nothing() {
        let rows = [row("a", "a"), row("b", "b")]
        let decision = translator.translate(rows: rows, edit: edit(0, 0, ""), caret: 0)
        XCTAssertEqual(
            decision,
            .dispatch([], caretAfter: 0, expectedText: "a\nb\n")
        )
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
            caretAfter: 1,
            expectedText: "ac\n"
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
            caretAfter: 1,
            expectedText: "ac\n"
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
            caretAfter: 0,
            expectedText: "\n"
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
            caretAfter: 4,
            expectedText: "p\nsu\n"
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
            caretAfter: 1,
            expectedText: "pub\n"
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
            caretAfter: 7,
            expectedText: "hex\ny\nzllo\n"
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
            caretAfter: 6,
            expectedText: "hea\n\nbllo\n"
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
        XCTAssertEqual(
            decision,
            .dispatch([.indent(id: "b")], caretAfter: 2, expectedText: "a\nb\n")
        )
    }

    func test_shift_tab_outdents_subtask() {
        let rows = [row("a", "a"), row("b", "b", depth: 1, parent: "a")]
        let decision = translator.indent(
            rows: rows,
            selection: NSRange(location: 2, length: 0),
            outdent: true
        )
        XCTAssertEqual(
            decision,
            .dispatch([.outdent(id: "b")], caretAfter: 2, expectedText: "a\nb\n")
        )
    }

    func test_shift_tab_on_top_level_task_does_nothing() {
        let rows = [row("a", "a")]
        let decision = translator.indent(
            rows: rows,
            selection: NSRange(location: 0, length: 0),
            outdent: true
        )
        XCTAssertEqual(decision, .dispatch([], caretAfter: 0, expectedText: "a\n"))
    }

    func test_tab_on_first_task_does_nothing() {
        let rows = [row("a", "a")]
        let decision = translator.indent(
            rows: rows,
            selection: NSRange(location: 0, length: 0),
            outdent: false
        )
        XCTAssertEqual(decision, .dispatch([], caretAfter: 0, expectedText: "a\n"))
    }

    func test_command_enter_toggles_done() {
        let rows = [row("a", "a"), row("b", "b")]
        let decision = translator.toggleDone(rows: rows, selection: NSRange(location: 0, length: 0))
        XCTAssertEqual(
            decision,
            .dispatch([.toggle(id: "a")], caretAfter: 0, expectedText: "a\nb\n")
        )
    }

    // MARK: - Local edits

    func test_typing_inside_one_title_stays_local() {
        let rows = [row("a", "hello"), row("b", "world")]
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(1, 0, "X"), caret: 1),
            .allowLocal(taskId: "A")
        )
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(5, 0, "X"), caret: 5),
            .allowLocal(taskId: "A")
        )
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(7, 1, "X"), caret: 7),
            .allowLocal(taskId: "B")
        )
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(7, 1, ""), caret: 7),
            .allowLocal(taskId: "B")
        )
    }

    func test_replacing_selection_inside_one_title_stays_local() {
        let rows = [row("a", "hello")]
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(1, 3, "y"), caret: 1),
            .allowLocal(taskId: "A")
        )
    }

    func test_empty_edit_is_a_noop() {
        let rows = [row("a", "hello")]
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(2, 0, ""), caret: 2),
            .dispatch([], caretAfter: 2, expectedText: "hello\n")
        )
    }

    // MARK: - Empty column / placeholder

    func test_empty_backlog_typing_creates_first_task() {
        let decision = translator.translate(rows: [], edit: edit(0, 0, "abc"), caret: 0)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.create(column: .backlog, after: nil, parent: nil, title: "abc")],
                caretAfter: 3,
                expectedText: "abc\n"
            )
        )
    }

    func test_empty_backlog_enter_does_nothing() {
        XCTAssertEqual(
            translator.translate(rows: [], edit: edit(0, 0, "\n"), caret: 0),
            .dispatch([], caretAfter: 0, expectedText: "")
        )
    }

    func test_empty_backlog_backspace_does_nothing() {
        XCTAssertEqual(
            translator.translate(rows: [], edit: edit(0, 0, ""), caret: 0),
            .dispatch([], caretAfter: 0, expectedText: "")
        )
    }

    func test_empty_backlog_multiline_creates_tasks_in_order() {
        let decision = translator.translate(rows: [], edit: edit(0, 0, "a\nb"), caret: 0)
        XCTAssertEqual(
            decision,
            .dispatch(
                [
                    .create(column: .backlog, after: nil, parent: nil, title: "a"),
                    .create(column: .backlog, after: nil, parent: nil, title: "b"),
                ],
                caretAfter: 3,
                expectedText: "a\nb\n"
            )
        )
    }

    func test_non_backlog_empty_typing_and_enter_create_first_task() {
        let review = EditTranslator(column: .review)
        XCTAssertEqual(
            review.translate(rows: [], edit: edit(0, 0, "abc"), caret: 0),
            .dispatch(
                [.create(column: .review, after: nil, parent: nil, title: "abc")],
                caretAfter: 3,
                expectedText: "abc"
            )
        )
        XCTAssertEqual(
            review.translate(rows: [], edit: edit(0, 0, "\n"), caret: 0),
            .dispatch(
                [.create(column: .review, after: nil, parent: nil, title: "")],
                caretAfter: 0,
                expectedText: ""
            )
        )
    }

    func test_non_backlog_has_no_placeholder_line() {
        let review = EditTranslator(column: .review)
        let rows = [row("a", "A")]
        XCTAssertEqual(
            review.translate(rows: rows, edit: edit(1, 0, "x"), caret: 1),
            .allowLocal(taskId: "A")
        )
        XCTAssertEqual(
            review.translate(rows: rows, edit: edit(1, 0, "\n"), caret: 1),
            .dispatch(
                [.create(column: .review, after: "a", parent: nil, title: "")],
                caretAfter: 2,
                expectedText: "A\n"
            )
        )
    }

    // MARK: - Rule 3: Backlog placeholder with existing tasks

    func test_placeholder_typing_appends_after_last_top_level() {
        let rows = [row("a", "A"), row("b", "B")]
        // "A\nB\n": the placeholder starts at offset 4.
        let decision = translator.translate(rows: rows, edit: edit(4, 0, "new"), caret: 4)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.create(column: .backlog, after: "b", parent: nil, title: "new")],
                caretAfter: 7,
                expectedText: "A\nB\nnew\n"
            )
        )
    }

    func test_placeholder_typing_appends_after_last_top_level_subtree() {
        let rows = [
            row("a", "A"),
            row("a1", "A1", depth: 1, parent: "a"),
            row("b", "B"),
            row("b1", "B1", depth: 1, parent: "b"),
        ]
        // "A\nA1\nB\nB1\n": the placeholder starts at offset 10.
        let decision = translator.translate(rows: rows, edit: edit(10, 0, "new"), caret: 10)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.create(column: .backlog, after: "b", parent: nil, title: "new")],
                caretAfter: 13,
                expectedText: "A\nA1\nB\nB1\nnew\n"
            )
        )
    }

    func test_placeholder_enter_does_nothing() {
        let rows = [row("a", "A")]
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(2, 0, "\n"), caret: 2),
            .dispatch([], caretAfter: 2, expectedText: "A\n")
        )
    }

    func test_placeholder_backspace_does_nothing() {
        let rows = [row("a", "A")]
        // Backspace at the start of the placeholder deletes the preceding
        // newline; the translator rejects it.
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(1, 1, ""), caret: 2),
            .dispatch([], caretAfter: 2, expectedText: "A\n")
        )
    }

    func test_placeholder_multiline_inserts_in_order() {
        let rows = [row("a", "A")]
        let decision = translator.translate(rows: rows, edit: edit(2, 0, "x\ny"), caret: 2)
        XCTAssertEqual(
            decision,
            .dispatch(
                [
                    .create(column: .backlog, after: "a", parent: nil, title: "y"),
                    .create(column: .backlog, after: "a", parent: nil, title: "x"),
                ],
                caretAfter: 5,
                expectedText: "A\nx\ny\n"
            )
        )
    }

    func test_structural_commands_ignore_placeholder() {
        let rows = [row("a", "A")]
        XCTAssertEqual(
            translator.toggleDone(rows: rows, selection: NSRange(location: 2, length: 0)),
            .dispatch([], caretAfter: 2, expectedText: "A\n")
        )
        XCTAssertEqual(
            translator.indent(
                rows: rows,
                selection: NSRange(location: 2, length: 0),
                outdent: false
            ),
            .dispatch([], caretAfter: 2, expectedText: "A\n")
        )
    }

    // MARK: - Rule 4: Enter in a task with subtasks

    func test_enter_mid_task_with_subtasks_creates_first_subtask() {
        let rows = [row("a", "hello"), row("s", "sub", depth: 1, parent: "a")]
        let decision = translator.translate(rows: rows, edit: edit(2, 0, "\n"), caret: 2)
        XCTAssertEqual(
            decision,
            .dispatch(
                [
                    .rename(id: "a", title: "he"),
                    .create(column: .backlog, after: nil, parent: "a", title: "llo"),
                ],
                caretAfter: 3,
                expectedText: "he\nllo\nsub\n"
            )
        )
    }

    func test_enter_at_end_of_task_with_subtasks_creates_empty_first_subtask() {
        let rows = [row("a", "hello"), row("s", "sub", depth: 1, parent: "a")]
        let decision = translator.translate(rows: rows, edit: edit(5, 0, "\n"), caret: 5)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.create(column: .backlog, after: nil, parent: "a", title: "")],
                caretAfter: 6,
                expectedText: "hello\n\nsub\n"
            )
        )
    }

    func test_enter_in_subtask_with_its_own_subtasks() {
        let rows = [
            row("p", "P"),
            row("a", "hello", depth: 1, parent: "p"),
            row("a1", "x", depth: 2, parent: "a"),
        ]
        let decision = translator.translate(rows: rows, edit: edit(4, 0, "\n"), caret: 4)
        XCTAssertEqual(
            decision,
            .dispatch(
                [
                    .rename(id: "a", title: "he"),
                    .create(column: .backlog, after: nil, parent: "a", title: "llo"),
                ],
                caretAfter: 5,
                expectedText: "P\nhe\nllo\nx\n"
            )
        )
    }

    func test_multiline_insert_into_task_with_subtasks() {
        let rows = [row("a", "hello"), row("s", "sub", depth: 1, parent: "a")]
        let decision = translator.translate(rows: rows, edit: edit(2, 0, "x\ny\nz"), caret: 2)
        XCTAssertEqual(
            decision,
            .dispatch(
                [
                    .rename(id: "a", title: "hex"),
                    .create(column: .backlog, after: nil, parent: "a", title: "zllo"),
                    .create(column: .backlog, after: nil, parent: "a", title: "y"),
                ],
                caretAfter: 7,
                expectedText: "hex\ny\nzllo\nsub\n"
            )
        )
    }

    // MARK: - Rule 5: structural commands on a multi-task selection

    func test_tab_multi_selection_skips_first_immovable_task() {
        let rows = [row("a", "A"), row("b", "B"), row("c", "C")]
        let decision = translator.indent(
            rows: rows,
            selection: NSRange(location: 0, length: 5),
            outdent: false
        )
        XCTAssertEqual(
            decision,
            .dispatch(
                [.indent(id: "b"), .indent(id: "c")],
                caretAfter: 0,
                expectedText: "A\nB\nC\n"
            )
        )
    }

    func test_shift_tab_multi_selection_skips_top_level_task() {
        let rows = [
            row("a", "A"),
            row("s1", "S1", depth: 1, parent: "a"),
            row("s2", "S2", depth: 1, parent: "a"),
        ]
        let decision = translator.indent(
            rows: rows,
            selection: NSRange(location: 0, length: 7),
            outdent: true
        )
        XCTAssertEqual(
            decision,
            .dispatch(
                [.outdent(id: "s1"), .outdent(id: "s2")],
                caretAfter: 0,
                expectedText: "A\nS1\nS2\n"
            )
        )
    }

    func test_command_enter_multi_selection_toggles_each_task() {
        let rows = [row("a", "A"), row("b", "B"), row("c", "C")]
        let decision = translator.toggleDone(
            rows: rows,
            selection: NSRange(location: 0, length: 5)
        )
        XCTAssertEqual(
            decision,
            .dispatch(
                [.toggle(id: "a"), .toggle(id: "b"), .toggle(id: "c")],
                caretAfter: 0,
                expectedText: "A\nB\nC\n"
            )
        )
    }

    func test_selection_mid_to_mid_touches_all_three_tasks() {
        let rows = [row("a", "AA"), row("b", "BB"), row("c", "CC")]
        // "AA\nBB\nCC": selection from 1 to 7 touches A, B and C.
        let decision = translator.toggleDone(
            rows: rows,
            selection: NSRange(location: 1, length: 6)
        )
        XCTAssertEqual(
            decision,
            .dispatch(
                [.toggle(id: "a"), .toggle(id: "b"), .toggle(id: "c")],
                caretAfter: 1,
                expectedText: "AA\nBB\nCC\n"
            )
        )
    }

    // MARK: - §5: keyboard selection (Shift+↑/↓ extends, ⌘A selects all,
    // ⌫ deletes the selection — the translator sees the resulting deletion)

    func test_shift_down_selection_backspace_joins_and_deletes() {
        // Shift+↓ from mid-«AA» to the end of «BB»: range 1..<5 of
        // "AA\nBB\nCC\n"; ⌫ joins the remainder into A and deletes B.
        let rows = [row("a", "AA"), row("b", "BB"), row("c", "CC")]
        let decision = translator.translate(rows: rows, edit: edit(1, 4, ""), caret: 1)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.rename(id: "a", title: "A"), .delete(ids: ["b"])],
                caretAfter: 1,
                expectedText: "A\nCC\n"
            )
        )
        assertDispatchSafe(decision)
    }

    func test_shift_up_selection_backspace_joins_and_deletes() {
        // Shift+↑ from the start of «CC» back into «BB»: range 4..<6;
        // ⌫ merges the selected tail of B with the untouched C.
        let rows = [row("a", "AA"), row("b", "BB"), row("c", "CC")]
        let decision = translator.translate(rows: rows, edit: edit(4, 2, ""), caret: 4)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.rename(id: "b", title: "BCC"), .delete(ids: ["c"])],
                caretAfter: 4,
                expectedText: "AA\nBCC\n"
            )
        )
        assertDispatchSafe(decision)
    }

    func test_select_all_backspace_deletes_every_task() {
        // ⌘A selects the whole column text including the virtual placeholder
        // newline: "AA\nBB\nCC\n" is 9 units. ⌫ must leave an empty column,
        // not keep the first task's title.
        let rows = [row("a", "AA"), row("b", "BB"), row("c", "CC")]
        let decision = translator.translate(rows: rows, edit: edit(0, 9, ""), caret: 0)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.delete(ids: ["a", "b", "c"])],
                caretAfter: 0,
                expectedText: ""
            )
        )
        assertDispatchSafe(decision)
    }

    func test_select_all_backspace_deletes_the_only_task() {
        let rows = [row("a", "AA")]
        let decision = translator.translate(rows: rows, edit: edit(0, 3, ""), caret: 0)
        XCTAssertEqual(
            decision,
            .dispatch([.delete(ids: ["a"])], caretAfter: 0, expectedText: "")
        )
        assertDispatchSafe(decision)
    }

    /// Undo of the ⌘A deletion is one step and restores every task with its
    /// TaskId — the Rust test `move_across…` covers moves; here the
    /// command list shape is what matters (one `Delete`, no renames).
    func test_select_all_backspace_is_one_delete_without_renames() {
        let rows = [row("a", "AA"), row("b", "BB"), row("c", "CC")]
        guard case let .dispatch(commands, _, _) =
            translator.translate(rows: rows, edit: edit(0, 9, ""), caret: 0)
        else {
            XCTFail("expected a dispatch decision")
            return
        }
        XCTAssertEqual(commands.count, 1, "one Delete command — one undo step")
        assertBatchSafe(commands)
    }

    // MARK: - §3b: «Переместить в» through the task menu

    func test_move_tasks_sends_one_move_command() {
        let rows = [row("a", "AA"), row("b", "BB"), row("c", "CC")]
        // Caret inside «BB» (paragraph 1): one task moves, one command.
        let decision = translator.moveTasks(rows: rows, selection: NSRange(location: 3, length: 0), to: .review)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.move(ids: ["b"], to: .review, after: nil)],
                caretAfter: 3,
                expectedText: "AA\nCC\n"
            )
        )
        if case let .dispatch(commands, _, _) = decision {
            assertBatchSafe(commands)
        }
    }

    func test_move_tasks_of_subtask_excludes_its_root_from_expected_text() {
        // Rust normalizes a subtask move to its top-level task (owner
        // 2026-12-12), so the expected text mirrors the whole root leaving.
        let rows = [
            row("a", "AA"),
            row("s1", "S1", depth: 1, parent: "a"),
            row("b", "BB"),
        ]
        let decision = translator.moveTasks(rows: rows, selection: NSRange(location: 3, length: 0), to: .done)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.move(ids: ["s1"], to: .done, after: nil)],
                caretAfter: 3,
                expectedText: "BB\n"
            )
        )
    }

    func test_move_tasks_multi_selection_moves_every_touched_task() {
        let rows = [row("a", "AA"), row("b", "BB"), row("c", "CC")]
        // The same touching rule as toggleDone: 1..<7 touches all three.
        let decision = translator.moveTasks(rows: rows, selection: NSRange(location: 1, length: 6), to: .inProgress)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.move(ids: ["a", "b", "c"], to: .inProgress, after: nil)],
                caretAfter: 1,
                expectedText: ""
            )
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
            translator.translate(rows: rows, edit: edit(8, 0, "p"), caret: 8),
            translator.indent(rows: rows, selection: NSRange(location: 0, length: 8), outdent: false),
            translator.indent(rows: rows, selection: NSRange(location: 0, length: 8), outdent: true),
            translator.toggleDone(rows: rows, selection: NSRange(location: 0, length: 8)),
        ]
        for decision in decisions {
            assertDispatchSafe(decision)
        }
    }
}
