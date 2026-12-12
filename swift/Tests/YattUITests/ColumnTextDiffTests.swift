import XCTest
import YattFFIBindings

@testable import YattUI

/// Stress spike 2d, step A: `ColumnTextDiff` point edits must always
/// produce exactly the text a full rebuild produces — after any series of
/// random board-shaped changes, applied to a plain mutable string.
final class ColumnTextDiffTests: XCTestCase {
    // MARK: - Helpers

    private func row(
        _ id: String,
        _ title: String,
        depth: UInt32 = 0,
        done: Bool = false
    ) -> TaskRow {
        TaskRow(
            id: id, taskId: id.uppercased(), title: title, done: done,
            depth: depth, parent: nil, images: []
        )
    }

    /// Applies the edits the way the editor does (highest range first);
    /// `nil` means "diff gave up" — the editor rebuilds the whole text.
    private func apply(
        _ edits: [ColumnTextDiff.Edit]?, to text: String,
        rebuilt: String
    ) -> String {
        guard let edits else { return rebuilt }
        let mutable = NSMutableAttributedString(string: text)
        for edit in edits.sorted(by: { $0.range.location > $1.range.location }) {
            mutable.replaceCharacters(in: edit.range, with: edit.replacement)
        }
        return mutable.string
    }

    private func assertEditsRebuild(
        old: [TaskRow], new: [TaskRow], placeholderVisible: Bool,
        file: StaticString = #filePath, line: UInt = #line
    ) {
        let oldText = ColumnTextDiff.render(old, placeholderVisible: placeholderVisible)
        let expected = ColumnTextDiff.render(new, placeholderVisible: placeholderVisible)
        let edits = ColumnTextDiff.edits(
            old: old, new: new, placeholderVisible: placeholderVisible
        )
        if let edits {
            for edit in edits {
                XCTAssertEqual(
                    edit.replacement,
                    (expected as NSString).substring(with: edit.newRange),
                    "edit replacement != new slice",
                    file: file, line: line
                )
            }
        }
        let actual = apply(edits, to: oldText, rebuilt: expected)
        XCTAssertEqual(
            actual, expected,
            "point edits diverged from a full rebuild",
            file: file, line: line
        )
    }

    // MARK: - Basic cases

    func test_enter_splits_a_row() {
        let old = [row("a", "alpha"), row("b", "beta")]
        let new = [row("a", "al"), row("n1", "pha"), row("b", "beta")]
        assertEditsRebuild(old: old, new: new, placeholderVisible: false)
        assertEditsRebuild(old: old, new: new, placeholderVisible: true)
    }

    func test_backspace_merges_rows() {
        let old = [row("a", "al"), row("n1", "pha"), row("b", "beta")]
        let new = [row("a", "alpha"), row("b", "beta")]
        assertEditsRebuild(old: old, new: new, placeholderVisible: false)
        assertEditsRebuild(old: old, new: new, placeholderVisible: true)
    }

    func test_depth_change_rebuilds_only_that_row() {
        let old = [row("a", "alpha"), row("b", "beta", depth: 1)]
        let new = [row("a", "alpha"), row("b", "beta", depth: 2)]
        let edits = ColumnTextDiff.edits(
            old: old, new: new, placeholderVisible: false
        )
        XCTAssertEqual(edits?.count, 1, "only the indented row must change")
        assertEditsRebuild(old: old, new: new, placeholderVisible: false)
    }

    func test_toggle_produces_no_edits() {
        // The done flag paints no text: the diff sees an unchanged column.
        let old = [row("a", "alpha"), row("b", "beta")]
        let new = [row("a", "alpha"), row("b", "beta", done: true)]
        let edits = ColumnTextDiff.edits(
            old: old, new: new, placeholderVisible: false
        )
        XCTAssertEqual(edits, [])
    }

    func test_append_to_last_row_gains_newline() {
        // Non-placeholder column: the former last row has no trailing
        // newline; after appending it must gain one.
        let old = [row("a", "alpha")]
        let new = [row("a", "alpha"), row("b", "beta")]
        assertEditsRebuild(old: old, new: new, placeholderVisible: false)
    }

