import AppKit
import YattUI

/// Static fixture rows for the phase-1 screenshot comparison. Removed in
/// phase 2 when real `Document` snapshots arrive. Texts come from
/// `design/screens/board@2x.png` via `docs/sketch/sketch-dump.json`.
#if DEBUG
enum Fixture {
    struct Row {
        var text: String
        var depth: Int = 0
        var checked: Bool = false
    }

    static let longText = "Lorem ipsum dolor something something long text"
    static let parentText = "Donec id lobortis arcu, seddfasdfsadfasdfasdfsdfasfsfasdfasdf"
    static let childText = "Second item that is being hisdfasdfsdfasdf"

    static func rows(for column: ColumnID) -> [Row] {
        switch column {
        case .backlog:
            return []
        case .inProgress:
            return [
                Row(text: longText),
                Row(text: longText),
                Row(text: parentText),
                Row(text: childText, depth: 1, checked: true),
            ]
        case .review:
            return [
                Row(text: longText),
                Row(text: longText),
            ]
        case .done:
            return []
        }
    }

    static var detailTitle: String { parentText }
    static var detailSubtasks: [Row] { [Row(text: childText, checked: true)] }
}
#endif

/// One board column: 52 pt header (icon + title) over its own vertical
/// scroll view. The horizontal scroll lives one level up in `BoardView`.
final class ColumnView: NSView {
    let column: ColumnID
    /// Tap on any task row — opens the inspector (phase-1 fixture wiring).
    var onTaskTap: (() -> Void)?

    private let header = NSView()
    private let scrollView = NSScrollView()
    private let listView = ColumnListView()
    private let iconField = glyphLabel("", size: 15, color: Palette.textSecondary)
    private let titleField = designLabel("", size: 1, lineHeight: 1, color: Palette.textSecondary)

    init(column: ColumnID) {
        self.column = column
        super.init(frame: .zero)
        wantsLayer = true

        header.wantsLayer = true
        addSubview(header)

        // Design glyph (PUA code point, tokens.md §2); «Готово» keeps an
        // empty 16 × 16 slot — DESIGN-TODO: иконка «Готово».
        if let glyph = column.glyph {
            iconField.attributedStringValue = NSAttributedString(
                string: glyph,
                attributes: [
                    .font: NSFont.systemFont(ofSize: Typography.columnTitleSize),
                    .foregroundColor: Palette.textSecondary.nsColor,
                ]
            )
        }
        iconField.alignment = .center
        iconField.lineBreakMode = .byClipping
        header.addSubview(iconField)

        titleField.attributedStringValue = NSAttributedString(
            string: column.title,
            attributes: [
                .font: NSFont.systemFont(ofSize: Typography.columnTitleSize),
                .foregroundColor: Palette.textSecondary.nsColor,
                .paragraphStyle: {
                    let p = NSMutableParagraphStyle()
                    p.minimumLineHeight = Typography.columnTitleLineHeight
                    p.maximumLineHeight = Typography.columnTitleLineHeight
                    return p
                }(),
            ]
        )
        header.addSubview(titleField)

        scrollView.hasVerticalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.documentView = listView
        addSubview(scrollView)

        listView.owner = self
        listView.column = column
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    override func layout() {
        super.layout()
        header.frame = CGRect(x: 0, y: 0, width: bounds.width, height: Layout.columnHeaderHeight)
        scrollView.frame = CGRect(
            x: 0,
            y: Layout.columnHeaderHeight,
            width: bounds.width,
            height: bounds.height - Layout.columnHeaderHeight
        )

        let iconSize = Layout.columnIconBox
        let iconFit = iconField.fittingSize
        let iconW = max(iconSize, iconFit.width)
        let iconH = max(iconSize, iconFit.height)
        iconField.frame = CGRect(
            x: Layout.columnHeaderPadX + (iconSize - iconW) / 2,
            y: 18 + (iconSize - iconH) / 2,
            width: iconW,
            height: iconH
        )
        titleField.frame = CGRect(
            x: Layout.columnHeaderPadX + iconSize + Layout.columnIconGap,
            y: 16,
            width: bounds.width - 48,
            height: Typography.columnTitleLineHeight
        )

        // The scroll view's documentView ignores frame.origin — horizontal
        // padding must live inside the rows, not on the document view.
        let viewportHeight = scrollView.contentView.bounds.height
        listView.frame = CGRect(x: 0, y: 0, width: bounds.width, height: viewportHeight)
        listView.rebuild(width: bounds.width, viewportHeight: viewportHeight)
    }
}

/// Flipped document view holding the rows of one column.
final class ColumnListView: NSView {
    weak var owner: ColumnView?
    var column: ColumnID = .backlog
    private var builtWidth: CGFloat = -1
    private var laidOutRows: [(frame: CGRect, depth: Int)] = []

