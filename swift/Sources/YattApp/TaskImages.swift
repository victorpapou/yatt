import AppKit
import ImageIO
import YattUI

/// The images of a task under its text: one image, two side by side, or from
/// three up a turned stack (Sketch Check States: Image, Image Copy).
@MainActor
enum TaskImages {
    private static let cache = NSCache<NSString, NSImage>()

    /// Draws the block whose top-left is `point` (the stack's top, i.e. under
    /// the gap below the text). The view is flipped (y grows downwards).
    /// `wiggle` is a clock in seconds while the task is selected (the iOS
    /// edit-mode shake), `nil` at rest.
    static func draw(
        paths: [String], at point: CGPoint, background: NSColor, wiggle: Double? = nil,
        shuffle: (from: [String], progress: CGFloat)? = nil, in context: CGContext
    ) {
        // The outer ring is a cut-out, not a colour: everything is drawn in
        // a transparency layer and the ring clears the images behind it, so
        // it shows whatever is under the block (window, selection active or
        // inactive, light theme). Owner 2026-12-12: «пробуй маски».
        context.beginTransparencyLayer(auxiliaryInfo: nil)
        defer { context.endTransparencyLayer() }
        let items = shuffle.map { moving(from: $0.from, to: paths, progress: $0.progress) } ?? layout(paths)
        for (index, item) in items.enumerated() {
            context.saveGState()
            context.translateBy(x: point.x + item.rect.midX, y: point.y + item.rect.midY)
            // Sketch turns counter-clockwise for positive angles; the view is flipped.
            context.rotate(by: -item.degrees * .pi / 180 + shake(wiggle, index))
            drawImage(
                item.path, in: item.rect.offsetBy(dx: -item.rect.midX, dy: -item.rect.midY),
                radius: paths.count == 1 ? Layout.imageRadius : Layout.imageStackRadius,
                background: background, context: context
            )
            context.restoreGState()
        }
    }

    /// A stack being re-dealt, back to front: every card travels to its new
    /// place; the one coming forward swings out to the side and lays itself
    /// on top, changing its depth while it is clear of the others.
    private static func moving(
        from old: [String], to new: [String], progress: CGFloat
    ) -> [(path: String, rect: CGRect, degrees: CGFloat)] {
        let before = layout(old), after = layout(new)
        // Smooth start and landing.
        let t = progress * progress * (3 - 2 * progress)
        let lift = sin(.pi * t)
        let front = new.first
        var items = after.map { card -> (path: String, rect: CGRect, degrees: CGFloat) in
            let start = before.first { $0.path == card.path } ?? card
            var center = CGPoint(
                x: start.rect.midX + (card.rect.midX - start.rect.midX) * t,
                y: start.rect.midY + (card.rect.midY - start.rect.midY) * t
            )
            var size = CGSize(
                width: start.rect.width + (card.rect.width - start.rect.width) * t,
                height: start.rect.height + (card.rect.height - start.rect.height) * t
            )
            var degrees = start.degrees + (card.degrees - start.degrees) * t
            if card.path == front, old.first != front {
                let side: CGFloat = start.rect.midX < card.rect.midX ? -1 : 1
                center.x += side * 46 * lift
                center.y -= 10 * lift
                degrees -= side * 9 * lift
                size = CGSize(width: size.width * (1 + 0.1 * lift), height: size.height * (1 + 0.1 * lift))
            }
            let rect = CGRect(x: center.x - size.width / 2, y: center.y - size.height / 2, width: size.width, height: size.height)
            return (card.path, rect, degrees)
        }
        if progress < 0.5 {
            // Still in the old depth order.
            let order = before.map(\.path)
            items.sort { (order.firstIndex(of: $0.path) ?? -1) < (order.firstIndex(of: $1.path) ?? -1) }
        }
        return items
    }

