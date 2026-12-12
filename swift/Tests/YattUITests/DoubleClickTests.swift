import AppKit
import XCTest

@testable import YattApp
@testable import YattUI

/// Phase 4d (owner 2026-12-12): a double click on task text is the native
/// word selection — the inspector does not open, the column does not
/// rebuild and the scroll does not move. ⌘-click still opens the inspector.
///
/// A real `mouseDown` cannot run here: `NSTextView` starts a tracking loop
/// that waits for a real event stream, so the tap decision is tested via
/// `inspectorTapOpens(on:hitTask:)` and the scroll behavior via the
/// selection a double click produces. The full double-click path is a
/// manual check (listed in the report).
@MainActor
final class DoubleClickTests: XCTestCase {
    private var window: NSWindow?
    private var scrollView: NSScrollView?
    private var view: ColumnTextView?
    private var tapped = false

    override func setUp() {
        SharedBoardFixture.clearBoard()
        for index in 0..<40 {
            SharedBoardFixture.create("Task number \(index)")
        }
        let view = ColumnTextView(column: .backlog, store: SharedBoardFixture.store)
        self.view = view
        let scrollView = NSScrollView(frame: NSRect(x: 0, y: 0, width: 320, height: 400))
        scrollView.hasVerticalScroller = true
        scrollView.documentView = view
        self.scrollView = scrollView
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 320, height: 800),
            styleMask: [.borderless], backing: .buffered, defer: false
        )
        window.contentView?.addSubview(scrollView)
        self.window = window
        view.onTaskTap = { [weak self] _ in self?.tapped = true }
        view.layout()
        scrollView.layoutSubtreeIfNeeded()
        view.apply(rows: SharedBoardFixture.store.snapshot(.backlog))
    }

    override func tearDown() {
        SharedBoardFixture.clearBoard()
        view = nil
        scrollView = nil
        window = nil
        tapped = false
    }

    private func event(clickCount: Int, modifiers: NSEvent.ModifierFlags = []) throws -> NSEvent {
        try XCTUnwrap(NSEvent.mouseEvent(
            with: .leftMouseDown,
            location: .zero,
            modifierFlags: modifiers,
            timestamp: 0,
            windowNumber: try XCTUnwrap(window).windowNumber,
            context: nil,
            eventNumber: 0,
            clickCount: clickCount,
            pressure: 1
        ))
    }

    private func scrolledOntoARow() throws -> (view: ColumnTextView, origin: NSPoint) {
        let view = try XCTUnwrap(view)
        let clip = try XCTUnwrap(scrollView?.contentView)
        // Deep into the long column so any scroll change would be visible.
        clip.bounds.origin = NSPoint(x: 0, y: 300)
        view.window?.makeFirstResponder(view)
        return (view, clip.bounds.origin)
    }

    // MARK: - Tap decision

    func test_double_click_does_not_open_the_inspector() throws {
        let view = try XCTUnwrap(view)
        XCTAssertFalse(
            view.inspectorTapOpens(on: try event(clickCount: 2), hitTask: true),
            "a double click is the native word selection, not an inspector tap"
        )
    }

    func test_single_click_does_not_open_the_inspector() throws {
        let view = try XCTUnwrap(view)
        XCTAssertFalse(
            view.inspectorTapOpens(on: try event(clickCount: 1), hitTask: true)
        )
    }

    func test_command_click_opens_the_inspector_on_a_task() throws {
        let view = try XCTUnwrap(view)
        XCTAssertTrue(
            view.inspectorTapOpens(
                on: try event(clickCount: 1, modifiers: [.command]),
                hitTask: true
            )
        )
    }

    func test_taps_outside_tasks_never_open_the_inspector() throws {
        let view = try XCTUnwrap(view)
        XCTAssertFalse(
            view.inspectorTapOpens(
                on: try event(clickCount: 1, modifiers: [.command]),
                hitTask: false
            ),
            "⌘-click on the placeholder line or below the rows does nothing"
        )
    }

    // MARK: - Scroll

    /// The selection a double click produces must not move the scroll
    /// (the click target is already visible; there is no inspector opening
    /// behind it, so no relayout).
    func test_word_selection_mid_column_does_not_scroll() throws {
        let (view, origin) = try scrolledOntoARow()
        let clip = try XCTUnwrap(scrollView?.contentView)

        // Mid-column word: the selection a double click would produce.
        let text = view.string as NSString
        let wordRange = NSRange(
            location: min(200, text.length - 2), length: 4
        )
        view.setSelectedRange(wordRange)

        XCTAssertFalse(tapped)
        XCTAssertEqual(clip.bounds.origin, origin)
        XCTAssertGreaterThan(view.selectedRange().length, 0)
    }
}
