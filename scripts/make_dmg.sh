#!/usr/bin/env bash
# Package dist/Toki.app (with every song from ./songs inside) into a drag-to-install DMG.
#
#   scripts/make_dmg.sh            # builds the universal app with songs, then the DMG
#   scripts/make_dmg.sh --skip-build   # reuse an existing dist/Toki.app
set -euo pipefail
cd "$(dirname "$0")/.."

if [ "${1:-}" != "--skip-build" ]; then
  scripts/bundle_macos.sh --with-songs
fi
[ -d dist/Toki.app ] || { echo "dist/Toki.app missing - run scripts/bundle_macos.sh --with-songs first"; exit 1; }

VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
STAGE=dist/dmg
DMG="dist/Toki-${VERSION}.dmg"
rm -rf "$STAGE" "$DMG"
mkdir -p "$STAGE"
cp -R dist/Toki.app "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "Toki" -srcfolder "$STAGE" -ov -fs HFS+ -format UDZO "$DMG" >/dev/null
rm -rf "$STAGE"
SONGS=$(find dist/Toki.app/Contents/Resources/songs -name song.json 2>/dev/null | wc -l | tr -d ' ')
echo "Built $DMG  ($(du -h "$DMG" | cut -f1), ${SONGS} songs inside)"
