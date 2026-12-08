//! The static Phase 1 board: native window, titlebar row, app header, four
//! columns and the detail-pane shell. Column contents arrive in Phase 2.

use std::sync::Arc;

use gpui_kit::*;

use crate::theme::tokens::{color, glyph, size, string, text};

pub struct BoardView {
    avatar: Arc<Image>,
}

impl BoardView {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            avatar: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../../design/images/avatar@2x.png").to_vec(),
            )),
        }
    }
}

impl Render for BoardView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_row()
            .overflow_hidden()
            .bg(color::CONTENT_BG)
            .child(self.main_area())
            .child(detail_pane())
    }
}

impl BoardView {
    fn main_area(&self) -> impl IntoElement {
        div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex()
            .flex_col()
            .bg(color::CONTENT_BG)
            .child(self.titlebar())
            .child(header())
            .child(columns())
    }

    fn titlebar(&self) -> impl IntoElement {
        div()
            .h(px(size::TITLEBAR_H))
            .flex_none()
            .flex()
            .items_center()
            .justify_end()
            .pr(px(size::BUTTON_GAP))
            // Search and avatar are right-aligned in the main area. The glass
            // capsule of the search button is drawn by the AppKit facade.
            .child(div().size(px(size::TITLEBAR_ITEM_SIZE)))
            .child(div().w(px(size::BUTTON_GAP)))
            .child(
                img(self.avatar.clone())
                    .size(px(size::TITLEBAR_ITEM_SIZE))
                    .rounded_full()
                    .opacity(0.9),
            )
    }
}

fn header() -> impl IntoElement {
    div()
        .h(px(size::HEADER_H))
        .flex_none()
        .flex()
        .items_start()
        .pl(px(size::TITLE_LEFT))
        .child(
            div()
                .w(px(size::TITLE_WIDTH))
                .h_full()
                .flex()
                .items_center()
                .child(
                    label(
                        string::APP_TITLE,
                        text::APP_TITLE_SIZE,
                        text::APP_TITLE_LINE,
                        text::APP_TITLE_WEIGHT,
                        color::TEXT_TITLE,
                    )
                    .whitespace_nowrap(),
                ),
        )
        .child(div().w(px(size::TITLE_GAP)))
        .child(header_button_slot(size::PLAY_W))
        .child(div().w(px(size::BUTTON_GAP)))
        .child(header_button_slot(size::POMODORO_W))
}

/// An empty slot under a native glass capsule drawn by the AppKit facade.
fn header_button_slot(width: f32) -> impl IntoElement {
    div()
        .mt(px(size::HEADER_BUTTON_TOP))
        .w(px(width))
        .h(px(size::HEADER_BUTTON_H))
}

fn columns() -> impl IntoElement {
    div().flex_1().min_h(px(0.0)).flex().flex_col().child(
        div()
            .id("columns-scroll")
            .flex_1()
            .min_h(px(0.0))
            .overflow_x_scroll()
            .child(
                div()
                    .w_full()
                    .min_w(px(size::COLUMN_MIN_W * size::COLUMN_COUNT as f32))
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(column_headers())
                    .child(column_bodies()),
            ),
    )
}

fn column_headers() -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .h(px(size::COLUMN_HEADER_H))
        .children((0..string::COLUMN_TITLES.len()).map(column_header))
}

fn column_header(index: usize) -> impl IntoElement {
    let icon = [
        glyph::TRAY,
        glyph::HAMMER,
        glyph::EYES,
        // DESIGN-TODO: the fourth column icon is not in the sketch.
        glyph::CHECKMARK,
    ][index];

    div()
        .flex_1()
        .min_w(px(size::COLUMN_MIN_W))
        .h_full()
        .px(px(size::COLUMN_HEADER_PAD_X))
        .flex()
        .items_center()
        .gap(px(size::COLUMN_ICON_GAP))
        .border_b(px(size::DIVIDER))
        .border_color(color::DIVIDER)
        .child(
            div()
                .size(px(size::COLUMN_ICON_BOX))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph_label(
                    icon,
                    text::COLUMN_ICON_SIZE,
                    color::TEXT_SECONDARY,
                )),
        )
        .child(
            label(
                string::COLUMN_TITLES[index],
                text::COLUMN_TITLE_SIZE,
                text::COLUMN_TITLE_LINE,
                FontWeight::NORMAL,
                color::TEXT_SECONDARY,
            )
            .whitespace_nowrap(),
        )
}

fn column_bodies() -> impl IntoElement {
    div()
        .flex()
        .flex_1()
        .min_h(px(0.0))
        .children((0..string::COLUMN_TITLES.len()).map(column_body))
}

fn column_body(index: usize) -> impl IntoElement {
    div()
        .id(("column-body", index))
        .flex_1()
        .min_w(px(size::COLUMN_MIN_W))
        .h_full()
        .overflow_y_scroll()
        .border_r(px(size::HAIRLINE))
        .border_color(color::DIVIDER)
        .child(
            div()
                // List x = 12, list inner padding 4 → row x = 16.
                .px(px(size::LIST_PAD_X + size::LIST_INNER_PAD_X))
                .pt(px(size::LIST_PAD_Y))
                .pb(px(size::LIST_PAD_Y))
                .flex()
                .flex_col()
                .gap(px(size::ROW_GAP))
                // The «Type new task...» placeholder belongs to the first
                // column only (user decision, 2026-12-08).
                .children(
                    (0..string::COLUMN_TITLES.len())
                        .filter(move |index| *index == 0)
                        .map(|_| placeholder_row()),
                ),
        )
}

fn placeholder_row() -> impl IntoElement {
    div()
        .w_full()
        .min_h(px(size::ROW_MIN_H))
        .px(px(size::ROW_PAD_X))
        .py(px(size::ROW_PAD_Y))
        .flex()
        .items_center()
        .gap(px(size::ROW_TEXT_GAP))
        .child(
            div()
                .size(px(size::CHECKBOX_SIZE))
                .flex_none()
                .rounded(px(size::CHECKBOX_RADIUS))
                .border(px(size::DIVIDER))
                .border_color(color::CHECKBOX_INACTIVE_BORDER),
        )
        .child(div().flex_1().min_w(px(0.0)).child(label(
            string::PLACEHOLDER,
            text::PLACEHOLDER_SIZE,
            text::PLACEHOLDER_LINE,
            FontWeight::NORMAL,
            color::TEXT_PLACEHOLDER,
        )))
}

/// The right pane shell. Phase 4 fills in the selected task and its subtasks.
/// DESIGN-TODO: the empty-pane state is not in the sketch.
fn detail_pane() -> impl IntoElement {
    div()
        .w(px(size::PANE_W))
        .h_full()
        .flex_none()
        .bg(color::WINDOW_BG)
        .border_l(px(size::HAIRLINE))
        .border_color(color::PANE_BORDER)
        .flex()
        .flex_col()
        .child(div().h(px(size::TITLEBAR_H)).flex_none())
        .child(div().flex_1().min_h(px(0.0)))
        .child(div().h(px(size::PANE_BOTTOM_BAR_H)).flex_none())
}

fn label(value: &'static str, size: f32, line: f32, weight: FontWeight, color: Rgba) -> Div {
    div()
        .font_family(text::FAMILY)
        .text_size(px(size))
        .line_height(px(line))
        .font_weight(weight)
        .text_color(color)
        .child(SharedString::from(value))
}

fn glyph_label(icon: char, size: f32, color: Rgba) -> Div {
    div()
        .font_family(text::FAMILY)
        .text_size(px(size))
        .line_height(px(size))
        .text_color(color)
        .child(SharedString::from(icon.to_string()))
}
