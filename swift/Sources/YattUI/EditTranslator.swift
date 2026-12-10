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
    /// schedule a debounced `Rename` for the returned section id.
    case allowLocal(rename: String)
    /// Reject the local edit and dispatch these commands (one `Batch` when
    /// there is more than one). `caretAfter` is a UTF-16 offset into the
    /// column text rebuilt from the resulting snapshot.
    case dispatch([Command], caretAfter: Int)
}

/// Maps raw text edits in one column to Rust commands.
///
/// Pure Swift: no AppKit, no text view. The column text is the rows' titles in
/// snapshot order joined by `"\n"`; an empty column is the placeholder state.
/// Every dispatched command is one that Rust accepts inside `Command::batch`
/// (`Create`, `Rename`, `Toggle`, `Delete`, `Indent`, `Outdent`, `Move`).
public struct EditTranslator: Sendable {
    /// Column these edits belong to; needed for `Create`.
    public let column: ColumnId

    public init(column: ColumnId) {
        self.column = column
    }

    /// The one entry point for text edits: typing, pasting, Enter (a `"\n"`),
    /// Backspace (the pre-expanded one-character deletion), and deleting a
    /// selection all arrive here.
    public func translate(rows: [TaskRow], edit: Edit, caret: Int) -> Decision {
        let replacement = edit.replacement
        if rows.isEmpty {
            return emptyColumnDecision(replacement: replacement)
        }
        let lines = makeLines(rows)
        let total = lines[lines.count - 1].end
        let start = clamp(edit.range.location, to: total)
        let end = clamp(edit.range.location + edit.range.length, to: total)
        let startLocation = locate(start, in: lines)
        let endLocation = locate(end, in: lines)
        let startLine = lines[startLocation.index]
        let endLine = lines[endLocation.index]

        // A pure no-op change.
        if start == end && replacement.isEmpty {
            return .dispatch([], caretAfter: clamp(caret, to: total))
        }

        let left = (startLine.row.title as NSString).substring(to: startLocation.offset)
        let right = (endLine.row.title as NSString).substring(from: endLocation.offset)

        if !replacement.contains("\n") {
            // Editing inside one title stays local; crossing a line terminator
            // joins the two tasks instead.
            if startLocation.index == endLocation.index && end <= startLine.end {
                return .allowLocal(rename: startLine.row.id)
            }
            return joinDecision(
                lines: lines,
                startIndex: startLocation.index,
                endIndex: endLocation.index,
                startLine: startLine,
                left: left,
                right: right,
                replacement: replacement
            )
        }

        return splitDecision(
            lines: lines,
            startIndex: startLocation.index,
            endIndex: endLocation.index,
            startLine: startLine,
            left: left,
            right: right,
            replacement: replacement
        )
    }

    /// Tab / Shift+Tab on the task at the selection start. Titles are
    /// unchanged, so the caret offset stays valid.
    public func indent(rows: [TaskRow], selection: NSRange, outdent: Bool) -> Decision {
        let lines = makeLines(rows)
        guard let last = lines.last else {
            return .dispatch([], caretAfter: 0)
        }
        let offset = clamp(selection.location, to: last.end)
        let location = locate(offset, in: lines)
        let row = lines[location.index].row
        if outdent {
            // A top-level task cannot be outdented further.
            guard row.depth > 0 else { return .dispatch([], caretAfter: offset) }
            return .dispatch([.outdent(id: row.id)], caretAfter: offset)
        }
        // Indenting makes the task a child of a preceding task.
        guard location.index > 0 else { return .dispatch([], caretAfter: offset) }
        return .dispatch([.indent(id: row.id)], caretAfter: offset)
    }

    /// ⌘⏎ on the task at the selection start.
    public func toggleDone(rows: [TaskRow], selection: NSRange) -> Decision {
        let lines = makeLines(rows)
        guard let last = lines.last else {
            return .dispatch([], caretAfter: 0)
        }
        let offset = clamp(selection.location, to: last.end)
        let row = lines[locate(offset, in: lines).index].row
        return .dispatch([.toggle(id: row.id)], caretAfter: offset)
    }

