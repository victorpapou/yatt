use gpui_kit::*;

use yatt_app::board;
use yatt_app::glass;
use yatt_app::theme::tokens::{size, string};

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            gpui_kit_block_editor::init(cx);
            yatt_macos::set_dark_appearance();
            cx.activate(true);

            let (window, _view) = gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(size::WINDOW_WIDTH), px(size::WINDOW_HEIGHT)),
                        cx,
                    ))),
                    titlebar: Some(TitlebarOptions {
                        title: Some(string::APP_TITLE.into()),
                        appears_transparent: true,
                        traffic_light_position: Some(point(
                            px(size::TRAFFIC_LIGHT_LEFT),
                            px(size::TRAFFIC_LIGHT_TOP),
                        )),
                    }),
                    window_min_size: Some(size(
                        px(size::WINDOW_MIN_WIDTH),
                        px(size::WINDOW_MIN_HEIGHT),
                    )),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| board::BoardView::new(window, cx)),
            )
            .expect("open the main window");

            // The window is fully created here, so the AppKit content view is
            // attached to it and can host the glass overlay.
            let _ = window.update(cx, |_, window, _| glass::install(window));
        });
}
