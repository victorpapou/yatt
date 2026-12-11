import AppKit
import YattFFIBindings

/// The timer in the system's menu bar (phase 4c, port of v1 `menubar.rs`):
/// a pomodoro's time left as a small pie plus «24 мин» (owner phase 4c adds
/// the text; v1 showed the pie only), the stopwatch's minutes as text, a
/// dimmed pie at rest. The image is a template, so it follows the menu
/// bar's light or dark look. Redraws only when the minute, the phase or the
/// state changes.
///
/// The click menu: the exact time with seconds (ticking while the menu is
/// open), the tasks being worked on (a click opens the window and focuses
/// the task), then pause or resume, stop, skip and open the window.
// CUSTOM-VIEW: AppKit has no control for a progress disc inside an
// NSStatusItem — the wedge is drawn into a template NSImage.
@MainActor
final class StatusBarTimer: NSObject, NSMenuDelegate {
    /// One task row of the click menu.
    struct TaskRow {
        let taskId: String
        let title: String
        let totalMs: Int64
    }

    var onOpenWindow: (() -> Void)?
    var onPauseResume: (() -> Void)?
    var onStop: (() -> Void)?
    var onSkip: (() -> Void)?
    var onTaskTap: ((String) -> Void)?

    private let statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    private let engine: TimerEngine
    private var state: TimerState?
    private var tasks: [TaskRow] = []
    private var lastKey: TimerLookKey?
    private var menuIsOpen = false
    private var menuTicker: Timer?
    private let menu = NSMenu()

    init(engine: TimerEngine) {
        self.engine = engine
        super.init()
        menu.delegate = self
        menu.autoenablesItems = false
        statusItem.menu = menu
        // At rest: a dimmed full disc, like v1.
        statusItem.button?.image = Self.disc(fill: 1, dimmed: true)
    }

    /// Publishes a new timer state and the tracked tasks. The button
    /// redraws only when the look key changed; the open menu refreshes on
    /// every update.
    func update(state: TimerState, tasks: [TaskRow]) {
        self.state = state
        self.tasks = tasks
        let key = TimerLookKey(state)
        if key != lastKey {
            lastKey = key
            redraw(state)
        }
        if menuIsOpen {
            rebuildMenu(state: state, clock: state)
        }
    }

    // MARK: - Button

    private func redraw(_ state: TimerState) {
        guard let button = statusItem.button else { return }
        let look = TimerLook(state)
        if let fill = look.disc {
            button.image = Self.disc(fill: fill, dimmed: look.dimmed)
        } else {
            button.image = nil
        }
        // The single-space gap between the disc and the text, as in v1;
        // monospaced digits so «1 ч 05 мин» does not wiggle.
        button.attributedTitle = look.label.map { label in
            NSAttributedString(
                string: (look.disc != nil ? " " : "") + label,
                attributes: [
                    .font: NSFont.monospacedDigitSystemFont(
                        ofSize: NSFont.systemFontSize, weight: .regular
                    ),
                ]
            )
        } ?? NSAttributedString(string: "")
    }

    /// The progress disc: a faint full circle plus the remaining wedge from
    /// 12 o'clock clockwise. Black + alpha only (template image).
    private static func disc(fill: Double, dimmed: Bool) -> NSImage {
        let side: CGFloat = 18
        let alpha: CGFloat = dimmed ? 0.45 : 1.0
        let image = NSImage(
            size: NSSize(width: side, height: side),
            flipped: false
        ) { _ in
            let center = NSPoint(x: side / 2, y: side / 2)
            let radius = side / 2 - 1
            let track = NSBezierPath(
                ovalIn: CGRect(
                    x: center.x - radius, y: center.y - radius,
                    width: radius * 2, height: radius * 2
                )
            )
            NSColor.black.withAlphaComponent(0.2 * alpha).setFill()
            track.fill()

            let wedge = NSBezierPath()
            wedge.move(to: center)
            wedge.appendArc(
                withCenter: center,
                radius: radius,
                startAngle: 90,
                endAngle: 90 - 360 * fill,
                clockwise: true
            )
            wedge.close()
            NSColor.black.withAlphaComponent(alpha).setFill()
            wedge.fill()
            return true
        }
        image.isTemplate = true
        return image
    }

    // MARK: - Menu

    private func rebuildMenu(state: TimerState, clock: TimerState) {
        menu.removeAllItems()

        let clockItem = NSMenuItem(
            title: clockTitle(clock),
            action: nil,
            keyEquivalent: ""
        )
        clockItem.isEnabled = false
        menu.addItem(clockItem)
        menu.addItem(.separator())

        for task in tasks {
            let item = NSMenuItem(
                title: "\(task.title)  ·  \(formatDuration(task.totalMs))",
                action: #selector(taskClicked(_:)),
                keyEquivalent: ""
            )
            item.target = self
            item.representedObject = task.taskId
            item.isEnabled = true
            menu.addItem(item)
        }
        if !tasks.isEmpty {
            menu.addItem(.separator())
        }

        menu.addItem(actionItem("Открыть yatt", #selector(openClicked)))
        let pause = actionItem(
            state.isRunning ? "Пауза" : "Продолжить",
            #selector(pauseClicked)
        )
        pause.isEnabled = true
        menu.addItem(pause)
        let stop = actionItem("Стоп", #selector(stopClicked))
        stop.isEnabled = state.phase != .idle
        menu.addItem(stop)
        // v1 could skip only a running pomodoro phase.
        let skip = actionItem("Пропустить", #selector(skipClicked))
        skip.isEnabled = state.phase != .idle && state.mode == .pomodoro
        menu.addItem(skip)
    }

    private func actionItem(_ title: String, _ action: Selector) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
        item.target = self
        return item
    }

    /// The exact time with seconds: the remaining pomodoro or the elapsed
    /// stopwatch.
    private func clockTitle(_ state: TimerState) -> String {
        if state.phase == .idle {
            return formatClock(state.elapsedMs)
        }
        if state.mode == .stopwatch {
            return formatClock(state.elapsedMs)
        }
        return formatClock(state.remainingMs ?? 0)
    }

    @objc private func openClicked() { onOpenWindow?() }
    @objc private func pauseClicked() { onPauseResume?() }
    @objc private func stopClicked() { onStop?() }
    @objc private func skipClicked() { onSkip?() }

    @objc private func taskClicked(_ sender: NSMenuItem) {
        guard let taskId = sender.representedObject as? String else { return }
        onTaskTap?(taskId)
    }

    // MARK: NSMenuDelegate

    func menuWillOpen(_ menu: NSMenu) {
        menuIsOpen = true
        // The exact time ticks every second while the menu is open (owner
        // phase 4c); outside the menu nothing redraws so often.
        menuTicker = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, self.menuIsOpen else { return }
                let state = self.engine.readState()
                self.rebuildMenu(state: state, clock: state)
            }
        }
    }

    func menuDidClose(_ menu: NSMenu) {
        menuIsOpen = false
        menuTicker?.invalidate()
        menuTicker = nil
    }
}
