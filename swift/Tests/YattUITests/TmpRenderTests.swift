import AppKit
import XCTest
@testable import YattApp

@MainActor
final class TmpRenderTests: XCTestCase {
    func test_render() throws {
        SharedBoardFixture.clearBoard()
        defer { SharedBoardFixture.clearBoard() }
        SharedBoardFixture.create("Задача с описанием", in: .inProgress)
        let store = SharedBoardFixture.store
        let root = store.snapshot(.inProgress)[0]
        try store.dispatch([.create(column: .inProgress, after: nil, parent: root.id, title: "подзадача")])
        try store.dispatch([.setPageText(id: root.id, text: "Обычный текст под подзадачами, который переносится на несколько строк, если он длинный.\n\nВторой абзац.\nИ ещё строка.\nПоследняя.")])
        let pane = DetailPaneView()
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 420, height: 520), styleMask: [.titled], backing: .buffered, defer: false)
        window.appearance = NSAppearance(named: .aqua)
        window.contentView = pane
        pane.show(taskId: root.taskId, column: .inProgress, store: store, images: [])
        for _ in 0..<3 { window.layoutIfNeeded(); RunLoop.main.run(until: Date().addingTimeInterval(0.1)) }
        print("DBG", pane.bodyEditor!.frame, pane.bodyEditor!.string.count)
        let rep = pane.bitmapImageRepForCachingDisplay(in: pane.bounds)!
        NSAppearance(named: .aqua)!.performAsCurrentDrawingAppearance { pane.cacheDisplay(in: pane.bounds, to: rep) }
        try rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: "/private/tmp/claude-501/s/165904939419/scratchpad/pane-text.png"))
    }
}
