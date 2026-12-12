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
        // As wide as the pane allows, up to the cap.
        let fill = contentStack.widthAnchor.constraint(
            equalTo: document.widthAnchor, constant: -2 * Layout.paneContentX
        )
        // Below the window's own "stay put" (500), or the window would shrink
        // to the cap.
        fill.priority = NSLayoutConstraint.Priority(490)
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
            contentStack.centerXAnchor.constraint(equalTo: document.centerXAnchor),
            contentStack.widthAnchor.constraint(lessThanOrEqualToConstant: Layout.paneContentMaxWidth),
            contentStack.widthAnchor.constraint(
                lessThanOrEqualTo: document.widthAnchor, constant: -2 * Layout.paneContentX
            ),
            fill,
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
    private let overlay = PictureOverlay()
    private var wiggleTimer: Timer?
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
        view.isVerticallyResizable = false
        view.minSize = .zero
        view.overlay.owner = view
        view.addSubview(view.overlay)
        return view
    }

    /// Every picture with the rectangle of the room its line reserved.
    fileprivate func pictureFrames() -> [(Int, PictureAttachment, NSRect)] {
        guard let manager = textLayoutManager, let content = manager.textContentManager else { return [] }
        manager.ensureLayout(for: manager.documentRange)
        return pictures.compactMap { location, attachment in
            guard let at = content.location(content.documentRange.location, offsetBy: location),
                  let fragment = manager.textLayoutFragment(for: at),
                  let line = fragment.textLineFragments.first
            else { return nil }
            let size = attachment.size(forWidth: bounds.width)
            let rect = NSRect(
                x: textContainerOrigin.x,
                y: textContainerOrigin.y + fragment.layoutFragmentFrame.minY + line.typographicBounds.minY,
                width: size.width, height: size.height
            )
            return (location, attachment, rect)
        }
    }

    private func redrawPictures() {
        overlay.frame = bounds
        overlay.needsDisplay = true
        let range = selectedRange()
        let shaking = window?.firstResponder === self
            && pictures.contains { NSLocationInRange($0.location, range) }
        if shaking, wiggleTimer == nil {
            wiggleTimer = Timer.scheduledTimer(withTimeInterval: 1.0 / 60, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated { self?.overlay.needsDisplay = true }
            }
        } else if !shaking {
            wiggleTimer?.invalidate()
            wiggleTimer = nil
        }
    }

    /// Stays above the views TextKit adds lazily.
    override func didAddSubview(_ subview: NSView) {
        super.didAddSubview(subview)
        if subview !== overlay, overlay.superview === self {
            addSubview(overlay, positioned: .above, relativeTo: nil)
        }
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        redrawPictures()
    }

    override func becomeFirstResponder() -> Bool {
        let ok = super.becomeFirstResponder()
        DispatchQueue.main.async { [weak self] in self?.redrawPictures() }
        return ok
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
        redrawPictures()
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
        redrawPictures()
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
        var typed = (string as NSString).substring(
            with: NSRange(location: line.location, length: selectedRange().location - line.location)
        )
        let tabs = typed.prefix { $0 == "\t" }.count
        typed.removeFirst(tabs)
        let replacement: NSAttributedString
        if typed.range(of: "^(•  |- )?\\[[ xX]?\\] $", options: .regularExpression) != nil {
            replacement = PageLists.box(checked: typed.lowercased().contains("x"), attributes: Self.textAttributes)
        } else if typed == "- " || typed == "* " {
            replacement = NSAttributedString(string: PageLists.bullet, attributes: Self.textAttributes)
        } else {
            return
        }
        textStorage.replaceCharacters(
            in: NSRange(location: line.location + tabs, length: typed.utf16.count), with: replacement
        )
        setSelectedRange(NSRange(location: line.location + tabs + replacement.length, length: 0))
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
                    style.headIndent = CGFloat(marker.indent) * PageLists.indentStep
                        + textStorage.attributedSubstring(from: NSRange(
                            location: start + marker.indent, length: marker.length - marker.indent
                        )).size().width
                    style.paragraphSpacing = 4
                }
                style.tabStops = []
                style.defaultTabInterval = PageLists.indentStep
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
        // Return on an empty item goes a level up, then ends the list.
        if content.utf16.count <= marker.length {
            if marker.indent > 0 {
                changeIndent(by: -1)
                return
            }
            insertText("", replacementRange: NSRange(location: line.location, length: content.utf16.count))
            return
        }
        let next = NSMutableAttributedString(string: "\n", attributes: Self.textAttributes)
        next.append(NSAttributedString(
            string: String(repeating: "\t", count: marker.indent), attributes: Self.textAttributes
        ))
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
            if marker.indent > 0 {
                changeIndent(by: -1)
                return
            }
            insertText("", replacementRange: NSRange(location: start, length: marker.length))
            return
        }
        super.deleteBackward(sender)
    }

    override func insertTab(_ sender: Any?) {
        if !changeIndent(by: 1) { super.insertTab(sender) }
    }

    override func insertBacktab(_ sender: Any?) {
        changeIndent(by: -1)
    }

    /// Tab and ⇧Tab move the list item under the caret a level in or out; an
    /// item goes at most one level under the one above. `false` off a list.
    @discardableResult
    private func changeIndent(by step: Int) -> Bool {
        guard let textStorage else { return false }
        let start = caretLine.location
        guard let marker = PageLists.marker(textStorage, at: start) else { return false }
        var limit = 0
        if start > 0 {
            let above = (string as NSString).lineRange(for: NSRange(location: start - 1, length: 0))
            if let parent = PageLists.marker(textStorage, at: above.location) { limit = parent.indent + 1 }
        }
        let level = max(0, min(marker.indent + step, step > 0 ? limit : marker.indent))
        guard level != marker.indent else { return true }
        let caret = selectedRange()
        let tabs = NSAttributedString(string: String(repeating: "\t", count: level), attributes: Self.textAttributes)
        insertText(tabs, replacementRange: NSRange(location: start, length: marker.indent))
        setSelectedRange(NSRange(
            location: max(start + level, caret.location + level - marker.indent), length: caret.length
        ))
        return true
    }

    /// A click on a checkbox ticks it.
    private func toggleBox(at point: NSPoint) -> Bool {
        guard let textStorage, textStorage.length > 0 else { return false }
        let index = characterIndexForInsertion(at: point)
        let line = (string as NSString).lineRange(for: NSRange(location: min(index, textStorage.length), length: 0))
        guard line.location < textStorage.length,
              let marker = PageLists.marker(textStorage, at: line.location), marker.checked != nil,
              index - line.location <= marker.indent + 1,
              let box = textStorage.attribute(.attachment, at: line.location + marker.indent, effectiveRange: nil)
                as? PageLists.CheckAttachment,
              let window
        else { return false }
        let rect = window.convertFromScreen(firstRect(
            forCharacterRange: NSRange(location: line.location + marker.indent, length: 1), actualRange: nil
        ))
        guard convert(rect, from: nil).insetBy(dx: -3, dy: -3).contains(point) else { return false }
        let ticked = NSMutableAttributedString(attachment: PageLists.CheckAttachment(checked: !box.checked))
        ticked.addAttributes(Self.textAttributes, range: NSRange(location: 0, length: 1))
        textStorage.replaceCharacters(in: NSRange(location: line.location + marker.indent, length: 1), with: ticked)
        didChangeText()
        flush()
        return true
    }

    override func resignFirstResponder() -> Bool {
        flush()
        let done = super.resignFirstResponder()
        DispatchQueue.main.async { [weak self] in self?.redrawPictures() }
        return done
    }

    // MARK: - Selection, keys

    override func setSelectedRanges(
        _ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool
    ) {
        super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
        typingAttributes = Self.textAttributes
        redrawPictures()
    }

    override func cancelOperation(_ sender: Any?) { onEscape?() }

    override func moveUp(_ sender: Any?) {
        let before = selectedRange()
        super.moveUp(sender)
        if before.location == 0, before.length == 0 { onMoveUpPastStart?() }
    }

    // MARK: - Pictures: click, drag, paste

    private func picture(at point: NSPoint) -> (location: Int, picture: PictureAttachment)? {
        pictureFrames().first { $0.2.contains(point) }.map { ($0.0, $0.1) }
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
                overlay.dropY = nil
                if dragged {
                    movePicture(at: hit.location, to: dropIndex(at: convert(next.locationInWindow, from: nil)))
                }
                break
            }
            if !dragged, abs(next.locationInWindow.y - event.locationInWindow.y) < 4 { continue }
            dragged = true
            NSCursor.closedHand.set()
            autoscroll(with: next)
            overlay.dropY = lineY(at: dropIndex(at: convert(next.locationInWindow, from: nil)))
        }
    }

    /// The line boundary a drop at `point` means: the upper half of a line or
    /// picture drops before it, the lower half after it. Only the height
    /// counts, not where along the line the pointer is.
    func dropIndex(at point: NSPoint) -> Int {
        let end = (string as NSString).length
        guard let manager = textLayoutManager, let content = manager.textContentManager else { return end }
        let local = CGPoint(x: 1, y: point.y - textContainerOrigin.y)
        if local.y <= 0 { return 0 }
        guard let fragment = manager.textLayoutFragment(for: local),
              let range = fragment.textElement?.elementRange
        else { return end }
        let edge = local.y > fragment.layoutFragmentFrame.midY ? range.endLocation : range.location
        return content.offset(from: content.documentRange.location, to: edge)
    }

    /// Height of the boundary in front of the line at `index`.
    private func lineY(at index: Int) -> CGFloat? {
        guard let manager = textLayoutManager, let content = manager.textContentManager else { return nil }
        let end = (string as NSString).length
        guard let location = content.location(content.documentRange.location, offsetBy: min(index, max(0, end - 1))),
              let fragment = manager.textLayoutFragment(for: location)
        else { return nil }
        let frame = fragment.layoutFragmentFrame
        return textContainerOrigin.y + (index >= end ? frame.maxY : frame.minY)
    }

    /// Moves the picture at `location` to the line boundary `target`.
    func movePicture(at location: Int, to target: Int) {
        guard let textStorage, location < textStorage.length else { return }
        let text = textStorage.string as NSString
        var destination = min(max(target, 0), text.length)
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
                let after = selectedRange().location
                let text = string as NSString
                if after == text.length || text.character(at: after) != 10 {
                    insertText(
                        NSAttributedString(string: "\n", attributes: Self.textAttributes),
                        replacementRange: NSRange(location: after, length: 0)
                    )
                } else {
                    setSelectedRange(NSRange(location: after + 1, length: 0))
                }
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

/// A picture inside the page text: it only reserves the room (full line width,
/// its own proportions); `PictureOverlay` draws it. Attachment views were
/// dropped by TextKit on relayout: pictures blinked and vanished while typing.
final class PictureAttachment: NSTextAttachment {
    let blockId: String
    let picture: NSImage?

    @MainActor
    init(block: PageBlock) {
        blockId = block.id
        picture = TaskImages.thumbnail(block.path)
        super.init(data: nil, ofType: nil)
        image = NSImage(size: NSSize(width: 1, height: 1))
        allowsTextAttachmentView = false
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    /// The picture at its own proportions: the full width, narrower only
    /// when that would make it taller than the cap.
    nonisolated func size(forWidth width: CGFloat) -> CGSize {
        guard let size = picture?.size, size.width > 0, size.height > 0 else { return .zero }
        let scale = min(width / size.width, 560 / size.height)
        return CGSize(width: floor(size.width * scale), height: floor(size.height * scale))
    }

    override func attachmentBounds(
        for attributes: [NSAttributedString.Key: Any], location: any NSTextLocation,
        textContainer: NSTextContainer?, proposedLineFragment: CGRect, position: CGPoint
    ) -> CGRect {
        let width = max(1, proposedLineFragment.width - position.x)
        return CGRect(origin: .zero, size: size(forWidth: width))
    }
}

/// Draws the pictures over the text, rounded like the column's; the selected
/// ones get a ring and shake. Takes no clicks.
private final class PictureOverlay: NSView {
    weak var owner: PageBodyTextView?
    /// Where a dragged picture would land.
    var dropY: CGFloat? {
        didSet { needsDisplay = true }
    }
    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        guard let owner, let context = NSGraphicsContext.current?.cgContext else { return }
        defer {
            if let dropY {
                NSColor.controlAccentColor.setFill()
                NSBezierPath(
                    roundedRect: NSRect(x: 0, y: max(0, min(dropY - 1, bounds.height - 2)), width: bounds.width, height: 2),
                    xRadius: 1, yRadius: 1
                ).fill()
            }
        }
        let selection = owner.selectedRange()
        let focused = window?.firstResponder === owner
        for (location, attachment, rect) in owner.pictureFrames() {
            guard let image = attachment.picture else { continue }
            let selected = focused && NSLocationInRange(location, selection)
            context.saveGState()
            if selected {
                let angle = sin(CACurrentMediaTime() * 2 * .pi * 7) * min(0.008, 2 / rect.width)
                context.translateBy(x: rect.midX, y: rect.midY)
                context.rotate(by: angle)
                context.translateBy(x: -rect.midX, y: -rect.midY)
            }
            NSGraphicsContext.saveGraphicsState()
            TaskImages.continuous(rect, Layout.imageRadius).addClip()
            image.draw(
                in: rect, from: NSRect(origin: .zero, size: image.size), operation: .sourceOver,
                fraction: 1, respectFlipped: true, hints: nil
            )
            NSGraphicsContext.restoreGraphicsState()
            if selected {
                let ring = TaskImages.continuous(rect.insetBy(dx: 1.5, dy: 1.5), Layout.imageRadius - 1.5)
                ring.lineWidth = 3
                NSColor.controlAccentColor.setStroke()
                ring.stroke()
            }
            context.restoreGState()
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
        manager.ensureLayout(for: manager.documentRange)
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
