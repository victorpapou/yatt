import Foundation
import YattFFIBindings

/// Point edits that turn one column rendering into another, matched by
/// section id (stress spike 2d, step A). The column editor applies them
/// with `NSTextStorage.replaceCharacters` inside one `beginEditing` group,
/// so TextKit 2 keeps the layout of untouched paragraphs instead of
/// rebuilding the whole document.
///
/// The rendered column text is the row titles joined by newlines; with the
/// virtual placeholder line visible one more newline follows the last row.
/// Row ranges (title plus the newline that terminates it) partition the
/// whole text exactly, which makes the diff a pure sequence edit over rows.
public enum ColumnTextDiff {
    /// One point edit: replace `range` of the old rendered text with the
    /// slice `newRange` of the new rendered text (zero length on either
    /// side for pure insertions/deletions). `replacement` is the plain
    /// text of that slice, kept for tests and assertions.
    public struct Edit: Equatable {
        public let range: NSRange
        public let newRange: NSRange
        public let replacement: String
    }

    /// The rendered text of a column (`ColumnTextView.render` mirror).
    public static func render(
        _ rows: [TaskRow], placeholderVisible: Bool
    ) -> String {
        let joined = rows.map(\.title).joined(separator: "\n")
        guard placeholderVisible else { return joined }
        return rows.isEmpty ? "" : joined + "\n"
    }

    /// Start offset of every row (title plus its terminating newline),
    /// computed in one pass. The diff asks for per-row ranges for hundreds
    /// of rows; a per-call scan made it quadratic (visible in the sampled
    /// stress profile, step A).
    static func rowStarts(_ rows: [TaskRow]) -> [Int] {
        var starts = [Int](repeating: 0, count: rows.count)
        var cursor = 0
        for index in rows.indices {
            starts[index] = cursor
            cursor += (rows[index].title as NSString).length + 1
        }
        return starts
    }

    /// Range of one row's rendered text: title plus its terminating
    /// newline, from precomputed `rowStarts`. The last row of a column
    /// without the placeholder line has no trailing newline (`render`
    /// joins with "\n").
    private static func rowRange(
        starts: [Int], rows: [TaskRow], index: Int, placeholderVisible: Bool
    ) -> NSRange {
        let trailing = index < rows.count - 1 || placeholderVisible
        return NSRange(
            location: starts[index],
            length: (rows[index].title as NSString).length + (trailing ? 1 : 0)
        )
    }

