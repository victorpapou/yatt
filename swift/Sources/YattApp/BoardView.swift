import AppKit
import YattFFIBindings
import YattUI

/// The main split item's content: the window titlebar strip (search + avatar),
/// the app header («Мои задачи», play, pomodoro) and the four columns in one
/// horizontal scroll. This view draws its own `content_bg` across the whole
/// item; the native inspector floats over its trailing edge.
///
/// Layout rules (phase 1.5):
/// - header and titlebar row use `NSStackView` + Auto Layout;
/// - only the column frames are laid out manually (equal share, 300 pt
///   minimum, horizontal scroll below that);
/// - the top inset comes from the view's safe area, never from a literal;
/// - the trailing edge follows the safe area, so the columns stop at the
///   inspector while the background runs underneath it.
final class BoardView: NSView {
    private let store: BoardStore
    private let columnsScroll = NSScrollView()
    private let columnsContainer: ColumnsContainerView

    private let appTitle = designLabel(
        Strings.appTitle,
        size: Typography.appTitleSize,
        lineHeight: Typography.appTitleLineHeight,
        weight: Typography.appTitleWeight,
        color: Palette.textTitle
    )
    private let playButton = GlassButton(
        frame: .zero,
        glyphs: [
            .init(
                content: .symbol(SymbolName.playFill),
                size: Typography.toolbarPlayIconSize,
                color: Palette.headerGlyph,
                frame: CGRect(x: 11.5, y: 11.5, width: 13, height: 13)
            ),
        ],
        style: .flat(Palette.capsuleFill)
    )
    private let pomodoroButton = GlassButton(
        frame: .zero,
        glyphs: [
            .init(
                content: .text(SymbolName.tomato),
                size: Typography.pomodoroSize,
                color: Palette.textPrimary,
                frame: CGRect(x: 10, y: 5.5, width: 20, height: 25)
            ),
            .init(
                content: .symbol(SymbolName.chevronDown),
                size: Typography.chevronSize,
                color: Palette.headerGlyphMuted,
                frame: CGRect(x: 36, y: 13, width: 12, height: 10),
                weight: .semibold
            ),
        ],
        style: .flat(Palette.capsuleFill)
    )
    private let searchButton = GlassButton(
        frame: .zero,
        glyphs: [
            .init(
                content: .symbol(SymbolName.magnifyingglass),
                size: Typography.toolbarSearchIconSize,
                color: Palette.headerGlyph,
                frame: CGRect(x: 11.5, y: 11.5, width: 13, height: 13)
            ),
        ],
        style: .glass
    )
    private let avatarView = GlassButton(
        frame: .zero,
        glyphs: [
            .init(
                content: .image(BoardView.loadAvatarImage()),
                size: Layout.titlebarItemSize,
                color: Palette.textPrimary,
                // The mock (§3): the picture fills the 36 × 36 disc edge to
                // edge, opacity 0.9 (set after init).
                frame: CGRect(
                    x: 0,
                    y: 0,
                    width: Layout.titlebarItemSize,
                    height: Layout.titlebarItemSize
                )
            ),
        ],
        style: .glass
    )

    private let titlebarRow = NSStackView()
    private let headerRow = NSStackView()

    /// Tap on any task row — the host opens the inspector (phase-1 fixture).
    var onTaskTap: (() -> Void)? {
        didSet { columnsContainer.onTaskTap = onTaskTap }
    }
    var onSearch: (() -> Void)?
    var onAvatar: (() -> Void)?
    var onPlay: (() -> Void)?
    var onPomodoro: (() -> Void)?
    /// Tap on the pill's chevron — the durations popover (phase 4c/4d).
    var onPomodoroMenu: (() -> Void)?

    /// The pill the durations menu anchors to.
    var pomodoroAnchorView: NSView { pomodoroButton }

