import AppKit

/// Palette — semantic system colors of macOS (decision of the owner from
/// 2026-12-11, AGENTS.md §6 p.10): light and dark themes are taken from the
/// system, there are no own hex values. Correspondence "token → system color"
/// and difference from Sketch — docs/DESIGN-SYNC.md (part 3).
public enum Palette {
    public static let windowBG = NSColor.windowBackgroundColor
    public static let contentBG = NSColor.controlBackgroundColor
    public static let paneBorder = NSColor.separatorColor
    public static let divider = NSColor.separatorColor
    public static let dividerStrong = NSColor.separatorColor
    public static let textPrimary = NSColor.labelColor
    /// Sketch «Картинка»: the thin dark line just outside the image (#121212).
    public static let imageHair = NSColor(srgbRed: 0x12 / 255, green: 0x12 / 255, blue: 0x12 / 255, alpha: 1)
    /// Sketch «Картинка»: the light rim inside the image edge (#ffffff40).
    public static let imageRim = NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 0x40 / 255)
    public static let textTitle = NSColor.labelColor
    public static let textSecondary = NSColor.tertiaryLabelColor
    /// Sketch: placeholder "Type new task" (7C85A125, `#8a8a8a`).
    public static let textPlaceholder = NSColor.placeholderTextColor
    public static let handle = NSColor.tertiaryLabelColor
    /// Nesting connector: the system separator (Sketch `#262626` in dark).
    /// It is translucent, and consecutive child connectors share their
    /// vertical segment, so drawn as-is they double-darken (owner
    /// 2026-12-11: «сделай непрозрачной, некрасиво наслаивается»). Draw it
    /// through `opaqueTreeLine(over:)`, which composites it with the board
    /// background once and returns an opaque color.
    public static let treeLine = NSColor.separatorColor

    /// `treeLine` composited over `background` in the current appearance.
    /// Call inside `performAsCurrentDrawingAppearance` (a drawing method) so
    /// the dynamic system colors resolve for the right theme.
    public static func opaqueTreeLine(over background: NSColor = contentBG) -> NSColor {
        guard let foreground = treeLine.usingColorSpace(.sRGB),
              let backdrop = background.usingColorSpace(.sRGB)
        else { return treeLine }
        let alpha = foreground.alphaComponent
        return NSColor(
            srgbRed: foreground.redComponent * alpha + backdrop.redComponent * (1 - alpha),
            green: foreground.greenComponent * alpha + backdrop.greenComponent * (1 - alpha),
            blue: foreground.blueComponent * alpha + backdrop.blueComponent * (1 - alpha),
            alpha: 1
        )
    }
    public static let checkboxOn = NSColor.controlAccentColor
    /// Checkmark on a filled checkbox — as in the system checkbox (white).
    public static let checkmark = NSColor.alternateSelectedControlTextColor
    /// Interior of an unchecked checkbox. Owner-approved exception to the
    /// «system colors only» rule: a custom dynamic color via
    /// `NSColor(name:dynamicProvider:)` (the only such token). History:
    /// 2026-12-11 Sketch had `#121212` on dark / white on light; 2026-12-12
    /// (фаза 4d) that was pinned as the token. Later on 2026-12-12 the owner
    /// rejected both Sketch values — dark `#121212` sits *below* the column
    /// background `#1E1E1E` (must be lighter) and light `#FFFFFF` is invisible
    /// on the near-white column — and delegated the choice («подбери фон для
    /// нее пж»). Picked: dark `#333333` — noticeably lighter than the column
    /// background `#1E1E1E`, the same quiet neutral plate tone the mock uses
    /// for the header capsule fill; light `#E6E6E6` — clearly visible on the
    /// white column and ≈ what `NSColor.systemFill` resolves to over white
    /// (≈228), i.e. the system's own quiet fill, not an accent.
    /// `Type new task`'s placeholder stays fill-less.
    public static let checkboxOffFill = NSColor(name: nil) { appearance in
        switch appearance.bestMatch(from: [.aqua, .darkAqua, .vibrantLight, .vibrantDark]) {
        case .darkAqua, .vibrantDark:
            return NSColor(srgbRed: 0x33 / 255.0, green: 0x33 / 255.0, blue: 0x33 / 255.0, alpha: 1) // rgb(51, 51, 51)
        default:
            return NSColor(srgbRed: 0xE6 / 255.0, green: 0xE6 / 255.0, blue: 0xE6 / 255.0, alpha: 1) // rgb(230, 230, 230)
        }
    }
    /// Live Sketch: both Active/False and Inactive/False use `#4D4D4D`
    /// (1.5 Inside), so both borders map to the same system color.
    public static let checkboxOffBorder = NSColor.tertiaryLabelColor
    public static let checkboxInactiveBorder = NSColor.tertiaryLabelColor
    public static let dragCardBG = NSColor.controlBackgroundColor
    public static let dragCardBorder = NSColor.separatorColor
    public static let dropPreviewBG = NSColor.quaternarySystemFill
    /// Flat fill of round header buttons (Sketch `#333333` ≈ systemFill in dark).
    public static let capsuleFill = NSColor.systemFill
    /// Glyphs inside the glass capsules (Sketch: text_primary @ 60 %).
    public static let glyphPrimary60 = NSColor.secondaryLabelColor
    /// The pomodoro chevron (Sketch: text_primary @ 30 %).
    public static let glyphPrimary30 = NSColor.tertiaryLabelColor
    /// Header button glyphs (phase 4d, owner 2026-12-12: «на тон светлее» —
    /// secondary → label, tertiary → secondary). The inspector keeps
    /// `glyphPrimary60`.
    public static let headerGlyph = NSColor.labelColor
    /// The 🍅 chevron — one tone lighter as well (owner 2026-12-12).
    public static let headerGlyphMuted = NSColor.secondaryLabelColor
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
    public static let paneWidth: CGFloat = 400
    /// Owner decision (2026-12-11): the pane drags between 350 and 600 pt
    /// (владелец: «минимум 350, максимум 600»); AGENTS.md §1.
    public static let paneMinWidth: CGFloat = 350
    public static let paneMaxWidth: CGFloat = 600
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
    /// Sketch: первый ряд на y=8 в Stack 2 (E23DAE5F) внутри Scroll View —
    /// верхний отступ списка 8 (было 12 до правки 2026-12-11).
    /// 2026-12-12: «py можно сильно больше у колонки» — 24 (was 8).
    public static let listPadY: CGFloat = 24
    public static let listInnerPadX: CGFloat = 4
    public static let rowGap: CGFloat = 4
    public static let rowPadX: CGFloat = 8
    /// Sketch: Stack 3 ряда на y=8 (Basic 6C325A2F 276×40 = 8+24+8).
    public static let rowPadY: CGFloat = 8
    public static let checkboxSize: CGFloat = 16
    public static let checkboxRadius: CGFloat = 4
    /// Sketch: рамка чекбокса 1.5 Inside (BB52AB61, DC7F33F1).
    public static let checkboxBorderWidth: CGFloat = 1.5
    public static let rowTextGap: CGFloat = 8
    public static let nestingStep: CGFloat = 24
    /// Единый зазор между всеми соседними строками списка: карточка→карточка,
    /// родитель→первая подзадача, подзадача→подзадача — одинаковый (владелец
    /// 2026-12-12: «давай 8 попробуем», затем «между основными тоже нужно
    /// делать 8. между всеми», после просмотра демо — «давай 12 везде да»).
    /// Отклонение от Sketch: в макете между карточками rowPadY 8 + rowGap 4
    /// + rowPadY 8 = 20; решение владельца перекрывает макет.
    /// 2026-12-12 later: «дай больше py и gap между задачами» — 16, then
    /// «gap чуть чуть больше» — 20.
    public static let rowSpacing: CGFloat = 20
    /// Sketch Check States → Image: the images sit under the text after a gap
    /// of 10 in a stack with 4 pt padding top and bottom (64 high).
    public static let imageGap: CGFloat = 10
    public static let imageStackHeight: CGFloat = 56
    public static let imageStackPad: CGFloat = 4
    /// Sketch Image: one image 120×56, radius 12, 2 pt border in the card colour.
    public static let imageSingleSize = CGSize(width: 120, height: 48)
    public static let imageRadius: CGFloat = 12
    /// Sketch «Картинка» (2026-12-12): three borders, bottom to top — 2 pt
    /// Outside in the window fill (#1e1e1e), 0.5 pt Outside #121212, 1 pt
    /// Inside white 25% (#ffffff40); all Normal blend.
    public static let imageBorderWidth: CGFloat = 2
    public static let imageHairWidth: CGFloat = 0.5
    public static let imageRimWidth: CGFloat = 1
    /// Sketch Image Copy: three and more images as a stack of 82×40, radius 8,
    /// front one straight, the others turned +6° and −5°.
    public static let imageStackSize = CGSize(width: 70, height: 34)
    public static let imageStackRadius: CGFloat = 8
    /// Gap-plus-stack height added under a task that has images.
    public static var imageBlockHeight: CGFloat { imageGap + imageStackHeight }
    /// Sketch: линия дерева на x=20 от края ряда (Path AB20B530: x=7.5+0.5
    /// в контейнере на x=12) — центр чекбокса родительского уровня.
    public static let treeLineXFromRow: CGFloat = 20
    /// Sketch: линия дерева 1 px, Center (Path AB20B530).
    public static let treeLineWidth: CGFloat = 1

    public static let hairline: CGFloat = 0.67
    public static let divider: CGFloat = 1

    public static let cardRadius: CGFloat = 12

    /// Detail pane, pane-local (the pane starts at window x = width − 400).
    public static let paneContentX: CGFloat = 24
    public static let paneContentTop: CGFloat = 12
    /// The page column: at most this wide, centred in a wider pane.
    public static let paneContentMaxWidth: CGFloat = 560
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

    /// Sketch 2026-12-11: тексты задач 15 pt / lh 24 (07134F0B, AA6A30A3 —
    /// Subheadline из shared-стиля «Apple iOS 27 UI Kit»; fontSize через
    /// API не читается, размер по имени стиля). Прежнее 14/20 мерилось по
    /// устаревшему PNG.
    public static let taskSize: CGFloat = 15
    public static let taskLineHeight: CGFloat = 24

    /// Sketch: Title Copy (F4499DA3) 15 pt / lh 20, `#ffffff40`.
    public static let columnTitleSize: CGFloat = 15
    public static let columnTitleLineHeight: CGFloat = 24

    /// Sketch: плейсхолдер «Type new task» (7C85A125) 15 pt / lh 24.
    public static let placeholderSize: CGFloat = 15
    public static let placeholderLineHeight: CGFloat = 24

    public static let detailTitleSize: CGFloat = 22
    public static let detailTitleLineHeight: CGFloat = 28

    public static let detailSectionSize: CGFloat = 15
    public static let detailSectionLineHeight: CGFloat = 22

    public static let detailTaskSize: CGFloat = 15
    public static let detailTaskLineHeight: CGFloat = 22

    /// Глиф чекбокса — нативный SF Symbol `checkmark` (`tokens.md` §2,
    /// рамка 14×14 в (1,1) у 16×16). Sketch: чернила глифа 10×9.5 pt;
    /// weight **medium** задал владелец (2026-12-12 — в Sketch вес слоя не
    /// читается). Point size 11 даёт чернила 9.5×9.4 — как прежний PUA-рендер
    /// и в пределах 1 px @2x от Sketch (12 pt давало бы 10.4×10.25).
    public static let checkmarkSymbolSize: CGFloat = 11
    /// Native toolbar icons for the 36 × 36 glass capsules: the same SF
    /// Symbols as the PUA code points in `tokens.md` §2, drawn through
    /// `NSImage(systemSymbolName:)` at regular weight. Measured on macOS 27
    /// (Reminders titlebar, same 36 pt glass circles: magnifier ink
    /// 16 × 16.5, sidebar 19.5 × 15; play in an NSToolbar item 14.5 × 16.5).
    /// The point sizes below reproduce those ink boxes. PUA *text* glyphs
    /// carry the heavier text-style design (owner 2026-12-11: «иконки в
    /// тулбаре жирнее чем нативные»), so the toolbar takes the native path.
    public static let toolbarSearchIconSize: CGFloat = 17
    public static let toolbarPlayIconSize: CGFloat = 20
    public static let toolbarPaneIconSize: CGFloat = 17
    public static let toolbarCloseIconSize: CGFloat = 17.5
    /// The mock's 8 pt `chevron.down`, now the native SF Symbol
    /// (`NSImage(systemSymbolName:)`). Weight **semibold** задал владелец
    /// (2026-12-12 — в Sketch вес слоя не читается). Чернила 7×4.1 pt —
    /// в пределах 1 px @2x от прежних PUA (6.5×3.7) и системного шеврона.
    public static let chevronSize: CGFloat = 8
    public static let pomodoroSize: CGFloat = 15
    /// Column header icons: native SF Symbols (`tokens.md` §2: tray, hammer,
    /// eyes; «Готово» — `checkmark.circle`, решение владельца) instead of
    /// PUA text (owner 2026-12-12: «Переведи все иконки с PUA-кодпоинтов на
    /// нативные SF Symbols»). Point size 15 — из `tokens.md` §2; weight
    /// **regular** — из имени shared-стиля слоёв «08 Subheadline/1 Default»
    /// (вариант Default = Regular; fontWeight через Sketch API не читается).
    /// Чернила @15 regular: tray 17.25×12.5, hammer 18×18.5, eyes 17.9×14,
    /// circle 15×15 — против прежних PUA 17×12.5 / 18.5×17.5 / 17×13
    /// (hammer/eyes выше на 1 pt — отклонение зафиксировано в отчёте).
    public static let columnIconSymbolSize: CGFloat = 15
    /// Every header icon is a 15 pt glyph in a 16 × 16 box. The label's ink
    /// sits below the line box centre (AppKit pins single-line text low), so
    /// the title is lifted by this one amount to share the icon's centre line
    /// (owner 2026-12-11: «лейбл колонки сдвинут ниже центра, центрируй его
    /// с иконкой по Y»). The header is a plain (unflipped) `NSView`, so a
    /// larger frame y moves the title up.
    public static let columnTitleInkLift: CGFloat = 2.5
}