    /// Edits turning `old` into `new`. Returns `nil` when the sequences are
    /// too different to diff cheaply — the caller should rebuild the whole
    /// text instead.
    public static func edits(
        old: [TaskRow], new: [TaskRow], placeholderVisible: Bool
    ) -> [Edit]? {
        let oldText = render(old, placeholderVisible: placeholderVisible)
        let newText = render(new, placeholderVisible: placeholderVisible)
        let oldLength = (oldText as NSString).length
        let newLength = (newText as NSString).length
        let oldStarts = rowStarts(old)
        let newStarts = rowStarts(new)

        if old.isEmpty || new.isEmpty {
            // One trivial edit: drop everything or insert everything.
            return [
                Edit(
                    range: NSRange(location: 0, length: oldLength),
                    newRange: NSRange(location: 0, length: newLength),
                    replacement: newText
                )
            ]
        }

        // Trim the common prefix/suffix by id; the middle is small for every
        // user action (Enter/Backspace/Toggle touch one or two rows).
        var prefix = 0
        while prefix < old.count, prefix < new.count,
              old[prefix].id == new[prefix].id
        {
            prefix += 1
        }
        var suffix = 0
        while suffix < old.count - prefix, suffix < new.count - prefix,
              old[old.count - 1 - suffix].id == new[new.count - 1 - suffix].id
        {
            suffix += 1
        }
        let oldMidCount = old.count - prefix - suffix
        let newMidCount = new.count - prefix - suffix
        // LCS table on the middle; give up on pathological sizes.
        guard oldMidCount * newMidCount <= 1_000_000 else { return nil }

        var result: [Edit] = []
        // Raw (old, new) spans in op order; adjacent entries whose old
        // ranges touch are merged into one replace. Merging is what makes
        // the application order-independent: a matched row that gains or
        // loses its trailing newline at a boundary (for example a former
        // last row with rows appended after it) would otherwise produce two
        // edits at the same old position, and their composition order
        // matters. One contiguous replace has no such ambiguity.
        var merged: [Span] = []
        for op in sequenceOps(
            old: old, new: new, oldStarts: oldStarts, newStarts: newStarts,
            prefix: prefix, suffix: suffix, placeholderVisible: placeholderVisible
        ) {
            switch op {
            case let .replace(oldRows, newRows, anchor):
                if let oldRows {
                    let range = span(
                        starts: oldStarts, rows: old,
                        from: oldRows.lowerBound, to: oldRows.upperBound,
                        placeholderVisible: placeholderVisible
                    )
                    if let newRows {
                        let appended = append(
                            oldRange: range,
                            newRange: span(
                                starts: newStarts, rows: new,
                                from: newRows.lowerBound, to: newRows.upperBound,
                                placeholderVisible: placeholderVisible
                            ),
                            to: &merged
                        )
                        if !appended { return nil }
                    } else {
                        // Pure deletion: nothing on the new side.
                        let appended = append(
                            oldRange: range, newRange: nil, to: &merged
                        )
                        if !appended { return nil }
                    }
                } else if let newRows {
                    // Pure insertion at the old-text position the walk has
                    // reached.
                    let appended = append(
                        oldRange: NSRange(location: min(anchor, oldLength), length: 0),
                        newRange: span(
                            starts: newStarts, rows: new,
                            from: newRows.lowerBound, to: newRows.upperBound,
                            placeholderVisible: placeholderVisible
                        ),
                        to: &merged
                    )
                    if !appended { return nil }
                } else {
                    // Unreachable: a flush always carries one side.
                    return nil
                }
            case let .keep(oldIndex, newIndex):
                // Matched row: rebuild its paragraph only when the rendered
                // text or depth changed (depth drives the paragraph
                // attributes; the done flag paints no text). The trailing
                // newline flag is part of the rendered text and may change
                // when rows are appended after the former last row.
                let oldRange = rowRange(
                    starts: oldStarts, rows: old, index: oldIndex,
                    placeholderVisible: placeholderVisible
                )
                let newRange = rowRange(
                    starts: newStarts, rows: new, index: newIndex,
                    placeholderVisible: placeholderVisible
                )
                let row = old[oldIndex]
                let newRow = new[newIndex]
                if row.title != newRow.title
                    || row.depth != newRow.depth
                    || oldRange.length != newRange.length
                {
                    let appended = append(
                        oldRange: oldRange, newRange: newRange, to: &merged
                    )
                    if !appended { return nil }
                }
            }
        }

        for span in merged {
            let replacement: String
            if let newRange = span.new, newRange.length > 0 {
                replacement = slice(newText, newRange)
            } else {
                replacement = ""
            }
            result.append(
                Edit(
                    range: span.old,
                    newRange: span.new ?? NSRange(location: 0, length: 0),
                    replacement: replacement
                )
            )
        }
        return result
    }

    private struct Span {
        var old: NSRange
        /// New-text slice; `nil` for pure deletions.
        var new: NSRange?
    }

    /// Append one (old, new) span, merging it with the previous entry when
    /// the old ranges touch: `prev.old.end == next.old.location`. The new
    /// slices of such entries are contiguous too by construction; a pure
    /// deletion (no new slice) absorbs without extending the new side.
    /// Returns `false` when the invariant does not hold — the caller gives
    /// up and rebuilds the whole text.
    private static func append(
        oldRange: NSRange, newRange: NSRange?, to merged: inout [Span]
    ) -> Bool {
        if let index = merged.indices.last,
           merged[index].old.location + merged[index].old.length == oldRange.location
        {
            let previous = merged[index]
            switch (previous.new, newRange) {
            case (.none, .none):
                merged[index].old = NSRange(
                    location: previous.old.location,
                    length: oldRange.location + oldRange.length
                        - previous.old.location
                )
                return true
            case (.none, .some(let nextNew)):
                merged[index].old = NSRange(
                    location: previous.old.location,
                    length: oldRange.location + oldRange.length
                        - previous.old.location
                )
                merged[index].new = nextNew
                return true
            case (.some(let previousNew), .none):
                merged[index].old = NSRange(
                    location: previous.old.location,
                    length: oldRange.location + oldRange.length
                        - previous.old.location
                )
                merged[index].new = previousNew
                return true
            case (.some(let previousNew), .some(let nextNew)):
                guard previousNew.location + previousNew.length == nextNew.location
                else { return false }
                merged[index].old = NSRange(
                    location: previous.old.location,
                    length: oldRange.location + oldRange.length
                        - previous.old.location
                )
                merged[index].new = NSRange(
                    location: previousNew.location,
                    length: previousNew.length + nextNew.length
                )
                return true
            }
        }
        merged.append(Span(old: oldRange, new: newRange))
        return true
    }

