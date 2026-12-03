#!/usr/bin/env bash
# Builds "Euphonia Installer.app" (a few hundred KB) and zips it:
#   installer/macos/build_app.sh   -> dist/packages/EuphoniaInstaller-macOS.zip
#
# Runs on Linux or macOS (needs python3 and ImageMagick's `convert` or macOS's `sips` for the
# icon). The app is just installer/macos/install-euphonia.sh in an .app bundle, so it runs on Intel
# and Apple Silicon alike and needs no compiling. Not signed: the first open needs
# right-click -> Open (or System Settings -> Privacy & Security -> Open Anyway); Euphonia.app,
# which the installer downloads itself, opens without that.
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$REPO/dist/packages"
WORK="$OUT/macos-installer"
APP="$WORK/Euphonia Installer.app"

rm -rf "$WORK" && mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
install -m 755 "$REPO/installer/macos/install-euphonia.sh" "$APP/Contents/MacOS/euphonia-installer"

# AppIcon.icns from the 1024 px master (PNG-based icns entries, readable by macOS 10.7+).
ICONS="$WORK/icons"; mkdir -p "$ICONS"
for s in 128 256 512 1024; do
  if command -v sips >/dev/null 2>&1; then
    sips -z $s $s "$REPO/assets/icon/euphonia-macos.png" --out "$ICONS/$s.png" >/dev/null
  else
    convert "$REPO/assets/icon/euphonia-macos.png" -resize ${s}x${s} "$ICONS/$s.png"
  fi
done
python3 - "$ICONS" "$APP/Contents/Resources/AppIcon.icns" <<'PY'
import struct, sys
src, out = sys.argv[1], sys.argv[2]
# icns types: ic07 128, ic08 256, ic09 512, ic10 1024 (512@2x)
entries = b"".join(t + struct.pack(">I", 8 + len(d)) + d
                   for t, d in ((t, open(f"{src}/{s}.png", "rb").read())
                                for t, s in ((b"ic07", 128), (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024))))
open(out, "wb").write(b"icns" + struct.pack(">I", 8 + len(entries)) + entries)
PY
rm -rf "$ICONS"

cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Euphonia Installer</string>
  <key>CFBundleDisplayName</key><string>Euphonia Installer</string>
  <key>CFBundleIdentifier</key><string>com.klokwark.euphonia.installer</string>
  <key>CFBundleExecutable</key><string>euphonia-installer</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>10.15</string>
  <!-- No Dock icon or menu bar: the installer is only its dialogs. -->
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSHumanReadableCopyright</key><string>Unpaid Intern Games · tokigame.com</string>
</dict>
</plist>
PLIST
printf 'APPL????' > "$APP/Contents/PkgInfo"

mkdir -p "$OUT"
rm -f "$OUT/EuphoniaInstaller-macOS.zip"
# -y keeps symlinks, zip keeps the executable bit (Archive Utility restores it).
(cd "$WORK" && zip -q -r -y -9 "$OUT/EuphoniaInstaller-macOS.zip" "Euphonia Installer.app")
rm -rf "$WORK"
ls -l "$OUT/EuphoniaInstaller-macOS.zip"
