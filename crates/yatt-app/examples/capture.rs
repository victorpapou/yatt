//! Renders the board offscreen with GPUI's real Metal renderer and writes a
//! PPM next to the place named by `YATT_CAPTURE`. Development tool for visual
//! checks; the native glass capsules are not part of this image.
//!
//! Usage: `YATT_CAPTURE=/tmp/board.ppm cargo run --example capture`

use std::sync::Arc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::*;

use yatt_app::board::BoardView;
use yatt_app::theme::tokens::size;

fn main() {
    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    cx.update(gpui_kit_block_editor::init);

    let (handle, _) = cx
        .update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(size::WINDOW_WIDTH), px(size::WINDOW_HEIGHT)),
                        cx,
                    ))),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| BoardView::new(window, cx)),
            )
        })
        .expect("open the board window");

    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .expect("draw the board");

    let image = cx.capture_screenshot(handle).expect("capture the board");
    let path = std::env::var("YATT_CAPTURE").unwrap_or_else(|_| "board.ppm".into());
    let mut ppm = format!("P6\n{} {}\n255\n", image.width(), image.height()).into_bytes();
    for pixel in image.pixels() {
        ppm.extend_from_slice(&pixel.0[..3]);
    }
    std::fs::write(&path, ppm).expect("write the capture");
    println!("captured {}x{} to {path}", image.width(), image.height());
}
