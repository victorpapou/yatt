import AppKit
import XCTest

@testable import YattApp

/// Phase 4d (7): the v1 popover port — the motion engine (`Motion.swift`,
/// port of v1 `animation/`) and the drum math (`DrumMath`, port of v1
/// `roller.rs` helpers) are tested as pure code, mirroring the v1 unit
/// tests (`law.rs tests`). The interactive popover itself (hover, drag,
/// fling) is a manual check — synthetic mouse events do not drive NSView
/// tracking loops under XCTest.
final class MotionAndDrumTests: XCTestCase {
    // MARK: - Spring (v1 law.rs tests)

    /// Runs a law at 120 Hz for `secs`, returns the final state and the peak.
    private func run(_ law: MotionLaw, secs: Double, from x0: Double = 0, target: Double = 1.0)
        -> (MotionState, Double)
    {
        var s = MotionState(x: x0, v: 0)
        var peak = 0.0
        var t = 0.0
        while t < secs {
            law.step(&s, target: target, dt: 1.0 / 120.0)
            peak = max(peak, s.x)
            t += 1.0 / 120.0
        }
        return (s, peak)
    }

    func test_slightly_bouncy_menu_spring_settles_on_target() {
        // v1 MENU up spring: a touch of give, about 0.25 s to settle.
        let up = Spring(mass: 1.0, stiffness: 632.0, damping: 40.2)
        let (s, peak) = run(up, secs: 0.5)
        XCTAssertEqual(s.x, 1.0, accuracy: 1e-3)
        XCTAssertTrue(up.settled(s, target: 1.0))
        // zeta ≈ 0.8 — a small overshoot, not a big bounce.
        XCTAssertEqual(up.damping / (2.0 * (up.stiffness * up.mass).squareRoot()), 0.8, accuracy: 0.01)
        XCTAssertLessThan(peak, 1.02)
        XCTAssertGreaterThan(peak, 1.0)
    }

    func test_menu_shut_spring_is_critical_and_faster() {
        // v1 MENU down spring: critical, about 0.2 s, no overshoot.
        let down = Spring(mass: 1.0, stiffness: 987.0, damping: 62.8)
        let (s, peak) = run(down, secs: 0.35)
        XCTAssertEqual(s.x, 1.0, accuracy: 1e-3)
        XCTAssertTrue(down.settled(s, target: 1.0))
        XCTAssertLessThanOrEqual(peak, 1.0 + 1e-6)
    }

    func test_directional_law_picks_the_spring_by_target() {
        // Opening (target 1) rides the up spring; shutting (target 0) the down.
        let menu = Tuning.menu
        var a = MotionState()
        menu.step(&a, target: 1.0, dt: 1.0 / 120.0)
        var b = MotionState()
        menu.up.step(&b, target: 1.0, dt: 1.0 / 120.0)
        XCTAssertEqual(a, b)
        var c = MotionState(x: 1.0, v: 0)
        menu.step(&c, target: 0.0, dt: 1.0 / 120.0)
        var d = MotionState(x: 1.0, v: 0)
        menu.down.step(&d, target: 0.0, dt: 1.0 / 120.0)
        XCTAssertEqual(c, d)
    }

    func test_instant_law_jumps() {
        var s = MotionState()
        InstantLaw().step(&s, target: 5.0, dt: 0.0)
        XCTAssertEqual(s, MotionState(x: 5.0, v: 0))
    }

    // MARK: - Animated (v1 value.rs)

    @MainActor
    func test_animated_lands_and_fires_done_once() {
        let clock = DisplayClock()
        var seen: [Double] = []
        var doneCount = 0
        let animated = Animated(clock: clock, law: Tuning.slight, x: 0) { seen.append($0) }
        animated.to(1.0) { doneCount += 1 }
        // Spin the main runloop until the motion lands (the 120 Hz clock is
        // a runloop timer).
        let deadline = Date().addingTimeInterval(1.0)
        while doneCount == 0 && Date() < deadline {
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
        }
        XCTAssertEqual(doneCount, 1, "done runs exactly once, when the spring lands")
        XCTAssertEqual(animated.value, 1.0, accuracy: 1e-3)
        XCTAssertGreaterThan(seen.count, 3, "the value moved over several frames")
    }

    // MARK: - Rubber band (v1 roller.rs to_raw/from_raw)

    func test_raw_position_round_trips_inside_and_outside() {
        let n = 24.0
        for x in stride(from: -1.0, through: n, by: 0.25) {
            XCTAssertEqual(
                DrumMath.fromRaw(DrumMath.toRaw(x, n: n), n: n), x, accuracy: 1e-9,
                "the band and its inverse agree at \(x)"
            )
        }
    }

    func test_overshoot_is_compressed_by_the_rubber_band() {
        let n = 24.0
        let last = n - 1.0
        // To reach a drawn position one row past the end, the pull must
        // travel further than one row: the drawn overshoot eases out with a
        // slope from 1 to 0, so there is no kink at the edge.
        let raw = DrumMath.toRaw(last + 1.0, n: n)
        XCTAssertGreaterThan(raw, last + 1.0)
        // A raw pull of one row past the end draws less than one row.
        let drawn = DrumMath.fromRaw(last + 1.0, n: n)
        XCTAssertGreaterThan(drawn, last)
        XCTAssertLessThan(drawn, last + 1.0)
        // At infinity the drawn position saturates at RUB past the end.
        let far = DrumMath.fromRaw(DrumMath.toRaw(last + 100.0, n: n), n: n)
        XCTAssertEqual(far, last + DrumMath.rubber, accuracy: 0.01)
    }

    // MARK: - The minute stops (v1 stops/stop_index/stop_minutes)

    func test_stops_of_the_work_drum() {
        let stops = DrumMath.stops(lo: 5, hi: 120)
        XCTAssertEqual(stops.count, 24)
        XCTAssertEqual(stops.first, "05")
        XCTAssertEqual(stops[4], "25")
        XCTAssertEqual(stops.last, "120")
    }

    func test_stop_index_rounds_to_the_nearest_stop() {
        XCTAssertEqual(DrumMath.stopIndex(minutes: 25, lo: 5, hi: 120), 4)
        XCTAssertEqual(DrumMath.stopIndex(minutes: 120, lo: 5, hi: 120), 23)
        XCTAssertEqual(DrumMath.stopIndex(minutes: 3, lo: 5, hi: 60), 0, "below the range clamps to the first stop")
        XCTAssertEqual(DrumMath.stopIndex(minutes: 200, lo: 5, hi: 120), 23, "above the range clamps to the last stop")
        XCTAssertEqual(DrumMath.stopMinutes(idx: 4), 25)
    }
}
