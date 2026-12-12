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
        in context: CGContext
    ) {
        // The outer ring is a cut-out, not a colour: everything is drawn in
        // a transparency layer and the ring clears the images behind it, so
        // it shows whatever is under the block (window, selection active or
        // inactive, light theme). Owner 2026-12-12: «пробуй маски».
        context.beginTransparencyLayer(auxiliaryInfo: nil)
        defer { context.endTransparencyLayer() }
        let pad = Layout.imageStackPad
        if paths.count >= 2 {
            drawStack(Array(paths.prefix(3)), at: point, background: background, wiggle: wiggle, in: context)
            return
        }
        // One image: the frame's height, its own proportions.
        guard let path = paths.first else { return }
        let size = fitted(path, in: CGSize(width: 216, height: Layout.imageSingleSize.height))
        let rect = CGRect(x: point.x, y: point.y + pad, width: size.width, height: size.height)
        context.saveGState()
        context.translateBy(x: rect.midX, y: rect.midY)
        context.rotate(by: shake(wiggle, 0))
        drawImage(
            path, in: rect.offsetBy(dx: -rect.midX, dy: -rect.midY),
            radius: Layout.imageRadius, background: background, context: context
        )
        context.restoreGState()
    }

    /// The largest size with the picture's proportions inside `box`.
    static func fitted(_ path: String, in box: CGSize) -> CGSize {
        guard let size = thumbnail(path)?.size, size.width > 0, size.height > 0 else { return box }
        let scale = min(box.width / size.width, box.height / size.height)
        return CGSize(width: size.width * scale, height: size.height * scale)
    }

    /// Sketch: front image straight at (20, 20), the others turned +6° (45.9, 12)
    /// and −5° (1.6, 3.5); all 82×40. Centres below come from those frames.
    /// ±1.5° at ~7 Hz, each image out of phase with the next (iOS jiggle).
    private static func shake(_ clock: Double?, _ index: Int) -> CGFloat {
        guard let clock else { return 0 }
        return CGFloat(sin(clock * 2 * .pi * 7 + Double(index) * 1.9)) * 1.5 * .pi / 180
    }

    private static func drawStack(_ paths: [String], at point: CGPoint, background: NSColor, wiggle: Double?, in context: CGContext) {
        // Back to front: −5° (third), +6° (second), straight (first).
        var layers: [(path: String, center: CGPoint, degrees: CGFloat)] = []
        if paths.count > 2 { layers.append((paths[2], CGPoint(x: 36.5, y: 20.7), -5)) }
        layers.append((paths[1], CGPoint(x: 74.5, y: 28.0), 6))
        layers.append((paths[0], CGPoint(x: 52.3, y: 34.9), 0))
        // The stack starts at the text's edge, whatever the pictures' widths.
        let left = layers.map { $0.center.x - fitted($0.path, in: Layout.imageStackSize).width / 2 }.min() ?? 0
        for (index, layer) in layers.enumerated() {
            context.saveGState()
            context.translateBy(x: point.x - left + layer.center.x, y: point.y + layer.center.y)
            // Sketch turns counter-clockwise for positive angles; the view is flipped.
            context.rotate(by: -layer.degrees * .pi / 180 + shake(wiggle, index))
            let size = fitted(layer.path, in: Layout.imageStackSize)
            let rect = CGRect(x: -size.width / 2, y: -size.height / 2, width: size.width, height: size.height)
            drawImage(layer.path, in: rect, radius: Layout.imageStackRadius, background: background, context: context)
            context.restoreGState()
        }
    }

    /// A rounded rectangle with continuous (squircle) corners, like
    /// `CALayer.cornerCurve = .continuous`.
    static func continuous(_ r: CGRect, _ radius: CGFloat) -> NSBezierPath {
        let rad = min(radius, min(r.width, r.height) / 2)
        let k = min(rad * 1.528665, min(r.width, r.height) / 2)  // where the curve starts
        let p = NSBezierPath()
        let (x0, y0, x1, y1) = (r.minX, r.minY, r.maxX, r.maxY)
        // Each corner: line to (corner - k), cubic to (corner - k) on the other
        // side, with control points pulled toward the corner (Apple's ratio).
        // Controls pulled toward the corner so the visible radius matches
        // `radius` (0.36 read as ~11 pt for an 8 pt corner, owner 2026-12-12).
        let b = k * 0.177
        p.move(to: CGPoint(x: x0 + k, y: y0))
        p.line(to: CGPoint(x: x1 - k, y: y0))
        p.curve(to: CGPoint(x: x1, y: y0 + k), controlPoint1: CGPoint(x: x1 - b, y: y0), controlPoint2: CGPoint(x: x1, y: y0 + b))
        p.line(to: CGPoint(x: x1, y: y1 - k))
        p.curve(to: CGPoint(x: x1 - k, y: y1), controlPoint1: CGPoint(x: x1, y: y1 - b), controlPoint2: CGPoint(x: x1 - b, y: y1))
        p.line(to: CGPoint(x: x0 + k, y: y1))
        p.curve(to: CGPoint(x: x0, y: y1 - k), controlPoint1: CGPoint(x: x0 + b, y: y1), controlPoint2: CGPoint(x: x0, y: y1 - b))
        p.line(to: CGPoint(x: x0, y: y0 + k))
        p.curve(to: CGPoint(x: x0 + k, y: y0), controlPoint1: CGPoint(x: x0, y: y0 + b), controlPoint2: CGPoint(x: x0 + b, y: y0))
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
