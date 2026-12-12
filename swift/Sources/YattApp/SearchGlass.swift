import AppKit
import QuartzCore
import YattUI

/// The toolbar's search of v1 (`crates/yatt-macos/src/searchglass.rs`), ported
/// one to one: a glass button with a magnifier that stretches into a field on
/// the motion engine's spring and folds back when left empty. At rest it is
/// the system's own interactive glass button: it lights under the press and
/// stretches when pulled.
///
/// The v1 search doubles as the board's filter: every keystroke narrows the
/// board (v1 `UiEvent::SetFilter`).
@MainActor
final class SearchGlass: NSObject {
    /// The folded button and the open field (v1 FOLDED / OPEN / H).
    static let folded: Double = 36.0
    static let open: Double = 220.0
    static let height: Double = 36.0

    /// The header row's view: as wide as the open field, the glass at its
    /// right; the rest lets clicks through to the bar.
    let host: NSView
    private let glass: NSGlassEffectView
    /// The open field (every keystroke's text goes to `onText`).
    let field: NSTextField
    private let mag: NSButton
    private var motion: Animated?
    private var openFlag = false
    // nonisolated: removed from deinit (the monitor must die with the view).
    nonisolated(unsafe) private var monitor: Any?

    /// Every change of the text, typed or pasted (an empty string when
    /// cleared) — v1's `on_text`.
    var onText: ((String) -> Void)?

    override init() {
        let host = PassThroughView(frame: NSRect(x: 0, y: 0, width: Self.open, height: Self.height))
        self.host = host

        let glass = NSGlassEffectView(frame: NSRect(
            x: Self.open - Self.folded, y: 0, width: Self.folded, height: Self.height
        ))
        glass.cornerRadius = Self.height / 2.0
        // The glass of a button: it lights under the press (macOS 27's
        // interactive effect, as v1 checked by responds-to).
        if #available(macOS 27.0, *) {
            glass.effectIsInteractive = true
        }
        self.glass = glass

        // The button's content stretches with the glass.
        let content = FlippedView(frame: NSRect(x: 0, y: 0, width: Self.folded, height: Self.height))
        content.autoresizingMask = [.width, .height]
        glass.contentView = content

        let field = NSTextField(frame: NSRect(
            x: 32.0,
            y: (Self.height - 17.0) / 2.0,
            width: Self.open - 32.0 - 14.0,
            height: 17.0
        ))
        field.isBordered = false
        field.isBezeled = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.font = NSFont.systemFont(ofSize: 13)
        field.textColor = .labelColor
        field.placeholderAttributedString = Self.placeholder("Поиск")
        field.alphaValue = 0
        field.isContinuous = true
        (field.cell as? NSTextFieldCell)?.isScrollable = true
        field.target = nil
        self.field = field

        let mag = NSButton(frame: NSRect(x: 0, y: 0, width: Self.folded, height: Self.height))
        mag.isBordered = false
        mag.wantsLayer = true
        mag.image = Self.inkSymbol()
        mag.imagePosition = .imageOnly
        mag.imageScaling = .scaleNone
        mag.toolTip = "Поиск (⌘F)"
        self.mag = mag

        // The motion: the glass stretches out of the magnifier and folds back
        // into it. Open, the magnifier is the field's small one (13 pt against
        // the button's 16): it shrinks with the same spring.
        let clock = DisplayClock()
        let spring = Tuning.search
        let magLayer = mag.layer
        let magBounds = mag.bounds.size
        let motion = Animated(clock: clock, law: spring, x: 0) { [weak glass, weak field] p in
            let w = Self.folded + (Self.open - Self.folded) * p
            glass?.frame = NSRect(x: Self.open - w, y: 0, width: w, height: Self.height)
            field?.alphaValue = CGFloat(min(max((p - 0.35) / 0.65, 0.0), 1.0))
            // Folded, the field takes no clicks.
            field?.isHidden = p < 0.01
            if let magLayer {
                // CUSTOM-VIEW: layer scale, no native control animates a
                // button image's size (v1 `bind::scale`: scaled about the
                // centre, the layer's anchor left at its corner — a bare
                // MakeScale rides the corner anchor and the icon drifts).
                CATransaction.begin()
                CATransaction.setDisableActions(true)
                let s = 1.0 - (1.0 - 13.0 / 16.0) * min(max(p, 0.0), 1.0)
                let cx = Double(magBounds.width / 2.0)
                let cy = Double(magBounds.height / 2.0)
                var t = CATransform3DMakeTranslation(cx, cy, 0)
                t = CATransform3DScale(t, s, s, 1)
                t = CATransform3DTranslate(t, -cx, -cy, 0)
                magLayer.transform = t
                CATransaction.commit()
            }
        }
        self.motion = motion

