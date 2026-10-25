#!/usr/bin/env bash
# Builds the phone app: libpothole.so for the three ABIs (16 KB pages, rs/.cargo/config.toml), then the APK.
#   bash rs/android/build.sh [debug|release]       (default release)
# Needs cargo-ndk and the NDK (HANDOFF.md, milestones 2 and 3); on Windows, run from Git Bash.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
kind="${1:-release}"
export PATH="$HOME/.cargo/bin:$PATH"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-C:\Android\sdk\ndk\30.0.16248370}"
cd "$here/.."
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 --platform 26 -o "$here/app/src/main/jniLibs" build --release -p ffi
cd "$here"
[ -f local.properties ] || echo "sdk.dir=${ANDROID_HOME:-C:/Android/sdk}" > local.properties
if [ "$kind" = debug ]; then ./gradlew --no-daemon assembleDebug; else ./gradlew --no-daemon assembleRelease; fi
ls -la app/build/outputs/apk/*/*.apk
