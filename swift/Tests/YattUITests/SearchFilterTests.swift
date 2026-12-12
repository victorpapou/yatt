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
        TaskRow(id: id, taskId: "01J\(id)", title: title, done: false, depth: parent == nil ? 0 : 1, parent: parent, images: [])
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

    @MainActor
    func test_the_open_field_renders_with_the_magnifier_centered() throws {
        // Owner feedback: the open field's magnifier drifted (the scale rode
        // the layer's corner anchor). The fix scales about the centre, as v1
        // `bind::scale` does. The settled transform must fix the button's
        // centre; the bitmap is kept for the visual check.
        let search = SearchGlass()
        search.expand()
        // The spring lands on the runloop.
        let deadline = Date().addingTimeInterval(1.0)
        while Date() < deadline {
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
        }
        // The magnifier sits at the field's left, 36 × 36; its scale transform
        // (13/16 when open) must fix the centre point, whatever the layer's
        // anchor is.
        let glass = search.host.subviews.first as? NSGlassEffectView
        let content = glass?.contentView
        guard let magView = content?.subviews.last, let layer = magView.layer else {
            XCTFail("the magnifier button and its layer")
            return
        }
        let t = layer.transform
        func fixed(_ p: SIMD3<Double>) -> SIMD3<Double> {
            // Apply T(c)·S·T(−c) to p (translation m12..m34 column-major in
            // CATransform3D: m11 m12; m21 m22; m31 m32; m41 m42 ...).
            let x = t.m11 * p.x + t.m21 * p.y + t.m31 * p.z + t.m41
            let y = t.m12 * p.x + t.m22 * p.y + t.m32 * p.z + t.m42
            return SIMD3(x, y, 0)
        }
        let c = SIMD3<Double>(18.0, 18.0, 0)
        XCTAssertEqual(fixed(c).x, c.x, accuracy: 0.01, "the scale fixes the centre x")
        XCTAssertEqual(fixed(c).y, c.y, accuracy: 0.01, "the scale fixes the centre y")
        // And the bitmap for the visual check.
        let host = search.host
        host.frame = NSRect(x: 0, y: 0, width: SearchGlass.open, height: SearchGlass.height)
        let rep = try XCTUnwrap(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: rep)
        let png = try XCTUnwrap(rep.representation(using: .png, properties: [:]))
        try png.write(to: URL(fileURLWithPath: "/tmp/opencode/search-open.png"))
    }
}
