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
    /// Shown while no task is open: how to open one.
    let emptyHint: NSTextField = {
        let field = NSTextField(wrappingLabelWithString: "⌘-клик по задаче,\nчтобы открыть её здесь")
        field.font = .systemFont(ofSize: Typography.taskSize)
        field.textColor = Palette.textSecondary
        field.alignment = .center
        field.isSelectable = false
        field.translatesAutoresizingMaskIntoConstraints = false
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return field
    }()
    /// Esc in the page: the caret goes back to the board.
    var onEscape: (() -> Void)?

    fileprivate static func rowId(_ store: BoardStore, _ taskId: String) -> String? {
        ColumnId.all.lazy.compactMap { store.snapshot($0).first { $0.taskId == taskId }?.id }.first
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
        addSubview(emptyHint)
        NSLayoutConstraint.activate([
            emptyHint.centerYAnchor.constraint(equalTo: centerYAnchor),
            emptyHint.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Layout.paneContentX),
            emptyHint.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Layout.paneContentX),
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
        emptyHint.isHidden = taskId != nil && store != nil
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
        // The body is its own section after the subtasks.
        contentStack.setCustomSpacing(host.editor.fetchRows().count > 1 ? 24 : 16, after: host)

        // The page body (text with pictures), under the subtasks.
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

        host.editor.onEscape = { [weak self] in self?.onEscape?() }
        bodyHost.text.onEscape = { [weak self] in self?.onEscape?() }
        if !sameTask { scrollToTop() }
    }

    /// The page editor, for tests.
    var pageEditor: ColumnTextView? { page?.editor }
    var bodyEditor: PageBodyTextView? { body?.text }
}

/// The body of a task page: ordinary text with pictures inside it, as in a
/// markdown document. Saved after a short pause.
final class PageBodyTextView: NSTextView, NSTextLayoutManagerDelegate {
    private var store: BoardStore?
    private var taskId = ""
    private var timer: Timer?
    var onMoveUpPastStart: (() -> Void)?
    var onEscape: (() -> Void)?

    private static let textAttributes: [NSAttributedString.Key: Any] = {
        let paragraph = NSMutableParagraphStyle()
        paragraph.minimumLineHeight = Typography.taskLineHeight
        paragraph.maximumLineHeight = Typography.taskLineHeight
        // Prose rhythm: 8 between paragraphs, 12 around a picture.
        paragraph.paragraphSpacing = 8
        return [
            .font: NSFont.systemFont(ofSize: Typography.taskSize),
            .foregroundColor: Palette.textPrimary,
            .paragraphStyle: paragraph,
        ]
    }()

