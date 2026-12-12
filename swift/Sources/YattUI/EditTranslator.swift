import Foundation
import YattFFIBindings

/// A proposed text change in a column editor: replace `range` (UTF-16 offsets
/// in the column text) with `replacement`.
public struct Edit: Equatable, Sendable {
    public var range: NSRange
    public var replacement: String

    public init(range: NSRange, replacement: String) {
        self.range = range
        self.replacement = replacement
    }
}

/// What the editor should do with a proposed edit.
public enum Decision: Equatable, Sendable {
    /// The edit stays inside one task's title. Let AppKit apply it locally and
    /// schedule a debounced `Rename` for the returned task id (owner rule,
    /// 2026-12-12: long-lived references are TaskId-based; the view resolves
    /// the fresh `SectionId` right before the command is dispatched).
    case allowLocal(taskId: String)
    /// Reject the local edit and dispatch these commands. The caller wraps a
    /// multi-command list in `Command.batch` so it is one undo step.
    /// `caretAfter` is a UTF-16 offset into the rebuilt column text.
    /// `expectedText` is the full column text (including the Backlog
    /// placeholder line) the commands should produce; Debug builds compare it
    /// against the text rebuilt from the resulting snapshot.
    case dispatch([Command], caretAfter: Int, expectedText: String)
}

/// What one editor shows: a whole column, or one task's page (the task's
/// title as the first line, its subtasks below).
public enum EditScope: Equatable, Sendable {
    case column(ColumnId)
    case task(rootId: String, column: ColumnId)
}

/// Maps raw text edits in one column (or task page) to Rust commands.
///
/// Pure Swift: no AppKit, no text view. The column text is the rows' titles in
/// snapshot order joined by `"\n"`. In `.backlog` a virtual empty first line
/// (the «Type new task...» placeholder) always precedes the rows, even when
/// the column has tasks; it is not part of `rows`, the translator adds it.
/// Every dispatched command is one that Rust accepts inside `Command::batch`
/// (`Create`, `Rename`, `Toggle`, `Delete`, `Indent`, `Outdent`, `Move`).
public struct EditTranslator: Sendable {
    /// Column these edits belong to; needed for `Create`.
    public let column: ColumnId
    /// The column's one UI rule besides title and icon.
    private let showsPlaceholder: Bool

    /// The page's task in `.task` scope: the first row, which the editor can
    /// retitle but never delete or move out from under.
    private let rootId: String?

    public init(column: ColumnId) {
        self.init(scope: .column(column))
    }

    public init(scope: EditScope) {
        switch scope {
        case let .column(column):
            self.column = column
            self.showsPlaceholder = column.presentation.showsPlaceholder
            self.rootId = nil
        case let .task(rootId, column):
            self.column = column
            self.showsPlaceholder = false
            self.rootId = rootId
        }
    }

