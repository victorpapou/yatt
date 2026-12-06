//! Layer 2: the presets, by role. Measured from the Radian reference
//! recording (240 fps); change a number here and every use follows.
//! Every one settles (within 1%) in 0.2–0.3 s: no motion in the app is longer.

use super::law::{Directional, Spring};

/// The sidebar (inspector) sliding open and shut: critical, no bounce,
/// settled in 0.25 s.
pub const SIDEBAR: Spring = Spring::new(1.0, 712.0, 53.4);
/// The header's title and clock trading places, and anything that slides in
/// the header row: critical, settled in 0.25 s.
pub const HEADER_SWAP: Spring = Spring::new(1.0, 718.0, 53.7);
/// A header button coming in or going (scale and alpha): a touch of give.
pub const HEADER_BUTTON: Spring = Spring::new(1.0, 420.0, 35.0);
/// A fade that goes with a slide (content of a pane, a glyph).
pub const FADE: Spring = Spring::new(1.0, 900.0, 60.0);
/// Settings: pages and the title morph.
pub const SETTINGS: Spring = Spring::new(1.0, 704.0, 53.0);
/// A dropdown growing out of its anchor (a touch of give, about 0.25 s) and
/// shrinking back into it (critical, about 0.2 s).
pub const MENU: Directional = Directional {
    up: Spring::new(1.0, 632.0, 40.2),
    down: Spring::new(1.0, 987.0, 62.8),
    split: 0.5,
};
/// Three characters of the same 0.25 s motion, to pick per element.
/// Very eased: critical, no bounce at all.
pub const EASED: Spring = Spring::new(1.0, 710.0, 53.3);
/// Slightly bouncy: a hint of give at the end.
pub const SLIGHT: Spring = Spring::new(1.0, 423.0, 37.0);
/// Strongly bouncy: a visible overshoot.
pub const BOUNCY: Spring = Spring::new(1.0, 637.0, 40.4);

/// The search button stretching into its field and folding back: SLIGHT
/// at 0.2 s.
pub const SEARCH: Spring = Spring::new(1.0, 661.0, 46.3);
