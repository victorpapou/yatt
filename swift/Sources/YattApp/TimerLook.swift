import Foundation
import YattFFIBindings

// MARK: - Formatting (v1 `yatt_platform::minutes_label`, `model::format_clock`,
// `model::format_duration` — the exact v1 rules, ported for phase 4c)

/// Whole minutes, never seconds: «<1 мин», «12 мин», «1 ч 05 мин».
func minutesLabel(_ ms: Int64) -> String {
    let minutes = max(ms, 0) / 60_000
    if minutes == 0 { return "<1 мин" }
    if minutes < 60 { return "\(minutes) мин" }
    return "\(minutes / 60) ч \(String(format: "%02d", minutes % 60)) мин"
}

/// The big timer: «mm:ss», or «h:mm:ss» past an hour. Rounds up, so a
/// countdown shows 25:00 at the start and hits 00:00 at the end.
func formatClock(_ ms: Int64) -> String {
    let secs = (max(ms, 0) + 999) / 1000
    if secs >= 3600 {
        return String(format: "%d:%02d:%02d", secs / 3600, secs / 60 % 60, secs % 60)
    }
    return String(format: "%02d:%02d", secs / 60, secs % 60)
}

/// «h:mm:ss», so a few seconds of work show right away.
func formatDuration(_ ms: Int64) -> String {
    let secs = max(ms, 0) / 1000
    return String(format: "%d:%02d:%02d", secs / 3600, secs / 60 % 60, secs % 60)
}

// MARK: - Look

/// What the status-bar item shows for a timer state — mirror of v1's
/// `MenuBarLook` with the owner's addition (phase 4c): the pomodoro carries
/// a minutes label next to the disc. The disc is a template image; at rest
/// it is a dimmed full disc (v1).
struct TimerLook: Equatable {
    /// Fraction of the phase remaining, for the disc. `nil` — no disc
    /// (stopwatch, which shows only the text).
    var disc: Double?
    /// The minutes text («24 мин»).
    var label: String?
    /// Paused or idle: rendered dimmed.
    var dimmed: Bool

    init(_ state: TimerState) {
        if state.phase == .idle {
            disc = 1.0
            label = nil
            dimmed = true
            return
        }
        dimmed = !state.isRunning
        if state.mode == .stopwatch {
            disc = nil
            label = minutesLabel(state.elapsedMs)
        } else {
            let total = state.plannedMs ?? 0
            let remaining = state.remainingMs ?? 0
            disc = total > 0 ? min(max(Double(remaining) / Double(total), 0), 1) : 0
            label = minutesLabel(remaining)
        }
    }
}

/// The «Начать перерыв» / «Начать работу» notification buttons (owner fix
/// 2026-12-12): if the target phase is already going — do nothing; if it is
/// paused or not started — start it. Never pauses: any running phase means
/// no command.
func phaseStartCommand(current: TimerState, target: Phase) -> Command? {
    if current.isRunning {
        return nil
    }
    // `TimerStartPause` resumes the paused phase. From idle it starts a
    // fresh pomodoro (no command starts a bare break from idle); in
    // practice the button appears right at the work → break transition,
    // when the break is the current phase.
    return .timerStartPause
}

/// The status bar (and the header buttons) redraw only when the minute, the
/// phase or the running state changes — never every second (owner phase 4c).
struct TimerLookKey: Equatable {
    var minute: Int64
    var phase: Phase
    var mode: Mode
    var running: Bool

    init(_ state: TimerState) {
        let ms: Int64
        if state.phase == .idle {
            ms = 0
        } else if state.mode == .stopwatch {
            ms = state.elapsedMs
        } else {
            ms = state.remainingMs ?? 0
        }
        minute = ms / 60_000
        phase = state.phase
        mode = state.mode
        running = state.isRunning
    }
}

// MARK: - Header button commands (phase 4d, owner 2026-12-12)

/// The command the ▶ button sends, by the current timer state: a stopwatch
/// from idle, otherwise pause/resume of whatever runs (FFI semantics).
func playButtonCommand(_ state: TimerState?) -> Command {
    state?.phase == .idle ? .timerStopwatch : .timerStartPause
}

/// The command the 🍅 button sends: while the pomodoro runs, the button
/// cancels it (stop → Idle, outcome Abandoned) instead of pausing — the
/// pause of the running phase belongs to ▶. Otherwise it starts the
/// pomodoro from idle, or pauses/resumes.
func pomodoroButtonCommand(_ state: TimerState?) -> Command {
    if state?.mode == .pomodoro, state?.isRunning == true {
        return .timerStop
    }
    return .timerStartPause
}
