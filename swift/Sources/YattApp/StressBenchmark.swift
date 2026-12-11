#if DEBUG
import AppKit
import YattFFIBindings
import YattUI

/// `--stress` performance harness (2д). Seeds 500 rows per column (subtasks
/// up to 3 levels, every third title long enough to wrap to 2–3 lines) into
/// a stable temporary data directory, then measures the interaction paths:
/// column rebuild from snapshot, Enter mid-task, typing a character,
/// Backspace merge, checkbox click with `auto_move_done`, ⌘Z, and the
/// per-frame draw cost of a 500-row column. Every action repeats 20 times;
/// the harness prints `STRESS_METRIC {json}` lines (median and max, ms).
///
/// Launch to first frame is measured per process run: `--stress --seed`
/// seeds the data directory once, then each plain `--stress` run prints one
/// `launch_to_first_frame` sample (the shell aggregates 20 runs).
@MainActor
enum StressBenchmark {
    /// Set at the very top of `main.swift`, before any AppKit work.
    static var processStart = Date()

    static let repeats = 20
    /// Rows per column (tasks + subtasks together).
    static let targetRows = 500

    static var isActive: Bool {
        CommandLine.arguments.contains("--stress")
    }

    /// Stable temporary directory: the first run seeds it, later runs open
    /// the persisted `.ydoc` files — the real launch scenario.
    static let dataDirectory = FileManager.default.temporaryDirectory
        .appendingPathComponent("YattStress", isDirectory: true)
        .path

    // MARK: - Seeding

    /// 50 groups of 5 top-level tasks, of which every 5th top-level carries
    /// a subtree (2 children, grandchild, great-grandchild = 4 rows), then
    /// 50 plain top-levels: 50×9 + 50 = 500 rows per column.
    static func seedIfNeeded(core: Core) throws {
        let existing = core.snapshot(column: .backlog).count
        guard existing != targetRows else { return }
        if existing > 0 {
            for column in ColumnId.all {
                let ids = core.snapshot(column: column).map(\.id)
                if !ids.isEmpty {
                    _ = try core.dispatch(cmd: .delete(ids: ids))
                }
            }
        }

        let groups = 50
        let plainTail = 50
        var topTitles: [String] = []
        for group in 0..<groups {
            for slot in 0..<5 {
                let t = group * 5 + slot
                topTitles.append(t % 3 == 0 ? longTitle("task-\(t)") : "Task \(t)")
            }
        }
        for t in groups * 5..<(groups * 5 + plainTail) {
            topTitles.append(t % 3 == 0 ? longTitle("task-\(t)") : "Task \(t)")
        }

        for column in ColumnId.all {
            // 300 top-level tasks in one batch (one undo step, one echo).
            _ = try core.dispatch(cmd: .batch(commands: topTitles.map {
                .create(column: column, after: nil, parent: nil, title: $0)
            }))

            // Subtree structure: every 5th top-level task gets child A
            // (long), child B, a grandchild under B and a depth-3 chain.
            var rows = core.snapshot(column: column)
            let topIds = rows.filter { $0.depth == 0 }.map(\.id)
            let parents = topIds.enumerated().filter { $0.offset % 5 == 0 }.map(\.element)
            for (p, parent) in parents.enumerated() {
                _ = try core.dispatch(cmd: .batch(commands: [
                    .create(column: column, after: nil, parent: parent,
                            title: longTitle("sub-\(p)-a")),
                    .create(column: column, after: nil, parent: parent,
                            title: "Subtask \(p)"),
                ]))
                rows = core.snapshot(column: column)
                let childB = rows.first { $0.parent == parent && $0.title == "Subtask \(p)" }!.id
                _ = try core.dispatch(cmd: .create(
                    column: column, after: nil, parent: childB,
                    title: longTitle("sub-\(p)-b2")
                ))
                rows = core.snapshot(column: column)
                let grandchild = rows.first { $0.parent == childB }!.id
                _ = try core.dispatch(cmd: .create(
                    column: column, after: nil, parent: grandchild,
                    title: "Deep \(p)"
                ))
            }

            // Trim to exactly 500 rows: remove whole subtrees from the tail.
            var current = core.snapshot(column: column)
            while current.count > targetRows {
                let root = current[rootIndex(of: current[current.count - 1], in: current)]
                _ = try core.dispatch(cmd: .delete(ids: [root.id]))
                current = core.snapshot(column: column)
            }
        }
        try core.flush()
    }

    /// ~90 characters: wraps to 2–3 lines at the column's text width.
    private static func longTitle(_ prefix: String) -> String {
        "\(prefix) lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut labore"
    }

    private static func rootIndex(of row: TaskRow, in rows: [TaskRow]) -> Int {
        var index = rows.firstIndex { $0.id == row.id }!
        while index > 0, rows[index].depth > 0 {
            index -= 1
        }
        return index
    }

    // MARK: - Launch + benchmark

