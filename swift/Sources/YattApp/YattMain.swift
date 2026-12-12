import AppKit
import YattFFIBindings
import YattUI

@main
struct YattAppMain {
    /// App entry point. Former `main.swift` top-level code, wrapped in `@main`
    /// so the test target can `@testable import YattApp` (owner 2026-12-12:
    /// UI scenarios are covered by XCTest).
    static func main() throws {
    // No font smoothing anywhere in the app (owner 2026-12-12: «для всего
    // отключи»): it thickens stems and regular text reads as medium. Must be
    // registered before AppKit draws its first text.
    UserDefaults.standard.register(defaults: [
        "AppleFontSmoothing": 0,
        "CGFontRenderingFontSmoothingDisabled": true,
    ])
    // `--stress` (DEBUG): the 2д performance harness. `--stress --seed` seeds
    // 500 rows per column into a stable temporary directory; plain `--stress`
    // measures launch-to-first-frame on the persisted documents, then runs the
    // action benchmarks and prints `STRESS_METRIC {json}` lines.
    #if DEBUG
    if CommandLine.arguments.contains("--stress") {
        StressBenchmark.processStart = Date()
        let application = NSApplication.shared
        application.setActivationPolicy(.prohibited)
        application.appearance = NSAppearance(named: .darkAqua)

        if CommandLine.arguments.contains("--seed") {
            let listener = CoreListenerBridge()
            let core = try Core.open(
                dataDir: StressBenchmark.dataDirectory, listener: listener
            )
            try StressBenchmark.seedIfNeeded(core: core)
            exit(0)
        }

        let listener = CoreListenerBridge()
        let (core, store, launchMs, window) = try StressBenchmark.launchToFirstFrame(
            listener: listener
        )
        let launch = String(format: "%.2f", launchMs)
        print(
            "STRESS_METRIC {\"name\":\"launch_to_first_frame\",\"median_ms\":\(launch),\"max_ms\":\(launch)}"
        )
        try StressBenchmark.runActions(store: store, window: window)
        _ = core
        // `--hold [fraction]`: stay alive at a scrolled position for a live
        // window screenshot (screencapture -l).
        if let index = CommandLine.arguments.firstIndex(of: "--hold") {
            let fraction = index + 1 < CommandLine.arguments.count
                ? Double(CommandLine.arguments[index + 1]) ?? 0.3
                : 0.3
            StressBenchmark.hold(window: window, fraction: fraction)
        }
        exit(0)
    }
    #endif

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
    }
}