    func test_delete_last_row_strips_previous_newline() {
        let old = [row("a", "alpha"), row("b", "beta")]
        let new = [row("a", "alpha")]
        assertEditsRebuild(old: old, new: new, placeholderVisible: false)
    }

    func test_reorder_rows() {
        let old = [row("a", "alpha"), row("b", "beta"), row("c", "gamma")]
        let new = [row("b", "beta"), row("c", "gamma"), row("a", "alpha")]
        assertEditsRebuild(old: old, new: new, placeholderVisible: false)
        assertEditsRebuild(old: old, new: new, placeholderVisible: true)
    }

    func test_empty_to_rows_and_back() {
        let one = [row("a", "alpha")]
        assertEditsRebuild(old: [], new: one, placeholderVisible: true)
        assertEditsRebuild(old: one, new: [], placeholderVisible: true)
    }

    func test_empty_titles() {
        let old = [row("a", ""), row("b", "beta")]
        let new = [row("a", ""), row("n1", ""), row("b", "beta")]
        assertEditsRebuild(old: old, new: new, placeholderVisible: true)
        assertEditsRebuild(old: old, new: new, placeholderVisible: false)
    }

    // MARK: - Random series

    /// A random series of board-shaped transitions (create, rename, indent,
    /// toggle, delete, move, and full unrelated rebuilds): the final
    /// point-edited text must equal the full rebuild at every step.
    func test_random_command_series_matches_full_rebuild() {
        var rng = SplitMix64(seed: 42)
        let titles = [
            "",
            "x",
            "lorem ipsum dolor sit amet consectetur adipiscing elit",
            "задача номер три с русским текстом",
            "🎉 emoji 🍅 row",
        ]
        var rows: [TaskRow] = []
        var counter = 0
        func makeRow() -> TaskRow {
            counter += 1
            return row(
                "id-\(counter)",
                titles[Int(rng.next() % UInt64(titles.count))],
                depth: UInt32(rng.next() % 3)
            )
        }
        for step in 0..<300 {
            var next = rows
            switch rng.next() % 6 {
            case 0 where rows.count < 12:
                let fresh = makeRow()
                let index = rows.isEmpty
                    ? 0
                    : Int(rng.next() % UInt64(rows.count + 1))
                next.insert(fresh, at: index)
            case 1 where !rows.isEmpty:
                let index = Int(rng.next() % UInt64(rows.count))
                next[index].title = titles[Int(rng.next() % UInt64(titles.count))]
            case 2 where !rows.isEmpty:
                let index = Int(rng.next() % UInt64(rows.count))
                let depth = Int(next[index].depth) + (rng.next() % 2 == 0 ? 1 : -1)
                next[index].depth = UInt32(max(0, depth))
            case 3 where !rows.isEmpty:
                // Toggle done: text must not change at all.
                let index = Int(rng.next() % UInt64(rows.count))
                next[index].done.toggle()
            case 4 where rows.count > 1:
                let count = min(rows.count, 1 + Int(rng.next() % 2))
                let index = Int(rng.next() % UInt64(rows.count - count + 1))
                next.removeSubrange(index..<index + count)
            case 5 where rows.count > 2:
                let from = Int(rng.next() % UInt64(rows.count))
                let moved = next.remove(at: from)
                let to = Int(rng.next() % UInt64(next.count + 1))
                next.insert(moved, at: to)
            default:
                // Nothing left to do: rebuild the column from scratch (the
                // "diff gave up / unrelated structure" shape).
                rows = (0..<Int(rng.next() % 9)).map { _ in makeRow() }
                continue
            }
            assertEditsRebuild(
                old: rows, new: next,
                placeholderVisible: step % 2 == 0,
                file: #filePath, line: #line
            )
            rows = next
        }
    }
}

/// Deterministic SplitMix64 generator (no stdlib seeding API).
struct SplitMix64: RandomNumberGenerator {
    var state: UInt64
    init(seed: UInt64) { state = seed }
    mutating func next() -> UInt64 {
        state &+= 0x9E3779B97F4A7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58476D1CE4E5B9
        z = (z ^ (z >> 27)) &* 0x94D049BB133111EB
        return z ^ (z >> 31)
    }
}
