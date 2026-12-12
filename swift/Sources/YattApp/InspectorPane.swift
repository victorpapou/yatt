import AppKit
import YattUI

/// The task pane, hosted in an `NSSplitViewItem(inspectorWithViewController:)`.
///
/// AppKit owns the safe area, the collapse animation, the window-corner
/// clipping and, importantly, the pane's material: an inspector split item
/// supplies it itself (verified against a SwiftUI `.inspector` on the same
/// backdrop — dark `#1C1C1C` over `#1E1E1E`, light `#FBFBFB`). When this
/// controller filled the pane with an opaque color, the material disappeared;
/// the root is therefore deliberately transparent. This controller places
/// the pane's titlebar buttons and the detail content with Auto Layout.
///
/// The titlebar buttons sit in the same 52 pt strip as the board's search and
/// avatar (mock §3): pane toggle at the leading edge, close at the trailing
/// edge, 36 × 36 capsules.
@MainActor
final class InspectorViewController: NSViewController {
    /// Collapse / expand the pane.
    var onToggle: (() -> Void)?
    /// Collapse the pane.
    var onClose: (() -> Void)?

    private let toggleButton = GlassButton(
        frame: .zero,
        glyphs: [
            .init(
                content: .symbol(SymbolName.sidebar),
                size: Typography.toolbarPaneIconSize,
                color: Palette.headerGlyph,
                frame: CGRect(x: 11.5, y: 11.5, width: 13, height: 13)
            ),
        ],
        style: .glass
    )
    private let closeButton = GlassButton(
        frame: .zero,
        glyphs: [
            .init(
                content: .symbol(SymbolName.xmark),
                size: Typography.toolbarCloseIconSize,
                color: Palette.headerGlyph,
                frame: CGRect(x: 11.5, y: 11.5, width: 13, height: 13)
            ),
        ],
        style: .glass
    )
    private let content = DetailPaneView()

    /// Called with the new title when the pane's title is edited.
    var onRename: ((String) -> Void)? {
        get { content.onRename }
        set { content.onRename = newValue }
    }

    /// Shows a task (or nothing when `title` is `nil`).
    func show(title: String?, subtasks: [(String, Bool)], images: [String]) {
        content.show(title: title, subtasks: subtasks, images: images)
    }

    override func loadView() {
        // The system inspector item paints its own material behind this view;
        // painting a background here would hide it. The mock's pane is an
        // opaque `#121212`, the native material is translucent — the owner
        // chose the native material (2026-12-11: «у сайдбара должен быть
        // материал .inspector»).
        let root = NSView()
        view = root

        toggleButton.translatesAutoresizingMaskIntoConstraints = false
        closeButton.translatesAutoresizingMaskIntoConstraints = false
        content.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(content)
        root.addSubview(toggleButton)
        root.addSubview(closeButton)

        NSLayoutConstraint.activate([
            toggleButton.leadingAnchor.constraint(
                equalTo: root.leadingAnchor,
                constant: Layout.paneToggleLeft
            ),
            toggleButton.topAnchor.constraint(
                equalTo: root.topAnchor,
                constant: Layout.titlebarItemTop
            ),
            toggleButton.widthAnchor.constraint(equalToConstant: Layout.titlebarItemSize),
            toggleButton.heightAnchor.constraint(equalToConstant: Layout.titlebarItemSize),

            closeButton.trailingAnchor.constraint(
                equalTo: root.trailingAnchor,
                constant: -Layout.paneCloseRight
            ),
            closeButton.topAnchor.constraint(
                equalTo: root.topAnchor,
                constant: Layout.titlebarItemTop
            ),
            closeButton.widthAnchor.constraint(equalToConstant: Layout.titlebarItemSize),
            closeButton.heightAnchor.constraint(equalToConstant: Layout.titlebarItemSize),

            // The scroll view fills the whole pane, under the titlebar
            // buttons; the paddings live inside it, so content scrolls to the
            // pane's edges instead of being cut at an inset line.
            content.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            content.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            content.topAnchor.constraint(equalTo: root.topAnchor),
            content.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])

        toggleButton.setAction { [weak self] in self?.onToggle?() }
        closeButton.setAction { [weak self] in self?.onClose?() }
    }
}
