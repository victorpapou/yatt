import YattFFIBindings

/// The only things that differ between board columns. `ColumnView` renders
/// every column from one template driven by this value, and the board builds
/// the columns in a loop over `ColumnId.all`: adding or reordering a column
/// changes the table below and the `ColumnId` enum, never the layout code.
///
/// Which tasks fall into a column is *not* presentation: that rule lives in
/// the Rust core (a task's column is its status). The placeholder line is the
/// one per-column UI rule the mock has, kept here next to the title and icon.
public struct ColumnPresentation: Equatable, Sendable {
    public let id: ColumnId
    public let title: String
    /// SF Symbol name from `design/tokens.md` §2 (owner 2026-12-12: все
    /// иконки — нативные SF Symbols через `NSImage(systemSymbolName:)`,
    /// PUA-кодпоинты удалены — кодпоинты зависят от установленного шрифта).
    public let symbol: String
    /// The virtual «Type new task» line, shown only by the first column.
    public let showsPlaceholder: Bool

    public init(id: ColumnId, title: String, symbol: String, showsPlaceholder: Bool) {
        self.id = id
        self.title = title
        self.symbol = symbol
        self.showsPlaceholder = showsPlaceholder
    }
}

/// Column presentation helpers on top of the FFI `ColumnId`. The Rust core is
/// the only owner of columns and tasks; Swift keeps no model of its own.
public extension ColumnId {
    /// The board template, in display order: one row per column, everything
    /// that differs between columns in one place. Titles are verbatim from
    /// `design/tokens.md` §2; the fourth icon is the owner's placeholder
    /// (`checkmark.circle` — the mock has no fourth icon, подтверждено
    /// владельцем 2026-12-12), rendered exactly like the three mock icons.
    static let presentations: [ColumnPresentation] = [
        ColumnPresentation(
            id: .backlog,
            title: "Бэклог",
            symbol: SymbolName.tray,
            showsPlaceholder: true
        ),
        ColumnPresentation(
            id: .inProgress,
            title: "В работе",
            symbol: SymbolName.hammer,
            showsPlaceholder: false
        ),
        ColumnPresentation(
            id: .review,
            title: "На ревью",
            symbol: SymbolName.eyes,
            showsPlaceholder: false
        ),
        ColumnPresentation(
            id: .done,
            title: "Готово",
            symbol: SymbolName.checkmarkCircle,
            showsPlaceholder: false
        ),
    ]

    /// Display order on the board, derived from the template.
    static let all: [ColumnId] = presentations.map(\.id)

    var index: Int {
        Self.all.firstIndex(of: self) ?? 0
    }

    /// The template row for this column.
    var presentation: ColumnPresentation {
        Self.presentations[index]
    }
}
