import Foundation
import YattFFIBindings

@testable import YattApp

/// The FFI `Core` is a per-process singleton («core already open»), so every
/// integration test class shares one `BoardStore` on one temporary data
/// directory. Each test cleans the board in `tearDown`.
@MainActor
enum SharedBoardFixture {
    private static var _store: BoardStore?

    static var store: BoardStore {
        if let _store { return _store }
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("YattSharedBoard-\(UUID().uuidString)", isDirectory: true)
        try! FileManager.default.createDirectory(
            at: directory, withIntermediateDirectories: true
        )
        let core = try! Core.open(dataDir: directory.path, listener: CoreListenerBridge())
        let store = BoardStore(core: core)
        _store = store
        return store
    }

    /// Deletes every task in every column.
    static func clearBoard() {
        for column in ColumnId.all {
            let rows = store.snapshot(column)
            if !rows.isEmpty {
                try? store.dispatch([.delete(ids: rows.map(\.id))])
            }
        }
    }

    static func create(_ title: String, in column: ColumnId = .backlog) {
        try? store.dispatch([
            .create(column: column, after: nil, parent: nil, title: title)
        ])
    }
}
