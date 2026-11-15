#!/usr/bin/env bash
# Sign + notarize dist/Toki.app (built by scripts/bundle_macos.sh), then package
#   dist/release/Toki-macOS.zip   (for the in-game updater)
#   dist/release/Toki-macOS.dmg   (drag-to-install, for first installs)
#
# Secrets (environment), see RELEASING.md:
#   APPLE_CERT_P12_BASE64, APPLE_CERT_PASSWORD, APPLE_TEAM_ID            -> Developer ID signing
#   APPLE_API_KEY_ID, APPLE_API_ISSUER_ID, APPLE_API_KEY_P8_BASE64       -> notarization
# Without them the app is only ad-hoc signed and dist/release/macos-signed.txt says 0.
set -euo pipefail
cd "$(dirname "$0")/.."

APP=dist/Toki.app
OUT=dist/release
TMP=${RUNNER_TEMP:-$(mktemp -d)}
mkdir -p "$OUT"
[ -d "$APP" ] || { echo "dist/Toki.app missing - run scripts/bundle_macos.sh first"; exit 1; }

SIGNED=0
IDENTITY=""
NOTARY=()
KC="$TMP/toki-signing.keychain-db"

cleanup() {
  security delete-keychain "$KC" >/dev/null 2>&1 || true
  rm -f "$TMP/cert.p12" "$TMP/AuthKey.p8"
}
trap cleanup EXIT

notarize() { # file
  local out id status
  out=$(xcrun notarytool submit "$1" "${NOTARY[@]}" --wait --timeout 45m --output-format json)
  echo "$out"
  id=$(echo "$out" | /usr/bin/python3 -c 'import sys,json; print(json.load(sys.stdin).get("id",""))')
  status=$(echo "$out" | /usr/bin/python3 -c 'import sys,json; print(json.load(sys.stdin).get("status",""))')
  if [ "$status" != "Accepted" ]; then
    echo "::error::Notarization of $1 ended with status '$status'"
    [ -n "$id" ] && xcrun notarytool log "$id" "${NOTARY[@]}" || true
    exit 1
  fi
}

if [ -n "${APPLE_CERT_P12_BASE64:-}" ] && [ -n "${APPLE_CERT_PASSWORD:-}" ]; then
  KCPW=$(uuidgen)
  security create-keychain -p "$KCPW" "$KC"
  security set-keychain-settings -lut 21600 "$KC"
  security unlock-keychain -p "$KCPW" "$KC"
  echo "$APPLE_CERT_P12_BASE64" | base64 --decode > "$TMP/cert.p12"
  security import "$TMP/cert.p12" -P "$APPLE_CERT_PASSWORD" -A -t cert -f pkcs12 -k "$KC" >/dev/null
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$KCPW" "$KC" >/dev/null
  # shellcheck disable=SC2046
  security list-keychains -d user -s "$KC" $(security list-keychains -d user | tr -d '"')
  IDENTITY=$(security find-identity -v -p codesigning "$KC" | grep "Developer ID Application" | grep "${APPLE_TEAM_ID:-}" | head -1 | sed -E 's/.*"(.*)".*/\1/')
  if [ -z "$IDENTITY" ]; then
    echo "::error::APPLE_CERT_P12_BASE64 holds no 'Developer ID Application' certificate${APPLE_TEAM_ID:+ for team $APPLE_TEAM_ID}"
    exit 1
  fi
  echo "Signing with: $IDENTITY"
  # Hardened runtime, no extra entitlements: the game only plays audio, draws with OpenGL
  # and talks HTTPS - none of that needs one outside the App Sandbox.
  codesign --force --options runtime --timestamp --sign "$IDENTITY" "$APP/Contents/MacOS/toki"
  codesign --force --options runtime --timestamp --sign "$IDENTITY" "$APP"
  codesign --verify --deep --strict --verbose=2 "$APP"

  if [ -n "${APPLE_API_KEY_P8_BASE64:-}" ] && [ -n "${APPLE_API_KEY_ID:-}" ] && [ -n "${APPLE_API_ISSUER_ID:-}" ]; then
    echo "$APPLE_API_KEY_P8_BASE64" | base64 --decode > "$TMP/AuthKey.p8"
    NOTARY=(--key "$TMP/AuthKey.p8" --key-id "$APPLE_API_KEY_ID" --issuer "$APPLE_API_ISSUER_ID")
    ditto -c -k --keepParent "$APP" "$TMP/notarize.zip"
    notarize "$TMP/notarize.zip"
    xcrun stapler staple "$APP"
    xcrun stapler validate "$APP"
    SIGNED=1
  else
    echo "::warning::APPLE_API_KEY_* secrets missing - the app is signed but NOT notarized (Gatekeeper will still warn)"
  fi
else
  echo "::warning::No Apple signing certificate (APPLE_CERT_P12_BASE64) - building an ad-hoc signed, UNSIGNED app"
  codesign --force --deep -s - "$APP"
fi

rm -f "$OUT/Toki-macOS.zip" "$OUT/Toki-macOS.dmg"
ditto -c -k --keepParent "$APP" "$OUT/Toki-macOS.zip"

STAGE="$TMP/dmg"
rm -rf "$STAGE" && mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname "Toki" -srcfolder "$STAGE" -ov -fs HFS+ -format UDZO "$OUT/Toki-macOS.dmg" >/dev/null
rm -rf "$STAGE"
if [ "$SIGNED" = 1 ]; then
  codesign --force --timestamp --sign "$IDENTITY" "$OUT/Toki-macOS.dmg"
  notarize "$OUT/Toki-macOS.dmg"
  xcrun stapler staple "$OUT/Toki-macOS.dmg"
fi
echo "$SIGNED" > "$OUT/macos-signed.txt"
ls -l "$OUT"