        super.init()
        host.addSubview(glass)
        content.addSubview(field)
        content.addSubview(mag)

        // Clicking the magnifier stretches the glass into the field.
        mag.target = self
        mag.action = #selector(magPressed)
        // Every change of the text, typed or pasted, narrows the board.
        field.target = self
        field.action = #selector(textChanged)
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(textChanged),
            name: NSControl.textDidChangeNotification,
            object: field
        )
        installMonitor()
    }

    deinit {
        if let monitor {
            NSEvent.removeMonitor(monitor)
        }
        NotificationCenter.default.removeObserver(self)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    /// Stretches into the field and gives it the cursor (v1 `expand`).
    func expand() {
        if !openFlag {
            openFlag = true
            motion?.to(1.0)
        }
        if let w = field.window {
            w.makeFirstResponder(field)
        }
    }

    /// Folds back to the button (v1 `fold`).
    func fold() {
        if openFlag {
            openFlag = false
            motion?.to(0.0)
        }
    }

    private var editing: Bool {
        field.currentEditor() != nil
    }

    @objc private func magPressed() {
        expand()
    }

    @objc private func textChanged() {
        onText?(field.stringValue)
    }

    /// A click outside the open field ends editing (an empty field folds);
    /// Esc clears it, shows the whole board and folds (v1 `install_monitor`).
    private func installMonitor() {
        monitor = NSEvent.addLocalMonitorForEvents(
            matching: [.leftMouseDown, .rightMouseDown, .keyDown]
        ) { [weak self] event in
            guard let self, self.editing, let win = self.field.window else { return event }
            if event.type == .keyDown {
                if event.keyCode == 53 {
                    // Esc: clear the field, drop the filter and fold.
                    self.field.stringValue = ""
                    self.field.sendAction(self.field.action, to: self.field.target)
                    win.makeFirstResponder(nil)
                    self.fold()
                    return nil
                }
                return event
            }
            let r = self.glass.convert(self.glass.bounds, to: nil)
            let p = event.locationInWindow
            let inside = p.x >= r.origin.x && p.x <= r.origin.x + r.width
                && p.y >= r.origin.y && p.y <= r.origin.y + r.height
            let same = event.window === win
            if !inside || !same {
                let empty = self.field.stringValue.isEmpty
                win.makeFirstResponder(nil)
                if empty {
                    self.fold()
                }
            }
            return event
        }
    }

    /// The magnifier in the header's ink (v1 `ink_symbol`: palette color,
    /// large scale — v2's `headerGlyph` token, the owner's «на тон светлее»).
    private static func inkSymbol() -> NSImage? {
        let colors = [Palette.headerGlyph]
        var config = NSImage.SymbolConfiguration(paletteColors: colors)
        config = config.applying(.init(scale: .large))
        return NSImage(systemSymbolName: SymbolName.magnifyingglass, accessibilityDescription: "Поиск")?
            .withSymbolConfiguration(config)
    }

    private static func placeholder(_ s: String) -> NSAttributedString {
        NSAttributedString(
            string: s,
            attributes: [
                .foregroundColor: NSColor.tertiaryLabelColor,
                .font: NSFont.systemFont(ofSize: 13),
            ]
        )
    }
}

/// A host view that swallows nothing itself: clicks on its empty areas fall
/// through to the bar behind it (v1 `classes.rs PassView`).
// CUSTOM-VIEW: no native control offers a click-through container.
final class PassThroughView: NSView {
    override func hitTest(_ point: NSPoint) -> NSView? {
        let view = super.hitTest(point)
        return view === self ? nil : view
    }
}
