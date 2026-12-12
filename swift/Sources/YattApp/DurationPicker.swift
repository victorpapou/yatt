import AppKit
import QuartzCore

/// The pomodoro lengths popover of v1 (`crates/yatt-macos/src/roller.rs`),
/// ported one to one: iOS-clock-style digit drums in a glass popover —
/// «РАБОТА» and «ПЕРЕРЫВ», each a clipped column of numbers that follows the
/// scroll or a drag 1:1 and snaps to a row on a spring when it is let go —
/// and the way into the pomodoro settings.
///
/// The v1 quirk carried over: the drums take their start values at creation
/// and are not synced back from the settings window afterwards (v1 reads
/// `durations.current()` once in `DurationPicker::new`).
@MainActor
final class DurationPicker {
    /// The picker's content size (v1 PICK_W×PICK_H).
    static let width: CGFloat = 208
    static let height: CGFloat = 224
    /// Distance of the drums from the content's edges (v1 SIDE).
    private static let side: CGFloat = 6

    /// The picker's root view, handed to `GlassMenu`.
    let root: NSView

    /// The work/break pair the drums last reported (v1's `last` cell).
    private var lastPair: (UInt32, UInt32)
    var onDurations: ((UInt32, UInt32) -> Void)?
    var onOpenSettings: (() -> Void)?

    private var drums: [DrumView] = []
    private var captions: [NSView] = []
    /// Hover items the 20 Hz poller drives (v1 hoverables).
    private var hoverables: [(view: NSView, set: (Bool) -> Void)] = []
    // nonisolated: invalidated from deinit (the timer must die with the view).
    nonisolated(unsafe) private var hoverTimer: Timer?

    init(workMinutes: UInt32, breakMinutes: UInt32) {
        lastPair = (workMinutes, breakMinutes)
        let root = FlippedView(frame: NSRect(x: 0, y: 0, width: Self.width, height: Self.height))
        self.root = root

        let drumConfigs: [(String, CGFloat, [String], Int, Int)] = [
            (
                "РАБОТА", Self.side,
                DrumMath.stops(lo: 5, hi: 120),
                DrumMath.stopIndex(minutes: workMinutes, lo: 5, hi: 120),
                0
            ),
            (
                "ПЕРЕРЫВ", Self.width - Self.side - DrumMath.width,
                DrumMath.stops(lo: 5, hi: 60),
                DrumMath.stopIndex(minutes: breakMinutes, lo: 5, hi: 60),
                1
            ),
        ]
        for (index, config) in drumConfigs.enumerated() {
            let (cap, x, values, initial, side) = config
            let capView = NSTextField(labelWithString: cap)
            capView.font = NSFont.systemFont(ofSize: 11, weight: .semibold)
            capView.textColor = .secondaryLabelColor
            let cw = capView.fittingSize.width.rounded(.up)
            capView.frame = NSRect(x: x + DrumMath.width / 2.0 - cw / 2.0, y: 8, width: cw, height: 14)
            root.addSubview(capView)
            captions.append(capView)

            // The grey plate behind the selected row.
            let plate = GlassMenu.ConcentricView(cornerRadius: 12)
            plate.fill = .systemFill
            plate.frame = NSRect(
                x: x, y: 28 - DrumMath.headroom + DrumMath.cy - 16, width: DrumMath.width, height: 32
            )
            root.addSubview(plate)

            let drum = DrumView(values: values, initial: initial)
            drum.frame = NSRect(
                x: x, y: 28 - DrumMath.headroom, width: DrumMath.width, height: DrumMath.viewHeight
            )
            root.addSubview(drum)
            drums.append(drum)

            // The plate's brighter overlay, shown while the drum is active.
            let glow = GlassMenu.ConcentricView(cornerRadius: 12)
            glow.fill = NSColor.labelColor.withAlphaComponent(0.1)
            glow.frame = plate.frame
            glow.alphaValue = 0
            root.addSubview(glow)
            drum.glow = glow

            // The caption steps back while the pointer is on the drum, where
            // the upper chevron lies over it.
            let was = HoverFlag()
            hoverables.append((drum, { [weak self, weak drum, was] inside in
                drum?.setHover(inside)
                if was.value != inside {
                    was.value = inside
                    if let cap = self?.captions[index] {
                        fadeAlpha(cap, to: inside ? 0 : 1)
                    }
                }
            }))
        }

        // «Настройки помидора…» as the menu's last row was: the same hover
        // wash the menu rows get — a 32 pt row inset 6 pt, label 10 pt in.
        let row = NSView(frame: NSRect(x: 6, y: 186, width: Self.width - 12, height: 32))
        let wash = GlassMenu.ConcentricView(cornerRadius: 12)
        wash.frame = row.bounds
        wash.fill = .systemFill
        wash.alphaValue = 0
        row.addSubview(wash)
        let label = NSTextField(labelWithString: "Настройки помидора…")
        label.font = NSFont.systemFont(ofSize: 13)
        label.textColor = NSColor.labelColor.withAlphaComponent(0.72)
        label.frame = NSRect(x: 10, y: 7, width: Self.width - 52, height: 18)
        row.addSubview(label)
        let button = NSButton(title: "", target: self, action: #selector(openSettingsTapped))
        button.isBordered = false
        button.isTransparent = true
        button.frame = row.bounds
        row.addSubview(button)
        root.addSubview(row)
        let rowFlag = HoverFlag()
        hoverables.append((row, { [weak wash, rowFlag] inside in
            if rowFlag.value != inside {
                rowFlag.value = inside
                if let wash {
                    fadeAlpha(wash, to: inside ? 1 : 0)
                }
            }
        }))

        // Hover for the drums and the settings row: tracking areas in this
        // borderless panel go silent after the first enter and mouse-moved
        // events are never generated, so a 20 Hz timer polls the cursor.
        hoverTimer = Timer.scheduledTimer(withTimeInterval: 0.05, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.pollHover()
            }
        }

        // A drum settling updates its side and tells the app the pair.
        for (index, drum) in drums.enumerated() {
            drum.onChange = { [weak self] idx in
                let m = DrumMath.stopMinutes(idx: idx)
                var cur = self?.lastPair ?? (0, 0)
                if index == 0 {
                    cur.0 = m
                } else {
                    cur.1 = m
                }
                if let self, cur != self.lastPair {
                    self.lastPair = cur
                    self.onDurations?(cur.0, cur.1)
                }
            }
        }
    }

