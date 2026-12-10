#if DEBUG
import YattFFIBindings

/// Deterministic board content for `--snapshot`, written through the real
/// Rust commands into a throwaway data directory. Not used by the app.
@MainActor
enum SnapshotBoard {
    static func seed(core: Core) {
        func create(
            _ column: ColumnId,
            after: String?,
            parent: String? = nil,
            title: String
        ) -> String {
            let before = Set(core.snapshot(column: column).map(\.id))
            _ = try! core.dispatch(
                cmd: .create(column: column, after: after, parent: parent, title: title)
            )
            return core.snapshot(column: column)
                .first { !before.contains($0.id) }!
                .id
        }

        let long = "Lorem ipsum dolor something something long text"
        let parentText = "Donec id lobortis arcu, seddfasdfsadfasdfasdfsdfasfsfasdfasdf"
        let childText = "Second item that is being hisdfasdfsdfasdf"

        let first = create(.inProgress, after: nil, title: long)
        let second = create(.inProgress, after: first, title: long)
        let parent = create(.inProgress, after: second, title: parentText)
        let child = create(.inProgress, after: nil, parent: parent, title: childText)
        _ = try! core.dispatch(cmd: .toggle(id: child))

        let reviewFirst = create(.review, after: nil, title: long)
        _ = create(.review, after: reviewFirst, title: long)
    }
}
#endif
