//! How cards move: each card glides to its place on a critically damped
//! spring, flat and level. No physics: nothing turns, swings, hangs, falls or
//! trails; a dragged card sits under the pointer exactly where it was grabbed
//! and the rest of its group sits right under it.

/// A spring with unit mass: `k` is stiffness, `zeta` the damping ratio (1 = critical).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub k: f64,
    pub zeta: f64,
}

impl Spring {
    pub const fn new(k: f64, zeta: f64) -> Self {
        Self { k, zeta }
    }

    pub(crate) fn damping(self) -> f64 {
        2.0 * self.zeta * self.k.sqrt()
    }
}

/// Settling into a list slot (and the default for a new body): 0.25 s (every card spring settles in 0.2–0.3 s).
pub const PILE: Spring = Spring::new(707.0, 1.0);
/// The window's strip gliding to a new column count.
pub const GLIDE: Spring = Spring::new(707.0, 1.0);
/// The cards of a dragged group into their places on the lead.
pub const LEAD: Spring = Spring::new(1100.0, 1.0);
/// Making room in a list for a dragged card.
pub const SHIFT: Spring = Spring::new(707.0, 1.0);
/// A card going into a slot of another list.
pub const SLOT: Spring = Spring::new(1100.0, 1.0);
/// A dropped card flying home.
pub const FLY: Spring = Spring::new(707.0, 1.0);
/// The most a released card may be moving, points per second.
pub const RELEASE_SPEED: f64 = 450.0;
/// No card moves faster than this, points per second.
const MAX_SPEED: f64 = 6000.0;
/// Followers drawn under the lead of a dragged group; the rest hide until the drop.
pub const TRAIL_SHOWN: usize = 8;
/// Each drawn follower is this much smaller than the one ahead (never below 0.6).
const TRAIL_SHRINK: f64 = 0.05;

/// The `i`-th drawn follower (1-based): its offset down from the lead (none)
/// and its scale.
pub fn trail(i: usize) -> (f64, f64) {
    let i = i.min(TRAIL_SHOWN) as f64;
    (0.0, (1.0 - TRAIL_SHRINK * i).max(0.6))
}

/// How far a scroll moves the fingers (or the wheel) down, in points: with
/// natural scrolling (`inverted`) the delta is the motion itself; without it,
/// the delta opposes it.
pub fn gesture_down(delta_y: f64, inverted: bool) -> f64 {
    if inverted { delta_y } else { -delta_y }
}

/// The stacking order of the `k`-th card of a dragged or landing group (0 =
/// the lead): the lead on top, each next one under the one before.
pub fn group_z(k: usize) -> f64 {
    1000.0 - k as f64
}

/// Whether a card shows its selection ring: while choosing, never while dragging.
pub fn ring_shown(selected: bool, dragging: bool) -> bool {
    selected && !dragging
}

/// Left edge of a `card_w` wide card centred on a column at `x` that is `w` wide.
pub fn centred_left(x: f64, w: f64, card_w: f64) -> f64 {
    (x + (w - card_w) / 2.0).round()
}

/// One card's motion: top-left corner `(x, y)` in a y-down space, gliding to
/// `(tx, ty)` on its spring.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
    pub tx: f64,
    pub ty: f64,
    pub spring: Spring,
}

impl Body {
    pub fn at(x: f64, y: f64) -> Self {
        Self { x, y, vx: 0.0, vy: 0.0, tx: x, ty: y, spring: PILE }
    }

    /// A new place.
    pub fn target(&mut self, x: f64, y: f64) {
        self.tx = x;
        self.ty = y;
    }

    /// Advances by `dt` seconds, in small substeps so stiff springs stay stable.
    pub fn step(&mut self, dt: f64) {
        let steps = (dt / (1.0 / 480.0)).ceil().max(1.0) as usize;
        let h = dt / steps as f64;
        let (k, c) = (self.spring.k, self.spring.damping());
        for _ in 0..steps {
            self.vx += (-k * (self.x - self.tx) - c * self.vx) * h;
            self.vy += (-k * (self.y - self.ty) - c * self.vy) * h;
            self.limit_speed(MAX_SPEED);
            self.x += self.vx * h;
            self.y += self.vy * h;
        }
        if ![self.x, self.y, self.vx, self.vy].iter().all(|v| v.is_finite()) {
            self.settle();
        }
    }

    /// Brings the speed down to at most `max`, keeping its direction.
    pub fn limit_speed(&mut self, max: f64) {
        let v = self.vx.hypot(self.vy);
        if v > max {
            self.vx *= max / v;
            self.vy *= max / v;
        }
    }

    /// Close enough to the target that another frame changes nothing visible.
    pub fn at_rest(&self) -> bool {
        (self.x - self.tx).abs() < 0.25
            && (self.y - self.ty).abs() < 0.25
            && self.vx.abs() < 2.0
            && self.vy.abs() < 2.0
    }

    pub fn settle(&mut self) {
        self.x = self.tx;
        self.y = self.ty;
        self.vx = 0.0;
        self.vy = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_reaches_its_place_and_rests() {
        let mut b = Body::at(0.0, 0.0);
        b.target(100.0, 40.0);
        for _ in 0..240 {
            b.step(1.0 / 120.0);
        }
        assert!(b.at_rest(), "{b:?}");
    }
}
