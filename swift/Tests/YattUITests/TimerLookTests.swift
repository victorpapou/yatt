import XCTest
import YattFFIBindings

@testable import YattApp

/// Phase 4c: the pure status-bar logic — the v1 label rules and the
/// «redraw only when the minute, the phase or the state changes» key.
/// The real timer scenarios (background 5 min, sleep through the end of a
/// phase) need a running system and are listed in the report as manual
/// checks.
final class TimerLookTests: XCTestCase {
    // MARK: minutesLabel (v1 `minutes_label`)

    func testMinutesLabelUnderAMinute() {
        XCTAssertEqual(minutesLabel(59_999), "<1 мин")
        XCTAssertEqual(minutesLabel(0), "<1 мин")
    }

    func testMinutesLabelWholeMinutes() {
        XCTAssertEqual(minutesLabel(60_000), "1 мин")
        XCTAssertEqual(minutesLabel(24 * 60_000), "24 мин")
        // v1: past an hour the label switches to the hours form.
        XCTAssertEqual(minutesLabel(61 * 60_000), "1 ч 01 мин")
    }

    func testMinutesLabelHours() {
        // v1: «1 ч 05 мин» — zero-padded minutes.
        XCTAssertEqual(minutesLabel(65 * 60_000), "1 ч 05 мин")
        XCTAssertEqual(minutesLabel(125 * 60_000), "2 ч 05 мин")
    }

    // MARK: formatClock (v1 `format_clock`, rounds up)

    func testFormatClockRoundsUp() {
        XCTAssertEqual(formatClock(25 * 60_000), "25:00")
        XCTAssertEqual(formatClock(24 * 60_000 + 1), "24:01")
        XCTAssertEqual(formatClock(999), "00:01")
        XCTAssertEqual(formatClock(0), "00:00")
    }

    func testFormatClockHours() {
        XCTAssertEqual(formatClock(3600_000), "1:00:00")
        XCTAssertEqual(formatClock(3906_000), "1:05:06")
    }

    // MARK: formatDuration (v1 `format_duration`)

    func testFormatDuration() {
        XCTAssertEqual(formatDuration(500), "0:00:00")
        XCTAssertEqual(formatDuration(1000), "0:00:01")
        XCTAssertEqual(formatDuration(61_000), "0:01:01")
        XCTAssertEqual(formatDuration(3906_000), "1:05:06")
    }

    // MARK: TimerLook

    private func state(
        mode: Mode,
        phase: Phase,
        running: Bool,
        remaining: Int64?,
        planned: Int64?,
        elapsed: Int64 = 0
    ) -> TimerState {
        TimerState(
            mode: mode,
            phase: phase,
            isRunning: running,
            remainingMs: remaining,
            plannedMs: planned,
            elapsedMs: elapsed,
            activeTaskIds: []
        )
    }

    func testIdleLookIsADimmedFullDiscWithoutText() {
        let look = TimerLook(state(
            mode: .pomodoro, phase: .idle, running: false,
            remaining: nil, planned: nil
        ))
        XCTAssertEqual(look.disc, 1.0)
        XCTAssertNil(look.label)
        XCTAssertTrue(look.dimmed)
    }

    func testRunningPomodoroLookHasDiscAndMinutes() {
        // Owner phase 4c: the pomodoro carries «24 мин» next to the disc
        // (v1 showed the pie only).
        let look = TimerLook(state(
            mode: .pomodoro, phase: .work, running: true,
            remaining: 24 * 60_000, planned: 25 * 60_000
        ))
        XCTAssertEqual(look.disc!, 24.0 / 25.0, accuracy: 0.0001)
        XCTAssertEqual(look.label, "24 мин")
        XCTAssertFalse(look.dimmed)
    }

    func testPausedPomodoroLookIsDimmed() {
        let look = TimerLook(state(
            mode: .pomodoro, phase: .work, running: false,
            remaining: 10 * 60_000, planned: 25 * 60_000
        ))
        XCTAssertTrue(look.dimmed)
    }

    func testStopwatchLookIsTextOnly() {
        let look = TimerLook(state(
            mode: .stopwatch, phase: .work, running: true,
            remaining: nil, planned: nil, elapsed: 12 * 60_000
        ))
        XCTAssertNil(look.disc)
        XCTAssertEqual(look.label, "12 мин")
    }

    func testIdleStopwatchLookHasNoLabel() {
        // Idle: no minutes text, the dimmed disc only (v1 at rest).
        let look = TimerLook(state(
            mode: .stopwatch, phase: .idle, running: false,
            remaining: nil, planned: nil, elapsed: 12 * 60_000
        ))
        XCTAssertEqual(look.disc, 1.0)
        XCTAssertNil(look.label)
        XCTAssertTrue(look.dimmed)
    }

    // MARK: phaseStartCommand («Начать перерыв» / «Начать работу», owner fix)

    private func stateForPhase(
        _ phase: Phase,
        running: Bool,
        mode: Mode = .pomodoro
    ) -> TimerState {
        state(
            mode: mode, phase: phase, running: running,
            remaining: running ? 5 * 60_000 : nil, planned: 25 * 60_000
        )
    }

    func testStartButtonDoesNothingWhileTargetPhaseRuns() {
        // The phase is already going: no command, never a pause.
        XCTAssertNil(phaseStartCommand(
            current: stateForPhase(.shortBreak, running: true),
            target: .shortBreak
        ))
        XCTAssertNil(phaseStartCommand(
            current: stateForPhase(.longBreak, running: true),
            target: .longBreak
        ))
        XCTAssertNil(phaseStartCommand(
            current: stateForPhase(.work, running: true),
            target: .work
        ))
    }

