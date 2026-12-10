import AppKit
import YattFFIBindings
import YattUI

/// App delegate: opens the Rust core and hosts the board window. All window
/// structure lives in `MainWindowFactory`; this type only owns the data side
/// (core lifetime, flush debounce) and the app menu.
@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var scene: MainWindowFactory.Scene?
    private(set) var core: Core?
    private(set) var store: BoardStore?
    private let listener = CoreListenerBridge()
    private var flushTimer: Timer?

    func applicationDidFinishLaunching(_ notification: Notification) {
        // The mock is a dark window; the board paints its own colors, but the
        // native inspector glass, glass buttons and menus must be dark too.
        NSApp.appearance = NSAppearance(named: .darkAqua)
        installMainMenu()

        let support = FileManager.default.urls(
            for: .applicationSupportDirectory,
            in: .userDomainMask
        )[0]
        let dataDir = support.appendingPathComponent("Yatt", isDirectory: true).path

        let core = try! Core.open(dataDir: dataDir, listener: listener)
        let store = BoardStore(core: core)
        listener.onColumnsChanged = { [weak self, weak store] columns in
            store?.reload(columns: columns)
            self?.scheduleFlush()
        }

        self.core = core
        self.store = store

        let scene = MainWindowFactory.make(store: store)
        scene.board.onTaskTap = { [weak scene] in scene?.showInspector() }
        self.scene = scene
        scene.show()
    }

    func applicationWillTerminate(_ notification: Notification) {
        flushTimer?.invalidate()
        scene?.board.flushPendingEdits()
        try? core?.flush()
        scene?.persistPaneState()
    }

    /// Debounced persistence: one write 300 ms after the last change.
    private func scheduleFlush() {
        flushTimer?.invalidate()
        flushTimer = Timer.scheduledTimer(withTimeInterval: 0.3, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                try? self?.core?.flush()
            }
        }
    }

    // MARK: - Menu

    /// Minimal native menu: the app menu (Quit) and View → «Панель задачи»
    /// (⌘⌥I), which `NSSplitViewController` handles through the responder chain.
    private func installMainMenu() {
        let mainMenu = NSMenu()

        let appItem = NSMenuItem()
        mainMenu.addItem(appItem)
        let appMenu = NSMenu()
        appMenu.addItem(
            withTitle: "О Yatt",
            action: #selector(NSApplication.orderFrontStandardAboutPanel(_:)),
            keyEquivalent: ""
        )
        appMenu.addItem(.separator())
        appMenu.addItem(
            withTitle: "Завершить Yatt",
            action: #selector(NSApplication.terminate(_:)),
            keyEquivalent: "q"
        )
        appItem.submenu = appMenu

        let viewItem = NSMenuItem()
        mainMenu.addItem(viewItem)
        let viewMenu = NSMenu(title: "Вид")
        let inspector = NSMenuItem(
            title: "Панель задачи",
            action: #selector(NSSplitViewController.toggleInspector(_:)),
            keyEquivalent: "i"
        )
        inspector.keyEquivalentModifierMask = [.command, .option]
        viewMenu.addItem(inspector)
        viewItem.submenu = viewMenu

        NSApp.mainMenu = mainMenu
    }
}