    /// The one entry point for text edits: typing, pasting, Enter (a `"\n"`),
    /// Backspace (the pre-expanded one-character deletion), and deleting a
    /// selection all arrive here.
    public func translate(rows: [TaskRow], edit: Edit, caret: Int) -> Decision {
        let replacement = edit.replacement
        let lines = makeLines(rows)

        if rows.isEmpty {
            if showsPlaceholder {
                return placeholderDecision(
                    rows: rows,
                    placeholder: lines[0],
                    edit: edit,
                    caret: caret
                )
            }
            return emptyColumnDecision(replacement: replacement)
        }

        let total = lines[lines.count - 1].end
        let start = clamp(edit.range.location, to: total)
        let end = clamp(edit.range.location + edit.range.length, to: total)

        // A pure no-op change.
        if start == end && replacement.isEmpty {
            return .dispatch(
                [],
                caretAfter: clamp(caret, to: total),
                expectedText: render(rows)
            )
        }

        // ⌘A + ⌫ (or any selection covering the whole column): delete every
        // task at once — §5, «⌫ удаляет выделенные»; the empty Backlog shows
        // its placeholder again. Without this the first task would survive
        // with its title intact.
        if edit.range.location == 0, end >= total {
            // A task page keeps its task: only the subtasks go.
            if let rootId, replacement.isEmpty, let root = rows.first, root.id == rootId {
                let rest = rows.dropFirst().map(\.id)
                return .dispatch(
                    rest.isEmpty ? [] : [.delete(ids: Array(rest))],
                    caretAfter: root.title.utf16.count,
                    expectedText: render(titles: [root.title])
                )
            }
            if rootId == nil {
            return .dispatch(
                [.delete(ids: rows.map(\.id))],
                caretAfter: 0,
                expectedText: render(titles: [])
            )
            }
        }

        if let placeholderIndex = lines.firstIndex(where: { $0.row == nil }) {
            let placeholder = lines[placeholderIndex]
            if touchesPlaceholder(start: start, placeholder: placeholder) {
                return placeholderDecision(
                    rows: rows,
                    placeholder: placeholder,
                    edit: edit,
                    caret: caret
                )
            }
        }

        let startLocation = locate(start, in: lines)
        let endLocation = locate(end, in: lines)
        guard let startRowIndex = lines[startLocation.index].rowIndex,
              let startRow = lines[startLocation.index].row
        else {
            return .dispatch([], caretAfter: start, expectedText: render(rows))
        }
        let endLine = lines[endLocation.index]

        let left = (startRow.title as NSString).substring(to: startLocation.offset)
        let right = (endLine.row?.title as NSString?)?.substring(from: endLocation.offset) ?? ""

        if !replacement.contains("\n") {
            // Editing inside one title stays local; crossing a line terminator
            // joins the two tasks instead.
            if startLocation.index == endLocation.index && end <= lines[startLocation.index].end {
                return .allowLocal(taskId: startRow.taskId)
            }
            return joinDecision(
                rows: rows,
                startRowIndex: startRowIndex,
                endRowIndex: lines[endLocation.index].rowIndex ?? startRowIndex,
                startLine: lines[startLocation.index],
                left: left,
                right: right,
                replacement: replacement
            )
        }

        return splitDecision(
            rows: rows,
            startRowIndex: startRowIndex,
            endRowIndex: lines[endLocation.index].rowIndex ?? startRowIndex,
            startLine: lines[startLocation.index],
            left: left,
            right: right,
            replacement: replacement
        )
    }

    /// Tab / Shift+Tab. Every task the selection touches is moved top to
    /// bottom; tasks that cannot move are skipped. Titles are unchanged, so
    /// the caret offset stays valid.
    public func indent(rows: [TaskRow], selection: NSRange, outdent: Bool) -> Decision {
        let lines = makeLines(rows)
        guard let last = lines.last else {
            return .dispatch([], caretAfter: 0, expectedText: "")
        }
        let offset = clamp(selection.location, to: last.end)
        var commands: [Command] = []
        for index in touchedRowIndices(lines: lines, selection: selection) {
            guard let row = lines[index].row else { continue }
            if row.id == rootId { continue }
            if outdent {
                // A top-level task cannot be outdented further, nor a page's
                // direct subtask.
                if row.depth > 0, row.parent != rootId || rootId == nil {
                    commands.append(.outdent(id: row.id))
                }
            } else if canIndent(index: index, lines: lines) {
                commands.append(.indent(id: row.id))
            }
        }
        return .dispatch(commands, caretAfter: offset, expectedText: render(rows))
    }

    /// ⌘⏎. Every task the selection touches is toggled top to bottom.
    public func toggleDone(rows: [TaskRow], selection: NSRange) -> Decision {
        let lines = makeLines(rows)
        guard let last = lines.last else {
            return .dispatch([], caretAfter: 0, expectedText: "")
        }
        let offset = clamp(selection.location, to: last.end)
        let commands = touchedRowIndices(lines: lines, selection: selection).compactMap {
            lines[$0].row.map { Command.toggle(id: $0.id) }
        }
        return .dispatch(commands, caretAfter: offset, expectedText: render(rows))
    }

    /// The ids of every task the selection touches, top to bottom. Menu
    /// validation and the «Переместить в» commands use the same touching rule
    /// as `toggleDone`.
    public func touchedTaskIds(rows: [TaskRow], selection: NSRange) -> [String] {
        let lines = makeLines(rows)
        return touchedRowIndices(lines: lines, selection: selection).compactMap {
            lines[$0].row?.id
        }
    }

