import AppKit
import SwiftUI

/// One design colour. Components are sRGB, exactly as in `design/tokens.md`.
public struct RGBA: Sendable {
    public let red: Double
    public let green: Double
    public let blue: Double
    public let alpha: Double

    public init(red: Double, green: Double, blue: Double, alpha: Double = 1) {
        self.red = red
        self.green = green
        self.blue = blue
        self.alpha = alpha
    }

    /// `RRGGBB` or `RRGGBBAA`, with an optional extra alpha multiplier.
    public init(hex: UInt32, alpha: Double = 1) {
        if hex > 0xFFFFFF {
            self.red = Double((hex >> 24) & 0xFF) / 255
            self.green = Double((hex >> 16) & 0xFF) / 255
            self.blue = Double((hex >> 8) & 0xFF) / 255
            self.alpha = Double(hex & 0xFF) / 255 * alpha
        } else {
            self.red = Double((hex >> 16) & 0xFF) / 255
            self.green = Double((hex >> 8) & 0xFF) / 255
            self.blue = Double(hex & 0xFF) / 255
            self.alpha = alpha
        }
    }

    public var color: Color {
        Color(.sRGB, red: red, green: green, blue: blue, opacity: alpha)
    }

    public var nsColor: NSColor {
        NSColor(srgbRed: red, green: green, blue: blue, alpha: alpha)
    }

    /// The same colour at another opacity.
    public func opacity(_ value: Double) -> RGBA {
        RGBA(red: red, green: green, blue: blue, alpha: alpha * value)
    }
}

/// Palette from `design/tokens.md` §1.
public enum Palette {
    public static let windowBG = RGBA(hex: 0x121212)
    public static let contentBG = RGBA(hex: 0x1E1E1E)
    public static let windowBorder = RGBA(hex: 0xFFFFFF, alpha: 0.20)
    public static let paneBorder = RGBA(hex: 0xFFFFFF, alpha: 0.10)
    public static let divider = RGBA(hex: 0xFFFFFF, alpha: 0.05)
    public static let dividerStrong = RGBA(hex: 0xFFFFFF, alpha: 0.10)
    public static let textPrimary = RGBA(hex: 0xFFFFFF, alpha: 0.96)
    public static let textTitle = RGBA(hex: 0xFFFFFF)
    public static let textSecondary = RGBA(hex: 0xFFFFFF, alpha: 0.25)
    public static let textPlaceholder = RGBA(hex: 0x4D4D4D)
    public static let handle = RGBA(hex: 0x4D4D4D)
    public static let treeLine = RGBA(hex: 0x262626)
    public static let checkboxOn = RGBA(hex: 0x0091FF)
    public static let checkboxOnHighlight = RGBA(hex: 0xFFFFFF, alpha: 0.05)
    public static let checkboxOffBG = RGBA(hex: 0x121212)
    public static let checkboxOffBorder = RGBA(hex: 0x4D4D4D)
    public static let checkboxInactiveBorder = RGBA(hex: 0x262626)
    public static let dragCardBG = RGBA(hex: 0x1E1E1E)
    public static let dragCardBorder = RGBA(hex: 0xFFFFFF, alpha: 0.10)
    public static let dropPreviewBG = RGBA(hex: 0xFFFFFF, alpha: 0.02)
    /// Measured fill of the round header buttons in `board@2x.png` (§1 note:
    /// «#333333 over #1e1e1e»). Flat fill — user decision: no glass here.
    public static let capsuleFill = RGBA(hex: 0x333333)

    /// `text_primary` at 60 %: the glyphs inside the glass capsules.
    public static let glyphPrimary60 = RGBA(hex: 0xFFFFFF, alpha: 0.96 * 0.60)
    /// `text_primary` at 30 %: the pomodoro chevron.
    public static let glyphPrimary30 = RGBA(hex: 0xFFFFFF, alpha: 0.96 * 0.30)
}

/// Geometry from `design/tokens.md` §3–§6.
public enum Layout {
    /// Owner decision (AGENTS.md §1): default 1280 × 800, minimum 800 × 600.
    public static let windowWidth: CGFloat = 1280
    public static let windowHeight: CGFloat = 800
    /// DESIGN-TODO: the sketch does not specify a minimum window size.
    public static let windowMinWidth: CGFloat = 800
    public static let windowMinHeight: CGFloat = 600
    public static let windowRadius: CGFloat = 16

    public static let titlebarHeight: CGFloat = 52
    public static let headerHeight: CGFloat = 44
    public static let columnHeaderHeight: CGFloat = 52
    public static let columnMinWidth: CGFloat = 300
    public static let columnCount: Int = 4
    public static let paneWidth: CGFloat = 400
    /// Owner requirement (phase 1.5): the pane drags between 320 and 560 pt.
    public static let paneMinWidth: CGFloat = 320
    public static let paneMaxWidth: CGFloat = 560
    public static let paneBottomBarHeight: CGFloat = 52

    public static let trafficLightLeft: CGFloat = 18
    public static let trafficLightCenterY: CGFloat = 26
    public static let trafficLightSize: CGFloat = 14
    public static let trafficLightGap: CGFloat = 9

