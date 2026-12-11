import AppKit
import YattFFIBindings

/// Phase 4c: drives the Rust timer while the app runs. A frequent
/// main-thread tick (200 ms, v1 cadence) calls `core.tickTimer()` — the
/// heartbeat and the phase machine live in Rust. Observers are notified only
/// when the minute, the phase or the running state changes, so nothing
/// redraws every second (owner phase 4c).
///
/// While the timer runs the process claims a `.userInitiated` activity so
/// App Nap does not throttle the tick past the heartbeat's 15 s gap (owner
/// decision 2026-12-12); the activity ends on pause and stop. Real sleep is
/// detected through the `NSWorkspace` notifications (`willSleep`,
/// `screensDidSleep`, `didWake`); the Rust heartbeat stays a safety net.
@MainActor
final class TimerEngine {
    private let core: Core
    private var tickTimer: Timer?
    private var activity: NSObjectProtocol?
    private var lastKey: TimerLookKey?
    private(set) var lastState: TimerState?

    /// Fired only when minute/phase/state changed (or with `refresh(force: true)`).
    var onStateChanged: ((TimerState) -> Void)?

    init(core: Core) {
        self.core = core
    }

    func start() {
        let timer = Timer.scheduledTimer(withTimeInterval: 0.2, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.tickOnce()
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        tickTimer = timer

        let center = NSWorkspace.shared.notificationCenter
        center.addObserver(
            forName: NSWorkspace.willSleepNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                // The Mac is going to sleep: finish what ended before now,
                // then pause there (core `system_sleep`).
                self?.core.systemSleep()
                self?.refresh(force: true)
            }
        }
        center.addObserver(
            forName: NSWorkspace.screensDidSleepNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.core.systemSleep()
                self?.refresh(force: true)
            }
        }
        center.addObserver(
            forName: NSWorkspace.didWakeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.tickOnce()
                self?.refresh(force: true)
            }
        }

        refresh(force: true)
    }

    /// The snapshot as of now, regardless of the change key (the status
    /// menu's exact time uses it while it is open).
    func readState() -> TimerState {
        core.timerSnapshot()
    }

    /// Re-reads the timer snapshot and publishes it if it changed. Call
    /// after dispatching timer commands, too.
    func refresh(force: Bool = false) {
        let state = core.timerSnapshot()
        lastState = state
        let key = TimerLookKey(state)
        if force || key != lastKey {
            lastKey = key
            onStateChanged?(state)
        }
        updateActivity(running: state.isRunning)
    }

    /// One engine step: advance the machine, then publish the state.
    private func tickOnce() {
        _ = core.tickTimer()
        refresh()
    }

    private func updateActivity(running: Bool) {
        if running, activity == nil {
            // App Nap protection (owner decision 2026-12-12).
            activity = ProcessInfo.processInfo.beginActivity(
                options: .userInitiated,
                reason: "Timer running"
            )
        } else if !running, let token = activity {
            ProcessInfo.processInfo.endActivity(token)
            activity = nil
        }
    }
}