    /// The owner's rule (2026-12-12): every picture is inscribed in a circle
    /// of one diameter, so wide and tall ones weigh the same. Its diagonal is
    /// the diameter; its proportions are its own.
    static func inscribed(_ path: String) -> CGSize {
        let diameter = Layout.imageCircleDiameter
        guard let size = thumbnail(path)?.size, size.width > 0, size.height > 0 else {
            return CGSize(width: diameter * 0.8, height: diameter * 0.6)
        }
        let scale = diameter / hypot(size.width, size.height)
        return CGSize(width: size.width * scale, height: size.height * scale)
    }

    /// Where each picture goes, back to front, in block coordinates: the
    /// leftmost starts at x = 0, the highest at the stack's top padding.
    private static func layout(_ paths: [String]) -> [(path: String, rect: CGRect, degrees: CGFloat)] {
        let shown = Array(paths.prefix(3))
        // Centres relative to the front picture, and its turn.
        let places: [(dx: CGFloat, dy: CGFloat, degrees: CGFloat)] = [(0, 0, 0), (42, -10, 6), (-36, -13, -5)]
        let items = zip(shown, places).map { path, place in
            let size = inscribed(path)
            return (
                path: path,
                rect: CGRect(x: place.dx - size.width / 2, y: place.dy - size.height / 2, width: size.width, height: size.height),
                degrees: place.degrees
            )
        }
        let left = items.map(\.rect.minX).min() ?? 0
        let top = items.map(\.rect.minY).min() ?? 0
        return items.reversed().map {
            ($0.path, $0.rect.offsetBy(dx: -left, dy: Layout.imageStackPad - top), $0.degrees)
        }
    }

    /// Gap plus pictures: the room a task with images needs under its text.
    static func blockHeight(_ paths: [String]) -> CGFloat {
        guard !paths.isEmpty else { return 0 }
        let bottom = layout(paths).map(\.rect.maxY).max() ?? 0
        return ceil(Layout.imageGap + bottom + Layout.imageStackPad)
    }

    /// ±1.5° at ~7 Hz, each image out of phase with the next (iOS jiggle).
    private static func shake(_ clock: Double?, _ index: Int) -> CGFloat {
        guard let clock else { return 0 }
        return CGFloat(sin(clock * 2 * .pi * 7 + Double(index) * 1.9)) * 1.5 * .pi / 180
    }

    /// A rounded rectangle with Apple's continuous corners (the curve of
    /// `CALayer.cornerCurve = .continuous`: three Béziers per corner that
    /// start 1.53 radii before it).
    static func continuous(_ r: CGRect, _ radius: CGFloat) -> NSBezierPath {
        let rad = max(0, min(radius, min(r.width, r.height) / 2 / 1.52866483))
        let p = NSBezierPath()
        // Each corner: the point it turns at, and unit vectors back along the
        // edge it comes from and on along the edge it leaves by.
        let corners: [(CGPoint, CGVector, CGVector)] = [
            (CGPoint(x: r.maxX, y: r.minY), CGVector(dx: -1, dy: 0), CGVector(dx: 0, dy: 1)),
            (CGPoint(x: r.maxX, y: r.maxY), CGVector(dx: 0, dy: -1), CGVector(dx: -1, dy: 0)),
            (CGPoint(x: r.minX, y: r.maxY), CGVector(dx: 1, dy: 0), CGVector(dx: 0, dy: -1)),
            (CGPoint(x: r.minX, y: r.minY), CGVector(dx: 0, dy: 1), CGVector(dx: 1, dy: 0)),
        ]
        for (index, (corner, back, on)) in corners.enumerated() {
            // `a` radii back along the incoming edge, `b` along the outgoing.
            func at(_ a: CGFloat, _ b: CGFloat) -> CGPoint {
                CGPoint(
                    x: corner.x + (back.dx * a + on.dx * b) * rad,
                    y: corner.y + (back.dy * a + on.dy * b) * rad
                )
            }
            if index == 0 { p.move(to: at(1.52866483, 0)) } else { p.line(to: at(1.52866483, 0)) }
            p.curve(to: at(0.63149399, 0.07491100), controlPoint1: at(1.08849323, 0), controlPoint2: at(0.86840689, 0))
            p.curve(to: at(0.07491100, 0.63149399), controlPoint1: at(0.37282392, 0.16905899), controlPoint2: at(0.16905899, 0.37282392))
            p.curve(to: at(0, 1.52866483), controlPoint1: at(0, 0.86840689), controlPoint2: at(0, 1.08849323))
        }
        p.close()
        return p
    }

