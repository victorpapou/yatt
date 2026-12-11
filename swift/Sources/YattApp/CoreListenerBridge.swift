import AppKit
import YattFFIBindings

/// Swift side of the UniFFI `CoreListener` callback. Rust calls this on the
/// thread that dispatched the command (always the main thread here); the
/// board reloads the touched columns' snapshots.
final class CoreListenerBridge: CoreListener, @unchecked Sendable {
    var onColumnsChanged: (([ColumnId]) -> Void)?
    var onPhaseFinished: ((Phase, Phase) -> Void)?

    /// Columns touched by the command(s) dispatched since `beginCapture`.
    /// Rust fires `columns_changed` synchronously on the dispatch thread
    /// before `dispatch` returns, so the caller can reload exactly the
    /// affected columns instead of all four.
    private var capturedColumns: [ColumnId]?

    func columnsChanged(columns: [ColumnId], version: UInt64, origin: UInt64?) {
        if let captured = capturedColumns {
            // Accumulate: a single dispatch may fire several events.
            capturedColumns = captured + columns.filter { !captured.contains($0) }
        }
        DispatchQueue.main.async { [weak self] in
            self?.onColumnsChanged?(columns)
        }
    }

    func phaseFinished(phase: Phase, next: Phase) {
        onPhaseFinished?(phase, next)
    }

    /// Start collecting the touched columns of one `dispatch` call.
    func beginCapture() {
        capturedColumns = []
    }

    /// Stop collecting and return the accumulated columns (empty when Rust
    /// reported no changes at all).
    func endCapture() -> [ColumnId] {
        let columns = capturedColumns ?? []
        capturedColumns = nil
        return columns
    }
}