    override var isFlipped: Bool { true }

    func rebuild(width: CGFloat, viewportHeight: CGFloat) {
        guard abs(width - builtWidth) > 0.5 else { return }
        builtWidth = width
        subviews.forEach { $0.removeFromSuperview() }
        laidOutRows.removeAll()

        var y: CGFloat = Layout.listPadY
        var rows: [(text: String, depth: Int, state: TaskRowView.State)] = []

        #if DEBUG
        // Placeholder row first, only in the first column (user decision).
        if column == .backlog {
            rows.append((Strings.placeholder, 0, .placeholder))
        }
        for row in Fixture.rows(for: column) {
            rows.append((row.text, row.depth, row.checked ? .checked : .unchecked))
        }
        #endif

        for entry in rows {
            // Rows carry the list padding themselves: the document view's
            // frame.origin is ignored by NSScrollView, so x = 0 above.
            let rowX = Layout.listPadX + Layout.listInnerPadX
            let rowWidth = max(0, width - rowX * 2)
            let textWidth = max(
                0,
                rowWidth - (32 + CGFloat(entry.depth) * Layout.nestingStep) - Layout.rowPadX
            )
            let lines = Int(
                (wrappedTextHeight(entry.text, width: textWidth, size: Typography.taskSize, lineHeight: Typography.taskLineHeight)
                    / Typography.taskLineHeight)
                    .rounded()
            )
            let rowHeight = CGFloat(max(1, lines)) * Typography.taskLineHeight
                + Layout.rowPadY * 2

            let rowFrame = CGRect(
                x: rowX,
                y: y,
                width: rowWidth,
                height: rowHeight
            )
            let row = TaskRowView(text: entry.text, depth: entry.depth, state: entry.state)
            row.onTap = { [weak self] in self?.owner?.onTaskTap?() }
            row.frame = rowFrame
            addSubview(row)
            laidOutRows.append((rowFrame, entry.depth))
            y += rowHeight + Layout.rowGap
        }

        let contentHeight = max(y - Layout.rowGap + Layout.listPadY, viewportHeight)
        frame.size.height = contentHeight
        needsLayout = true
        needsDisplay = true
    }

    // CUSTOM-VIEW: subtask tree connector (tokens §4). AppKit has no control
    // for the 4 pt rounded elbow between a parent row and its child.
    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        ctx.setStrokeColor(Palette.treeLine.nsColor.cgColor)
        ctx.setLineWidth(1)
        ctx.setLineCap(.round)

        for (index, entry) in laidOutRows.enumerated() where entry.depth > 0 {
            guard let parent = laidOutRows[..<index].last(where: { $0.depth == entry.depth - 1 }) else {
                continue
            }
            let parentCenterX = parent.frame.minX + 8 + CGFloat(parent.depth) * Layout.nestingStep + Layout.checkboxSize / 2
            let startY = parent.frame.minY + Layout.rowPadY + Layout.checkboxSize + 4
            let endY = entry.frame.minY + Layout.rowPadY + Layout.checkboxSize / 2
            let endX = parentCenterX + 8
            guard endY > startY else { continue }

            let path = CGMutablePath()
            path.move(to: CGPoint(x: parentCenterX, y: startY))
            path.addArc(
                tangent1End: CGPoint(x: parentCenterX, y: endY),
                tangent2End: CGPoint(x: endX, y: endY),
                radius: 4
            )
            path.addLine(to: CGPoint(x: endX, y: endY))
            ctx.addPath(path)
            ctx.strokePath()
        }
    }
}
