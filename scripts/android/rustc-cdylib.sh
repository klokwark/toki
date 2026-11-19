#!/usr/bin/env bash
# RUSTC_WRAPPER for scripts/build_apk.sh: the game is a binary crate, but Android loads it as
# a shared library (libtoki.so), so the game's own crate is built as a cdylib. Everything
# else (the dependencies) passes through unchanged.
rustc="$1"
shift
args=("$@")
if [[ " $* " == *" --crate-name toki "* ]]; then
  for i in "${!args[@]}"; do
    if [[ "${args[$i]}" == "--crate-type" && "${args[$((i + 1))]:-}" == "bin" ]]; then
      args[$((i + 1))]=cdylib
    fi
  done
fi
exec "$rustc" "${args[@]}"
