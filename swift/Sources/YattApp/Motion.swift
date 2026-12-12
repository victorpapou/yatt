import AppKit
import QuartzCore

/// The motion engine of the v1 popover, ported one to one from
/// `crates/yatt-macos/src/animation/` (law.rs, clock.rs, value.rs, tuning.rs).
/// A value with a velocity chases a target on a 120 Hz clock; the presets
/// are the v1 numbers, measured from the Radian reference recording.

/// Where a value is and how fast it goes (v1 `law.rs State`).
struct MotionState: Equatable {
    var x: Double = 0
    var v: Double = 0
}

/// Moves a state toward a target over time (v1 `law.rs Law`).
protocol MotionLaw {
    /// Advances `s` toward `target` by `dt` seconds.
    func step(_ s: inout MotionState, target: Double, dt: Double)
    /// Close enough to `target` and slow enough to stop ticking.
    func settled(_ s: MotionState, target: Double) -> Bool
}

extension MotionLaw {
    func settled(_ s: MotionState, target: Double) -> Bool {
        abs(s.x - target) < 1e-3 && abs(s.v) < 1e-2
    }
}

/// A damped spring: mass, stiffness and damping (v1 `law.rs Spring`).
struct Spring: MotionLaw {
    let mass: Double
    let stiffness: Double
    let damping: Double

    func step(_ s: inout MotionState, target: Double, dt: Double) {
        // Fixed substeps of semi-implicit Euler: stable for the stiffest preset.
        let sub = 1.0 / 2000.0
        let n = Int(max((dt / sub).rounded(.up), 1))
        let h = dt / Double(n)
        for _ in 0..<n {
            let a = (-stiffness * (s.x - target) - damping * s.v) / mass
            s.v += a * h
            s.x += s.v * h
        }
    }
}

/// One spring on the way up, another on the way down: a menu opens on `up`
/// and shuts on `down`, chosen by where the target lies (v1 `Directional`).
struct DirectionalLaw: MotionLaw {
    let up: Spring
    let down: Spring
    /// Targets at or above this go `up`.
    let split: Double

    func step(_ s: inout MotionState, target: Double, dt: Double) {
        if target >= split {
            up.step(&s, target: target, dt: dt)
        } else {
            down.step(&s, target: target, dt: dt)
        }
    }
}

/// No motion: the value is at its target at once (Reduce Motion, v1 `Instant`).
struct InstantLaw: MotionLaw {
    func step(_ s: inout MotionState, target: Double, dt: Double) {
        s = MotionState(x: target, v: 0)
    }
}

/// The frame callbacks: get the seconds since the last frame, say whether
/// they want more frames (v1 `clock.rs Tick`).
typealias ClockTick = (Double) -> Bool

/// What ticks the frames (v1 `clock.rs DisplayClock`): a timer at 120 Hz in
/// the common modes — a display link on the host view was tried first in v1
/// and did not fire on every Mac. It keeps going while the mouse drags or a
/// menu tracks, and pauses (is torn down) when nothing moves.
@MainActor
final class DisplayClock {
    private var ticks: [ClockTick] = []
    private var last: Double = 0
    private var timer: Timer?

    func run(_ tick: @escaping ClockTick) {
        ticks.append(tick)
        ensureTimer()
    }

    private func ensureTimer() {
        if timer != nil { return }
        let newTimer = Timer(timeInterval: 1.0 / 120.0, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.frame()
                if self.ticks.isEmpty, let running = self.timer {
                    running.invalidate()
                    self.timer = nil
                }
            }
        }
        RunLoop.main.add(newTimer, forMode: .common)
        timer = newTimer
    }

    private func frame() {
        let now = CACurrentMediaTime()
        // Take the ticks out: a tick may start another motion on this clock.
        let ticks = self.ticks
        self.ticks = []
        let last = self.last
        self.last = now
        var dt = last > 0 ? min(max(now - last, 1.0 / 240.0), 1.0 / 30.0) : 1.0 / 120.0
        // Development aid: `YATT_SLOW=n` runs every motion n times slower.
        if let slow = Double(ProcessInfo.processInfo.environment["YATT_SLOW"] ?? ""), slow > 0 {
            dt /= slow
        }
        var survivors: [ClockTick] = []
        for tick in ticks where tick(dt) {
            survivors.append(tick)
        }
        // New ticks started during this frame come after the survivors.
        self.ticks.append(contentsOf: survivors)
    }
}

/// An animated number (v1 `value.rs Animated`): it follows its law toward
/// its target on its clock and hands every frame's value to its binding.
@MainActor
final class Animated {
    private final class Shared {
        var state = MotionState()
        var target = 0.0
        var running = false
        let law: MotionLaw
        let apply: (Double) -> Void
        var done: (() -> Void)?

        init(law: MotionLaw, apply: @escaping (Double) -> Void) {
            self.law = law
            self.apply = apply
        }
    }

    private let shared: Shared
    private let clock: DisplayClock

    /// Starts at `x`, moves by `law` on `clock`, and shows each value through
    /// `apply`. Reduce Motion swaps the law for `InstantLaw` (as in v1).
    init(clock: DisplayClock, law: MotionLaw, x: Double, apply: @escaping (Double) -> Void) {
        let law: MotionLaw =
            NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? InstantLaw() : law
        self.shared = Shared(law: law, apply: apply)
        self.clock = clock
        shared.state = MotionState(x: x, v: 0)
        shared.target = x
        apply(x)
    }

    var value: Double { shared.state.x }

    /// Jumps to `x` with no motion.
    func set(_ x: Double) {
        shared.target = x
        shared.state = MotionState(x: x, v: 0)
        shared.apply(x)
    }

    /// Sends the value toward `x`, keeping its velocity (a reversal mid-way
    /// turns smoothly). `done` runs once it lands, unless sent elsewhere first.
    func to(_ x: Double, done: (() -> Void)? = nil) {
        shared.target = x
        shared.done = done
        if shared.running { return }
        shared.running = true
        let shared = self.shared
        clock.run { dt in
            var st = shared.state
            let target = shared.target
            shared.law.step(&st, target: target, dt: dt)
            let landed = shared.law.settled(st, target: target)
            if landed {
                st = MotionState(x: target, v: 0)
            }
            shared.state = st
            shared.apply(st.x)
            if landed {
                shared.running = false
                let done = shared.done
                shared.done = nil
                done?()
            }
            return !landed
        }
    }
}

/// The presets, by role (v1 `tuning.rs`; only the ones the popover uses).
enum Tuning {
    /// A dropdown growing out of its anchor (a touch of give, about 0.25 s)
    /// and shrinking back into it (critical, about 0.2 s).
    static let menu = DirectionalLaw(
        up: Spring(mass: 1.0, stiffness: 632.0, damping: 40.2),
        down: Spring(mass: 1.0, stiffness: 987.0, damping: 62.8),
        split: 0.5
    )
    /// Slightly bouncy: a hint of give at the end — the drums' snap and glide.
    static let slight = Spring(mass: 1.0, stiffness: 423.0, damping: 37.0)
    /// The search field stretching out of its button (v1 `tuning.rs SEARCH`).
    static let search = Spring(mass: 1.0, stiffness: 661.0, damping: 46.3)
}
