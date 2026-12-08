//! Glass-button descriptions for the native AppKit facade. Geometry comes from
//! `theme::tokens`; the facade only knows how to turn these into NSViews.

use gpui_kit::Window;
use raw_window_handle::HasWindowHandle;
use yatt_macos::{Anchor, GlassSpec, GlyphFont, GlyphRun};

use crate::theme::tokens::{color, glyph, size, text};

pub fn install(window: &Window) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    yatt_macos::install_glass(handle, &specs());
}

fn specs() -> Vec<GlassSpec> {
    let main_width = size::WINDOW_WIDTH - size::PANE_W;
    let primary = color::GLYPH_PRIMARY_60.a as f64;
    let chevron = color::GLYPH_PRIMARY_30.a as f64;

    vec![
        capsule(
            Anchor::Right,
            main_width - size::SEARCH_RIGHT_INSET,
            size::TITLEBAR_ITEM_TOP,
            size::TITLEBAR_ITEM_SIZE,
            size::TITLEBAR_ITEM_SIZE,
            vec![icon(
                glyph::MAGNIFYINGGLASS,
                text::BUTTON_ICON_SIZE,
                primary,
            )],
        ),
        capsule(
            Anchor::Left,
            size::HEADER_PLAY_LEFT,
            size::TITLEBAR_H + size::HEADER_BUTTON_TOP,
            size::PLAY_W,
            size::HEADER_BUTTON_H,
            vec![icon(glyph::PLAY_FILL, text::BUTTON_ICON_SIZE, primary)],
        ),
        capsule(
            Anchor::Left,
            size::HEADER_POMODORO_LEFT,
            size::TITLEBAR_H + size::HEADER_BUTTON_TOP,
            size::POMODORO_W,
            size::HEADER_BUTTON_H,
            vec![
                // Tomato frame 20 × 25 at (6, 1.5) inside the 50 × 28 inner box.
                run(
                    glyph::TOMATO,
                    GlyphFont::System(text::POMODORO_SIZE as f64),
                    1.0,
                    10.0,
                    8.0,
                    20.0,
                    20.0,
                ),
                // Chevron frame 12 × 10 at (32, 9) inside the same inner box.
                run(
                    &glyph::CHEVRON_DOWN.to_string(),
                    GlyphFont::SfPro(text::CHEVRON_SIZE as f64),
                    chevron,
                    36.0,
                    13.0,
                    12.0,
                    10.0,
                ),
            ],
        ),
        capsule(
            Anchor::Right,
            main_width + size::PANE_TOGGLE_LEFT,
            size::TITLEBAR_ITEM_TOP,
            size::TITLEBAR_ITEM_SIZE,
            size::TITLEBAR_ITEM_SIZE,
            vec![icon(glyph::SIDEBAR, text::BUTTON_ICON_SIZE, primary)],
        ),
        capsule(
            Anchor::Right,
            main_width + size::PANE_CLOSE_LEFT,
            size::TITLEBAR_ITEM_TOP,
            size::TITLEBAR_ITEM_SIZE,
            size::TITLEBAR_ITEM_SIZE,
            vec![icon(glyph::XMARK, text::BUTTON_ICON_SIZE, primary)],
        ),
    ]
}

fn capsule(
    anchor: Anchor,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    glyphs: Vec<GlyphRun>,
) -> GlassSpec {
    GlassSpec {
        anchor,
        left: left as f64,
        top: top as f64,
        width: width as f64,
        height: height as f64,
        glyphs,
    }
}

/// A glyph centred in a 36 pt capsule.
fn icon(icon: char, font_size: f32, alpha: f64) -> GlyphRun {
    run(
        &icon.to_string(),
        GlyphFont::SfPro(font_size as f64),
        alpha,
        0.0,
        10.0,
        size::TITLEBAR_ITEM_SIZE as f64,
        16.0,
    )
}

fn run(
    text: &str,
    font: GlyphFont,
    alpha: f64,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
) -> GlyphRun {
    GlyphRun {
        text: text.to_owned(),
        font,
        alpha,
        left,
        top,
        width,
        height,
    }
}
