#!/usr/bin/env bash
# Euphonia for Android (test build): an APK for 64-bit ARM phones, Android 8 or newer, signed with
# a local debug key. The game is the same Rust code as on desktop, built as libtoki.so; the
# Java around it is miniquad's activity plus scripts/android/*.java (files from other apps,
# full screen, keeping clear of the notch and the gesture bar, the app's folders).
#
#   scripts/build_apk.sh [out.apk]          (default: dist/Euphonia.apk)
#
# Needs: rustup target aarch64-linux-android, a JDK (javac, keytool), the Android NDK
# (ANDROID_NDK_HOME, r25+) and SDK (ANDROID_HOME) with build-tools and platforms;android-34.
# TOKI_LEVEL_KEYS is baked in like on desktop (level packages), if set.
# The debug key lives in ~/.android/toki-debug.keystore; a phone only takes an update signed
# with the same key (else: uninstall first).
set -euo pipefail
cd "$(dirname "$0")/.."

OUT=${1:-dist/Euphonia.apk}
NDK=${ANDROID_NDK_HOME:-/opt/android/android-ndk-r27c}
SDK=${ANDROID_HOME:-/opt/android/sdk}
API=26
PLATFORM="$SDK/platforms/android-34/android.jar"
BT=$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)
TC="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
TARGET=aarch64-linux-android
for f in "$PLATFORM" "$BT/aapt2" "$BT/d8" "$BT/zipalign" "$BT/apksigner" "$TC/$TARGET$API-clang"; do
  [ -e "$f" ] || { echo "missing: $f" >&2; exit 1; }
done

VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
IFS=. read -r MA MI PA <<<"${VERSION%%-*}"
CODE=$((MA * 10000 + MI * 100 + PA))
WORK=target/apk
rm -rf "${WORK:?}"
mkdir -p "$WORK/java" "$WORK/classes" "$WORK/dex" "$WORK/apk/lib/arm64-v8a" "$(dirname "$OUT")"

echo "== Rust: libtoki.so ($VERSION)"
export CC_aarch64_linux_android="$TC/$TARGET$API-clang"
export CXX_aarch64_linux_android="$TC/$TARGET$API-clang++"
export AR_aarch64_linux_android="$TC/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TC/$TARGET$API-clang"
# The game is a binary crate; on Android the activity loads it as a shared library, so its
# own crate is built as a cdylib (scripts/android/rustc-cdylib.sh).
RUSTC_WRAPPER="$PWD/scripts/android/rustc-cdylib.sh" cargo build --release --target "$TARGET" --bin toki
SO=$(ls -t target/$TARGET/release/deps/libtoki-*.so | head -1)
"$TC/llvm-strip" --strip-unneeded -o "$WORK/apk/lib/arm64-v8a/libtoki.so" "$SO"
for sym in Java_quad_1native_QuadNative_activityOnCreate Java_com_klokwark_toki_MainActivity_tokiOpenFile Java_com_klokwark_toki_MainActivity_tokiPaused quad_main; do
  "$TC/llvm-nm" -D --defined-only "$WORK/apk/lib/arm64-v8a/libtoki.so" | grep -q " $sym$" || { echo "libtoki.so doesn't export $sym" >&2; exit 1; }
done

