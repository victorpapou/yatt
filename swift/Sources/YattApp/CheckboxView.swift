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
        applyTheme()
        // The fill lives on a CALayer (static cgColor): re-resolve it when
        // the theme or the system colors (e.g. accent) change.
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(systemColorsChanged),
            name: NSColor.systemColorsDidChangeNotification,
            object: nil
        )

        if state == .checked {
            // Sketch: глиф в поле 14×14 в (1,1) у 16×16 (7596990F), чернила
            // 10×9.5 pt. Нативный SF Symbol `checkmark` (owner 2026-12-12:
            // все иконки — SF Symbols), point size
            // `Typography.checkmarkSymbolSize` — 11, чернила 9.5×9.4, в
            // допуске 1 px @2x к Sketch; weight medium — решение владельца.
            // Цвет — как в системном чекбоксе (белый в обеих темах).
            let configuration = NSImage.SymbolConfiguration(
                pointSize: Typography.checkmarkSymbolSize,
                weight: .medium
            )
            let imageView = NSImageView()
            imageView.image = NSImage(
                systemSymbolName: SymbolName.checkmark,
                accessibilityDescription: nil
            )?.withSymbolConfiguration(configuration)
            imageView.contentTintColor = Palette.checkmark
            let field = CGRect(
                x: 1,
                y: 1,
                width: Layout.checkboxSize - 2,
                height: Layout.checkboxSize - 2
            )
            let size = imageView.image?.size ?? .zero
            imageView.frame = CGRect(
                x: field.midX - size.width / 2,
                y: field.midY - size.height / 2,
                width: size.width,
                height: size.height
            )
            addSubview(imageView)
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    /// The layer fill is a static cgColor; re-resolve it per appearance.
    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyTheme()
    }

    @objc private func systemColorsChanged() {
        applyTheme()
        needsDisplay = true
    }

    private func applyTheme() {
        // Resolve in the view's effective appearance: a bare
        // `dynamic.cgColor` may resolve in a stale NSAppearance.current.
        func resolved(_ color: NSColor) -> CGColor {
            var cg: CGColor?
            effectiveAppearance.performAsCurrentDrawingAppearance {
                cg = color.cgColor
            }
            return cg ?? color.cgColor
        }
        switch state {
        case .unchecked:
            layer?.backgroundColor = resolved(Palette.checkboxOffFill)
        case .checked:
            layer?.backgroundColor = resolved(Palette.checkboxOn)
        case .placeholder:
            layer?.backgroundColor = nil
        }
    }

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
            Palette.checkboxInactiveBorder.setStroke()
            path.lineWidth = Layout.checkboxBorderWidth
            path.stroke()
        case .unchecked:
            Palette.checkboxOffBorder.setStroke()
            path.lineWidth = Layout.checkboxBorderWidth
            path.stroke()
        case .checked:
            // Live Sketch (2026-12-11): Active/True has a single fill layer
            // and no separate 5 % highlight anymore; the fill lives on the
            // layer, the glyph is the only subview.
            break
        }
    }
}
