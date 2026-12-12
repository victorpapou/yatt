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
            // Deleting a parent takes its subtasks: name only the roots.
            store.reloadAll()
            let rows = store.snapshot(column).filter { $0.depth == 0 }
            if !rows.isEmpty {
                try? store.dispatch([.delete(ids: rows.map(\.id))])
            }
            store.reloadAll()
        }
    }

    /// Creates a task at the bottom of the column (explicit anchor), so test
    /// seeds read in creation order. (`Create{after: nil}` now prepends —
    /// the Backlog placeholder rule — which is not what the seeds want.)
    static func create(_ title: String, in column: ColumnId = .backlog) {
        let last = store.snapshot(column).last?.id
        try? store.dispatch([
            .create(column: column, after: last, parent: nil, title: title)
        ])
    }
}
