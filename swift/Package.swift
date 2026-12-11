// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "Yatt",
    platforms: [
        // Liquid Glass (`NSGlassEffectView`) and the current AppKit appearance.
        .macOS("26.0"),
    ],
    products: [
        .executable(name: "Yatt", targets: ["YattApp"]),
    ],
    targets: [
        // Rust core via UniFFI: static library + generated C header.
        .binaryTarget(
            name: "YattFFI",
            path: "YattFFI.xcframework"
        ),
        // Generated UniFFI Swift bindings (`uniffi-bindgen ... --language swift`).
        .target(
            name: "YattFFIBindings",
            dependencies: ["YattFFI"],
            path: "Sources/YattFFIBindings"
        ),
        .target(
            name: "YattUI",
            dependencies: ["YattFFIBindings"],
            resources: [
                .process("Resources"),
            ]
        ),
        .testTarget(
            name: "YattUITests",
            dependencies: ["YattUI", "YattApp", "YattFFIBindings"],
            // The Rust static library needs the same frameworks as the app.
            linkerSettings: [
                .linkedFramework("AppKit"),
                .linkedFramework("ApplicationServices"),
                .linkedFramework("Carbon"),
                .linkedFramework("CoreFoundation"),
                .linkedFramework("CoreVideo"),
                .linkedFramework("UserNotifications"),
            ]
        ),
        .executableTarget(
            name: "YattApp",
            dependencies: ["YattUI", "YattFFIBindings"],
            // Frameworks the Rust static library needs (gpui-pre-macos
            // `#[link]` attributes do not travel inside the .a).
            linkerSettings: [
                .linkedFramework("AppKit"),
                .linkedFramework("ApplicationServices"),
                .linkedFramework("Carbon"),
                .linkedFramework("CoreFoundation"),
                .linkedFramework("CoreVideo"),
                .linkedFramework("UserNotifications"),
            ]
        ),
    ]
)
