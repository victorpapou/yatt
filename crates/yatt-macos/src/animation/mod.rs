//! The motion engine, in layers. Each layer knows only the one under it, so
//! any of them can be swapped without touching the rest:
//!
//! 1. [`law`]: how a value moves toward its target (a spring with mass,
//!    stiffness and damping). Plain math, no AppKit, tested anywhere.
//! 2. [`tuning`]: the named presets, measured from the reference recording of
//!    Radian. Components ask for a preset by its role, never for numbers.
//! 3. [`clock`]: what ticks the frames (the display's own link, as Radian does;
//!    a timer where there is no view to hang it on).
//! 4. [`value`]: an animated number: a law, a clock and where it goes.
//! 5. [`bind`]: puts a number on a view or a layer (alpha, origin, scale, blur).
//!
//! Components (the header, the inspector, settings) only build values from a
//! preset and a binding (see ARCHITECTURE.md).

pub mod law;
pub mod tuning;
#[cfg(target_os = "macos")]
pub mod clock;
#[cfg(target_os = "macos")]
pub mod value;
#[cfg(target_os = "macos")]
pub mod bind;