    /// A picture's line takes the picture's height, not the text's.
    private static func pictureText(_ picture: PictureAttachment) -> NSAttributedString {
        let paragraph = NSMutableParagraphStyle()
        paragraph.paragraphSpacing = 6
        paragraph.paragraphSpacingBefore = 6
        let text = NSMutableAttributedString(attachment: picture)
        text.addAttributes(
            [.font: NSFont.systemFont(ofSize: Typography.taskSize), .paragraphStyle: paragraph],
            range: NSRange(location: 0, length: text.length)
        )
        return text
    }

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
        view.typingAttributes = textAttributes
        view.textLayoutManager?.delegate = view
        return view
    }

    /// Glyphs centred in their line, as in the column; a picture's line is
    /// left alone.
    nonisolated func textLayoutManager(
        _ textLayoutManager: NSTextLayoutManager,
        textLayoutFragmentFor location: any NSTextLocation,
        in textElement: NSTextElement
    ) -> NSTextLayoutFragment {
        var hasPicture = false
        if let text = (textElement as? NSTextParagraph)?.attributedString {
            text.enumerateAttribute(.attachment, in: NSRange(location: 0, length: text.length)) { value, _, _ in
                if value is PictureAttachment { hasPicture = true }
            }
        }
        return hasPicture
            ? NSTextLayoutFragment(textElement: textElement, range: textElement.elementRange)
            : CenteredTextLayoutFragment(textElement: textElement, range: textElement.elementRange)
    }

    /// The task's row now: its section id changes when the task moves.
    fileprivate var rowId: String? {
        store.flatMap { DetailPaneView.rowId($0, taskId) }
    }

    private var blocks: [PageBlock] {
        guard let rowId, let store else { return [] }
        return store.core.page(id: rowId).filter { $0.kind == "paragraph" || $0.kind == "image" }
    }

    // MARK: - Page <-> text

    /// The stored blocks as one text: every block on its own lines, a picture
    /// as an attachment character.
    private static func render(_ blocks: [PageBlock]) -> NSAttributedString {
        let result = NSMutableAttributedString()
        for (index, block) in blocks.enumerated() {
            if index > 0 { result.append(NSAttributedString(string: "\n", attributes: textAttributes)) }
            if block.kind == "image" {
                result.append(pictureText(PictureAttachment(block: block)))
            } else {
                result.append(PageLists.shown(block.text, attributes: textAttributes))
            }
        }
        return result
    }

    private var pictures: [(location: Int, picture: PictureAttachment)] {
        guard let textStorage else { return [] }
        var found: [(Int, PictureAttachment)] = []
        textStorage.enumerateAttribute(
            .attachment, in: NSRange(location: 0, length: textStorage.length)
        ) { value, range, _ in
            if let picture = value as? PictureAttachment { found.append((range.location, picture)) }
        }
        return found
    }

    /// Text typed against a picture goes to its own line.
    private func separatePictures() {
        guard let textStorage else { return }
        let newline = NSAttributedString(string: "\n", attributes: Self.textAttributes)
        for (location, _) in pictures.reversed() {
            let text = textStorage.string as NSString
            if location + 1 < text.length, text.character(at: location + 1) != 10 {
                textStorage.insert(newline, at: location + 1)
            }
            if location > 0, text.character(at: location - 1) != 10 {
                textStorage.insert(newline, at: location)
            }
        }
    }

    /// The text cut back into page items.
    private var items: [PageItem] {
        let text = string as NSString
        var result: [PageItem] = []
        var start = 0
        var afterPicture = false
        func paragraph(to end: Int, beforePicture: Bool) {
            var piece = text.substring(with: NSRange(location: start, length: end - start))
            // Nothing but the separator means there is no paragraph here.
            if piece.isEmpty || (afterPicture && beforePicture && piece == "\n") { return }
            if afterPicture, piece.hasPrefix("\n") { piece.removeFirst() }
            if beforePicture, piece.hasSuffix("\n") { piece.removeLast() }
            let found = text.range(of: piece, options: [], range: NSRange(location: start, length: end - start))
            let source = piece.isEmpty || found.location == NSNotFound
                ? piece
                : textStorage.map { PageLists.markdown($0.attributedSubstring(from: found)) } ?? piece
            result.append(PageItem(block: "", text: source))
        }
        for (location, picture) in pictures {
            paragraph(to: location, beforePicture: true)
            result.append(PageItem(block: picture.blockId, text: ""))
            start = location + 1
            afterPicture = true
        }
        paragraph(to: text.length, beforePicture: false)
        return result
    }

    /// Takes the stored body, unless an edit is still waiting to be saved.
    func reload() {
        guard timer == nil, !hasMarkedText() else { return }
        let stored = blocks.map {
            $0.kind == "image" ? PageItem(block: $0.id, text: "") : PageItem(block: "", text: $0.text)
        }
        if items == stored { return }
        let fresh = Self.render(blocks)
        let selection = selectedRange()
        textStorage?.setAttributedString(fresh)
        restyle()
        setSelectedRange(NSRange(location: min(selection.location, fresh.length), length: 0))
        needsDisplay = true
        NotificationCenter.default.post(name: NSText.didChangeNotification, object: self)
    }

    func flush() {
        guard timer != nil else { return }
        timer?.invalidate()
        timer = nil
        save()
    }

    private func save() {
        guard let rowId, let store else { return }
        separatePictures()
        do {
            try store.dispatch([.setPageContent(id: rowId, items: items)])
        } catch {
            NSSound.beep()
            store.reloadAll()
        }
    }

    override func didChangeText() {
        super.didChangeText()
        if !hasMarkedText() {
            formatMarker()
            restyle()
        }
        needsDisplay = true
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: 0.3, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.flush() }
        }
    }

    // MARK: - Lists

    private var caretLine: NSRange {
        (string as NSString).lineRange(for: NSRange(location: selectedRange().location, length: 0))
    }

    /// Typing `- `, `[] ` or `[ ] ` at the start of a line turns it into a
    /// bullet or a checkbox.
    private func formatMarker() {
        guard let textStorage, selectedRange().length == 0 else { return }
        let line = caretLine
        let typed = (string as NSString).substring(
            with: NSRange(location: line.location, length: selectedRange().location - line.location)
        )
        let replacement: NSAttributedString
        if typed.range(of: "^(•  |- )?\\[[ xX]?\\] $", options: .regularExpression) != nil {
            replacement = PageLists.box(checked: typed.lowercased().contains("x"), attributes: Self.textAttributes)
        } else if typed == "- " || typed == "* " {
            replacement = NSAttributedString(string: PageLists.bullet, attributes: Self.textAttributes)
        } else {
            return
        }
        textStorage.replaceCharacters(
            in: NSRange(location: line.location, length: typed.utf16.count), with: replacement
        )
        setSelectedRange(NSRange(location: line.location + replacement.length, length: 0))
    }

    /// List items hang their wrapped lines under the text and sit closer
    /// together than paragraphs.
    private func restyle() {
        guard let textStorage else { return }
        let text = textStorage.string as NSString
        var start = 0
        textStorage.beginEditing()
        while start < text.length {
            let line = text.lineRange(for: NSRange(location: start, length: 0))
            if !(textStorage.attribute(.attachment, at: start, effectiveRange: nil) is PictureAttachment),
               let base = Self.textAttributes[.paragraphStyle] as? NSParagraphStyle,
               let style = base.mutableCopy() as? NSMutableParagraphStyle
            {
                if let marker = PageLists.marker(textStorage, at: start) {
                    style.headIndent = textStorage.attributedSubstring(
                        from: NSRange(location: start, length: marker.length)
                    ).size().width
                    style.paragraphSpacing = 4
                }
                textStorage.addAttribute(.paragraphStyle, value: style, range: line)
            }
            start = NSMaxRange(line)
        }
        textStorage.endEditing()
    }

    override func insertNewline(_ sender: Any?) {
        guard let textStorage, selectedRange().length == 0,
              let marker = PageLists.marker(textStorage, at: caretLine.location)
        else {
            super.insertNewline(sender)
            return
        }
        let line = caretLine
        let content = (string as NSString).substring(with: line).trimmingCharacters(in: .newlines)
        // Return on an empty item ends the list.
        if content.utf16.count <= marker.length {
            insertText("", replacementRange: NSRange(location: line.location, length: content.utf16.count))
            return
        }
        let next = NSMutableAttributedString(string: "\n", attributes: Self.textAttributes)
        next.append(marker.next.map { NSAttributedString(string: $0, attributes: Self.textAttributes) }
            ?? PageLists.box(checked: false, attributes: Self.textAttributes))
        insertText(next, replacementRange: selectedRange())
    }

    /// ⌫ right after a marker removes the whole marker.
    override func deleteBackward(_ sender: Any?) {
        let caret = selectedRange()
        let start = caretLine.location
        if caret.length == 0, let textStorage, let marker = PageLists.marker(textStorage, at: start),
           caret.location == start + marker.length
        {
            insertText("", replacementRange: NSRange(location: start, length: marker.length))
            return
        }
        super.deleteBackward(sender)
    }

    /// A click on a checkbox ticks it.
    private func toggleBox(at point: NSPoint) -> Bool {
        guard let textStorage, textStorage.length > 0 else { return false }
        let index = characterIndexForInsertion(at: point)
        let line = (string as NSString).lineRange(for: NSRange(location: min(index, textStorage.length), length: 0))
        guard line.location < textStorage.length, index - line.location <= 1,
              let box = textStorage.attribute(.attachment, at: line.location, effectiveRange: nil)
                as? PageLists.CheckAttachment,
              let window
        else { return false }
        let rect = window.convertFromScreen(firstRect(
            forCharacterRange: NSRange(location: line.location, length: 1), actualRange: nil
        ))
        guard convert(rect, from: nil).insetBy(dx: -3, dy: -3).contains(point) else { return false }
        let ticked = NSMutableAttributedString(attachment: PageLists.CheckAttachment(checked: !box.checked))
        ticked.addAttributes(Self.textAttributes, range: NSRange(location: 0, length: 1))
        textStorage.replaceCharacters(in: NSRange(location: line.location, length: 1), with: ticked)
        didChangeText()
        flush()
        return true
    }

    override func resignFirstResponder() -> Bool {
        flush()
        let done = super.resignFirstResponder()
        markPictures(selected: false)
        return done
    }

    // MARK: - Selection, keys

    override func setSelectedRanges(
        _ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool
    ) {
        super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
        typingAttributes = Self.textAttributes
        markPictures(selected: true)
    }

    /// Selected pictures shake, as in the column.
    private func markPictures(selected: Bool) {
        let range = selectedRange()
        for (location, picture) in pictures {
            picture.view?.isSelected = selected && NSLocationInRange(location, range)
        }
    }

    override func cancelOperation(_ sender: Any?) { onEscape?() }

    override func moveUp(_ sender: Any?) {
        let before = selectedRange()
        super.moveUp(sender)
        if before.location == 0, before.length == 0 { onMoveUpPastStart?() }
    }

    // MARK: - Pictures: click, drag, paste

    private func picture(at point: NSPoint) -> (location: Int, picture: PictureAttachment)? {
        pictures.first { entry in
            guard let view = entry.picture.view, view.window != nil else { return false }
            return view.convert(view.bounds, to: self).contains(point)
        }
    }

    override func mouseDown(with event: NSEvent) {
        if toggleBox(at: convert(event.locationInWindow, from: nil)) { return }
        guard let window, let hit = picture(at: convert(event.locationInWindow, from: nil)) else {
            super.mouseDown(with: event)
            return
        }
        window.makeFirstResponder(self)
        setSelectedRange(NSRange(location: hit.location, length: 1))
        var dragged = false
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]) {
            if next.type == .leftMouseUp {
                if dragged {
                    movePicture(at: hit.location, to: characterIndexForInsertion(at: convert(next.locationInWindow, from: nil)))
                }
                break
            }
            if !dragged, abs(next.locationInWindow.y - event.locationInWindow.y) < 4 { continue }
            dragged = true
            NSCursor.closedHand.set()
            autoscroll(with: next)
        }
    }

    /// Moves the picture at `location` to the line boundary nearest `target`.
    func movePicture(at location: Int, to target: Int) {
        guard let textStorage, location < textStorage.length else { return }
        let text = textStorage.string as NSString
        let line = text.lineRange(for: NSRange(location: min(target, text.length), length: 0))
        var destination = target - line.location > line.length / 2 ? NSMaxRange(line) : line.location
        // The picture leaves with one of its separators.
        var source = NSRange(location: location, length: 1)
        if NSMaxRange(source) < text.length, text.character(at: NSMaxRange(source)) == 10 {
            source.length += 1
        } else if source.location > 0, text.character(at: source.location - 1) == 10 {
            source = NSRange(location: source.location - 1, length: 2)
        }
        if destination >= source.location, destination <= NSMaxRange(source) { return }
        let moved = NSMutableAttributedString(
            attributedString: textStorage.attributedSubstring(from: NSRange(location: location, length: 1))
        )
        if destination > source.location { destination -= source.length }
        textStorage.beginEditing()
        textStorage.deleteCharacters(in: source)
        let newline = NSAttributedString(string: "\n", attributes: Self.textAttributes)
        let rest = textStorage.string as NSString
        if destination == rest.length, rest.length > 0, rest.character(at: rest.length - 1) != 10 {
            moved.insert(newline, at: 0)
        } else if destination < rest.length {
            moved.append(newline)
        }
        textStorage.insert(moved, at: destination)
        textStorage.endEditing()
        didChangeText()
        flush()
    }

    override func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
        if item.action == #selector(paste(_:)),
           NSPasteboard.general.availableType(from: [.png, .tiff, .fileURL]) != nil
        {
            return true
        }
        return super.validateUserInterfaceItem(item)
    }

    /// ⌘V with a picture puts it at the caret; text pastes as text.
    override func paste(_ sender: Any?) {
        guard !hasMarkedText(), let files = TaskImages.pasteboardImageFiles(.general) else {
            super.paste(sender)
            return
        }
        insertPictures(paths: files.paths)
        files.cleanup()
    }

    func insertPictures(paths: [String]) {
        guard let store else { return }
        for path in paths {
            flush()
            let caret = selectedRange()
            let known = Set(blocks.map(\.id))
            guard let rowId else { return }
            do {
                try store.dispatch([.addImage(id: rowId, path: path)])
            } catch {
                NSSound.beep()
                continue
            }
            // The core appends it; move it to the caret.
            guard let added = blocks.first(where: { !known.contains($0.id) }) else { continue }
            let end = pictures.first { $0.picture.blockId == added.id }?.location
            setSelectedRange(caret)
            if let end {
                // Already shown at the end by the refresh: take it from there.
                movePicture(at: end, to: caret.location)
            } else {
                insertText(Self.pictureText(PictureAttachment(block: added)), replacementRange: caret)
                flush()
            }
        }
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
        ).draw(at: NSPoint(x: 0, y: 3))
    }
}

