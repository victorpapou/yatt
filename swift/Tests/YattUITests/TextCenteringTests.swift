import AppKit
import XCTest

@testable import YattApp
@testable import YattUI

/// Sketch centres the glyphs in the 24 pt line: the cap height of the task
/// text and the 16 pt checkbox share one vertical centre (owner 2026-12-12:
/// «сдвинут внутри line height чуть ниже, это критично»).
@MainActor
final class TextCenteringTests: XCTestCase {
    func test_task_text_is_centred_on_the_checkbox() throws {
        SharedBoardFixture.clearBoard()
        SharedBoardFixture.create("HHHHHHHH", in: .inProgress)
        defer { SharedBoardFixture.clearBoard() }
        let view = ColumnTextView(column: .inProgress, store: SharedBoardFixture.store)
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 320, height: 200),
            styleMask: [.borderless], backing: .buffered, defer: false
        )
        window.appearance = NSAppearance(named: .darkAqua)
        view.frame = NSRect(x: 0, y: 0, width: 320, height: 200)
        window.contentView?.addSubview(view)
        view.apply(rows: SharedBoardFixture.store.snapshot(.inProgress))
        view.layoutSubtreeIfNeeded()
        view.display()

        let rep = try XCTUnwrap(view.bitmapImageRepForCachingDisplay(in: view.bounds))
        view.cacheDisplay(in: view.bounds, to: rep)
        let scale = CGFloat(rep.pixelsWide) / view.bounds.width
        let origin = view.textContainerOrigin
        func inkRows(x0: CGFloat, x1: CGFloat) -> (CGFloat, CGFloat)? {
            var top: Int?
            var bottom: Int?
            for py in 0..<rep.pixelsHigh {
                for px in Int(x0 * scale)..<Int(x1 * scale) {
                    guard let c = rep.colorAt(x: px, y: py) else { continue }
                    if c.alphaComponent > 0.3, c.brightnessComponent > 0.35 {
                        top = top ?? py
                        bottom = py
                        break
                    }
                }
            }
            guard let top, let bottom else { return nil }
            return (CGFloat(top) / scale, CGFloat(bottom + 1) / scale)
        }
        let box = try XCTUnwrap(inkRows(x0: origin.x + 8, x1: origin.x + 24))
        let text = try XCTUnwrap(inkRows(x0: origin.x + 32, x1: origin.x + 120))
        let boxMid = (box.0 + box.1) / 2
        let textMid = (text.0 + text.1) / 2
        print("CENTER box \(box) text \(text) delta \(textMid - boxMid)")
        XCTAssertEqual(textMid, boxMid, accuracy: 0.5)
    }
}
