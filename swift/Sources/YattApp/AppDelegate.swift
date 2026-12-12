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

    // Phase 4c: the timer engine, the menu-bar item, the notifications and
    // the two menus/windows around them.
    private var engine: TimerEngine?
    private var statusBar: StatusBarTimer?
    private let notifications = PomodoroNotifications()
    /// The v1 durations popover (GlassMenu + DurationPicker), created lazily
    /// once, as v1 keeps it for the app's lifetime (the quirk: the drums are
    /// not re-synced from the settings window afterwards).
    private var durationsPopover: (menu: GlassMenu, picker: DurationPicker)?
    private var settingsWindow: SettingsWindow?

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
            self?.refreshPane()
            self?.scheduleFlush()
        }

        self.core = core
        self.store = store

        let scene = MainWindowFactory.make(store: store)
        scene.board.onTaskTap = { [weak self, weak scene] id in
            self?.paneTaskId = id
            self?.refreshPane()
            scene?.showInspector()
        }
        self.scene = scene
        scene.pane.onRename = { [weak self, weak store] title in
            guard let id = self?.paneTaskId else { return }
            _ = try? store?.dispatch([.rename(id: id, title: title)])
        }
        scene.show()

        setUpTimer(core: core, store: store, scene: scene)
    }

    func applicationWillTerminate(_ notification: Notification) {
        flushTimer?.invalidate()
        scene?.board.flushPendingEdits()
        try? core?.flush()
        scene?.persistPaneState()
    }

    // MARK: - Timer (phase 4c)

    /// Wires the tick engine, the header buttons, the status bar item, the
    /// chevron menu, the notifications and the settings window.
    private func setUpTimer(core: Core, store: BoardStore, scene: MainWindowFactory.Scene) {
        let engine = TimerEngine(core: core)
        self.engine = engine
        engine.onStateChanged = { [weak self] state in
            self?.timerStateChanged(state)
        }

        let statusBar = StatusBarTimer(engine: engine)
        self.statusBar = statusBar
        statusBar.onOpenWindow = { [weak self] in self?.showMainWindow() }
        statusBar.onPauseResume = { [weak self] in self?.dispatchTimer(.timerStartPause) }
        statusBar.onStop = { [weak self] in self?.dispatchTimer(.timerStop) }
        statusBar.onSkip = { [weak self] in self?.dispatchTimer(.timerSkip) }
        statusBar.onTaskTap = { [weak self] taskId in self?.focusTask(taskId) }

        notifications.registerCategories()
        listener.onPhaseFinished = { [weak self] phase, next in
            self?.notifications.phaseFinished(phase: phase, next: next)
        }
        notifications.onStartPhase = { [weak self] target in
            self?.startPhaseIfPaused(target)
        }
        notifications.onSkip = { [weak self] in self?.dispatchTimer(.timerSkip) }
        notifications.onOpenWindow = { [weak self] in self?.showMainWindow() }

        // The header buttons (owner phase 4c): ▶ starts the stopwatch or
        // pauses/resumes; 🍅 starts or pauses the pomodoro; the chevron
        // opens the durations menu.
        scene.board.onPlay = { [weak self] in
            self?.dispatchTimer(playButtonCommand(self?.engine?.lastState))
        }
        // Phase 4d (owner 2026-12-12): while the pomodoro runs, its own
        // button cancels it (stop → Idle, outcome Abandoned) instead of
        // pausing — the pause of the running phase belongs to ▶.
        scene.board.onPomodoro = { [weak self] in
            self?.dispatchTimer(pomodoroButtonCommand(self?.engine?.lastState))
        }
        scene.board.onPomodoroMenu = { [weak self] in self?.showDurationsPopover() }
        // The search is the filter (v1 SetFilter): every keystroke narrows
        // the board, an empty field shows everything again.
        scene.board.onSearchText = { [weak self] in self?.applySearchFilter($0) }

        settingsWindow = SettingsWindow()
        settingsWindow?.onTimerSettings = { [weak self] settings in
            self?.dispatchTimer(.setTimerSettings(settings: settings))
        }
        settingsWindow?.onWorkingColumn = { [weak self] column in
            self?.dispatchTimer(.setWorkingColumn(column: column))
        }

        engine.start()

        // Dev aid (v1 `YATT_PICKER`): open the durations popover on its own
        // for hover tests.
        if ProcessInfo.processInfo.environment["YATT_PICKER"] != nil {
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.0) { [weak self] in
                self?.showDurationsPopover()
            }
        }
    }

    /// Publishes a timer state to the header and the status bar. The state
    /// change is also the moment to ask for the notification permission
    /// (owner phase 4c: at the first timer run).
    private func timerStateChanged(_ state: TimerState) {
        scene?.board.updateTimerState(state)
        if state.isRunning {
            notifications.requestAuthorizationIfNeeded()
        }
        statusBar?.update(state: state, tasks: statusTasks(state: state))
    }

    /// The status menu's task rows: the tracked tasks of the working column
    /// with their time; when nothing is tracked, all of the column's
    /// top-level tasks (v1 rule).
    private func statusTasks(state: TimerState) -> [StatusBarTimer.TaskRow] {
        guard let store else { return [] }
        let column = store.settings.workingColumn
        let top = store.snapshot(column).filter { $0.parent == nil }
        let active = Set(state.activeTaskIds)
        let rows = top.filter { active.contains($0.taskId) }
        let chosen = rows.isEmpty ? top : rows
        return chosen.map {
            StatusBarTimer.TaskRow(
                taskId: $0.taskId,
                title: $0.title,
                totalMs: store.taskTime(taskId: $0.taskId)
            )
        }
    }

    /// One timer command through the store, then an immediate engine
    /// refresh so the header and the status bar react at once.
    private func dispatchTimer(_ command: Command) {
        guard let store else { return }
        do {
            try store.dispatch([command])
        } catch {
            NSSound.beep()
        }
        engine?.refresh(force: true)
    }

    /// The notification's «Начать перерыв» / «Начать работу» (owner fix
    /// 2026-12-12): starts the announced phase only if it is not running —
    /// never pauses.
    private func startPhaseIfPaused(_ target: Phase) {
        guard let engine, let current = engine.lastState,
              let command = phaseStartCommand(current: current, target: target)
        else { return }
        dispatchTimer(command)
    }

    private func applyTimerSettings(_ change: (inout TimerSettings) -> Void) {
        guard let store else { return }
        var settings = store.settings.timer
        change(&settings)
        dispatchTimer(.setTimerSettings(settings: settings))
    }

    /// The search text narrows the board (v1 `Filter.text`: trim, blank = no
    /// filter). The snapshots stay whole — the Swift layer filters the rows.
    private func applySearchFilter(_ text: String) {
        scene?.board.setFilter(text)
    }

    /// Opens (or closes) the v1 durations popover under the 🍅 pill. The
    /// picker carries only the two drums and «Настройки помидора…» — as in
    /// v1, the long-break rules live in the settings.
    private func showDurationsPopover() {
        guard let store, let scene else { return }
        if durationsPopover == nil {
            let picker = DurationPicker(
                workMinutes: store.settings.timer.workSecs / 60,
                breakMinutes: store.settings.timer.shortBreakSecs / 60
            )
            picker.onDurations = { [weak self] work, breakMin in
                self?.applyTimerSettings {
                    $0.workSecs = work * 60
                    $0.shortBreakSecs = breakMin * 60
                }
            }
            picker.onOpenSettings = { [weak self] in self?.showSettings() }
            let menu = GlassMenu(
                content: picker.root,
                width: DurationPicker.width,
                height: DurationPicker.height
            )
            durationsPopover = (menu, picker)
        }
        durationsPopover?.menu.toggle(anchor: scene.board.pomodoroAnchorView)
    }

    @objc func showSettingsAction(_ sender: Any?) {
        showSettings()
    }

    private func showSettings() {
        guard let store else { return }
        settingsWindow?.show(
            settings: store.settings.timer,
            workingColumn: store.settings.workingColumn
        )
    }

    private func showMainWindow() {
        NSApp.activate(ignoringOtherApps: true)
        scene?.window.makeKeyAndOrderFront(nil)
    }

    /// The status menu row click: open the window and focus the task by
    /// TaskId (owner phase 4c).
    /// The task the pane shows (a `TaskRow.id`); `nil` until one is opened.
    private var paneTaskId: String?

    /// Fills the pane from the live snapshots: title, subtasks, images. A task
    /// that is gone (deleted, undone) leaves the pane empty.
    private func refreshPane() {
        guard let scene, let store, let id = paneTaskId else { return }
        let task = ColumnId.all.lazy.compactMap { store.snapshot($0).first { $0.id == id } }.first
        guard let task else {
            scene.pane.show(title: nil, subtasks: [], images: [])
            return
        }
        let children = store.core.children(id: id)
        scene.pane.show(
            title: task.title,
            subtasks: children.map { ($0.title, $0.done) },
            images: task.images
        )
    }

    private func focusTask(_ taskId: String) {
        guard let scene else { return }
        showMainWindow()
        if let column = scene.board.columnContaining(taskId: taskId) {
            scene.board.focusTask(taskId: taskId, in: column)
        }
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
        // Phase 4c: the settings window (the pomodoro tab). The target is
        // the delegate — the app menu item has no responder-chain route.
        let settingsItem = NSMenuItem(
            title: "Настройки…",
            action: #selector(showSettingsAction(_:)),
            keyEquivalent: ","
        )
        settingsItem.target = self
        appMenu.addItem(settingsItem)
        appMenu.addItem(.separator())
        appMenu.addItem(
            withTitle: "Завершить Yatt",
            action: #selector(NSApplication.terminate(_:)),
            keyEquivalent: "q"
        )
        appItem.submenu = appMenu

        // Phase 4d (owner 2026-12-12): app-wide undo/redo in the single Rust
        // history stack. The items target the delegate — `NSWindow` answers
        // `undo:` in the responder chain and would swallow a target-less
        // route before it reached the app delegate.
        let editItem = NSMenuItem()
        mainMenu.addItem(editItem)
        let editMenu = NSMenu(title: "Правка")
        let undoItem = NSMenuItem(
            title: "Отменить",
            action: #selector(undoAction(_:)),
            keyEquivalent: "z"
        )
        undoItem.target = self
        editMenu.addItem(undoItem)
        let redoItem = NSMenuItem(
            title: "Повторить",
            action: #selector(redoAction(_:)),
            keyEquivalent: "z"
        )
        redoItem.keyEquivalentModifierMask = [.command, .shift]
        redoItem.target = self
        editMenu.addItem(redoItem)
        // The standard text commands go down the responder chain (target nil):
        // without them ⌘X/⌘C/⌘V/⌘A never reach the column editor or the
        // search field, and a pasted image could not reach `paste(_:)`.
        editMenu.addItem(.separator())
        editMenu.addItem(withTitle: "Вырезать", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        editMenu.addItem(withTitle: "Копировать", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        editMenu.addItem(withTitle: "Вставить", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        editMenu.addItem(withTitle: "Выбрать всё", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        editItem.submenu = editMenu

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

    // MARK: - App-wide undo/redo (phase 4d)

    @objc func undoAction(_ sender: Any?) {
        scene?.board.performUndo(redo: false)
    }

    @objc func redoAction(_ sender: Any?) {
        scene?.board.performUndo(redo: true)
    }

    /// Keep the settings checkmark in sync every time the menu opens, and
    /// gate undo/redo by the Rust history stack.
    func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        switch menuItem.action {
        case #selector(toggleAutoMoveDone(_:)):
            menuItem.state = store?.autoMoveDone == true ? .on : .off
            return true
        case #selector(undoAction(_:)):
            return store?.core.canUndo() ?? false
        case #selector(redoAction(_:)):
            return store?.core.canRedo() ?? false
        default:
            // Delegate-targeted items without special state (Настройки…,
            // pomodoro settings) stay enabled.
            return true
        }
    }
}