    /// Phase 4c: ▶/⏸ by the timer state — system SF Symbols and system
    /// colors until the owner draws the states (DESIGN-TODO: the «идёт» and
    /// «пауза» states are not in the mock yet).
    func updateTimerState(_ state: TimerState) {
        let running = state.isRunning
        let symbol = running ? SymbolName.pauseFill : SymbolName.playFill
        if currentPlaySymbol != symbol {
            currentPlaySymbol = symbol
            playButton.setGlyphs([
                .init(
                    content: .symbol(symbol),
                    size: Typography.toolbarPlayIconSize,
                    color: Palette.headerGlyph,
                    frame: CGRect(x: 11.5, y: 11.5, width: 13, height: 13)
                ),
            ])
        }
        // v1 tooltips: «Пауза» while running, «Секундомер» at idle
        // (the play button starts a stopwatch), «Продолжить» when paused.
        playButton.toolTip = running
            ? "Пауза"
            : (state.phase == .idle ? "Секундомер" : "Продолжить")

        // Phase 4d (owner 2026-12-12): while the pomodoro runs, its own
        // button is the cancel (stop), not the pause — the pause of the
        // running phase belongs to the ▶ button. The tomato keeps the
        // glyph frame and the tap region of the first glyph.
        if running && state.mode == .pomodoro {
            pomodoroButton.toolTip = "Стоп"
            pomodoroButton.setGlyphs([
                .init(
                    content: .symbol(SymbolName.stopFill),
                    size: Typography.toolbarPlayIconSize,
                    color: Palette.headerGlyph,
                    frame: CGRect(x: 10, y: 5.5, width: 20, height: 25)
                ),
                pomodoroChevronGlyph,
            ])
        } else {
            pomodoroButton.toolTip = running ? "Пауза" : "Помидор"
            pomodoroButton.setGlyphs([pomodoroTomatoGlyph, pomodoroChevronGlyph])
        }
    }

    /// The two glyph sets of the 🍅 pill (with and without the running
    /// stop state) so `setGlyphs` can diff them.
    private var pomodoroTomatoGlyph: GlassButton.Glyph {
        .init(
            content: .text(SymbolName.tomato),
            size: Typography.pomodoroSize,
            color: Palette.textPrimary,
            frame: CGRect(x: 10, y: 5.5, width: 20, height: 25)
        )
    }

    private var pomodoroChevronGlyph: GlassButton.Glyph {
        .init(
            content: .symbol(SymbolName.chevronDown),
            size: Typography.chevronSize,
            color: Palette.headerGlyphMuted,
            frame: CGRect(x: 36, y: 13, width: 12, height: 10),
            weight: .semibold
        )
    }

    private var currentPlaySymbol: String = SymbolName.playFill

    override init(frame frameRect: NSRect) {
        fatalError("use init(store:)")
    }

