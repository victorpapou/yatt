import YattFFIBindings

/// Column presentation helpers on top of the FFI `ColumnId`. The Rust core is
/// the only owner of columns and tasks; Swift keeps no model of its own.
public extension ColumnId {
    /// Display order on the board: Бэклог, В работе, На ревью, Готово.
    static let all: [ColumnId] = [.backlog, .inProgress, .review, .done]

    var index: Int {
        switch self {
        case .backlog: 0
        case .inProgress: 1
        case .review: 2
        case .done: 3
        }
    }

    var title: String {
        Strings.columnTitles[index]
    }

    /// Design glyph (private-use code point from `design/tokens.md` §2).
    /// `nil` for «Готово»: the icon is not in the mock.
    var glyph: String? {
        switch self {
        case .backlog: "\u{100223}"
        case .inProgress: "\u{100644}"
        case .review: "\u{1009A7}"
        case .done: nil
        }
    }
}