echo "== Java: miniquad's activity + ours"
MQ=$(cargo metadata --format-version 1 --filter-platform "$TARGET" | python3 -c '
import json, sys, os
m = json.load(sys.stdin)
print(next(os.path.dirname(p["manifest_path"]) for p in m["packages"] if p["name"] == "miniquad"))')
python3 - "$MQ/java" "$WORK/java" <<'PY'
import os, re, sys
src, out = sys.argv[1], sys.argv[2]
pkg = "com.klokwark.toki"
inject = {
    "IMPORTS": "import java.io.File;\nimport java.io.FileOutputStream;\nimport java.io.InputStream;\nimport java.io.OutputStream;\nimport android.net.Uri;\nimport android.view.DisplayCutout;\nimport android.view.WindowInsetsController;\n",
    "MAIN_ACTIVITY_BODY": open("scripts/android/toki_activity.java").read(),
    "MAIN_ACTIVITY_ON_CREATE": "        tokiHandleIntent(getIntent());\n",
    "MAIN_ACTIVITY_ON_RESUME": "        tokiPaused(false);\n        tokiImmersive();\n",
    "MAIN_ACTIVITY_ON_PAUSE": "        tokiPaused(true);\n",
    "RESIZING_LAYOUT_ON_APPLY_WINDOW_INSETS": open("scripts/android/toki_insets.java").read(),
}
act = open(os.path.join(src, "MainActivity.java")).read()
act = act.replace("TARGET_PACKAGE_NAME", pkg).replace("LIBRARY_NAME", "toki")
def fill(m):
    return inject.get(m.group(1), "")
act = re.sub(r"^[ \t]*//% (\w+)[ \t]*$", fill, act, flags=re.M)
patches = [
    # Folders for Rust, screen on, full screen: before the game starts.
    ("        QuadNative.activityOnCreate(this);\n",
     "        tokiEnv();\n        getWindow().addFlags(LayoutParams.FLAG_KEEP_SCREEN_ON);\n        tokiImmersive();\n        QuadNative.activityOnCreate(this);\n"),
    # Volume keys belong to Android (the game's own keys go to the game); music stream.
    ("    public boolean onKey(View v, int keyCode, KeyEvent event) {\n",
     "    public boolean onKey(View v, int keyCode, KeyEvent event) {\n        if (keyCode == KeyEvent.KEYCODE_VOLUME_UP || keyCode == KeyEvent.KEYCODE_VOLUME_DOWN || keyCode == KeyEvent.KEYCODE_VOLUME_MUTE) {\n            return false;\n        }\n"),
    ("        tokiEnv();\n", "        tokiEnv();\n        setVolumeControlStream(android.media.AudioManager.STREAM_MUSIC);\n"),
    # Back (button or gesture) is Esc in the game: pause, back to the previous screen.
    ("QuadNative.surfaceOnKeyDown(keyCode);", "QuadNative.surfaceOnKeyDown(keyCode == KeyEvent.KEYCODE_BACK ? KeyEvent.KEYCODE_ESCAPE : keyCode);"),
    ("QuadNative.surfaceOnKeyUp(keyCode);", "QuadNative.surfaceOnKeyUp(keyCode == KeyEvent.KEYCODE_BACK ? KeyEvent.KEYCODE_ESCAPE : keyCode);"),
    ("        super.onBackPressed();\n",
     "        QuadNative.surfaceOnKeyDown(KeyEvent.KEYCODE_ESCAPE);\n        QuadNative.surfaceOnKeyUp(KeyEvent.KEYCODE_ESCAPE);\n"),
]
for a, b in patches:
    assert act.count(a) == 1, f"miniquad's MainActivity changed: {a.strip()[:60]}"
    act = act.replace(a, b)
os.makedirs(os.path.join(out, *pkg.split(".")), exist_ok=True)
open(os.path.join(out, *pkg.split("."), "MainActivity.java"), "w").write(act)
os.makedirs(os.path.join(out, "quad_native"), exist_ok=True)
open(os.path.join(out, "quad_native", "QuadNative.java"), "w").write(open(os.path.join(src, "QuadNative.java")).read())
PY
javac -nowarn -Xlint:none --release 8 -classpath "$PLATFORM" -d "$WORK/classes" $(find "$WORK/java" -name '*.java') 2>&1 | grep -v "^warning\|^Note:\|bootstrap class path\|^1 warning" || true
[ -f "$WORK/classes/com/klokwark/toki/MainActivity.class" ] || { echo "javac failed" >&2; exit 1; }
"$BT/d8" --min-api "$API" --lib "$PLATFORM" --output "$WORK/dex" $(find "$WORK/classes" -name '*.class')

echo "== Resources, manifest, package"
sed -e "s/@VERSION@/$VERSION/" -e "s/@CODE@/$CODE/" scripts/android/AndroidManifest.xml > "$WORK/AndroidManifest.xml"
"$BT/aapt2" compile --dir scripts/android/res -o "$WORK/res.zip"
"$BT/aapt2" link -o "$WORK/base.apk" -I "$PLATFORM" --manifest "$WORK/AndroidManifest.xml" "$WORK/res.zip" --min-sdk-version "$API" --target-sdk-version 34 --version-code "$CODE" --version-name "$VERSION"
cp "$WORK/dex/classes.dex" "$WORK/apk/"
(cd "$WORK/apk" && zip -q -0 -r ../base.apk lib && zip -q ../base.apk classes.dex)
"$BT/zipalign" -f -p 4 "$WORK/base.apk" "$WORK/aligned.apk"

KS=${TOKI_APK_KEYSTORE:-$HOME/.android/toki-debug.keystore}
if [ ! -f "$KS" ]; then
  mkdir -p "$(dirname "$KS")"
  keytool -genkeypair -keystore "$KS" -alias toki -storepass android -keypass android -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Euphonia test build" >/dev/null 2>&1
fi
"$BT/apksigner" sign --ks "$KS" --ks-key-alias toki --ks-pass pass:android --key-pass pass:android --out "$OUT" "$WORK/aligned.apk"
"$BT/apksigner" verify "$OUT"
echo "== $OUT ($(du -h "$OUT" | cut -f1), Euphonia $VERSION, versionCode $CODE)"
