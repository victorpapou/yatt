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
            let glyph = glyphLabel(Glyph.checkmark, size: Typography.checkmarkSize, color: Palette.textPrimary)
            let fit = glyph.fittingSize
            glyph.frame = CGRect(
                x: (Layout.checkboxSize - fit.width) / 2,
                y: (Layout.checkboxSize - fit.height) / 2,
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
        let rect = bounds.insetBy(dx: 0.5, dy: 0.5)
        let path = NSBezierPath(
            roundedRect: rect,
            xRadius: Layout.checkboxRadius,
            yRadius: Layout.checkboxRadius
        )

        switch state {
        case .placeholder:
            Palette.checkboxInactiveBorder.nsColor.setStroke()
            path.lineWidth = 1
            path.stroke()
        case .unchecked:
            Palette.checkboxOffBorder.nsColor.setStroke()
            path.lineWidth = 1
            path.stroke()
        case .checked:
            // Fill lives on the layer (continuous corners); draw the 5 %
            // white highlight and the border on top.
            Palette.checkboxOnHighlight.nsColor.setFill()
            path.fill()
            Palette.checkboxOn.nsColor.setStroke()
            path.lineWidth = 1
            path.stroke()
        }
    }
}
