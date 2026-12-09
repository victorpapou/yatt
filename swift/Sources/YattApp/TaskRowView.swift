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

    /// Tap on the row — opens the inspector (phase-1 fixture wiring).
    var onTap: (() -> Void)?

    /// Container holding the checkbox (py-2 around the 16 pt box).
    let boxSlot = NSView()

    init(text: String, depth: Int = 0, state: State = .unchecked) {
        super.init(frame: .zero)
        wantsLayer = true
        // Item corners: 12 pt, continuous curve (tokens.md — drag card /
        // drop preview radius).
        layer?.cornerRadius = 12
        layer?.cornerCurve = .continuous

        let tap = NSClickGestureRecognizer(target: self, action: #selector(handleTap))
        addGestureRecognizer(tap)

        // The checkbox lives in its own container: 16 × 16 box with py-2
        // inside the 20 pt text line (mock item structure).
        let box = CheckboxView(frame: .zero, state: state)
        boxSlot.addSubview(box)
        addSubview(boxSlot)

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
        // Vertical: 2 pt padding top/bottom (mock), checkbox centred on the
        // 20 pt text line.
        let indent = CGFloat(depth) * Layout.nestingStep
        // Slot = the 20 pt text line; the checkbox sits py-2 inside it.
        boxSlot.frame = CGRect(
            x: 8 + indent,
            y: Layout.rowPadY,
            width: Layout.checkboxSize,
            height: Typography.taskLineHeight
        )
        box.frame = CGRect(
            x: 0,
            y: (Typography.taskLineHeight - Layout.checkboxSize) / 2,
            width: Layout.checkboxSize,
            height: Layout.checkboxSize
        )
        field.frame = CGRect(
            x: 32 + indent,
            y: Layout.rowPadY,
            width: 0, // sized in layout
            height: Typography.taskLineHeight
        )
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    @objc private func handleTap() {
        onTap?()
    }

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

    // CUSTOM-VIEW: existing Phase-1 checkbox. Kept for now; AGENTS §6.1
    // schedules the rewrite on a native `NSButton` before phase 2.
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