    /// Open the core on the stable data directory, build the real window,
    /// force the first frame and return the launch time in ms.
    static func launchToFirstFrame(listener: CoreListenerBridge) throws -> (
        core: Core, store: BoardStore, launchMs: Double, window: NSWindow
    ) {
        let core = try Core.open(dataDir: dataDirectory, listener: listener)
        let store = BoardStore(core: core, listener: listener)

        let scene = MainWindowFactory.make(
            store: store,
            paneWidth: Layout.paneWidth,
            collapsed: true,
            autosave: false
        )
        scene.window.setContentSize(NSSize(width: 1280, height: 800))
        scene.window.orderBack(nil)
        scene.window.contentView?.layoutSubtreeIfNeeded()
        // The first synchronous draw pass — the first frame.
        scene.window.contentView?.displayIfNeeded()
        let launchMs = Date().timeIntervalSince(processStart) * 1000
        return (core, store, launchMs, scene.window)
    }

    /// Run all action benchmarks and print the metric lines. Every action is
    /// measured on the real window's column views exactly as the app runs
    /// it: dispatch refreshes the cache and the subscribed `BoardView`
    /// applies only the changed columns; the caret is set by selection, not
    /// by a second text apply.
    /// `--hold [fraction]`: scroll the backlog column to a document fraction
    /// and stay alive so a live-window screenshot can be taken with
    /// `screencapture -l`. The run loop keeps drawing normally, so this
    /// exercises the real scroll → prepareContent → draw pipeline.
    static func hold(window: NSWindow, fraction: Double) {
        guard let view = realColumnViews(in: window)[.backlog],
              let scrollView = view.editor.enclosingScrollView
        else { fatalError("hold: no backlog scroll view") }
        window.orderFront(nil)
        window.makeFirstResponder(view.editor)
        let document = view.editor.frame.height
            - scrollView.contentView.bounds.height
        let target = NSPoint(x: 0, y: document * max(0, min(1, fraction)))
        scrollView.contentView.scroll(to: target)
        window.contentView?.layoutSubtreeIfNeeded()
        let deadline = Date().addingTimeInterval(8)
        while Date() < deadline {
            window.contentView?.displayIfNeeded()
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
        }
        exit(0)
    }

    static func runActions(store: BoardStore, window: NSWindow) throws {
        _ = try store.dispatch([.setAutoMoveDone(enabled: true)])

        let views = realColumnViews(in: window)
        guard let backlog = views[.backlog], let backlogEditor = views[.backlog]?.editor else {
            fatalError("stress: the window has no backlog column view")
        }
        window.makeFirstResponder(backlogEditor)

        var metrics: [Timing] = []
        metrics.append(measure("rebuild_column") {
            var rows = store.snapshot(.backlog)
            rows[0].done.toggle() // force a full rebuild, not an equality bail
            backlog.apply(snapshot: rows)
        })
        metrics.append(try measureEnter(store: store, editor: backlogEditor))
        metrics.append(try measureTyping(store: store, editorOf: views, window: window))
        metrics.append(try measureBackspace(store: store, editor: backlogEditor))
        metrics.append(try measureToggle(store: store))
        metrics.append(try measureUndo(store: store, editor: backlogEditor))
        metrics.append(measureScrollDraw(editor: backlogEditor))
        metrics.append(contentsOf: try measureComponents(store: store, views: views))
        try scrollCheck(store: store, window: window, views: views)

        for timing in metrics {
            print(timing.json)
        }
        fflush(stdout)
    }

    /// The window's column views, keyed by column id.
    private static func realColumnViews(in window: NSWindow) -> [ColumnId: ColumnView] {
        func walk(_ view: NSView, into result: inout [ColumnId: ColumnView]) {
            if let columnView = view as? ColumnView {
                result[columnView.column] = columnView
            }
            for child in view.subviews {
                walk(child, into: &result)
            }
        }
        var result: [ColumnId: ColumnView] = [:]
        walk(window.contentView ?? NSView(), into: &result)
        return result
    }

    // MARK: - Scroll / caret stability check (step B + owner follow-up)

    /// Scrolls the backlog column to several offsets, saves viewport PNGs and
    /// verifies that structural actions at a scrolled position do not move
    /// the row under the caret by more than one row height.
    static func scrollCheck(
        store: BoardStore, window: NSWindow, views: [ColumnId: ColumnView]
    ) throws {
        guard let view = views[.backlog],
              let scrollView = view.editor.enclosingScrollView
        else { fatalError("scrollCheck: no backlog scroll view") }
        let clip = scrollView.contentView
        let document = view.editor.frame.height - clip.bounds.height

        for fraction in [0.0, 0.3, 0.6, 0.9] {
            let target = NSPoint(x: 0, y: document * fraction)
            clip.scroll(to: target)
            window.contentView?.layoutSubtreeIfNeeded()
            // Live scrolling calls this on the document view before drawing
            // the newly exposed region (viewport layout + glyph generation).
            view.editor.prepareContent(in: view.editor.visibleRect)
            window.contentView?.displayIfNeeded()

            if fraction == 0.6 {
                // Structural actions at a scrolled position: the user edits a
                // visible row; the viewport must not jump.
                try scrollStabilityScenarios(store: store, window: window, view: view, clip: clip)
            }
            if fraction == 0.0 {
                // Same-state pixel comparison at the very top of the document:
                // geometry is anchored at y=0 with no estimated heights above,
                // so the point-edited view and the full rebuild are directly
                // comparable pixel-wise.
                try pixelComparisonAtTop(store: store, window: window, view: view, clip: clip)
            }

            saveViewportPNG(
                editor: view.editor, clip: clip,
                name: "stress-scroll-\(Int(fraction * 100))"
            )

            // Fragments must exist across the viewport after viewport layout.
            var visible = 0
            var firstFrame: CGRect?
            var lastFrame: CGRect?
            if let layoutManager = view.editor.textLayoutManager {
                let viewport = clip.bounds
                _ = layoutManager.enumerateTextLayoutFragments(
                    from: layoutManager.documentRange.location, options: []
                ) { fragment in
                    let frame = fragment.layoutFragmentFrame
                    if firstFrame == nil { firstFrame = frame }
                    lastFrame = frame
                    if frame.maxY < viewport.minY { return true }
                    if frame.minY > viewport.maxY { return false }
                    visible += 1
                    return true
                }
            }
            print(
                "STRESS_SCROLL {\"fraction\":\(fraction),\"visible_fragments\":\(visible),\"clip\":\"\(clip.bounds)\",\"first\":\"\(firstFrame?.minY.rounded() ?? -1)\",\"last\":\"\(lastFrame?.minY.rounded() ?? -1)\"}"
            )
        }
    }

