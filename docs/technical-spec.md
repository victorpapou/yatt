# Yatt — technical spec (docks)

Living technical-spec folder. Everything the user says that becomes a decision
or a constraint goes here, with the date and the source (user turn).

## 2026-12-09 — Phase 1.5: native split view + system inspector

Owner requirements for the window shell:

- Window structure is an `NSSplitViewController`. Item 1 is the main content
  (header, titlebar row, all four columns in one horizontal scroll); item 2 is
  `NSSplitViewItem(inspectorWithViewController:)`.
- The main item is an `NSBackgroundExtensionView` with
  `automaticallyAdjustsSafeAreaInsets`; the board background runs under the
  titlebar and under the pane, while the columns stop at the safe-area trailing
  edge. The columns may be narrower than 300 pt each; the area scrolls.
- Pane width 320…560, initial 400; draggable, collapses with the pane button,
  `⌘⌥I`, and the View menu. Width and collapsed state survive relaunch.
- AppKit owns the pane glass, safe area, corner clipping and animation. No
  custom glass/underlay under the pane.
- Header inset comes from the window safe area, not a literal 52 pt titlebar.
  Consequence: the mock's titlebar strip is 20 pt shorter and the header sits
  higher. Fullscreen has no titlebar (safe top 0), so the header meets the
  screen edge; the mock has no fullscreen state (`DESIGN-TODO`).
- Traffic lights and title stay native; no manual traffic-light positioning.
- The app forces `.darkAqua`: the native inspector glass, glass buttons and
  menus must match the dark mock even when macOS is in light mode.
- The overlay inspector ignores `preferredThicknessFraction` and
  `setPosition(ofDividerAt:)` for its launch width. The app seeds
  `NSSplitView Subview Frames yatt.main.split` from `yatt.main.inspectorWidth`
  (and `yatt.main.inspectorCollapsed`) before the split view is created, which
  is the only AppKit-honored launch width; the item keeps its real 320…560
  minimum/maximum for dragging.
- Pane glass is the system material and is lighter than the mock's opaque
  `#121212` (`DESIGN-TODO`; owner decision: native inspector).

## 2026-12-08 — Direction: whole app is an AppKit facade; GPUI only holds state

User decision (re-stated, was said twice):

- The whole application must be a facade over AppKit/Swift. The native window,
  glass, glyphs, traffic lights, menus, animations — all drawn by AppKit.
- GPUI (the Rust framework) must not draw anything. It manages state only.

Consequence: the current split (GPUI draws the board; AppKit draws glass
capsules over GPUI content) is the transitional shape and will be replaced by
pure facade rendering. The glass surface stays native (`NSGlassEffectView`); the
content view of the surface is an AppKit container; glyphs are drawn by AppKit.

## 2026-12-08 — User decisions taken this session

### Placeholder

- «Type new task...» is the first row of a column and only of the first column
  (user decision; overrides the Sketch, where every column had it).

### Liquid Glass buttons

- Real native Apple Liquid Glass: `NSGlassEffectView`, style Regular, corner
  radius = height / 2, `setUseReducedShadowRadius(true)`, `setEffectIsInteractive(true)`,
  content view inside, fallback `NSVisualEffectView` (popover material, within-window
  blending, active state) when the system has no glass.
- Glyphs: SF Symbols via `NSImage` symbol name + `NSImageSymbolConfiguration` with
  palette color (white at given alpha), or Apple Color Emoji via `NSButton` with system
  font. The surface's content container is a **plain `NSView` (not flipped)** — a flipped
  container mirrors the bitmap and renders SF Symbols crooked.
- Hit-testing: the overlay above GPUI content forwards the hit to its subviews (the
  glass capsules) and rejects itself, so presses on the glass reach the button and empty
  glass areas still let GPUI take the click.

### Buttons and window resize

- Fixed after user report: resizing the window moved the glass buttons. Cause: anchor-based
  autoresizing mask (single flexible margin). Fix: pin both edges — `ViewMinXMargin |
  ViewMaxXMargin | ViewMinYMargin | ViewMaxYMargin` — on the glass view.

