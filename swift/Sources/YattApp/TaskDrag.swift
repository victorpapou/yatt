import AppKit
import YattFFIBindings
import YattUI

/// The column's blocks as pictures, laid over the editor while a task is
/// dragged, so they can slide without the text being laid out again.
final class DragStage: NSView {
    override var isFlipped: Bool { true }
}

/// Dragging a task between places (owner 2026-12-12): smooth; the blocks part
/// to show a gap as tall as the dragged one; its own place closes the moment
/// it is pulled out.
@MainActor
final class TaskDrag {
    private struct Lane {
        let column: ColumnId
        let editor: ColumnTextView
        let stage: DragStage
        /// Without the dragged block.
        var blocks: [(block: ColumnTextView.Block, view: NSImageView)]
    }

    private static let duration: TimeInterval = 0.18

    private let store: BoardStore
    private let editors: [(ColumnId, ColumnTextView)]
    private var lanes: [Lane] = []
    private var card = NSView()
    private var height: CGFloat = 0
    /// Mouse position inside the card, from its top-left corner.
    private var grab = CGPoint.zero
    private var target: (lane: Int, index: Int)?
    private var origin: (lane: Int, index: Int) = (0, 0)
    private var rowId = ""

    init(store: BoardStore, editors: [(ColumnId, ColumnTextView)]) {
        self.store = store
        self.editors = editors
    }