    /// One structural action at a scrolled position, with the viewport
    /// position of a stable row measured before and after.
    private struct ScrollScenario {
        let name: String
        let commands: [Command]
        /// Offset to bring into the viewport before the action (the row the
        /// user is editing).
        let visibleCaret: Int
        /// The app's post-action caret adjustment (nil when the action leaves
        /// no caret row — checkbox moves the row away).
        let caretAfter: Int?
        /// The app's post-undo focus adjustment (⌘Z scenario only): focus the
        /// row that came back, found by diffing snapshots like `performUndo`
        /// does — the undone move restores the task with a fresh SectionId
        /// (sections are recreated across columns; the TaskId survives).
        let focusAfterUndo: Bool
        /// Pre-action dispatch (the ⌘Z scenario toggles first). Computed on
        /// a fresh snapshot: section ids change whenever a move is undone.
        let prep: (BoardStore) throws -> Void
        /// The row whose viewport position is tracked (the row directly above
        /// the edited one — its content never changes).
        let anchorIndex: Int
    }

    private static func scrollScenarios(store: BoardStore) -> [ScrollScenario] {
        let translator = EditTranslator(column: .backlog)
        let rows = store.snapshot(.backlog)
        let index = splitRowIndex(in: rows)!
        let rowStart = paragraphStart(index, rows: rows)
        let anchor = index - 1

        // Enter: split the middle row in half.
        let midCaret = rowStart + (rows[index].title as NSString).length / 2
        let enterEdit = Edit(range: NSRange(location: midCaret, length: 0), replacement: "\n")

        // Backspace at the row start: merge it into the previous row.
        let backspaceEdit = Edit(range: NSRange(location: rowStart - 1, length: 1), replacement: "")

        // Checkbox with auto_move_done: the row moves to «Готово».
        let toggleSelection = NSRange(location: rowStart, length: 0)

        var scenarios: [ScrollScenario] = []
        if case let .dispatch(enterCommands, enterCaret, _) =
            translator.translate(rows: rows, edit: enterEdit, caret: midCaret)
        {
            scenarios.append(
                ScrollScenario(
                    name: "enter_split", commands: enterCommands,
                    visibleCaret: midCaret, caretAfter: enterCaret,
                    focusAfterUndo: false, prep: { _ in }, anchorIndex: anchor
                )
            )
        }
        if case let .dispatch(backCommands, backCaret, _) =
            translator.translate(rows: rows, edit: backspaceEdit, caret: rowStart)
        {
            scenarios.append(
                ScrollScenario(
                    name: "backspace_merge", commands: backCommands,
                    visibleCaret: rowStart, caretAfter: backCaret,
                    focusAfterUndo: false, prep: { _ in }, anchorIndex: anchor
                )
            )
        }
        if case let .dispatch(toggleCommands, _, _) =
            translator.toggleDone(rows: rows, selection: toggleSelection)
        {
            scenarios.append(
                ScrollScenario(
                    name: "checkbox_toggle", commands: toggleCommands,
                    visibleCaret: rowStart, caretAfter: nil,
                    focusAfterUndo: false, prep: { _ in }, anchorIndex: anchor
                )
            )
            // ⌘Z of the toggle: the row (and its subtree) returns; the app
            // focuses the restored row (found by diffing snapshots — the
            // SectionId is fresh after an undone move).
            scenarios.append(
                ScrollScenario(
                    name: "cmd_z_undo_move", commands: [.undo],
                    visibleCaret: rowStart, caretAfter: nil,
                    focusAfterUndo: true,
                    prep: { store in
                        let current = store.snapshot(.backlog)
                        guard case let .dispatch(prepCommands, _, _) =
                            translator.toggleDone(
                                rows: current,
                                selection: NSRange(
                                    location: paragraphStart(index, rows: current), length: 0
                                )
                            )
                        else { return }
                        try store.dispatch(prepCommands)
                    },
                    anchorIndex: anchor
                )
            )
        }
        return scenarios
    }

