//! Layer 2: the presets, by role. Measured from the Radian reference
//! recording (240 fps); change a number here and every use follows.

use super::law::Spring;

/// The sidebar (inspector) opening and shutting: Radian's lands in 25–30 ms,
/// no bounce. Critical, ω0 ≈ 220 rad/s.
pub const SIDEBAR: Spring = Spring::new(1.0, 48_400.0, 440.0);
/// The header's title and clock trading places, and anything that slides in
/// the header row: critical, settled in about a third of a second.
pub const HEADER_SWAP: Spring = Spring::new(1.0, 322.0, 36.0);
/// A header button coming in or going (scale and alpha): a touch of give.
pub const HEADER_BUTTON: Spring = Spring::new(1.0, 420.0, 35.0);
/// A fade that goes with a slide (content of a pane, a glyph).
pub const FADE: Spring = Spring::new(1.0, 900.0, 60.0);
/// Settings: pages and the title morph.
pub const SETTINGS: Spring = Spring::new(1.0, 300.0, 34.6);
