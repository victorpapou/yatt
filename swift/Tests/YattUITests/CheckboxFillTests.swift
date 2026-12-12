import XCTest
import YattUI

/// Phase 4d (owner 2026-12-12): the unchecked-checkbox fill is the one
/// owner-approved custom dynamic color — dark `#121212`, light `#FFFFFF`,
/// exactly as in the Sketch. The placeholder checkbox stays fill-less
/// (verified visually; this test pins the token values).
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

    func testDarkIsSketch121212() {
        let (r, g, b, a) = resolved(NSAppearance(named: .darkAqua)!)
        XCTAssertEqual(r, 0x12 / 255.0, accuracy: 0.001)
        XCTAssertEqual(g, 0x12 / 255.0, accuracy: 0.001)
        XCTAssertEqual(b, 0x12 / 255.0, accuracy: 0.001)
        XCTAssertEqual(a, 1)
    }

    func testLightIsWhite() {
        let (r, g, b, a) = resolved(NSAppearance(named: .aqua)!)
        XCTAssertEqual(r, 1, accuracy: 0.001)
        XCTAssertEqual(g, 1, accuracy: 0.001)
        XCTAssertEqual(b, 1, accuracy: 0.001)
        XCTAssertEqual(a, 1)
    }
}
