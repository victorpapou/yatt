import AppKit
import YattFFIBindings
import YattUI

/// One board column: the 52 pt header (icon + title) over a vertical scroll
/// view whose document is a single `NSTextView`. One paragraph = one task.
///
/// The text is built only from `Core.snapshot(column)`. Swift never edits the
/// document itself: the translator either lets AppKit change one task's title
/// locally (and schedules a debounced `Rename`) or rejects the edit and sends
/// structural commands to Rust.
final class ColumnView: NSView {
    let column: ColumnId

    /// Tap on a task row — opens the inspector (phase-4 wiring).
    var onTaskTap: ((String) -> Void)? {
        didSet { editor.onTaskTap = onTaskTap }
    }

    private let store: BoardStore
    private let presentation: ColumnPresentation
    private let header = NSView()
    private let scrollView = ColumnScrollView()
    let editor: ColumnTextView
    /// The icon's 16 × 16 container, the same box as the checkbox. The native
    /// SF Symbol inside is centred on the container and may overflow it —
    /// the container is a slot, it does not clip. (Owner 2026-12-12: all
    /// icons are native SF Symbols, no PUA code points.)
    private let iconSlot = NSView()
    private let iconView = NSImageView()
    private let titleField = designLabel(
        "",
        size: 1,
        lineHeight: 1,
        color: Palette.textSecondary,
        dropsCellPadding: true
    )

    init(column: ColumnId, store: BoardStore) {
        self.column = column
        self.store = store
        self.presentation = column.presentation
        self.editor = ColumnTextView(column: column, store: store)
        super.init(frame: .zero)
        wantsLayer = true

        header.wantsLayer = true
        addSubview(header)

        // One template for every column: the header is built from the
        // presentation only, so icon/title changes never touch layout.
        // Native SF Symbol (tokens.md §2): point size 15 (tokens.md §2),
        // weight regular — из имени shared-стиля «08 Subheadline/1 Default».
        // Цвет — contentTintColor семантическим системным цветом.
        let iconConfiguration = NSImage.SymbolConfiguration(
            pointSize: Typography.columnIconSymbolSize,
            weight: .regular
        )
        iconView.image = NSImage(
            systemSymbolName: presentation.symbol,
            accessibilityDescription: presentation.title
        )?.withSymbolConfiguration(iconConfiguration)
        iconView.contentTintColor = Palette.textSecondary
        iconSlot.addSubview(iconView)
        header.addSubview(iconSlot)

        titleField.attributedStringValue = NSAttributedString(
            string: presentation.title,
            attributes: [
                .font: NSFont.systemFont(ofSize: Typography.columnTitleSize),
                .foregroundColor: Palette.textSecondary,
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
        scrollView.documentView = editor
        addSubview(scrollView)

        editor.onTaskTap = { [weak self] id in self?.onTaskTap?(id) }
        editor.apply(rows: store.snapshot(column))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    func apply(snapshot: [TaskRow]) {
        editor.apply(rows: snapshot)
    }

    func flushPendingEdits() {
        editor.flushPendingRename()
    }

    override func layout() {
        super.layout()
        header.frame = CGRect(x: 0, y: 0, width: bounds.width, height: Layout.columnHeaderHeight)
        scrollView.frame = CGRect(
            x: 0,
            y: Layout.columnHeaderHeight,
            width: bounds.width,
            height: bounds.height - Layout.columnHeaderHeight
        )

        // The mock's 16 × 16 icon container, for every column — the same box
        // as the checkbox (owner 2026-12-11). The symbol image is centred on
        // it and may overflow it: the container is a slot, not a clip
        // (owner 2026-12-11: «иконка не должна быть обрезана контейнером,
        // быть центрирована»).
        let iconSize = Layout.columnIconBox
        iconSlot.frame = CGRect(
            x: Layout.columnHeaderPadX,
            y: 18,
            width: iconSize,
            height: iconSize
        )
        let iconImageSize = iconView.image?.size ?? .zero
        iconView.frame = CGRect(
            x: (iconSize - iconImageSize.width) / 2,
            y: (iconSize - iconImageSize.height) / 2,
            width: iconImageSize.width,
            height: iconImageSize.height
        )
        // The icon's ink centre is the header centre; lift the title by the
        // one shared token so its ink lands on the same centre line.
        titleField.frame = CGRect(
            x: Layout.columnHeaderPadX + iconSize + Layout.columnIconGap,
            y: (Layout.columnHeaderHeight - Typography.columnTitleLineHeight) / 2
                + Typography.columnTitleInkLift,
            width: bounds.width - 48,
            height: Typography.columnTitleLineHeight
        )

        let viewport = scrollView.contentView.bounds.size
        editor.updateSize(width: viewport.width, viewportHeight: viewport.height)
    }
}

/// Attributes that carry task identity through the text system. The paragraph
/// attributes are in UTF-16 ranges; identity is the Rust `TaskId` (owner rule,
/// 2026-12-12: SectionId changes on cross-column moves and their undo, TaskId
/// survives — long-lived references must be TaskId-based).
extension NSAttributedString.Key {
    static let yattTaskId = NSAttributedString.Key("yatt.taskId")
    static let yattDepth = NSAttributedString.Key("yatt.depth")
}

/// Sketch центрирует глифы в строке: baseline = top + (lh − (asc − desc)) / 2
/// + asc (правило синхронизации визуала §4). TextKit 2 при фиксированной
/// `lineHeight` прижимает текст к низу строки; `.baselineOffset` центрирует,
/// но ломает межстрочный интервал, поэтому сдвигаем отрисовку фрагмента
/// целиком: геометрия строк, переносы и интервалы не меняются.
final class CenteredTextLayoutFragment: NSTextLayoutFragment {
    override func draw(at renderingOrigin: CGPoint, in context: CGContext) {
        // Shift by where TextKit actually put the baseline, not by a formula
        // of what it should have done: the formula left the text ~0.7 pt
        // below the Sketch position (owner 2026-12-12, TextCenteringTests).
        var font = NSFont.systemFont(ofSize: Typography.taskSize)
        var lineHeight = Typography.taskLineHeight
        // A task page's title has its own font and line height.
        if let text = (textElement as? NSTextParagraph)?.attributedString, text.length > 0 {
            if let own = text.attribute(.font, at: 0, effectiveRange: nil) as? NSFont { font = own }
            if let style = text.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle,
               style.maximumLineHeight > 0
            {
                lineHeight = style.maximumLineHeight
            }
        }
        var shift: CGFloat = 0
        if let line = textLineFragments.first {
            let actual = line.typographicBounds.minY + line.glyphOrigin.y
            // Cap height centred on the line (and so on the checkbox): the
            // ascender/descender box rule put the caps ~0.4 pt low.
            let wanted = line.typographicBounds.minY
                + lineHeight / 2 + font.capHeight / 2
            shift = actual - wanted
        }
        // No font smoothing: with it AppKit thickens the stems and regular
        // text reads as medium (owner 2026-12-12: «текст жирнее»).
        context.saveGState()
        context.setShouldSmoothFonts(false)
        super.draw(
            at: CGPoint(x: renderingOrigin.x, y: renderingOrigin.y - shift),
            in: context
        )
        context.restoreGState()
    }
}

/// The column text editor. A native `NSTextView` backed by TextKit 2; the
/// only custom drawing is the per-paragraph checkbox and subtask tree line,
/// which AppKit has no control for (they are part of a text line, not a view).
/// The column itself never scrolls sideways (the text wraps to its width),
/// but a plain `NSScrollView` swallows horizontal wheel deltas and they never
/// reach the board's outer scroll view — so with the inspector open (board
/// wider than the main area) the columns did not scroll. Forward
/// horizontal-dominant gestures up the responder chain.
private final class ColumnScrollView: NSScrollView {
    override func scrollWheel(with event: NSEvent) {
        let dx = abs(event.scrollingDeltaX)
        let dy = abs(event.scrollingDeltaY)
        if event.scrollingDeltaX != 0, dx >= dy {
            nextResponder?.scrollWheel(with: event)
            return
        }
        super.scrollWheel(with: event)
    }
}

/// Paints the checkboxes, tree lines, images and placeholder ABOVE the
/// text view's own sublayers: TextKit 2 draws the selection highlight in a
/// view over `NSTextView.draw(_:)`, so decorations painted there vanished
/// under a selection (owner bug 2026-12-12). Takes no clicks.
private final class DecorationOverlay: NSView {
    weak var owner: ColumnTextView?
    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
    override func draw(_ dirtyRect: NSRect) {
        guard let owner, let context = NSGraphicsContext.current?.cgContext else { return }
        owner.paintDecorations(in: dirtyRect, context: context)
    }
}

final class ColumnTextView: NSTextView, NSTextViewDelegate, NSTextLayoutManagerDelegate {
    /// The column shown; in page mode, the column that holds the task.
    private(set) var column: ColumnId
    private let store: BoardStore
    private var translator: EditTranslator
    /// Page mode (the inspector): this task's title as the first line, its
    /// subtasks below. `nil` for a board column.
    let pageTaskId: String?
    private var isPage: Bool { pageTaskId != nil }

    /// Last snapshot shown in this column, in paragraph order.
    private var rows: [TaskRow] = []
    /// UTF-16 offset of every paragraph start, including the virtual Backlog
    /// placeholder line when it is present.
    private var paragraphStarts: [Int] = [0]

    private var isApplyingSnapshot = false
    /// Task being typed in (TaskId — survives dispatches that recreate the
    /// section, e.g. Toggle with auto-move or an undo of a cross-column move)
    /// and the live title to commit as a debounced `Rename`.
    private var pendingRename: (taskId: String, title: String)?
    private var renameTimer: Timer?
    /// Task edited locally between `shouldChangeTextIn` and `textDidChange`
    /// (TaskId, same owner rule as `pendingRename`).
    private var lastLocalTaskID: String?

    /// Page mode: Esc goes back to the board.
    var onEscape: (() -> Void)?

    override func cancelOperation(_ sender: Any?) {
        if isPage { onEscape?() }
    }

    /// Page mode: ↓ on the last line leaves the list for the text below.
    var onMoveDownPastEnd: (() -> Void)?

    override func moveDown(_ sender: Any?) {
        let before = selectedRange()
        super.moveDown(sender)
        let length = (string as NSString).length
        if isPage, before.length == 0, selectedRange().location == length,
           before.location == length
        {
            onMoveDownPastEnd?()
        }
    }

    /// Where a task stood in the columns it has left, by its neighbours, so
    /// that sending it back puts it where it was (owner 2026-12-12).
    private static var leftPlaces: [String: [ColumnId: (previous: String?, next: String?)]] = [:]

    /// Animates a move made by the keys; set by the board.
    var onSlide: ((String, () -> Void) -> Void)?

    private func slide(_ taskId: String, _ change: () -> Void) {
        if let onSlide { onSlide(taskId, change) } else { change() }
    }

    /// Moves the whole task under the caret to `target`: back to its old
    /// place there if it has one, else to the end.
    private func performTransfer(to target: ColumnId, taskId: String) {
        let rootOf = { (list: [TaskRow]) in list.filter { $0.depth == 0 } }
        let here = rootOf(rows)
        guard let index = rows.firstIndex(where: { $0.taskId == taskId }),
              let root = rows[...index].last(where: { $0.depth == 0 }),
              let place = here.firstIndex(where: { $0.taskId == root.taskId })
        else { return }
        Self.leftPlaces[root.taskId, default: [:]][column] = (
            place > 0 ? here[place - 1].taskId : nil,
            place + 1 < here.count ? here[place + 1].taskId : nil
        )

        let there = rootOf(store.visibleSnapshot(target))
        var before: String?
        if let left = Self.leftPlaces[root.taskId]?[target] {
            if let next = there.first(where: { $0.taskId == left.next }) {
                before = next.id
            } else if let previous = there.firstIndex(where: { $0.taskId == left.previous }) {
                before = previous + 1 < there.count ? there[previous + 1].id : nil
            }
        }
        slide(root.taskId) {
            do {
                try store.dispatch([.place(ids: [root.id], to: target, before: before)])
            } catch {
                NSSound.beep()
                store.reloadAll()
                return
            }
            boardView?.focusTask(taskId: taskId, in: target)
        }
    }

    // MARK: - ⌘ hover and press

    /// With ⌘ held, the task under the mouse shows what a click will open
    /// (owner 2026-12-12): a soft fill on hover, a stronger one pressed.
    private(set) var commandHover: (row: Int, pressed: Bool)? {
        didSet {
            if oldValue?.row != commandHover?.row || oldValue?.pressed != commandHover?.pressed {
                showCommandHover()
            }
        }
    }
    private var flagsMonitor: Any?

    /// The task's area: its text and pictures, inside the column's margins.
    func rowArea(_ index: Int) -> NSRect? {
        let paragraph = index + firstRowParagraph
        guard rows.indices.contains(index), paragraph < paragraphStarts.count,
              let manager = textLayoutManager, let content = manager.textContentManager,
              let location = content.location(content.documentRange.location, offsetBy: paragraphStarts[paragraph]),
              let fragment = manager.textLayoutFragment(for: location)
        else { return nil }
        let textHeight = fragment.textLineFragments.reduce(0) { $0 + $1.typographicBounds.height }
        let left = Layout.listPadX + CGFloat(rows[index].depth) * Layout.nestingStep
        return NSRect(
            x: left,
            y: textContainerOrigin.y + fragment.layoutFragmentFrame.minY - 8,
            width: bounds.width - Layout.listPadX - left,
            height: textHeight + TaskImages.blockHeight(rows[index].images) + 16
        )
    }

    private func row(at point: NSPoint) -> Int? {
        rows.indices.first { rowArea($0)?.contains(point) == true }
    }

    func updateCommandHover(command: Bool, at point: NSPoint) {
        guard !isPage, command, visibleRect.contains(point), let index = row(at: point) else {
            commandHover = nil
            return
        }
        commandHover = (index, false)
    }

    private func updateCommandHover(flags: NSEvent.ModifierFlags) {
        guard let window else { return }
        updateCommandHover(
            command: flags.contains(.command) && window.isKeyWindow,
            at: convert(window.mouseLocationOutsideOfEventStream, from: nil)
        )
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.filter { $0.userInfo?["command"] != nil }.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(
            rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
            owner: self, userInfo: ["command": true]
        ))
    }

    override func mouseMoved(with event: NSEvent) {
        super.mouseMoved(with: event)
        updateCommandHover(flags: event.modifierFlags)
    }

    override func mouseExited(with event: NSEvent) {
        super.mouseExited(with: event)
        commandHover = nil
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if let flagsMonitor {
            NSEvent.removeMonitor(flagsMonitor)
            self.flagsMonitor = nil
        }
        guard window != nil, !isPage else { return }
        flagsMonitor = NSEvent.addLocalMonitorForEvents(matching: .flagsChanged) { [weak self] event in
            MainActor.assumeIsolated { self?.updateCommandHover(flags: event.modifierFlags) }
            return event
        }
    }

    /// ⌘ pressed on a task: it stays pressed while the button is held, and
    /// opens on a release inside it.
    private func pressToOpen(_ index: Int) {
        commandHover = (index, true)
        displayIfNeeded()
        while let next = window?.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]) {
            let inside = rowArea(index)?.contains(convert(next.locationInWindow, from: nil)) == true
            if next.type == .leftMouseUp {
                commandHover = inside ? (index, false) : nil
                if inside, rows.indices.contains(index) { onTaskTap?(rows[index].id) }
                return
            }
            commandHover = (index, inside)
            displayIfNeeded()
        }
    }

