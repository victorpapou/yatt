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

        // Phase 4 fills the pane from the selected task snapshot. The pane
        // shell (glass, titlebar buttons, safe area) is already native.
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

    /// Rebuilds the pane for one task: title, its images, then the
    /// «Подзадачи» list with the dashed rule. `nil` title empties the pane.
    func show(title: String?, subtasks: [(String, Bool)], images: [String]) {
        contentStack.arrangedSubviews.forEach {
            contentStack.removeArrangedSubview($0)
            $0.removeFromSuperview()
        }
        guard let title else { return }

        let titleLabel = designLabel(
            title.isEmpty ? " " : title,
            size: Typography.detailTitleSize,
            lineHeight: Typography.detailTitleLineHeight,
            weight: .semibold,
            color: Palette.textPrimary
        )
        titleLabel.translatesAutoresizingMaskIntoConstraints = false
        add(titleLabel, fullWidth: true)

        if !images.isEmpty {
            let strip = PaneImageStrip(paths: images)
            strip.translatesAutoresizingMaskIntoConstraints = false
            add(strip, fullWidth: true)
            strip.heightAnchor.constraint(equalToConstant: Layout.imageStackHeight).isActive = true
        }

        guard !subtasks.isEmpty else { return }
        let header = designLabel(
            "Подзадачи",
            size: Typography.detailTaskSize,
            lineHeight: Typography.detailTaskLineHeight,
            color: Palette.textSecondary
        )
        header.translatesAutoresizingMaskIntoConstraints = false
        add(header, fullWidth: false)
        let rule = DashedDividerView(color: Palette.divider)
        rule.translatesAutoresizingMaskIntoConstraints = false
        add(rule, fullWidth: true)
        rule.heightAnchor.constraint(equalToConstant: 1).isActive = true
        for (text, done) in subtasks {
            add(PaneSubtaskRow(text: text, checked: done), fullWidth: true)
        }
    }

    private func add(_ view: NSView, fullWidth: Bool) {
        contentStack.addArrangedSubview(view)
        if fullWidth {
            view.widthAnchor.constraint(equalTo: contentStack.widthAnchor).isActive = true
        }
    }
}

/// The task's images in the pane: the same single / pair / stack drawing as
/// under a task in the column.
private final class PaneImageStrip: NSView {
    private let paths: [String]

    init(paths: [String]) {
        self.paths = paths
        super.init(frame: .zero)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        guard let context = NSGraphicsContext.current?.cgContext else { return }
        TaskImages.draw(
            paths: paths, at: .zero, background: Palette.windowBG, in: context
        )
    }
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
    private let color: NSColor

    init(color: NSColor) {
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
        color.setStroke()
        path.stroke()
    }
}
