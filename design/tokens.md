# Design tokens — Задачник

Source of truth: `~/Documents/Experiments.sketch`, section **«Агент кскскс»**
(`452E1206-8169-4EB4-BFA7-50E0A9A8FF0C`), frame **«Windows/Dark/Default + Title + Sidebar/Active Copy 2»**
(`EFAD0FA3-A46F-4CE5-8AF8-66298BF5DFAE`, 1440 × 879), plus the
**«Check States»** components (`3C0D457D-3D3B-4145-983A-D91103E0B98F`).

Everything below was read from the Sketch layer styles/frames through Sketch MCP
on 2026-12-08, or measured on the 2× export `design/screens/board@2x.png`.
No value is invented. If a state is missing from the source, it is listed under
**DESIGN-TODO** at the end — do not fill the gap silently.

The frame is a macOS window. The window itself (corners, shadow, traffic lights)
is drawn with native window chrome; only the content below is custom-drawn.

**User decisions of 2026-12-08 (override the three-column sketch):** the board
has four columns — «Бэклог», «В работе», «На ревью», «Готово» — and the columns
are equal-width, flexible, with a 300 pt minimum. When the window is narrower
than four minimum columns, the columns area scrolls horizontally instead of
shrinking further. The default window is therefore **1440 × 879** — the Sketch
frame — after the user asked to make the default smaller than the earlier
1600 × 879 proposal; growing the window stretches the columns equally. The
placeholder row is the **first** row of a column, as positioned in the sketch,
and **only in the first column** (user decision of 2026-12-08, overriding the
sketch). Round buttons use a native AppKit material (no solid approximation). SF Symbols
render from the system font, and the window chrome is native.

---

## 1. Palette

All colors are RGBA. `#rrggbbaa` = the value in Sketch.

| Token | Value | Used for |
|---|---|---|
| `window_bg` | `#121212` | right detail pane, window glass fallback |
| `content_bg` | `#1e1e1e` | main area (titlebar, header, columns) |
| `window_border` | `#ffffff33` (20 % white), 1 px | window outline (native) |
| `pane_border` | `#ffffff1a` (10 % white), 0.67 px | border between main area and detail pane |
| `divider` | `#ffffff0d` (5 % white), 0.67 px | column dividers, line under column headers |
| `divider_strong` | `#ffffff1a` (10 % white), 1 px | line right of «Подзадачи» |
| `text_primary` | `#fffffff5` (96 % white) | task text, subtask text, checkbox check |
| `text_title` | `#ffffff` | «Мои задачи», detail-pane task title |
| `text_secondary` | `#ffffff40` (25 % white) | column titles, «Подзадачи» label, column icons |
| `text_placeholder` | `#4d4d4d` | «Type new task…» |
| `handle` | `#4d4d4d` | drag handle dots |
| `tree_line` | `#262626` | nesting connector, inactive checkbox border |
| `checkbox_on` | `#0091ff` | checked checkbox fill |
| `checkbox_on_highlight` | `#ffffff0d` | second fill on checked checkbox |
| `checkbox_off_bg` | `#121212` | unchecked checkbox fill |
| `checkbox_off_border` | `#4d4d4d`, 1 px inside | unchecked checkbox border |
| `checkbox_inactive_border` | `#262626`, 1 px inside | placeholder-row checkbox border |
| `drag_card_bg` | `#1e1e1e` | dragged task card |
| `drag_card_border` | `#ffffff1a`, 1 px inside | dragged task card |
| `drop_preview_bg` | `#ffffff05` (2 % white) | drop-preview row |
| `glass_button` | native AppKit material, no flat fill | search / play / pomodoro / sidebar / close buttons |
| `traffic_red` | `#f05e56` | native close light |
| `traffic_yellow` | `#ffbb18` | native minimize light |
| `traffic_green` | `#43be2b` | native zoom light |

Notes:

