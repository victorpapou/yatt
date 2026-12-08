import AppKit
import SwiftUI

/// A label that lays text out with an exact line height from the design tokens
/// instead of SwiftUI's default leading. It is not interactive: clicks pass
/// through to the row/button underneath.
public struct DesignText: NSViewRepresentable {
    public var text: String
    public var size: CGFloat
    public var lineHeight: CGFloat
    public var weight: NSFont.Weight
    public var color: RGBA
    /// 0 means unlimited.
    public var maximumLines: Int
    public var wraps: Bool
    public var alignment: NSTextAlignment

    public init(
        _ text: String,
        size: CGFloat,
        lineHeight: CGFloat,
        weight: NSFont.Weight = .regular,
        color: RGBA,
        maximumLines: Int = 0,
        wraps: Bool = true,
        alignment: NSTextAlignment = .left
    ) {
        self.text = text
        self.size = size
        self.lineHeight = lineHeight
        self.weight = weight
        self.color = color
        self.maximumLines = maximumLines
        self.wraps = wraps
        self.alignment = alignment
    }

    public func makeNSView(context: Context) -> NSTextField {
        let field = PassthroughTextField(frame: .zero)
        field.isEditable = false
        field.isSelectable = false
        field.isBezeled = false
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.cell?.wraps = wraps
        field.cell?.isScrollable = false
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        field.setContentHuggingPriority(.defaultLow, for: .horizontal)
        return field
    }

    public func updateNSView(_ field: NSTextField, context: Context) {
        let paragraph = NSMutableParagraphStyle()
        paragraph.alignment = alignment
        paragraph.minimumLineHeight = lineHeight
        paragraph.maximumLineHeight = lineHeight
        paragraph.lineSpacing = 0
        paragraph.lineBreakMode = wraps
            ? (maximumLines == 1 ? .byTruncatingTail : .byWordWrapping)
            : .byClipping

        field.attributedStringValue = NSAttributedString(
            string: text,
            attributes: [
                .font: NSFont.systemFont(ofSize: size, weight: weight),
                .foregroundColor: color.nsColor,
                .paragraphStyle: paragraph,
                .kern: 0,
            ]
        )
        field.maximumNumberOfLines = maximumLines
        field.cell?.wraps = wraps
        field.cell?.isScrollable = false
        field.cell?.lineBreakMode = paragraph.lineBreakMode
    }

    public func sizeThatFits(
        _ proposal: ProposedViewSize,
        nsView field: NSTextField,
        context: Context
    ) -> CGSize? {
        let attributed = field.attributedStringValue
        if !wraps {
            let natural = attributed.size()
            return CGSize(width: ceil(natural.width), height: lineHeight)
        }

        let width = proposal.width ?? field.bounds.width
        guard width.isFinite, width > 0 else { return nil }

        let bounds = attributed.boundingRect(
            with: NSSize(width: width, height: .greatestFiniteMagnitude),
            options: [.usesLineFragmentOrigin, .usesFontLeading]
        )
        var height = ceil(bounds.height)
        if maximumLines > 0 {
            height = min(height, lineHeight * CGFloat(maximumLines))
        }
        return CGSize(width: width, height: max(height, lineHeight))
    }
}

/// The label must never take a click: task rows, checkboxes and window drags
/// continue to work through it.
private final class PassthroughTextField: NSTextField {
    override func hitTest(_ point: NSPoint) -> NSView? {
        nil
    }
}