    /// Layer fills and cgColor snapshots do not follow appearance changes.
    /// Re-resolve explicitly against the view's NEW effective appearance: a
    /// bare `dynamic.cgColor` resolves in the stale `NSAppearance.current`.
    /// Also re-resolves the window background (NSWindow keeps a resolved one).
    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyTheme()
        invalidateDisplayRecursively()
        // The window keeps a resolved background; re-resolve it in the new
        // appearance (a dynamic color would draw with a stale context).
        var bg: NSColor?
        effectiveAppearance.performAsCurrentDrawingAppearance {
            bg = Palette.windowBG
        }
        window?.backgroundColor = bg ?? Palette.windowBG
    }

    /// Accent and other system color changes do not invalidate views: the
    /// board redraws its whole subtree, decorations re-resolve at draw time.
    @objc private func systemColorsChanged() {
        applyTheme()
        invalidateDisplayRecursively()
    }

    private func invalidateDisplayRecursively() {
        for view in subviews { invalidateTree(view) }
        needsDisplay = true
    }

    private func invalidateTree(_ view: NSView) {
        view.needsDisplay = true
        for sub in view.subviews { invalidateTree(sub) }
    }

    private func applyTheme() {
        // Resolve in the view's effective appearance: inside a bare
        // `dynamic.cgColor` the current appearance may be stale.
        var bg: CGColor?
        effectiveAppearance.performAsCurrentDrawingAppearance {
            bg = Palette.contentBG.cgColor
        }
        layer?.backgroundColor = bg ?? Palette.contentBG.cgColor
    }

    init(store: BoardStore) {
        self.store = store
        self.columnsContainer = ColumnsContainerView(store: store)
        super.init(frame: .zero)
        wantsLayer = true
        applyTheme()
        // Layer fills and cgColor-based decorations do not re-resolve dynamic
        // colors on their own: re-apply on theme and system color changes.
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(systemColorsChanged),
            name: NSColor.systemColorsDidChangeNotification,
            object: nil
        )

        configureTitlebarRow()
        configureHeaderRow()
        configureColumns()

        store.onChange = { [weak self] changed in
            self?.applySnapshots(columns: changed)
        }
        applySnapshots(columns: ColumnId.all)

        searchButton.setAction { [weak self] in self?.onSearch?() }
        avatarView.setAction { [weak self] in self?.onAvatar?() }
        avatarView.alphaValue = 0.9
        playButton.setAction { [weak self] in self?.onPlay?() }
        pomodoroButton.setAction { [weak self] in self?.onPomodoro?() }
        // The 🍅 pill has two tap targets (owner phase 4c): the tomato
        // starts or pauses, the chevron opens the durations popover. A click
        // on the padding runs the whole-button action (start or pause).
        pomodoroButton.onGlyphTap = { [weak self] index in
            guard let self else { return }
            if index == 1 {
                self.onPomodoroMenu?()
            } else {
                self.onPomodoro?()
            }
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    /// Rebuild only the given columns from the current store snapshots; the
    /// untouched columns keep their laid-out text (a full rebuild of a
    /// 500-row column is expensive).
    func applySnapshots(columns: [ColumnId]) {
        columnsContainer.applySnapshots(columns: columns)
    }

    // MARK: - Cross-column focus (фаза 3b)

    /// Focus the target column's editor on the moved task (by TaskId) and
    /// scroll it into view — owner фаза 3b, «после переноса фокус переходит
    /// в целевую колонку на перенесённую задачу».
    func focusTask(taskId: String, in column: ColumnId) {
        columnsContainer.focusTask(taskId: taskId, in: column)
    }

    /// The column currently holding the task with this TaskId (⌘Z of a
    /// cross-column move returns the task and the focus to its column).
    func columnContaining(taskId: String) -> ColumnId? {
        ColumnId.all.first { column in
            store.snapshot(column).contains { $0.taskId == taskId }
        }
    }

    #if DEBUG
        /// Test probe: the live editor of one column.
        func editorForProbe(_ column: ColumnId) -> ColumnTextView? {
            columnsContainer.editorForProbe(column)
        }
    #endif

    /// Undo/redo against the single Rust history stack (phase 4d: works from
    /// anywhere — the app menu, the header, the inspector, no first responder).
    /// When a column editor of this board holds the focus, its pending Rename
    /// is flushed first and it restores the caret by TaskId afterwards.
    func performUndo(redo: Bool) {
        let editor = focusedColumnEditor()
        editor?.performUndo(redo: redo)
        guard editor == nil else { return }
        // No column focus (inspector, header, no first responder): the
        // command still goes through the shared stack; the editors re-apply
        // their snapshots through `store.onChange`. A pending Rename (typing
        // followed by an immediate menu click) is flushed first, so it lands
        // on the stack before the undo and is what the undo reverts.
        flushPendingEdits()
        do {
            try store.dispatch([redo ? Command.redo : Command.undo])
        } catch {
            NSSound.beep()
            store.reloadAll()
        }
    }

    /// The focused column editor, or `nil` when the first responder is not an
    /// editor of this board.
    private func focusedColumnEditor() -> ColumnTextView? {
        guard let editor = window?.firstResponder as? ColumnTextView else { return nil }
        var view: NSView? = editor
        while let current = view {
            if current === self { return editor }
            view = current.superview
        }
        return nil
    }

    /// Commit any text still waiting for the 300 ms `Rename` debounce.
    func flushPendingEdits() {
        columnsContainer.flushPendingEdits()
    }

    // MARK: - Build

    private func configureTitlebarRow() {
        // Search + avatar live at the top of the titlebar strip, trailing
        // aligned to the main area (window width − pane): mock §3.
        searchButton.translatesAutoresizingMaskIntoConstraints = false
        searchButton.widthAnchor.constraint(equalToConstant: Layout.titlebarItemSize).isActive = true
        searchButton.heightAnchor.constraint(equalToConstant: Layout.titlebarItemSize).isActive = true

        avatarView.translatesAutoresizingMaskIntoConstraints = false
        avatarView.widthAnchor.constraint(equalToConstant: Layout.titlebarItemSize).isActive = true
        avatarView.heightAnchor.constraint(equalToConstant: Layout.titlebarItemSize).isActive = true

        titlebarRow.orientation = .horizontal
        titlebarRow.alignment = .centerY
        titlebarRow.spacing = Layout.buttonGap
        titlebarRow.addArrangedSubview(searchButton)
        titlebarRow.addArrangedSubview(avatarView)
        titlebarRow.translatesAutoresizingMaskIntoConstraints = false
        addSubview(titlebarRow)

        NSLayoutConstraint.activate([
            titlebarRow.topAnchor.constraint(equalTo: topAnchor, constant: Layout.titlebarItemTop),
            titlebarRow.trailingAnchor.constraint(
                equalTo: safeAreaLayoutGuide.trailingAnchor,
                constant: -Layout.titlebarTrailing
            ),
        ])
    }

    private func configureHeaderRow() {
        appTitle.translatesAutoresizingMaskIntoConstraints = false
        appTitle.maximumNumberOfLines = 1
        appTitle.lineBreakMode = .byClipping
        // The header must not run under the inspector when the main area gets
        // narrow: the title truncates, the buttons keep their size.
        appTitle.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        playButton.translatesAutoresizingMaskIntoConstraints = false
        playButton.widthAnchor.constraint(equalToConstant: Layout.playWidth).isActive = true
        playButton.heightAnchor.constraint(equalToConstant: Layout.headerButtonHeight).isActive = true

        pomodoroButton.translatesAutoresizingMaskIntoConstraints = false
        pomodoroButton.widthAnchor.constraint(equalToConstant: Layout.pomodoroWidth).isActive = true
        pomodoroButton.heightAnchor.constraint(equalToConstant: Layout.headerButtonHeight).isActive = true

        headerRow.orientation = .horizontal
        headerRow.alignment = .centerY
        headerRow.spacing = Layout.buttonGap
        headerRow.addArrangedSubview(appTitle)
        headerRow.addArrangedSubview(playButton)
        headerRow.addArrangedSubview(pomodoroButton)
        headerRow.setCustomSpacing(Layout.titleGap, after: appTitle)
        headerRow.translatesAutoresizingMaskIntoConstraints = false
        addSubview(headerRow)

        NSLayoutConstraint.activate([
            headerRow.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Layout.titleLeft),
            // The mock's 52 pt titlebar is replaced by the window's safe area
            // (owner requirement: no literal titlebar inset).
            // DESIGN-TODO: fullscreen has no titlebar, so the safe area top is
            // 0 and the header sits at the screen edge; the mock has no
            // fullscreen state to copy.
            headerRow.topAnchor.constraint(equalTo: safeAreaLayoutGuide.topAnchor),
            headerRow.heightAnchor.constraint(equalToConstant: Layout.headerHeight),
            headerRow.trailingAnchor.constraint(
                lessThanOrEqualTo: safeAreaLayoutGuide.trailingAnchor,
                constant: -Layout.titleLeft
            ),
        ])
    }

    private func configureColumns() {
        columnsScroll.hasVerticalScroller = false
        columnsScroll.hasHorizontalScroller = true
        columnsScroll.autohidesScrollers = true
        // The board either fits (nothing to reveal sideways — no bounce) or
        // overflows under the inspector (rigid edges are fine for columns).
        columnsScroll.horizontalScrollElasticity = .none
        columnsScroll.drawsBackground = false
        columnsScroll.borderType = .noBorder
        columnsScroll.documentView = columnsContainer
        columnsScroll.translatesAutoresizingMaskIntoConstraints = false
        addSubview(columnsScroll)

        NSLayoutConstraint.activate([
            columnsScroll.leadingAnchor.constraint(equalTo: leadingAnchor),
            columnsScroll.topAnchor.constraint(equalTo: headerRow.bottomAnchor),
            columnsScroll.bottomAnchor.constraint(equalTo: bottomAnchor),
            // Stop at the inspector: the pane floats over the background,
            // the interactive columns keep the safe (main) area.
            columnsScroll.trailingAnchor.constraint(equalTo: safeAreaLayoutGuide.trailingAnchor),
        ])
    }

    // MARK: - Layout

    override func layout() {
        super.layout()
        let viewport = columnsScroll.contentView.bounds.size
        guard viewport.width > 0, viewport.height > 0 else { return }

        // Equal share of the main area, never below 300 pt. Below that the
        // document keeps every column at 300 and the scroll view scrolls
        // sideways. The count comes from the column list, not a token, so a
        // new column joins the loop without layout changes.
        let columnCount = CGFloat(ColumnId.all.count)
        let columnWidth = max(viewport.width / columnCount, Layout.columnMinWidth)
        let containerWidth = columnWidth * columnCount
        let containerFrame = NSRect(
            x: 0,
            y: 0,
            width: containerWidth,
            height: viewport.height
        )
        if columnsContainer.frame != containerFrame {
            columnsContainer.frame = containerFrame
        }
        columnsContainer.layoutColumns(width: columnWidth, height: viewport.height)
    }

    /// The account avatar picture for the toolbar button (mock §3).
    private static func loadAvatarImage() -> NSImage {
        if let url = Bundle.main.url(forResource: "avatar@2x", withExtension: "png"),
           let image = NSImage(contentsOf: url) {
            return image
        }
        let repoRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent() // YattApp
            .deletingLastPathComponent() // Sources
            .deletingLastPathComponent() // swift
            .deletingLastPathComponent() // repo root
        let url = repoRoot.appendingPathComponent("design/images/avatar@2x.png")
        return NSImage(contentsOf: url) ?? NSImage()
    }
}