    private enum Op {
        /// Replace the old rows of the range (if any) with the new rows of
        /// the range (if any); `anchor` is the old-text position for pure
        /// insertions.
        case replace(ClosedRange<Int>?, ClosedRange<Int>?, anchor: Int)
        /// Same section id on both sides.
        case keep(oldIndex: Int, newIndex: Int)
    }

    /// LCS over the row sequences by section id, coalescing adjacent
    /// deletions/insertions into single replace ops. The common
    /// prefix/suffix rows (matched by id before this walk) are emitted as
    /// keeps too, so a title change inside them is caught as well.
    private static func sequenceOps(
        old: [TaskRow], new: [TaskRow],
        oldStarts: [Int], newStarts: [Int],
        prefix: Int, suffix: Int,
        placeholderVisible: Bool
    ) -> [Op] {
        var ops: [Op] = []

        func keep(_ oldIndex: Int, _ newIndex: Int) {
            ops.append(.keep(oldIndex: oldIndex, newIndex: newIndex))
        }
        for k in 0..<prefix {
            keep(k, k)
        }

        let trimmedOld = Array(old[prefix..<(old.count - suffix)])
        let trimmedNew = Array(new[prefix..<(new.count - suffix)])
        var table = [[Int]](
            repeating: [Int](repeating: 0, count: trimmedNew.count + 1),
            count: trimmedOld.count + 1
        )
        for i in stride(from: trimmedOld.count - 1, through: 0, by: -1) {
            for j in stride(from: trimmedNew.count - 1, through: 0, by: -1) {
                if trimmedOld[i].id == trimmedNew[j].id {
                    table[i][j] = table[i + 1][j + 1] + 1
                } else {
                    table[i][j] = max(table[i + 1][j], table[i][j + 1])
                }
            }
        }

        var deleted: ClosedRange<Int>?
        var inserted: ClosedRange<Int>?
        // Old-text position of the edit cursor: end of the last consumed
        // old row. Pure insertions land there.
        var anchor = prefix < old.count
            ? oldStarts[prefix]
            : (render(old, placeholderVisible: placeholderVisible) as NSString).length

        func extend(_ range: ClosedRange<Int>?, to index: Int) -> ClosedRange<Int> {
            if let range, range.upperBound == index - 1 {
                return range.lowerBound...index
            }
            return index...index
        }

        func flush() {
            if deleted != nil || inserted != nil {
                ops.append(.replace(deleted, inserted, anchor: anchor))
                deleted = nil
                inserted = nil
            }
        }

        var i = 0
        var j = 0
        while i < trimmedOld.count, j < trimmedNew.count {
            if trimmedOld[i].id == trimmedNew[j].id,
               table[i][j] == table[i + 1][j + 1] + 1
            {
                flush()
                let oldIndex = prefix + i
                keep(oldIndex, prefix + j)
                let rowSpan = rowRange(
                    starts: oldStarts, rows: old, index: oldIndex,
                    placeholderVisible: placeholderVisible
                )
                anchor = rowSpan.location + rowSpan.length
                i += 1
                j += 1
            } else if table[i + 1][j] >= table[i][j + 1] {
                let oldIndex = prefix + i
                deleted = extend(deleted, to: oldIndex)
                let rowSpan = rowRange(
                    starts: oldStarts, rows: old, index: oldIndex,
                    placeholderVisible: placeholderVisible
                )
                anchor = rowSpan.location + rowSpan.length
                i += 1
            } else {
                inserted = extend(inserted, to: prefix + j)
                j += 1
            }
        }
        while i < trimmedOld.count {
            let oldIndex = prefix + i
            deleted = extend(deleted, to: oldIndex)
            let rowSpan = rowRange(
                starts: oldStarts, rows: old, index: oldIndex,
                placeholderVisible: placeholderVisible
            )
            anchor = rowSpan.location + rowSpan.length
            i += 1
        }
        while j < trimmedNew.count {
            inserted = extend(inserted, to: prefix + j)
            j += 1
        }
        flush()

        for k in 0..<suffix {
            keep(old.count - suffix + k, new.count - suffix + k)
        }
        return ops
    }

    /// Spanning range of the consecutive rows `first...last`, from
    /// precomputed starts.
    private static func span(
        starts: [Int], rows: [TaskRow], from first: Int, to last: Int,
        placeholderVisible: Bool
    ) -> NSRange {
        let start = rowRange(
            starts: starts, rows: rows, index: first,
            placeholderVisible: placeholderVisible
        )
        let end = rowRange(
            starts: starts, rows: rows, index: last,
            placeholderVisible: placeholderVisible
        )
        return NSRange(
            location: start.location,
            length: end.location + end.length - start.location
        )
    }

    private static func slice(_ text: String, _ range: NSRange) -> String {
        (text as NSString).substring(with: range)
    }
}