### Design tokens (from pixel comparison with the 2x Sketch export)

- Body text: SF Pro 14 pt, line height 20 (was 15/20).
- App title: `#ffffff`, 34/41 (was `#ffffffF5`).
- Window default: **1440 × 879** (was 1600 × 879).
- Traffic lights: frames at x = 18 / 41 / 64, diameter 14, centred at y = 26
  (`TRAFFIC_LIGHT_LEFT = 18.0`).
- Content bg `#1e1e1e`, pane bg `#121212`, pane border `#ffffff1a` 0.67, divider `#ffffff0d`.

## 2026-12-08 — Open questions

- The user asked to port the motion engine from the old Yatt
  (`/Users/viktor/Documents/Yatt`, layered engine: law / tuning / clock / value / bind)
  into this project — in progress.
- The user asked to port the sidebar (inspector) from the old Yatt 1:1 — in progress.
- Full takeover of the board rendering by the AppKit facade is pending (see decision above).

## 2026-12-08 — Architecture pivot: Swift/AppKit renders everything; GPUI dropped

User decision (authoritative — replaces AGENTS.md §2, §4, §7 and the earlier
"GPUI holds state" answer):

- Swift/AppKit draws ALL UI and handles input. Rust stores data and performs
  all structural changes. GPUI is not used at all — neither for rendering nor
  for state. `BlockEditor`/`BlockEditorView` and any GPUI views are banned.
- Data model: one `gpui_kit_block_editor::Document` per column
  (backlog, in_progress, review). Allowed `Document` methods are a fixed
  whitelist (sections/children, insert_block/set_content/set_kind/wrap_list/
  remove_section, move/reparent/indent/outdent/exit_list_item, undo/redo,
  history groups, encode_state/apply_update). No `import_json`/Markdown.
- Boundary: `dispatch(Command)` → Rust → `columns_changed(columns, version,
  origin)` → Swift calls `snapshot()`/`children()` and re-renders. FFI carries
  only values. `Document` is `!Send` — everything on the main thread.
- Storage: `~/Library/Application Support/<app-id>/columns/<column>.ydoc` =
  `encode_state()`, debounced 300 ms + flush on quit, atomic write.
- `TaskId` (ULID) lives in `RichNode.attrs`; `SectionId` is per-column and is
  recreated on cross-column moves.
- Phase 0 spike implemented: `crates/yatt-core`, `crates/yatt-ffi` (UniFFI),
  `swift/` SwiftPM spike app, `swift/YattFFI.xcframework`.
- The old GPUI app (`crates/yatt-app`, `crates/yatt-macos`, board.rs/glass.rs)
  is now legacy; removal pending user confirmation.
- Open discrepancy to resolve: product spec lists 4 columns (incl. «Готово»)
  but the FFI `ColumnId` enum has 3 — flag to user before phase 1.

## 2026-12-08 — Four columns + `auto_move_done` (post-spike decisions)

User decisions after the phase-0 report:

- Columns are **four**: `ColumnId { Backlog, InProgress, Review, Done }`, one
  `Document` and one `.ydoc` per column. Titles: «Бэклог», «В работе»,
  «На ревью», «Готово». The `done` checkbox flag stays a separate thing.
- New setting `auto_move_done: bool`, default `true`, stored by Rust in
  `settings.json` next to `columns/`.
- FFI additions: `Command::SetAutoMoveDone { enabled }` and
  `Core::settings() -> Settings` (`uniffi::Record { auto_move_done }`).
- Rules when `auto_move_done = true`: `Toggle` on a top-level task outside
  Done moves it with its subtree to the **top** of Done; check + move are one
  undo group. Subtask toggles only flip the flag. Unchecking inside Done
  stays put. Manual `Move` to Done does not touch the flag. When `false`,
  `Toggle` only flips the flag. No settings UI yet — placement TBD by mockup.
