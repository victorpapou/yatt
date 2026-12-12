import AppKit
import QuartzCore

/// The glass popover of v1 (`crates/yatt-macos/src/glassmenu.rs`), ported
/// one to one for the custom-content path (the durations picker opens
/// through `GlassMenu.custom` in v1, centred under its trigger).
@MainActor
final class GlassMenu {
    /// The menu's own round: half the avatar's 36 pt (v1 RADIUS).
    static let radius: CGFloat = 18
    /// v1 MIN_RADIUS — the selector's minimum round.
    static let minRadius: CGFloat = 8
    /// From the anchor's bottom to the menu's top (v1 GAP).
    static let gap: CGFloat = 6
    /// Room round the glass in its panel, so the glass's shadow is never cut
    /// square by the panel's edge (v1 MARGIN).
    static let margin: CGFloat = 30
    /// The scale it shrinks into its corner to (v1 CLOSED_SCALE).
    private static let closedScale: Double = 0.35

    /// A borderless panel that still takes the keyboard (v1 KeyPanel).
    final class KeyPanel: NSPanel {
        override var canBecomeKey: Bool { true }
    }

    /// A plate/wash view (v1 ConcentricView): the fill is drawn in a rounded
    /// path so the dynamic color follows the appearance at draw time, and —
    /// as v1 does — the view overrides the macOS 27 corner-configuration
    /// getter with container-concentric corners (only bites where a corner
    /// of the view sits at the popover glass's corner).
    final class ConcentricView: NSView {
        var fill: NSColor = .clear

        private let cornerRadius: CGFloat

        init(cornerRadius: CGFloat) {
            self.cornerRadius = cornerRadius
            super.init(frame: .zero)
            layerContentsRedrawPolicy = .duringViewResize
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { fatalError() }

        @available(macOS 27.0, *)
        override var cornerConfiguration: NSViewCornerConfiguration? {
            NSViewCornerConfiguration.corners(
                radius: NSViewCornerRadius.containerConcentric(GlassMenu.minRadius)
            )
        }

        override func draw(_ dirtyRect: NSRect) {
            NSBezierPath(
                roundedRect: bounds, xRadius: cornerRadius, yRadius: cornerRadius
            ).setClip()
            fill.setFill()
            bounds.fill()
        }
    }

    /// A tiny holder for the shared open flag the shut animation reads.
    private final class FlagBox {
        var value = false
    }

    private let panel: KeyPanel
    /// The glass; its layer carries the scale and the fade.
    private let holder: NSView
    /// The state the menu is animating to.
    private var open = false
    /// The same, shared with the shut animation's completion.
    private let openFlag = FlagBox()
    /// The anchor on screen: a click on it is its own action's, not "elsewhere".
    private var anchorRect = NSRect.zero
    /// The trigger's centre in the glass's coordinates: what it grows from.
    private var pivot = NSPoint.zero
    private var monitor: Any?
    private var motion: Animated?
    private let clock = DisplayClock()
    /// Tokens of the app-wide observers (kept the menu's whole life; each
    /// handler checks whether the menu is open, so they no-op otherwise).
    // nonisolated: the tokens die with the menu (removal is thread-safe).
    nonisolated(unsafe) private var centerObservers: [NSObjectProtocol] = []
    /// Tokens of the host-window observers (installed per open, removed per
    /// close, so a shut menu watches nothing).
    nonisolated(unsafe) private var hostObservers: [NSObjectProtocol] = []

