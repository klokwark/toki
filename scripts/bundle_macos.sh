#!/usr/bin/env bash
# Build dist/Toki.app — a universal (Apple Silicon + Intel) macOS app bundle.
#
#   scripts/bundle_macos.sh                # universal build, no songs inside
#   scripts/bundle_macos.sh --with-songs   # also copy ./songs into the app (private builds only!)
#   scripts/bundle_macos.sh --native       # only build for this Mac's architecture (faster)
set -euo pipefail
cd "$(dirname "$0")/.."

WITH_SONGS=0
NATIVE=0
for a in "$@"; do
  case "$a" in
    --with-songs) WITH_SONGS=1 ;;
    --native) NATIVE=1 ;;
  esac
done

VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
APP=dist/Toki.app
rm -rf "$APP" dist/toki
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

if [ "$NATIVE" = 1 ]; then
  cargo build --profile dist ${TOKI_FEATURES:+--features "$TOKI_FEATURES"}
  cp target/dist/toki dist/toki
else
  rustup target add x86_64-apple-darwin aarch64-apple-darwin >/dev/null
  for t in x86_64-apple-darwin aarch64-apple-darwin; do
    MACOSX_DEPLOYMENT_TARGET=10.15 cargo build --profile dist --target "$t" ${TOKI_FEATURES:+--features "$TOKI_FEATURES"}
  done
  lipo -create -output dist/toki \
    target/x86_64-apple-darwin/dist/toki \
    target/aarch64-apple-darwin/dist/toki
fi
cp dist/toki "$APP/Contents/MacOS/toki"

# Icon (.icns) from the 1024px master.
ICONSET=dist/Toki.iconset
rm -rf "$ICONSET" && mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/icon/toki-1024.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) assets/icon/toki-1024.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/Toki.icns"
rm -rf "$ICONSET"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Toki</string>
  <key>CFBundleDisplayName</key><string>Toki</string>
  <key>CFBundleIdentifier</key><string>com.klokwark.toki</string>
  <key>CFBundleExecutable</key><string>toki</string>
  <key>CFBundleIconFile</key><string>Toki</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>10.15</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.music-games</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSHumanReadableCopyright</key><string>© 2026 Liliya · klokwark.com</string>
</dict>
</plist>
PLIST

if [ "$WITH_SONGS" = 1 ] && [ -d songs ]; then
  echo "Copying songs into the bundle (private build — NCS music is not redistributable without a licence)."
  mkdir -p "$APP/Contents/Resources/songs"
  rsync -a --exclude '.DS_Store' --exclude '.*' songs/ "$APP/Contents/Resources/songs/"
fi

# Ad-hoc signature so Gatekeeper lets it run locally.
codesign --force --deep -s - "$APP" >/dev/null
echo "Built $APP  ($(lipo -archs "$APP/Contents/MacOS/toki"))"