    /// A view of its own under the text: what the text view draws itself is
    /// clipped to its text container, which cut the fill's sides.
    private lazy var highlight = RowHighlight()

    private func showCommandHover() {
        guard let hover = commandHover, let area = rowArea(hover.row) else {
            highlight.removeFromSuperview()
            return
        }
        highlight.frame = area
        highlight.pressed = hover.pressed
        if highlight.superview !== self {
            addSubview(highlight, positioned: .below, relativeTo: nil)
        }
    }

    /// A task was pulled by its checkbox or pictures: the board takes over.
    var onDragTask: ((String, NSEvent) -> Void)?

    /// A top-level task with its subtasks, as one piece of the column.
    struct Block {
        let taskId: String
        let rowId: String
        /// In the editor's coordinates; neighbours touch.
        var frame: NSRect
    }

    /// Where the first block starts (under the Backlog's placeholder line).
    var blocksTop: CGFloat {
        textContainerOrigin.y - Layout.rowSpacing / 2
            + (showsPlaceholder ? Typography.taskLineHeight + Layout.rowSpacing : 0)
    }

    func blocks() -> [Block] {
        guard let manager = textLayoutManager, let content = manager.textContentManager else { return [] }
        manager.ensureLayout(for: manager.documentRange)
        var result: [Block] = []
        for (index, row) in rows.enumerated() {
            let paragraph = index + firstRowParagraph
            guard paragraph < paragraphStarts.count,
                  let location = content.location(
                      content.documentRange.location, offsetBy: paragraphStarts[paragraph]
                  ),
                  let fragment = manager.textLayoutFragment(for: location)
            else { continue }
            let textHeight = fragment.textLineFragments.reduce(0) { $0 + $1.typographicBounds.height }
            let top = textContainerOrigin.y + fragment.layoutFragmentFrame.minY - Layout.rowSpacing / 2
            let bottom = top + textHeight + TaskImages.blockHeight(row.images) + Layout.rowSpacing
            if row.depth == 0 || result.isEmpty {
                result.append(Block(
                    taskId: row.taskId, rowId: row.id,
                    frame: NSRect(x: 0, y: top, width: bounds.width, height: bottom - top)
                ))
            } else {
                result[result.count - 1].frame.size.height = bottom - result[result.count - 1].frame.minY
            }
        }
        return result
    }

    /// The task owning the row at `index`.
    private func rootTaskId(at index: Int) -> String {
        rows[...index].last { $0.depth == 0 }?.taskId ?? rows[index].taskId
    }