    /// A popover of the same glass and motion around arbitrary `content`
    /// (`width`×`height`), centred under its trigger (v1 `GlassMenu.custom`).
    init(content: NSView, width: CGFloat, height: CGFloat) {
        // The menu's own panel: no arrow, the system's glass rounded 18.
        panel = KeyPanel(
            contentRect: NSRect(
                x: 0, y: 0, width: width + GlassMenu.margin * 2,
                height: height + GlassMenu.margin * 2
            ),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered, defer: false
        )
        panel.isOpaque = false
        panel.backgroundColor = .clear
        // The window's own shadow is square (drawn round the panel, not the
        // glass); the glass casts its own.
        panel.hasShadow = false
        panel.level = .popUpMenu
        panel.isReleasedWhenClosed = false
        panel.hidesOnDeactivate = true
        panel.isRestorable = false
        panel.orderOut(nil)

        let glass = NSGlassEffectView()
        glass.cornerRadius = GlassMenu.radius
        if glass.responds(to: NSSelectorFromString("setUseReducedShadowRadius:")) {
            glass.setValue(true, forKey: "useReducedShadowRadius")
        }
        glass.frame = NSRect(
            x: GlassMenu.margin, y: GlassMenu.margin, width: width, height: height
        )
        glass.contentView = content
        holder = glass

        let contentView = NSView(
            frame: NSRect(
                x: 0, y: 0, width: width + GlassMenu.margin * 2,
                height: height + GlassMenu.margin * 2
            )
        )
        contentView.addSubview(glass)
        panel.contentView = contentView

        // Warm the motion up at shut state, as v1 does at assemble.
        _ = motionValue()
        panel.orderOut(nil)
        // The shuts a transient NSPopover also does but the v1 monitor does
        // not cover (v1 relied on `hidesOnDeactivate` alone, which only hid
        // the panel and left the monitor and the open flag behind).
        addLifetimeObservers()
    }

    /// The one state the menu animates to: open or shut. Each change runs
    /// from wherever the menu is now (its presented scale and opacity), on
    /// a spring, so quick clicks turn it round mid-way instead of restarting.
    private func motionValue() -> Animated {
        if let motion { return motion }
        holder.wantsLayer = true
        let animated = Animated(clock: clock, law: Tuning.menu, x: 0) { [weak self] p in
            guard let self, let layer = self.holder.layer else { return }
            let s = Self.closedScale + (1.0 - Self.closedScale) * p
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            // Scale about the trigger's edge, wherever AppKit keeps the
            // layer's anchor (view and layer share coordinates).
            let b = self.holder.bounds.size
            let ap = layer.anchorPoint
            let pv = self.pivot
            let dx = CGFloat(pv.x) - CGFloat(ap.x) * b.width
            let dy = CGFloat(pv.y) - CGFloat(ap.y) * b.height
            var t = CATransform3DMakeTranslation(dx, dy, 0)
            t = CATransform3DScale(t, s, s, 1)
            t = CATransform3DTranslate(t, -dx, -dy, 0)
            layer.transform = t
            layer.opacity = Float(max(0.0, min(1.0, p)))
            CATransaction.commit()
        }
        motion = animated
        return animated
    }

    private func setOpen(_ open: Bool) {
        guard self.open != open else { return }
        self.open = open
        let motion = motionValue()
        if open {
            panel.alphaValue = 1.0
            panel.makeKeyAndOrderFront(nil)
        }
        var done: (() -> Void)?
        if !open {
            done = { [weak self] in
                guard let self, !self.openFlag.value else { return }
                if let parent = self.panel.parent {
                    parent.removeChildWindow(self.panel)
                }
                self.panel.orderOut(nil)
            }
        }
        motion.to(open ? 1.0 : 0.0, done: done)
    }

    /// Shuts the menu. A no-op when it is not open, so a second close —
    /// from Esc and a resign in the same moment — removes nothing twice.
    func close() {
        guard open else { return }
        unwatchHost()
        if let monitor {
            NSEvent.removeMonitor(monitor)
            self.monitor = nil
        }
        openFlag.value = false
        setOpen(false)
    }

    /// Whether the menu is open or animating shut.
    var isOpen: Bool { open }