/// Flipped container inside the horizontal scroll view: lays out the four
/// columns and draws the header underline + column dividers.
private final class ColumnsContainerView: NSView {
    private let store: BoardStore
    private var columnViews: [ColumnView] = []
    /// Tap on any task row in any column.
    var onTaskTap: (() -> Void)? {
        didSet { columnViews.forEach { $0.onTaskTap = onTaskTap } }
    }

    override var isFlipped: Bool { true }

    init(store: BoardStore) {
        self.store = store
        super.init(frame: .zero)
        for column in ColumnId.all {
            let view = ColumnView(column: column, store: store)
            columnViews.append(view)
            addSubview(view)
        }
        applySnapshots(columns: ColumnId.all)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func applySnapshots(columns: [ColumnId]) {
        let set = Set(columns)
        for view in columnViews where set.contains(view.column) {
            view.apply(snapshot: store.snapshot(view.column))
        }
    }

    func flushPendingEdits() {
        for view in columnViews {
            view.flushPendingEdits()
        }
    }

    // MARK: - Cross-column focus (фаза 3b)

    func focusTask(taskId: String, in column: ColumnId) {
        guard let view = columnViews.first(where: { $0.column == column }) else { return }
        view.editor.focusTaskFromBoard(taskId: taskId)
    }

    #if DEBUG
        /// Stress/test probe: the live editor of one column.
        func editorForProbe(_ column: ColumnId) -> ColumnTextView? {
            columnViews.first { $0.column == column }?.editor
        }
    #endif

    func layoutColumns(width: CGFloat, height: CGFloat) {
        for (index, view) in columnViews.enumerated() {
            let frame = CGRect(
                x: CGFloat(index) * width,
                y: 0,
                width: width,
                height: height
            )
            if view.frame != frame { view.frame = frame }
        }
        needsDisplay = true
    }

    // CUSTOM-VIEW: column separators. AppKit has no vertical rule control and
    // these two hairlines are exactly the mock's geometry (`divider`).
    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        // Header divider: 1 px `divider` under the 52 pt column headers.
        Palette.divider.setFill()
        NSRect(
            x: 0,
            y: Layout.columnHeaderHeight - Layout.divider / 2,
            width: bounds.width,
            height: Layout.divider
        ).fill()

        // Column dividers: 0.67 px between columns and after the last one,
        // below the header (tokens §4: x = 299, 599, 899, 1199).
        let hairline = Layout.hairline
        let count = CGFloat(columnViews.count)
        for index in 1...columnViews.count {
            let x = CGFloat(index) * (bounds.width / count) - hairline / 2
            NSRect(
                x: x,
                y: Layout.columnHeaderHeight,
                width: hairline,
                height: bounds.height - Layout.columnHeaderHeight
            ).fill()
        }
    }
}
