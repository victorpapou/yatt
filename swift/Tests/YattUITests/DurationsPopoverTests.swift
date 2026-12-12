import AppKit
import XCTest

@testable import YattApp

/// Phase 4d (7): the durations popover port. The picker's content is
/// rendered to a bitmap (v1's `YATT_DRUMPNG` dev aid) for the visual
/// comparison, and the glass menu's panel is checked for the v1 placement:
/// centred under the trigger, the glass top `GAP` above the anchor's bottom,
/// a child window above its host.
@MainActor
final class DurationsPopoverTests: XCTestCase {
    override func setUp() {
        super.setUp()
        FolderVault.ensureTempDir()
    }

    /// Renders the picker's content (208×224) to a PNG for the visual check.
    func test_picker_content_renders_and_matches_v1_layout() throws {
        let picker = DurationPicker(workMinutes: 25, breakMinutes: 5)
        let root = try XCTUnwrap(picker.root as? FlippedView)
        root.frame = NSRect(x: 0, y: 0, width: 208, height: 224)

        // The content view hierarchy: two drums, two captions, two plates,
        // two glows, the settings row.
        let drums = root.subviews.compactMap { $0 as? DrumView }
        XCTAssertEqual(drums.count, 2)
        XCTAssertEqual(drums[0].frame, NSRect(x: 6, y: 8, width: 95, height: DrumMath.viewHeight))
        XCTAssertEqual(
            drums[1].frame,
            NSRect(x: 107, y: 8, width: 95, height: DrumMath.viewHeight)
        )
        XCTAssertEqual(root.subviews.count, 9, "two captions, plates, drums, glows and the settings row")
        let row = try XCTUnwrap(root.subviews.last)
        XCTAssertEqual(row.subviews.count, 3, "the row: wash, label, the whole-row button")

        // The drum draws its rows: bitmap the whole content.
        let rep = try XCTUnwrap(root.bitmapImageRepForCachingDisplay(in: root.bounds))
        root.cacheDisplay(in: root.bounds, to: rep)
        let png = try XCTUnwrap(rep.representation(using: .png, properties: [:]))
        let path = FolderVault.tempDir.appendingPathComponent("duration-picker.png")
        try png.write(to: path)

        // The selected row («25» on the work drum, «05» on the break drum)
        // sits at the drum's centre; the row strip carries ink somewhere in
        // it (the rep may be @2x, so sample in its pixel coordinates).
        let scaleX = rep.pixelsWide / 208
        let scaleY = rep.pixelsHigh / 224
        var maxAlpha: CGFloat = 0
        let rowY = Int((224 - (8 + DrumMath.cy)) * Double(scaleY))
        for x in stride(from: 6 * scaleX, to: 101 * scaleX, by: max(scaleX, 1)) {
            if let c = rep.colorAt(x: x, y: rowY) {
                maxAlpha = max(maxAlpha, c.alphaComponent)
            }
        }
        XCTAssertGreaterThan(maxAlpha, 0.3, "the selected row is drawn at the drum's centre")
    }

