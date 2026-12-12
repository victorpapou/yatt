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
    static func draw(paths: [String], at point: CGPoint, background: NSColor, in context: CGContext) {
        let pad = Layout.imageStackPad
        if paths.count >= 3 {
            drawStack(Array(paths.prefix(3)), at: point, background: background, in: context)
            return
        }
        let single = Layout.imageSingleSize
        let width = paths.count == 2 ? (216 - 8) / 2 : single.width
        for (index, path) in paths.enumerated() {
            let rect = CGRect(
                x: point.x + CGFloat(index) * (width + 8),
                y: point.y + pad,
                width: width,
                height: single.height
            )
            drawImage(path, in: rect, radius: Layout.imageRadius, background: background, context: context)
        }
    }

    /// Sketch: front image straight at (20, 20), the others turned +6° (45.9, 12)
    /// and −5° (1.6, 3.5); all 82×40. Centres below come from those frames.
    private static func drawStack(_ paths: [String], at point: CGPoint, background: NSColor, in context: CGContext) {
        let size = Layout.imageStackSize
        // Back to front: −5° (third), +6° (second), straight (first).
        let layers: [(path: String, center: CGPoint, degrees: CGFloat)] = [
            (paths[2], CGPoint(x: 42.6, y: 23.5), -5),
            (paths[1], CGPoint(x: 86.9, y: 32), 6),
            (paths[0], CGPoint(x: 61, y: 40), 0),
        ]
        for layer in layers {
            context.saveGState()
            context.translateBy(x: point.x + layer.center.x, y: point.y + layer.center.y)
            // Sketch turns counter-clockwise for positive angles; the view is flipped.
            context.rotate(by: -layer.degrees * .pi / 180)
            let rect = CGRect(x: -size.width / 2, y: -size.height / 2, width: size.width, height: size.height)
            drawImage(layer.path, in: rect, radius: Layout.imageStackRadius, background: background, context: context)
            context.restoreGState()
        }
    }

    /// A ring of `width` just outside `rect` (corner radius grows with it).
    private static func ring(_ rect: CGRect, radius: CGFloat, width: CGFloat, color: NSColor) {
        let path = NSBezierPath(
            roundedRect: rect.insetBy(dx: -width, dy: -width),
            xRadius: radius + width, yRadius: radius + width
        )
        path.append(NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius))
        path.windingRule = .evenOdd
        color.setFill()
        path.fill()
    }

    private static func drawImage(
        _ path: String, in rect: CGRect, radius: CGFloat, background: NSColor, context: CGContext
    ) {
        let shape = NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius)
        NSGraphicsContext.saveGraphicsState()
        shape.addClip()
        if let image = thumbnail(path) {
            // Aspect fill: crop the longer side to the frame's proportion.
            let source = image.size
            let scale = max(rect.width / source.width, rect.height / source.height)
            let crop = NSSize(width: rect.width / scale, height: rect.height / scale)
            image.draw(
                in: rect,
                from: NSRect(
                    x: (source.width - crop.width) / 2, y: (source.height - crop.height) / 2,
                    width: crop.width, height: crop.height
                ),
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
        ring(rect, radius: radius, width: Layout.imageBorderWidth, color: background)
        ring(rect, radius: radius, width: Layout.imageHairWidth, color: Palette.imageHair)
        let rim = NSBezierPath(
            roundedRect: rect.insetBy(dx: Layout.imageRimWidth / 2, dy: Layout.imageRimWidth / 2),
            xRadius: radius - Layout.imageRimWidth / 2, yRadius: radius - Layout.imageRimWidth / 2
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
                  kCGImageSourceThumbnailMaxPixelSize: 480,
              ] as CFDictionary)
        else { return nil }
        let image = NSImage(cgImage: cg, size: NSSize(width: cg.width, height: cg.height))
        cache.setObject(image, forKey: path as NSString)
        return image
    }
}
