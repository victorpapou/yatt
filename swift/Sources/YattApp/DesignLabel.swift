import AppKit
import YattUI

/// `NSTextField` configured with the exact line height from `design/tokens.md`.
@MainActor
func designLabel(
    _ text: String,
    size: CGFloat,
    lineHeight: CGFloat,
    weight: NSFont.Weight = .regular,
    color: NSColor,
    alignment: NSTextAlignment = .left,
    dropsCellPadding: Bool = false
) -> NSTextField {
    let field = NSTextField(labelWithString: text)
    if dropsCellPadding {
        let cell = UnpaddedFieldCell(textCell: text)
        field.cell = cell
    }
    field.font = .systemFont(ofSize: size, weight: weight)
    field.textColor = color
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
            .foregroundColor: color,
            .paragraphStyle: paragraph,
        ]
    )
    return field
}

/// NSTextFieldCell reserves ~2 pt of horizontal padding on each side of the
/// label. The column header positions its title by the *text origin* — the
/// same 48 pt line the task text uses after the checkbox — so the title cell
/// drops the padding; without it the title ink sits ~2 pt further right and
/// the icon→title gap looks wider than the checkbox→text gap. Left-aligned
/// labels only.
private final class UnpaddedFieldCell: NSTextFieldCell {
    override func drawingRect(forBounds rect: NSRect) -> NSRect {
        var rect = super.drawingRect(forBounds: rect)
        rect.origin.x -= 2
        rect.size.width += 4
        return rect
    }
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