    /// Opens centred under `anchor` (growing out of its top edge), or shuts
    /// it if open (v1 `toggle` with Align::Center).
    func toggle(anchor: NSView) {
        if open {
            close()
            return
        }
        guard let win = anchor.window else { return }
        let r = win.convertToScreen(anchor.convert(anchor.bounds, to: nil))
        anchorRect = r
        // Placed only when it is not on screen (mid-way out it stays put).
        if !panel.isVisible {
            let size = panel.frame.size
            let x = r.origin.x + r.size.width / 2.0 - size.width / 2.0
            panel.setFrameOrigin(
                NSPoint(x: x, y: r.origin.y - GlassMenu.gap - size.height + GlassMenu.margin)
            )
        }
        // It zooms to the edge it is aligned with: centred under the trigger,
        // growing out of its middle-top (v1: pivot = holder's top centre).
        pivot = NSPoint(x: holder.bounds.width / 2.0, y: holder.isFlipped ? 0 : holder.bounds.height)
        openFlag.value = true
        if panel.parent == nil {
            win.addChildWindow(panel, ordered: .above)
            // AppKit resets a child window's level to its parent's; the
            // popover floats at the pop-up level regardless (v1's level).
            panel.level = .popUpMenu
        }
        setOpen(true)
        addMonitor()
        watchHost(win)
    }

    /// App-wide shuts of a transient NSPopover: the app resigning active
    /// (⌘Tab, hide, another app taking focus) and another window of this
    /// app taking key (⌘`, a click in a sibling window — a click is already
    /// covered by the event monitor, this catches the keyboard paths too).
    /// Installed once, for the menu's whole life: each fires only while the
    /// menu is open, and the panel taking key over its host is ignored, so
    /// the popover does not shut itself on its own open (the host resigning
    /// key to the panel posts no become-key of a foreign window).
    /// A plain box the strict concurrency checker trusts to carry a
    /// main-thread-only notification into the main actor (the observer
    /// runs on the main queue, so the crossing is only on paper).
    private struct MainThreadBox<T>: @unchecked Sendable {
        let value: T
    }

    private func addLifetimeObservers() {
        let center = NotificationCenter.default
        centerObservers.append(center.addObserver(
            forName: NSApplication.didResignActiveNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.close() }
        })
        centerObservers.append(center.addObserver(
            forName: NSWindow.didBecomeKeyNotification, object: nil, queue: .main
        ) { [weak self] note in
            let note = MainThreadBox(value: note)
            MainActor.assumeIsolated {
                guard let self, self.open, let window = note.value.object as? NSWindow,
                        window !== self.panel else { return }
                self.close()
            }
        })
    }

    /// The host window going away shuts the popover, as a native one does:
    /// the host closing or miniaturising (its children hide with it).
    private func watchHost(_ host: NSWindow) {
        unwatchHost()
        let center = NotificationCenter.default
        for name in [NSWindow.willCloseNotification, NSWindow.didMiniaturizeNotification] {
            hostObservers.append(center.addObserver(
                forName: name, object: host, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.close() }
            })
        }
    }

    private func unwatchHost() {
        let center = NotificationCenter.default
        for token in hostObservers {
            center.removeObserver(token)
        }
        hostObservers.removeAll()
    }

    deinit {
        let center = NotificationCenter.default
        for token in centerObservers {
            center.removeObserver(token)
        }
        for token in hostObservers {
            center.removeObserver(token)
        }
    }

    /// A click elsewhere or Esc shuts it (v1's local event monitor).
    private func addMonitor() {
        if let monitor {
            NSEvent.removeMonitor(monitor)
        }
        monitor = NSEvent.addLocalMonitorForEvents(
            matching: [.leftMouseDown, .rightMouseDown, .keyDown]
        ) { [weak self] event in
            guard let self else { return event }
            // The margin round the glass is not the menu.
            let size = self.panel.frame.size
            let p = event.locationInWindow
            let onGlass =
                p.x >= GlassMenu.margin && p.y >= GlassMenu.margin
                && p.x <= size.width - GlassMenu.margin
                && p.y <= size.height - GlassMenu.margin
            let mine = (event.window === self.panel) && onGlass
            let esc = event.type == .keyDown && event.keyCode == 53
            let onAnchor: Bool = {
                guard let w = event.window else { return false }
                let r = self.anchorRect
                let sp = w.convertPoint(toScreen: p)
                return sp.x >= r.minX && sp.x <= r.maxX && sp.y >= r.minY && sp.y <= r.maxY
            }()
            if esc || (!mine && !onAnchor && event.type != .keyDown) {
                self.close()
                if esc {
                    return nil
                }
            }
            return event
        }
    }
}