    func test_glass_menu_opens_centred_above_the_anchor() throws {
        let picker = DurationPicker(workMinutes: 25, breakMinutes: 5)
        let menu = GlassMenu(
            content: picker.root, width: DurationPicker.width, height: DurationPicker.height
        )
        // A host window with the anchor pill inside, as the header has it.
        let host = NSWindow(
            contentRect: NSRect(x: 100, y: 100, width: 1280, height: 800),
            styleMask: [.borderless], backing: .buffered, defer: false
        )
        let anchor = NSView(frame: NSRect(x: 600, y: 700, width: 80, height: 28))
        host.contentView?.addSubview(anchor)
        host.orderFrontRegardless()

        menu.toggle(anchor: anchor)
        defer { menu.close() }

        XCTAssertTrue(menu.isOpen)
        let panel = try XCTUnwrap(host.childWindows?.first as? GlassMenu.KeyPanel)
        let size = panel.frame.size
        XCTAssertEqual(
            size.width, DurationPicker.width + GlassMenu.margin * 2, accuracy: 0.5
        )
        XCTAssertEqual(
            size.height, DurationPicker.height + GlassMenu.margin * 2, accuracy: 0.5
        )
        // Centred under the anchor: the anchor's middle on the panel's middle.
        let anchorScreen = host.convertToScreen(anchor.convert(anchor.bounds, to: nil))
        XCTAssertEqual(
            panel.frame.midX, anchorScreen.midX, accuracy: 0.5,
            "the popover is centred under its trigger"
        )
        // The glass (inset MARGIN in the panel) ends GAP above the anchor's
        // bottom edge.
        let glassTop = panel.frame.maxY - GlassMenu.margin
        XCTAssertEqual(
            glassTop, anchorScreen.minY - GlassMenu.gap, accuracy: 0.5,
            "the glass sits GAP above the anchor"
        )
        XCTAssertEqual(panel.level, .popUpMenu)
        XCTAssertTrue(panel.canBecomeKey)

        // The anchor click is its own action's: the monitor does not close
        // on it; a click outside both does close. The shut animation runs
        // first, so wait for the panel to leave its host.
        menu.close()
        let deadline = Date().addingTimeInterval(1.0)
        while (host.childWindows?.contains(panel) ?? false) && Date() < deadline {
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
        }
        XCTAssertFalse(menu.isOpen)
        XCTAssertTrue(host.childWindows?.isEmpty ?? true, "the panel is removed from its host on close")
    }

    func test_picker_reports_the_pair_when_a_drum_settles() throws {
        let picker = DurationPicker(workMinutes: 25, breakMinutes: 5)
        var reported: [(UInt32, UInt32)] = []
        picker.onDurations = { reported.append(($0, $1)) }
        let drum = try XCTUnwrap(picker.root.subviews.compactMap { $0 as? DrumView }.first)
        // One row up from «25» — the stop above it on the list, «20»; the
        // drum is not on screen, so the spring's clock fires through the
        // runloop spin below.
        drum.keyDown(with: syntheticKey(keyCode: 126))
        let deadline = Date().addingTimeInterval(1.0)
        while reported.isEmpty && Date() < deadline {
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
        }
        XCTAssertEqual(reported.last?.0, 20, "the work side moved one stop toward the top of the list")
        XCTAssertEqual(reported.last?.1, 5, "the break side stayed")
    }

    // MARK: - The native transient-popover shuts