    /// Runs every scenario at the current scroll offset and reports the
    /// viewport shift of the anchor row (the row above the edited one). The
    /// pass bar is one row slot: the anchor fragment's height plus the row
    /// gap.
    private static func scrollStabilityScenarios(
        store: BoardStore, window: NSWindow, view: ColumnView, clip: NSClipView
    ) throws {
        // The full-rebuild probe (YATT_FULL_REBUILD) writes its PNGs under a
        // different prefix so the point-edit path can be compared against it.
        let pngPrefix = ProcessInfo.processInfo.environment["YATT_FULL_REBUILD"] != nil
            ? "stress-full" : "stress-live"
        for scenario in scrollScenarios(store: store) {
            try scenario.prep(store)
            // For the ⌘Z scenario the diff baseline is the post-prep state
            // (the row is away); `performUndo` focuses the row that returns.
            let undoBaseline = scenario.focusAfterUndo ? store.snapshot(.backlog) : []
            view.editor.scrollRangeToVisible(
                NSRange(location: scenario.visibleCaret, length: 0)
            )
            let before = rowViewportY(view, clip: clip, index: scenario.anchorIndex)
            let offsetBefore = clip.bounds.origin
            saveViewportPNG(
                editor: view.editor, clip: clip, name: "\(pngPrefix)-\(scenario.name)-before"
            )

            try store.dispatch(scenario.commands)
            if let caret = scenario.caretAfter {
                view.editor.setCaretForProbe(caret)
            }
            if scenario.focusAfterUndo {
                // The undone move restores the task with a fresh SectionId;
                // focus follows the TaskId (owner rule 2026-12-12).
                let restored = store.snapshot(.backlog).first { row in
                    !undoBaseline.contains { $0.taskId == row.taskId }
                }
                if let restored {
                    view.editor.focusTaskForProbe(restored.taskId)
                }
            }
            let after = rowViewportY(view, clip: clip, index: scenario.anchorIndex)
            let offsetAfter = clip.bounds.origin

            let shift = (before != nil && after != nil) ? abs(after! - before!) : -1
            let slot = rowSlot(view, index: scenario.anchorIndex)
            let pass = shift >= 0 && shift <= slot + 0.5
            print(
                "STRESS_SCROLL_ACTION {\"action\":\"\(scenario.name)\",\"offset_drift\":\(String(format: "%.1f", abs(offsetAfter.y - offsetBefore.y))),\"row_before\":\(String(format: "%.1f", before ?? -1)),\"row_after\":\(String(format: "%.1f", after ?? -1)),\"row_shift\":\(String(format: "%.1f", shift)),\"row_slot\":\(String(format: "%.1f", slot)),\"pass\":\(pass)}"
            )
            saveViewportPNG(
                editor: view.editor, clip: clip, name: "\(pngPrefix)-\(scenario.name)-after"
            )

            // Restore: the undo scenario already ends in the original state;
            // the others need one undo.
            if scenario.name != "cmd_z_undo_move" {
                try store.dispatch([.undo])
            }
            clip.scroll(to: offsetBefore)
        }
    }

    /// Viewport y of the row `index`'s layout fragment (document y minus the
    /// clip origin; the constant container origin cancels in the difference).
    private static func rowViewportY(
        _ view: ColumnView, clip: NSView, index: Int
    ) -> CGFloat? {
        fragmentDocY(view, index: index).map { $0 - clip.bounds.origin.y }
    }

    /// Document y of the row `index`'s layout fragment.
    private static func fragmentDocY(
        _ view: ColumnView, index: Int
    ) -> CGFloat? {
        guard let manager = view.editor.textLayoutManager else { return nil }
        var result: CGFloat?
        _ = manager.enumerateTextLayoutFragments(
            from: manager.documentRange.location, options: []
        ) { fragment in
            guard let row = view.editor.paragraphIndex(for: fragment.rangeInElement.location)
            else { return true }
            if row == index {
                result = fragment.layoutFragmentFrame.minY
                return false
            }
            return true
        }
        return result
    }