    public static let titleLeft: CGFloat = 24
    public static let titleWidth: CGFloat = 197
    public static let titleGap: CGFloat = 16
    public static let headerButtonTop: CGFloat = 6
    public static let headerPlayLeft: CGFloat = 237
    public static let headerPomodoroLeft: CGFloat = 281
    public static let headerButtonHeight: CGFloat = 36
    public static let playWidth: CGFloat = 36
    public static let pomodoroWidth: CGFloat = 58
    public static let buttonGap: CGFloat = 8

    public static let titlebarItemTop: CGFloat = 8
    public static let titlebarItemSize: CGFloat = 36
    public static let titlebarTrailing: CGFloat = 8
    public static let paneToggleLeft: CGFloat = 8
    public static let paneCloseRight: CGFloat = 8

    public static let columnHeaderPadX: CGFloat = 24
    public static let columnIconBox: CGFloat = 16
    public static let columnIconGap: CGFloat = 8

    public static let listPadX: CGFloat = 12
    public static let listPadY: CGFloat = 12
    public static let listInnerPadX: CGFloat = 4
    public static let rowGap: CGFloat = 4
    public static let rowPadX: CGFloat = 8
    public static let rowPadY: CGFloat = 6
    public static let checkboxSize: CGFloat = 16
    public static let checkboxRadius: CGFloat = 4
    public static let rowTextGap: CGFloat = 8
    public static let nestingStep: CGFloat = 24

    public static let hairline: CGFloat = 0.67
    public static let divider: CGFloat = 1

    public static let cardRadius: CGFloat = 12

    /// Detail pane, pane-local (the pane starts at window x = width − 400).
    public static let paneContentX: CGFloat = 24
    public static let paneContentTop: CGFloat = 12
    /// Gap between the pane titlebar buttons (8…44) and the detail content
    /// (64): derived from the mock, independent of the native titlebar height.
    public static let paneTitlebarClearance: CGFloat = 20
    public static let paneTitleWidth: CGFloat = 352
    public static let paneTitleHeight: CGFloat = 84
    public static let paneSectionHeight: CGFloat = 54
    public static let paneSectionDividerX: CGFloat = 87
    public static let paneSectionDividerWidth: CGFloat = 279
    public static let paneSubtaskListTop: CGFloat = 16
    public static let paneSubtaskIndent: CGFloat = 3
    public static let paneSubtaskRowHeight: CGFloat = 22
}

/// Typography from `design/tokens.md` §2.
public enum Typography {
    public static let appTitleSize: CGFloat = 34
    public static let appTitleLineHeight: CGFloat = 41
    public static let appTitleWeight: NSFont.Weight = .bold

    /// Measured on `board@2x.png`; documented as a deviation in
    /// `docs/technical-spec.md` (the Sketch table says 15).
    public static let taskSize: CGFloat = 14
    public static let taskLineHeight: CGFloat = 20

    public static let columnTitleSize: CGFloat = 14
    public static let columnTitleLineHeight: CGFloat = 20

    public static let placeholderSize: CGFloat = 14
    public static let placeholderLineHeight: CGFloat = 20

    public static let detailTitleSize: CGFloat = 22
    public static let detailTitleLineHeight: CGFloat = 28

    public static let detailSectionSize: CGFloat = 15
    public static let detailSectionLineHeight: CGFloat = 22

    public static let detailTaskSize: CGFloat = 15
    public static let detailTaskLineHeight: CGFloat = 22

    public static let columnIconSize: CGFloat = 14
    public static let buttonIconSize: CGFloat = 13
    public static let chevronSize: CGFloat = 8
    public static let checkmarkSize: CGFloat = 12
    public static let pomodoroSize: CGFloat = 15
}

/// Interface strings, verbatim from the Sketch mock.
public enum Strings {
    public static let appTitle = "Мои задачи"
    public static let columnTitles = ["Бэклог", "В работе", "На ревью", "Готово"]
    public static let placeholder = "Type new task…"
    public static let subtasks = "Подзадачи"
}

/// SF Symbol names. The glyphs are the system font's symbols, never bundled art.
public enum SymbolName {
    public static let tray = "tray"
    public static let hammer = "hammer"
    public static let eyes = "eyes"
    /// DESIGN-TODO: the fourth column icon is not in the sketch.
    public static let checkmark = "checkmark"
    public static let magnifyingglass = "magnifyingglass"
    public static let playFill = "play.fill"
    public static let chevronDown = "chevron.down"
    public static let xmark = "xmark"
    public static let sidebar = "sidebar.left"
    /// The pomodoro glyph in the Sketch mock is the Apple Color Emoji.
    public static let tomato = "🍅"
}

/// Line spacing that turns the system font's natural leading into the
/// exact line height from the design.
public func designLineSpacing(size: CGFloat, lineHeight: CGFloat) -> CGFloat {
    let font = NSFont.systemFont(ofSize: size)
    let natural = font.ascender - font.descender + font.leading
    return max(0, lineHeight - natural)
}
