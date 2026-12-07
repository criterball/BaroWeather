#!/bin/zsh
# Build BaroWeather for macOS: universal (Apple Silicon + Intel) .app, ad-hoc
# signed, packed as a .dmg into dist/macos/. Needs Rust with both macOS targets
# (rustup target add aarch64-apple-darwin x86_64-apple-darwin) and Xcode CLT.
set -euo pipefail
HERE="${0:A:h}"
ROOT="${HERE:h}"
cd "$HERE"
VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)

# Keep local folder names (user name, home path) out of the binary.
CARGO_DIR="${CARGO_HOME:-$HOME/.cargo}"
# rustc uses the LAST matching prefix, so the most specific comes last.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=/home --remap-path-prefix=$CARGO_DIR=/cargo --remap-path-prefix=$ROOT=/src"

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
DMG="$OUT/BaroWeather-$VERSION-macos-universal.dmg"
find "$OUT" -name "*-macos-universal.zip" -delete; rm -f "$DMG"
STAGE=$(mktemp -d)
ditto --norsrc --noextattr "$APP" "$STAGE/BaroWeather.app"
ln -s /Applications "$STAGE/Applications"
hdiutil create -quiet -volname "BaroWeather $VERSION" -srcfolder "$STAGE" \
  -fs HFS+ -format UDZO -imagekey zlib-level=9 -ov "$DMG"
rm -rf "$STAGE"
hdiutil verify -quiet "$DMG"
lipo -info "$APP/Contents/MacOS/BaroWeather"
ls -la "$DMG"