    func testStartButtonStartsPausedOrNotStartedPhase() {
        // Paused mid-phase: resume it.
        XCTAssertEqual(
            phaseStartCommand(
                current: stateForPhase(.shortBreak, running: false),
                target: .shortBreak
            ),
            .timerStartPause
        )
        // Finished, the next phase not started (paused at the boundary).
        XCTAssertEqual(
            phaseStartCommand(
                current: stateForPhase(.work, running: false),
                target: .work
            ),
            .timerStartPause
        )
    }

    func testStartButtonNeverPausesARunningPhase() {
        // Running a different phase than the announced one: still no
        // command — a running timer is never paused by a start button.
        XCTAssertNil(phaseStartCommand(
            current: stateForPhase(.work, running: true),
            target: .shortBreak
        ))
    }

    // MARK: TimerLookKey (the redraw gate)

    func testKeyIgnoresSeconds() {
        // Two snapshots within one minute produce the same key: no redraw.
        let a = TimerLookKey(state(
            mode: .pomodoro, phase: .work, running: true,
            remaining: 24 * 60_000, planned: 25 * 60_000
        ))
        let b = TimerLookKey(state(
            mode: .pomodoro, phase: .work, running: true,
            remaining: 24 * 60_000 + 999, planned: 25 * 60_000
        ))
        XCTAssertEqual(a, b)
    }

    func testKeyChangesOnMinutePhaseAndState() {
        let base = TimerLookKey(state(
            mode: .pomodoro, phase: .work, running: true,
            remaining: 24 * 60_000, planned: 25 * 60_000
        ))
        // A minute tick changes the key.
        XCTAssertNotEqual(
            base,
            TimerLookKey(state(
                mode: .pomodoro, phase: .work, running: true,
                remaining: 23 * 60_000, planned: 25 * 60_000
            ))
        )
        // A phase change changes the key.
        XCTAssertNotEqual(
            base,
            TimerLookKey(state(
                mode: .pomodoro, phase: .shortBreak, running: true,
                remaining: 24 * 60_000, planned: 25 * 60_000
            ))
        )
        // Pause and resume change the key.
        XCTAssertNotEqual(
            base,
            TimerLookKey(state(
                mode: .pomodoro, phase: .work, running: false,
                remaining: 24 * 60_000, planned: 25 * 60_000
            ))
        )
    }

    func testStopwatchKeyFollowsElapsedMinutes() {
        let a = TimerLookKey(state(
            mode: .stopwatch, phase: .work, running: true,
            remaining: nil, planned: nil, elapsed: 65 * 60_000
        ))
        let b = TimerLookKey(state(
            mode: .stopwatch, phase: .work, running: true,
            remaining: nil, planned: nil, elapsed: 65 * 60_000 + 59_999
        ))
        let c = TimerLookKey(state(
            mode: .stopwatch, phase: .work, running: true,
            remaining: nil, planned: nil, elapsed: 66 * 60_000
        ))
        XCTAssertEqual(a, b)
        XCTAssertNotEqual(a, c)
    }
}

// MARK: - Header button commands (phase 4d, owner 2026-12-12)

final class TimerButtonCommandTests: XCTestCase {
    private func state(
        mode: Mode, phase: Phase, running: Bool
    ) -> TimerState {
        TimerState(
            mode: mode, phase: phase, isRunning: running,
            remainingMs: running && mode == .pomodoro ? 25 * 60_000 : nil,
            plannedMs: mode == .pomodoro ? 25 * 60_000 : nil,
            elapsedMs: 0, activeTaskIds: []
        )
    }

    // 🍅 = pomodoro: from idle it starts one; while it runs, the button is
    // the cancel (stop), not the pause.
    func testPomodoroButtonCancelsARunningPomodoro() {
        XCTAssertEqual(
            pomodoroButtonCommand(state(mode: .pomodoro, phase: .idle, running: false)),
            .timerStartPause,
            "idle: the 🍅 button starts the pomodoro"
        )
        XCTAssertEqual(
            pomodoroButtonCommand(state(mode: .pomodoro, phase: .work, running: true)),
            .timerStop,
            "running pomodoro: the 🍅 button cancels it"
        )
        XCTAssertEqual(
            pomodoroButtonCommand(state(mode: .pomodoro, phase: .shortBreak, running: true)),
            .timerStop,
            "a running break of the pomodoro is cancelled the same way"
        )
        XCTAssertEqual(
            pomodoroButtonCommand(state(mode: .pomodoro, phase: .work, running: false)),
            .timerStartPause,
            "paused pomodoro: the 🍅 button resumes it"
        )
    }

    // ▶ = stopwatch: from idle it starts one; while anything runs, it is
    // the pause of the running phase (owner: «у секундомера — пауза»).
    func testPlayButtonPausesWhateverRuns() {
        XCTAssertEqual(
            playButtonCommand(state(mode: .stopwatch, phase: .idle, running: false)),
            .timerStopwatch,
            "idle: the ▶ button starts a stopwatch"
        )
        XCTAssertEqual(
            playButtonCommand(state(mode: .pomodoro, phase: .work, running: true)),
            .timerStartPause,
            "a running pomodoro is paused by ▶, not cancelled"
        )
        XCTAssertEqual(
            playButtonCommand(state(mode: .stopwatch, phase: .work, running: true)),
            .timerStartPause,
            "a running stopwatch is paused by ▶"
        )
        XCTAssertEqual(
            playButtonCommand(state(mode: .pomodoro, phase: .work, running: false)),
            .timerStartPause,
            "paused: ▶ resumes"
        )
    }
}
