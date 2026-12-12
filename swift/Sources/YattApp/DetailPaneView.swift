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
    private var body: PageBodyHost?
    /// Esc in the page: the caret goes back to the board.
    var onEscape: (() -> Void)?

    private func send(_ store: BoardStore?, taskId: String, _ command: (String) -> Command) {
        guard let store, let id = Self.rowId(store, taskId) else { return }
        do {
            try store.dispatch([command(id)])
        } catch {
            NSSound.beep()
            store.reloadAll()
        }
    }

    fileprivate static func rowId(_ store: BoardStore, _ taskId: String) -> String? {
        ColumnId.all.lazy.compactMap { store.snapshot($0).first { $0.taskId == taskId }?.id }.first
    }

    /// A picture let go at `y` (window coordinates) lands before the first
    /// other picture whose middle is below it.
    private func drop(_ image: PaneImageView, at y: CGFloat, store: BoardStore?, taskId: String) {
        let others = contentStack.arrangedSubviews.compactMap { $0 as? PaneImageView }
            .filter { $0 !== image }
        let before = others.first { $0.convert($0.bounds, to: nil).midY < y }?.blockId
        send(store, taskId: taskId) { .moveBlock(id: $0, block: image.blockId, before: before) }
    }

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
    func show(taskId: String?, column: ColumnId, store: BoardStore?) {
        let sameTask = page?.editor.pageTaskId == taskId
        if !sameTask { body?.text.flush() }
        contentStack.arrangedSubviews.filter { !sameTask || ($0 !== page && $0 !== body) }.forEach {
            contentStack.removeArrangedSubview($0)
            $0.removeFromSuperview()
        }
        if !sameTask {
            page?.editor.flushPendingRename()
            page = nil
            body = nil
        }
        guard let taskId, let store else {
            page = nil
            body = nil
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

        // Plain text of the page, under the subtasks.
        let bodyHost = body ?? PageBodyHost(store: store, taskId: taskId)
        body = bodyHost
        if bodyHost.superview == nil {
            contentStack.insertArrangedSubview(bodyHost, at: 1)
            bodyHost.widthAnchor.constraint(equalTo: contentStack.widthAnchor).isActive = true
        }
        bodyHost.reload()
        host.editor.onMoveDownPastEnd = { [weak bodyHost] in
            guard let text = bodyHost?.text else { return }
            text.window?.makeFirstResponder(text)
            text.setSelectedRange(NSRange(location: 0, length: 0))
        }
        bodyHost.text.onMoveUpPastStart = { [weak host] in
            guard let editor = host?.editor else { return }
            editor.window?.makeFirstResponder(editor)
            editor.setSelectedRange(NSRange(location: (editor.string as NSString).length, length: 0))
        }

        // Pictures go down the page one under another, full width, after the
        // text: the newest is always last. Views are kept by block id, so a
        // reorder slides them to their new places.
        let blocks = bodyHost.rowId.map { store.core.page(id: $0) }?.filter { $0.kind == "image" } ?? []
        let old = contentStack.arrangedSubviews.compactMap { $0 as? PaneImageView }
        let views = blocks.compactMap { block in
            old.first { $0.blockId == block.id } ?? PaneImageView(block: block)
        }
        bodyHost.minLines = views.isEmpty ? 3 : 1
        if old.map(\.blockId) != views.map(\.blockId) {
            let animated = sameTask && !old.isEmpty && window != nil
            if animated { layoutSubtreeIfNeeded() }
            old.forEach {
                contentStack.removeArrangedSubview($0)
                if !views.contains($0) { $0.removeFromSuperview() }
            }
            for view in views {
                view.onDelete = { [weak self, weak store] image in
                    self?.send(store, taskId: taskId) {
                        .removeImage(id: $0, assetId: image.assetId)
                    }
                }
                view.onDrop = { [weak self, weak store] image, y in
                    self?.drop(image, at: y, store: store, taskId: taskId)
                }
                view.onEscape = { [weak self] in self?.onEscape?() }
                contentStack.addArrangedSubview(view)
                if view.widthConstraint == nil {
                    view.widthConstraint = view.widthAnchor.constraint(equalTo: contentStack.widthAnchor)
                }
                view.widthConstraint?.isActive = true
            }
            if animated {
                NSAnimationContext.runAnimationGroup { context in
                    context.duration = 0.25
                    context.allowsImplicitAnimation = true
                    layoutSubtreeIfNeeded()
                }
            }
        }
        host.editor.onEscape = { [weak self] in self?.onEscape?() }
        bodyHost.text.onEscape = { [weak self] in self?.onEscape?() }
        if !sameTask { scrollToTop() }
    }

    /// The page editor, for tests.
    var pageEditor: ColumnTextView? { page?.editor }
    var bodyEditor: PageBodyTextView? { body?.text }
}

