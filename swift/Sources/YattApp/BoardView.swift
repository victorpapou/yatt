import AppKit
import YattUI

/// Phase-1 board: native titlebar strip, app header, four equal columns in a
/// single horizontal scroll (300 pt minimum each), fixed 400 pt detail pane.
/// Purely static — no core data yet.
final class BoardView: NSView {
    private let columnsScroll = NSScrollView()
    private let columnsContainer = ColumnsContainerView()
    private let pane = DetailPaneView()
    private let appTitle = designLabel(
        Strings.appTitle,
        size: Typography.appTitleSize,
        lineHeight: Typography.appTitleLineHeight,
        weight: Typography.appTitleWeight,
        color: Palette.textTitle
    )
    private var headerButtons: [GlassButton] = []
    private var searchButton: GlassButton!
    private var avatarView: NSImageView!
    private var observers: [NSObjectProtocol] = []

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.backgroundColor = Palette.contentBG.nsColor.cgColor

        appTitle.maximumNumberOfLines = 1
        appTitle.lineBreakMode = .byClipping

        // App header (y = 52…96): title + play + pomodoro capsules.
        let play = GlassButton(
            frame: .zero,
            glyphs: [
                .init(
                    content: .text(Glyph.playFill),
                    size: Typography.buttonIconSize,
                    color: Palette.glyphPrimary60,
                    frame: CGRect(x: 11.5, y: 11.5, width: 13, height: 13)
                ),
            ]
        )
        let pomodoro = GlassButton(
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
            ]
        )
        headerButtons = [play, pomodoro]
        for button in headerButtons { addSubview(button) }
        addSubview(appTitle)

        // Titlebar-right capsules: search + avatar, right-aligned to the main
        // area (window width − pane), y = 8.
        let search = GlassButton(
            frame: .zero,
            glyphs: [
                .init(
                    content: .text(Glyph.magnifyingGlass),
                    size: Typography.buttonIconSize,
                    color: Palette.glyphPrimary60,
                    frame: CGRect(x: 11.5, y: 11.5, width: 13, height: 13)
                ),
            ]
        )
        let avatar = NSImageView(frame: .zero)
        avatar.image = Self.loadAvatarImage()
        avatar.imageScaling = .scaleProportionallyUpOrDown
        avatar.wantsLayer = true
        avatar.layer?.cornerRadius = Layout.titlebarItemSize / 2
        avatar.layer?.masksToBounds = true
        avatar.alphaValue = 0.9
        self.searchButton = search
        self.avatarView = avatar
        addSubview(search)
        addSubview(avatar)

        // Columns area: one horizontal scroll for all four columns.
        columnsScroll.hasVerticalScroller = false
        columnsScroll.hasHorizontalScroller = true
        columnsScroll.autohidesScrollers = true
        columnsScroll.drawsBackground = false
        columnsScroll.borderType = .noBorder
        columnsScroll.documentView = columnsContainer
        addSubview(columnsScroll)

        addSubview(pane)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    private static func loadAvatarImage() -> NSImage? {
        if let url = Bundle.main.url(forResource: "avatar@2x", withExtension: "png") {
            return NSImage(contentsOf: url)
        }
        let repoRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent() // YattApp
            .deletingLastPathComponent() // Sources
            .deletingLastPathComponent() // swift
            .deletingLastPathComponent() // repo root
        let url = repoRoot.appendingPathComponent("design/images/avatar@2x.png")
        return NSImage(contentsOf: url)
    }

    override func layout() {
        super.layout()
        let size = bounds.size
        let mainWidth = max(0, size.width - Layout.paneWidth)
        let columnsTop = Layout.titlebarHeight + Layout.headerHeight
        let columnsHeight = size.height - columnsTop

        // Header.
        let maxTitleWidth = Layout.headerPlayLeft - Layout.titleLeft - 8
        let titleWidth = min(maxTitleWidth, max(Layout.titleWidth, ceil(appTitle.fittingSize.width)))
        appTitle.frame = CGRect(
            x: Layout.titleLeft,
            y: Layout.titlebarHeight,
            width: titleWidth,
            height: Layout.headerHeight
        )
        if headerButtons.count == 2 {
            headerButtons[0].frame = CGRect(
                x: Layout.headerPlayLeft,
                y: Layout.titlebarHeight + Layout.headerButtonTop,
                width: Layout.playWidth,
                height: Layout.headerButtonHeight
            )
            headerButtons[1].frame = CGRect(
                x: Layout.headerPomodoroLeft,
                y: Layout.titlebarHeight + Layout.headerButtonTop,
                width: Layout.pomodoroWidth,
                height: Layout.headerButtonHeight
            )
        }

        // Titlebar-right items, right-aligned inside the main area.
        searchButton.frame = CGRect(
            x: mainWidth - 88,
            y: Layout.titlebarItemTop,
            width: Layout.titlebarItemSize,
            height: Layout.titlebarItemSize
        )
        avatarView.frame = CGRect(
            x: mainWidth - 44,
            y: Layout.titlebarItemTop,
            width: Layout.titlebarItemSize,
            height: Layout.titlebarItemSize
        )

        // Columns scroll.
        columnsScroll.frame = CGRect(x: 0, y: columnsTop, width: mainWidth, height: columnsHeight)
        let columnWidth = max(mainWidth / CGFloat(Layout.columnCount), Layout.columnMinWidth)
        let containerWidth = columnWidth * CGFloat(Layout.columnCount)
        columnsContainer.frame = CGRect(x: 0, y: 0, width: containerWidth, height: columnsHeight)
        columnsContainer.layoutColumns(width: columnWidth, height: columnsHeight)

        // Detail pane: fixed 400 pt, full height, outside the scroll.
        pane.frame = CGRect(x: size.width - Layout.paneWidth, y: 0, width: Layout.paneWidth, height: size.height)

        positionTrafficLights()
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        guard window != nil, observers.isEmpty else { return }
        // Traffic-light frames are owned by the window's titlebar view and
        // can be reset on resize / fullscreen / miniaturize — re-run layout
        // (which repositions them) on every such transition. No timers.
        let center = NotificationCenter.default
        for name in [
            NSWindow.didResizeNotification,
            NSWindow.didEnterFullScreenNotification,
            NSWindow.didExitFullScreenNotification,
            NSWindow.didMiniaturizeNotification,
            NSWindow.didDeminiaturizeNotification,
        ] {
            observers.append(center.addObserver(forName: name, object: window, queue: .main) { [weak self] _ in
                self?.needsLayout = true
            })
        }
    }

    /// Center the native traffic lights on y = 26 of the 52 pt titlebar
    /// strip (design tokens §3). Idempotent — safe to call every layout.
    private func positionTrafficLights() {
        guard let window else { return }
        let identifiers: [(NSWindow.ButtonType, CGFloat)] = [
            (.closeButton, Layout.trafficLightLeft + Layout.trafficLightSize / 2),
            (.miniaturizeButton, Layout.trafficLightLeft + Layout.trafficLightSize + Layout.trafficLightGap + Layout.trafficLightSize / 2),
            (.zoomButton, Layout.trafficLightLeft + 2 * (Layout.trafficLightSize + Layout.trafficLightGap) + Layout.trafficLightSize / 2),
        ]
        for (type, centerX) in identifiers {
            guard let button = window.standardWindowButton(type),
                  let superview = button.superview else { continue }
            // Window point (bottom-left origin) → titlebar view coords.
            let windowPoint = NSPoint(x: centerX, y: window.frame.height - Layout.trafficLightCenterY)
            let local = superview.convert(windowPoint, from: nil)
            button.setFrameOrigin(NSPoint(x: local.x - button.bounds.width / 2, y: local.y - button.bounds.height / 2))
        }
    }
}

