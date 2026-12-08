# Phase 0 — research report

Date: 2026-12-08. No application code was added in this phase.

## What was done

- Read `gpui-kit-block-editor` 0.1.0 from crates.io and the local copy of its
  source.
- Forked the crate (Apache-2.0) to `vendor/gpui-kit-block-editor`. Upstream
  `LICENSE-APACHE` and `NOTICE` are untouched; provenance and license notes are
  in `vendor/gpui-kit-block-editor/FORK.md`. The fork is still byte-for-byte
  upstream 0.1.0 — no patches have been applied.
- Checked the license of the crate and its direct dependencies: Apache-2.0 / MIT,
  no GPL/AGPL. Closed-source distribution is allowed with the required notices.
- Read the Sketch document through Sketch MCP:
  `~/Documents/Experiments.sketch`, section «Агент кскскс», frame
  «Windows/Dark/Default + Title + Sidebar/Active Copy 2» (1440 × 879) and the
  «Check States» components.
- Exported the screens, states, checkbox variants and avatar to `design/`.
- Wrote `design/tokens.md` from the Sketch styles and measured 2× export.
- Verified that `cargo metadata --no-deps` works for the fork; `cargo check
  --lib --examples` builds with upstream warnings only.

## Answers to the questions in AGENTS.md §9

### 1. Does ⌫ delete several blocks selected with the handle? If not, which API?

**No.** The handle selection is held in a private field (`block_selection` in
`src/editor.rs`) and the keyboard handler has no public command that turns the
selected block range into a document operation. There is no public
“delete selected blocks” API. The fork needs a minimal public command (or a
public method on `BlockEditor`) that maps the selected `SectionId`s to one
`delete_blocks` call, wrapped in one history group. Without a patch the host
cannot reach the selection.

### 2. Can text be selected from the middle of one task to the middle of another and deleted? What happens?

**No.** Every task is its own section/editor. The text selection is local to the
focused section, so a selection cannot start in one task and end in another.
Deleting across tasks is a block operation, not a text-selection operation, and
has to be implemented through the document API (question 1). This is acceptable
for the product: the cross-task gesture is “select blocks by the handle”, not
“select text across rows”.

### 3. How do we write and read our own attrs (`TaskId`) through the public API?

`RichNode.attrs` is a public `BTreeMap<String, serde_json::Value>` in
`src/native_editor/rich.rs`, and `src/native_editor/rich_bridge.rs` preserves
attrs through the native round-trip (around the `rich_attrs` conversion). A
`TaskId` can therefore live on the task’s rich node without a patched node type.
Caveats:

- Reading is direct from the document/section rich content.
- Writing a new `TaskId` through `set_content`/`set_section_content` may disturb
  the caret if done while the user is typing. The assignment pass must be
  debounced and must only touch tasks that lack an id.
- `SectionId` is not identity: moving a task between columns recreates the
  section in the target `Document`; the `TaskId` must be copied explicitly.

### 4. Are there drag start/end events for cross-column mouse dragging without a patch?

**No.** Drag is handled inside `src/editor.rs`; there are no public
`DragStarted`/`DragEnded`/`Drop` events carrying the dragged section ids and the
pointer location. The published crate deliberately does not support drops between
editors. Cross-column mouse dragging (Phase 5) therefore needs either:

- a documented public drag event/hook in the fork, or
- a host-side hit-test based on the mouse position plus a fork hook that exposes
  the active drag payload.

Command/shortcut moves (`⌘⌥←` / `⌘⌥→`) and the context-menu move work without
this and are in Phase 3.

### 5. How do 500 tasks behave (typing, scrolling, dragging)?

There is **no virtualization**: the editor lays out and paints every block in the
document. A 500-task column will create 500 section views plus their text
elements. This is likely to be acceptable only if the row views are cheap, but
it must be measured on the real app. Mouse-wheel scrolling is handled by the
editor’s scroll container; typing re-lays out the affected block. Dragging a
large subtree has no synthetic benchmark yet. Phase 2 must include a 500-task
fixture and a measured check; if it misses the “no noticeable lag” criterion, a
fork patch (windowing/virtualization) will be proposed before Phase 3.

### 6. How much of the checkbox / handle / tree line / indent can be styled through `EditorStyle`? What cannot?

`EditorStyle` exposes the editor surface, text styles and some spacing/limits,
but it does **not** expose the row chrome needed by the mock:

- checkbox size/fill/border/checkmark,
- grip dots colour and hit area,
- nesting connector colour/radius,
- per-depth indent and row insets,
- the exact drag-card / drop-preview surfaces.

The row is rendered internally by the crate. This is the second place where the
fork is required. The patch should add a small, typed row-style surface (checkbox,
grip, connector, indent, drag/drop surfaces) rather than letting the host draw an
overlay, so the hit-testing and selection stay in the editor. The token values
are already in `design/tokens.md`.

## Design extraction result

- `design/tokens.md` — colours, typography, all geometry, icon code points and
  states.
- `design/screens/` — full board at 2×, all “Check States” variants, checkbox
  variants, handle.
- `design/images/avatar@2x.png` — the avatar bitmap from the mock.
- `design/icons/handle.svg` + `design/icons/README.md` — the handle and the SF
  Symbol code-point map.

Important design facts:

- The sketch has three 300 pt columns ending at x = 900 and a real 140 pt empty
  strip before the 400 pt detail pane. Per the user decision below the board
  nevertheless has four columns: the strip becomes the fourth column.
- The selected task is shown only as a title in the right pane; subtasks have
  checkboxes. The selected task itself has no checkbox in that pane.
- Checked task text is neither struck through nor dimmed.
- The scrollbar exists in the layer tree but is at opacity 0; the mock shows no
  visible scrollbar.
- The round buttons are Liquid Glass; they must be a native AppKit material, not
  a flat fill.

## Resolved decisions (2026-12-08)

1. **Four columns.** «Бэклог», «В работе», «На ревью», «Готово». Columns are
   equal-width and flexible with a 300 pt minimum; below a 1200 pt main area
   they keep 300 pt and the columns area scrolls horizontally. The default
   window is 1600 × 879 (four 300 pt columns + the 400 pt pane). Column
   configurability is a later task.
2. **Placeholder.** «Type new task…» is the first row of every column, before
   the tasks, matching its position in the sketch.
3. **SF Symbols.** Rendered as system SF Pro glyphs by code point, not as
   shipped SVG outlines. Code-point map in `design/icons/README.md`.
4. **Glass buttons.** Native AppKit material through a thin Swift/AppKit facade;
   Rust/GPUI owns only the button state. No solid-fill approximation.
5. **Window chrome.** Fully native: traffic lights, corners, shadow and a
   transparent/native titlebar. Only the content below it is custom-drawn.
6. **Repository.** The new app lives in the `Yatt-v2` worktree of the existing
   `Yatt` repository, on the orphan branch `post-redesign`; the old history and
   worktree are untouched.

## Remaining open questions

1. **Fourth column icon.** «Готово» was not drawn in the sketch. The temporary
   minimal choice is the `checkmark` glyph `U+100185` at 15 pt,
   `text_secondary`; replace it when the design is extended.
2. **App display name / bundle id.** Proposed: display name «Задачник», bundle
   id `com.viktor.zadachnik`.
3. **Selection/hover visuals.** No delivered state exists for multi-selected
   tasks or row hover. Phase 3 needs values; the mock only has the hidden hover
   layer at opacity 0.
4. **500-task performance.** No virtualization in the crate; must be measured
   with a 500-task fixture in Phase 2.
