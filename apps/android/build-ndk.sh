#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
JNI_LIBS="$ROOT_DIR/apps/android/app/src/main/jniLibs"
OUT_KT="$ROOT_DIR/apps/android/app/src/main/java"

echo "Building libsafefold_ffi.so for Android ABIs via cargo-ndk..."
cargo ndk \
  -t arm64-v8a \
  -t armeabi-v7a \
  -t x86_64 \
  -o "$JNI_LIBS" \
  build --release -p sync-ffi

echo "Generating Kotlin UniFFI bindings..."
cargo run -p sync-ffi --features uniffi/cli -- --language kotlin --out-dir "$OUT_KT" || true
echo "Android native libraries ready in $JNI_LIBS"
