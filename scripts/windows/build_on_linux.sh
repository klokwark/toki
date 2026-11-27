#!/usr/bin/env bash
# Builds the Windows game + installer on Linux: no Windows PC, no CI minutes.
#
#   scripts/windows/build_on_linux.sh            -> dist/packages/Toki-Setup-<version>.exe
#                                                   + Toki-<version>-windows-portable.zip
#   scripts/windows/build_on_linux.sh --web      -> dist/packages/Toki-Web-Setup.exe (~4 MB; downloads
#                                                   the latest release from tokigame.com on install,
#                                                   so it never needs rebuilding for a new version)
#
# How: `cargo xwin` cross-compiles a real MSVC Toki.exe (Microsoft's CRT + SDK are downloaded
# by cargo-xwin on first use), and Inno Setup's compiler runs under Wine. Unsigned (see
# docs/WINDOWS_DISTRIBUTION.md). TOKI_LEVEL_KEYS / TOKI_FEATURES are honoured like in CI.
#
# One-time setup (Ubuntu 24.04; Ubuntu's own wine 9.0 crashed on start, WineHQ's works):
#   rustup target add x86_64-pc-windows-msvc && cargo install cargo-xwin --locked
#   sudo apt install clang-20 lld-20 llvm-20 cmake xvfb      # MSVC's STL needs clang >= 19
#   WineHQ stable: https://gitlab.winehq.org/wine/wine/-/wikis/Debian-Ubuntu
#   Inno Setup 6.7+ under Wine:
#     wine innosetup-6.7.4.exe /VERYSILENT /SUPPRESSMSGBOXES /SP- /CURRENTUSER '/DIR=C:\InnoSetup'
#     (https://github.com/jrsoftware/issrc/releases)
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$REPO/dist/packages"
TARGET=x86_64-pc-windows-msvc
export PATH="/usr/lib/llvm-20/bin:$PATH"
export WINEDEBUG=-all WINEDLLOVERRIDES="mscoree,mshtml="
ISCC='C:\InnoSetup\ISCC.exe'

cd "$REPO"
mkdir -p "$OUT"
if [ "${1:-}" = "--web" ]; then
  echo "==> Inno Setup (Wine): web installer"
  xvfb-run -a wine "$ISCC" /Qp "/DOutputDir=$(winepath -w "$OUT")" "$(winepath -w "$REPO/installer/windows/toki-web.iss")"
  ls -l "$OUT/Toki-Web-Setup.exe"
  exit 0
fi
echo "==> cargo xwin build --profile dist --target $TARGET ${TOKI_FEATURES:+--features $TOKI_FEATURES}"
cargo xwin build --profile dist --target "$TARGET" ${TOKI_FEATURES:+--features "$TOKI_FEATURES"}

VERSION="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
mkdir -p "$OUT/stage"
cp "target/$TARGET/dist/toki.exe" "$OUT/stage/Toki.exe"

echo "==> Inno Setup (Wine)"
xvfb-run -a wine "$ISCC" /Qp \
  "/DSourceExe=$(winepath -w "$OUT/stage/Toki.exe")" \
  "/DAppVersion=$VERSION" \
  "/DOutputDir=$(winepath -w "$OUT")" \
  "/DOutputName=Toki-Setup-$VERSION" \
  "$(winepath -w "$REPO/installer/windows/toki.iss")"

echo "==> portable zip"
rm -f "$OUT/Toki-$VERSION-windows-portable.zip"
(cd "$OUT/stage" && zip -q -9 "$OUT/Toki-$VERSION-windows-portable.zip" Toki.exe)

ls -l "$OUT"/Toki-Setup-"$VERSION".exe "$OUT"/Toki-"$VERSION"-windows-portable.zip
