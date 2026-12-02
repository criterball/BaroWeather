#!/bin/zsh
# Regenerate docs/screenshots/macos-dashboard.png with the default sample
# location (London) in a throwaway data folder. The app captures its own window
# (no screen-recording permission needed) and writes a PNG without metadata.
set -euo pipefail
HERE="${0:A:h}"
cd "$HERE"
cargo build --release --quiet
DATA=$(mktemp -d)
OUT="${HERE:h}/docs/screenshots/macos-dashboard.png"
rm -f "$OUT"
BAROWEATHER_DATA="$DATA" BAROWEATHER_SCREENSHOT="$OUT" ./target/release/baroweather-mac &
PID=$!
for i in {1..80}; do [[ -f "$OUT" ]] && break; sleep 0.5; done
sleep 1; kill $PID 2>/dev/null || true
rm -rf "$DATA"
echo "Updated $OUT"
