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
        // Light and dark themes follow the system (owner decision 2026-12-11,
        // part 3); every color is a semantic system color, no forced look.
        installMainMenu()

        let support = FileManager.default.urls(
            for: .applicationSupportDirectory,
            in: .userDomainMask
        )[0]
        let dataDir = support.appendingPathComponent("Yatt", isDirectory: true).path

        let core = try! Core.open(dataDir: dataDir, listener: listener)
        let store = BoardStore(core: core, listener: listener)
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

    /// Phase 3b: the «Переносить выполненные в „Готово“» checkbox. The item
    /// target is `self` (no editor needed), so validation syncs the checkmark
    /// with the setting on every menu open.
    @objc func toggleAutoMoveDone(_ sender: NSMenuItem) {
        guard let store else { return }
        let enabled = !store.autoMoveDone
        do {
            try store.dispatch([.setAutoMoveDone(enabled: enabled)])
        } catch {
            NSSound.beep()
        }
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

        // Phase 3b: the native «Задача» menu. Task items target nil — the
        // responder chain delivers them to the focused column editor; the
        // settings checkbox targets this delegate. `validateMenuItem` in the
        // editor (and here for the checkbox) disables what cannot run.
        let taskItem = NSMenuItem()
        mainMenu.addItem(taskItem)
        let taskMenu = NSMenu(title: "Задача")
        for item in TaskMenu.makeTaskItems(target: nil) {
            taskMenu.addItem(item)
        }
        taskMenu.addItem(.separator())
        taskMenu.addItem(TaskMenu.makeSettingsItem(target: self))
        taskItem.submenu = taskMenu

        NSApp.mainMenu = mainMenu
    }

    /// Keep the settings checkmark in sync every time the menu opens.
    func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        guard menuItem.action == #selector(toggleAutoMoveDone(_:)) else { return false }
        menuItem.state = store?.autoMoveDone == true ? .on : .off
        return true
    }
}
