import AppKit
import SwiftUI

/// A native Liquid Glass capsule with AppKit-drawn glyphs.
///
/// The material is `NSGlassEffectView` (regular style, reduced shadow radius,
/// interactive) and falls back to an `NSVisualEffectView` popover material on
/// systems without glass. The content container is deliberately not flipped:
/// a flipped container mirrors symbol bitmaps.
public struct GlassCapsule: NSViewRepresentable {
    public enum GlyphContent {
        case symbol(String)
        case text(String)
    }

    /// One glyph inside the capsule. `frame` is top-left based and local to the
    /// capsule, exactly as the Sketch frames read.
    public struct Glyph {
        public var content: GlyphContent
        public var size: CGFloat
        public var color: RGBA
        public var frame: CGRect

        public init(
            content: GlyphContent,
            size: CGFloat,
            color: RGBA,
            frame: CGRect
        ) {
            self.content = content
            self.size = size
            self.color = color
            self.frame = frame
        }
    }

    public var glyphs: [Glyph]
    public var action: () -> Void

    public init(glyphs: [Glyph], action: @escaping () -> Void = {}) {
        self.glyphs = glyphs
        self.action = action
    }

    public func makeCoordinator() -> Coordinator {
        Coordinator(action: action)
    }

    public func makeNSView(context: Context) -> NSView {
        let host = GlassHostView(frame: .zero)
        host.action = context.coordinator

        let radius = host.bounds.height / 2
        let surface = Self.makeSurface(radius: radius)
        surface.frame = host.bounds
        surface.autoresizingMask = [.width, .height]
        host.addSubview(surface)
        host.surface = surface
        host.content = Self.contentView(of: surface)

        let press = NSClickGestureRecognizer(
            target: context.coordinator,
            action: #selector(Coordinator.clicked)
        )
        surface.addGestureRecognizer(press)

        host.render(glyphs)
        return host
    }

    public func updateNSView(_ host: NSView, context: Context) {
        guard let host = host as? GlassHostView else { return }
        context.coordinator.action = action
        host.render(glyphs)
    }

    public final class Coordinator: NSObject {
        var action: () -> Void

        init(action: @escaping () -> Void) {
            self.action = action
        }

        @objc func clicked() {
            action()
        }
    }

    private static func makeSurface(radius: CGFloat) -> NSView {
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

/// Capsules have fixed frames; no layout pass is needed beyond the first one.
private final class GlassHostView: NSView {
    weak var action: GlassCapsule.Coordinator?
    var surface: NSView?
    var content: NSView?
    private var rendered: [(glyph: GlassCapsule.Glyph, view: NSView)] = []

    override func layout() {
        super.layout()
        surface?.frame = bounds
        content?.frame = surface?.bounds ?? bounds
        positionGlyphs()
    }

    func render(_ glyphs: [GlassCapsule.Glyph]) {
        // Rebuild only when the glyph descriptions change.
        guard rendered.map { $0.glyph }.map(descriptor) != glyphs.map(descriptor) else { return }

        for (_, view) in rendered {
            view.removeFromSuperview()
        }
        rendered = glyphs.map { glyph in
            let view = makeView(for: glyph)
            content?.addSubview(view)
            return (glyph, view)
        }
        positionGlyphs()
    }

    private func positionGlyphs() {
        guard let content else { return }
        for (glyph, view) in rendered {
            let height = content.bounds.height
            view.frame = CGRect(
                x: glyph.frame.origin.x,
                y: height - glyph.frame.origin.y - glyph.frame.height,
                width: glyph.frame.width,
                height: glyph.frame.height
            )
        }
    }

    private func makeView(for glyph: GlassCapsule.Glyph) -> NSView {
        switch glyph.content {
        case .symbol(let name):
            let imageView = NSImageView(frame: .zero)
            let configuration = NSImage.SymbolConfiguration(
                paletteColors: [glyph.color.nsColor]
            )
            let image = NSImage(
                systemSymbolName: name,
                accessibilityDescription: nil
            )?.withSymbolConfiguration(configuration)
            imageView.image = image
            imageView.imageScaling = .scaleProportionallyUpOrDown
            return imageView

        case .text(let text):
            let field = NSTextField(labelWithString: text)
            field.font = .systemFont(ofSize: glyph.size)
            field.textColor = glyph.color.nsColor
            field.alignment = .center
            field.lineBreakMode = .byClipping
            field.isEditable = false
            field.isSelectable = false
            field.isBezeled = false
            field.drawsBackground = false
            return field
        }
    }

    private func descriptor(_ glyph: GlassCapsule.Glyph) -> String {
        let content: String
        switch glyph.content {
        case .symbol(let name): content = "s:\(name)"
        case .text(let text): content = "t:\(text)"
        }
        return "\(content)|\(glyph.size)|\(glyph.color.red),\(glyph.color.green),\(glyph.color.blue),\(glyph.color.alpha)|\(glyph.frame)"
    }

    private func matches(_ lhs: GlassCapsule.Glyph, _ rhs: GlassCapsule.Glyph) -> Bool {
        descriptor(lhs) == descriptor(rhs)
    }
}