/// Interface strings, verbatim from the Sketch mock. Column titles live in
/// `ColumnId.presentations` — the column template — not here.
public enum Strings {
    public static let appTitle = "Мои задачи"
    /// Sketch: «Type new task» (7C85A125) — без многоточия.
    public static let placeholder = "Type new task"
    /// Hint on a task line with no text (owner 2026-12-12).
    public static let emptyTaskHint = "Что будем делать"
    public static let subtasks = "Подзадачи"
}

/// SF Symbol names. The glyphs are the system font's symbols, never bundled art.
public enum SymbolName {
    public static let tray = "tray"
    public static let hammer = "hammer"
    public static let eyes = "eyes"
    public static let checkmark = "checkmark"
    /// DESIGN-TODO: the fourth column icon is not in the sketch; the owner
    /// chose «чекбокс в кружке» (2026-12-11) and confirmed the
    /// `checkmark.circle` name in the conversion task (2026-12-12).
    public static let checkmarkCircle = "checkmark.circle"
    public static let magnifyingglass = "magnifyingglass"
    public static let playFill = "play.fill"
    public static let pauseFill = "pause.fill" // phase 4c: the running state (DESIGN-TODO)
    /// Phase 4d (owner 2026-12-12): while the pomodoro runs, its own header
    /// button shows cancel (stop) instead of the pause. DESIGN-TODO: the
    /// «идёт»/«пауза»/«стоп» states of the header buttons are not in the
    /// sketch; SF Symbols are the temporary stand-in, like play/pause.
    public static let stopFill = "stop.fill"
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
