import AppKit
import YattUI

/// Checkbox appearance per `design/tokens.md` §4.
enum CheckboxState {
    case unchecked
    case checked
    case placeholder
}

/// 16 × 16 checkbox, radius 4, drawn per `design/tokens.md` §4.
///
/// Used by the detail pane rows (phase 4). Board columns draw their own
/// checkbox inside the text line, where no view can be attached.
final class CheckboxView: NSView {
    private let state: CheckboxState

    init(frame: CGRect, state: CheckboxState) {
        self.state = state
        super.init(frame: frame)
        wantsLayer = true
        // Continuous corners via the layer (tokens: radius 4).
        layer?.cornerRadius = Layout.checkboxRadius
        layer?.cornerCurve = .continuous
        layer?.masksToBounds = true
        switch state {
        case .unchecked:
            layer?.backgroundColor = Palette.checkboxOffBG.nsColor.cgColor
        case .checked:
            layer?.backgroundColor = Palette.checkboxOn.nsColor.cgColor
        case .placeholder:
            layer?.backgroundColor = nil
        }

        if state == .checked {
            // Sketch: глиф 􀆅 14×14 в (1,1) у 16×16 (7596990F).
            let glyph = glyphLabel(Glyph.checkmark, size: Typography.checkmarkSize, color: Palette.textPrimary)
            let fit = glyph.fittingSize
            let field = CGRect(
                x: 1,
                y: 1,
                width: Layout.checkboxSize - 2,
                height: Layout.checkboxSize - 2
            )
            glyph.frame = CGRect(
                x: field.midX - fit.width / 2,
                y: field.midY - fit.height / 2,
                width: fit.width,
                height: fit.height
            )
            addSubview(glyph)
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    // CUSTOM-VIEW: existing Phase-1 checkbox. AGENTS §6.1 schedules the
    // rewrite on a native `NSButton` as a separate task.
    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        // Sketch: рамка 1.5 Inside (BB52AB61, DC7F33F1) — путь на 0.75 от
        // края, штрих 1.5 закрывает полосу 0…1.5 от края.
        let inset = Layout.checkboxBorderWidth / 2
        let rect = bounds.insetBy(dx: inset, dy: inset)
        let path = NSBezierPath(
            roundedRect: rect,
            xRadius: Layout.checkboxRadius,
            yRadius: Layout.checkboxRadius
        )

        switch state {
        case .placeholder:
            Palette.checkboxInactiveBorder.nsColor.setStroke()
            path.lineWidth = Layout.checkboxBorderWidth
            path.stroke()
        case .unchecked:
            Palette.checkboxOffBorder.nsColor.setStroke()
            path.lineWidth = Layout.checkboxBorderWidth
            path.stroke()
        case .checked:
            // Fill lives on the layer (continuous corners); draw the 5 %
            // white highlight and the border on top.
            Palette.checkboxOnHighlight.nsColor.setFill()
            path.fill()
            Palette.checkboxOn.nsColor.setStroke()
            path.lineWidth = Layout.checkboxBorderWidth
            path.stroke()
        }
    }
}