    // MARK: - Decisions

    /// Typing into the placeholder / first line of an empty column.
    private func emptyColumnDecision(replacement: String) -> Decision {
        guard !replacement.isEmpty else {
            return .dispatch([], caretAfter: 0)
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
        return .dispatch(commands, caretAfter: titles.joined(separator: "\n").utf16.count)
    }

    /// A deletion (or text replacement without newlines) that reaches across a
    /// line break: the first task absorbs `left + replacement + right`, and
    /// every task after it up to the end line is removed.
    private func joinDecision(
        lines: [Line],
        startIndex: Int,
        endIndex: Int,
        startLine: Line,
        left: String,
        right: String,
        replacement: String
    ) -> Decision {
        var commands: [Command] = []
        let merged = left + replacement + right
        if merged != startLine.row.title {
            commands.append(.rename(id: startLine.row.id, title: merged))
        }
        commands.append(contentsOf: deletions(lines: lines, startIndex: startIndex, endIndex: endIndex))
        let caretAfter = startLine.start + left.utf16.count + replacement.utf16.count
        return .dispatch(commands, caretAfter: caretAfter)
    }

    /// A newline (or multiline paste) split: the start task keeps the first
    /// line, every following line becomes a new sibling task.
    private func splitDecision(
        lines: [Line],
        startIndex: Int,
        endIndex: Int,
        startLine: Line,
        left: String,
        right: String,
        replacement: String
    ) -> Decision {
        let parts = replacement.components(separatedBy: "\n")
        var commands: [Command] = []

        let firstTitle = left + parts[0]
        if firstTitle != startLine.row.title {
            commands.append(.rename(id: startLine.row.id, title: firstTitle))
        }
        commands.append(contentsOf: deletions(lines: lines, startIndex: startIndex, endIndex: endIndex))

        // The last new line absorbs the text that followed the selection.
        var bodies: [String] = []
        for index in 1..<parts.count {
            bodies.append(index == parts.count - 1 ? parts[index] + right : parts[index])
        }

        // The anchor is fixed at the start task. Creating in reverse makes the
        // final document order match the pasted lines, because each `Create`
        // inserts directly after the anchor (and its subtree).
        let parent = startLine.row.parent
        for body in bodies.reversed() {
            commands.append(
                .create(column: column, after: startLine.row.id, parent: parent, title: body)
            )
        }

        return .dispatch(
            commands,
            caretAfter: splitCaret(
                startLine: startLine,
                firstTitle: firstTitle,
                bodies: bodies,
                lastPart: parts[parts.count - 1]
            )
        )
    }

    /// One `Delete` per removed row, in document order.
    private func deletions(lines: [Line], startIndex: Int, endIndex: Int) -> [Command] {
        guard endIndex > startIndex else { return [] }
        return lines[(startIndex + 1)...endIndex].map { .delete(ids: [$0.row.id]) }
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

    // MARK: - Line layout

    private struct Line {
        let row: TaskRow
        let start: Int
        let end: Int

        var length: Int { end - start }
    }

    private func makeLines(_ rows: [TaskRow]) -> [Line] {
        var lines: [Line] = []
        lines.reserveCapacity(rows.count)
        var offset = 0
        for row in rows {
            let length = row.title.utf16.count
            lines.append(Line(row: row, start: offset, end: offset + length))
            offset += length + 1
        }
        return lines
    }

    /// Maps a UTF-16 offset to its task and offset inside the title. An offset
    /// on a line terminator belongs to the line before it.
    private func locate(_ offset: Int, in lines: [Line]) -> (index: Int, offset: Int) {
        var index = 0
        for (candidate, line) in lines.enumerated() where line.start <= offset {
            index = candidate
        }
        let line = lines[index]
        return (index, min(max(offset - line.start, 0), line.length))
    }

    private func clamp(_ value: Int, to upper: Int) -> Int {
        min(max(value, 0), upper)
    }
}
