import AppKit
import YattFFIBindings

/// The settings window (phase 4c, port of v1 `settings.rs`): a system
/// window with a tab switcher (`NSTabViewController`, toolbar style); today
/// one tab, «Помидор»: the durations pop-ups, «длинный перерыв после
/// каждой», the two auto-start switches and the working column (owner
/// phase 4c). The values come from `Core.settings()`; every change goes
/// through `SetTimerSettings` / `SetWorkingColumn`.
@MainActor
final class SettingsWindow {
    var onTimerSettings: ((TimerSettings) -> Void)?
    var onWorkingColumn: ((ColumnId) -> Void)?

    private let window: NSWindow
    private let tabViewController = NSTabViewController()

    // v1 settings.rs `LENGTHS` (the usual minutes; the current one is added
    // when unusual).
    private static let workMinutes: [UInt32] = [15, 20, 25, 30, 40, 45, 50, 60, 90]
    private static let shortBreakMinutes: [UInt32] = [3, 5, 10, 15]
    private static let longBreakMinutes: [UInt32] = [10, 15, 20, 30]
    private static let everyValues: [UInt32] = [2, 3, 4, 5, 6, 7, 8]

    private let workPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let shortBreakPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let longBreakPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let everyPopup = NSPopUpButton(frame: .zero, pullsDown: false)
    private let autoBreakSwitch = NSSwitch()
    private let autoWorkSwitch = NSSwitch()
    private let columnPopup = NSPopUpButton(frame: .zero, pullsDown: false)

    private var current = TimerSettings(
        workSecs: 25 * 60,
        shortBreakSecs: 5 * 60,
        longBreakSecs: 15 * 60,
        longBreakEvery: 4,
        autoStartBreaks: true,
        autoStartWork: false
    )

