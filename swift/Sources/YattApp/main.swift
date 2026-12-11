import AppKit
import YattFFIBindings
import YattUI

// `--snapshot [path.png]` renders the board window shell offscreen and exits
// (default: `snapshots/board.png`). Used for design comparison when
// screen-recording permission is unavailable.
if CommandLine.arguments.contains("--snapshot") {
    // Default: <repo>/snapshots/board.png, resolved from this file's path
    // (swift/Sources/YattApp/main.swift → repo root is four levels up).
    let repoRoot = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent() // YattApp
        .deletingLastPathComponent() // Sources
        .deletingLastPathComponent() // swift
        .deletingLastPathComponent() // repo root
    var path = repoRoot.appendingPathComponent("snapshots/board.png").path
    if let index = CommandLine.arguments.firstIndex(of: "--snapshot"),
       CommandLine.arguments.indices.contains(index + 1),
       !CommandLine.arguments[index + 1].hasPrefix("-") {
        path = CommandLine.arguments[index + 1]
    }
    try? FileManager.default.createDirectory(
        atPath: (path as NSString).deletingLastPathComponent,
        withIntermediateDirectories: true
    )

    let application = NSApplication.shared
    application.setActivationPolicy(.prohibited)
    // Snapshot theme: `--appearance light|dark` (default dark — the mock
    // baseline). Light colors come from the system, part 3.
    let appearanceName: NSAppearance.Name
    if let index = CommandLine.arguments.firstIndex(of: "--appearance"),
       CommandLine.arguments.indices.contains(index + 1),
       CommandLine.arguments[index + 1] == "light" {
        appearanceName = .aqua
    } else {
        appearanceName = .darkAqua
    }
    application.appearance = NSAppearance(named: appearanceName)

    // A throwaway core seeded through the real commands, so the snapshot
    // exercises the same snapshot -> text path as the app.
    let temp = FileManager.default.temporaryDirectory
        .appendingPathComponent("YattSnapshot-\(UUID().uuidString)", isDirectory: true)
    try? FileManager.default.createDirectory(at: temp, withIntermediateDirectories: true)
    let listener = CoreListenerBridge()
    let core = try! Core.open(dataDir: temp.path, listener: listener)
    #if DEBUG
    SnapshotBoard.seed(core: core)
    #endif
    let store = BoardStore(core: core)

    // Render the real shell (split view, inspector overlay, safe areas), not
    // a detached board: the snapshot must show what the window shows.
    let scene = MainWindowFactory.make(
        store: store,
        paneWidth: Layout.paneWidth,
        collapsed: false,
        autosave: false
    )
    // Match the Sketch window's inner size (3012×1890 image minus its 32.5 pt
    // border): four 300 pt columns plus the 400 pt inspector, i.e. the width
    // at which the board can be compared with the mock pixel for pixel. The
    // app's own default stays 1280 × 800.
    scene.window.setContentSize(NSSize(width: 1440, height: 879))
    scene.window.orderBack(nil)
    scene.window.contentView?.layoutSubtreeIfNeeded()
    RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.5))

    guard let content = scene.window.contentView,
          let rep = content.bitmapImageRepForCachingDisplay(in: content.bounds) else {
        FileHandle.standardError.write("snapshot: no bitmap rep\n".data(using: .utf8)!)
        exit(1)
    }
    content.cacheDisplay(in: content.bounds, to: rep)
    if let png = rep.representation(using: .png, properties: [:]) {
        try? png.write(to: URL(fileURLWithPath: path))
        print("wrote \(path)")
    }
    exit(0)
}

let application = NSApplication.shared
let delegate = AppDelegate()
application.delegate = delegate
application.setActivationPolicy(.regular)
application.activate(ignoringOtherApps: true)
application.run()
