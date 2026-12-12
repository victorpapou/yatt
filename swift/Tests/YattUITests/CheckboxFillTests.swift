import XCTest
import YattUI

/// The unchecked-checkbox fill is the one owner-approved custom dynamic
/// color. Owner 2026-12-12 (later decision, overrides the earlier #121212 /
/// #FFFFFF one): dark `#333333` — lighter than the column background
/// `#1E1E1E`; light `#E6E6E6` — visible gray on the white column. The
/// placeholder checkbox stays fill-less (verified visually; this test pins
/// the token values).
final class CheckboxFillTests: XCTestCase {
    private func resolved(_ appearance: NSAppearance) -> (CGFloat, CGFloat, CGFloat, CGFloat) {
        // The dynamic resolution happens at conversion time: convert to RGB
        // while the target appearance is current, not afterwards.
        var result = (CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
        appearance.performAsCurrentDrawingAppearance {
            guard let color = Palette.checkboxOffFill.usingColorSpace(.deviceRGB) else { return }
            var red: CGFloat = 0, green: CGFloat = 0, blue: CGFloat = 0, alpha: CGFloat = 0
            color.getRed(&red, green: &green, blue: &blue, alpha: &alpha)
            result = (red, green, blue, alpha)
        }
        return result
    }

    func testDarkIsLighterThanColumnBackground() {
        let (r, g, b, a) = resolved(NSAppearance(named: .darkAqua)!)
        XCTAssertEqual(r, 0x33 / 255.0, accuracy: 0.001)
        XCTAssertEqual(g, 0x33 / 255.0, accuracy: 0.001)
        XCTAssertEqual(b, 0x33 / 255.0, accuracy: 0.001)
        XCTAssertEqual(a, 1)
        // Owner requirement: the fill sits *above* the column background
        // (#1E1E1E, controlBackgroundColor) in dark, not below.
        var columnBG: CGFloat = 0
        NSAppearance(named: .darkAqua)!.performAsCurrentDrawingAppearance {
            if let color = NSColor.controlBackgroundColor.usingColorSpace(.deviceRGB) {
                columnBG = color.redComponent
            }
        }
        XCTAssertGreaterThan(r, columnBG)
    }

    func testLightIsVisibleGray() {
        let (r, g, b, a) = resolved(NSAppearance(named: .aqua)!)
        XCTAssertEqual(r, 0xE6 / 255.0, accuracy: 0.001)
        XCTAssertEqual(g, 0xE6 / 255.0, accuracy: 0.001)
        XCTAssertEqual(b, 0xE6 / 255.0, accuracy: 0.001)
        XCTAssertEqual(a, 1)
        // Owner requirement: visible on the near-white column background —
        // not white, and a real step away from it.
        var columnBG: CGFloat = 0
        NSAppearance(named: .aqua)!.performAsCurrentDrawingAppearance {
            if let color = NSColor.controlBackgroundColor.usingColorSpace(.deviceRGB) {
                columnBG = color.redComponent
            }
        }
        XCTAssertLessThan(r, columnBG - 0.05)
    }
}
