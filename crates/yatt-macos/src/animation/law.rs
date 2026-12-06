//! Layer 1: the law of motion. A value with a velocity chases a target.

/// Where a value is and how fast it goes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct State {
    pub x: f64,
    pub v: f64,
}

/// Moves a [`State`] toward a target over time. Implement it to change how
/// everything moves (a curve, a different spring) without touching the rest.
pub trait Law {
    /// Advances `s` toward `target` by `dt` seconds.
    fn step(&self, s: &mut State, target: f64, dt: f64);
    /// Close enough to `target` and slow enough to stop ticking.
    fn settled(&self, s: &State, target: f64) -> bool {
        (s.x - target).abs() < 1e-3 && s.v.abs() < 1e-2
    }
}

/// A damped spring, as Core Animation's CASpringAnimation and Radian's own
/// animator describe it: mass, stiffness and damping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub mass: f64,
    pub stiffness: f64,
    pub damping: f64,
}

impl Spring {
    pub const fn new(mass: f64, stiffness: f64, damping: f64) -> Self {
        Self { mass, stiffness, damping }
    }

    /// A spring that settles in about `response` seconds per oscillation with
    /// `zeta` of critical damping (1 = no bounce), as SwiftUI states it.
    pub fn response(response: f64, zeta: f64) -> Self {
        let w = std::f64::consts::TAU / response;
        Self { mass: 1.0, stiffness: w * w, damping: 2.0 * zeta * w }
    }

    /// The damping ratio: 1 is critical, below bounces.
    pub fn zeta(&self) -> f64 {
        self.damping / (2.0 * (self.stiffness * self.mass).sqrt())
    }
}

impl Law for Spring {
    fn step(&self, s: &mut State, target: f64, dt: f64) {
        // Fixed substeps of semi-implicit Euler: stable for the stiffest preset.
        const SUB: f64 = 1.0 / 2000.0;
        let n = (dt / SUB).ceil().max(1.0) as usize;
        let h = dt / n as f64;
        for _ in 0..n {
            let a = (-self.stiffness * (s.x - target) - self.damping * s.v) / self.mass;
            s.v += a * h;
            s.x += s.v * h;
        }
    }
}

/// One spring on the way up, another on the way down: a menu opens on
/// `up` and shuts on `down`, chosen by where the target lies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Directional {
    pub up: Spring,
    pub down: Spring,
    /// Targets at or above this go `up`.
    pub split: f64,
}

impl Law for Directional {
    fn step(&self, s: &mut State, target: f64, dt: f64) {
        if target >= self.split { self.up.step(s, target, dt) } else { self.down.step(s, target, dt) }
    }
}

/// No motion: the value is at its target at once (Reduce Motion).
#[derive(Debug, Clone, Copy, Default)]
pub struct Instant;

impl Law for Instant {
    fn step(&self, s: &mut State, target: f64, _dt: f64) {
        *s = State { x: target, v: 0.0 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(law: &impl Law, secs: f64) -> (State, f64) {
        let mut s = State { x: 0.0, v: 0.0 };
        let mut peak: f64 = 0.0;
        let mut t = 0.0;
        while t < secs {
            law.step(&mut s, 1.0, 1.0 / 120.0);
            peak = peak.max(s.x);
            t += 1.0 / 120.0;
        }
        (s, peak)
    }

    #[test]
    fn a_critical_spring_lands_without_overshoot() {
        let sp = Spring::response(0.35, 1.0);
        assert!((sp.zeta() - 1.0).abs() < 1e-9);
        let (s, peak) = run(&sp, 1.0);
        assert!((s.x - 1.0).abs() < 1e-3);
        assert!(peak <= 1.0 + 1e-6);
    }

    #[test]
    fn an_underdamped_spring_bounces_and_settles() {
        let (s, peak) = run(&Spring::response(0.4, 0.6), 2.0);
        assert!(peak > 1.02);
        assert!(Spring::response(0.4, 0.6).settled(&s, 1.0));
    }

    #[test]
    fn the_stiffest_preset_stays_stable() {
        let (s, peak) = run(&super::super::tuning::SIDEBAR, 1.0);
        assert!((s.x - 1.0).abs() < 1e-3 && peak < 1.01);
    }

    #[test]
    fn instant_jumps() {
        let mut s = State::default();
        Instant.step(&mut s, 5.0, 0.0);
        assert_eq!(s, State { x: 5.0, v: 0.0 });
    }
}
