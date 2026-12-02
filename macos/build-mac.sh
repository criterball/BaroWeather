#!/bin/zsh
# Build BaroWeather for macOS: universal (Apple Silicon + Intel) .app, ad-hoc
# signed, zipped into dist/macos/. Needs Rust with both macOS targets
# (rustup target add aarch64-apple-darwin x86_64-apple-darwin) and Xcode CLT.
set -euo pipefail
HERE="${0:A:h}"
ROOT="${HERE:h}"
cd "$HERE"
VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)

cargo test --quiet
(cd "$ROOT/core" && cargo test --quiet)   # the shared core must still pass
for t in aarch64-apple-darwin x86_64-apple-darwin; do
  MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --release --target $t
done

OUT="$ROOT/dist/macos"
APP="$OUT/BaroWeather.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create -output "$APP/Contents/MacOS/BaroWeather" \
  target/aarch64-apple-darwin/release/baroweather-mac target/x86_64-apple-darwin/release/baroweather-mac
cp assets/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>BaroWeather</string>
  <key>CFBundleDisplayName</key><string>BaroWeather</string>
  <key>CFBundleIdentifier</key><string>io.github.criterball.baroweather</string>
  <key>CFBundleExecutable</key><string>BaroWeather</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.weather</string>
</dict></plist>
PLIST
codesign --force --deep --sign - "$APP"
codesign --verify --strict "$APP"
ZIP="$OUT/BaroWeather-$VERSION-macos-universal.zip"
rm -f "$ZIP"
ditto -c -k --norsrc --noextattr --keepParent "$APP" "$ZIP"
lipo -info "$APP/Contents/MacOS/BaroWeather"
ls -la "$ZIP"