/// A picture inside the page text: the full line width, its own proportions.
final class PictureAttachment: NSTextAttachment {
    let blockId: String
    let pictureView: PictureView?
    var view: PictureView? { pictureView }

    @MainActor
    init(block: PageBlock) {
        blockId = block.id
        let loaded = TaskImages.thumbnail(block.path)
        pictureView = loaded.map(PictureView.init)
        super.init(data: nil, ofType: nil)
        allowsTextAttachmentView = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func viewProvider(
        for parentView: NSView?, location: any NSTextLocation, textContainer: NSTextContainer?
    ) -> NSTextAttachmentViewProvider? {
        let provider = PictureProvider(
            textAttachment: self, parentView: parentView,
            textLayoutManager: textContainer?.textLayoutManager, location: location
        )
        provider.tracksTextAttachmentViewBounds = true
        return provider
    }
}

private final class PictureProvider: NSTextAttachmentViewProvider {
    override func loadView() {
        nonisolated(unsafe) let picture = textAttachment as? PictureAttachment
        nonisolated(unsafe) var result: NSView?
        MainActor.assumeIsolated { result = picture?.pictureView ?? NSView() }
        view = result
    }

    override func attachmentBounds(
        for attributes: [NSAttributedString.Key: Any], location: any NSTextLocation,
        textContainer: NSTextContainer?, proposedLineFragment: CGRect, position: CGPoint
    ) -> CGRect {
        nonisolated(unsafe) let picture = textAttachment as? PictureAttachment
        let size = MainActor.assumeIsolated {
            picture?.pictureView?.image.size ?? NSSize(width: 1, height: 1)
        }
        let width = max(1, proposedLineFragment.width - position.x)
        return CGRect(x: 0, y: 0, width: width, height: floor(width * size.height / max(size.width, 1)))
    }
}

/// Draws one picture, rounded like the column's; shakes while selected.
final class PictureView: NSView {
    let image: NSImage
    var isSelected = false {
        didSet {
            guard isSelected != oldValue else { return }
            needsDisplay = true
            shake()
        }
    }

