import AppKit
import XCTest

@testable import YattApp

/// A tall image in the pane must scroll, not push the window taller: the
/// pane used to hand its content height to Auto Layout as a requirement.
@MainActor
final class DetailPaneLayoutTests: XCTestCase {
    private static func task(_ title: String, sub: String) throws -> String {
        SharedBoardFixture.clearBoard()
        SharedBoardFixture.create(title, in: .inProgress)
        let store = SharedBoardFixture.store
        let root = store.snapshot(.inProgress)[0]
        try store.dispatch([.create(column: .inProgress, after: nil, parent: root.id, title: sub)])
        return root.taskId
    }

    func test_tall_image_scrolls_and_leaves_the_window_size_alone() throws {
        let bitmap = try XCTUnwrap(NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: 100, pixelsHigh: 5000, bitsPerSample: 8,
            samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
        ))
        let png = try XCTUnwrap(bitmap.representation(using: .png, properties: [:]))
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("tall-\(UUID().uuidString).png")
        try png.write(to: url)
        defer { try? FileManager.default.removeItem(at: url) }

        let pane = DetailPaneView()
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 400, height: 600),
            styleMask: [.titled], backing: .buffered, defer: true
        )
        window.contentView = pane
        let before = window.frame.size

        let id = try Self.task("Task", sub: "sub")
        let store = SharedBoardFixture.store
        let row = store.snapshot(.inProgress)[0].id
        try store.dispatch([.addImage(id: row, path: url.path)])
        try store.dispatch([.addImage(id: row, path: url.path)])
        pane.show(taskId: id, column: .inProgress, store: store)
        pane.layoutSubtreeIfNeeded()
        window.layoutIfNeeded()

        XCTAssertEqual(window.frame.size, before, "the window must not grow with the content")
        XCTAssertEqual(pane.frame.height, 600, accuracy: 0.5)
        let document = try XCTUnwrap(pane.scrollView.documentView)
        XCTAssertGreaterThan(document.frame.height, 600, "the content is taller than the pane and scrolls")
        XCTAssertLessThan(pane.fittingSize.height, 200, "the pane must not demand its content height")
    }

    func test_the_empty_pane_says_how_to_open_a_task() throws {
        let pane = DetailPaneView()
        XCTAssertFalse(pane.emptyHint.isHidden)
        let id = try Self.task("Task", sub: "sub")
        pane.show(taskId: id, column: .inProgress, store: SharedBoardFixture.store)
        XCTAssertTrue(pane.emptyHint.isHidden)
        pane.show(taskId: nil, column: .backlog, store: nil)
        XCTAssertFalse(pane.emptyHint.isHidden)
    }

    func test_a_wide_pane_keeps_the_page_narrow_and_centred() throws {
        let pane = DetailPaneView()
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 900, height: 600),
            styleMask: [.titled], backing: .buffered, defer: false
        )
        window.contentView = pane
        let id = try Self.task("Task", sub: "sub")
        pane.show(taskId: id, column: .inProgress, store: SharedBoardFixture.store)
        window.layoutIfNeeded()
        let page = try XCTUnwrap(pane.pageEditor?.superview)
        let frame = page.convert(page.bounds, to: pane)
        XCTAssertEqual(window.contentLayoutRect.width, 900, accuracy: 1)
        XCTAssertEqual(frame.width, 560, accuracy: 1)
        XCTAssertEqual(frame.midX, pane.bounds.midX, accuracy: 1)
    }

    /// Long text must not stop the pane from being dragged narrower.
    func test_long_text_does_not_set_a_minimum_width() {
        let pane = DetailPaneView()
        let long = String(repeating: "очень длинное название ", count: 20)
        let id = try! Self.task(long, sub: long)
        pane.show(taskId: id, column: .inProgress, store: SharedBoardFixture.store)
        pane.frame = NSRect(x: 0, y: 0, width: 350, height: 600)
        pane.layoutSubtreeIfNeeded()
        XCTAssertLessThanOrEqual(pane.fittingSize.width, 350)
    }
}
