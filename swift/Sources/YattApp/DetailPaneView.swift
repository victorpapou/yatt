import AppKit
import YattUI

/// Inspector content below the pane's own titlebar strip: selected-task title,
/// the «Подзадачи» header with its dashed rule, and the subtask rows.
///
/// Auto Layout + `NSStackView` throughout so the pane can be dragged between
/// its 320 and 560 pt bounds and the title re-wraps. The only custom drawing
/// is the dashed rule under «Подзадачи» (AppKit has no dashed separator).
final class DetailPaneView: NSView {
    private let contentStack = NSStackView()

    init() {
        super.init(frame: .zero)
        wantsLayer = true

        contentStack.orientation = .vertical
        contentStack.alignment = .leading
        contentStack.spacing = 16

        #if DEBUG
        let title = designLabel(
            Fixture.detailTitle,
            size: Typography.detailTitleSize,
            lineHeight: Typography.detailTitleLineHeight,
            color: Palette.textTitle
        )
        title.translatesAutoresizingMaskIntoConstraints = false
        title.maximumNumberOfLines = 3
        title.lineBreakMode = .byWordWrapping
        title.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        title.setContentHuggingPriority(.defaultLow, for: .vertical)

        let sectionLabel = designLabel(
            Strings.subtasks,
            size: Typography.detailSectionSize,
            lineHeight: Typography.detailSectionLineHeight,
            color: Palette.textSecondary
        )
        sectionLabel.translatesAutoresizingMaskIntoConstraints = false
        // «Подзадачи» occupies the left 87 pt of the row; the dashed rule
        // starts at pane-local x = 24 + 87 (mock §4).
        sectionLabel.setContentHuggingPriority(.required, for: .horizontal)

        let dashed = DashedDividerView(color: Palette.dividerStrong)
        dashed.translatesAutoresizingMaskIntoConstraints = false
        dashed.heightAnchor.constraint(equalToConstant: Layout.divider).isActive = true
        dashed.setContentHuggingPriority(.defaultLow, for: .horizontal)

        let sectionRow = NSStackView(views: [sectionLabel, dashed])
        sectionRow.orientation = .horizontal
        sectionRow.alignment = .centerY
        sectionRow.spacing = 0
        sectionRow.translatesAutoresizingMaskIntoConstraints = false
        sectionRow.heightAnchor.constraint(
            equalToConstant: Layout.paneSectionHeight
        ).isActive = true
        sectionLabel.widthAnchor.constraint(
            equalToConstant: Layout.paneSectionDividerX
        ).isActive = true

        let subtasks = NSStackView()
        subtasks.orientation = .vertical
        subtasks.alignment = .leading
        subtasks.spacing = 0
        subtasks.translatesAutoresizingMaskIntoConstraints = false
        for row in Fixture.detailSubtasks {
            let view = PaneSubtaskRow(text: row.text, checked: row.checked)
            view.translatesAutoresizingMaskIntoConstraints = false
            subtasks.addArrangedSubview(view)
            view.widthAnchor.constraint(equalTo: subtasks.widthAnchor).isActive = true
        }

        contentStack.addArrangedSubview(title)
        contentStack.addArrangedSubview(sectionRow)
        contentStack.addArrangedSubview(subtasks)
        // The pane content is exactly the title block width (mock §5); pinning
        // each block to the stack avoids `.width` alignment stretching the
        // title past the block and right-aligning the short subtask row.
        title.widthAnchor.constraint(equalTo: contentStack.widthAnchor).isActive = true
        sectionRow.widthAnchor.constraint(equalTo: contentStack.widthAnchor).isActive = true
        subtasks.widthAnchor.constraint(equalTo: contentStack.widthAnchor).isActive = true
        contentStack.setCustomSpacing(4, after: title)
        contentStack.setCustomSpacing(Layout.paneSubtaskListTop, after: sectionRow)
        title.heightAnchor.constraint(
            equalToConstant: Layout.paneTitleHeight
        ).isActive = true
        #endif

        contentStack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(contentStack)

        let bottom = contentStack.bottomAnchor.constraint(
            lessThanOrEqualTo: bottomAnchor,
            constant: -Layout.paneContentTop
        )
        bottom.priority = .defaultHigh
        NSLayoutConstraint.activate([
            contentStack.topAnchor.constraint(equalTo: topAnchor),
            contentStack.leadingAnchor.constraint(equalTo: leadingAnchor),
            contentStack.trailingAnchor.constraint(equalTo: trailingAnchor),
            bottom,
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }
}

/// One subtask row inside the detail pane: 16 pt checkbox + 15/22 text.
private final class PaneSubtaskRow: NSView {
    init(text: String, checked: Bool) {
        super.init(frame: .zero)
        wantsLayer = true

        let box = CheckboxView(frame: .zero, state: checked ? .checked : .unchecked)
        box.translatesAutoresizingMaskIntoConstraints = false

        let field = designLabel(
            text,
            size: Typography.detailTaskSize,
            lineHeight: Typography.detailTaskLineHeight,
            color: Palette.textPrimary
        )
        field.translatesAutoresizingMaskIntoConstraints = false
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        addSubview(box)
        addSubview(field)

        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: Layout.paneSubtaskRowHeight),
            box.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Layout.paneSubtaskIndent),
            box.centerYAnchor.constraint(equalTo: centerYAnchor),
            box.widthAnchor.constraint(equalToConstant: Layout.checkboxSize),
            box.heightAnchor.constraint(equalToConstant: Layout.checkboxSize),
            field.leadingAnchor.constraint(equalTo: box.trailingAnchor, constant: Layout.rowTextGap),
            field.trailingAnchor.constraint(equalTo: trailingAnchor),
            field.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }
}

/// 1 px horizontal dashed divider for the detail pane «Подзадачи» header.
private final class DashedDividerView: NSView {
    private let color: RGBA

    init(color: RGBA) {
        self.color = color
        super.init(frame: .zero)
        wantsLayer = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    // CUSTOM-VIEW: dashed separator — no AppKit control for this line.
    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        let path = NSBezierPath()
        let y = bounds.midY
        path.move(to: NSPoint(x: 0, y: y))
        path.line(to: NSPoint(x: bounds.width, y: y))
        path.lineWidth = bounds.height
        path.setLineDash([4, 4], count: 2, phase: 0)
        color.nsColor.setStroke()
        path.stroke()
    }
}