    /// Waits to see whether the press at `event` becomes a drag; consumes
    /// the events up to then.
    private func startsDrag(_ event: NSEvent) -> Bool {
        while let next = window?.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]) {
            if next.type == .leftMouseUp { return false }
            if hypot(
                next.locationInWindow.x - event.locationInWindow.x,
                next.locationInWindow.y - event.locationInWindow.y
            ) > 4 { return true }
        }
        return false
    }

    /// The row whose pictures are at `point`.
    private func pictureRow(at point: NSPoint) -> Int? {
        guard let paragraph = paragraphIndex(at: point), paragraph >= firstRowParagraph,
              paragraph - firstRowParagraph < rows.count,
              !rows[paragraph - firstRowParagraph].images.isEmpty,
              let manager = textLayoutManager,
              let fragment = manager.textLayoutFragment(for: NSPoint(
                  x: point.x - textContainerOrigin.x, y: point.y - textContainerOrigin.y
              ))
        else { return nil }
        let index = paragraph - firstRowParagraph
        let textHeight = fragment.textLineFragments.reduce(0) { $0 + $1.typographicBounds.height }
        let top = textContainerOrigin.y + fragment.layoutFragmentFrame.minY + textHeight
        let left = textContainerOrigin.x + textLead + CGFloat(rows[index].depth) * Layout.nestingStep
        let area = NSRect(x: left, y: top, width: 160, height: TaskImages.blockHeight(rows[index].images))
        return area.contains(point) ? index : nil
    }

    /// Tap on a task row — opens the inspector.
    var onTaskTap: ((String) -> Void)?

    // Leading edges inside the text container. The container inset supplies
    // the list/row padding; these are relative to the container origin:
    // checkbox x = 8 + 24·depth, task text x = 32 + 24·depth.
    // The pane's subtasks sit as in the Sketch sidebar: checkbox flush with
    // the title and the header, text at 24.
    private var checkboxLead: CGFloat { isPage ? 0 : 8 }
    private var textLead: CGFloat { isPage ? 24 : 32 }

    /// The column's one UI rule besides title and icon (see `ColumnPresentation`).
    private var showsPlaceholder: Bool {
        !isPage && column.presentation.showsPlaceholder
    }

    /// Paragraph index of the first task row: 1 in the Backlog, where the
    /// virtual placeholder is the empty paragraph 0; 0 elsewhere.
    private var firstRowParagraph: Int { showsPlaceholder ? 1 : 0 }

    init(column: ColumnId, store: BoardStore, pageTaskId: String? = nil) {
        self.column = column
        self.store = store
        self.pageTaskId = pageTaskId
        self.translator = EditTranslator(column: column)

        // TextKit 2 stack. `NSTextView(frame:textContainer:)` adopts the
        // container's `NSTextLayoutManager`, so the view stays TextKit 2.
        let contentStorage = NSTextContentStorage()
        let layoutManager = NSTextLayoutManager()
        let container = NSTextContainer(size: NSSize(width: 0, height: CGFloat.greatestFiniteMagnitude))
        contentStorage.addTextLayoutManager(layoutManager)
        layoutManager.textContainer = container

        super.init(frame: .zero, textContainer: container)

        configure()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    /// A page's title checkbox is its icon, above the title as in Notion.
    static let iconSize: CGFloat = 32
    private static let iconArea: CGFloat = 44

    /// The whole icon area sits above the text, none below it.
    override var textContainerOrigin: NSPoint {
        isPage ? NSPoint(x: 0, y: Self.iconArea) : super.textContainerOrigin
    }

    // MARK: - Configuration

    private func configure() {
        if isPage {
            // The host sets the height from the text; AppKit's own growing
            // never gives it back.
            isVerticallyResizable = false
            minSize = .zero
        }
        delegate = self
        textLayoutManager?.delegate = self
        isEditable = true
        isSelectable = true
        isRichText = false
        importsGraphics = false
        allowsUndo = false
        usesFindBar = false
        isAutomaticQuoteSubstitutionEnabled = false
        isAutomaticDashSubstitutionEnabled = false
        isAutomaticTextReplacementEnabled = false
        isAutomaticSpellingCorrectionEnabled = false
        isAutomaticTextCompletionEnabled = false
        isContinuousSpellCheckingEnabled = false
        isGrammarCheckingEnabled = false
        isAutomaticLinkDetectionEnabled = false
        isAutomaticDataDetectionEnabled = false
        drawsBackground = false
        insertionPointColor = Palette.textPrimary
        font = .systemFont(ofSize: Typography.taskSize)
        textColor = Palette.textPrimary
        // listPadY 8 + rowPadY 8 (Sketch: Scroll View 0,52 → Stack 2 12,0 →
        // Basic 6C325A2F y=8 → Stack 3 y=8 → текст): первая строка на 16 pt
        // ниже шапки. По горизонтали listPadX 12 + listInnerPadX 4.
        textContainerInset = isPage
            ? NSSize(width: 0, height: Self.iconArea / 2)
            : NSSize(width: Layout.listPadX + Layout.listInnerPadX,
                     height: Layout.listPadY + Layout.rowPadY)
        textContainer?.lineFragmentPadding = 0
        textContainer?.widthTracksTextView = true
        textContainer?.heightTracksTextView = false
        isVerticallyResizable = true
        isHorizontallyResizable = false
        autoresizingMask = [.width]
        typingAttributes = attributes(forDepth: 0)

        let overlay = DecorationOverlay(frame: bounds)
        overlay.owner = self
        overlay.autoresizingMask = [.width, .height]
        self.overlay = overlay
        addSubview(overlay)
    }

    // MARK: - TextKit 2 fragment factory

    /// All task paragraphs use the task font, so one centered fragment class
    /// serves the whole column.
    nonisolated func textLayoutManager(
        _ textLayoutManager: NSTextLayoutManager,
        textLayoutFragmentFor location: any NSTextLocation,
        in textElement: NSTextElement
    ) -> NSTextLayoutFragment {
        CenteredTextLayoutFragment(textElement: textElement, range: textElement.elementRange)
    }

    // MARK: - Rows

    /// The rows this editor shows, fresh from the store. In page mode: the
    /// task and its descendants, depths counted from the task, its pictures
    /// left out (the pane shows them below); empty when the task is gone.
    func fetchRows() -> [TaskRow] {
        guard let pageTaskId else { return store.snapshot(column) }
        for candidate in ColumnId.all {
            let all = store.snapshot(candidate)
            guard let start = all.firstIndex(where: { $0.taskId == pageTaskId }) else { continue }
            let depth = all[start].depth
            var page = [all[start]]
            for row in all[(start + 1)...] {
                if row.depth <= depth { break }
                page.append(row)
            }
            column = candidate
            translator = EditTranslator(scope: .task(rootId: page[0].id, column: candidate))
            page[0].images = []
            page[0].parent = nil
            for index in page.indices { page[index].depth -= depth }
            return page
        }
        return []
    }

    /// The indent level drawn: a page's direct subtasks sit flat under it.
    private func visualDepth(_ index: Int) -> Int {
        let depth = Int(rows[index].depth)
        return isPage ? max(0, depth - 1) : depth
    }

    private func isTitleRow(_ index: Int) -> Bool { isPage && index == 0 }

    private func lineHeight(_ index: Int) -> CGFloat {
        isTitleRow(index) ? Typography.detailTitleLineHeight : Typography.taskLineHeight
    }

    private func font(_ index: Int) -> NSFont {
        isTitleRow(index)
            ? .systemFont(ofSize: Typography.detailTitleSize)
            : .systemFont(ofSize: Typography.taskSize)
    }

    /// Room under a row: the common gap, its pictures, and under a page's
    /// title the «Подзадачи» header.
    private func spacingAfter(_ index: Int, in list: [TaskRow]) -> CGFloat {
        // Subtasks in the pane read as a list in prose (owner 2026-12-12);
        // the column keeps its own gap.
        (isPage && index > 0 ? 8 : Layout.rowSpacing)
            + TaskImages.blockHeight(list[index].images)
            + (isTitleRow(index) && list.count > 1 ? Self.subtasksHeaderHeight : 0)
    }

    private static let subtasksHeaderHeight: CGFloat = 54

    /// Attributes of the row's paragraph.
    private func rowAttributes(_ index: Int, in list: [TaskRow]) -> [NSAttributedString.Key: Any] {
        let depth = Int(list[index].depth)
        var attributes = attributes(
            forDepth: isPage ? max(0, depth - 1) : depth,
            spacingAfter: spacingAfter(index, in: list)
        )
        if isTitleRow(index), let style = attributes[.paragraphStyle] as? NSMutableParagraphStyle {
            style.firstLineHeadIndent = 0
            style.headIndent = 0
            style.minimumLineHeight = lineHeight(index)
            style.maximumLineHeight = lineHeight(index)
            attributes[.font] = font(index)
        }
        attributes[.yattTaskId] = list[index].taskId
        attributes[.yattDepth] = depth
        return attributes
    }

    // MARK: - Snapshot -> text

    /// Stacks being re-dealt after their order changed: the order they had,
    /// and when they started.
    private var shuffles: [String: (from: [String], start: CFTimeInterval)] = [:]
    private static let shuffleDuration: CFTimeInterval = 0.25

    private func noteShuffles(to newRows: [TaskRow]) {
        let old = Dictionary(rows.map { ($0.taskId, $0.images) }, uniquingKeysWith: { a, _ in a })
        for row in newRows where row.images.count > 1 {
            guard let before = old[row.taskId], before.count > 1, before != row.images else { continue }
            shuffles[row.taskId] = (before, CACurrentMediaTime())
        }
    }

    /// The running shuffle of a task's stack, forgotten once it has landed.
    private func shuffle(of taskId: String) -> (from: [String], progress: CGFloat)? {
        guard let running = shuffles[taskId] else { return nil }
        let progress = (CACurrentMediaTime() - running.start) / Self.shuffleDuration
        if progress >= 1 {
            shuffles[taskId] = nil
            return nil
        }
        return (running.from, CGFloat(progress))
    }

    /// Replace the editor content with the column's authoritative snapshot.
    /// The focused paragraph keeps its live text while a `Rename` is pending,
    /// so an echo from another command cannot erase typing in progress.
    func apply(rows newRows: [TaskRow], caret: Int? = nil, forceFullRebuild: Bool = false) {
        noteShuffles(to: newRows)
        guard !isApplyingSnapshot else { return }

        var effective = newRows
        if let pending = pendingRename,
           let index = newRows.firstIndex(where: { $0.taskId == pending.taskId }),
           let live = paragraphTitle(at: index + firstRowParagraph),
           live != pending.title
        {
            effective[index].title = live
        }

        let focus = currentFocus()
        let text = render(effective)
        let attributed = attributedText(effective)
        // Attributes carry the checkbox state, so compare the whole attributed
        // string: a `Toggle` keeps the text but must repaint the box.
        let unchanged = !forceFullRebuild && (textStorage?.isEqual(to: attributed) ?? false)

        isApplyingSnapshot = true
        if !unchanged {
            // Step A: edit only the changed paragraphs so TextKit 2 keeps
            // the layout of untouched rows; rebuild when the diff is too
            // coarse or impossible.
            applyDiffed(effective, fullText: attributed, forceFullRebuild: forceFullRebuild)
        }
        // Images change neither the text nor the paragraph attributes when
        // their count keeps the same reserved height (1 → 2), so TextKit would
        // not repaint: do it here.
        rows = effective
        // Rows drive the decorations: repaint them with the text, not on a
        // later pass (checkboxes appeared late after Return).
        overlay?.needsDisplay = true
        paragraphStarts = computeParagraphStarts(text)
        refreshHeight()
        // The echo of our own `Rename` has landed: nothing left to send.
        if let pending = pendingRename,
           let row = effective.first(where: { $0.taskId == pending.taskId }),
           row.title == pending.title
        {
            pendingRename = nil
            renameTimer?.invalidate()
            renameTimer = nil
        }
        isApplyingSnapshot = false

        if let caret {
            setCaret(caret)
        } else if let focus,
                  let index = rows.firstIndex(where: { $0.taskId == focus.taskId }),
                  index + firstRowParagraph < paragraphStarts.count
        {
            let titleLength = (rows[index].title as NSString).length
            setCaret(
                paragraphStarts[index + firstRowParagraph]
                    + min(focus.offset, titleLength)
            )
        } else {
            clampSelection()
        }
        // The caret may not move at all, so no selection change would refresh
        // its indent.
        syncTypingAttributes()

        needsDisplay = true
    }

    /// Apply a snapshot with point edits (`ColumnTextDiff`): each edit
    /// replaces its old range with the corresponding slice of the fully
    /// attributed new text, so paragraph attributes come out exactly as a
    /// full rebuild would produce them. All edits run inside one
    /// `beginEditing`/`endEditing` group, highest range first — the ranges
    /// are disjoint, so earlier (lower) offsets stay valid.
    private func applyDiffed(
        _ newRows: [TaskRow], fullText attributed: NSAttributedString,
        forceFullRebuild: Bool = false
    ) {
        guard let storage = textStorage else { return }
        let placeholderVisible = showsPlaceholder
        // Stress probes: `YATT_FULL_REBUILD` runs the whole harness on the
        // pre-step-A replacement path; the `forceFullRebuild` argument forces
        // one same-state application for the pixel comparison.
        #if DEBUG
            if forceFullRebuild
                || ProcessInfo.processInfo.environment["YATT_FULL_REBUILD"] != nil
            {
                storage.setAttributedString(attributed)
                return
            }
        #endif
        guard let edits = ColumnTextDiff.edits(
            old: rows,
            new: newRows,
            placeholderVisible: placeholderVisible
        ) else {
            storage.setAttributedString(attributed)
            return
        }

        // Defence in depth: the diff must be consistent with what is in the
        // storage right now; otherwise rebuild.
        if storage.string != render(rows) {
            storage.setAttributedString(attributed)
            return
        }

        storage.beginEditing()
        for edit in edits.sorted(by: { $0.range.location > $1.range.location }) {
            let replacement: NSAttributedString
            if edit.newRange.length == 0 {
                replacement = NSAttributedString()
            } else {
                replacement = attributed.attributedSubstring(from: edit.newRange)
            }
            storage.replaceCharacters(in: edit.range, with: replacement)
        }
        storage.endEditing()
    }

    func flushPendingRename() {
        guard !isApplyingSnapshot, !hasMarkedText() else { return }
        renameTimer?.invalidate()
        renameTimer = nil
        guard let pending = pendingRename else { return }
        pendingRename = nil

        // Owner rule (2026-12-12): the pending rename is stored by TaskId;
        // the SectionId for the command is resolved on the fresh snapshot.
        guard let row = fetchRows().first(where: { $0.taskId == pending.taskId })
        else { return }
        if row.title == pending.title { return }
        do {
            try store.dispatch([.rename(id: row.id, title: pending.title)])
        } catch {
            store.reloadAll()
        }
    }

    /// Commit the pending `Rename` from the next run-loop turn. Used when a
    /// local edit starts in another task: the current edit must reach AppKit
    /// first, so the text storage is not replaced mid-change.
    private func flushPendingRenameSoon() {
        guard !isApplyingSnapshot, !hasMarkedText() else { return }
        renameTimer?.invalidate()
        renameTimer = nil
        guard let pending = pendingRename else { return }
        pendingRename = nil

        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            // Resolve the TaskId on the fresh snapshot inside the dispatch
            // (owner rule 2026-12-12).
            guard let row = self.fetchRows()
                .first(where: { $0.taskId == pending.taskId })
            else { return }
            if row.title == pending.title { return }
            do {
                try self.store.dispatch([.rename(id: row.id, title: pending.title)])
            } catch {
                self.store.reloadAll()
            }
        }
    }

    private func render(_ rows: [TaskRow]) -> String {
        let joined = rows.map(\.title).joined(separator: "\n")
        guard showsPlaceholder else { return joined }
        // The virtual «Type new task…» line is always the first paragraph.
        return rows.isEmpty ? "" : "\n" + joined
    }

    private func attributedText(_ rows: [TaskRow]) -> NSAttributedString {
        let text = render(rows)
        let result = NSMutableAttributedString(string: text, attributes: attributes(forDepth: 0))
        let length = (text as NSString).length
        // Rows start after the placeholder's leading newline in the Backlog.
        var start = firstRowParagraph

        for (index, row) in rows.enumerated() {
            let titleLength = (row.title as NSString).length
            // Один зазор между всеми соседними строками (владелец
            // 2026-12-12: «между всеми 8»): карточка→карточка,
            // родитель→первая подзадача и подзадача→подзадача одинаковы.
            // A task with images keeps room for them under its text.
            let attributes = rowAttributes(index, in: rows)

            if titleLength > 0 {
                result.addAttributes(
                    attributes,
                    range: NSRange(location: start, length: titleLength)
                )
            } else if start < length {
                // Empty task: the paragraph's only character is its newline.
                result.addAttributes(
                    attributes,
                    range: NSRange(location: start, length: 1)
                )
            }
            start += titleLength + 1
        }
        return result
    }

    private func attributes(
        forDepth depth: Int,
        spacingAfter: CGFloat = Layout.rowSpacing
    ) -> [NSAttributedString.Key: Any] {
        let indent = CGFloat(depth) * Layout.nestingStep
        let paragraph = NSMutableParagraphStyle()
        paragraph.minimumLineHeight = Typography.taskLineHeight
        paragraph.maximumLineHeight = Typography.taskLineHeight
        paragraph.lineSpacing = 0
        paragraph.paragraphSpacing = spacingAfter
        paragraph.paragraphSpacingBefore = 0
        paragraph.headIndent = textLead + indent
        paragraph.firstLineHeadIndent = textLead + indent
        paragraph.tailIndent = -Layout.rowPadX
        paragraph.lineBreakMode = .byWordWrapping

        return [
            .font: NSFont.systemFont(ofSize: Typography.taskSize),
            .foregroundColor: Palette.textPrimary,
            .paragraphStyle: paragraph,
        ]
    }

    // MARK: - Layout

    func updateSize(width: CGFloat, viewportHeight: CGFloat) {
        let width = max(width, 1)
        if abs(frame.width - width) > 0.5 {
            frame.size.width = width
            // Wrapping depends on the width: cached row strides are invalid.
            strideCache.removeAll()
        }
        textContainer?.containerSize = NSSize(
            width: max(0, width - textContainerInset.width * 2),
            height: CGFloat.greatestFiniteMagnitude
        )
        refreshHeight(viewportHeight: viewportHeight)
    }

    private func refreshHeight(viewportHeight: CGFloat? = nil) {
        if isPage, let layoutManager = textLayoutManager {
            // A page is short and sits inside the pane's scroll view: lay it
            // out in full and take exactly its height.
            layoutManager.ensureLayout(for: layoutManager.documentRange)
            // Not `usageBoundsForTextContainer`: it only grows, so deleted
            // lines left a hole. Measure where the last line ends.
            var last: NSTextLayoutFragment?
            layoutManager.enumerateTextLayoutFragments(
                from: layoutManager.documentRange.endLocation, options: [.reverse, .ensuresLayout]
            ) { fragment in
                last = fragment
                return false
            }
            var bottom = last?.layoutFragmentFrame.maxY ?? 0
            // An empty last line has no fragment of its own; the previous
            // one already includes it as an extra line when the text ends in
            // a newline.
            if let last, string.hasSuffix("\n"),
               last.textLineFragments.last?.characterRange.length != 0
            {
                bottom += Layout.rowSpacing + Typography.taskLineHeight
            }
            let height = max(
                Typography.detailTitleLineHeight, ceil(bottom)
            ) + textContainerInset.height * 2
            if abs(frame.height - height) > 0.5 {
                frame.size.height = height
            }
            return
        }
        // TextKit 2 lays out only what the viewport needs (the scroll view
        // drives it); no full-document layout pass here — forcing one cost
        // ~100 ms at 500 rows (stress spike 2d). The document height comes
        // from the measured row strides plus an estimate for the rows
        // TextKit has not laid out yet; scrolling refines it.
        let viewport = max(
            viewportHeight ?? enclosingScrollView?.contentView.bounds.height ?? 0, 1
        )
        let proposed = max(
            viewport,
            ceil(documentHeightEstimate() + textContainerInset.height * 2)
        )
        if abs(frame.height - proposed) > 0.5 {
            frame.size.height = proposed
        }
    }

    /// Real row strides (row top → next row top) recorded from the fragments
    /// TextKit laid out for the viewport; keyed by task id + depth (indent
    /// changes wrapping; the TaskId survives moves and their undo — the cache
    /// follows the task, not its section). Cleared on width change.
    private var strideCache: [String: CGFloat] = [:]

    private func strideKey(for row: TaskRow) -> String {
        "\(row.taskId):\(row.depth):\(row.images.isEmpty)"
    }

    /// Total document height without forcing layout: the sum of the measured
    /// strides, plus the average measured stride for the rows not laid out
    /// yet (a fresh column uses the minimum row stride). As scrolling lays
    /// out more fragments, `recordStrides` refines the estimate, so the
    /// scrollbar thumb approaches its exact size.
    private func documentHeightEstimate() -> CGFloat {
        var total: CGFloat = 0
        var measuredTotal: CGFloat = 0
        var measuredCount = 0
        for row in rows {
            if let stride = strideCache[strideKey(for: row)] {
                measuredTotal += stride
                measuredCount += 1
                total += stride
            }
        }
        let average = measuredCount > 0
            ? measuredTotal / CGFloat(measuredCount)
            : Layout.rowSpacing + Typography.taskLineHeight
        total += average * CGFloat(rows.count - measuredCount)
        return total
    }

    /// Record the real strides of whatever fragments TextKit has laid out.
    /// Called from `draw`: only on-screen fragments are enumerated and
    /// nothing is laid out on their behalf.
    private func recordStrides() {
        guard let layoutManager = textLayoutManager, !rows.isEmpty else { return }
        var previousMinY: CGFloat?
        var previousRow: TaskRow?
        var lastFragment: NSTextLayoutFragment?
        _ = layoutManager.enumerateTextLayoutFragments(
            from: layoutManager.documentRange.location, options: []
        ) { fragment in
            defer { lastFragment = fragment }
            let minY = fragment.layoutFragmentFrame.minY
            guard let paragraph = self.paragraphIndex(for: fragment.rangeInElement.location),
                  paragraph >= self.firstRowParagraph
            else { return true }
            let row = self.rows[paragraph - self.firstRowParagraph]
            if let previousMinY, let previousRow {
                self.strideCache[self.strideKey(for: previousRow)] = minY - previousMinY
            }
            previousMinY = minY
            previousRow = row
            return true
        }
        // The last laid-out fragment has no next fragment to measure against:
        // stride = its own box height + the row gap.
        if let previousRow,
           let box = lastFragment?.layoutFragmentFrame.height,
           strideCache[strideKey(for: previousRow)] == nil
        {
            strideCache[strideKey(for: previousRow)] = box + Layout.rowSpacing
        }
    }

    private func computeParagraphStarts(_ text: String) -> [Int] {
        let ns = text as NSString
        var starts = [0]
        var search = 0
        while search < ns.length {
            let found = ns.range(
                of: "\n",
                options: [],
                range: NSRange(location: search, length: ns.length - search)
            )
            if found.location == NSNotFound { break }
            starts.append(found.location + 1)
            search = found.location + 1
        }
        return starts
    }

    private func paragraphIndex(atOffset offset: Int) -> Int {
        guard !paragraphStarts.isEmpty else { return 0 }
        var low = 0
        var high = paragraphStarts.count - 1
        while low < high {
            let mid = (low + high + 1) / 2
            if paragraphStarts[mid] <= offset {
                low = mid
            } else {
                high = mid - 1
            }
        }
        return low
    }

    private func paragraphIndex(at point: NSPoint) -> Int? {
        let containerPoint = NSPoint(
            x: point.x - textContainerOrigin.x,
            y: point.y - textContainerOrigin.y
        )
        guard let layoutManager = textLayoutManager,
              let fragment = layoutManager.textLayoutFragment(for: containerPoint)
        else { return nil }
        return paragraphIndex(for: fragment.rangeInElement.location)
    }

    /// Paragraph index containing a text location (used by the layout fragment).
    func paragraphIndex(for location: NSTextLocation) -> Int? {
        guard let manager = textLayoutManager?.textContentManager else { return nil }
        let offset = manager.offset(from: manager.documentRange.location, to: location)
        return paragraphIndex(atOffset: offset)
    }

    private func paragraphTitle(at index: Int) -> String? {
        guard index >= 0, index < paragraphStarts.count else { return nil }
        let ns = string as NSString
        let start = paragraphStarts[index]
        let end = index + 1 < paragraphStarts.count
            ? paragraphStarts[index + 1] - 1
            : ns.length
        guard end >= start else { return "" }
        return ns.substring(with: NSRange(location: start, length: end - start))
    }

    /// The rows as they are in the text view right now: snapshot metadata plus
    /// the live paragraph titles. Structural changes always come back from a
    /// snapshot; only titles can differ locally.
    private func liveRows() -> [TaskRow] {
        let count = paragraphStarts.count
        guard count == rows.count + firstRowParagraph else {
            // Stale structure (a rebuild is about to arrive): use the snapshot.
            return rows
        }
        return rows.enumerated().map { index, row in
            var row = row
            row.title = paragraphTitle(at: index + firstRowParagraph) ?? row.title
            return row
        }
    }

    // MARK: - Edit translation

    func textView(
        _ textView: NSTextView,
        shouldChangeTextIn affectedCharRange: NSRange,
        replacementString: String?
    ) -> Bool {
        guard !isApplyingSnapshot else { return false }

        let replacement = replacementString ?? ""
        if hasMarkedText() {
            // Let the input method compose in the paragraph; the committed
            // text arrives through `textDidChange`.
            return true
        }

        let edit = Edit(range: affectedCharRange, replacement: replacement)
        let caret = affectedCharRange.location + replacement.utf16.count
        switch translator.translate(rows: liveRows(), edit: edit, caret: caret) {
        case let .allowLocal(taskId):
            if pendingRename?.taskId != taskId {
                flushPendingRenameSoon()
            }
            lastLocalTaskID = taskId
            return true

        case let .dispatch(commands, caretAfter, expectedText):
            let pending = pendingRename
            pendingRename = nil
            renameTimer?.invalidate()
            renameTimer = nil
            DispatchQueue.main.async { [weak self] in
                self?.perform(
                    commands: commands,
                    caretAfter: caretAfter,
                    expectedText: expectedText,
                    pendingRename: pending
                )
            }
            return false
        }
    }

    func textDidChange(_ notification: Notification) {
        guard !isApplyingSnapshot else { return }
        // Typing on a line that is not a task yet must show its checkbox
        // now, not when the debounced create lands.
        overlay?.needsDisplay = true
        paragraphStarts = computeParagraphStarts(string)
        refreshHeight()
        guard !hasMarkedText() else { return }

        guard let taskId = lastLocalTaskID,
              let index = rows.firstIndex(where: { $0.taskId == taskId }),
              let title = paragraphTitle(at: index + firstRowParagraph)
        else { return }
        scheduleRename(taskId: taskId, title: title)
    }

    func textDidEndEditing(_ notification: Notification) {
        flushPendingRename()
    }

    private func scheduleRename(taskId: String, title: String) {
        pendingRename = (taskId, title)
        renameTimer?.invalidate()
        renameTimer = Timer.scheduledTimer(withTimeInterval: 0.3, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.flushPendingRename()
            }
        }
    }

    /// Runs a structural decision (possibly with the pending local `Rename`
    /// folded into the same batch so it is one undo step).
    private func perform(
        commands: [Command],
        caretAfter: Int,
        expectedText: String,
        pendingRename pending: (taskId: String, title: String)?
    ) {
        var all = commands
        if let pending {
            // Owner rule (2026-12-12): the pending rename is stored by
            // TaskId; resolve the fresh SectionId right before the dispatch.
            let row = fetchRows().first(where: { $0.taskId == pending.taskId })
            let skip = row.map { row in
                all.contains(where: { command in
                    if case let .rename(id, _) = command { return id == row.id }
                    return false
                })
            } ?? false
            if let row, !skip {
                all.insert(.rename(id: row.id, title: pending.title), at: 0)
            }
        }

        do {
            try store.dispatch(all)
        } catch {
            NSSound.beep()
            store.reloadAll()
            return
        }

        // The board redraws its columns inside `dispatch`; the pane hears of
        // it only later, so the caret below would be set in the old text
        // (one line behind: the hint sat on the wrong row, owner 2026-12-12).
        if isPage { apply(rows: fetchRows()) }

        #if DEBUG
        // `Toggle` is the one command whose text prediction the translator
        // cannot make: with `auto_move_done` on, Rust moves a toggled
        // top-level task out of this column, so the snapshot text legitimately
        // differs from the translator's unchanged text. Every other command
        // is checked.
        if !all.contains(where: { if case .toggle = $0 { return true }; return false }),
           string != expectedText
        {
            NSLog(
                "EditTranslator expectedText mismatch in %@: expected %@, got %@",
                String(describing: column),
                expectedText.debugDescription,
                string.debugDescription
            )
        }
        #endif

        setCaret(caretAfter)
    }

    // MARK: - Structural keys

    override func keyDown(with event: NSEvent) {
        if hasMarkedText() {
            super.keyDown(with: event)
            return
        }

        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        let key = Int(event.keyCode)
        let character = event.charactersIgnoringModifiers?.lowercased()

        if flags.contains(.command), character == "z" {
            performUndo(redo: flags.contains(.shift))
            return
        }
        // ⌘ with an arrow throws the task around the board (owner
        // 2026-12-12): up and down in its column, left and right between
        // columns.
        if !isPage, flags.contains(.command), flags.isDisjoint(with: [.shift, .option, .control]),
           (123...126).contains(key)
        {
            switch key {
            case 123, 124:
                let index = column.index + (key == 123 ? -1 : 1)
                if ColumnId.all.indices.contains(index) { performMove(to: ColumnId.all[index]) }
            default:
                performStep(down: key == 125)
            }
            return
        }
        if key == 48 {
            performIndent(outdent: flags.contains(.shift))
            return
        }
        super.keyDown(with: event)
    }

    /// The task under the caret, with its subtasks, swaps places with its
    /// neighbour; the caret stays where it was in the text.
    private func performStep(down: Bool) {
        flushPendingRename()
        let caret = selectedRange().location
        let paragraph = paragraphIndex(atOffset: caret)
        let index = paragraph - firstRowParagraph
        guard rows.indices.contains(index) else { return }
        let within = caret - paragraphStarts[paragraph]
        let taskId = rows[index].taskId
        let roots = rows.filter { $0.depth == 0 }
        guard let root = rows[...index].lastIndex(where: { $0.depth == 0 }),
              let place = roots.firstIndex(where: { $0.taskId == rows[root].taskId }),
              down ? place + 1 < roots.count : place > 0
        else { return }
        let before: String? = down
            ? (place + 2 < roots.count ? roots[place + 2].id : nil)
            : roots[place - 1].id
        slide(roots[place].taskId) {
            do {
                try store.dispatch([.place(ids: [roots[place].id], to: column, before: before)])
            } catch {
                NSSound.beep()
                store.reloadAll()
            }
            apply(rows: fetchRows())
        }
        guard let row = rows.firstIndex(where: { $0.taskId == taskId }) else { return }
        setSelectedRange(NSRange(location: paragraphStarts[row + firstRowParagraph] + within, length: 0))
        scrollRangeToVisible(selectedRange())
    }

    private func performIndent(outdent: Bool) {
        flushPendingRename()
        let selection = selectedRange()
        let decision = translator.indent(
            rows: liveRows(),
            selection: selection,
            outdent: outdent
        )
        run(decision)
    }

    private func performToggleDone() {
        flushPendingRename()
        let decision = translator.toggleDone(rows: liveRows(), selection: selectedRange())
        run(decision)
    }

    private func run(_ decision: Decision) {
        guard case let .dispatch(commands, caretAfter, expectedText) = decision else { return }
        perform(
            commands: commands,
            caretAfter: caretAfter,
            expectedText: expectedText,
            pendingRename: nil
        )
    }

    /// Undo/redo in the shared Rust stack. Public within the app target:
    /// `BoardView.performUndo(redo:)` routes the app-wide menu path here when
    /// this editor holds the focus.
    func performUndo(redo: Bool) {
        flushPendingRename()
        if isPage {
            do {
                try store.dispatch([redo ? .redo : .undo])
            } catch {
                NSSound.beep()
                store.reloadAll()
            }
            return
        }
        // Owner rule (2026-12-12): references are TaskId-based. An undone
        // cross-column move recreates the section with a fresh SectionId, so
        // the row the undo brought back is matched by TaskId.
        let focus = currentFocus()
        let before = store.snapshot(column)
        do {
            try store.dispatch([redo ? .redo : .undo])
        } catch {
            NSSound.beep()
            store.reloadAll()
            return
        }
        let after = store.snapshot(column)
        // 1. The undo restored a task that was not in the column before:
        // focus it (its TaskId survived the move and the undo).
        let restored = after.first { row in
            !before.contains { $0.taskId == row.taskId }
        }
        // 2. The undo moved the focused task out of this column (⌘Z of a
        // cross-column move pressed in the target column): follow it by
        // TaskId to wherever it landed — owner фаза 3b, «⌘Z возвращает
        // задачу и фокус».
        let vanished = focus != nil
            && !after.contains { $0.taskId == focus?.taskId }
        // 3. The task under the caret survived the undo: keep the caret (and
        // its offset) inside that same task.
        // 4. Positional fallback (fresh SectionId, used within this command).
        if let restored {
            focusTask(taskId: restored.taskId)
        } else if let focus, vanished,
                  let target = boardView?.columnContaining(taskId: focus.taskId)
        {
            boardView?.focusTask(taskId: focus.taskId, in: target)
        } else if let focus,
                  after.contains(where: { $0.taskId == focus.taskId })
        {
            focusTask(taskId: focus.taskId, offset: focus.offset)
        } else if let changed = changedRow(before: before, after: after) {
            focusRow(changed)
        } else {
            clampSelection()
        }
    }

    private func changedRow(before: [TaskRow], after: [TaskRow]) -> String? {
        let common = min(before.count, after.count)
        for index in 0..<common where before[index] != after[index] {
            return after[index].id
        }
        if after.count > before.count, common < after.count {
            return after[common].id
        }
        if before.count > after.count {
            return common < after.count ? after[common].id : after.last?.id
        }
        return nil
    }

    private func focusRow(_ id: String) {
        guard let index = rows.firstIndex(where: { $0.id == id }),
              index + firstRowParagraph < paragraphStarts.count
        else { return }
        setCaret(paragraphStarts[index + firstRowParagraph])
    }

    /// Focus a task by `TaskId` (owner rule 2026-12-12): the section may have
    /// been recreated by an undone move, the TaskId survives.
    private func focusTask(taskId: String, offset: Int = 0) {
        guard let index = rows.firstIndex(where: { $0.taskId == taskId }),
              index + firstRowParagraph < paragraphStarts.count
        else { return }
        let titleLength = (rows[index].title as NSString).length
        setCaret(
            paragraphStarts[index + firstRowParagraph] + min(offset, titleLength)
        )
    }

    /// The hosting `BoardView` up the responder chain (`nil` in unit tests
    /// with a standalone editor). Coordinates cross-column focus.
    private var boardView: BoardView? {
        var view: NSView? = superview
        while let current = view {
            if let board = current as? BoardView { return board }
            view = current.superview
        }
        return nil
    }

    // MARK: - Task menu (фаза 3b)

    /// The task(s) the current selection touches (shared touching rule with
    /// the translator's `toggleDone`); empty when the caret is on the
    /// Backlog placeholder line.
    private var touchedRows: [TaskRow] {
        let ids = translator.touchedTaskIds(rows: liveRows(), selection: selectedRange())
        return ids.compactMap { id in rows.first { $0.id == id } }
    }

    @objc func menuToggleDone(_ sender: NSMenuItem?) {
        performToggleDone()
    }

    @objc func menuIndentRight(_ sender: NSMenuItem?) {
        performIndent(outdent: false)
    }

    @objc func menuIndentLeft(_ sender: NSMenuItem?) {
        performIndent(outdent: true)
    }

    @objc func menuMoveTo(_ sender: NSMenuItem) {
        guard let target = sender.representedObject as? ColumnId else { return }
        performMove(to: target)
    }

    /// Tag 0 = previous column (⌘⌥←), tag 1 = next (⌘⌥→). Out-of-range moves
    /// are impossible: the item is disabled at the board edges.
    @objc func menuMoveToNeighbor(_ sender: NSMenuItem) {
        let offset = sender.tag == 0 ? -1 : 1
        let index = column.index + offset
        guard ColumnId.all.indices.contains(index) else { return }
        performMove(to: ColumnId.all[index])
    }

    /// «Добавить картинку…»: pick an image file for the task under the caret.
    @objc func menuAddImage(_ sender: NSMenuItem?) {
        guard let id = translator.touchedTaskIds(rows: liveRows(), selection: selectedRange()).first
        else { return }
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.image]
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        guard panel.runModal() == .OK else { return }
        addImages(paths: panel.urls.map(\.path), to: id)
    }

    /// Imports the files into the task; the core refuses anything that is not
    /// an image, which beeps and leaves the task as it was.
    private func addImages(paths: [String], to id: String) {
        flushPendingRename()
        for path in paths {
            do {
                try store.dispatch([.addImage(id: id, path: path)])
            } catch {
                NSSound.beep()
            }
        }
    }

    /// ⌘V with an image (or image files) on the pasteboard adds it to the
    /// task under the caret; anything else pastes as text.
    override func paste(_ sender: Any?) {
        guard !hasMarkedText(),
              let id = translator.touchedTaskIds(rows: liveRows(), selection: selectedRange()).first,
              let files = TaskImages.pasteboardImageFiles(NSPasteboard.general)
        else {
            super.paste(sender)
            return
        }
        addImages(paths: files.paths, to: id)
        files.cleanup()
    }

    /// A text selection deletes like ⌫ over it; an empty selection deletes
    /// the task under the caret outright.
    @objc func menuDelete(_ sender: NSMenuItem?) {
        flushPendingRename()
        let selection = selectedRange()
        if selection.length == 0 {
            let ids = translator.touchedTaskIds(rows: liveRows(), selection: selection)
            guard !ids.isEmpty else { return }
            let firstIndex = rows.firstIndex { ids.contains($0.id) } ?? 0
            do {
                try store.dispatch([.delete(ids: ids)])
            } catch {
                NSSound.beep()
                store.reloadAll()
                return
            }
            // The caret goes to the end of the task above (or the start of
            // the one that took the deleted place), never onto an empty line
            // without a task (owner bug 2026-12-12).
            let target = firstIndex > 0 ? firstIndex - 1 : 0
            if target < rows.count, target + firstRowParagraph < paragraphStarts.count {
                let start = paragraphStarts[target + firstRowParagraph]
                let length = firstIndex > 0 ? (rows[target].title as NSString).length : 0
                setCaret(start + length)
            }
            return
        }
        let decision = translator.translate(
            rows: liveRows(),
            edit: Edit(range: selection, replacement: ""),
            caret: selection.location
        )
        run(decision)
    }

    /// «Переместить в» / neighbor move: one `Move` command, then the focus
    /// and the scroll go to the target column on the moved task (owner
    /// фаза 3b), matched by TaskId.
    private func performMove(to target: ColumnId) {
        flushPendingRename()
        guard let taskId = touchedRows.first?.taskId else { return }
        performTransfer(to: target, taskId: taskId)
    }

    /// Board coordination: focus this editor on a task by TaskId (the column
    /// view is already showing the fresh snapshot) and scroll it into view.
    func focusTaskFromBoard(taskId: String) {
        guard rows.contains(where: { $0.taskId == taskId }) else { return }
        window?.makeFirstResponder(self)
        focusTask(taskId: taskId)
        scrollRangeToVisible(selectedRange())
    }

    // MARK: - Menu validation

    override func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        let taskActions: Set<Selector> = [
            #selector(menuToggleDone(_:)),
            #selector(menuIndentRight(_:)),
            #selector(menuIndentLeft(_:)),
            #selector(menuMoveTo(_:)),
            #selector(menuMoveToNeighbor(_:)),
            #selector(menuAddImage(_:)),
            #selector(menuDelete(_:)),
        ]
        guard let action = menuItem.action, taskActions.contains(action) else {
            return super.validateMenuItem(menuItem)
        }
        // The task commands belong to the focused editor.
        guard window?.firstResponder === self else { return false }
        // Owner correction (2026-12-12): the indent items must not fire while
        // an input method composes marked text — the composition belongs to
        // the title, not to the structure.
        let isIndent = action == #selector(menuIndentRight(_:))
            || action == #selector(menuIndentLeft(_:))
        if isIndent, hasMarkedText() {
            return false
        }
        guard !touchedRows.isEmpty else { return false }
        // A page does not move its task across the board.
        if isPage, action == #selector(menuMoveTo(_:)) || action == #selector(menuMoveToNeighbor(_:)) {
            return false
        }

        switch action {
        case #selector(menuMoveTo(_:)):
            return (menuItem.representedObject as? ColumnId) != column
        case #selector(menuMoveToNeighbor(_:)):
            let index = column.index
            return menuItem.tag == 0 ? index > 0 : index < ColumnId.all.count - 1
        default:
            return true
        }
    }

    /// Phase 3b: the same task items on a right-click. The native text view
    /// first places the selection under the click, so the items validate
    /// against the clicked task. The settings checkbox stays in the main
    /// «Задача» menu only (owner correction, 2026-12-12).
    override func menu(for event: NSEvent) -> NSMenu? {
        let native = super.menu(for: event)
        guard event.type == .rightMouseDown else { return native }
        let menu = NSMenu()
        for item in TaskMenu.makeTaskItems(target: self) {
            menu.addItem(item)
        }
        return menu
    }

    // MARK: - Selection / caret

    private func currentFocus() -> (taskId: String, offset: Int)? {
        guard window?.firstResponder === self else { return nil }
        let selection = selectedRange()
        let paragraph = paragraphIndex(atOffset: selection.location)
        guard paragraph >= firstRowParagraph,
              paragraph - firstRowParagraph < rows.count
        else { return nil }
        let index = paragraph - firstRowParagraph
        return (rows[index].taskId, max(0, selection.location - paragraphStarts[paragraph]))
    }

    private func setCaret(_ offset: Int) {
        let length = (string as NSString).length
        let clamped = min(max(offset, 0), length)
        setSelectedRange(NSRange(location: clamped, length: 0))
        if window?.firstResponder === self {
            scrollRangeToVisible(selectedRange())
        }
    }

    /// Stress-probe shim: the same behavior as the private `setCaret`, so
    /// `--stress` can measure the app's post-dispatch caret path.
    #if DEBUG
    func setCaretForProbe(_ offset: Int) {
        setCaret(offset)
    }

    /// Stress-probe shim: mirrors the private `performUndo` (⌘Z path).
    func performUndoForProbe(redo: Bool) {
        performUndo(redo: redo)
    }

    /// Stress-probe shim: mirrors the private `focusTask` for the undo path.
    func focusTaskForProbe(_ taskId: String) {
        focusTask(taskId: taskId)
    }
    #endif

    private func clampSelection() {
        let length = (string as NSString).length
        let selection = selectedRange()
        if selection.location > length || selection.location + selection.length > length {
            setSelectedRange(
                NSRange(location: min(selection.location, length), length: 0)
            )
        }
    }

    // MARK: - Mouse

    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        if let row = checkboxRow(at: point) {
            if !isPage, let index = rows.firstIndex(where: { $0.id == row.id }), startsDrag(event) {
                onDragTask?(rootTaskId(at: index), event)
                return
            }
            flushPendingRename()
            do {
                try store.dispatch([.toggle(id: row.id)])
            } catch {
                NSSound.beep()
                store.reloadAll()
            }
            return
        }

        if !isPage, event.modifierFlags.contains(.command), event.clickCount == 1,
           let index = row(at: point)
        {
            pressToOpen(index)
            return
        }

        if !isPage, let index = pictureRow(at: point), startsDrag(event) {
            onDragTask?(rootTaskId(at: index), event)
            return
        }

        let hitParagraph = paragraphIndex(at: point) ?? -1
        let hitTask = hitParagraph >= firstRowParagraph
            && hitParagraph - firstRowParagraph < rows.count
        super.mouseDown(with: event)
        // The inspector opens on ⌘-click only (owner decision; phase 4d:
        // a double click is the native word selection — no column rebuild,
        // no scroll change, no inspector). A single click places the cursor,
        // a checkbox click toggles (above).
        if inspectorTapOpens(on: event, hitTask: hitTask) {
            onTaskTap?(rows[hitParagraph - firstRowParagraph].id)
        }
    }

    /// Pure tap decision (unit-tested): the inspector opens on ⌘-click on a
    /// task. A double click is the native word selection instead.
    func inspectorTapOpens(on event: NSEvent, hitTask: Bool) -> Bool {
        hitTask && event.modifierFlags.contains(.command)
    }

    private func checkboxRow(at point: NSPoint) -> TaskRow? {
        guard let layoutManager = textLayoutManager else { return nil }
        if isPage, !rows.isEmpty,
           checkboxRect(0, lineTop: textContainerOrigin.y, originX: textContainerOrigin.x).contains(point)
        {
            return rows[0]
        }
        let containerPoint = NSPoint(
            x: point.x - textContainerOrigin.x,
            y: point.y - textContainerOrigin.y
        )
        guard let fragment = layoutManager.textLayoutFragment(for: containerPoint),
              let paragraph = paragraphIndex(for: fragment.rangeInElement.location),
              paragraph >= firstRowParagraph
        else { return nil }
        let index = paragraph - firstRowParagraph

        let rect = checkboxRect(
            index, lineTop: textContainerOrigin.y + fragment.layoutFragmentFrame.minY,
            originX: textContainerOrigin.x
        )
        return rect.contains(point) ? rows[index] : nil
    }

    // MARK: - Decoration

    private func checkboxRect(_ index: Int, lineTop: CGFloat, originX: CGFloat) -> CGRect {
        if isTitleRow(index) {
            return CGRect(
                x: originX, y: lineTop - Self.iconArea + 2,
                width: Self.iconSize, height: Self.iconSize
            )
        }
        let size = Layout.checkboxSize
        let depth = CGFloat(visualDepth(index))
        return CGRect(
            x: originX + checkboxLead + depth * Layout.nestingStep
                - (size - Layout.checkboxSize) / 2,
            y: lineTop + (lineHeight(index) - size) / 2,
            width: size, height: size
        )
    }

    /// «Подзадачи» with its dashed rule on the same line (Sketch sidebar):
    /// 20 under the title, 32 above the first subtask, rule 8 after the word.
    private func drawSubtasksHeader(top: CGFloat, originX: CGFloat) {
        let label = NSAttributedString(
            string: "Подзадачи",
            attributes: [
                .font: NSFont.systemFont(ofSize: Typography.detailTaskSize),
                .foregroundColor: Palette.textSecondary,
            ]
        )
        label.draw(at: CGPoint(x: originX, y: top + 14))
        let path = NSBezierPath()
        let y = top + 23.5
        path.move(to: NSPoint(x: originX + ceil(label.size().width) + 8, y: y))
        path.line(to: NSPoint(x: bounds.width, y: y))
        path.lineWidth = 1
        path.lineCapStyle = .round
        path.setLineDash([4, 4], count: 2, phase: 0)
        Palette.divider.setStroke()
        path.stroke()
    }

    /// Draw the checkbox and the subtask tree line for one paragraph.
    /// `origin` is the paragraph's fragment origin in view coordinates.
    func drawTaskDecoration(
        paragraph index: Int, origin: CGPoint, textHeight: CGFloat = 0,
        in context: CGContext
    ) {
        let rowIndex = index - firstRowParagraph
        // A non-Backlog empty column has a single empty paragraph but no row.
        guard rowIndex < rows.count else { return }

        let isPlaceholder = rowIndex < 0
        let depth: CGFloat = isPlaceholder ? 0 : CGFloat(visualDepth(rowIndex))
        // The empty line under the caret shows the hint, and its checkbox
        // stays inactive like the placeholder's (owner 2026-12-12).
        let empty = !isPlaceholder
            && (paragraphTitle(at: index) ?? rows[rowIndex].title).isEmpty
        let hinted = empty && isCaretLine(index)
        // Any empty line keeps an inactive checkbox; the hint only under the
        // caret (owner 2026-12-12).
        let state: CheckboxState = isPlaceholder || empty
            ? .placeholder
            : (rows[rowIndex].done ? .checked : .unchecked)

        let rect = isPlaceholder
            ? CGRect(
                x: origin.x + checkboxLead,
                y: origin.y + (Typography.taskLineHeight - Layout.checkboxSize) / 2,
                width: Layout.checkboxSize, height: Layout.checkboxSize
            )
            : checkboxRect(rowIndex, lineTop: origin.y, originX: origin.x)
        if rowIndex >= 0, isTitleRow(rowIndex) {
            // The same checkbox, enlarged as a whole.
            let scale = rect.width / Layout.checkboxSize
            context.saveGState()
            context.translateBy(x: rect.minX, y: rect.minY)
            context.scaleBy(x: scale, y: scale)
            drawCheckbox(
                CGRect(x: 0, y: 0, width: Layout.checkboxSize, height: Layout.checkboxSize),
                state: state, in: context
            )
            context.restoreGState()
        } else {
            drawCheckbox(rect, state: state, in: context)
        }
        if rowIndex >= 0, isTitleRow(rowIndex), rows.count > 1 {
            drawSubtasksHeader(
                top: origin.y + max(textHeight, lineHeight(rowIndex)) + Layout.rowSpacing,
                originX: origin.x
            )
        }
        if depth > 0 {
            drawTreeLine(depth: depth, row: rowIndex, origin: origin, in: context)
        }
        if hinted {
            drawEmptyHint(
                x: origin.x + (isTitleRow(rowIndex) ? 0 : textLead + depth * Layout.nestingStep),
                lineTop: origin.y,
                font: font(rowIndex), lineHeight: lineHeight(rowIndex)
            )
        }
        if rowIndex >= 0, !rows[rowIndex].images.isEmpty {
            // Selected: the outer ring takes the selection colour and the
            // images shake like iOS edit mode (owner 2026-12-12).
            let selected = paragraphIsSelected(index)
            if selected { wantsWiggle = true }
            let dealing = shuffle(of: rows[rowIndex].taskId)
            // The same timer as the shake redraws the cards while they move.
            if dealing != nil { wantsWiggle = true }
            TaskImages.draw(
                paths: rows[rowIndex].images,
                at: CGPoint(
                    x: origin.x + textLead + depth * Layout.nestingStep,
                    y: origin.y + textHeight + Layout.imageGap
                ),
                background: selected ? selectionFill : Palette.windowBG,
                wiggle: selected ? CACurrentMediaTime() : nil,
                shuffle: dealing,
                in: context
            )
        }
    }

    /// The connector runs from just below the parent's first line to the
    /// child's line centre, then turns right and stops before the child
    /// checkbox (Sketch: Path AB20B530 — вертикаль 1 px с центром x=20 от
    /// края ряда; Path 2 334AE31F — скругление к чекбоксу подзадачи).
    private func drawTreeLine(
        depth: CGFloat,
        row index: Int,
        origin: CGPoint,
        in context: CGContext
    ) {
        let centerY = origin.y + Typography.taskLineHeight / 2
        // x от края ряда = treeLineXFromRow; край ряда левее контейнера на
        // listInnerPadX, каждый уровень вложенности сдвигает на nestingStep.
        let parentX = origin.x + Layout.treeLineXFromRow - Layout.listInnerPadX + checkboxLead - 8
            + (depth - 1) * Layout.nestingStep
        let endX = origin.x + checkboxLead + depth * Layout.nestingStep - 8
        // Path AB20B530: y=2.5 в Stack 2 (0,24) — 26.5 от верха текста
        // родителя, т.е. на 2.5 ниже низа первой строки.
        let treeLineTopOffset: CGFloat = 2.5
        // Same spacing rule as the attributed text: один зазор между всеми
        // строками (Layout.rowSpacing).
        let parentSpacing = Layout.rowSpacing
        let startY = parentFirstLineTop(of: index)
            .map { $0 + Typography.taskLineHeight + treeLineTopOffset }
            ?? (centerY - parentSpacing - Typography.taskLineHeight / 2
                + treeLineTopOffset)
        let radius: CGFloat = 4
        guard centerY - startY > radius else { return }

        var lineColor = Palette.treeLine
        effectiveAppearance.performAsCurrentDrawingAppearance {
            lineColor = Palette.opaqueTreeLine()
        }
        context.saveGState()
        context.setStrokeColor(lineColor.cgColor)
        context.setLineWidth(Layout.treeLineWidth)
        context.setLineCap(.round)
        context.move(to: CGPoint(x: parentX, y: startY))
        context.addLine(to: CGPoint(x: parentX, y: centerY - radius))
        context.addArc(
            tangent1End: CGPoint(x: parentX, y: centerY),
            tangent2End: CGPoint(x: endX, y: centerY),
            radius: radius
        )
        context.addLine(to: CGPoint(x: endX, y: centerY))
        context.strokePath()
        context.restoreGState()
    }

    /// Top of the first text line of the nearest preceding task one level up.
    private func parentFirstLineTop(of index: Int) -> CGFloat? {
        guard index < rows.count else { return nil }
        let depth = Int(rows[index].depth)
        guard depth > 0 else { return nil }

        var parent = index - 1
        while parent >= 0, Int(rows[parent].depth) >= depth {
            parent -= 1
        }
        let parentParagraph = parent + firstRowParagraph
        guard parent >= 0,
              parentParagraph < paragraphStarts.count,
              let content = textLayoutManager?.textContentManager,
              let location = content.location(
                  content.documentRange.location,
                  offsetBy: paragraphStarts[parentParagraph]
              ),
              let fragment = textLayoutManager?.textLayoutFragment(for: location)
        else { return nil }
        return textContainerOrigin.y + fragment.layoutFragmentFrame.minY
    }


    private func drawCheckbox(
        _ rect: CGRect,
        state: CheckboxState,
        in context: CGContext
    ) {
        let radius = Layout.checkboxRadius
        // Sketch: рамка 1.5 Inside (BB52AB61, DC7F33F1) — путь на 0.75 от
        // края, штрих 1.5 закрывает полосу 0…1.5 от края.
        let borderInset = Layout.checkboxBorderWidth / 2
        // Continuous corners on both the fill and the border (owner
        // 2026-12-12): the circular border over a continuous-looking box left
        // a fringe on the selection.
        let path = TaskImages.continuous(rect, radius).cgPath
        let border = TaskImages.continuous(
            rect.insetBy(dx: borderInset, dy: borderInset), radius - borderInset
        ).cgPath

        context.saveGState()
        switch state {
        case .unchecked:
            // The custom dynamic fill (owner exception 2026-12-12) must
            // resolve in this view's appearance, not a stale current one;
            // the cgColor conversion happens inside the block too.
            var offFill = CGColor(gray: 0, alpha: 0)
            effectiveAppearance.performAsCurrentDrawingAppearance {
                offFill = Palette.checkboxOffFill.cgColor
            }
            context.setFillColor(offFill)
            context.addPath(path)
            context.fillPath()
            context.setStrokeColor(Palette.checkboxOffBorder.cgColor)
        case .checked:
            context.setFillColor(Palette.checkboxOn.cgColor)
            context.addPath(path)
            context.fillPath()
            // Live Sketch (2026-12-11): one fill, no separate 5 % highlight.
            context.setStrokeColor(Palette.checkboxOn.cgColor)
        case .placeholder:
            context.setStrokeColor(Palette.checkboxInactiveBorder.cgColor)
        }
        context.setLineWidth(Layout.checkboxBorderWidth)
        context.addPath(border)
        context.strokePath()
        context.restoreGState()

        if state == .checked {
            drawCheckmark(in: rect, context: context)
        }
    }

    /// Sketch: глиф в поле 14×14 в (1,1) у 16×16 (7596990F). Теперь нативный
    /// SF Symbol `checkmark` (owner 2026-12-12: все иконки — SF Symbols),
    /// point size `Typography.checkmarkSymbolSize` (11 — чернила 9.5×9.4 как
    /// у прежнего PUA-рендера и в допуске 1 px @2x к Sketch), weight medium
    /// (решение владельца). Цвет — как в системном чекбоксе (белый в обеих
    /// темах); template-изображение красится рендер-цветом.
    private func drawCheckmark(in rect: CGRect, context: CGContext) {
        let configuration = NSImage.SymbolConfiguration(
            pointSize: Typography.checkmarkSymbolSize,
            weight: .medium
        ).applying(NSImage.SymbolConfiguration(paletteColors: [Palette.checkmark]))
        guard
            let image = NSImage(
                systemSymbolName: SymbolName.checkmark,
                accessibilityDescription: nil
            )?.withSymbolConfiguration(configuration)
        else { return }
        let size = image.size
        let field = rect.insetBy(dx: 1, dy: 1)
        let target = CGRect(
            x: field.midX - size.width / 2,
            y: field.midY - size.height / 2,
            width: size.width,
            height: size.height
        )
        let graphics = NSGraphicsContext(cgContext: context, flipped: true)
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = graphics
        image.draw(in: target)
        NSGraphicsContext.restoreGraphicsState()
    }

    // CUSTOM-VIEW: AppKit has no control for a per-task checkbox and subtask
    // tree line inside a text line, and `NSTextView` has no placeholder
    // string. Both are painted over the text container: decorations for the
    // visible paragraphs, then the Backlog placeholder label.
    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        overlay?.setNeedsDisplay(dirtyRect)
        // Scrolling laid out more fragments: refine the height estimate so
        // the scrollbar thumb approaches its exact size (no forced layout).
        recordStrides()
        refreshHeight()
    }

    /// Created in `configure()`; `nil` while `NSTextView.init` runs.
    private var overlay: DecorationOverlay?

    /// Keep the overlay the topmost subview: TextKit adds its own content and
    /// selection views lazily.
    override func didAddSubview(_ subview: NSView) {
        super.didAddSubview(subview)
        if let overlay, subview !== overlay, !(subview is DragStage), !(subview is RowHighlight), overlay.superview === self {
            addSubview(overlay, positioned: .above, relativeTo: nil)
        }
    }

    override func setNeedsDisplay(_ invalidRect: NSRect) {
        super.setNeedsDisplay(invalidRect)
        overlay?.setNeedsDisplay(invalidRect)
    }

    override var needsDisplay: Bool {
        didSet { if needsDisplay { overlay?.needsDisplay = true } }
    }

    override func becomeFirstResponder() -> Bool {
        let ok = super.becomeFirstResponder()
        overlay?.needsDisplay = true
        return ok
    }

    override func resignFirstResponder() -> Bool {
        let ok = super.resignFirstResponder()
        overlay?.needsDisplay = true
        return ok
    }

    /// Set while painting when a selected task has images; drives the timer.
    private var wantsWiggle = false
    private var wiggleTimer: Timer?

    private var selectionFill: NSColor {
        (selectedTextAttributes[.backgroundColor] as? NSColor) ?? .selectedTextBackgroundColor
    }

    private func paragraphIsSelected(_ paragraph: Int) -> Bool {
        guard paragraph < paragraphStarts.count else { return false }
        let start = paragraphStarts[paragraph]
        let end = paragraph + 1 < paragraphStarts.count ? paragraphStarts[paragraph + 1] : (string as NSString).length
        let range = NSRange(location: start, length: max(end - start, 1))
        return selectedRanges.contains { value in
            let r = value.rangeValue
            return r.length > 0 && NSIntersectionRange(r, range).length > 0
        }
    }

    private func updateWiggleTimer() {
        if wantsWiggle, wiggleTimer == nil {
            wiggleTimer = Timer.scheduledTimer(withTimeInterval: 1.0 / 60, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated { self?.overlay?.needsDisplay = true }
            }
        } else if !wantsWiggle {
            wiggleTimer?.invalidate()
            wiggleTimer = nil
        }
    }

    override func setSelectedRanges(
        _ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool
    ) {
        super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
        overlay?.needsDisplay = true
        syncTypingAttributes()
    }

    /// Typing into an empty task (a new subtask after Return) must use that
    /// task's indent: the default depth-0 typing attributes put the first
    /// letter on top of the checkbox until the snapshot echo re-rendered the
    /// line (owner bug 2026-12-12).
    private func syncTypingAttributes() {
        guard !isApplyingSnapshot, let range = selectedRanges.first?.rangeValue,
              range.length == 0
        else { return }
        let rowIndex = paragraphIndex(atOffset: range.location) - firstRowParagraph
        guard rowIndex >= 0, rowIndex < rows.count else {
            // A line without a task sits at the top level: keep no indent
            // from the task the caret just left (the caret drifted one step
            // right after the column's tasks were moved away).
            typingAttributes = attributes(forDepth: 0)
            return
        }
        let attributes = rowAttributes(rowIndex, in: rows)
        typingAttributes = attributes
    }

    fileprivate func paintDecorations(in dirtyRect: NSRect, context: CGContext) {
        wantsWiggle = false
        defer { updateWiggleTimer() }
        drawDecorations(in: dirtyRect, context: context)
        // TextKit 2 gives the last paragraph no layout fragment of its own
        // when it is empty (the text ends with "\n"): it is the extra line of
        // the previous fragment. An empty last TASK was therefore invisible
        // — no checkbox, no tree line (owner bug 2026-12-12, «рекурсивный
        // баг»). Draw that line from the extra line fragment: the row's own
        // decoration when it is a task, a plain checkbox under the caret
        // when it is not one yet.
        if !string.isEmpty, string.hasSuffix("\n"), let layoutManager = textLayoutManager {
            var last: NSTextLayoutFragment?
            layoutManager.enumerateTextLayoutFragments(
                from: layoutManager.documentRange.endLocation, options: [.reverse]
            ) { fragment in
                last = fragment
                return false
            }
            let length = (string as NSString).length
            let paragraph = paragraphIndex(atOffset: length)
            let alreadyDrawn = last.flatMap { paragraphIndex(for: $0.rangeInElement.location) } == paragraph
            if let last, !alreadyDrawn {
                let origin = textContainerOrigin
                // Below the previous paragraph's text lines and its spacing
                // after (the extra line itself ignores that spacing).
                let textLines = last.textLineFragments.filter { $0.characterRange.length > 0 }
                let textHeight = textLines.reduce(0) { $0 + $1.typographicBounds.height }
                let previousRow = paragraph - 1 - firstRowParagraph
                let spacing: CGFloat = previousRow >= 0 && previousRow < rows.count
                    ? spacingAfter(previousRow, in: rows)
                    : Layout.rowSpacing
                let lineTop = last.layoutFragmentFrame.minY + textHeight + spacing
                let rowIndex = paragraph - firstRowParagraph
                if rowIndex >= 0, rowIndex < rows.count {
                    drawTaskDecoration(
                        paragraph: paragraph,
                        origin: CGPoint(x: origin.x, y: origin.y + lineTop),
                        textHeight: Typography.taskLineHeight,
                        in: context
                    )
                } else if window?.firstResponder === self,
                          selectedRange().location == length, selectedRange().length == 0
                {
                    let rect = CGRect(
                        x: origin.x + checkboxLead,
                        y: origin.y + lineTop + (Typography.taskLineHeight - Layout.checkboxSize) / 2,
                        width: Layout.checkboxSize, height: Layout.checkboxSize
                    )
                    drawCheckbox(rect, state: .placeholder, in: context)
                    drawEmptyHint(x: origin.x + textLead, lineTop: origin.y + lineTop)
                }
            }
        }
        // An empty column has no layout fragment at all: the caret's line
        // still gets its checkbox while the column is focused.
        if string.isEmpty, !showsPlaceholder, window?.firstResponder === self {
            let origin = textContainerOrigin
            let rect = CGRect(
                x: origin.x + checkboxLead,
                y: origin.y + (Typography.taskLineHeight - Layout.checkboxSize) / 2,
                width: Layout.checkboxSize, height: Layout.checkboxSize
            )
            drawCheckbox(rect, state: .placeholder, in: context)
            drawEmptyHint(x: origin.x + textLead, lineTop: origin.y)
        }
        drawPlaceholder(context: context)
    }

    private func drawDecorations(in dirtyRect: NSRect, context: CGContext) {
        guard let layoutManager = textLayoutManager,
              let content = layoutManager.textContentManager
        else { return }

        // Viewport layout: the fragments the text view drew are laid out;
        // enumerate only those (no `.ensuresLayout`, no full-document pass).
        let origin = textContainerOrigin
        let relativeRect = dirtyRect.offsetBy(dx: -origin.x, dy: -origin.y)
        let probe = CGPoint(x: 0, y: max(0, relativeRect.minY) + 1)
        let start = layoutManager.textLayoutFragment(for: probe)?.rangeInElement.location
            ?? content.documentRange.location

        _ = layoutManager.enumerateTextLayoutFragments(from: start) { [weak self] fragment in
            guard let self else { return false }
            let frame = fragment.layoutFragmentFrame
            if frame.minY >= relativeRect.maxY { return false }
            if frame.maxY >= relativeRect.minY,
               let paragraph = self.paragraphIndex(for: fragment.rangeInElement.location),
               paragraph >= self.firstRowParagraph,
               paragraph - self.firstRowParagraph < self.rows.count
            {
                self.drawTaskDecoration(
                    paragraph: paragraph,
                    origin: CGPoint(x: origin.x, y: origin.y + frame.minY),
                    textHeight: fragment.textLineFragments.reduce(0) {
                        $0 + $1.typographicBounds.height
                    },
                    in: context
                )
            } else if frame.maxY >= relativeRect.minY,
                      let paragraph = self.paragraphIndex(for: fragment.rangeInElement.location),
                      paragraph >= self.firstRowParagraph,
                      paragraph - self.firstRowParagraph >= self.rows.count,
                      self.window?.firstResponder === self
            {
                // A line being typed that is not a task yet (the caret in an
                // empty column): show its checkbox right away.
                let rect = CGRect(
                    x: origin.x + self.checkboxLead,
                    y: origin.y + frame.minY + (Typography.taskLineHeight - Layout.checkboxSize) / 2,
                    width: Layout.checkboxSize, height: Layout.checkboxSize
                )
                self.drawCheckbox(rect, state: .unchecked, in: context)
            }
            return true
        }
    }

    private func isCaretLine(_ paragraph: Int) -> Bool {
        guard window?.firstResponder === self else { return false }
        let range = selectedRange()
        return range.length == 0 && paragraphIndex(atOffset: range.location) == paragraph
    }

    /// «Что будем делать» on a line with no text at all (owner 2026-12-12).
    private func drawEmptyHint(
        x: CGFloat, lineTop: CGFloat,
        font: NSFont = .systemFont(ofSize: Typography.taskSize),
        lineHeight: CGFloat = Typography.taskLineHeight
    ) {
        let baseline = lineTop + lineHeight / 2 + font.capHeight / 2
        NSAttributedString(
            string: Strings.emptyTaskHint,
            attributes: [.font: font, .foregroundColor: Palette.textPlaceholder]
        ).draw(at: CGPoint(x: x, y: baseline - font.ascender))
    }

    private func drawPlaceholder(context: CGContext) {
        guard showsPlaceholder else { return }

        let origin = textContainerOrigin
        let viewTop = origin.y + placeholderLineTop()
        let rect = CGRect(
            x: origin.x + checkboxLead,
            y: viewTop + (Typography.taskLineHeight - Layout.checkboxSize) / 2,
            width: Layout.checkboxSize,
            height: Layout.checkboxSize
        )
        drawCheckbox(rect, state: .placeholder, in: context)

        let font = NSFont.systemFont(ofSize: Typography.placeholderSize)
        let lineHeight = Typography.placeholderLineHeight
        let baseline = viewTop
            + (lineHeight - (font.ascender - font.descender)) / 2
            + font.ascender
        let label = NSAttributedString(
            string: Strings.placeholder,
            attributes: [
                .font: font,
                .foregroundColor: Palette.textPlaceholder,
            ]
        )
        label.draw(at: CGPoint(x: origin.x + textLead, y: baseline - font.ascender))
    }

    /// Top of the virtual Backlog line in text-container coordinates: the
    /// placeholder is the first paragraph, so the very top of the container.
    private func placeholderLineTop() -> CGFloat {
        0
    }
}


/// The fill under a task while ⌘ points at it.
private final class RowHighlight: NSView {
    var pressed = false {
        didSet { needsDisplay = true }
    }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.labelColor.withAlphaComponent(pressed ? 0.09 : 0.05).setFill()
        TaskImages.continuous(bounds, Layout.cardRadius).fill()
    }
}
