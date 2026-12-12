import AppKit
import YattUI

/// Builds the native window shell: an `NSSplitViewController` with the main
/// content and a system inspector.
///
/// Phase 1.5 structure (owner decision):
/// - item 1 — main content: header and board columns. Its view is an
///   `NSBackgroundExtensionView` whose content fills the item, so the board
///   background runs under the titlebar and under the inspector's glass.
/// - item 2 — task pane: `NSSplitViewItem(inspectorWithViewController:)`.
///   Glass, safe area, corner clipping and the collapse animation are
///   AppKit's (macOS 26); the pane's own material is AppKit's too — the
///   inspector view controller keeps its root transparent (see
///   `InspectorViewController`).
///
/// The content item opts into `automaticallyAdjustsSafeAreaInsets`, which is
/// what tells AppKit the inspector may float over it; the board then stops its
/// interactive columns at the safe-area trailing edge while its background
/// continues underneath.
@MainActor
final class MainWindowFactory {
    /// `NSSplitView` autosave name. The overlay inspector takes its initial
    /// width from this autosave entry, so the entry is seeded each launch.
    static let splitAutosaveName = "yatt.main.split"
    /// Collapsed state is mirrored separately so the pane comes back exactly
    /// as the user left it (the autosave frames also carry it).
    static let collapsedKey = "yatt.main.inspectorCollapsed"
    /// Pane width in points, saved on every split resize.
    static let widthKey = "yatt.main.inspectorWidth"

    @MainActor
    final class Scene {
        let window: NSWindow
        let split: NSSplitViewController
        let mainItem: NSSplitViewItem
        let inspectorItem: NSSplitViewItem
        let board: BoardView
        let pane: InspectorViewController

        private var resizeObserver: NSObjectProtocol?
        private var collapsedObservation: NSKeyValueObservation?

        init(
            window: NSWindow,
            split: NSSplitViewController,
            mainItem: NSSplitViewItem,
            inspectorItem: NSSplitViewItem,
            board: BoardView,
            pane: InspectorViewController
        ) {
            self.window = window
            self.split = split
            self.mainItem = mainItem
            self.inspectorItem = inspectorItem
            self.board = board
            self.pane = pane
        }

        /// Show the window and start persisting the pane geometry.
        func show() {
            window.makeKeyAndOrderFront(nil)
            DispatchQueue.main.async { [weak self] in
                MainActor.assumeIsolated {
                    self?.observeState()
                }
            }
        }

        /// Write the pane state immediately (called on quit so a drag that is
        /// not followed by another split event is still saved).
        func persistPaneState() {
            let defaults = UserDefaults.standard
            defaults.set(
                inspectorItem.isCollapsed,
                forKey: MainWindowFactory.collapsedKey
            )
            if !inspectorItem.isCollapsed {
                let width = inspectorItem.viewController.view.frame.width
                if width > 0 {
                    defaults.set(Double(width), forKey: MainWindowFactory.widthKey)
                }
            }
        }

        /// Open the pane if it is collapsed.
        func showInspector() {
            guard inspectorItem.isCollapsed else { return }
            split.toggleInspector(nil)
        }

        func toggleInspector() {
            split.toggleInspector(nil)
        }

        // MARK: - Persistence

        /// Pane geometry is restored by seeding the split view's autosave
        /// frames at construction (`seedSplitAutosave`); live drags are saved
        /// from the split view's resize notification and the collapsed state
        /// from KVO.
        private func observeState() {
            if collapsedObservation == nil {
                collapsedObservation = inspectorItem.observe(
                    \.isCollapsed,
                    options: [.new]
                ) { [weak self] _, _ in
                    MainActor.assumeIsolated {
                        self?.persistPaneState()
                    }
                }
            }
            if resizeObserver == nil {
                resizeObserver = NotificationCenter.default.addObserver(
                    forName: NSSplitView.didResizeSubviewsNotification,
                    object: split.splitView,
                    queue: .main
                ) { [weak self] _ in
                    MainActor.assumeIsolated {
                        self?.persistPaneState()
                    }
                }
            }
        }
    }

    // MARK: - Autosave seeding

    /// AppKit's overlay inspector takes its initial width from the split
    /// view's autosave frames, not from `preferredThicknessFraction` (that is
    /// only consulted on fullscreen and divider double-clicks) and not from
    /// `minimumThickness` (that would pin the minimum). Seeding the frames
    /// with the width saved last run makes the restore exact while the item's
    /// real minimum stays 320 pt. AppKit keeps the entry up to date after
    /// that; the app only refreshes it on the next launch.
    private static func seedSplitAutosave(width: CGFloat, collapsed: Bool) {
        let total = Layout.windowWidth
        let height = Layout.windowHeight
        let mainWidth = max(total - width, 0)
        let frames: [String]
        if collapsed {
            frames = [
                String(format: "0.000000, 0.000000, %.6f, %.6f, NO, NO", total, height),
                String(format: "%.6f, 0.000000, %.6f, %.6f, YES, NO", total, width, height),
            ]
        } else {
            frames = [
                String(format: "0.000000, 0.000000, %.6f, %.6f, NO, NO", mainWidth, height),
                String(format: "%.6f, 0.000000, %.6f, %.6f, NO, NO", mainWidth, width, height),
            ]
        }
        UserDefaults.standard.set(
            frames,
            forKey: "NSSplitView Subview Frames \(splitAutosaveName)"
        )
    }