    func run(taskId: String, from column: ColumnId, event: NSEvent) {
        guard let window = editors.first?.1.window, let root = window.contentView else { return }
        window.makeFirstResponder(nil)
        guard lift(taskId: taskId, from: column, event: event, root: root) else {
            tearDown()
            return
        }
        NSCursor.closedHand.push()
        NSEvent.startPeriodicEvents(afterDelay: 0.05, withPeriod: 1.0 / 60)
        var mouse = event.locationInWindow
        var cancelled = false
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp, .periodic, .keyDown]) {
            if next.type == .leftMouseUp {
                // Where it was let go counts, even with no move in between.
                follow(next.locationInWindow, root: root)
                break
            }
            if next.type == .keyDown {
                guard next.keyCode == 53 else { continue }
                cancelled = true
                break
            }
            if next.type == .leftMouseDragged { mouse = next.locationInWindow }
            autoscroll(mouse)
            follow(mouse, root: root)
        }
        NSEvent.stopPeriodicEvents()
        NSCursor.pop()
        if cancelled { target = nil }
        drop(root: root)
    }

    // MARK: - Lift

    private func lift(taskId: String, from column: ColumnId, event: NSEvent, root: NSView) -> Bool {
        var lifted: (image: NSImage, frame: NSRect, editor: ColumnTextView)?
        for (laneColumn, editor) in editors {
            let top = editor.blocksTop
            var views: [(ColumnTextView.Block, NSImageView)] = []
            for block in editor.blocks() {
                guard let rep = editor.bitmapImageRepForCachingDisplay(in: block.frame) else { continue }
                editor.cacheDisplay(in: block.frame, to: rep)
                let image = NSImage(size: block.frame.size)
                image.addRepresentation(rep)
                if laneColumn == column, block.taskId == taskId {
                    lifted = (image, block.frame, editor)
                    height = block.frame.height
                    rowId = block.rowId
                    origin = (lanes.count, views.count)
                    continue
                }
                let view = NSImageView(frame: block.frame.offsetBy(dx: -1, dy: -top))
                view.image = image
                view.imageScaling = .scaleNone
                views.append((block, view))
            }
            let stage = DragStage()
            stage.wantsLayer = true
            editor.effectiveAppearance.performAsCurrentDrawingAppearance {
                stage.layer?.backgroundColor = Palette.contentBG.cgColor
            }
            lanes.append(Lane(column: laneColumn, editor: editor, stage: stage, blocks: views))
        }
        guard let lifted else { return false }

        // The card under the mouse.
        let inRoot = lifted.editor.convert(lifted.frame, to: root)
        let mouse = root.convert(event.locationInWindow, from: nil)
        grab = CGPoint(
            x: mouse.x - inRoot.minX,
            y: root.isFlipped ? mouse.y - inRoot.minY : inRoot.maxY - mouse.y
        )
        card = NSView(frame: inRoot)
        card.wantsLayer = true
        card.shadow = NSShadow()
        card.layer?.cornerRadius = Layout.cardRadius
        card.layer?.shadowOpacity = 0.18
        card.layer?.shadowRadius = 12
        card.layer?.shadowOffset = CGSize(width: 0, height: -4)
        lifted.editor.effectiveAppearance.performAsCurrentDrawingAppearance {
            card.layer?.backgroundColor = Palette.contentBG.cgColor
        }
        let picture = NSImageView(frame: card.bounds)
        picture.image = lifted.image
        picture.imageScaling = .scaleNone
        card.addSubview(picture)

        // The stages start where the columns are now: its place still open.
        target = origin
        for (index, lane) in lanes.enumerated() {
            let top = lane.editor.blocksTop
            let total = lane.blocks.reduce(height) { $0 + $1.block.frame.height }
            lane.stage.frame = NSRect(
                x: 1, y: top, width: lane.editor.bounds.width - 2,
                height: max(lane.editor.bounds.height - top, total + 40)
            )
            arrange(index, animated: false)
            lane.blocks.forEach { lane.stage.addSubview($0.view) }
            lane.editor.addSubview(lane.stage)
        }
        root.addSubview(card)
        return true
    }

    // MARK: - Move

    private func arrange(_ lane: Int, animated: Bool) {
        var y: CGFloat = 0
        NSAnimationContext.runAnimationGroup { context in
            context.duration = animated ? Self.duration : 0
            context.timingFunction = CAMediaTimingFunction(name: .easeOut)
            for (index, item) in lanes[lane].blocks.enumerated() {
                if let target, target.lane == lane, target.index == index { y += height }
                let point = NSPoint(x: -1, y: y)
                if animated {
                    item.view.animator().setFrameOrigin(point)
                } else {
                    item.view.setFrameOrigin(point)
                }
                y += item.block.frame.height
            }
        }
    }

    private func follow(_ mouse: NSPoint, root: NSView) {
        let point = root.convert(mouse, from: nil)
        card.setFrameOrigin(NSPoint(
            x: point.x - grab.x,
            y: root.isFlipped ? point.y - grab.y : point.y + grab.y - height
        ))

        var next: (lane: Int, index: Int)?
        for (index, lane) in lanes.enumerated() {
            guard let scroll = lane.editor.enclosingScrollView else { continue }
            let x = scroll.convert(mouse, from: nil).x
            guard x >= 0, x < scroll.bounds.width else { continue }
            // The card's first line decides, against the closed-up column, so
            // the answer does not move when the gap does.
            let y = lane.stage.convert(mouse, from: nil).y - grab.y + min(height, 40) / 2
            var top: CGFloat = 0
            var slot = 0
            for item in lane.blocks {
                if y < top + item.block.frame.height / 2 { break }
                top += item.block.frame.height
                slot += 1
            }
            next = (index, slot)
        }
        guard next?.lane != target?.lane || next?.index != target?.index else { return }
        let touched = Set([target?.lane, next?.lane].compactMap { $0 })
        target = next
        touched.forEach { arrange($0, animated: true) }
    }

    private func autoscroll(_ mouse: NSPoint) {
        guard let target, let scroll = lanes[target.lane].editor.enclosingScrollView,
              let document = scroll.documentView
        else { return }
        let clip = scroll.contentView
        let y = clip.convert(mouse, from: nil).y - clip.bounds.minY
        let step: CGFloat = y < 40 ? -8 : y > clip.bounds.height - 40 ? 8 : 0
        guard step != 0 else { return }
        let limit = max(0, document.frame.height - clip.bounds.height)
        let next = min(max(clip.bounds.minY + step, -scroll.contentInsets.top), limit)
        clip.scroll(to: NSPoint(x: clip.bounds.minX, y: next))
        scroll.reflectScrolledClipView(clip)
    }

    // MARK: - Drop

    /// The card settles into the gap, then the task is really moved.
    private func drop(root: NSView) {
        let place = target ?? origin
        if target == nil {
            target = origin
            arrange(origin.lane, animated: true)
        }
        let lane = lanes[place.lane]
        let top = lane.blocks.prefix(place.index).reduce(0) { $0 + $1.block.frame.height }
        let landing = lane.stage.convert(
            NSRect(x: 0, y: top, width: card.frame.width, height: height), to: root
        )
        let move = place == origin
            ? nil
            : Command.place(
                ids: [rowId], to: lane.column,
                before: place.index < lane.blocks.count ? lane.blocks[place.index].block.rowId : nil
            )
        NSAnimationContext.runAnimationGroup { context in
            context.duration = Self.duration
            context.timingFunction = CAMediaTimingFunction(name: .easeOut)
            card.animator().setFrameOrigin(landing.origin)
        } completionHandler: {
            MainActor.assumeIsolated {
                if let move {
                    do {
                        try self.store.dispatch([move])
                    } catch {
                        NSSound.beep()
                        self.store.reloadAll()
                    }
                }
                // After the columns have redrawn.
                DispatchQueue.main.async { self.tearDown() }
            }
        }
    }

    private func tearDown() {
        card.removeFromSuperview()
        lanes.forEach { $0.stage.removeFromSuperview() }
        lanes = []
    }
}