- Implementation: the checked flag travels inside the moved `BlockSpec`
  (`MoveRecord.redo_specs` vs `specs`), so check+move is a single `Op::Move`
  undo step — no separate `set_kind` doc entry.

## 2026-12-08 — Phase-1 corrections (user review)

- `design/` contains only the user's Sketch exports — never edit anything in
  it, including `tokens.md`. Decisions go to `docs/technical-spec.md` or
  `// DESIGN-TODO` in code.
- Comparison snapshots live in `snapshots/` (git-ignored). The app flag is
  `--snapshot [path.png]`, default `<repo>/snapshots/board.png`.
- Icons: only `design/icons/` SVGs. **No emoji anywhere.** SF Symbols only
  where the mock uses that exact symbol. Mock glyphs are private-use code
  points from `tokens.md` §2 rendered as text with the system font — that is
  what the app does (`Glyph` enum + `glyphLabel` in `YattApp`).
- Glyph inventory (all PUA-as-text, sizes/colors per tokens §2):
  - «Бэклог» `U+100223` 15 `text_secondary`; «В работе» `U+100644`;
    «На ревью» `U+1009A7`; «Готово» — empty 16×16 slot, `DESIGN-TODO`.
  - search `U+1002AB` 13 @0.6; play `U+100284` 13 @0.6;
    pomodoro chevron `U+100188` 8 @0.3 (tomato emoji removed — emoji ban,
    `DESIGN-TODO`); checkbox check `U+100185` 12 `text_primary`;
    pane toggle `U+102817` 13 @0.6; pane close `U+100184` 13 @0.6.
- Traffic lights: repositioned every `layout()` (idempotent) plus
  `NSWindow` notifications for resize / enter-exit-fullscreen /
  miniaturize / deminiaturize → `needsLayout`. No timers.
- Phase 2 prep (user directive): `BoardModel.ColumnID` in UI is replaced by
  `ColumnId` from FFI; Swift keeps no own column/task model — only snapshot
  caches from `Core`.

## Отклонения от tokens.md

Правило (обновлено 2026-12-11): `design/` (включая `design/tokens.md`) не редактируется, но источник правды — **живой файл Sketch** (см. `docs/DESIGN-SYNC.md`), а не PNG-экспорт и не `tokens.md`. Расхождения Sketch ↔ токены применяются в коде по процедуре DESIGN-SYNC.

- `text_title`: `#ededed` → `#ffffff` — измерено по `design/screens/board@2x.png` (чистый белый в заголовке «Мои задачи» и заголовке правой панели).
- `traffic lights` (x-координаты): `25, 48, 71` → `18, 41, 64` (фреймы диаметром 14 pt, центрированные на `y = 26`) — измерено по `design/screens/board@2x.png`.
- *(удалено 2026-12-11)* «task / column_title / placeholder 15 → 14 pt, измерено по PNG» — экспорт отставал от файла Sketch; в актуальном Sketch 15 pt (тексты 15/24, см. DESIGN-SYNC).

### Решения владельца (перекрывают `tokens.md` и макет)

- **Размер окна:** по умолчанию `1280 × 800`, минимальный `800 × 600` (в `tokens.md` было `1600 × 879` / фрейм Sketch `1440 × 879`). При ширине основной области меньше суммы минимумов колонок (`4 × 300 = 1200 pt`) область колонок скроллится горизонтально.
- **Плейсхолдер:** «Type new task» (без многоточия, как в Sketch от 2026-12-11) показывается первой строкой только в колонке «Бэклог» (в исходном `tokens.md` — в каждой колонке).
- **Emoji:** разрешены, только если они есть в макете (поправка к прежнему полному запрету); в кнопке pomodoro используется `🍅` как на `design/screens/board@2x.png`.

## How to record

- Any user decision → add a dated section here, in the user's own words as far as
  possible, plus the implementation that followed.
- If the user reverses a decision, say so explicitly — «ты же говорил вот это, а не вот это» —
  and we re-open the question.