    static func make(
        store: BoardStore,
        paneWidth requestedWidth: CGFloat? = nil,
        collapsed requestedCollapsed: Bool? = nil,
        autosave: Bool = true
    ) -> Scene {
        // Pane geometry saved last run. A fresh install starts at the design
        // width (400). `--snapshot` overrides both values for a stable image.
        let savedWidth = UserDefaults.standard.double(forKey: widthKey)
        let restoredWidth = requestedWidth
            ?? (savedWidth > 0 ? CGFloat(savedWidth) : Layout.paneWidth)
        let paneWidth = min(
            max(restoredWidth, Layout.paneMinWidth),
            Layout.paneMaxWidth
        )
        let paneCollapsed = requestedCollapsed
            ?? (UserDefaults.standard.object(forKey: collapsedKey) as? Bool == true)
        if autosave {
            seedSplitAutosave(width: paneWidth, collapsed: paneCollapsed)
        }

        let window = NSWindow(
            contentRect: NSRect(
                x: 0,
                y: 0,
                width: Layout.windowWidth,
                height: Layout.windowHeight
            ),
            styleMask: [
                .titled, .closable, .miniaturizable, .resizable, .fullSizeContentView,
            ],
            backing: .buffered,
            defer: false
        )
        window.title = "Yatt"
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.isRestorable = false
        window.tabbingMode = .disallowed
        window.minSize = NSSize(width: Layout.windowMinWidth, height: Layout.windowMinHeight)
        window.isOpaque = true
        window.backgroundColor = Palette.windowBG

        let split = NSSplitViewController()
        split.splitView.isVertical = true
        split.splitView.dividerStyle = .thin
        split.splitView.autosaveName = autosave ? splitAutosaveName : nil

        // ---- Item 1: header + columns -----------------------------------
        let board = BoardView(store: store)
        let mainVC = NSViewController()
        if #available(macOS 26.0, *) {
            let extensionView = NSBackgroundExtensionView()
            // The board fills the whole item so its own background runs under
            // the titlebar and under the overlaid inspector; only its content
            // (header, columns) respects the safe area.
            extensionView.automaticallyPlacesContentView = false
            extensionView.contentView = board
            board.translatesAutoresizingMaskIntoConstraints = false
            NSLayoutConstraint.activate([
                board.leadingAnchor.constraint(equalTo: extensionView.leadingAnchor),
                board.trailingAnchor.constraint(equalTo: extensionView.trailingAnchor),
                board.topAnchor.constraint(equalTo: extensionView.topAnchor),
                board.bottomAnchor.constraint(equalTo: extensionView.bottomAnchor),
            ])
            mainVC.view = extensionView
        } else {
            mainVC.view = board
        }
        let mainItem = NSSplitViewItem(viewController: mainVC)
        mainItem.canCollapse = false
        // The main area may get narrower than one column (the columns area
        // scrolls horizontally); the 800 pt window minimum is the real limit.
        mainItem.minimumThickness = 0
        mainItem.holdingPriority = .defaultLow
        mainItem.titlebarSeparatorStyle = .none
        if #available(macOS 26.0, *) {
            // Lets the inspector float over this item and adjusts the safe
            // area so the columns stop at the pane.
            mainItem.automaticallyAdjustsSafeAreaInsets = true
        }

        // ---- Item 2: the task inspector ---------------------------------
        let pane = InspectorViewController()
        let inspectorItem = NSSplitViewItem(inspectorWithViewController: pane)
        // Without autosave (snapshot mode) the item's minimum is the only
        // width lever, so pin it to the requested width for that render.
        inspectorItem.minimumThickness = autosave ? Layout.paneMinWidth : paneWidth
        inspectorItem.maximumThickness = Layout.paneMaxWidth
        // Also restore the saved width for fullscreen entry and divider
        // double-clicks; the launch width itself comes from the seeded
        // autosave frames (`seedSplitAutosave`).
        inspectorItem.preferredThicknessFraction = paneWidth / Layout.windowWidth
        inspectorItem.canCollapse = true
        inspectorItem.canCollapseFromWindowResize = false
        inspectorItem.collapseBehavior = .preferResizingSiblingsWithFixedSplitView
        // Just above the board's (250): the window resize still goes to the
        // board, but the divider stays draggable. `.defaultHigh` pinned the
        // pane at its width and the drag did nothing (PaneResizeTests).
        inspectorItem.holdingPriority = NSLayoutConstraint.Priority(251)
        inspectorItem.titlebarSeparatorStyle = .none
        // Restore the collapsed state before the item joins the split view:
        // a collapsed item does not load its view until it is expanded.
        if paneCollapsed {
            inspectorItem.isCollapsed = true
        }

        split.addSplitViewItem(mainItem)
        split.addSplitViewItem(inspectorItem)
        window.contentViewController = split
        // Assigning the content controller can adopt the controller's fitting
        // size; restore the design size (owner: 1280 × 800).
        window.setContentSize(NSSize(width: Layout.windowWidth, height: Layout.windowHeight))
        window.center()

        let scene = Scene(
            window: window,
            split: split,
            mainItem: mainItem,
            inspectorItem: inspectorItem,
            board: board,
            pane: pane
        )

        pane.onToggle = { [weak split] in split?.toggleInspector(nil) }
        // The close button only exists while the pane is open, so a toggle is
        // a close here; `toggleInspector` also runs the system animation.
        pane.onClose = { [weak split] in split?.toggleInspector(nil) }

        return scene
    }
}
