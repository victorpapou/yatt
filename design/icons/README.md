# Icons

The design uses **SF Symbols**, typeset as glyphs from the system **SF Pro** font.
They are not separate SVG files in Sketch. Redistributing the extracted outlines
would break Apple's font terms, so the app must render the same code points with
the system font at runtime (macOS-only app). Do not replace them with custom
icons.

| File / glyph | Code point | Size | Color | Notes |
|---|---|---|---|---|
| tray | `U+100223` | 15 | `#ffffff40` | «Бэклог» |
| hammer | `U+100644` | 15 | `#ffffff40` | «В работе» |
| eyes | `U+1009A7` | 15 | `#ffffff40` | «На ревью» |
| magnifyingglass | `U+1002AB` | 13 | `#fffffff5` @ 0.6 | search |
| play.fill | `U+100284` | 13 | `#fffffff5` @ 0.6 | play |
| chevron.down | `U+100188` | 8 | `#fffffff5` @ 0.3 | pomodoro menu |
| checkmark | `U+100185` | 12 | `#fffffff5` | checked checkbox |
| xmark | `U+100184` | 13 | `#fffffff5` @ 0.6 | close detail pane |
| sidebar toggle | `U+102817` | 13 | `#fffffff5` @ 0.6 | collapse detail pane |

Geometry comes from the Sketch text frames, e.g. the column icons are 15 pt in a
16 × 16 slot, and the checkbox checkmark is 12 pt in a 14 × 14 box at (1, 1).

`handle.svg` is the only true standalone vector asset: six 2 pt circles at
(6,4), (10,4), (6,8), (10,8), (6,12), (10,12), fill `#4D4D4D`.

The nesting connector and checkbox rectangles are simple shapes drawn from the
geometry in `../tokens.md`, not imported assets.
