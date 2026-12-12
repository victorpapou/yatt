import AppKit
import YattUI

/// Lists in the page body. The page stores markdown (`- item`, `1. item`,
/// `- [ ] item`); the editor shows a bullet or a checkbox in place of the
/// marker, as Notion does.
@MainActor
enum PageLists {
    static let bullet = "•  "
    /// Width of one level of nesting; shown as a tab, stored as two spaces.
    static let indentStep: CGFloat = 24

    /// The box standing for `- [ ] ` / `- [x] `.
    final class CheckAttachment: NSTextAttachment {
        let checked: Bool

        @MainActor
        init(checked: Bool) {
            self.checked = checked
            super.init(data: nil, ofType: nil)
            let size = Layout.checkboxSize
            let drawn = NSImage(size: NSSize(width: size, height: size))
            drawn.lockFocus()
            do {
                let rect = NSRect(x: 0, y: 0, width: size, height: size)
                let path = TaskImages.continuous(rect.insetBy(dx: 0.75, dy: 0.75), Layout.checkboxRadius - 0.75)
                path.lineWidth = Layout.checkboxBorderWidth
                if checked {
                    Palette.checkboxOn.setFill()
                    TaskImages.continuous(rect, Layout.checkboxRadius).fill()
                    let mark = NSImage(systemSymbolName: "checkmark", accessibilityDescription: nil)?
                        .withSymbolConfiguration(NSImage.SymbolConfiguration(
                            pointSize: Typography.checkmarkSymbolSize, weight: .medium
                        ).applying(.init(paletteColors: [Palette.checkmark])))
                    if let mark {
                        mark.draw(in: NSRect(
                            x: (size - mark.size.width) / 2, y: (size - mark.size.height) / 2,
                            width: mark.size.width, height: mark.size.height
                        ))
                    }
                } else {
                    Palette.checkboxOffFill.setFill()
                    path.fill()
                    Palette.checkboxOffBorder.setStroke()
                    path.stroke()
                }
            }
            drawn.unlockFocus()
            image = drawn
            // Centred on the capitals of the line.
            let font = NSFont.systemFont(ofSize: Typography.taskSize)
            bounds = CGRect(x: 0, y: (font.capHeight - size) / 2, width: size, height: size)
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError() }
    }

    struct Marker {
        /// Levels of nesting: the tabs in front.
        let indent: Int
        /// UTF-16 length of the tabs and the marker.
        let length: Int
        /// What Return starts the next item with; `nil` for a checkbox.
        let next: String?
        let checked: Bool?
    }

    /// The marker the line starting at `start` opens with.
    static func marker(_ text: NSAttributedString, at start: Int) -> Marker? {
        let ns = text.string as NSString
        var at = start
        while at < text.length, ns.character(at: at) == 9 { at += 1 }
        let indent = at - start
        guard at < text.length else { return nil }
        if let box = text.attribute(.attachment, at: at, effectiveRange: nil) as? CheckAttachment {
            let spaced = at + 1 < text.length && ns.character(at: at + 1) == 32
            return Marker(indent: indent, length: indent + (spaced ? 2 : 1), next: nil, checked: box.checked)
        }
        let line = ns.substring(from: at)
        if line.hasPrefix(bullet) {
            return Marker(indent: indent, length: indent + bullet.utf16.count, next: bullet, checked: nil)
        }
        if let match = line.range(of: "^[0-9]+\\. ", options: .regularExpression),
           let number = Int(line[match].dropLast(2))
        {
            return Marker(indent: indent, length: indent + line[match].utf16.count, next: "\(number + 1). ", checked: nil)
        }
        return nil
    }

    static func box(checked: Bool, attributes: [NSAttributedString.Key: Any]) -> NSAttributedString {
        let result = NSMutableAttributedString(attachment: CheckAttachment(checked: checked))
        result.append(NSAttributedString(string: " "))
        result.addAttributes(attributes, range: NSRange(location: 0, length: result.length))
        return result
    }

    /// Stored markdown as shown text.
    static func shown(_ markdown: String, attributes: [NSAttributedString.Key: Any]) -> NSAttributedString {
        let result = NSMutableAttributedString()
        for (index, line) in markdown.components(separatedBy: "\n").enumerated() {
            if index > 0 { result.append(NSAttributedString(string: "\n", attributes: attributes)) }
            var rest = line
            // Indented list items: two spaces a level.
            if let item = line.range(of: "^(  )+(?=(- |[0-9]+\\. ))", options: .regularExpression) {
                let levels = line[item].count / 2
                result.append(NSAttributedString(string: String(repeating: "\t", count: levels), attributes: attributes))
                rest = String(line[item.upperBound...])
            }
            if let match = rest.range(of: "^- \\[[ xX]?\\]( |$)", options: .regularExpression) {
                result.append(box(checked: rest[match].lowercased().contains("x"), attributes: attributes))
                rest = String(rest[match.upperBound...])
            } else if rest.hasPrefix("- ") {
                rest = bullet + rest.dropFirst(2)
            }
            result.append(NSAttributedString(string: rest, attributes: attributes))
        }
        return result
    }

    /// Shown text back as markdown.
    static func markdown(_ text: NSAttributedString) -> String {
        var lines: [String] = []
        var start = 0
        for line in text.string.components(separatedBy: "\n") {
            let length = line.utf16.count
            if let marker = marker(text, at: start) {
                let pad = String(repeating: "  ", count: marker.indent)
                let ns = line as NSString
                if let checked = marker.checked {
                    let rest = ns.substring(from: min(marker.length, length))
                    lines.append(pad + (checked ? "- [x] " : "- [ ] ") + rest)
                } else {
                    let body = ns.substring(from: marker.indent)
                    lines.append(pad + (body.hasPrefix(bullet) ? "- " + body.dropFirst(bullet.count) : body))
                }
            } else {
                lines.append(line)
            }
            start += length + 1
        }
        return lines.joined(separator: "\n")
    }
}
