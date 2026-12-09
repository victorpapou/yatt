import AppKit

/// The account avatar as a glass disc: `NSGlassEffectView`, radius 18, the
/// picture edge to edge inside (mock §3: 36 × 36, opacity 0.9). Falls back to
/// `NSVisualEffectView` where the glass material is unavailable.
final class AvatarDiscView: NSView {
    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = frameRect.height / 2
        layer?.masksToBounds = true
        alphaValue = 0.9

        if #available(macOS 26.0, *) {
            let glass = NSGlassEffectView()
            glass.style = .regular
            glass.cornerRadius = frameRect.height / 2
            if #available(macOS 27.0, *) {
                glass.effectIsInteractive = true
            }
            let image = NSImageView(frame: bounds)
            image.image = Self.loadImage()
            image.imageScaling = .scaleProportionallyUpOrDown
            image.autoresizingMask = [.width, .height]
            glass.contentView = image
            glass.frame = bounds
            glass.autoresizingMask = [.width, .height]
            addSubview(glass)
        } else {
            let fallback = NSVisualEffectView()
            fallback.material = .popover
            fallback.blendingMode = .withinWindow
            fallback.state = .active
            fallback.wantsLayer = true
            fallback.layer?.cornerRadius = frameRect.height / 2
            fallback.layer?.masksToBounds = true
            let image = NSImageView(frame: bounds.insetBy(dx: 1, dy: 1))
            image.image = Self.loadImage()
            image.imageScaling = .scaleProportionallyUpOrDown
            image.autoresizingMask = [.width, .height]
            fallback.addSubview(image)
            addSubview(fallback)
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    private static func loadImage() -> NSImage? {
        if let url = Bundle.main.url(forResource: "avatar@2x", withExtension: "png") {
            return NSImage(contentsOf: url)
        }
        let repoRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent() // YattApp
            .deletingLastPathComponent() // Sources
            .deletingLastPathComponent() // swift
            .deletingLastPathComponent() // repo root
        let url = repoRoot.appendingPathComponent("design/images/avatar@2x.png")
        return NSImage(contentsOf: url)
    }
}