    /// The four structural actions applied to a row near the top of the
    /// document (the viewport is anchored at y=0, everything visible is laid
    /// out with real heights). After each action the point-edited view is
    /// captured, then the identical snapshot is re-applied through the
    /// full-replacement path and captured again: `stress-live-top-<action>`
    /// vs `stress-fullrebuild-top-<action>`. The pairs must be
    /// pixel-identical — step A's point edits must render exactly what a
    /// full rebuild renders.
    private static func pixelComparisonAtTop(
        store: BoardStore, window: NSWindow, view: ColumnView, clip: NSClipView
    ) throws {
        let translator = EditTranslator(column: .backlog)
        let rows = store.snapshot(.backlog)
        // A top-level row with a non-empty title, preceded and followed by
        // top-level rows (enter/backspace need clean neighbors).
        guard let index = rows.indices.first(where: { i in
            i > 1 && i + 1 < rows.count
                && rows[i].depth == 0 && !rows[i].title.isEmpty
                && rows[i - 1].depth == 0 && rows[i + 1].depth == 0
        }) else {
            print("PIXEL_PROBE: no suitable top row")
            return
        }
        let rowStart = paragraphStart(index, rows: rows)
        let midCaret = rowStart + (rows[index].title as NSString).length / 2

        let actions: [(String, [Command], Int?, Bool)] = try buildTopActions(
            store: store, translator: translator, rows: rows, index: index,
            rowStart: rowStart, midCaret: midCaret
        )

        for (name, commands, caretAfter, needsUndo) in actions {
            var commands = commands
            if name == "cmd_z_undo_move" {
                // The undone toggle recreated the section with a fresh
                // SectionId (TaskId survives): rebuild the toggle decision on
                // the current snapshot, same row index (the undone move
                // restores the row at its original anchor).
                let current = store.snapshot(.backlog)
                guard case let .dispatch(freshToggle, _, _) = translator.toggleDone(
                    rows: current,
                    selection: NSRange(
                        location: paragraphStart(index, rows: current), length: 0
                    )
                ) else { break }
                commands = freshToggle
            }
            try store.dispatch(commands)
            if name == "cmd_z_undo_move" {
                // The measured action is ⌘Z: undo the toggle, then let the
                // app's path settle (the row is visible; no focus scroll).
                try store.dispatch([.undo])
            }
            if let caret = caretAfter {
                view.editor.setCaretForProbe(caret)
            }
            // Normalize both captures: scroll anchored at the document top
            // and the viewport's glyphs prepared, so the bitmap render has a
            // fully drawn region (TextKit 2 generates glyphs on demand).
            clip.scroll(to: .zero)
            window.contentView?.layoutSubtreeIfNeeded()
            view.editor.prepareContent(in: view.editor.visibleRect)
            // TextKit 2's viewport pass needs two draws after point edits
            // when rendering offscreen (the first bitmap comes out empty);
            // the first capture is the warm-up, the second is compared.
            saveViewportPNG(
                editor: view.editor, clip: clip, name: "stress-live-top-\(name)-warmup"
            )
            saveViewportPNG(
                editor: view.editor, clip: clip, name: "stress-live-top-\(name)"
            )
            // The identical state through the pre-step-A replacement path.
            view.editor.apply(rows: store.snapshot(.backlog), forceFullRebuild: true)
            clip.scroll(to: .zero)
            window.contentView?.layoutSubtreeIfNeeded()
            view.editor.prepareContent(in: view.editor.visibleRect)
            saveViewportPNG(
                editor: view.editor, clip: clip, name: "stress-fullrebuild-top-\(name)"
            )
            if needsUndo {
                try store.dispatch([.undo])
            }
        }
        print("PIXEL_PROBE done at top row \(index)")
    }

    /// Command lists for the top-row pixel comparison (one entry per action:
    /// name, commands, post-action caret, whether the action must be undone
    /// afterwards). The ⌘Z entry carries the toggle; the loop performs the
    /// undo itself.
    private static func buildTopActions(
        store: BoardStore,
        translator: EditTranslator,
        rows: [TaskRow],
        index: Int,
        rowStart: Int,
        midCaret: Int
    ) throws -> [(String, [Command], Int?, Bool)] {
        var actions: [(String, [Command], Int?, Bool)] = []

        if case let .dispatch(enter, enterCaret, _) = translator.translate(
            rows: rows,
            edit: Edit(range: NSRange(location: midCaret, length: 0), replacement: "\n"),
            caret: midCaret
        ) {
            actions.append(("enter_split", enter, enterCaret, true))
        }
        if case let .dispatch(back, backCaret, _) = translator.translate(
            rows: rows,
            edit: Edit(range: NSRange(location: rowStart - 1, length: 1), replacement: ""),
            caret: rowStart
        ) {
            actions.append(("backspace_merge", back, backCaret, true))
        }
        if case let .dispatch(toggle, _, _) = translator.toggleDone(
            rows: rows, selection: NSRange(location: rowStart, length: 0)
        ) {
            actions.append(("checkbox_toggle", toggle, nil, true))
            actions.append(("cmd_z_undo_move", toggle, nil, false))
        }
        return actions
    }

    /// One row slot at `index`: the fragment's height plus the row gap (the
    /// allowance the owner set: the tracked row may move by at most one row).
    private static func rowSlot(_ view: ColumnView, index: Int) -> CGFloat {
        guard let manager = view.editor.textLayoutManager else {
            return Layout.rowSpacing + Typography.taskLineHeight
        }
        var height: CGFloat?
        _ = manager.enumerateTextLayoutFragments(
            from: manager.documentRange.location, options: []
        ) { fragment in
            guard let row = view.editor.paragraphIndex(for: fragment.rangeInElement.location)
            else { return true }
            if row == index {
                height = fragment.layoutFragmentFrame.height
                return false
            }
            return true
        }
        return (height ?? Typography.taskLineHeight) + Layout.rowSpacing
    }