    /// «Переместить в» — one `Move` with every task the selection touches.
    /// Rust normalizes subtask ids to their top-level tasks (owner
    /// 2026-12-12), so the expected text mirrors that: a touched subtask
    /// takes its whole root task out of this column.
    public func moveTasks(rows: [TaskRow], selection: NSRange, to target: ColumnId) -> Decision {
        let lines = makeLines(rows)
        guard let last = lines.last else {
            return .dispatch([], caretAfter: 0, expectedText: "")
        }
        let offset = clamp(selection.location, to: last.end)
        let touched = touchedTaskIds(rows: rows, selection: selection)
        guard !touched.isEmpty else {
            return .dispatch([], caretAfter: offset, expectedText: render(rows))
        }
        var rootIds = Set<String>()
        for id in touched {
            rootIds.insert(rootTaskId(of: id, in: rows))
        }
        let remaining = rows.filter { !rootIds.contains(rootTaskId(of: $0.id, in: rows)) }
        return .dispatch(
            [Command.move(ids: touched, to: target, after: nil)],
            caretAfter: offset,
            expectedText: render(titles: remaining.map(\.title))
        )
    }

    /// The top-level task id owning `id`: `id` itself when top-level, else
    /// its highest ancestor. `parent` is a `SectionId`; both live in `rows`.
    private func rootTaskId(of id: String, in rows: [TaskRow]) -> String {
        var current = id
        while let parent = rows.first(where: { $0.id == current })?.parent {
            current = parent
        }
        return current
    }

    // MARK: - Decisions

    /// Typing into an empty non-Backlog column starts its first task.
    private func emptyColumnDecision(replacement: String) -> Decision {
        guard !replacement.isEmpty else {
            return .dispatch([], caretAfter: 0, expectedText: "")
        }
        var titles = replacement.components(separatedBy: "\n")
        // A trailing newline commits the last line instead of adding an empty
        // task; a lone newline still creates one empty first task.
        if titles.count > 1, titles.last == "" {
            titles.removeLast()
        }
        if titles.isEmpty {
            titles = [""]
        }
        let commands = titles.map {
            Command.create(column: column, after: nil, parent: nil, title: $0)
        }
        return .dispatch(
            commands,
            caretAfter: titles.joined(separator: "\n").utf16.count,
            expectedText: render(titles: titles)
        )
    }

    /// The Backlog placeholder is an always-present empty first line (owner
    /// 2026-12-12, фаза 4d). Typing in it creates a new top-level task right
    /// below it — at the very top of the column; Enter and Backspace do
    /// nothing.
    private func placeholderDecision(
        rows: [TaskRow],
        placeholder: Line,
        edit: Edit,
        caret: Int
    ) -> Decision {
        let current = render(rows)
        let replacement = edit.replacement

        // A deletion against the empty placeholder, or Enter in it.
        if replacement.isEmpty || replacement.allSatisfy({ $0 == "\n" }) {
            return .dispatch(
                [],
                caretAfter: placeholder.start,
                expectedText: current
            )
        }

        var titles = replacement.components(separatedBy: "\n")
        if titles.count > 1, titles.last == "" {
            titles.removeLast()
        }
        if titles.isEmpty {
            titles = [""]
        }

        // `Create` without an anchor prepends (owner 2026-12-12, фаза 4d), so
        // every Create lands above the previously created one: the lines go
        // out in reverse to keep the pasted order.
        var commands: [Command] = []
        for title in titles.reversed() {
            commands.append(.create(column: column, after: nil, parent: nil, title: title))
        }
        let joined = titles.joined(separator: "\n")
        // The created rows sit right below the placeholder: the first row
        // starts after its newline, the caret at the end of the typed text.
        return .dispatch(
            commands,
            caretAfter: placeholder.start + 1 + joined.utf16.count,
            expectedText: render(titles: titles + rows.map(\.title))
        )
    }

