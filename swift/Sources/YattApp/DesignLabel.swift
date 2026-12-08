import AppKit
import YattUI

/// `NSTextField` configured with the exact line height from `design/tokens.md`.
func designLabel(
    _ text: String,
    size: CGFloat,
    lineHeight: CGFloat,
    weight: NSFont.Weight = .regular,
    color: RGBA,
    alignment: NSTextAlignment = .left
) -> NSTextField {
    let field = NSTextField(labelWithString: text)
    field.font = .systemFont(ofSize: size, weight: weight)
    field.textColor = color.nsColor
    field.alignment = alignment
    field.lineBreakMode = .byWordWrapping
    field.isBezeled = false
    field.drawsBackground = false
    field.isEditable = false
    field.isSelectable = false
    field.maximumNumberOfLines = 0
    let paragraph = NSMutableParagraphStyle()
    paragraph.alignment = alignment
    paragraph.minimumLineHeight = lineHeight
    paragraph.maximumLineHeight = lineHeight
    paragraph.lineSpacing = 0
    field.attributedStringValue = NSAttributedString(
        string: text,
        attributes: [
            .font: NSFont.systemFont(ofSize: size, weight: weight),
            .foregroundColor: color.nsColor,
            .paragraphStyle: paragraph,
        ]
    )
    return field
}

/// Design glyphs are private-use code points rendered as text with the
/// system font, exactly as `design/tokens.md` §2 specifies. No emoji, no
/// bundled art; SF Symbols only where the mock uses that symbol.
enum Glyph {
    static let tray = "\u{100223}"
    static let hammer = "\u{100644}"
    static let eyes = "\u{1009A7}"
    static let magnifyingGlass = "\u{1002AB}"
    static let playFill = "\u{100284}"
    static let chevronDown = "\u{100188}"
    static let checkmark = "\u{100185}"
    static let xmark = "\u{100184}"
    static let paneToggle = "\u{102817}"
    // DESIGN-TODO: макет использует emoji 🍅, но emoji запрещены — слот
    // помидора в pomodoro-капсуле остаётся пустым до решения по иконке.
}

/// A design glyph as a text label: system font, exact size, exact color.
func glyphLabel(_ glyph: String, size: CGFloat, color: RGBA) -> NSTextField {
    let field = NSTextField(labelWithString: glyph)
    field.font = .systemFont(ofSize: size)
    field.textColor = color.nsColor
    field.alignment = .center
    field.lineBreakMode = .byClipping
    field.isBezeled = false
    field.drawsBackground = false
    field.isEditable = false
    field.isSelectable = false
    return field
}

/// Height of `text` wrapped at `width`, snapped to whole design lines.
func wrappedTextHeight(_ text: String, width: CGFloat, size: CGFloat, lineHeight: CGFloat) -> CGFloat {
    guard width > 0 else { return lineHeight }
    let font = NSFont.systemFont(ofSize: size)
    let paragraph = NSMutableParagraphStyle()
    paragraph.minimumLineHeight = lineHeight
    paragraph.maximumLineHeight = lineHeight
    let attributed = NSAttributedString(
        string: text,
        attributes: [.font: font, .paragraphStyle: paragraph]
    )
    let bounds = attributed.boundingRect(
        with: NSSize(width: width, height: .greatestFiniteMagnitude),
        options: [.usesLineFragmentOrigin, .usesFontLeading]
    )
    return max(ceil(bounds.height / lineHeight) * lineHeight, lineHeight)
}