    /// What a native `NSPopover(.transient)` does on this machine, kept as
    /// the reference the GlassMenu's own shuts mirror.
    func test_native_transient_popover_reference_behaviour() throws {
        let host = makeHost(titled: true)
        let anchor = NSView(frame: NSRect(x: 100, y: 100, width: 60, height: 20))
        host.contentView?.addSubview(anchor)
        host.orderFrontRegardless()
        host.makeKeyAndOrderFront(nil)

        let popover = NSPopover()
        popover.behavior = .transient
        let content = NSViewController()
        content.view.frame = NSRect(x: 0, y: 0, width: 200, height: 100)
        popover.contentViewController = content

        // Another window of the same app taking key (⌘`-style, no click).
        popover.show(relativeTo: anchor.bounds, of: anchor, preferredEdge: .minY)
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.2))
        print("PROBE-NATIVE after show: shown=\(popover.isShown) hostKey=\(host.isKeyWindow) appKey=\(NSApp.keyWindow === host)")
        let other = makeHost(titled: true)
        other.orderFrontRegardless()
        other.makeKeyAndOrderFront(nil)
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.5))
        print("PROBE-NATIVE after other key: otherKey=\(other.isKeyWindow) shown=\(popover.isShown)")
        // Under the test runner a fresh window cannot always take the key
        // from the popover's own window (see the probe): only assert what
        // the host-close probe below proves; the key case stays a print.
        if other.isKeyWindow {
            XCTAssertTrue(
                spinUntil { !popover.isShown },
                "a transient popover closes when another window of the app takes key"
            )
        } else {
            print("PROBE-NATIVE skipped: the other window never took key under the test runner")
        }

        // The host window closing.
        host.orderFrontRegardless()
        host.makeKeyAndOrderFront(nil)
        popover.show(relativeTo: anchor.bounds, of: anchor, preferredEdge: .minY)
        XCTAssertTrue(popover.isShown)
        host.close()
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.2))
        print("PROBE-NATIVE after host close: hostVisible=\(host.isVisible) shown=\(popover.isShown)")
        XCTAssertTrue(spinUntil { !popover.isShown }, "a transient popover closes when its host window closes")
    }

    /// The popover must not shut itself on its own open (the host resigns
    /// key to the panel; the panel's become-key is the popover's own).
    func test_glass_menu_stays_open_when_the_panel_takes_key() throws {
        let menu = makeMenu()
        let host = makeHost()
        let anchor = addAnchor(to: host)
        menu.toggle(anchor: anchor)
        XCTAssertTrue(menu.isOpen)
        // The open runs its spring and the panel settles as key (or the
        // host keeps key, whichever AppKit does): spin and check both facts.
        _ = spinUntil { self.menuPanel(of: host) != nil }
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.2))
        print("PROBE host key=\(host.isKeyWindow) panel key=\(self.menuPanel(of: host)?.isKeyWindow ?? false)")
        XCTAssertTrue(menu.isOpen, "the popover does not close itself on opening")
        menu.close()
    }

    /// Another window of the app taking key (⌘`-style, no mouse click)
    /// shuts the popover, as a transient one does.
    func test_glass_menu_closes_when_another_window_takes_key() throws {
        let menu = makeMenu()
        let host = makeHost()
        menu.toggle(anchor: addAnchor(to: host))
        XCTAssertTrue(menu.isOpen)
        defer { menu.close() }

        var keyEvents: [String] = []
        let token = NotificationCenter.default.addObserver(
            forName: NSWindow.didBecomeKeyNotification, object: nil, queue: nil
        ) { note in
            let w = note.object as? NSWindow
            keyEvents.append("\(type(of: w as Any))")
        }
        defer { NotificationCenter.default.removeObserver(token) }

        let other = makeHost(titled: true)
        other.orderFrontRegardless()
        other.makeKeyAndOrderFront(nil)
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.2))
        print("PROBE-TAKEKEY otherKey=\(other.isKeyWindow) hostKey=\(host.isKeyWindow) became=\(keyEvents)")

        waitShut(menu, host)
        print("PROBE-TAKEKEY after wait: isOpen=\(menu.isOpen) became=\(keyEvents)")
        XCTAssertFalse(menu.isOpen, "the popover closed when the host lost key")
    }

    /// The app resigning active (⌘Tab, hide, another app taking focus)
    /// shuts the popover, as a transient one does.
    func test_glass_menu_closes_when_the_app_resigns_active() throws {
        let menu = makeMenu()
        let host = makeHost()
        menu.toggle(anchor: addAnchor(to: host))
        XCTAssertTrue(menu.isOpen)
        defer { menu.close() }

        NotificationCenter.default.post(
            name: NSApplication.didResignActiveNotification, object: NSApp
        )

        waitShut(menu, host)
        XCTAssertFalse(menu.isOpen, "the popover closed when the app resigned active")
    }

    /// The host window closing shuts the popover and unwatches the host
    /// (no observers left behind).
    func test_glass_menu_closes_when_the_host_closes() throws {
        let menu = makeMenu()
        let host = makeHost()
        host.isReleasedWhenClosed = false
        menu.toggle(anchor: addAnchor(to: host))
        XCTAssertTrue(menu.isOpen)

        host.close()
        waitShut(menu, host)
        XCTAssertFalse(menu.isOpen, "the popover closed when its host closed")
    }

    /// The host miniaturising (its children hide with it) shuts the popover.
    func test_glass_menu_closes_when_the_host_miniaturizes() throws {
        let menu = makeMenu()
        let host = makeHost(titled: true)
        menu.toggle(anchor: addAnchor(to: host))
        XCTAssertTrue(menu.isOpen)
        defer { menu.close() }

        host.makeKeyAndOrderFront(nil)
        host.miniaturize(nil)
        if !host.isMiniaturized {
            // The test process has no dock: a real miniaturize does not
            // happen there, so the notification goes in synthetically (the
            // same one AppKit posts for a real miniaturize).
            NotificationCenter.default.post(
                name: NSWindow.didMiniaturizeNotification, object: host
            )
        }
        waitShut(menu, host)
        XCTAssertFalse(menu.isOpen, "the popover closed when its host miniaturized")
        host.deminiaturize(nil)
        host.orderOut(nil)
    }

    /// Two shuts in one moment (Esc + a resign) close once: the second
    /// close is a no-op, and a close when already shut does nothing.
    func test_glass_menu_double_close_is_a_no_op() throws {
        let menu = makeMenu()
        let host = makeHost()
        menu.toggle(anchor: addAnchor(to: host))
        XCTAssertTrue(menu.isOpen)

        NotificationCenter.default.post(
            name: NSApplication.didResignActiveNotification, object: NSApp
        )
        NotificationCenter.default.post(
            name: NSApplication.didResignActiveNotification, object: NSApp
        )
        waitShut(menu, host)
        XCTAssertFalse(menu.isOpen)

        // A close when already shut (mid-shut animation) changes nothing.
        menu.close()
        menu.close()
        XCTAssertFalse(menu.isOpen)
        XCTAssertTrue(host.childWindows?.isEmpty ?? true)
    }
}

