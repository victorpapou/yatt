import AppKit
import YattUI

/// Right detail pane, 400 pt, always visible, never inside the horizontal
/// columns scroll. Static fixture content for phase 1.
final class DetailPaneView: NSView {
    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.backgroundColor = Palette.windowBG.nsColor.cgColor

        // Left border: 0.67 px pane_border.
        let border = NSView()
        border.wantsLayer = true
        border.layer?.backgroundColor = Palette.paneBorder.nsColor.cgColor
        addSubview(border)
        borderFrames.append(border)

        // Pane-local buttons: toggle at x = 8, close at x = 356, y = 8, 36 × 36.
        let toggle = GlassButton(
            frame: .zero,
            glyphs: [
                .init(
                    content: .text(Glyph.paneToggle),
                    size: Typography.buttonIconSize,
                    color: Palette.glyphPrimary60,
                    frame: CGRect(x: 11.5, y: 11.5, width: 13, height: 13)
                ),
            ]
        )
        let close = GlassButton(
            frame: .zero,
            glyphs: [
                .init(
                    content: .text(Glyph.xmark),
                    size: Typography.buttonIconSize,
                    color: Palette.glyphPrimary60,
                    frame: CGRect(x: 11.5, y: 11.5, width: 13, height: 13)
                ),
            ]
        )
        addSubview(toggle)
        addSubview(close)
        paneButtons = [toggle, close]

        #if DEBUG
        let title = designLabel(
            Fixture.detailTitle,
            size: Typography.detailTitleSize,
            lineHeight: Typography.detailTitleLineHeight,
            color: Palette.textTitle
        )
        title.frame = CGRect(x: Layout.paneContentX, y: 64, width: Layout.paneTitleWidth, height: 0)
        addSubview(title)
        paneTitle = title

        let section = designLabel(
            Strings.subtasks,
            size: Typography.detailSectionSize,
            lineHeight: Typography.detailSectionLineHeight,
            color: Palette.textSecondary
        )
        section.frame = CGRect(x: Layout.paneContentX, y: 168, width: 200, height: Typography.detailSectionLineHeight)
        addSubview(section)
        paneSection = section

        // «Подзадачи» divider: 1 px dashed divider_strong, pane-local x = 24 + 87.
        let strong = DashedDividerView(color: Palette.dividerStrong)
        addSubview(strong)
        paneDivider = strong

        for (index, row) in Fixture.detailSubtasks.enumerated() {
            let sub = PaneSubtaskRow(text: row.text, checked: row.checked)
            sub.frame = CGRect(
                x: Layout.paneContentX + 3,
                y: 222 + CGFloat(index) * Layout.paneSubtaskRowHeight,
                width: 360,
                height: Layout.paneSubtaskRowHeight
            )
            addSubview(sub)
        }
        #endif
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    private var borderFrames: [NSView] = []
    private var paneButtons: [GlassButton] = []
    private var paneTitle: NSTextField?
    private var paneSection: NSTextField?
    private var paneDivider: DashedDividerView?

    override func layout() {
        super.layout()
        for border in borderFrames {
            border.frame = CGRect(x: 0, y: 0, width: Layout.hairline, height: bounds.height)
        }
        // Toggle at pane-local x = 8; close right-aligned at x = 356.
        if paneButtons.count == 2 {
            paneButtons[0].frame = CGRect(x: Layout.paneToggleLeft, y: Layout.titlebarItemTop, width: Layout.titlebarItemSize, height: Layout.titlebarItemSize)
            paneButtons[1].frame = CGRect(
                x: bounds.width - Layout.titlebarItemSize - Layout.paneCloseRight,
                y: Layout.titlebarItemTop,
                width: Layout.titlebarItemSize,
                height: Layout.titlebarItemSize
            )
        }
        if let title = paneTitle {
            title.frame.size.height = wrappedTextHeight(
                title.stringValue,
                width: Layout.paneTitleWidth,
                size: Typography.detailTitleSize,
                lineHeight: Typography.detailTitleLineHeight
            )
        }
        if let divider = paneDivider {
            divider.frame = CGRect(
                x: Layout.paneContentX + Layout.paneSectionDividerX,
                y: 177,
                width: Layout.paneSectionDividerWidth,
                height: Layout.divider
            )
        }
    }
}

/// One subtask row inside the detail pane: 16 pt checkbox + 15/22 text.
private final class PaneSubtaskRow: NSView {
    init(text: String, checked: Bool) {
        super.init(frame: .zero)
        wantsLayer = true

        let box = CheckboxView(
            frame: CGRect(x: 0, y: 3, width: Layout.checkboxSize, height: Layout.checkboxSize),
            state: checked ? .checked : .unchecked
        )
        addSubview(box)

        let field = designLabel(
            text,
            size: Typography.detailTaskSize,
            lineHeight: Typography.detailTaskLineHeight,
            color: Palette.textPrimary
        )
        field.frame = CGRect(x: 24, y: 0, width: 336, height: Typography.detailTaskLineHeight)
        addSubview(field)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }
}

/// 1 px horizontal dashed divider for the detail pane «Подзадачи» header.
private final class DashedDividerView: NSView {
    private let color: RGBA

    init(color: RGBA) {
        self.color = color
        super.init(frame: .zero)
        wantsLayer = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        let path = NSBezierPath()
        let y = bounds.midY
        path.move(to: NSPoint(x: 0, y: y))
        path.line(to: NSPoint(x: bounds.width, y: y))
        path.lineWidth = bounds.height
        path.setLineDash([4, 4], count: 2, phase: 0)
        color.nsColor.setStroke()
        path.stroke()
    }
}
