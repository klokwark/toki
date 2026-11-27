#!/bin/bash
# Toki Installer for macOS: asks tokigame.com for the latest Toki, downloads the DMG, checks
# its SHA-256, installs Toki.app into /Applications (or ~/Applications) and offers to open it.
#
# This is the program inside "Toki Installer.app" (built by installer/macos/build_app.sh).
# It also works on its own:  bash install-toki.sh   (TOKI_CHANNEL=beta for the beta channel)
#
# The game is downloaded by curl, so it isn't marked as "downloaded from the internet":
# only this small installer gets the Gatekeeper prompt, Toki.app itself opens straight away.
# Written for the bash 3.2 that ships with macOS; dialogs via osascript (no extra permissions).
set -u

SERVER="https://tokigame.com"
BUNDLE_ID="com.klokwark.toki"
TITLE="Toki Installer"
HERE="$(cd "$(dirname "$0")" && pwd)"
ICON="$HERE/../Resources/AppIcon.icns"
[ -f "$ICON" ] || ICON=""

TMP="$(mktemp -d -t toki-installer)"
MNT=""
# shellcheck disable=SC2317  # called by the EXIT trap
cleanup() {
  [ -n "$MNT" ] && hdiutil detach "$MNT" -quiet -force >/dev/null 2>&1
  rm -rf "$TMP"
}
trap cleanup EXIT

# dialog <message> <buttons, comma separated> <default button>  -> prints the clicked button
# (prints nothing when the person closes it with Cancel / Escape).
dialog() {
  osascript - "$1" "$2" "$3" "$ICON" "$TITLE" <<'AS' 2>/dev/null
on run argv
  set msg to item 1 of argv
  set AppleScript's text item delimiters to ","
  set btns to text items of (item 2 of argv)
  set AppleScript's text item delimiters to ""
  set def to item 3 of argv
  set iconPath to item 4 of argv
  activate
  if iconPath is "" then
    set r to display dialog msg buttons btns default button def with title (item 5 of argv) with icon note
  else
    set r to display dialog msg buttons btns default button def with title (item 5 of argv) with icon (POSIX file iconPath)
  end if
  return button returned of r
end run
AS
}

fail() {
  dialog "$1" "OK" "OK" >/dev/null
  exit 1
}

# ---------------------------------------------------------------- what's the latest Toki?

API="$SERVER/api/game/updates?platform=macos&current=0.0.0"
[ "${TOKI_CHANNEL:-}" = beta ] && API="$API&channel=beta"
if ! curl -fsSL --max-time 30 -o "$TMP/latest.json" "$API"; then
  fail "Toki Installer couldn't reach tokigame.com to get the latest version.

Check your internet connection and try again."
fi

