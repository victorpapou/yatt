//! Values from `design/tokens.md`. Nothing visual may be defined outside this
//! module: colors, type sizes, geometry and glyph code points all live here.
#![allow(dead_code)]

pub mod color {
    use gpui_kit::Rgba;

    /// `#rrggbb` — opaque.
    const fn rgb(hex: u32) -> Rgba {
        Rgba {
            r: ((hex >> 16) & 0xff) as f32 / 255.0,
            g: ((hex >> 8) & 0xff) as f32 / 255.0,
            b: (hex & 0xff) as f32 / 255.0,
            a: 1.0,
        }
    }

    /// `#rrggbbaa`.
    const fn rgba(hex: u32) -> Rgba {
        Rgba {
            r: ((hex >> 24) & 0xff) as f32 / 255.0,
            g: ((hex >> 16) & 0xff) as f32 / 255.0,
            b: ((hex >> 8) & 0xff) as f32 / 255.0,
            a: (hex & 0xff) as f32 / 255.0,
        }
    }

    /// `#121212` — detail pane, window glass fallback.
    pub const WINDOW_BG: Rgba = rgb(0x121212);
    /// `#1e1e1e` — main area (titlebar, header, columns).
    pub const CONTENT_BG: Rgba = rgb(0x1e1e1e);
    /// `#ffffff33` — window outline (drawn natively).
    pub const WINDOW_BORDER: Rgba = rgba(0xffffff33);
    /// `#ffffff1a`, 0.67 pt — main area / detail pane border.
    pub const PANE_BORDER: Rgba = rgba(0xffffff1a);
    /// `#ffffff0d` — column dividers and the line under column headers.
    pub const DIVIDER: Rgba = rgba(0xffffff0d);
    /// `#ffffff1a`, 1 pt — «Подзадачи» line.
    pub const DIVIDER_STRONG: Rgba = rgba(0xffffff1a);
    /// `#fffffff5` — task and subtask text, checked checkmark.
    pub const TEXT_PRIMARY: Rgba = rgba(0xfffffff5);
    /// `#ffffff` — «Мои задачи», selected-task title.
    pub const TEXT_TITLE: Rgba = rgb(0xffffff);
    /// `#ffffff40` — column titles, section labels, column icons.
    pub const TEXT_SECONDARY: Rgba = rgba(0xffffff40);
    /// `#4d4d4d` — placeholder row text.
    pub const TEXT_PLACEHOLDER: Rgba = rgb(0x4d4d4d);
    /// `#4d4d4d` — drag-handle dots.
    pub const HANDLE: Rgba = rgb(0x4d4d4d);
    /// `#262626` — nesting connector and inactive checkbox border.
    pub const TREE_LINE: Rgba = rgb(0x262626);
    /// `#0091ff` — checked checkbox fill.
    pub const CHECKBOX_ON: Rgba = rgb(0x0091ff);
    /// `#ffffff0d` — second fill on the checked checkbox.
    pub const CHECKBOX_ON_HIGHLIGHT: Rgba = rgba(0xffffff0d);
    /// `#121212` — unchecked checkbox fill.
    pub const CHECKBOX_OFF_BG: Rgba = rgb(0x121212);
    /// `#4d4d4d`, 1 pt inside — unchecked checkbox border.
    pub const CHECKBOX_OFF_BORDER: Rgba = rgb(0x4d4d4d);
    /// `#262626`, 1 pt inside — placeholder-row checkbox border.
    pub const CHECKBOX_INACTIVE_BORDER: Rgba = rgb(0x262626);
    /// `#1e1e1e` — dragged task card.
    pub const DRAG_CARD_BG: Rgba = rgb(0x1e1e1e);
    /// `#ffffff1a`, 1 pt inside — dragged task card border.
    pub const DRAG_CARD_BORDER: Rgba = rgba(0xffffff1a);
    /// `#ffffff05` — drop-preview row.
    pub const DROP_PREVIEW_BG: Rgba = rgba(0xffffff05);

    /// `text_primary` at 60%, as the glass-button glyphs are drawn.
    pub const GLYPH_PRIMARY_60: Rgba = Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.96 * 0.6,
    };
    /// `text_primary` at 30%, as the pomodoro chevron is drawn.
    pub const GLYPH_PRIMARY_30: Rgba = Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.96 * 0.3,
    };
}

/// Geometry in points, as listed in `design/tokens.md`.
pub mod size {
    /// Default window: the Sketch frame. The detail pane keeps its 400 pt, so
    /// the main area is 1040 pt and the four columns scroll horizontally until
    /// the window is wide enough. Deliberately fits a 1512 pt laptop display.
    pub const WINDOW_WIDTH: f32 = 1440.0;
    pub const WINDOW_HEIGHT: f32 = 879.0;
    /// DESIGN-TODO: the design does not specify a minimum window size.
    pub const WINDOW_MIN_WIDTH: f32 = 800.0;
    pub const WINDOW_MIN_HEIGHT: f32 = 600.0;

    pub const WINDOW_RADIUS: f32 = 16.0;

    pub const TITLEBAR_H: f32 = 52.0;
    pub const HEADER_H: f32 = 44.0;
    pub const COLUMN_HEADER_H: f32 = 52.0;
    pub const COLUMNS_TOP: f32 = TITLEBAR_H + HEADER_H;
    pub const COLUMN_MIN_W: f32 = 300.0;
    pub const COLUMN_COUNT: u16 = 4;

    pub const PANE_W: f32 = 400.0;
    pub const PANE_BOTTOM_BAR_H: f32 = 52.0;

