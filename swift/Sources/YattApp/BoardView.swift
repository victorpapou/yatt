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
                content: .text(Glyph.playFill),
                size: Typography.buttonIconSize,
                color: Palette.glyphPrimary60,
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
                content: .text(Glyph.chevronDown),
                size: Typography.chevronSize,
                color: Palette.glyphPrimary30,
                frame: CGRect(x: 36, y: 13, width: 12, height: 10)
            ),
        ],
        style: .flat(Palette.capsuleFill)
    )
    private let searchButton = GlassButton(
        frame: .zero,
        glyphs: [
            .init(
                content: .text(Glyph.magnifyingGlass),
                size: Typography.buttonIconSize,
                color: Palette.glyphPrimary60,
                frame: CGRect(x: 11.5, y: 11.5, width: 13, height: 13)
            ),
        ],
        style: .glass
    )
    private let avatarView = AvatarDiscView(frame: .zero)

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

    override init(frame frameRect: NSRect) {
        fatalError("use init(store:)")
    }

    /// Layer fills and cgColor snapshots do not follow appearance changes.
    /// Also re-resolves the window background (NSWindow keeps a resolved one).
    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyTheme()
        window?.backgroundColor = Palette.windowBG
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
        layer?.backgroundColor = Palette.contentBG.cgColor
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

        store.onChange = { [weak self] _ in
            self?.applySnapshots()
        }
        applySnapshots()

        searchButton.setAction { [weak self] in self?.onSearch?() }
        avatarView.addGestureRecognizer(
            NSClickGestureRecognizer(target: self, action: #selector(handleAvatarClick))
        )
        playButton.setAction { [weak self] in self?.onPlay?() }
        pomodoroButton.setAction { [weak self] in self?.onPomodoro?() }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    /// Rebuild every column from the current store snapshots.
    func applySnapshots() {
        columnsContainer.applySnapshots()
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
        // document stays 4 × 300 and the scroll view scrolls sideways.
        let columnWidth = max(
            viewport.width / CGFloat(Layout.columnCount),
            Layout.columnMinWidth
        )
        let containerWidth = columnWidth * CGFloat(Layout.columnCount)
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

    @objc private func handleAvatarClick() {
        onAvatar?()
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
        applySnapshots()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func applySnapshots() {
        for view in columnViews {
            view.apply(snapshot: store.snapshot(view.column))
        }
    }

    func flushPendingEdits() {
        for view in columnViews {
            view.flushPendingEdits()
        }
    }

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
        for index in 1...Layout.columnCount {
            let x = CGFloat(index) * (bounds.width / CGFloat(Layout.columnCount)) - hairline / 2
            NSRect(
                x: x,
                y: Layout.columnHeaderHeight,
                width: hairline,
                height: bounds.height - Layout.columnHeaderHeight
            ).fill()
        }
    }
}
