import XCTest

@testable import YattApp
@testable import YattFFIBindings

/// Phase «правки после проверки» (2026-12-12): the search is the filter, as
/// in v1 (yatt-core `board.rs Filter::matches` + `UiEvent::SetFilter`): a
/// case-insensitive substring on the title, a top-level match keeps its whole
/// subtree, blank text shows everything. The interaction itself (typing into
/// the v1 search glass) is a manual check.
final class SearchFilterTests: XCTestCase {
    private func row(_ id: String, title: String, parent: String? = nil) -> TaskRow {
        TaskRow(id: id, taskId: "01J\(id)", title: title, done: false, depth: parent == nil ? 0 : 1, parent: parent)
    }

    func test_blank_text_shows_everything() {
        let rows = [row("a", title: "Купить хлеб"), row("b", title: "Review PR")]
        XCTAssertEqual(TaskFilter.visible(rows, text: nil), rows)
        XCTAssertEqual(TaskFilter.visible(rows, text: ""), rows)
        XCTAssertEqual(TaskFilter.visible(rows, text: "   "), rows)
    }

    func test_matching_top_level_row_keeps_its_subtree() {
        let rows = [
            row("p1", title: "Переезд"),
            row("c1", title: "Коробки", parent: "p1"),
            row("g1", title: "Скотч", parent: "c1"),
            row("p2", title: "Отчёт"),
            row("c2", title: "Таблицы", parent: "p2"),
        ]
        let visible = TaskFilter.visible(rows, text: "пере")
        // «Переезд» matched case-insensitively; everything under it rides.
        XCTAssertEqual(visible.map(\.id), ["p1", "c1", "g1"])
    }

    func test_match_is_case_insensitive_substring() {
        let rows = [row("a", title: "Review PR #42"), row("b", title: "Купить хлеб")]
        XCTAssertEqual(TaskFilter.visible(rows, text: "review pr").map(\.id), ["a"])
        XCTAssertEqual(TaskFilter.visible(rows, text: "ХЛЕБ").map(\.id), ["b"])
    }

    func test_no_match_hides_the_column() {
        let rows = [row("a", title: "Купить хлеб"), row("c", title: "Коробки", parent: "a")]
        XCTAssertTrue(TaskFilter.visible(rows, text: "скотч").isEmpty)
    }

    func test_a_child_never_matches_on_its_own() {
        // v1 filters the top-level tasks only: a subtask does not pull its
        // parent out of hiding.
        let rows = [row("a", title: "Переезд"), row("c", title: "Скотч", parent: "a")]
        XCTAssertTrue(TaskFilter.visible(rows, text: "скотч").isEmpty)
    }
}