    deinit {
        hoverTimer?.invalidate()
    }

    @objc private func openSettingsTapped() {
        onOpenSettings?()
    }

    private func pollHover() {
        let screen = NSEvent.mouseLocation
        for (view, set) in hoverables {
            var inside = false
            if let w = view.window, w.isVisible {
                let wp = w.convertPoint(fromScreen: screen)
                let p = view.convert(wp, from: nil)
                let b = view.bounds
                inside = p.x >= 0 && p.y >= 0 && p.x <= b.width && p.y <= b.height
            }
            set(inside)
            if inside {
                view.needsDisplay = true
            }
        }
    }
}

/// A dedup flag for the hover setters (v1's `Cell<bool>`s).
private final class HoverFlag {
    var value = false
}

/// A view whose origin is its top-left, as all the popover's layout math in
/// v1 assumes (v1 `classes.rs FlippedView`).
final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}

/// Fades a view's alpha on its layer (v1 `roller.rs fade_alpha`).
/// `animator().alphaValue` retriggers `updateTrackingAreas` on views in this
/// panel, which flaps mouse-enter/exit; a plain opacity animation does not.
func fadeAlpha(_ v: NSView, to: CGFloat) {
    if let layer = v.layer {
        layer.removeAnimation(forKey: "fade.opacity")
        let a = CABasicAnimation(keyPath: "opacity")
        a.fromValue = Double(v.alphaValue)
        a.toValue = Double(to)
        a.duration = 0.2
        layer.add(a, forKey: "fade.opacity")
    }
    v.alphaValue = to
}