    init() {
        window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 520, height: 340),
            styleMask: [.titled, .closable],
            backing: .buffered,
            defer: false
        )
        let tab = NSTabViewItem(viewController: makePomodoroTab())
        tab.label = "Помидор"
        tab.image = NSImage(systemSymbolName: "timer", accessibilityDescription: "Помидор")
        tabViewController.addTabViewItem(tab)
        tabViewController.tabStyle = .toolbar
        window.contentViewController = tabViewController

        window.title = "Настройки"
        window.styleMask = [.titled, .closable]
        window.setFrameAutosaveName("YattSettingsWindow")
        window.isReleasedWhenClosed = false

        workPopup.target = self
        workPopup.action = #selector(settingsChanged)
        shortBreakPopup.target = self
        shortBreakPopup.action = #selector(settingsChanged)
        longBreakPopup.target = self
        longBreakPopup.action = #selector(settingsChanged)
        everyPopup.target = self
        everyPopup.action = #selector(settingsChanged)
        autoBreakSwitch.target = self
        autoBreakSwitch.action = #selector(settingsChanged)
        autoWorkSwitch.target = self
        autoWorkSwitch.action = #selector(settingsChanged)
        columnPopup.target = self
        columnPopup.action = #selector(columnChanged)
    }

    /// Refreshes the controls from `Core.settings()` and shows the window.
    func show(settings: TimerSettings, workingColumn: ColumnId) {
        current = settings
        fill(
            popup: workPopup,
            minutes: Self.workMinutes,
            currentMinutes: settings.workSecs / 60
        )
        fill(
            popup: shortBreakPopup,
            minutes: Self.shortBreakMinutes,
            currentMinutes: settings.shortBreakSecs / 60
        )
        fill(
            popup: longBreakPopup,
            minutes: Self.longBreakMinutes,
            currentMinutes: settings.longBreakSecs / 60
        )
        fillEvery(current: settings.longBreakEvery)
        autoBreakSwitch.state = settings.autoStartBreaks ? .on : .off
        autoWorkSwitch.state = settings.autoStartWork ? .on : .off

        columnPopup.removeAllItems()
        for column in ColumnId.all {
            columnPopup.addItem(withTitle: column.presentation.title)
        }
        columnPopup.selectItem(at: ColumnId.all.firstIndex(of: workingColumn) ?? 0)

        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    // MARK: - Tab construction

    private func makePomodoroTab() -> NSViewController {
        let rows: [(String, NSView)] = [
            ("Работа", workPopup),
            ("Короткий перерыв", shortBreakPopup),
            ("Длинный перерыв", longBreakPopup),
            ("Длинный перерыв после каждой", everyPopup),
            ("Перерыв стартует сам", autoBreakSwitch),
            ("Работа стартует сама", autoWorkSwitch),
            ("Рабочая колонка", columnPopup),
        ]
        let column = NSStackView()
        column.orientation = .vertical
        column.alignment = .leading
        column.spacing = 12
        column.edgeInsets = NSEdgeInsets(top: 24, left: 24, bottom: 24, right: 24)
        for (title, control) in rows {
            let label = NSTextField(labelWithString: title)
            label.widthAnchor.constraint(equalToConstant: 190).isActive = true
            let row = NSStackView(views: [label, control])
            row.orientation = .horizontal
            row.alignment = .centerY
            row.spacing = 12
            // Every control starts at the same x: one column of values.
            control.widthAnchor.constraint(greaterThanOrEqualToConstant: 130).isActive = true
            column.addArrangedSubview(row)
        }
        let container = NSView()
        container.addSubview(column)
        column.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            column.topAnchor.constraint(equalTo: container.topAnchor),
            column.leadingAnchor.constraint(equalTo: container.leadingAnchor),
            column.trailingAnchor.constraint(equalTo: container.trailingAnchor),
            column.bottomAnchor.constraint(equalTo: container.bottomAnchor),
        ])
        let viewController = NSViewController()
        viewController.view = container
        return viewController
    }

    /// A pop-up of minutes: the usual lengths plus the current one if
    /// unusual (v1 `minute_titles`).
    private func fill(popup: NSPopUpButton, minutes: [UInt32], currentMinutes: UInt32) {
        var values = minutes
        if !values.contains(currentMinutes) {
            values.append(currentMinutes)
            values.sort()
        }
        popup.removeAllItems()
        for value in values {
            popup.addItem(withTitle: "\(value) мин")
            popup.lastItem?.representedObject = Int(value)
        }
        popup.selectItem(at: values.firstIndex(of: currentMinutes).map { Int($0) } ?? 0)
    }

    private func fillEvery(current: UInt32) {
        everyPopup.removeAllItems()
        for value in Self.everyValues {
            everyPopup.addItem(withTitle: "\(value)-й")
            everyPopup.lastItem?.representedObject = Int(value)
        }
        let clamped = min(max(current, 2), 8)
        everyPopup.selectItem(at: Self.everyValues.firstIndex(of: clamped).map { Int($0) } ?? 2)
    }

    // MARK: - Actions

    @objc private func settingsChanged() {
        var next = current
        next.workSecs = (selected(workPopup) ?? current.workSecs / 60) * 60
        next.shortBreakSecs = (selected(shortBreakPopup) ?? current.shortBreakSecs / 60) * 60
        next.longBreakSecs = (selected(longBreakPopup) ?? current.longBreakSecs / 60) * 60
        next.longBreakEvery = UInt32(
            (everyPopup.selectedItem?.representedObject as? Int) ?? Int(current.longBreakEvery)
        )
        next.autoStartBreaks = autoBreakSwitch.state == .on
        next.autoStartWork = autoWorkSwitch.state == .on
        current = next
        onTimerSettings?(next)
    }

    @objc private func columnChanged() {
        let index = columnPopup.indexOfSelectedItem
        guard index >= 0, index < ColumnId.all.count else { return }
        onWorkingColumn?(ColumnId.all[index])
    }

    private func selected(_ popup: NSPopUpButton) -> UInt32? {
        (popup.selectedItem?.representedObject as? Int).map(UInt32.init)
    }
}
