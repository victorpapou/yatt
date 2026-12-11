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

    /// Run all action benchmarks and print the metric lines.
    static func runActions(store: BoardStore, window: NSWindow) throws {
        _ = try store.dispatch([.setAutoMoveDone(enabled: true)])

        // Offscreen column views: the same `ColumnView`/`ColumnTextView`
        // code paths as the window's, at the design column width.
        let host = NSView(frame: NSRect(x: 0, y: 0, width: 4 * 316, height: 760))
        var views: [ColumnId: ColumnView] = [:]
        for (index, column) in ColumnId.all.enumerated() {
            let view = ColumnView(column: column, store: store)
            view.frame = CGRect(
                x: CGFloat(index) * 316, y: 0, width: 316, height: 760
            )
            host.addSubview(view)
            views[column] = view
        }
        host.layoutSubtreeIfNeeded()
        for column in ColumnId.all {
            views[column]?.apply(snapshot: store.snapshot(column))
        }

        var metrics: [Timing] = []
        metrics.append(measure("rebuild_column") {
            var rows = store.snapshot(.backlog)
            rows[0].done.toggle() // force a full rebuild, not an equality bail
            views[.backlog]?.apply(snapshot: rows)
        })
        metrics.append(try measureEnter(store: store, editorOf: views))
        metrics.append(try measureTyping(store: store, editorOf: views, window: window))
        metrics.append(try measureBackspace(store: store, editorOf: views))
        metrics.append(try measureToggle(store: store, editorOf: views))
        metrics.append(try measureUndo(store: store, editorOf: views))
        metrics.append(measureScrollDraw(editor: views[.backlog]!.editor))
        metrics.append(contentsOf: try measureComponents(store: store, editorOf: views))

        for timing in metrics {
            print(timing.json)
        }
        fflush(stdout)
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
        store: BoardStore, editorOf: [ColumnId: ColumnView]
    ) throws -> Timing {
        let translator = EditTranslator(column: .backlog)
        var samples: [Double] = []
        for _ in 0..<repeats {
            let rows = store.snapshot(.backlog)
            let index = splitRowIndex(in: rows)!
            let caret = paragraphStart(index, rows: rows)
                + (rows[index].title as NSString).length / 2
            let edit = Edit(range: NSRange(location: caret, length: 0), replacement: "\n")

            let start = DispatchTime.now()
            guard case let .dispatch(commands, caretAfter, _) =
                translator.translate(rows: rows, edit: edit, caret: caret)
            else { fatalError("enter: expected a dispatch decision") }
            try store.dispatch(commands)
            editorOf[.backlog]?.editor.apply(
                rows: store.snapshot(.backlog), caret: caretAfter
            )
            samples.append(elapsed(start))

            try store.dispatch([.undo])
            editorOf[.backlog]?.apply(snapshot: store.snapshot(.backlog))
        }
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
        store: BoardStore, editorOf: [ColumnId: ColumnView]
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

            let start = DispatchTime.now()
            guard case let .dispatch(commands, caretAfter, _) =
                translator.translate(rows: rows, edit: edit, caret: caret)
            else { fatalError("backspace: expected a dispatch decision") }
            try store.dispatch(commands)
            editorOf[.backlog]?.editor.apply(
                rows: store.snapshot(.backlog), caret: caretAfter
            )
            samples.append(elapsed(start))

            try store.dispatch([.undo])
            editorOf[.backlog]?.apply(snapshot: store.snapshot(.backlog))
        }
        return Timing(name: "backspace_merge", samples: samples)
    }

    /// Checkbox click with `auto_move_done`: toggles and moves the subtree
    /// to «Готово» in one undo group; two columns rebuild.
    private static func measureToggle(
        store: BoardStore, editorOf: [ColumnId: ColumnView]
    ) throws -> Timing {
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
            editorOf[.backlog]?.apply(snapshot: store.snapshot(.backlog))
            editorOf[.done]?.apply(snapshot: store.snapshot(.done))
            samples.append(elapsed(start))

            try store.dispatch([.undo])
            editorOf[.backlog]?.apply(snapshot: store.snapshot(.backlog))
            editorOf[.done]?.apply(snapshot: store.snapshot(.done))
        }
        return Timing(name: "checkbox_toggle_auto_move", samples: samples)
    }

    /// ⌘Z of the biggest change: undo of the toggle move (a subtree across
    /// columns), two columns rebuild.
    private static func measureUndo(
        store: BoardStore, editorOf: [ColumnId: ColumnView]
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
            editorOf[.backlog]?.apply(snapshot: store.snapshot(.backlog))
            editorOf[.done]?.apply(snapshot: store.snapshot(.done))

            let start = DispatchTime.now()
            try store.dispatch([.undo])
            editorOf[.backlog]?.apply(snapshot: store.snapshot(.backlog))
            editorOf[.done]?.apply(snapshot: store.snapshot(.done))
            samples.append(elapsed(start))
        }
        return Timing(name: "cmd_z_undo_move", samples: samples)
    }

    /// Diagnostic breakdown: the same toggle-measure split into its pipeline
    /// stages — FFI dispatch, snapshot read, view apply, and translator-only —
    /// so the report can name the slow stage.
    private static func measureComponents(
        store: BoardStore, editorOf: [ColumnId: ColumnView]
    ) throws -> [Timing] {
        let translator = EditTranslator(column: .backlog)

        var dispatchSamples: [Double] = []
        var snapshotSamples: [Double] = []
        var applySamples: [Double] = []
        var translateSamples: [Double] = []

        for _ in 0..<repeats {
            let rows = store.snapshot(.backlog)
            let index = splitRowIndex(in: rows)!
            let selection = NSRange(
                location: paragraphStart(index, rows: rows), length: 0
            )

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
            editorOf[.backlog]?.apply(snapshot: backlogRows)
            editorOf[.done]?.apply(snapshot: doneRows)
            applySamples.append(elapsed(start))

            try store.dispatch([.undo])
            editorOf[.backlog]?.apply(snapshot: store.snapshot(.backlog))
            editorOf[.done]?.apply(snapshot: store.snapshot(.done))
        }

        return [
            Timing(name: "comp_translate_only", samples: translateSamples),
            Timing(name: "comp_core_dispatch", samples: dispatchSamples),
            Timing(name: "comp_core_snapshot", samples: snapshotSamples),
            Timing(name: "comp_view_apply", samples: applySamples),
        ] + scalingProbe(store: store, editorOf: editorOf)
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