/// The drum's geometry and the picker's stop math (v1 `roller.rs` constants
/// and helpers), exposed for the unit tests.
enum DrumMath {
    static let rowH: Double = 38.0
    /// How many rows of travel the drum window covers.
    static let drumRows: Double = 3.4
    /// The drum is a cylinder on a horizontal axis: a row `d` steps off centre
    /// rides the arc `R·sin(d·K)` down the face and flattens to `cos(d·K)` of
    /// its height, so the edges curve away like an iOS picker.
    static let radius: Double = rowH * drumRows / 2.0
    /// Angle per row: a row's arc length at the front is its height.
    static let k: Double = rowH / radius
    /// Distance of each step chevron from the drum's centre.
    static let chevronD: Double = 77.6
    /// Extra drum height above the rows, where the top chevron overlaps the
    /// column's caption (v1 DRUM_EXT).
    static let headroom: Double = 20.0
    /// The selected row's centre in the drum view.
    static let cy: Double = headroom + rowH * drumRows / 2.0
    /// The drum view's height: room for the lower chevron.
    static let viewHeight: Double = cy + chevronD + 12.0
    /// The drum's width (v1 DRUM_W).
    static let width: Double = 95.0
    /// Rubber band past either end (v1 RUB).
    static let rubber: Double = 1.2

    /// The drawn overshoot follows the pull with a slope that eases from 1
    /// to 0, so there is no kink at the edge (v1 `to_raw`).
    static func toRaw(_ pos: Double, n: Double) -> Double {
        let last = n - 1.0
        func un(_ o: Double) -> Double {
            -rubber * log(1.0 - min(o / rubber, 0.999))
        }
        if pos > last {
            return last + un(pos - last)
        } else if pos < 0.0 {
            return -un(-pos)
        } else {
            return pos
        }
    }

    /// The inverse of `toRaw` (v1 `from_raw`).
    static func fromRaw(_ raw: Double, n: Double) -> Double {
        let last = n - 1.0
        func rub(_ x: Double) -> Double {
            rubber * (1.0 - exp(-x / rubber))
        }
        if raw > last {
            return last + rub(raw - last)
        } else if raw < 0.0 {
            return -rub(-raw)
        } else {
            return raw
        }
    }

    /// The minute stops a drum lists, top to bottom (v1 `stops`).
    static func stops(lo: UInt32, hi: UInt32) -> [String] {
        stride(from: lo, through: hi, by: 5).map { String(format: "%02d", $0) }
    }

    /// The index of `minutes` on the stops, rounded to the nearest (v1
    /// `stop_index`).
    static func stopIndex(minutes: UInt32, lo: UInt32, hi: UInt32) -> Int {
        let n = Int((hi - lo) / 5 + 1)
        return Int((Int(minutes) - Int(lo) + 2) / 5).clamped(to: 0..<n)
    }

    /// The minutes a stop index stands for (v1 `stop_minutes`).
    static func stopMinutes(idx: Int) -> UInt32 {
        UInt32(idx + 1) * 5
    }
}

extension Int {
    fileprivate func clamped(to range: Range<Int>) -> Int {
        Swift.min(Swift.max(self, range.lowerBound), range.upperBound - 1)
    }
}

/// One digit column of the picker (v1 `roller.rs DrumView`/`Drum`).
@MainActor
final class DrumView: NSView {
    private let values: [String]
    /// The drawn position: the index of the row at the centre, fractional.
    private var pos: Double
    /// Where the running glide or snap is heading, so quick taps on a
    /// chevron add up instead of restarting from the mid-flight position.
    private var goal: Double?
    private var anim: Animated!
    /// Chevron opacity, 0…1, animated on hover changes.
    private var chevAlpha = 0.0
    private var chevAnim: Animated!
    private var snapTimer: Timer?
    /// A mouse press in progress: (start x, start y, pos at start).
    private var drag: (x: CGFloat, y: CGFloat, pos: Double)?
    /// The press has moved enough to be a drag (a tap leaves the motion alone).
    private var dragging = false
    /// Recent (time, y) samples of a drag, for the fling's speed.
    private var track: [(t: Double, y: CGFloat)] = []
    /// The pointer's last reported position over the drum (hover dedup).
    private var hover = false
    /// Fonts by rounded half-point size, so draw does not churn NSFont.
    private var fonts: [Int: NSFont] = [:]
    /// The plate's brighter overlay, shown while the drum is active.
    weak var glow: NSView?
    /// Reported when a glide or snap lands (v1's `on_change`).
    var onChange: ((Int) -> Void)?

