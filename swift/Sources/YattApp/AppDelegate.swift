import AppKit
import YattFFIBindings
import YattUI

/// App delegate: opens the Rust core and hosts the phase-1 board window.
/// The board itself is still static; `Core` is opened so the data directory
/// and listener path are exercised end to end.
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var window: NSWindow?
    private(set) var core: Core?
    private let listener = CoreListenerBridge()
    private var flushTimer: Timer?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let support = FileManager.default.urls(
            for: .applicationSupportDirectory,
            in: .userDomainMask
        )[0]
        let dataDir = support.appendingPathComponent("Yatt", isDirectory: true).path

        listener.onColumnsChanged = { [weak self] in
            self?.scheduleFlush()
        }

        core = try! Core.open(dataDir: dataDir, listener: listener)

        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: Layout.windowWidth, height: Layout.windowHeight),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered,
            defer: false
        )
        window.title = "Yatt"
        window.titlebarAppearsTransparent = true
        window.titleVisibility = .hidden
        window.minSize = NSSize(width: Layout.windowMinWidth, height: Layout.windowMinHeight)
        window.center()
        window.contentView = BoardView()
        window.makeKeyAndOrderFront(nil)
        self.window = window
    }

    func applicationWillTerminate(_ notification: Notification) {
        flushTimer?.invalidate()
        try? core?.flush()
    }

    /// Debounced persistence: one write 300 ms after the last change.
    private func scheduleFlush() {
        flushTimer?.invalidate()
        flushTimer = Timer.scheduledTimer(withTimeInterval: 0.3, repeats: false) { [weak self] _ in
            try? self?.core?.flush()
        }
    }
}
