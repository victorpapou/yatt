import AppKit
import YattFFIBindings
import YattUI

/// Inspector content below the pane's own titlebar strip: the selected task
/// as an editable page (title, subtasks) and its pictures below.
///
/// The text is the column's own editor in page mode, so typing behaves the
/// same in both places.
final class DetailPaneView: NSView {
    private let contentStack = NSStackView()
    let scrollView = NSScrollView()
    private var page: PageEditorHost?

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

    /// Shows the page of a task with its pictures; `nil` empties the pane.
    /// The editor outlives refreshes of the same task, so the caret stays.
    func show(taskId: String?, column: ColumnId, store: BoardStore?, images: [String]) {
        let sameTask = page?.editor.pageTaskId == taskId
        contentStack.arrangedSubviews.filter { $0 !== page || !sameTask }.forEach {
            contentStack.removeArrangedSubview($0)
            $0.removeFromSuperview()
        }
        if !sameTask {
            page?.editor.flushPendingRename()
            page = nil
        }
        guard let taskId, let store else {
            page = nil
            return
        }
        let host = page ?? PageEditorHost(
            editor: ColumnTextView(column: column, store: store, pageTaskId: taskId)
        )
        page = host
        if host.superview == nil {
            contentStack.insertArrangedSubview(host, at: 0)
            host.widthAnchor.constraint(equalTo: contentStack.widthAnchor).isActive = true
        }
        host.reload()

        // Pictures go down the page one under another, full width, after the
        // text: the newest is always last.
        for path in images {
            if let strip = PaneImageView(path: path) {
                contentStack.addArrangedSubview(strip)
                strip.widthAnchor.constraint(equalTo: contentStack.widthAnchor).isActive = true
            }
        }
        if !sameTask { scrollToTop() }
    }

    /// The page editor, for tests.
    var pageEditor: ColumnTextView? { page?.editor }
}

/// Sizes the page editor inside the pane's stack: the width comes from the
/// layout, the height from the text.
private final class PageEditorHost: NSView {
    let editor: ColumnTextView

    init(editor: ColumnTextView) {
        self.editor = editor
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        editor.autoresizingMask = []
        addSubview(editor)
        editor.postsFrameChangedNotifications = true
        NotificationCenter.default.addObserver(
            self, selector: #selector(editorResized), name: NSView.frameDidChangeNotification,
            object: editor
        )
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: max(editor.frame.height, Typography.detailTitleLineHeight))
    }

    @objc private func editorResized() {
        invalidateIntrinsicContentSize()
    }

    override func layout() {
        super.layout()
        editor.updateSize(width: bounds.width, viewportHeight: 1)
        invalidateIntrinsicContentSize()
    }

    func reload() {
        editor.apply(rows: editor.fetchRows())
        needsLayout = true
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