    init(values: [String], initial: Int) {
        self.values = values
        self.pos = Double(initial)
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .duringViewResize
        let clock = DisplayClock()
        anim = Animated(clock: clock, law: Tuning.slight, x: Double(initial)) { [weak self] p in
            self?.springApplied(p)
        }
        // The chevrons fade on the same clock as the drum's motion.
        chevAnim = Animated(clock: DisplayClock(), law: Tuning.slight, x: chevAlpha) { [weak self] a in
            self?.chevAlpha = max(0.0, min(1.0, a))
            self?.needsDisplay = true
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    /// The animated value writes the drawn position and redraws.
    private func springApplied(_ p: Double) {
        pos = p
        needsDisplay = true
    }

    // MARK: - Drawing

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        let b = bounds
        let cy = DrumMath.cy
        // The rows keep their place; DRUM_EXT of empty headroom sits above
        // them for the top chevron.
        for (i, v) in values.enumerated() {
            let d = Double(i) - pos
            let ad = abs(d)
            if ad * DrumMath.k > 1.5 {
                continue
            }
            let phi = d * DrumMath.k
            let cosPhi = max(cos(phi), 0.0)
            let alpha = cosPhi * cosPhi
            if alpha < 0.02 {
                continue
            }
            let y = cy + DrumMath.radius * sin(phi)
            // A point on the cylinder at angle phi keeps cos(phi) of its
            // height, like surface curving away over the drum's silhouette.
            let flatten = max(cosPhi, 0.08)
            let font = fontFor(25.0)
            // v1 ink: control_ink (label @ 72 %) × the row's alpha × 0.9.
            let ink = NSColor.labelColor.withAlphaComponent(alpha * 0.9 * 0.72)
            let attrs: [NSAttributedString.Key: Any] = [
                .font: font,
                .foregroundColor: ink,
            ]
            let s = v as NSString
            let sz = s.size(withAttributes: attrs)
            let p = NSPoint(x: (b.size.width - sz.width) / 2.0, y: y - sz.height / 2.0)
            // Foreshorten about the row's own centre line.
            if let g = NSGraphicsContext.current {
                let cg = g.cgContext
                cg.setShouldSubpixelPositionFonts(true)
                cg.setShouldSubpixelQuantizeFonts(false)
                NSGraphicsContext.saveGraphicsState()
                let tx = p.x + sz.width / 2.0
                cg.translateBy(x: tx, y: y)
                cg.scaleBy(x: 1.0, y: flatten)
                cg.translateBy(x: -tx, y: -y)
                s.draw(at: p, withAttributes: attrs)
                NSGraphicsContext.restoreGraphicsState()
            } else {
                s.draw(at: p, withAttributes: attrs)
            }
        }
        // The step chevrons, drawn while the pointer is over the drum: small,
        // thin, dim, equally far from the centre, and the one under the
        // pointer brighter.
        let ca = chevAlpha
        if ca > 0.01 {
            let cx = b.size.width / 2.0
            let mouse = window.map { convert($0.mouseLocationOutsideOfEventStream, from: nil) }
            for dir in [-1.0, 1.0] {
                let ccy = cy + dir * DrumMath.chevronD
                let hot =
                    mouse.map { m in
                        abs(m.x - cx) < 14.0 && abs(m.y - ccy) < 12.0
                    } ?? false
                let a = (hot ? 0.95 : 0.4) * ca
                NSColor.labelColor.withAlphaComponent(a * 0.72).setStroke()
                let path = NSBezierPath()
                path.lineWidth = 1.5
                path.lineCapStyle = .round
                path.lineJoinStyle = .round
                // Up chevron above the centre, down chevron below.
                path.move(to: NSPoint(x: cx - 4.5, y: ccy - 1.5 * dir))
                path.line(to: NSPoint(x: cx, y: ccy + 1.5 * dir))
                path.line(to: NSPoint(x: cx + 4.5, y: ccy - 1.5 * dir))
                path.stroke()
            }
        }
    }

    private func fontFor(_ size: Double) -> NSFont {
        let key = Int((size * 2.0).rounded())
        if let f = fonts[key] {
            return f
        }
        let f = NSFont.monospacedDigitSystemFont(ofSize: size, weight: .semibold)
        fonts[key] = f
        return f
    }

    // MARK: - Motion

    /// Writes the drawn position everywhere it is read, and keeps the
    /// spring's own value in step so a later snap starts from here, not
    /// stale state (v1 `set_pos`).
    private func setPos(_ p: Double) {
        goal = nil
        pos = p
        anim?.set(p)
        needsDisplay = true
    }

    /// Lets the drum settle on the nearest row (v1 `snap`).
    private func snap() {
        let n = Double(values.count)
        guard n > 0 else { return }
        let target = min(max(pos.rounded(), 0), n - 1)
        goal = target
        let idx = Int(target)
        anim?.to(target) { [weak self] in
            self?.onChange?(idx)
        }
    }

    /// Springs the drum to `target` (a row index) and reports it on landing
    /// (v1 `glide`).
    private func glide(to target: Double) {
        guard let anim else {
            pos = target
            needsDisplay = true
            return
        }
        goal = target
        let idx = Int(target.rounded())
        anim.to(target) { [weak self] in
            self?.onChange?(idx)
        }
        needsDisplay = true
    }

    /// A chevron click: one row up or down, springing to the new stop
    /// (v1 `nudge`).
    private func nudge(_ dir: Int) {
        let n = values.count
        guard n > 0 else { return }
        let cur = Int((goal ?? pos.rounded()).rounded())
        let target = min(max(cur + dir, 0), n - 1)
        if target == cur {
            return
        }
        glide(to: Double(target))
    }

    /// A scroll has paused: the snap waits a beat for the fingers to be done
    /// (v1 `arm_snap`). The timer lives 0.12 s and is invalidated by the
    /// next scroll or the snap.
    private func armSnap() {
        snapTimer?.invalidate()
        snapTimer = Timer.scheduledTimer(withTimeInterval: 0.12, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.snap()
            }
        }
    }

