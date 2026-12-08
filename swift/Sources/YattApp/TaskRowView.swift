import AppKit
import YattUI

/// One static task row for the phase-1 board: checkbox + text, nesting via
/// `depth`. No interaction yet — phase 2 wires commands.
final class TaskRowView: NSView {
    enum State {
        case unchecked
        case checked
        case placeholder
    }

    init(text: String, depth: Int = 0, state: State = .unchecked) {
        super.init(frame: .zero)
        wantsLayer = true

        let box = CheckboxView(frame: .zero, state: state)
        addSubview(box)

        let color: RGBA = state == .placeholder ? Palette.textPlaceholder : Palette.textPrimary
        let field = designLabel(
            text,
            size: Typography.taskSize,
            lineHeight: Typography.taskLineHeight,
            color: color
        )
        addSubview(field)

        // Row-local coordinates: the row sits at column x = listPadX +
        // listInnerPadX = 16; checkbox is 8 pt into the row (24 from the
        // column edge), text 32 pt in (48 from the edge), plus 24/level.
        let indent = CGFloat(depth) * Layout.nestingStep
        box.frame = CGRect(
            x: 8 + indent,
            y: 6,
            width: Layout.checkboxSize,
            height: Layout.checkboxSize
        )
        field.frame = CGRect(
            x: 32 + indent,
            y: 6,
            width: 0, // sized in layout
            height: Typography.taskLineHeight
        )
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    override func layout() {
        super.layout()
        guard let field = subviews.last as? NSTextField else { return }
        field.frame.size = NSSize(
            width: max(0, bounds.width - field.frame.origin.x - Layout.rowPadX),
            height: max(Typography.taskLineHeight, bounds.height - Layout.rowPadY * 2)
        )
    }
}

/// 16 × 16 checkbox, radius 4, drawn per `design/tokens.md` §4.
final class CheckboxView: NSView {
    private let state: TaskRowView.State

    init(frame: CGRect, state: TaskRowView.State) {
        self.state = state
        super.init(frame: frame)
        wantsLayer = true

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
            Palette.checkboxOffBG.nsColor.setFill()
            path.fill()
            Palette.checkboxOffBorder.nsColor.setStroke()
            path.lineWidth = 1
            path.stroke()
        case .checked:
            Palette.checkboxOn.nsColor.setFill()
            path.fill()
            Palette.checkboxOnHighlight.nsColor.setFill()
            path.fill()
            Palette.checkboxOn.nsColor.setStroke()
            path.lineWidth = 1
            path.stroke()
        }
    }
}
