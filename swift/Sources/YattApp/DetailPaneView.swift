import AppKit
import YattUI

/// Inspector content below the pane's own titlebar strip: selected-task title,
/// the «Подзадачи» header with its dashed rule, and the subtask rows.
///
/// Auto Layout + `NSStackView` throughout so the pane can be dragged between
/// its 320 and 560 pt bounds and the title re-wraps. The only custom drawing
/// is the dashed rule under «Подзадачи» (AppKit has no dashed separator).
final class DetailPaneView: NSView, NSTextFieldDelegate {
    private let contentStack = NSStackView()
    let scrollView = NSScrollView()
    /// The title is edited in place; ↩ or leaving the field saves it.
    var onRename: ((String) -> Void)?
    private lazy var titleField: NSTextField = {
        let field = designLabel(
            " ",
            size: Typography.detailTitleSize,
            lineHeight: Typography.detailTitleLineHeight,
            weight: .semibold,
            color: Palette.textPrimary
        )
        field.isEditable = true
        field.isSelectable = true
        field.focusRingType = .none
        field.delegate = self
        // Wraps, and never demands a width: the pane must stay stretchable.
        field.lineBreakMode = .byWordWrapping
        field.cell?.wraps = true
        field.cell?.isScrollable = false
        field.maximumNumberOfLines = 0
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        field.preferredMaxLayoutWidth = 0
        field.translatesAutoresizingMaskIntoConstraints = false
        return field
    }()
    private var titleBeforeEditing = ""
    private var titleWidth: NSLayoutConstraint?
    private var shownImages = 0

    private func scrollToTop() {
        layoutSubtreeIfNeeded()
        scrollView.contentView.scroll(to: .zero)
        scrollView.reflectScrolledClipView(scrollView.contentView)
    }

    init() {
        super.init(frame: .zero)
        wantsLayer = true

        contentStack.orientation = .vertical
        contentStack.alignment = .leading
        contentStack.spacing = 16

        // The content scrolls: a tall image must never stretch the pane's
        // required height and, through it, the window.
        scrollView.drawsBackground = false
        // No automatic safe-area inset: the pane starts below the titlebar
        // buttons already, an extra inset scrolled the title out of view.
        scrollView.automaticallyAdjustsContentInsets = false
        scrollView.contentInsets = NSEdgeInsetsZero
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = false
        scrollView.autohidesScrollers = true
        scrollView.scrollerStyle = .overlay
        scrollView.translatesAutoresizingMaskIntoConstraints = false
        let document = FlippedView()
        document.translatesAutoresizingMaskIntoConstraints = false
        scrollView.documentView = document
        addSubview(scrollView)

        contentStack.translatesAutoresizingMaskIntoConstraints = false
        document.addSubview(contentStack)
        NSLayoutConstraint.activate([
            scrollView.topAnchor.constraint(equalTo: topAnchor),
            scrollView.leadingAnchor.constraint(equalTo: leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottomAnchor),
            document.topAnchor.constraint(equalTo: scrollView.contentView.topAnchor),
            document.leadingAnchor.constraint(equalTo: scrollView.contentView.leadingAnchor),
            document.widthAnchor.constraint(equalTo: scrollView.contentView.widthAnchor),
            // Below the titlebar buttons, as in the mock (y = 64).
            contentStack.topAnchor.constraint(
                equalTo: document.topAnchor,
                constant: Layout.titlebarItemTop + Layout.titlebarItemSize + Layout.paneTitlebarClearance
            ),
            contentStack.leadingAnchor.constraint(equalTo: document.leadingAnchor, constant: Layout.paneContentX),
            contentStack.trailingAnchor.constraint(equalTo: document.trailingAnchor, constant: -Layout.paneContentX),
            contentStack.bottomAnchor.constraint(
                equalTo: document.bottomAnchor, constant: -Layout.paneContentTop
            ),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    /// Rebuilds the pane for one task: title, its images, then the
    /// «Подзадачи» list with the dashed rule. `nil` title empties the pane.
    func show(title: String?, subtasks: [(String, Bool)], images: [String]) {
        // The title field outlives the rebuild so an edit in progress keeps
        // its caret when the board echoes a change.
        let editing = titleField.currentEditor() != nil
        let sameTask = title == titleBeforeEditing && images.count == shownImages
        shownImages = images.count
        defer {
            if !sameTask { scrollToTop() }
        }
        contentStack.arrangedSubviews.filter { $0 !== titleField }.forEach {
            contentStack.removeArrangedSubview($0)
            $0.removeFromSuperview()
        }
        guard let title else {
            contentStack.removeArrangedSubview(titleField)
            titleField.removeFromSuperview()
            return
        }
        if titleField.superview == nil { contentStack.insertArrangedSubview(titleField, at: 0) }
        if titleWidth == nil {
            titleWidth = titleField.widthAnchor.constraint(equalTo: contentStack.widthAnchor)
            titleWidth?.isActive = true
        }
        if !editing {
            titleField.stringValue = title
            titleBeforeEditing = title
        }

        // Images go down the pane one under another, full width, like in a
        // Markdown document.
        for path in images {
            if let strip = PaneImageView(path: path) { add(strip, fullWidth: true) }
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

    // MARK: - Title editing

    func controlTextDidEndEditing(_ notification: Notification) {
        let text = titleField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.isEmpty {
            titleField.stringValue = titleBeforeEditing
        } else if text != titleBeforeEditing {
            titleBeforeEditing = text
            onRename?(text)
        }
    }

    /// ↩ ends the edit (the title stays one paragraph).
    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        guard selector == #selector(NSResponder.insertNewline(_:)) else { return false }
        window?.makeFirstResponder(nil)
        return true
    }

    private func add(_ view: NSView, fullWidth: Bool) {
        contentStack.addArrangedSubview(view)
        if fullWidth {
            view.widthAnchor.constraint(equalTo: contentStack.widthAnchor).isActive = true
        }
    }
}

/// One image of the task in the pane: full width, its own proportions,
/// rounded like the images in the column.
private final class PaneImageView: NSView {
    private let image: NSImage

    init?(path: String) {
        guard let image = TaskImages.thumbnail(path), image.size.width > 0 else { return nil }
        self.image = image
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        heightAnchor.constraint(
            equalTo: widthAnchor, multiplier: image.size.height / image.size.width
        ).isActive = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        NSGraphicsContext.saveGraphicsState()
        TaskImages.continuous(bounds, Layout.imageRadius).addClip()
        image.draw(
            in: bounds, from: NSRect(origin: .zero, size: image.size), operation: .sourceOver, fraction: 1,
            respectFlipped: true, hints: nil
        )
        NSGraphicsContext.restoreGraphicsState()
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