/// Flipped container inside the horizontal scroll view: lays out the four
/// columns and draws the header underline + column dividers.
private final class ColumnsContainerView: NSView {
    private var columnViews: [ColumnView] = []

    override var isFlipped: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.backgroundColor = Palette.contentBG.nsColor.cgColor
        for column in ColumnID.allCases {
            let view = ColumnView(column: column)
            columnViews.append(view)
            addSubview(view)
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func layoutColumns(width: CGFloat, height: CGFloat) {
        for (index, view) in columnViews.enumerated() {
            view.frame = CGRect(
                x: CGFloat(index) * width,
                y: 0,
                width: width,
                height: height
            )
            view.needsLayout = true
        }
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        // Header divider: 1 px `divider` under the 52 pt column headers.
        Palette.divider.nsColor.setFill()
        NSRect(x: 0, y: Layout.columnHeaderHeight - Layout.divider / 2, width: bounds.width, height: Layout.divider).fill()

        // Column dividers: 0.67 px between columns, below the header.
        let hairline = Layout.hairline
        for index in 1..<Layout.columnCount {
            let x = CGFloat(index) * (bounds.width / CGFloat(Layout.columnCount)) - hairline / 2
            NSRect(x: x, y: Layout.columnHeaderHeight, width: hairline, height: bounds.height - Layout.columnHeaderHeight).fill()
        }
    }
}
