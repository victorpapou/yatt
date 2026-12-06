//! yatt's native AppKit views. They render [`Snapshot`]s built by the app and
//! report [`UiEvent`]s back; they know nothing about the engine or storage.

pub mod eventlog;
pub mod model;
pub mod cardmotion;
pub mod animation;

#[cfg(target_os = "macos")]
mod alert;
#[cfg(target_os = "macos")]
mod board;
#[cfg(target_os = "macos")]
mod classes;
#[cfg(target_os = "macos")]
mod durations;
#[cfg(target_os = "macos")]
mod editor;
#[cfg(target_os = "macos")]
mod mdspans;
#[cfg(target_os = "macos")]
mod menubar;
#[cfg(target_os = "macos")]
mod modal;
#[cfg(target_os = "macos")]
pub mod motion;
mod notes;
#[cfg(target_os = "macos")]
mod notify;
#[cfg(target_os = "macos")]
mod palette;
mod picker;
mod glassmenu;
mod searchglass;
mod settings;
mod taskwindow;
mod tags;
mod timeedit;
#[cfg(target_os = "macos")]
mod style;
#[cfg(target_os = "macos")]
mod titlerow;
#[cfg(target_os = "macos")]
mod window;

#[cfg(target_os = "macos")]
pub use alert::{alert, confirm};
pub use model::{
    CardSnap, ColumnSnap, LogEntry, Snapshot, TimerSnap, UiEvent, format_clock, format_duration, moves_into,
};
#[cfg(target_os = "macos")]
pub use notify::MacNotifier;
#[cfg(target_os = "macos")]
pub use modal::{checklist, hashtags};
pub use objc2::MainThreadMarker;
#[cfg(target_os = "macos")]
pub use window::{DemoMouse, DemoPointer, MainWindow, Sink};