    // MARK: - Input

    override func scrollWheel(with event: NSEvent) {
        let k = event.hasPreciseScrollingDeltas ? 1.0 : DrumMath.rowH * 0.5
        let dy = event.scrollingDeltaY * k / DrumMath.rowH
        // Natural scrolling: a swipe up moves to the next row.
        let d = event.isDirectionInvertedFromDevice ? -dy : dy
        let n = Double(values.count)
        setPos(DrumMath.fromRaw(DrumMath.toRaw(pos, n: n) + d, n: n))
        // Momentum keeps arriving on its own; the snap waits for the events
        // to stop, so the swipe's inertia is not cut short.
        let phase = event.phase
        let mom = event.momentumPhase
        if phase.contains(.began) || phase.contains(.changed) || phase.contains(.mayBegin) {
            // Fingers are down: the drum only follows them, even through a
            // pause; it must not snap under them.
            snapTimer?.invalidate()
            snapTimer = nil
        } else if phase.contains(.ended) || phase.contains(.cancelled) {
            snapTimer?.invalidate()
            snapTimer = nil
            snap()
        } else {
            // Fingers lifted (momentum may follow), or a notched wheel.
            armSnap()
        }
    }

    override func keyDown(with event: NSEvent) {
        switch event.keyCode {
        // Up / down: one row, adding up when pressed quickly.
        case 126: nudge(-1)
        case 125: nudge(1)
        // Left / right: the neighbouring drum.
        case 123, 124: moveFocus(toSibling: event.keyCode == 123)
        default: break
        }
    }

    private func moveFocus(toSibling back: Bool) {
        guard let parent = superview else { return }
        let drums = parent.subviews.compactMap { $0 as? DrumView }
        guard let i = drums.firstIndex(where: { $0 === self }) else { return }
        let j = back ? i - 1 : i + 1
        guard j >= 0 && j < drums.count else { return }
        window?.makeFirstResponder(drums[j])
    }