- `glass_button` in Sketch is a stack of `#000000` + `#9999992b` with
  `Glass` blur 6 pt, saturation 1, eight inner shadows and a 0.5 pt rim.
  Measured result: `#333333` over `#1e1e1e`, `#2a2a2a` over `#121212`.
  The app uses a **native AppKit material** through a thin Swift/AppKit facade
  (an `NSVisualEffectView`-backed capsule); Rust/GPUI only owns the button state.
  Do **not** replace it with a flat solid fill. The facade is the only place
  where the material, its rim and its press/hover animation live.
- Traffic-light colors are sampled from the 2× export; use native macOS
  traffic lights where possible so the OS supplies the hover/pressed variants.

---

## 2. Typography

Family: **SF Pro** (system font, `/Library/Fonts/SF-Pro.ttf`).

| Token | Size / line height | Weight | Color | Used for |
|---|---|---|---|---|
| `app_title` | 34 / 41 | Bold | `text_title` | «Мои задачи» |
| `task` | 14 / 20 | Regular | `text_primary` | task text in columns |
| `column_title` | 14 / 20 | Regular | `text_secondary` | «Бэклог», «В работе», «На ревью», «Готово» |
| `placeholder` | 14 / 20 | Regular | `text_placeholder` | «Type new task…» |
| `detail_title` | 22 / 28 | Regular | `text_title` | selected-task title |
| `detail_section` | 15 / 22 | Regular | `text_secondary` | «Подзадачи» |
| `detail_task` | 15 / 22 | Regular | `text_primary` | subtask rows |

Letter spacing: **0** (Sketch `kerning = null`).

SF Symbol glyphs are part of the same system font. They are rendered as text at
the exact sizes below, not as bundled SVG outlines (SF Symbols must not be
redistributed). See `design/icons/README.md`.

**Correction (2026-12-08, after pixel comparison with `design/screens/board@2x.png`):**
the 2× export measures body text at ~14 pt (glyph height/cap + advance widths),
not 15 pt as initially transcribed from the Sketch dumps. The app renders task,
column-title and placeholder text at **14 / 20** to reproduce the mock; the
app-title (34 / 41, bold) and the glass-button glyphs (13) are unchanged.

| Glyph | Code point | Size | Color / opacity | Used for |
|---|---|---|---|---|
| tray | `U+100223` | 15 | `text_secondary` | «Бэклог» |
| hammer | `U+100644` | 15 | `text_secondary` | «В работе» |
| eyes | `U+1009A7` | 15 | `text_secondary` | «На ревью» |
| checkmark | `U+100185` | 15 | `text_secondary` | «Готово» (DESIGN-TODO: the fourth icon is not in the sketch) |
| magnifyingglass | `U+1002AB` | 13 | `text_primary` @ 0.6 | search button |
| play.fill | `U+100284` | 13 | `text_primary` @ 0.6 | play button |
| chevron.down | `U+100188` | 8 | `text_primary` @ 0.3 | pomodoro menu |
| checkmark (checkbox) | `U+100185` | 12 | `text_primary` | checked checkbox |
| xmark | `U+100184` | 13 | `text_primary` @ 0.6 | close detail pane |
| sidebar toggle | `U+102817` | 13 | `text_primary` @ 0.6 | collapse detail pane |
| tomato | `🍅` (Apple Color Emoji) | 15 | — | pomodoro button |

---

## 3. Window and top bars

The default window is **1440 × 879 pt** — the Sketch frame itself, after the
user asked to make the default smaller than the earlier 1600 × 879 proposal, so
the window fits the 1512 pt laptop screen. Four 300 pt columns and the 400 pt
detail pane do not fit at that width; the columns area scrolls horizontally
below the four-column width. Every vertical metric below is unchanged.