/// The ordinary text of a task page: several lines, saved after a short pause.
final class PageBodyTextView: NSTextView {
    private var store: BoardStore?
    private var taskId = ""
    private var timer: Timer?
    var onMoveUpPastStart: (() -> Void)?

    static func make(store: BoardStore, taskId: String) -> PageBodyTextView {
        let view = PageBodyTextView(usingTextLayoutManager: true)
        view.store = store
        view.taskId = taskId
        view.isRichText = false
        view.importsGraphics = false
        view.allowsUndo = false
        view.drawsBackground = false
        view.textContainerInset = .zero
        view.textContainer?.lineFragmentPadding = 0
        view.textContainer?.widthTracksTextView = true
        view.insertionPointColor = Palette.textPrimary
        let paragraph = NSMutableParagraphStyle()
        paragraph.minimumLineHeight = Typography.taskLineHeight
        paragraph.maximumLineHeight = Typography.taskLineHeight
        let attributes: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: Typography.taskSize),
            .foregroundColor: Palette.textPrimary,
            .paragraphStyle: paragraph,
        ]
        view.typingAttributes = attributes
        view.defaultParagraphStyle = paragraph
        return view
    }

    /// The task's row now: its section id changes when the task moves.
    fileprivate var rowId: String? {
        store.flatMap { DetailPaneView.rowId($0, taskId) }
    }

    var onEscape: (() -> Void)?

    override func cancelOperation(_ sender: Any?) { onEscape?() }

    override func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
        if item.action == #selector(paste(_:)),
           NSPasteboard.general.availableType(from: [.png, .tiff, .fileURL]) != nil
        {
            return true
        }
        return super.validateUserInterfaceItem(item)
    }

    /// ⌘V with a picture adds it to the page; text pastes as text.
    override func paste(_ sender: Any?) {
        guard !hasMarkedText(), let rowId, let store,
              let files = TaskImages.pasteboardImageFiles(.general)
        else {
            super.paste(sender)
            return
        }
        flush()
        for path in files.paths {
            do {
                try store.dispatch([.addImage(id: rowId, path: path)])
            } catch {
                NSSound.beep()
            }
        }
        files.cleanup()
    }

    private var stored: String {
        guard let rowId, let store else { return "" }
        return store.core.page(id: rowId).first { $0.kind == "paragraph" }?.text ?? ""
    }

    /// Takes the stored text, unless an edit is still waiting to be saved.
    func reload() {
        guard timer == nil, !hasMarkedText() else { return }
        let text = stored
        if text != string {
            textStorage?.setAttributedString(NSAttributedString(string: text, attributes: typingAttributes))
            needsDisplay = true
        }
    }

    func flush() {
        guard timer != nil else { return }
        timer?.invalidate()
        timer = nil
        guard let rowId, let store, string != stored else { return }
        do {
            try store.dispatch([.setPageText(id: rowId, text: string)])
        } catch {
            NSSound.beep()
            store.reloadAll()
        }
    }

    override func didChangeText() {
        super.didChangeText()
        needsDisplay = true
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: 0.3, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.flush() }
        }
    }

    override func resignFirstResponder() -> Bool {
        flush()
        return super.resignFirstResponder()
    }

    override func moveUp(_ sender: Any?) {
        let before = selectedRange()
        super.moveUp(sender)
        if before.location == 0, before.length == 0 { onMoveUpPastStart?() }
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard string.isEmpty else { return }
        NSAttributedString(
            string: "Текст",
            attributes: [
                .font: NSFont.systemFont(ofSize: Typography.taskSize),
                .foregroundColor: Palette.textPlaceholder,
            ]
        ).draw(at: NSPoint(x: 0, y: 2))
    }
}

/// Sizes the body text inside the pane's stack: width from the layout, height
/// from the text.
private final class PageBodyHost: NSView {
    let text: PageBodyTextView

    var rowId: String? { text.rowId }
    /// Room to click into: less when pictures follow the text.
    var minLines: CGFloat = 3 { didSet { textChanged() } }