    /// A deletion (or text replacement without newlines) that reaches across a
    /// line break: the start task absorbs `left + replacement + right`, and
    /// every task after it up to the end line is removed. The Backlog
    /// placeholder contributes no task of its own.
    private func joinDecision(
        rows: [TaskRow],
        startRowIndex: Int,
        endRowIndex: Int,
        startLine: Line,
        left: String,
        right: String,
        replacement: String
    ) -> Decision {
        guard let startRow = startLine.row else {
            return .dispatch([], caretAfter: startLine.start, expectedText: render(rows))
        }
        var commands: [Command] = []
        let merged = left + replacement + right
        if merged != startRow.title {
            commands.append(.rename(id: startRow.id, title: merged))
        }
        commands.append(
            contentsOf: deletions(rows: rows, startRowIndex: startRowIndex, endRowIndex: endRowIndex)
        )

        var titles = rows[..<startRowIndex].map(\.title)
        titles.append(merged)
        if endRowIndex + 1 <= rows.count {
            titles.append(contentsOf: rows[(endRowIndex + 1)...].map(\.title))
        }
        return .dispatch(
            commands,
            caretAfter: startLine.start + left.utf16.count + replacement.utf16.count,
            expectedText: render(titles: titles)
        )
    }

    /// A newline (or multiline paste) split: the start task keeps the first
    /// line. Without subtasks every following line becomes a sibling after it;
    /// with subtasks every following line becomes the task's first subtasks,
    /// in the original order.
    private func splitDecision(
        rows: [TaskRow],
        startRowIndex: Int,
        endRowIndex: Int,
        startLine: Line,
        left: String,
        right: String,
        replacement: String
    ) -> Decision {
        guard let startRow = startLine.row else {
            return .dispatch([], caretAfter: startLine.start, expectedText: render(rows))
        }
        let parts = replacement.components(separatedBy: "\n")
        var commands: [Command] = []

        let firstTitle = left + parts[0]
        if firstTitle != startRow.title {
            commands.append(.rename(id: startRow.id, title: firstTitle))
        }
        commands.append(
            contentsOf: deletions(rows: rows, startRowIndex: startRowIndex, endRowIndex: endRowIndex)
        )

        // The last new line absorbs the text that followed the selection.
        var bodies: [String] = []
        for index in 1..<parts.count {
            bodies.append(index == parts.count - 1 ? parts[index] + right : parts[index])
        }

        let hasSubtasks = rows.contains { $0.parent == startRow.id }
        // A parentless `Create` with `parent` set becomes the first subtask;
        // otherwise create after the anchor, which lands after its subtree.
        // Reverse creation keeps the pasted line order: each new task is
        // inserted right after the same anchor (or at the top of the subtasks).
        // A page's title never gets siblings: Enter there adds a subtask.
        let adoptsNewLines = hasSubtasks || startRow.id == rootId
        let createAfter: String? = adoptsNewLines ? nil : startRow.id
        let createParent: String? = adoptsNewLines ? startRow.id : startRow.parent
        for body in bodies.reversed() {
            commands.append(
                .create(column: column, after: createAfter, parent: createParent, title: body)
            )
        }

        // New tasks always land immediately after the start task in text
        // order: before its existing subtasks when it has them, before the
        // next sibling when it does not.
        var titles = rows[..<startRowIndex].map(\.title)
        titles.append(firstTitle)
        titles.append(contentsOf: bodies)
        if endRowIndex + 1 <= rows.count {
            titles.append(contentsOf: rows[(endRowIndex + 1)...].map(\.title))
        }

        return .dispatch(
            commands,
            caretAfter: splitCaret(
                startLine: startLine,
                firstTitle: firstTitle,
                bodies: bodies,
                lastPart: parts[parts.count - 1]
            ),
            expectedText: render(titles: titles)
        )
    }

    /// One `Delete` per removed real row, in document order. The indexes are
    /// row indexes; the start row itself is kept (it absorbs the edit).
    private func deletions(
        rows: [TaskRow], startRowIndex: Int, endRowIndex: Int
    ) -> [Command] {
        guard endRowIndex > startRowIndex else { return [] }
        return rows[(startRowIndex + 1)...endRowIndex].map { .delete(ids: [$0.id]) }
    }