# JSON -> four lines (version, url, size, sha256) with JavaScript for Automation (no Python on
# new Macs).
INFO="$(osascript -l JavaScript - "$TMP/latest.json" <<'JS' 2>/dev/null
function run(argv) {
  ObjC.import('Foundation');
  var text = $.NSString.stringWithContentsOfFileEncodingError(argv[0], $.NSUTF8StringEncoding, null).js;
  var d = JSON.parse(text);
  return [d.latest.version, d.download.url, String(d.download.size), d.download.sha256].join('\n');
}
JS
)"
VERSION="$(printf '%s\n' "$INFO" | sed -n 1p)"
URL_PATH="$(printf '%s\n' "$INFO" | sed -n 2p)"
SIZE="$(printf '%s\n' "$INFO" | sed -n 3p)"
SHA="$(printf '%s\n' "$INFO" | sed -n 4p | tr 'A-F' 'a-f')"
# Only ever download from tokigame.com itself.
case "$URL_PATH" in
  //*|"") fail "tokigame.com sent an answer Toki Installer doesn't understand. Try again later." ;;
  /*) URL="$SERVER$URL_PATH" ;;
  *) fail "tokigame.com sent an answer Toki Installer doesn't understand. Try again later." ;;
esac
if [ -z "$VERSION" ] || [ "${#SHA}" -ne 64 ]; then
  fail "tokigame.com sent an answer Toki Installer doesn't understand. Try again later."
fi
MB=$(( ${SIZE:-0} / 1048576 ))

# ---------------------------------------------------------------- where to

DEST="/Applications"
if [ ! -w "$DEST" ]; then
  DEST="$HOME/Applications"
  mkdir -p "$DEST" || fail "Toki can't be installed: neither /Applications nor ~/Applications is writable."
fi

WHAT="install"
[ -d "$DEST/Toki.app" ] && WHAT="update"
ANSWER="$(dialog "Toki $VERSION — a one-paddle rhythm game.

This downloads Toki from tokigame.com ($MB MB) and will $WHAT it in $DEST." "Cancel,Install" "Install")"
[ "$ANSWER" = "Install" ] || exit 0

# ---------------------------------------------------------------- download (with a Cancel dialog)

DMG="$TMP/Toki.dmg"
curl -fL --retry 3 --silent --show-error -o "$DMG" "$URL" 2>"$TMP/curl.err" &
CURL_PID=$!
dialog "Downloading Toki $VERSION ($MB MB)…

This window closes by itself when the download is done." "Cancel" "Cancel" >/dev/null &
DLG_PID=$!
CANCELLED=0
while kill -0 "$CURL_PID" 2>/dev/null; do
  if ! kill -0 "$DLG_PID" 2>/dev/null; then
    CANCELLED=1
    kill "$CURL_PID" 2>/dev/null
    break
  fi
  sleep 0.5
done
wait "$CURL_PID"; CURL_RC=$?
kill "$DLG_PID" 2>/dev/null
wait "$DLG_PID" 2>/dev/null
[ "$CANCELLED" = 1 ] && exit 0
if [ "$CURL_RC" -ne 0 ]; then
  fail "Toki couldn't be downloaded ($(tail -n 1 "$TMP/curl.err")).

Check your internet connection and try again."
fi
GOT="$(shasum -a 256 "$DMG" | awk '{print $1}')"
if [ "$GOT" != "$SHA" ]; then
  fail "The download was damaged (checksum mismatch), so nothing was installed. Please try again."
fi

# ---------------------------------------------------------------- install

MNT="$TMP/mnt"
mkdir -p "$MNT"
hdiutil attach "$DMG" -nobrowse -readonly -noautoopen -quiet -mountpoint "$MNT" \
  || { MNT=""; fail "Toki couldn't be installed: the downloaded disk image didn't open."; }
[ -d "$MNT/Toki.app" ] || fail "Toki couldn't be installed: Toki.app isn't in the download."

# Quit a running Toki first (asking only if it's running, so this never starts it).
if [ "$(osascript -e "application id \"$BUNDLE_ID\" is running" 2>/dev/null)" = "true" ]; then
  osascript -e "tell application id \"$BUNDLE_ID\" to quit" >/dev/null 2>&1
  sleep 2
fi

rm -rf "$DEST/.Toki.app.new"
ditto "$MNT/Toki.app" "$DEST/.Toki.app.new" || fail "Toki couldn't be copied to $DEST."
if ! { rm -rf "$DEST/Toki.app" && mv "$DEST/.Toki.app.new" "$DEST/Toki.app"; }; then
  fail "Toki couldn't be installed in $DEST."
fi
xattr -dr com.apple.quarantine "$DEST/Toki.app" 2>/dev/null
hdiutil detach "$MNT" -quiet -force >/dev/null 2>&1
MNT=""

ANSWER="$(dialog "Toki $VERSION is installed in $DEST. Catch the beat!" "Done,Open Toki" "Open Toki")"
[ "$ANSWER" = "Open Toki" ] && open "$DEST/Toki.app"
exit 0
