import AppKit

/// AppKit-native Liquid Glass capsule with drawn glyphs.
///
/// Phase-1 counterpart of the SwiftUI `GlassCapsule`: same material rules —
/// `NSGlassEffectView` regular style, radius = height/2, reduced shadow radius,
/// interactive — with an `NSVisualEffectView` fallback. The content container
/// is a plain `NSView` (not flipped) so SF Symbols are not mirrored.
public final class GlassButton: NSView {
    public enum GlyphContent {
        case symbol(String)
        case text(String)
    }

    /// One glyph inside the capsule. `frame` is top-left based, local to the
    /// capsule, exactly as the Sketch frames read.
    public struct Glyph {
        public var content: GlyphContent
        public var size: CGFloat
        public var color: RGBA
        public var frame: CGRect

        public init(content: GlyphContent, size: CGFloat, color: RGBA, frame: CGRect) {
            self.content = content
            self.size = size
            self.color = color
            self.frame = frame
        }
    }

    /// Surface material: Liquid Glass, or a flat fill for the header
    /// capsules (user decision — the mock's `#333` look, no glass).
    public enum Style {
        case glass
        case flat(RGBA)
    }

    private var glyphs: [Glyph] = []
    private var action: (() -> Void)?
    private var style: Style = .glass
    private var surface: NSView?
    private var content: NSView?
    private var rendered: [(glyph: Glyph, view: NSView)] = []

    public init(frame: CGRect, glyphs: [Glyph], style: Style = .glass, action: (() -> Void)? = nil) {
        self.glyphs = glyphs
        self.style = style
        self.action = action
        super.init(frame: frame)
        wantsLayer = true
        buildSurface()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    public func setGlyphs(_ glyphs: [Glyph]) {
        guard self.glyphs.map(descriptor) != glyphs.map(descriptor) else { return }
        self.glyphs = glyphs
        renderGlyphs()
    }

    public func setAction(_ action: (() -> Void)?) {
        self.action = action
    }

    private func buildSurface() {
        let radius = bounds.height / 2
        let surface = Self.makeSurface(radius: radius, style: style)
        surface.frame = bounds
        surface.autoresizingMask = [.width, .height]
        addSubview(surface)
        self.surface = surface
        self.content = Self.contentView(of: surface)

        let press = NSClickGestureRecognizer(target: self, action: #selector(clicked))
        surface.addGestureRecognizer(press)
        renderGlyphs()
    }

    override public func layout() {
        super.layout()
        surface?.frame = bounds
        content?.frame = surface?.bounds ?? bounds
        // Corner radius follows the final height.
        if let glass = surface as? NSGlassEffectView {
            glass.cornerRadius = bounds.height / 2
        } else {
            surface?.layer?.cornerRadius = bounds.height / 2
        }
        positionGlyphs()
    }

    override public func mouseDown(with event: NSEvent) {
        action?()
    }

    @objc private func clicked() {
        action?()
    }

    private func renderGlyphs() {
        guard let content else { return }
        for (_, view) in rendered {
            view.removeFromSuperview()
        }
        rendered = glyphs.map { glyph in
            let view = makeView(for: glyph)
            content.addSubview(view)
            return (glyph, view)
        }
        positionGlyphs()
    }

    private func positionGlyphs() {
        guard let content else { return }
        let height = content.bounds.height
        for (glyph, view) in rendered {
            let centerY = height - glyph.frame.midY
            let centerX = glyph.frame.midX
            if let field = view as? NSTextField {
                let fit = field.fittingSize
                let w = max(glyph.frame.width, fit.width)
                let h = max(glyph.frame.height, fit.height)
                view.frame = CGRect(
                    x: centerX - w / 2,
                    y: centerY - h / 2,
                    width: w,
                    height: h
                )
            } else {
                view.frame = CGRect(
                    x: glyph.frame.origin.x,
                    y: height - glyph.frame.origin.y - glyph.frame.height,
                    width: glyph.frame.width,
                    height: glyph.frame.height
                )
            }
        }
    }

    private func makeView(for glyph: Glyph) -> NSView {
        switch glyph.content {
        case .symbol(let name):
            let imageView = NSImageView(frame: .zero)
            let configuration = NSImage.SymbolConfiguration(paletteColors: [glyph.color.nsColor])
            imageView.image = NSImage(systemSymbolName: name, accessibilityDescription: nil)?
                .withSymbolConfiguration(configuration)
            imageView.imageScaling = .scaleProportionallyUpOrDown
            return imageView

        case .text(let text):
            let field = NSTextField(labelWithString: text)
            field.font = .systemFont(ofSize: glyph.size)
            field.textColor = glyph.color.nsColor
            field.alignment = .center
            field.lineBreakMode = .byClipping
            return field
        }
    }

    private func descriptor(_ glyph: Glyph) -> String {
        let content: String
        switch glyph.content {
        case .symbol(let name): content = "s:\(name)"
        case .text(let text): content = "t:\(text)"
        }
        return "\(content)|\(glyph.size)|\(glyph.color.red),\(glyph.color.green),\(glyph.color.blue),\(glyph.color.alpha)|\(glyph.frame)"
    }

    private static func makeSurface(radius: CGFloat, style: Style) -> NSView {
        if case .flat(let fill) = style {
            let view = NSView(frame: .zero)
            view.wantsLayer = true
            view.layer?.backgroundColor = fill.nsColor.cgColor
            view.layer?.cornerRadius = radius
            view.layer?.masksToBounds = true
            return view
        }
        if #available(macOS 26.0, *) {
            let glass = NSGlassEffectView()
            glass.style = .regular
            glass.cornerRadius = radius
            if #available(macOS 27.0, *) {
                glass.effectIsInteractive = true
            }
            if glass.responds(to: NSSelectorFromString("setUseReducedShadowRadius:")) {
                glass.setValue(true, forKey: "useReducedShadowRadius")
            }
            let content = NSView(frame: .zero)
            glass.contentView = content
            return glass
        }

        let fallback = NSVisualEffectView()
        fallback.material = .popover
        fallback.blendingMode = .withinWindow
        fallback.state = .active
        fallback.wantsLayer = true
        fallback.layer?.cornerRadius = radius
        fallback.layer?.masksToBounds = true
        fallback.layer?.borderWidth = 0.5
        fallback.layer?.borderColor = NSColor.separatorColor.cgColor
        return fallback
    }

    private static func contentView(of surface: NSView) -> NSView {
        if #available(macOS 26.0, *), let glass = surface as? NSGlassEffectView {
            return glass.contentView ?? glass
        }
        return surface
    }
}