| Element | Geometry |
|---|---|
| window corner radius | 16 |
| titlebar height | 52 |
| main area width | 1200 (window width − 400) |
| detail pane width | 400 |
| traffic lights | native, centered at y = 26; design positions x = 18, 41, 64 (button frames, diameter 14) |
| search button | 36 × 36, x = main_width − 88 = 952, y = 8, capsule (r = 18) |
| avatar | 36 × 36, x = main_width − 44 = 996, y = 8, circle, opacity 0.9 |
| app header | y = 52, height 44 |
| «Мои задачи» | x = 24, y = 52, 197 × 44 |
| play button | 36 × 36, x = 237, y = 58, capsule |
| pomodoro button | 58 × 36, x = 281, y = 58, capsule |
| detail-pane toggle | 36 × 36, x = 1208, y = 8 (panel-local x = 8), capsule |
| detail-pane close | 36 × 36, x = 1556, y = 8 (panel-local x = 356), capsule |
| detail-pane bottom bar | x = 1200, y = 827, 400 × 52, empty |

The main titlebar and header are `content_bg`. The detail pane and its titlebar
are `window_bg`. The 0.67 px `pane_border` sits at x = 1200. Search and avatar
are right-aligned inside the main area, so they follow the main-area width when
the window resizes.

Pomodoro button internals: tomato frame 20 × 25 at x = 6, y = 1.5 inside the
50 × 28 inner box; chevron frame 12 × 10 at x = 32, y = 9; horizontal padding 6,
gap 6.

---

## 4. Columns

| Element | Geometry |
|---|---|
| columns area | x = 0, y = 96, width 1200, height 783 (width = main area) |
| column width | equal share of the columns area, minimum 300 |
| column x at default | 0, 300, 600, 900 |
| columns overflow | below 1200 total, columns stay 300 and the columns area scrolls horizontally |
| column header | height 52; padding 16 vertical, 24 horizontal |
| header icon | 16 × 16 box at x = 24, y = 18; glyph centered, 14 pt |
| header title | x = 48, y = 16; 14 / 20, `text_secondary` |
| header divider | 1 px `divider` at y = 147/148, full 1200 width |
| column divider | 0.67 px `divider` at x = 299, 599, 899, 1199, from y = 148 down |
| scroll viewport | y = 148, height 731; left padding 12 |
| list | x = 12, width = column − 24; padding 12 vertical, 4 horizontal; gap 4 between rows |
| task row | x = 4, width = column − 32; padding 6 vertical, 8 horizontal |
| checkbox | 16 × 16, x = 24 from column edge, radius 4 |
| task text | x = 48 from column edge, width = column − 76, 14 / 20 |
| row heights | 32 (1 line), 52 (2 lines), 72 (3 lines) |
| nesting indent | 24 per level; checkbox at 24 + 24·depth, text at 48 + 24·depth |
| tree connector | 1 px `tree_line`, 4 px rounded corner; vertical line x = 20 for the first child level, elbow turns right at the child row; 24 px indent step |

Column layout rule (user decision): all four columns share the area equally and
grow with the window; at 1200 pt they are 300 pt each, and below that they keep
300 pt and the columns area scrolls horizontally. The old 140 pt empty strip
is gone — the fourth column occupies it at the default width.

The placeholder row «Type new task…» is the **first** row of every column,
before any tasks (this is its position in the sketch). It uses the placeholder
checkbox and placeholder text; the rows that follow are tasks and subtasks.

### Task states

| State | Appearance |
|---|---|
| unchecked | fill `checkbox_off_bg`, border `checkbox_off_border` |
| checked | fill `checkbox_on` (+ `checkbox_on_highlight`), checkmark 12 pt `text_primary` |
| placeholder | border `checkbox_inactive_border`, no fill, text `text_placeholder` |
| dragged card | background `drag_card_bg`, border `drag_card_border`, radius 12; shadow `0 4 16 #0000000d`, `0 2 8 #0000000d`, `0 0 4 #0000000d`; leading slot contains the 16 × 16 handle instead of a checkbox |
| drop preview | fill `drop_preview_bg`, radius 12, no border; content at normal opacity |
| checked task text | **not** struck through and **not** dimmed (design shows full `text_primary`) |

Handle (`design/icons/handle.svg`): 16 × 16; six 2 pt circles, fill `handle`,
centers at (6,4), (10,4), (6,8), (10,8), (6,12), (10,12).