    /// A ring of `width` just outside `rect` (corner radius grows with it).
    private static func ring(_ rect: CGRect, radius: CGFloat, width: CGFloat, color: NSColor) {
        let path = continuous(rect.insetBy(dx: -width, dy: -width), radius + width)
        path.append(continuous(rect, radius))
        path.windingRule = .evenOdd
        color.setFill()
        path.fill()
    }

    private static func drawImage(
        _ path: String, in rect: CGRect, radius: CGFloat, background: NSColor, context: CGContext
    ) {
        let shape = continuous(rect, radius)
        NSGraphicsContext.saveGraphicsState()
        shape.addClip()
        if let image = thumbnail(path) {
            // `rect` already has the image's proportions.
            image.draw(
                in: rect, from: NSRect(origin: .zero, size: image.size),
                operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil
            )
        } else {
            NSColor.quaternaryLabelColor.setFill()
            rect.fill()
        }
        NSGraphicsContext.restoreGraphicsState()
        // Sketch «Картинка»: the rings sit Outside the image (it keeps its
        // whole frame): 2 pt in the window fill, then 0.5 pt #121212 on top,
        // and a 1 pt rim Inside in white 25%.
        context.saveGState()
        context.setBlendMode(.clear)
        ring(rect, radius: radius, width: Layout.imageBorderWidth, color: .black)
        context.restoreGState()
        ring(rect, radius: radius, width: Layout.imageHairWidth, color: Palette.imageHair)
        let rim = continuous(
            rect.insetBy(dx: Layout.imageRimWidth / 2, dy: Layout.imageRimWidth / 2),
            radius - Layout.imageRimWidth / 2
        )
        rim.lineWidth = Layout.imageRimWidth
        Palette.imageRim.setStroke()
        rim.stroke()
    }

    /// Image files on the pasteboard, or the pasted image bytes written to a
    /// temporary file (the core copies it into `attachments/`; `cleanup`
    /// removes the temporary one). Text on the pasteboard wins: `nil`.
    static func pasteboardImageFiles(_ pasteboard: NSPasteboard) -> (paths: [String], cleanup: () -> Void)? {
        if let urls = pasteboard.readObjects(
            forClasses: [NSURL.self],
            options: [.urlReadingFileURLsOnly: true, .urlReadingContentsConformToTypes: ["public.image"]]
        ) as? [URL], !urls.isEmpty {
            return (urls.map(\.path), {})
        }
        if pasteboard.string(forType: .string) != nil { return nil }
        guard let data = pasteboard.data(forType: .png) ?? pasteboard.data(forType: .tiff),
              let bitmap = NSBitmapImageRep(data: data),
              let png = bitmap.representation(using: .png, properties: [:])
        else { return nil }
        let url = FileManager.default.temporaryDirectory
            .appendingPathComponent("pasted-\(UUID().uuidString).png")
        guard (try? png.write(to: url)) != nil else { return nil }
        return ([url.path], { try? FileManager.default.removeItem(at: url) })
    }

    static func thumbnail(_ path: String) -> NSImage? {
        if let hit = cache.object(forKey: path as NSString) { return hit }
        guard let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil),
              let cg = CGImageSourceCreateThumbnailAtIndex(source, 0, [
                  kCGImageSourceCreateThumbnailFromImageAlways: true,
                  kCGImageSourceCreateThumbnailWithTransform: true,
                  // The pane shows pictures up to 560 pt wide, on 2x screens.
                  kCGImageSourceThumbnailMaxPixelSize: 1120,
              ] as CFDictionary)
        else { return nil }
        let image = NSImage(cgImage: cg, size: NSSize(width: cg.width, height: cg.height))
        cache.setObject(image, forKey: path as NSString)
        return image
    }
}
