#!/bin/sh
# Builds the Rust core and puts the static library where the Swift package
# links it. Run once after cloning and after any change under crates/.
# The Swift bindings (swift/Sources/YattFFIBindings) are committed; after a
# change to the FFI surface, regenerate them with uniffi-bindgen as well.
set -e
cd "$(dirname "$0")/.."
cargo build -p yatt-ffi --release --target aarch64-apple-darwin
cp target/aarch64-apple-darwin/release/libyatt_ffi.a swift/YattFFI.xcframework/macos-arm64/
