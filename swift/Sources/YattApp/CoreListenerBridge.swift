import AppKit
import YattFFIBindings

/// Swift side of the UniFFI `CoreListener` callback. Rust calls this on the
/// thread that dispatched the command (always the main thread here); the
/// board view is reloaded through `onColumnsChanged`.
final class CoreListenerBridge: CoreListener, @unchecked Sendable {
    var onColumnsChanged: (() -> Void)?

    func columnsChanged(columns: [ColumnId], version: UInt64, origin: UInt64?) {
        DispatchQueue.main.async { [weak self] in
            self?.onColumnsChanged?()
        }
    }
}