    /// Save the visible part of the editor at @2x for the report.
    private static func saveViewportPNG(
        editor: NSView, clip: NSView, name: String
    ) {
        let size = clip.bounds.size
        let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: Int(size.width) * 2, pixelsHigh: Int(size.height) * 2,
            bitsPerSample: 8, samplesPerPixel: 4,
            hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0
        )!
        rep.size = size
        guard let context = NSGraphicsContext(bitmapImageRep: rep) else { return }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = context
        let transform = NSAffineTransform()
        transform.translateX(by: -clip.bounds.minX, yBy: -clip.bounds.minY)
        transform.concat()
        editor.displayIgnoringOpacity(editor.bounds, in: context)
        NSGraphicsContext.restoreGraphicsState()
        let root = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let url = root.appendingPathComponent("snapshots/\(name).png")
        try? rep.representation(using: .png, properties: [:])?.write(to: url)
    }

    // MARK: - Measurement machinery

    private struct Timing {
        let name: String
        let samples: [Double]

        var median: Double {
            let sorted = samples.sorted()
            return (sorted[samples.count / 2 - 1] + sorted[samples.count / 2]) / 2
        }

        var max: Double { samples.max()! }

        var json: String {
            let m = String(format: "%.2f", median)
            let x = String(format: "%.2f", max)
            return "{\"name\":\"\(name)\",\"median_ms\":\(m),\"max_ms\":\(x)}"
        }
    }

    /// One measured action = translate + dispatch + apply of the changed
    /// columns; the state is restored by an unmeasured undo afterwards.
    private static func measure(
        _ name: String, _ block: () -> Void
    ) -> Timing {
        var samples: [Double] = []
        for _ in 0..<repeats {
            let start = DispatchTime.now()
            block()
            samples.append(elapsed(start))
        }
        return Timing(name: name, samples: samples)
    }

    private static func elapsed(_ start: DispatchTime) -> Double {
        Double(DispatchTime.now().uptimeNanoseconds - start.uptimeNanoseconds) / 1_000_000
    }

    private static func elapsed(_ from: DispatchTime, until: DispatchTime) -> Double {
        Double(until.uptimeNanoseconds - from.uptimeNanoseconds) / 1_000_000
    }

    /// A middle top-level childless task: splits cleanly on Enter.
    private static func splitRowIndex(in rows: [TaskRow]) -> Int? {
        let middle = rows.count / 2
        for offset in 0..<rows.count / 2 {
            for candidate in [middle + offset, middle - offset] {
                guard rows.indices.contains(candidate), candidate + 1 < rows.count else {
                    continue
                }
                let row = rows[candidate]
                if row.depth == 0, rows[candidate + 1].depth == 0, !row.title.isEmpty {
                    return candidate
                }
            }
        }
        return nil
    }

    /// UTF-16 offset of a paragraph start in the column text.
    private static func paragraphStart(_ index: Int, rows: [TaskRow]) -> Int {
        rows.prefix(index).reduce(0) { $0 + ($1.title as NSString).length + 1 }
    }

    // MARK: - Individual actions

    private static func measureEnter(
        store: BoardStore, editor: ColumnTextView
    ) throws -> Timing {
        let translator = EditTranslator(column: .backlog)
        var samples: [Double] = []
        var translateSamples: [Double] = []
        var dispatchSamples: [Double] = []
        var caretSamples: [Double] = []
        for _ in 0..<repeats {
            let rows = store.snapshot(.backlog)
            let index = splitRowIndex(in: rows)!
            let caret = paragraphStart(index, rows: rows)
                + (rows[index].title as NSString).length / 2
            let edit = Edit(range: NSRange(location: caret, length: 0), replacement: "\n")
            // The user is looking at the task they edit: bring the target
            // row into the viewport first (unmeasured), so the measured
            // post-dispatch caret adjustment is the app's real path.
            editor.scrollRangeToVisible(NSRange(location: caret, length: 0))

            let start = DispatchTime.now()
            guard case let .dispatch(commands, caretAfter, _) =
                translator.translate(rows: rows, edit: edit, caret: caret)
            else { fatalError("enter: expected a dispatch decision") }
            let afterTranslate = DispatchTime.now()
            try store.dispatch(commands)
            let afterDispatch = DispatchTime.now()
            // The app's `perform` sets the caret after dispatch; the column
            // apply itself arrives through the subscribed BoardView.
            editor.setCaretForProbe(caretAfter)
            let afterCaret = DispatchTime.now()
            samples.append(elapsed(start))
            translateSamples.append(elapsed(start, until: afterTranslate))
            dispatchSamples.append(elapsed(afterTranslate, until: afterDispatch))
            caretSamples.append(elapsed(afterDispatch, until: afterCaret))

            try store.dispatch([.undo])
        }
        print(Timing(name: "enter_stage_translate", samples: translateSamples).json)
        print(Timing(name: "enter_stage_dispatch", samples: dispatchSamples).json)
        print(Timing(name: "enter_stage_caret", samples: caretSamples).json)
        return Timing(name: "enter_mid_task", samples: samples)
    }

    /// Typing: the real-app path — the actual window's backlog editor as
    /// first responder. `insertText` on a non-first-responder NSTextView ends
    /// the editing session after every change (flushing the rename debounce),
    /// so the offscreen views would measure an artifact.
    private static func measureTyping(
        store: BoardStore, editorOf: [ColumnId: ColumnView], window: NSWindow
    ) throws -> Timing {
        let editor = firstColumnEditor(in: window) ?? editorOf[.backlog]!.editor
        window.makeFirstResponder(editor)
        var samples: [Double] = []
        for _ in 0..<repeats {
            let rows = store.snapshot(.backlog)
            let index = splitRowIndex(in: rows)!
            let caret = paragraphStart(index, rows: rows)
                + (rows[index].title as NSString).length / 2
            editor.setSelectedRange(NSRange(location: caret, length: 0))

            let start = DispatchTime.now()
            pressKey(editor)
            samples.append(elapsed(start))

            // Revert, unmeasured: commit the rename, undo it, rebuild.
            editor.flushPendingRename()
            try store.dispatch([.undo])
        }
        return Timing(name: "type_character", samples: samples)
    }

    /// A synthetic "x" keystroke delivered through `keyDown` — the same path
    /// a physical key takes (keyDown → input system → insertText), avoiding
    /// the deprecated direct `insertText` call.
    private static func pressKey(_ editor: NSTextView) {
        let code = CGKeyCode(13) // ANSI "x"
        guard let cgDown = CGEvent(
            keyboardEventSource: nil, virtualKey: code, keyDown: true
        ) else { return }
        cgDown.keyboardSetUnicodeString(
            stringLength: 1, unicodeString: [unichar(("x" as Character).unicodeScalars.first!.value)]
        )
        guard let event = NSEvent(cgEvent: cgDown) else { return }
        editor.keyDown(with: event)
        if let cgUp = CGEvent(
            keyboardEventSource: nil, virtualKey: code, keyDown: false
        ), let up = NSEvent(cgEvent: cgUp) {
            editor.keyUp(with: up)
        }
    }

    /// The first `ColumnTextView` in the window's view tree (backlog's).
    private static func firstColumnEditor(in window: NSWindow) -> ColumnTextView? {
        func walk(_ view: NSView) -> ColumnTextView? {
            if let editor = view as? ColumnTextView { return editor }
            for child in view.subviews {
                if let found = walk(child) { return found }
            }
            return nil
        }
        return walk(window.contentView ?? NSView())
    }

    /// Backspace at the start of a task joins it with the previous one.
    private static func measureBackspace(
        store: BoardStore, editor: ColumnTextView
    ) throws -> Timing {
        let translator = EditTranslator(column: .backlog)
        var samples: [Double] = []
        for _ in 0..<repeats {
            let rows = store.snapshot(.backlog)
            let index = splitRowIndex(in: rows)!
            let caret = paragraphStart(index, rows: rows)
            let edit = Edit(
                range: NSRange(location: caret - 1, length: 1),
                replacement: ""
            )
            // The user is looking at the task they backspace into.
            editor.scrollRangeToVisible(NSRange(location: caret, length: 0))

            let start = DispatchTime.now()
            guard case let .dispatch(commands, caretAfter, _) =
                translator.translate(rows: rows, edit: edit, caret: caret)
            else { fatalError("backspace: expected a dispatch decision") }
            try store.dispatch(commands)
            editor.setCaretForProbe(caretAfter)
            samples.append(elapsed(start))

            try store.dispatch([.undo])
        }
        return Timing(name: "backspace_merge", samples: samples)
    }

    /// Checkbox click with `auto_move_done`: toggles and moves the subtree
    /// to «Готово» in one undo group; two columns rebuild. The app path is
    /// translate + dispatch (the subscribed BoardView applies the columns).
    private static func measureToggle(store: BoardStore) throws -> Timing {
        let translator = EditTranslator(column: .backlog)
        var samples: [Double] = []
        for _ in 0..<repeats {
            let rows = store.snapshot(.backlog)
            let index = splitRowIndex(in: rows)!
            let selection = NSRange(
                location: paragraphStart(index, rows: rows), length: 0
            )

            let start = DispatchTime.now()
            guard case let .dispatch(commands, _, _) =
                translator.toggleDone(rows: rows, selection: selection)
            else { fatalError("toggle: expected a dispatch decision") }
            try store.dispatch(commands)
            samples.append(elapsed(start))

            try store.dispatch([.undo])
        }
        return Timing(name: "checkbox_toggle_auto_move", samples: samples)
    }

    /// ⌘Z of the biggest change: undo of the toggle move (a subtree across
    /// columns), two columns rebuild. Mirrors `performUndo`: cache snapshots
    /// before/after, then focus the changed row.
    private static func measureUndo(
        store: BoardStore, editor: ColumnTextView
    ) throws -> Timing {
        let translator = EditTranslator(column: .backlog)
        var samples: [Double] = []
        for _ in 0..<repeats {
            let rows = store.snapshot(.backlog)
            let index = splitRowIndex(in: rows)!
            let selection = NSRange(
                location: paragraphStart(index, rows: rows), length: 0
            )
            guard case let .dispatch(commands, _, _) =
                translator.toggleDone(rows: rows, selection: selection)
            else { fatalError("undo prep: expected a dispatch decision") }
            try store.dispatch(commands)
            // The user just clicked the checkbox of a visible row.
            editor.scrollRangeToVisible(selection)

            let start = DispatchTime.now()
            let before = store.snapshot(.backlog)
            try store.dispatch([.undo])
            let after = store.snapshot(.backlog)
            // performUndo: focus the changed row by TaskId (the undone move
            // recreated the section; cache reads are free).
            if let changed = after.first(where: { row in
                !before.contains { $0.taskId == row.taskId }
            }) {
                editor.focusTaskForProbe(changed.taskId)
            }
            samples.append(elapsed(start))
        }
        return Timing(name: "cmd_z_undo_move", samples: samples)
    }

    /// Diagnostic breakdown: the same toggle-measure split into its pipeline
    /// stages — FFI dispatch, snapshot read, view apply, and translator-only —
    /// so the report can name the slow stage.
    private static func measureComponents(
        store: BoardStore, views: [ColumnId: ColumnView]
    ) throws -> [Timing] {
        let translator = EditTranslator(column: .backlog)

        var dispatchSamples: [Double] = []
        var snapshotSamples: [Double] = []
        var applySamples: [Double] = []
        var translateSamples: [Double] = []
        var caretSamples: [Double] = []
        var splitDispatchSamples: [Double] = []

        for _ in 0..<repeats {
            let rows = store.snapshot(.backlog)
            let index = splitRowIndex(in: rows)!
            let selection = NSRange(
                location: paragraphStart(index, rows: rows), length: 0
            )
            let caretAfter = paragraphStart(index, rows: rows)
                + (rows[index].title as NSString).length / 2

            var start = DispatchTime.now()
            guard case let .dispatch(commands, _, _) =
                translator.toggleDone(rows: rows, selection: selection)
            else { fatalError("components: expected a dispatch decision") }
            translateSamples.append(elapsed(start))

            start = DispatchTime.now()
            for command in commands {
                _ = try store.core.dispatch(cmd: command)
            }
            dispatchSamples.append(elapsed(start))

            start = DispatchTime.now()
            let backlogRows = store.core.snapshot(column: .backlog)
            let doneRows = store.core.snapshot(column: .done)
            snapshotSamples.append(elapsed(start))

            start = DispatchTime.now()
            views[.backlog]?.apply(snapshot: backlogRows)
            views[.done]?.apply(snapshot: doneRows)
            applySamples.append(elapsed(start))

            if let editor = views[.backlog]?.editor {
                start = DispatchTime.now()
                editor.setCaretForProbe(caretAfter)
                caretSamples.append(elapsed(start))
            }

            try store.dispatch([.undo])

            // Split dispatch (Enter): the structural command set may be
            // heavier on the Rust side than toggle+move.
            let splitIndex = splitRowIndex(in: store.snapshot(.backlog))!
            let splitRows = store.snapshot(.backlog)
            let splitCaret = paragraphStart(splitIndex, rows: splitRows)
                + (splitRows[splitIndex].title as NSString).length / 2
            let splitEdit = Edit(
                range: NSRange(location: splitCaret, length: 0), replacement: "\n"
            )
            guard case let .dispatch(splitCommands, _, _) =
                translator.translate(rows: splitRows, edit: splitEdit, caret: splitCaret)
            else { fatalError("components: expected a split decision") }
            start = DispatchTime.now()
            _ = try store.core.dispatch(cmd: .batch(commands: splitCommands))
            splitDispatchSamples.append(elapsed(start))
            try store.dispatch([.undo])
        }

        return [
            Timing(name: "comp_translate_only", samples: translateSamples),
            Timing(name: "comp_core_dispatch", samples: dispatchSamples),
            Timing(name: "comp_core_snapshot", samples: snapshotSamples),
            Timing(name: "comp_view_apply", samples: applySamples),
            Timing(name: "comp_set_caret", samples: caretSamples),
            Timing(name: "comp_split_dispatch", samples: splitDispatchSamples),
        ] + scalingProbe(store: store, editorOf: views)
    }

    /// Scaling probe: snapshot apply on a 50-row column. If the cost drops
    /// proportionally to the row count, `apply` scales linearly with the
    /// document size (full TextKit layout of every row on every rebuild).
    private static func scalingProbe(
        store: BoardStore, editorOf: [ColumnId: ColumnView]
    ) -> [Timing] {
        let small = ColumnView(column: .review, store: store)
        small.frame = CGRect(x: 0, y: 0, width: 316, height: 760)
        let host = NSView(frame: NSRect(x: 0, y: 0, width: 316, height: 760))
        host.addSubview(small)
        let rows50 = Array(store.snapshot(.backlog).prefix(50))
        small.apply(snapshot: rows50)
        host.layoutSubtreeIfNeeded()

        var applySamples: [Double] = []
        for _ in 0..<repeats {
            let start = DispatchTime.now()
            small.apply(snapshot: rows50)
            applySamples.append(elapsed(start))
        }
        return [Timing(name: "probe50_apply", samples: applySamples)]
    }

    /// Per-frame draw cost: a viewport-sized dirty rect of a 500-row column.
    /// Checkbox borders, checkmarks and tree lines are drawn by
    /// `ColumnTextView.draw`, which enumerates only the fragments intersecting
    /// the dirty rect — this measurement is the per-scroll-frame proxy.
    private static func measureScrollDraw(editor: ColumnTextView) -> Timing {
        let viewport = NSRect(
            x: 0,
            y: editor.bounds.height - 700,
            width: editor.bounds.width,
            height: 700
        )
        let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: Int(viewport.width) * 2,
            pixelsHigh: Int(viewport.height) * 2,
            bitsPerSample: 8, samplesPerPixel: 4,
            hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0, bitsPerPixel: 0
        )!
        var samples: [Double] = []
        for _ in 0..<repeats {
            let start = DispatchTime.now()
            editor.cacheDisplay(in: viewport, to: rep)
            samples.append(elapsed(start))
        }
        return Timing(name: "scroll_frame_draw", samples: samples)
    }
}
#endif