    private func splitCaret(
        startLine: Line,
        firstTitle: String,
        bodies: [String],
        lastPart: String
    ) -> Int {
        // Start of the first new task.
        var offset = startLine.start + firstTitle.utf16.count + 1
        // Advance to the start of the last new task.
        if bodies.count > 1 {
            for body in bodies[..<(bodies.count - 1)] {
                offset += body.utf16.count + 1
            }
        }
        // For a plain Enter `lastPart` is empty, so the caret sits at the start
        // of the new task. For pasted text it lands at the end of what was
        // inserted before the original suffix.
        return offset + lastPart.utf16.count
    }

    // MARK: - Text layout

    /// True when the proposed edit starts in the placeholder paragraph: it
    /// is the first line at offset 0, so any edit whose range begins there
    /// (typing, paste, a Backspace reaching its newline from the first row)
    /// belongs to it.
    private func touchesPlaceholder(start: Int, placeholder: Line) -> Bool {
        start == placeholder.start
    }

    private func render(_ rows: [TaskRow]) -> String {
        render(titles: rows.map(\.title))
    }

    /// The full column text. In the Backlog the virtual placeholder is an
    /// empty first paragraph: with rows present the text starts with the
    /// placeholder's newline.
    private func render(titles: [String]) -> String {
        guard !titles.isEmpty else { return "" }
        let base = titles.joined(separator: "\n")
        return showsPlaceholder ? "\n" + base : base
    }

    private struct Line {
        /// The row's index in `rows`; `nil` for the virtual Backlog
        /// placeholder line.
        let rowIndex: Int?
        /// `nil` for the virtual Backlog placeholder line.
        let row: TaskRow?
        let start: Int
        let end: Int

        var length: Int { end - start }
    }

    private func makeLines(_ rows: [TaskRow]) -> [Line] {
        var lines: [Line] = []
        lines.reserveCapacity(rows.count + (showsPlaceholder ? 1 : 0))
        var offset = 0
        if showsPlaceholder {
            // The virtual placeholder is an empty first paragraph; it owns
            // the leading newline at offset 0.
            lines.append(Line(rowIndex: nil, row: nil, start: 0, end: 0))
            offset = 1
        }
        for (index, row) in rows.enumerated() {
            let length = row.title.utf16.count
            lines.append(Line(rowIndex: index, row: row, start: offset, end: offset + length))
            offset += length + 1
        }
        return lines
    }

    /// Maps a UTF-16 offset to its line and offset inside it. An offset on a
    /// line terminator belongs to the line before it.
    private func locate(_ offset: Int, in lines: [Line]) -> (index: Int, offset: Int) {
        var index = 0
        for (candidate, line) in lines.enumerated() where line.start <= offset {
            index = candidate
        }
        let line = lines[index]
        return (index, min(max(offset - line.start, 0), line.length))
    }

    /// Every real task the selection touches, top to bottom. An empty
    /// selection is the task at the caret; a placeholder line is skipped.
    private func touchedRowIndices(lines: [Line], selection: NSRange) -> [Int] {
        guard let last = lines.last else { return [] }
        let start = clamp(selection.location, to: last.end)
        let end = clamp(selection.location + selection.length, to: last.end)
        if end <= start {
            let index = locate(start, in: lines).index
            return lines[index].row == nil ? [] : [index]
        }
        var result: [Int] = []
        for (index, line) in lines.enumerated() where line.row != nil {
            if line.start == line.end {
                if start <= line.start && line.start < end {
                    result.append(index)
                }
            } else if line.start < end && line.end > start {
                result.append(index)
            }
        }
        if result.isEmpty {
            let index = locate(start, in: lines).index
            if lines[index].row != nil {
                result = [index]
            }
        }
        return result
    }

    /// A task can be indented when its previous sibling at the same depth
    /// exists; the first item of any list cannot.
    private func canIndent(index: Int, lines: [Line]) -> Bool {
        guard let row = lines[index].row else { return false }
        var candidate = index - 1
        while candidate >= 0 {
            if let previous = lines[candidate].row {
                if previous.depth == row.depth {
                    return true
                }
                if previous.depth < row.depth {
                    return false
                }
            }
            candidate -= 1
        }
        return false
    }

    private func clamp(_ value: Int, to upper: Int) -> Int {
        min(max(value, 0), upper)
    }
}