    pub const TRAFFIC_LIGHT_LEFT: f32 = 18.0;
    /// Container origin for a 14 pt light centred at y = 26.
    pub const TRAFFIC_LIGHT_TOP: f32 = 19.0;

    pub const TITLE_LEFT: f32 = 24.0;
    pub const TITLE_WIDTH: f32 = 197.0;
    pub const TITLE_GAP: f32 = 16.0;
    pub const HEADER_BUTTON_TOP: f32 = 6.0;
    pub const HEADER_PLAY_LEFT: f32 = 237.0;
    pub const HEADER_POMODORO_LEFT: f32 = 281.0;
    pub const HEADER_BUTTON_H: f32 = 36.0;
    pub const PLAY_W: f32 = 36.0;
    pub const POMODORO_W: f32 = 58.0;
    pub const BUTTON_GAP: f32 = 8.0;

    pub const TITLEBAR_ITEM_TOP: f32 = 8.0;
    pub const TITLEBAR_ITEM_SIZE: f32 = 36.0;
    /// Search button left = main width − 88.
    pub const SEARCH_RIGHT_INSET: f32 = 88.0;
    /// Avatar left = main width − 44.
    pub const AVATAR_RIGHT_INSET: f32 = 44.0;
    /// Detail-pane toggle, local to the pane.
    pub const PANE_TOGGLE_LEFT: f32 = 8.0;
    /// Detail-pane close, local to the pane.
    pub const PANE_CLOSE_LEFT: f32 = 356.0;

    pub const COLUMN_HEADER_PAD_X: f32 = 24.0;
    pub const COLUMN_HEADER_PAD_Y: f32 = 16.0;
    pub const COLUMN_ICON_BOX: f32 = 16.0;
    pub const COLUMN_ICON_GAP: f32 = 8.0;

    pub const LIST_PAD_X: f32 = 12.0;
    pub const LIST_PAD_Y: f32 = 12.0;
    pub const LIST_INNER_PAD_X: f32 = 4.0;
    pub const ROW_GAP: f32 = 4.0;
    pub const ROW_MIN_H: f32 = 32.0;
    pub const ROW_PAD_X: f32 = 8.0;
    pub const ROW_PAD_Y: f32 = 6.0;
    pub const CHECKBOX_SIZE: f32 = 16.0;
    pub const CHECKBOX_RADIUS: f32 = 4.0;
    pub const ROW_TEXT_GAP: f32 = 8.0;
    pub const NESTING_STEP: f32 = 24.0;

    pub const HAIRLINE: f32 = 0.67;
    pub const DIVIDER: f32 = 1.0;

    pub const CARD_RADIUS: f32 = 12.0;
}

/// Typography from `design/tokens.md`.
pub mod text {
    use gpui_kit::FontWeight;

    pub const FAMILY: &str = "SF Pro";

    pub const APP_TITLE_SIZE: f32 = 34.0;
    pub const APP_TITLE_LINE: f32 = 41.0;
    pub const APP_TITLE_WEIGHT: FontWeight = FontWeight::BOLD;

    pub const TASK_SIZE: f32 = 14.0;
    pub const TASK_LINE: f32 = 20.0;

    pub const COLUMN_TITLE_SIZE: f32 = 14.0;
    pub const COLUMN_TITLE_LINE: f32 = 20.0;

    pub const PLACEHOLDER_SIZE: f32 = 14.0;
    pub const PLACEHOLDER_LINE: f32 = 20.0;

    pub const DETAIL_TITLE_SIZE: f32 = 22.0;
    pub const DETAIL_TITLE_LINE: f32 = 28.0;
    pub const DETAIL_SECTION_SIZE: f32 = 15.0;
    pub const DETAIL_SECTION_LINE: f32 = 22.0;
    pub const DETAIL_TASK_SIZE: f32 = 15.0;
    pub const DETAIL_TASK_LINE: f32 = 22.0;

    pub const COLUMN_ICON_SIZE: f32 = 14.0;
    pub const BUTTON_ICON_SIZE: f32 = 13.0;
    pub const CHEVRON_SIZE: f32 = 8.0;
    pub const CHECKMARK_SIZE: f32 = 12.0;
    pub const POMODORO_SIZE: f32 = 15.0;
}

/// SF Symbol-ish glyphs from the SF Pro font, as code points in `design/icons/README.md`.
pub mod glyph {
    /// tray
    pub const TRAY: char = '\u{100223}';
    /// hammer
    pub const HAMMER: char = '\u{100644}';
    /// eyes
    pub const EYES: char = '\u{1009a7}';
    /// checkmark — DESIGN-TODO: the fourth column icon is not in the sketch.
    pub const CHECKMARK: char = '\u{100185}';
    /// magnifyingglass
    pub const MAGNIFYINGGLASS: char = '\u{1002ab}';
    /// play.fill
    pub const PLAY_FILL: char = '\u{100284}';
    /// chevron.down
    pub const CHEVRON_DOWN: char = '\u{100188}';
    /// xmark
    pub const XMARK: char = '\u{100184}';
    /// sidebar toggle
    pub const SIDEBAR: char = '\u{102817}';
    /// tomato, Apple Color Emoji
    pub const TOMATO: &str = "🍅";
}

/// Interface strings, verbatim from the Sketch mock.
pub mod string {
    pub const APP_TITLE: &str = "Мои задачи";
    pub const COLUMN_TITLES: [&str; 4] = ["Бэклог", "В работе", "На ревью", "Готово"];
    pub const PLACEHOLDER: &str = "Type new task...";
}
