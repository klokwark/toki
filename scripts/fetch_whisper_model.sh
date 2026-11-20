#!/usr/bin/env bash
# Downloads the Whisper speech model the game bundles for automatic lyric timing (the Studio's
# Lyrics panel, src/lyrics/): whisper.cpp's multilingual "small" model, quantised to 8 bits
# (ggml-small-q8_0.bin, ~264 MB), into assets/models/.
#
# usage: scripts/fetch_whisper_model.sh
#
# Run it once before building. build.rs notices the file and the build embeds it in the
# binary (the app gets ~264 MB bigger). Without it the game still builds and runs; only
# TRANSCRIBE says the model isn't bundled in this build. The file is gitignored because
# GitHub can't hold it, so every machine that builds releases needs to run this.
# (whisper.cpp itself is C++ that cargo builds with cmake whether or not the model is here:
# on a Mac that needs `brew install cmake` and the Xcode command line tools.)
#
# Safe to run again: a file that is already there and has the right checksum is kept. The
# download goes to a .part file first and only replaces the model once its SHA-256 matches
# the one recorded below (the Git LFS id Hugging Face publishes for this exact file).
set -euo pipefail

URL="https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q8_0.bin"
SHA256="49c8fb02b65e6049d5fa6c04f81f53b867b5ec9540406812c643f177317f779f"
SIZE=264464607

cd "$(dirname "$0")/.."
DIR="assets/models"
OUT="$DIR/ggml-small-q8_0.bin"

# macOS has shasum, Linux has sha256sum.
sha() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
  fi
}

if [ -f "$OUT" ] && [ "$(sha "$OUT")" = "$SHA256" ]; then
  echo "Whisper model already in place: $OUT"
  exit 0
fi

mkdir -p "$DIR"
echo "Downloading the Whisper model (~$((SIZE / 1000000)) MB) to $OUT ..."
# -C - resumes a .part left by an interrupted run.
curl -fL --retry 3 -C - -o "$OUT.part" "$URL"

GOT="$(sha "$OUT.part")"
if [ "$GOT" != "$SHA256" ]; then
  rm -f "$OUT.part"
  echo "Checksum mismatch for the downloaded model (got $GOT, want $SHA256): removed it, run again." >&2
  exit 1
fi
mv "$OUT.part" "$OUT"
echo "Done. Rebuild the game to bundle it (cargo build)."
