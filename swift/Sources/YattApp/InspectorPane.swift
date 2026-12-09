import AppKit
import YattUI

/// The task pane, hosted in an `NSSplitViewItem(inspectorWithViewController:)`.
///
/// The pane is deliberately thin: AppKit owns the glass, the safe area, the
/// window-corner clipping and the collapse animation. This controller draws
/// nothing of its own — it places the pane's titlebar buttons and the detail
/// content with Auto Layout.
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
                content: .text(Glyph.paneToggle),
                size: Typography.buttonIconSize,
                color: Palette.glyphPrimary60,
                frame: CGRect(x: 11.5, y: 11.5, width: 13, height: 13)
            ),
        ],
        style: .glass
    )
    private let closeButton = GlassButton(
        frame: .zero,
        glyphs: [
            .init(
                content: .text(Glyph.xmark),
                size: Typography.buttonIconSize,
                color: Palette.glyphPrimary60,
                frame: CGRect(x: 11.5, y: 11.5, width: 13, height: 13)
            ),
        ],
        style: .glass
    )
    private let content = DetailPaneView()

    override func loadView() {
        // No background: the system inspector supplies the glass.
        let root = NSView()
        view = root

        toggleButton.translatesAutoresizingMaskIntoConstraints = false
        closeButton.translatesAutoresizingMaskIntoConstraints = false
        content.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(toggleButton)
        root.addSubview(closeButton)
        root.addSubview(content)

        let contentTop = content.topAnchor.constraint(
            equalTo: root.safeAreaLayoutGuide.topAnchor,
            constant: Layout.paneContentTop
        )
        contentTop.priority = .defaultHigh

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

            content.leadingAnchor.constraint(
                equalTo: root.leadingAnchor,
                constant: Layout.paneContentX
            ),
            content.trailingAnchor.constraint(
                equalTo: root.trailingAnchor,
                constant: -Layout.paneContentX
            ),
            contentTop,
            // The detail content starts 20 pt below the titlebar buttons,
            // exactly as in the mock (window y = 64), whatever the native
            // titlebar height is.
            content.topAnchor.constraint(
                greaterThanOrEqualTo: toggleButton.bottomAnchor,
                constant: Layout.paneTitlebarClearance
            ),
            content.bottomAnchor.constraint(
                lessThanOrEqualTo: root.bottomAnchor,
                constant: -Layout.paneContentTop
            ),
        ])

        toggleButton.setAction { [weak self] in self?.onToggle?() }
        closeButton.setAction { [weak self] in self?.onClose?() }
    }
}
