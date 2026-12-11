# Yatt

Native macOS task board: Swift/AppKit draws the whole UI, Rust (`yatt-core`)
owns the data. See `AGENTS.md` for the product rules and `docs/technical-spec.md`
for design decisions.

## Requirements

- macOS 26 SDK and full Xcode (CommandLineTools has no `XCTest`).
- Rust toolchain with the `aarch64-apple-darwin` target.
- `uniffi-bindgen` and `uniffi-bindgen-swift` (installed with the Rust crates).

## Build and test

### Rust core and FFI

```sh
cargo build
cargo test
cargo clippy -p yatt-core -p yatt-ffi --all-targets
```

### Swift package

`swift build` and `swift test` must use Xcode's toolchain, because
`swift test` needs `XCTest`:

```sh
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer swift build --package-path swift
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer swift test --package-path swift
```

### Building the .app bundle (release)

Packages the release binary into a real bundle (Info.plist, bundle id
`com.viktor.zadachnik`, ad-hoc signature) — required for the menu-bar
notifications (UNUserNotificationCenter). Release build: dead-strip at
link time, local symbols stripped afterwards. Sizes are printed at the end.

```sh
scripts/make_app.sh          # -> dist/Yatt.app
open dist/Yatt.app
```

### Regenerating the Swift FFI bindings

After changing the Rust FFI surface, rebuild the static library and regenerate
the bindings:

```sh
cargo build -p yatt-ffi --release --target aarch64-apple-darwin
uniffi-bindgen generate \
  --library target/aarch64-apple-darwin/release/libyatt_ffi.dylib \
  --language swift --out-dir /tmp/yatt-bindings
cp /tmp/yatt-bindings/yatt_ffi.swift swift/Sources/YattFFIBindings/yatt_ffi.swift
cp /tmp/yatt-bindings/yatt_ffiFFI.h swift/Sources/YattFFIBindings/yatt_ffiFFI.h
cp /tmp/yatt-bindings/yatt_ffiFFI.modulemap swift/Sources/YattFFIBindings/yatt_ffiFFI.modulemap
cp /tmp/yatt-bindings/yatt_ffiFFI.h swift/YattFFI.xcframework/macos-arm64/Headers/yatt_ffiFFI.h
cp /tmp/yatt-bindings/yatt_ffiFFI.modulemap swift/YattFFI.xcframework/macos-arm64/Headers/yatt_ffiFFI.modulemap
cp target/aarch64-apple-darwin/release/libyatt_ffi.a swift/YattFFI.xcframework/macos-arm64/libyatt_ffi.a
```

## Snapshots

```sh
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer swift build --package-path swift
swift/.build/debug/Yatt --snapshot snapshots/board.png
```
