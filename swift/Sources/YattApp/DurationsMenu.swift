import AppKit
import YattFFIBindings

/// The 🍅 chevron menu (phase 4c, port of v1 `durations.rs` with the
/// owner's addition of the «длинный после каждой N-й» items): the presets
/// 25/5, 40/10, 50/15; the durations one by one; the cycle rule;
/// «Настройки помидора…». The current values carry checkmarks. Sending a
/// value keeps the rest of the settings as they are.
@MainActor
final class DurationsMenu: NSObject {
    var onPreset: ((UInt32, UInt32) -> Void)?
    var onWork: ((UInt32) -> Void)?
    var onBreak: ((UInt32) -> Void)?
    var onLongBreak: ((UInt32) -> Void)?
    var onLongBreakEvery: ((UInt32) -> Void)?
    var onOpenSettings: (() -> Void)?

    /// Work / break minutes one click away (v1 `PRESETS`).
    private static let presets: [(UInt32, UInt32)] = [(25, 5), (40, 10), (50, 15)]
    /// v1 `WORK` — the work minutes offered in the menu.
    private static let work: [UInt32] = [15, 20, 25, 30, 45, 50, 60]
    /// v1 `BREAK`.
    private static let shortBreaks: [UInt32] = [3, 5, 10, 15]
    /// v1 `LONG`.
    private static let longBreaks: [UInt32] = [10, 15, 20, 30]
    /// «Длинный перерыв после каждой» 2…8 (owner phase 4c).
    private static let everyValues: [UInt32] = [2, 3, 4, 5, 6, 7, 8]

    private let menu = NSMenu()
    private var settings = TimerSettings(
        workSecs: 25 * 60,
        shortBreakSecs: 5 * 60,
        longBreakSecs: 15 * 60,
        longBreakEvery: 4,
        autoStartBreaks: true,
        autoStartWork: false
    )

    override init() {
        super.init()
        menu.autoenablesItems = false
    }

    /// Shows the menu under the 🍅 pill with the current settings.
    func show(anchorView: NSView, settings: TimerSettings) {
        self.settings = settings
        rebuild()
        menu.popUp(
            positioning: nil,
            at: NSPoint(x: 0, y: anchorView.bounds.maxY + 4),
            in: anchorView
        )
    }

    private func rebuild() {
        menu.removeAllItems()

        for (work, breakMin) in Self.presets {
            let title = "\(work) мин работы, \(breakMin) мин перерыва"
            let checked =
                settings.workSecs == work * 60 && settings.shortBreakSecs == breakMin * 60
            menu.addItem(
                item(title, checked: checked) { [weak self] in
                    self?.onPreset?(work, breakMin)
                }
            )
        }
        menu.addItem(.separator())

        let workMenu = NSMenu()
        for minutes in Self.work {
            workMenu.addItem(
                item("\(minutes) мин", checked: settings.workSecs == minutes * 60) {
                    [weak self] in self?.onWork?(minutes)
                }
            )
        }
        let workItem = NSMenuItem(title: "Работа", action: nil, keyEquivalent: "")
        workItem.submenu = workMenu
        menu.addItem(workItem)

        let breakMenu = NSMenu()
        for minutes in Self.shortBreaks {
            breakMenu.addItem(
                item("\(minutes) мин", checked: settings.shortBreakSecs == minutes * 60) {
                    [weak self] in self?.onBreak?(minutes)
                }
            )
        }
        let breakItem = NSMenuItem(title: "Перерыв", action: nil, keyEquivalent: "")
        breakItem.submenu = breakMenu
        menu.addItem(breakItem)

        let longMenu = NSMenu()
        for minutes in Self.longBreaks {
            longMenu.addItem(
                item("\(minutes) мин", checked: settings.longBreakSecs == minutes * 60) {
                    [weak self] in self?.onLongBreak?(minutes)
                }
            )
        }
        let longItem = NSMenuItem(title: "Длинный перерыв", action: nil, keyEquivalent: "")
        longItem.submenu = longMenu
        menu.addItem(longItem)

        let everyMenu = NSMenu()
        for value in Self.everyValues {
            everyMenu.addItem(
                item("\(value)-й", checked: settings.longBreakEvery == value) {
                    [weak self] in self?.onLongBreakEvery?(value)
                }
            )
        }
        let everyItem = NSMenuItem(title: "Длинный перерыв после каждой", action: nil, keyEquivalent: "")
        everyItem.submenu = everyMenu
        menu.addItem(everyItem)

        menu.addItem(.separator())
        menu.addItem(
            item("Настройки помидора…", checked: false) { [weak self] in
                self?.onOpenSettings?()
            }
        )
    }

    private func item(
        _ title: String,
        checked: Bool,
        _ handler: @escaping @MainActor () -> Void
    ) -> NSMenuItem {
        let item = NSMenuItem(
            title: title,
            action: #selector(itemClicked(_:)),
            keyEquivalent: ""
        )
        item.target = self
        item.representedObject = ActionBox(handler)
        item.isEnabled = true
        item.state = checked ? .on : .off
        return item
    }

    @objc private func itemClicked(_ sender: NSMenuItem) {
        (sender.representedObject as? ActionBox)?.run()
    }
}

/// A menu action closure boxed into `representedObject`. The menu fires
/// target-action on the main thread.
@MainActor
private final class ActionBox {
    let run: () -> Void

    init(_ run: @escaping () -> Void) {
        self.run = run
    }
}