Checkbox check: 16 × 16 rounded rect radius 4; the glyph box is 14 × 14 at (1,1);
the checkmark itself is 12 pt, centered.

---

## 5. Detail pane (right)

| Element | Geometry |
|---|---|
| background | `window_bg`, full height |
| left border | 0.67 px `pane_border` at x = 1200 |
| content x | 1224 (24 padding) |
| content top | y = 64 (titlebar 52 + 12 padding) |
| title block | 352 wide, 84 high; `detail_title`; 3 lines at 28 |
| gap to subtasks | 4 |
| subtasks block top | y = 152 |
| «Подзадачи» row | height 54; padding 16 vertical; label x = 0, y = 16; 15 / 22 |
| divider | x = 87 from label start (1311 absolute), y = 177, width 279, 1 px `divider_strong` |
| subtask list top | y = 222 |
| subtask row | x = 1227, width 360, height 22 |
| subtask checkbox | 16 × 16 at x = 1227, y = 224 |
| subtask text | x = 1251, 15 / 22, `text_primary` |
| empty bottom bar | y = 827, 400 × 52 |

The detail pane shows the selected task title and its child tasks. The design
shows no checkbox for the selected task itself, and no divider under the title
other than the «Подзадачи» line.

---

## 6. Spacing / radius summary

| Token | Value |
|---|---|
| window radius | 16 |
| button radius | capsule (18 for 36 high, 18 for 58 × 36) |
| checkbox radius | 4 |
| drag card radius | 12 |
| drop preview radius | 12 |
| titlebar | 52 |
| app header | 44 |
| column header | 52 |
| column width | equal share, min 300; 300 at default 1440 window |
| detail pane width | 400 |
| content left padding (detail) | 24 |
| content top padding (detail) | 12 |
| column header padding | 16 / 24 |
| task row padding | 6 / 8 |
| list padding | 12 / 4 |
| row gap | 4 |
| nesting step | 24 |

---

## 7. DESIGN-TODO (not present in the source)

These are intentionally **not** invented. Use the minimal neutral behaviour
until the design is extended, and keep the markers in code.

1. Hover state for a task row. A hidden layer in the detail-pane subtask row
   suggests `#ffffff0d`, radius 12, inset 8/7, but it is at opacity 0 and is not
   a delivered state.
2. Selected-task / multi-selected task visuals.
3. Text selection, caret, focus ring, IME composition.
4. Context menu, drag ghost cursor, drop indicator between rows (only the
   full-row drop preview is designed).
5. Empty detail pane (nothing selected).
6. Fourth column icon: «Готово» is not in the sketch. Temporarily use the
   `checkmark` glyph `U+100185` at 15 pt, `text_secondary`. Replace it when the
   design is extended.
7. Column with more content than fits: scrollbar is present in the layer tree
   but at opacity 0; the design shows no visible scrollbar.
8. Detail pane with many subtasks: no scroll state.
9. Search overlay / search results, play action, pomodoro popover, collapsed
   detail pane, window close behaviour.
10. Window resizing / minimum window size: columns are equal-flex with a 300 pt
    minimum and scroll horizontally below 1200 pt of main area (user decision);
    the minimum window size itself is not specified.
11. Task images (`Check States / Item with an image` exists, but task images
    are not in the written requirements).
12. Font fallback when «SF Pro» is unavailable (should not happen on macOS).

---

## 8. Raw evidence

- `design/screens/board@2x.png` — the whole frame at 2×.
- `design/screens/board.png` — 1× screenshot with window shadow.
- `design/screens/check-states@2x.png` — all task states.
- `design/screens/state-basic@2x.png`, `state-nested@2x.png`,
  `state-dragging@2x.png`, `state-drop-preview@2x.png`.
- `design/screens/checkbox-states@2x.png` — three checkbox variants.
- `design/screens/handle@2x.png`.
- `docs/sketch/sketch-dump.json`, `docs/sketch/sketch-states-dump.json` — raw
  layer/style dumps used to derive the tokens.
