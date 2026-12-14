#!/bin/zsh
# Macodo.app を組み立てる（デーモン macodod を Contents/MacOS に同梱）。
#
#   scripts/build-app.sh [出力先]     既定: build/
#
# 署名は scripts/sign-dev.sh と同じ規則（自己署名の証明書 "Macodo Local Signing" があればそれ、無ければ ad-hoc）。
# 注意: launchd から起動するデーモンは ~/Desktop などの保護フォルダの外に置く必要がある
#       （docs/PLATFORM-NOTES.md）。常用するときは /Applications にコピーする。
set -euo pipefail

ROOT=${0:A:h:h}
OUT=${1:-$ROOT/build}
APP=$OUT/Macodo.app
VERSION=$(grep -m1 '^version' "$ROOT/Cargo.toml" | sed 's/.*"\(.*\)"/\1/')
IDENTITY=${MACODO_SIGN_IDENTITY:-"Macodo Local Signing"}

echo "==> macodod (cargo)"
cargo build --release -p macodod --manifest-path "$ROOT/Cargo.toml"
echo "==> Macodo (swift)"
swift build -c release --package-path "$ROOT/app"
BIN_DIR=$(swift build -c release --package-path "$ROOT/app" --show-bin-path)

mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp -f "$BIN_DIR/Macodo" "$APP/Contents/MacOS/Macodo"
cp -f "$ROOT/target/release/macodod" "$APP/Contents/MacOS/macodod"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>app.macodo.Macodo</string>
  <key>CFBundleName</key><string>Macodo</string>
  <key>CFBundleDisplayName</key><string>Macodo</string>
  <key>CFBundleExecutable</key><string>Macodo</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

echo "==> sign"
if security find-identity -p codesigning 2>/dev/null | grep -q "\"$IDENTITY\""; then
  SIGN=(--sign "$IDENTITY" --options runtime)
else
  echo "   証明書 \"$IDENTITY\" が無いので ad-hoc で署名します" >&2
  SIGN=(--sign -)
fi
# 内側から順に署名する（--deep は使わない）
codesign --force "${SIGN[@]}" --identifier app.macodo.agent "$APP/Contents/MacOS/macodod"
codesign --force "${SIGN[@]}" --identifier app.macodo.Macodo "$APP"
codesign --verify --strict "$APP" && echo "==> $APP"