    override func mouseDown(with event: NSEvent) {
        let p = event.locationInWindow
        drag = (p.x, p.y, pos)
        track = [(event.timestamp, p.y)]
        dragging = false
        window?.makeFirstResponder(self)
    }

    override func mouseDragged(with event: NSEvent) {
        guard var start = drag else { return }
        let q = event.locationInWindow
        if !dragging {
            if abs(q.x - start.x) < 4.0 && abs(q.y - start.y) < 4.0 {
                return
            }
            // The drag starts from wherever the drum is now.
            dragging = true
            start = (q.x, q.y, pos)
            drag = start
            return
        }
        let n = Double(values.count)
        // The content follows the finger: drag down, earlier rows come up.
        let y = event.locationInWindow.y
        track.append((event.timestamp, y))
        let keepFrom = event.timestamp - 0.12
        track.removeAll { $0.t < keepFrom }
        setPos(
            DrumMath.fromRaw(
                DrumMath.toRaw(start.pos, n: n) + Double(y - start.y) / DrumMath.rowH,
                n: n
            )
        )
    }

    override func mouseUp(with event: NSEvent) {
        let start = drag
        drag = nil
        if let start {
            let p = event.locationInWindow
            let viewP = convert(p, from: nil)
            // A press that never moved is a tap: on a chevron it steps one
            // row, anywhere else it glides to the row under it.
            if !dragging && abs(p.x - start.x) < 4.0 && abs(p.y - start.y) < 4.0 {
                let cx = bounds.width / 2.0
                let cy = DrumMath.cy
                if abs(viewP.y - (cy - DrumMath.chevronD)) < 12.0
                    && abs(viewP.x - cx) < 14.0
                {
                    nudge(-1)
                    return
                }
                if abs(viewP.y - (cy + DrumMath.chevronD)) < 12.0
                    && abs(viewP.x - cx) < 14.0
                {
                    nudge(1)
                    return
                }
                let n = Double(values.count)
                if n > 0 {
                    let off =
                        asin(max(-1.0, min(1.0, (viewP.y - cy) / DrumMath.radius)))
                        / DrumMath.k
                    let idx = min(max((pos + off).rounded(), 0), n - 1)
                    if abs(idx - pos.rounded()) > 0.5 {
                        glide(to: idx)
                        return
                    }
                }
            }
        }
        // A fling: carry on in the finger's direction with its speed, and
        // settle on a row, as the iOS wheel does.
        let v: Double
        if let first = track.first, let last = track.last, last.t - first.t > 0.01 {
            v = Double(last.y - first.y) / (last.t - first.t) / DrumMath.rowH
        } else {
            v = 0.0
        }
        track.removeAll()
        let n = Double(values.count)
        if start != nil && abs(v) > 2.0 && n > 0 {
            let target = min(max((pos + v * 0.22).rounded(), 0), n - 1)
            glide(to: target)
            return
        }
        snap()
    }

    // MARK: - Focus and hover

    override func becomeFirstResponder() -> Bool {
        setGlow(true)
        return true
    }

    override func resignFirstResponder() -> Bool {
        setGlow(false)
        return true
    }

    /// Lights or dims the drum's plate by two steps (v1 `set_glow`).
    private func setGlow(_ on: Bool) {
        if let glow {
            fadeAlpha(glow, to: on ? 1.0 : 0.0)
        }
    }

    /// The pointer entered (true) or left (false) the drum (v1's `on_hover`).
    func setHover(_ inside: Bool) {
        if hover.replace(with: inside) == inside {
            return
        }
        // The hovered drum takes the keyboard, for the arrow keys.
        if inside, let w = window {
            let fr = w.firstResponder
            if fr !== self && !(fr is NSText) {
                w.makeFirstResponder(self)
            }
        }
        // Pointer gone: the focus (and its lit plate) goes with it.
        if !inside, let w = window, w.firstResponder === self {
            w.makeFirstResponder(nil)
        }
        chevAnim?.to(inside ? 1.0 : 0.0)
        needsDisplay = true
    }
}

extension Bool {
    /// v1's `Cell::replace`: sets to `newValue`, returns the old value.
    fileprivate mutating func replace(with newValue: Bool) -> Bool {
        let old = self
        self = newValue
        return old
    }
}