    init(store: BoardStore, taskId: String) {
        text = PageBodyTextView.make(store: store, taskId: taskId)
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        addSubview(text)
        NotificationCenter.default.addObserver(
            self, selector: #selector(textChanged), name: NSText.didChangeNotification, object: text
        )
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    private var textHeight: CGFloat {
        guard let manager = text.textLayoutManager else { return Typography.taskLineHeight }
        manager.ensureLayout(for: manager.documentRange)
        var height = ceil(manager.usageBoundsForTextContainer.maxY)
        // The empty last line has no fragment of its own.
        if text.string.hasSuffix("\n") { height += Typography.taskLineHeight }
        return max(Typography.taskLineHeight * minLines, height)
    }

    override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: textHeight)
    }

    @objc private func textChanged() {
        invalidateIntrinsicContentSize()
        needsLayout = true
    }

    override func layout() {
        super.layout()
        // Width first: the height depends on where the lines wrap.
        text.setFrameSize(NSSize(width: bounds.width, height: text.frame.height))
        text.frame = NSRect(x: 0, y: 0, width: bounds.width, height: textHeight)
        invalidateIntrinsicContentSize()
    }

    func reload() {
        text.reload()
        textChanged()
    }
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

/// One picture of the page: full width, its own proportions, rounded like the
/// pictures in the column. A click selects it (it shakes), ⌫ removes it, a
/// drag moves it among the others.
private final class PaneImageView: NSView {
    let blockId: String
    let assetId: String
    private let image: NSImage
    var widthConstraint: NSLayoutConstraint?
    var onDelete: ((PaneImageView) -> Void)?
    var onDrop: ((PaneImageView, CGFloat) -> Void)?
    var onEscape: (() -> Void)?
    private var dragStart: NSPoint?
    private var dragged = false

    init?(block: PageBlock) {
        guard let image = TaskImages.thumbnail(block.path), image.size.width > 0 else { return nil }
        self.image = image
        blockId = block.id
        assetId = block.assetId
        super.init(frame: .zero)
        wantsLayer = true
        translatesAutoresizingMaskIntoConstraints = false
        heightAnchor.constraint(
            equalTo: widthAnchor, multiplier: image.size.height / image.size.width
        ).isActive = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    override func becomeFirstResponder() -> Bool {
        needsDisplay = true
        shake(true)
        return true
    }

    override func resignFirstResponder() -> Bool {
        needsDisplay = true
        shake(false)
        return true
    }

    /// The column's selected pictures shake; here the same, about the centre
    /// and by fewer degrees because the picture is wide.
    private func shake(_ on: Bool) {
        layer?.removeAnimation(forKey: "shake")
        guard on, bounds.width > 0 else { return }
        let angle = min(0.008, 2 / bounds.width)
        let values = [-1, 1, -1].map { (sign: CGFloat) -> NSValue in
            var transform = CATransform3DMakeTranslation(bounds.midX, bounds.midY, 0)
            transform = CATransform3DRotate(transform, sign * angle, 0, 0, 1)
            return NSValue(caTransform3D: CATransform3DTranslate(transform, -bounds.midX, -bounds.midY, 0))
        }
        let animation = CAKeyframeAnimation(keyPath: "transform")
        animation.values = values
        animation.duration = 0.14
        animation.repeatCount = .infinity
        layer?.add(animation, forKey: "shake")
    }

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        dragStart = event.locationInWindow
        dragged = false
    }

    override func mouseDragged(with event: NSEvent) {
        guard let dragStart else { return }
        let offset = event.locationInWindow.y - dragStart.y
        if !dragged, abs(offset) < 4 { return }
        if !dragged {
            dragged = true
            shake(false)
            layer?.zPosition = 1
            alphaValue = 0.85
        }
        // Window y grows upwards; the layer follows the view's flipped y.
        layer?.transform = CATransform3DMakeTranslation(0, superview?.isFlipped == true ? -offset : offset, 0)
    }

    override func mouseUp(with event: NSEvent) {
        dragStart = nil
        guard dragged else { return }
        dragged = false
        layer?.zPosition = 0
        layer?.transform = CATransform3DIdentity
        alphaValue = 1
        onDrop?(self, event.locationInWindow.y)
    }

    override func keyDown(with event: NSEvent) {
        switch event.keyCode {
        case 51, 117: onDelete?(self)
        case 53: onEscape?()
        default: super.keyDown(with: event)
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        NSGraphicsContext.saveGraphicsState()
        TaskImages.continuous(bounds, Layout.imageRadius).addClip()
        image.draw(
            in: bounds, from: NSRect(origin: .zero, size: image.size), operation: .sourceOver, fraction: 1,
            respectFlipped: true, hints: nil
        )
        NSGraphicsContext.restoreGraphicsState()
        if window?.firstResponder === self {
            let ring = TaskImages.continuous(bounds.insetBy(dx: 1.5, dy: 1.5), Layout.imageRadius - 1.5)
            ring.lineWidth = 3
            NSColor.controlAccentColor.setStroke()
            ring.stroke()
        }
    }
}
