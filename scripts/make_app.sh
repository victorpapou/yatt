#!/bin/sh
# Packs the release-built Yatt executable into a real .app bundle.
#
#   scripts/make_app.sh             # build dist/Yatt.app
#   scripts/make_app.sh --install   # and put it in /Applications, relaunched
#
# Result: dist/Yatt.app (arm64, release, ad-hoc signed). The bundle is
# required for UNUserNotificationCenter (menu-bar notifications, phase 4c)
# and for a stable bundle id.
set -e
cd "$(dirname "$0")/.."

APP_NAME="Yatt"
BUNDLE_ID="com.viktor.yatt"
VERSION="0.1.0"
APP="dist/${APP_NAME}.app"

echo "==> swift build -c release"
DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer \
  swift build --package-path swift -c release \
  -Xlinker -dead_strip

BIN="swift/.build/release/${APP_NAME}"

echo "==> assembling ${APP}"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key>
	<string>${APP_NAME}</string>
	<key>CFBundleDisplayName</key>
	<string>${APP_NAME}</string>
	<key>CFBundleIdentifier</key>
	<string>${BUNDLE_ID}</string>
	<key>CFBundleExecutable</key>
	<string>${APP_NAME}</string>
	<key>CFBundleIconFile</key>
	<string>Yatt</string>
	<key>CFBundleIconName</key>
	<string>Yatt</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>${VERSION}</string>
	<key>CFBundleVersion</key>
	<string>1</string>
	<key>LSMinimumSystemVersion</key>
	<string>26.0</string>
	<key>NSPrincipalClass</key>
	<string>NSApplication</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.productivity</string>
</dict>
</plist>
PLIST

cp assets/Yatt.icns assets/Assets.car "$APP/Contents/Resources/"

echo "==> stripping local symbols"
cp "$BIN" "$APP/Contents/MacOS/${APP_NAME}"
strip -x "$APP/Contents/MacOS/${APP_NAME}"

echo "==> ad-hoc signing"
codesign --force --sign - "$APP"

echo "==> sizes"
du -sh "$APP" | awk '{print "app:  " $1}'
ls -lh "$APP/Contents/MacOS/${APP_NAME}" | awk '{print "bin:  " $5}'

if [ "$1" = "--install" ]; then
  echo "==> installing /Applications/${APP_NAME}.app"
  pkill -x "$APP_NAME" || true
  sleep 1
  rm -rf "/Applications/${APP_NAME}.app"
  ditto "$APP" "/Applications/${APP_NAME}.app"
  open "/Applications/${APP_NAME}.app"
fi