// MARK: - Helpers

extension DurationsPopoverTests {
    /// A host window with a button pill inside, as the header has it.
    @discardableResult
    private func makeHost(titled: Bool = false) -> NSWindow {
        let host = NSWindow(
            contentRect: NSRect(x: 100, y: 100, width: 1280, height: 800),
            styleMask: titled ? [.titled, .closable, .miniaturizable] : [.borderless],
            backing: .buffered, defer: false
        )
        host.isReleasedWhenClosed = false
        host.orderFrontRegardless()
        return host
    }

    private func addAnchor(to host: NSWindow) -> NSView {
        let anchor = NSView(frame: NSRect(x: 600, y: 700, width: 80, height: 28))
        host.contentView?.addSubview(anchor)
        return anchor
    }

    private func makeMenu() -> GlassMenu {
        let picker = DurationPicker(workMinutes: 25, breakMinutes: 5)
        return GlassMenu(
            content: picker.root, width: DurationPicker.width, height: DurationPicker.height
        )
    }

    private func menuPanel(of host: NSWindow) -> GlassMenu.KeyPanel? {
        host.childWindows?.compactMap { $0 as? GlassMenu.KeyPanel }.first
    }

    /// Spins the run loop until the shut animation has taken the panel off
    /// its host (or a second passes; the assertion is on `isOpen` then).
    private func waitShut(_ menu: GlassMenu, _ host: NSWindow) {
        let deadline = Date().addingTimeInterval(1.0)
        while menu.isOpen && Date() < deadline {
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
        }
        let deadline2 = Date().addingTimeInterval(1.0)
        while !(host.childWindows?.isEmpty ?? true) && Date() < deadline2 {
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
        }
    }

    /// Spins the run loop until `condition` holds or a second passes.
    private func spinUntil(_ condition: () -> Bool) -> Bool {
        let deadline = Date().addingTimeInterval(1.0)
        while !condition() && Date() < deadline {
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
        }
        return condition()
    }
}

/// A synthetic key event for the drum's arrow keys.
@MainActor
private func syntheticKey(keyCode: UInt16) -> NSEvent {
    NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
        windowNumber: 0, context: nil, characters: "", charactersIgnoringModifiers: "",
        isARepeat: false, keyCode: keyCode
    )!
}

/// Temporary-folder helper (the tests render PNGs for the visual checks).
@MainActor
enum FolderVault {
    static var tempDir: URL {
        URL(fileURLWithPath: "/tmp/opencode", isDirectory: true)
    }

    static func ensureTempDir() {
        try? FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
    }
}