    init(image: NSImage) {
        self.image = image
        super.init(frame: .zero)
        wantsLayer = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    private func shake() {
        layer?.removeAnimation(forKey: "shake")
        guard isSelected, bounds.width > 0 else { return }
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

    override func draw(_ dirtyRect: NSRect) {
        NSGraphicsContext.saveGraphicsState()
        TaskImages.continuous(bounds, Layout.imageRadius).addClip()
        image.draw(
            in: bounds, from: NSRect(origin: .zero, size: image.size), operation: .sourceOver,
            fraction: 1, respectFlipped: true, hints: nil
        )
        NSGraphicsContext.restoreGraphicsState()
        if isSelected {
            let ring = TaskImages.continuous(bounds.insetBy(dx: 1.5, dy: 1.5), Layout.imageRadius - 1.5)
            ring.lineWidth = 3
            NSColor.controlAccentColor.setStroke()
            ring.stroke()
        }
    }
}

/// Sizes the body text inside the pane's stack: width from the layout, height
/// from the text.
private final class PageBodyHost: NSView {
    let text: PageBodyTextView

    var rowId: String? { text.rowId }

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
        // Where the last line ends (`usageBounds` never shrinks).
        var height: CGFloat = 0
        manager.enumerateTextLayoutFragments(
            from: manager.documentRange.endLocation, options: [.reverse, .ensuresLayout]
        ) { fragment in
            height = ceil(fragment.layoutFragmentFrame.maxY)
            return false
        }
        // The empty last line has no fragment of its own.
        if text.string.hasSuffix("\n") { height += Typography.taskLineHeight }
        return max(Typography.taskLineHeight * 3, height)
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
