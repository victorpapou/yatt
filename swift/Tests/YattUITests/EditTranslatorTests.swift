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
        TaskRow(id: id, taskId: id.uppercased(), title: title, done: done, depth: depth, parent: parent, images: [])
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
            case .create, .rename, .toggle, .delete, .indent, .outdent, .move, .place:
                break
            case .addImage, .removeImage, .moveBlock, .setDone, .setPageContent,
                .batch, .setAutoMoveDone, .setWorkingColumn, .setTimerSettings,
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
        // "\nhello\nworld": the placeholder owns offset 0, caret mid-«hello».
        let decision = translator.translate(rows: rows, edit: edit(3, 0, "\n"), caret: 3)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: "he"),
                .create(column: .backlog, after: "a", parent: nil, title: "llo"),
            ],
            caretAfter: 4, // start of the new task
            expectedText: "\nhe\nllo\nworld"
        )
        XCTAssertEqual(decision, expected)
        assertDispatchSafe(decision)
    }

    func test_enter_at_end_creates_empty_task() {
        let rows = [row("a", "hello")]
        let decision = translator.translate(rows: rows, edit: edit(6, 0, "\n"), caret: 6)
        let expected: Decision = .dispatch(
            [.create(column: .backlog, after: "a", parent: nil, title: "")],
            caretAfter: 7,
            expectedText: "\nhello\n"
        )
        XCTAssertEqual(decision, expected)
    }

    func test_enter_at_start_moves_text_to_new_task() {
        let rows = [row("a", "hello")]
        // Enter at the start of the first row (offset 1; 0 is the placeholder).
        let decision = translator.translate(rows: rows, edit: edit(1, 0, "\n"), caret: 1)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: ""),
                .create(column: .backlog, after: "a", parent: nil, title: "hello"),
            ],
            caretAfter: 2,
            expectedText: "\n\nhello"
        )
        XCTAssertEqual(decision, expected)
    }

    func test_enter_in_subtask_creates_sibling_subtask() {
        let rows = [row("p", "parent"), row("s", "sub", depth: 1, parent: "p")]
        // "\nparent\nsub", caret after the first letter of "sub".
        let decision = translator.translate(rows: rows, edit: edit(9, 0, "\n"), caret: 9)
        let expected: Decision = .dispatch(
            [
                .rename(id: "s", title: "s"),
                .create(column: .backlog, after: "s", parent: "p", title: "ub"),
            ],
            caretAfter: 10,
            expectedText: "\nparent\ns\nub"
        )
        XCTAssertEqual(decision, expected)
    }

    // MARK: - Table: Backspace

    func test_backspace_at_start_of_second_task_joins_and_deletes() {
        let rows = [row("a", "a"), row("b", "b")]
        // "\na\nb": deletes the newline at offset 2.
        let decision = translator.translate(rows: rows, edit: edit(2, 1, ""), caret: 3)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: "ab"),
                .delete(ids: ["b"]),
            ],
            caretAfter: 2, // seam
            expectedText: "\nab"
        )
        XCTAssertEqual(decision, expected)
        assertDispatchSafe(decision)
    }

    func test_backspace_in_empty_task_deletes_it() {
        let rows = [row("a", "a"), row("b", "")]
        let decision = translator.translate(rows: rows, edit: edit(2, 1, ""), caret: 3)
        let expected: Decision = .dispatch(
            [.delete(ids: ["b"])],
            caretAfter: 2,
            expectedText: "\na"
        )
        XCTAssertEqual(decision, expected)
    }

    func test_backspace_at_start_of_first_task_does_nothing() {
        let rows = [row("a", "a"), row("b", "b")]
        // Backspace with nothing to delete at the start of the first row.
        let decision = translator.translate(rows: rows, edit: edit(1, 0, ""), caret: 1)
        XCTAssertEqual(
            decision,
            .dispatch([], caretAfter: 1, expectedText: "\na\nb")
        )
    }

    // MARK: - Table: deleting a selection

    func test_delete_selection_mid_a_to_mid_c() {
        let rows = [row("a", "aa"), row("b", "bb"), row("c", "cc")]
        // "\naa\nbb\ncc": from offset 2 (mid A) to offset 8 (mid C).
        let decision = translator.translate(rows: rows, edit: edit(2, 6, ""), caret: 2)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: "ac"),
                .delete(ids: ["b"]),
                .delete(ids: ["c"]),
            ],
            caretAfter: 2,
            expectedText: "\nac"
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
        // "\naa\nbb\nbb1\ncc": mid A (2) to mid C (12).
        let decision = translator.translate(rows: rows, edit: edit(2, 10, ""), caret: 2)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: "ac"),
                .delete(ids: ["b"]),
                .delete(ids: ["b1"]),
                .delete(ids: ["c"]),
            ],
            caretAfter: 2,
            expectedText: "\nac"
        )
        XCTAssertEqual(decision, expected)
    }

    func test_delete_whole_column_keeps_first_task_empty() {
        let rows = [row("a", "a"), row("b", "b"), row("c", "c")]
        // "\na\nb\nc": the selection covers every row but not the
        // placeholder's leading newline.
        let decision = translator.translate(rows: rows, edit: edit(1, 5, ""), caret: 1)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: ""),
                .delete(ids: ["b"]),
                .delete(ids: ["c"]),
            ],
            caretAfter: 1,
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
        // "\np\nsub\nq": from offset 5 (inside "sub") to offset 8 (end of q).
        let decision = translator.translate(rows: rows, edit: edit(5, 3, ""), caret: 5)
        let expected: Decision = .dispatch(
            [
                .rename(id: "s", title: "su"),
                .delete(ids: ["q"]),
            ],
            caretAfter: 5,
            expectedText: "\np\nsu"
        )
        XCTAssertEqual(decision, expected)
    }

    func test_selection_ending_inside_subtask() {
        let rows = [
            row("p", "p"),
            row("s", "sub", depth: 1, parent: "p"),
        ]
        // "\np\nsub": from offset 2 (end of p) into "sub" after its first letter.
        let decision = translator.translate(rows: rows, edit: edit(2, 2, ""), caret: 2)
        let expected: Decision = .dispatch(
            [
                .rename(id: "p", title: "pub"),
                .delete(ids: ["s"]),
            ],
            caretAfter: 2,
            expectedText: "\npub"
        )
        XCTAssertEqual(decision, expected)
    }

    // MARK: - Table: multiline insert

    func test_multiline_insert_splits_into_one_batch() {
        let rows = [row("a", "hello")]
        let decision = translator.translate(rows: rows, edit: edit(3, 0, "x\ny\nz"), caret: 3)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: "hex"),
                // Reverse creation keeps the final order A, y, zllo.
                .create(column: .backlog, after: "a", parent: nil, title: "zllo"),
                .create(column: .backlog, after: "a", parent: nil, title: "y"),
            ],
            caretAfter: 8,
            expectedText: "\nhex\ny\nzllo"
        )
        XCTAssertEqual(decision, expected)
        assertDispatchSafe(decision)
    }

    func test_multiline_insert_preserves_empty_lines() {
        let rows = [row("a", "hello")]
        let decision = translator.translate(rows: rows, edit: edit(3, 0, "a\n\nb"), caret: 3)
        let expected: Decision = .dispatch(
            [
                .rename(id: "a", title: "hea"),
                .create(column: .backlog, after: "a", parent: nil, title: "bllo"),
                .create(column: .backlog, after: "a", parent: nil, title: ""),
            ],
            caretAfter: 7,
            expectedText: "\nhea\n\nbllo"
        )
        XCTAssertEqual(decision, expected)
    }

    // MARK: - Table: Tab / Shift+Tab / ⌘⏎

    func test_tab_indents_current_task() {
        let rows = [row("a", "a"), row("b", "b")]
        let decision = translator.indent(
            rows: rows,
            selection: NSRange(location: 3, length: 0),
            outdent: false
        )
        XCTAssertEqual(
            decision,
            .dispatch([.indent(id: "b")], caretAfter: 3, expectedText: "\na\nb")
        )
    }

    func test_shift_tab_outdents_subtask() {
        let rows = [row("a", "a"), row("b", "b", depth: 1, parent: "a")]
        let decision = translator.indent(
            rows: rows,
            selection: NSRange(location: 3, length: 0),
            outdent: true
        )
        XCTAssertEqual(
            decision,
            .dispatch([.outdent(id: "b")], caretAfter: 3, expectedText: "\na\nb")
        )
    }

    func test_shift_tab_on_top_level_task_does_nothing() {
        let rows = [row("a", "a")]
        let decision = translator.indent(
            rows: rows,
            selection: NSRange(location: 1, length: 0),
            outdent: true
        )
        XCTAssertEqual(decision, .dispatch([], caretAfter: 1, expectedText: "\na"))
    }

    func test_tab_on_first_task_does_nothing() {
        let rows = [row("a", "a")]
        let decision = translator.indent(
            rows: rows,
            selection: NSRange(location: 1, length: 0),
            outdent: false
        )
        XCTAssertEqual(decision, .dispatch([], caretAfter: 1, expectedText: "\na"))
    }

    func test_command_enter_toggles_done() {
        let rows = [row("a", "a"), row("b", "b")]
        let decision = translator.toggleDone(rows: rows, selection: NSRange(location: 1, length: 0))
        XCTAssertEqual(
            decision,
            .dispatch([.toggle(id: "a")], caretAfter: 1, expectedText: "\na\nb")
        )
    }

    // MARK: - Local edits

    func test_typing_inside_one_title_stays_local() {
        let rows = [row("a", "hello"), row("b", "world")]
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(2, 0, "X"), caret: 2),
            .allowLocal(taskId: "A")
        )
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(6, 0, "X"), caret: 6),
            .allowLocal(taskId: "A")
        )
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(8, 1, "X"), caret: 8),
            .allowLocal(taskId: "B")
        )
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(8, 1, ""), caret: 8),
            .allowLocal(taskId: "B")
        )
    }

    func test_replacing_selection_inside_one_title_stays_local() {
        let rows = [row("a", "hello")]
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(2, 3, "y"), caret: 2),
            .allowLocal(taskId: "A")
        )
    }

    func test_empty_edit_is_a_noop() {
        let rows = [row("a", "hello")]
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(3, 0, ""), caret: 3),
            .dispatch([], caretAfter: 3, expectedText: "\nhello")
        )
    }

    // MARK: - Empty column / placeholder

    func test_empty_backlog_typing_creates_first_task() {
        let decision = translator.translate(rows: [], edit: edit(0, 0, "abc"), caret: 0)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.create(column: .backlog, after: nil, parent: nil, title: "abc")],
                caretAfter: 4,
                expectedText: "\nabc"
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
                    // No anchor prepends: create in reverse to keep the order.
                    .create(column: .backlog, after: nil, parent: nil, title: "b"),
                    .create(column: .backlog, after: nil, parent: nil, title: "a"),
                ],
                caretAfter: 4,
                expectedText: "\na\nb"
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

    func test_placeholder_typing_creates_task_at_top() {
        let rows = [row("a", "A"), row("b", "B")]
        // The placeholder is offset 0; the created task lands right below it.
        let decision = translator.translate(rows: rows, edit: edit(0, 0, "new"), caret: 0)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.create(column: .backlog, after: nil, parent: nil, title: "new")],
                caretAfter: 4,
                expectedText: "\nnew\nA\nB"
            )
        )
    }

    func test_placeholder_typing_creates_task_at_top_above_subtrees() {
        let rows = [
            row("a", "A"),
            row("a1", "A1", depth: 1, parent: "a"),
            row("b", "B"),
            row("b1", "B1", depth: 1, parent: "b"),
        ]
        let decision = translator.translate(rows: rows, edit: edit(0, 0, "new"), caret: 0)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.create(column: .backlog, after: nil, parent: nil, title: "new")],
                caretAfter: 4,
                expectedText: "\nnew\nA\nA1\nB\nB1"
            )
        )
    }

    func test_placeholder_enter_does_nothing() {
        let rows = [row("a", "A")]
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(0, 0, "\n"), caret: 0),
            .dispatch([], caretAfter: 0, expectedText: "\nA")
        )
    }

    func test_placeholder_backspace_does_nothing() {
        let rows = [row("a", "A")]
        // Backspace at the start of the first row deletes the placeholder's
        // newline; the translator rejects it.
        XCTAssertEqual(
            translator.translate(rows: rows, edit: edit(0, 1, ""), caret: 1),
            .dispatch([], caretAfter: 0, expectedText: "\nA")
        )
    }

    func test_placeholder_multiline_inserts_in_order() {
        let rows = [row("a", "A")]
        let decision = translator.translate(rows: rows, edit: edit(0, 0, "x\ny"), caret: 0)
        XCTAssertEqual(
            decision,
            .dispatch(
                [
                    .create(column: .backlog, after: nil, parent: nil, title: "y"),
                    .create(column: .backlog, after: nil, parent: nil, title: "x"),
                ],
                caretAfter: 4,
                expectedText: "\nx\ny\nA"
            )
        )
    }

    func test_structural_commands_ignore_placeholder() {
        let rows = [row("a", "A")]
        XCTAssertEqual(
            translator.toggleDone(rows: rows, selection: NSRange(location: 0, length: 0)),
            .dispatch([], caretAfter: 0, expectedText: "\nA")
        )
        XCTAssertEqual(
            translator.indent(
                rows: rows,
                selection: NSRange(location: 0, length: 0),
                outdent: false
            ),
            .dispatch([], caretAfter: 0, expectedText: "\nA")
        )
    }

    // MARK: - Rule 4: Enter in a task with subtasks

    func test_enter_mid_task_with_subtasks_creates_first_subtask() {
        let rows = [row("a", "hello"), row("s", "sub", depth: 1, parent: "a")]
        let decision = translator.translate(rows: rows, edit: edit(3, 0, "\n"), caret: 3)
        XCTAssertEqual(
            decision,
            .dispatch(
                [
                    .rename(id: "a", title: "he"),
                    .create(column: .backlog, after: nil, parent: "a", title: "llo"),
                ],
                caretAfter: 4,
                expectedText: "\nhe\nllo\nsub"
            )
        )
    }

    func test_enter_at_end_of_task_with_subtasks_creates_empty_first_subtask() {
        let rows = [row("a", "hello"), row("s", "sub", depth: 1, parent: "a")]
        let decision = translator.translate(rows: rows, edit: edit(6, 0, "\n"), caret: 6)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.create(column: .backlog, after: nil, parent: "a", title: "")],
                caretAfter: 7,
                expectedText: "\nhello\n\nsub"
            )
        )
    }

    func test_enter_in_subtask_with_its_own_subtasks() {
        let rows = [
            row("p", "P"),
            row("a", "hello", depth: 1, parent: "p"),
            row("a1", "x", depth: 2, parent: "a"),
        ]
        let decision = translator.translate(rows: rows, edit: edit(5, 0, "\n"), caret: 5)
        XCTAssertEqual(
            decision,
            .dispatch(
                [
                    .rename(id: "a", title: "he"),
                    .create(column: .backlog, after: nil, parent: "a", title: "llo"),
                ],
                caretAfter: 6,
                expectedText: "\nP\nhe\nllo\nx"
            )
        )
    }

    func test_multiline_insert_into_task_with_subtasks() {
        let rows = [row("a", "hello"), row("s", "sub", depth: 1, parent: "a")]
        let decision = translator.translate(rows: rows, edit: edit(3, 0, "x\ny\nz"), caret: 3)
        XCTAssertEqual(
            decision,
            .dispatch(
                [
                    .rename(id: "a", title: "hex"),
                    .create(column: .backlog, after: nil, parent: "a", title: "zllo"),
                    .create(column: .backlog, after: nil, parent: "a", title: "y"),
                ],
                caretAfter: 8,
                expectedText: "\nhex\ny\nzllo\nsub"
            )
        )
    }

    // MARK: - Rule 5: structural commands on a multi-task selection

    func test_tab_multi_selection_skips_first_immovable_task() {
        let rows = [row("a", "A"), row("b", "B"), row("c", "C")]
        // "\nA\nB\nC": selection from the start of A to the end of B.
        let decision = translator.indent(
            rows: rows,
            selection: NSRange(location: 1, length: 5),
            outdent: false
        )
        XCTAssertEqual(
            decision,
            .dispatch(
                [.indent(id: "b"), .indent(id: "c")],
                caretAfter: 1,
                expectedText: "\nA\nB\nC"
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
            selection: NSRange(location: 1, length: 7),
            outdent: true
        )
        XCTAssertEqual(
            decision,
            .dispatch(
                [.outdent(id: "s1"), .outdent(id: "s2")],
                caretAfter: 1,
                expectedText: "\nA\nS1\nS2"
            )
        )
    }

    func test_command_enter_multi_selection_toggles_each_task() {
        let rows = [row("a", "A"), row("b", "B"), row("c", "C")]
        let decision = translator.toggleDone(
            rows: rows,
            selection: NSRange(location: 1, length: 5)
        )
        XCTAssertEqual(
            decision,
            .dispatch(
                [.toggle(id: "a"), .toggle(id: "b"), .toggle(id: "c")],
                caretAfter: 1,
                expectedText: "\nA\nB\nC"
            )
        )
    }

    func test_selection_mid_to_mid_touches_all_three_tasks() {
        let rows = [row("a", "AA"), row("b", "BB"), row("c", "CC")]
        // "\nAA\nBB\nCC": selection from 2 to 8 touches A, B and C.
        let decision = translator.toggleDone(
            rows: rows,
            selection: NSRange(location: 2, length: 6)
        )
        XCTAssertEqual(
            decision,
            .dispatch(
                [.toggle(id: "a"), .toggle(id: "b"), .toggle(id: "c")],
                caretAfter: 2,
                expectedText: "\nAA\nBB\nCC"
            )
        )
    }

    // MARK: - §5: keyboard selection (Shift+↑/↓ extends, ⌘A selects all,
    // ⌫ deletes the selection — the translator sees the resulting deletion)

    func test_shift_down_selection_backspace_joins_and_deletes() {
        // Shift+↓ from mid-«AA» to the end of «BB»: range 2..<6 of
        // "\nAA\nBB\nCC"; ⌫ joins the remainder into A and deletes B.
        let rows = [row("a", "AA"), row("b", "BB"), row("c", "CC")]
        let decision = translator.translate(rows: rows, edit: edit(2, 4, ""), caret: 2)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.rename(id: "a", title: "A"), .delete(ids: ["b"])],
                caretAfter: 2,
                expectedText: "\nA\nCC"
            )
        )
        assertDispatchSafe(decision)
    }

    func test_shift_up_selection_backspace_joins_and_deletes() {
        // Shift+↑ from the start of «CC» back into «BB»: range 5..<7;
        // ⌫ merges the selected tail of B with the untouched C.
        let rows = [row("a", "AA"), row("b", "BB"), row("c", "CC")]
        let decision = translator.translate(rows: rows, edit: edit(5, 2, ""), caret: 5)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.rename(id: "b", title: "BCC"), .delete(ids: ["c"])],
                caretAfter: 5,
                expectedText: "\nAA\nBCC"
            )
        )
        assertDispatchSafe(decision)
    }

    func test_select_all_backspace_deletes_every_task() {
        // ⌘A selects the whole column text including the virtual placeholder
        // newline: "\nAA\nBB\nCC" is 9 units. ⌫ must leave an empty column,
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
        // Caret inside «BB» (paragraph 2): one task moves, one command.
        let decision = translator.moveTasks(rows: rows, selection: NSRange(location: 4, length: 0), to: .review)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.move(ids: ["b"], to: .review, after: nil)],
                caretAfter: 4,
                expectedText: "\nAA\nCC"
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
        let decision = translator.moveTasks(rows: rows, selection: NSRange(location: 4, length: 0), to: .done)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.move(ids: ["s1"], to: .done, after: nil)],
                caretAfter: 4,
                expectedText: "\nBB"
            )
        )
    }

    func test_move_tasks_multi_selection_moves_every_touched_task() {
        let rows = [row("a", "AA"), row("b", "BB"), row("c", "CC")]
        // The same touching rule as toggleDone: 2..<8 touches all three.
        let decision = translator.moveTasks(rows: rows, selection: NSRange(location: 2, length: 6), to: .inProgress)
        XCTAssertEqual(
            decision,
            .dispatch(
                [.move(ids: ["a", "b", "c"], to: .inProgress, after: nil)],
                caretAfter: 2,
                expectedText: ""
            )
        )
    }

    // MARK: - Batch safety

    func test_every_decision_only_dispatches_batch_safe_commands() {
        let rows = [row("a", "aa"), row("b", "bb"), row("c", "cc")]
        let decisions: [Decision] = [
            translator.translate(rows: rows, edit: edit(2, 0, "x"), caret: 2),
            translator.translate(rows: rows, edit: edit(2, 0, "\n"), caret: 2),
            translator.translate(rows: rows, edit: edit(3, 1, ""), caret: 3),
            translator.translate(rows: rows, edit: edit(0, 9, ""), caret: 0),
            translator.translate(rows: rows, edit: edit(2, 0, "x\ny"), caret: 2),
            translator.translate(rows: rows, edit: edit(9, 0, "p"), caret: 9),
            translator.indent(rows: rows, selection: NSRange(location: 0, length: 9), outdent: false),
            translator.indent(rows: rows, selection: NSRange(location: 0, length: 9), outdent: true),
            translator.toggleDone(rows: rows, selection: NSRange(location: 0, length: 9)),
        ]
        for decision in decisions {
            assertDispatchSafe(decision)
        }
    }
}
