#!/usr/bin/env bash
# Builds the phone app: libpothole.so for the three ABIs (16 KB pages, rs/.cargo/config.toml), then the APK.
#   bash rs/android/build.sh [debug|release]       (default release)
# Needs cargo-ndk and the NDK (HANDOFF.md, milestones 2 and 3); on Windows, run from Git Bash.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
kind="${1:-release}"
export PATH="$HOME/.cargo/bin:$PATH"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-C:\Android\sdk\ndk\30.0.16248370}"
# BoringSSL (net's TLS) builds with CMake: the SDK's CMake and Ninja, a toolchain file per ABI (rs/android/cmake), and
# the NDK's own compiler headers for its bindings.
ndk="$(cygpath -m "$ANDROID_NDK_HOME" 2>/dev/null || echo "$ANDROID_NDK_HOME")"
export PATH="${ANDROID_CMAKE_BIN:-/c/Android/sdk/cmake/4.1.2/bin}:$PATH" CMAKE_GENERATOR=Ninja ANDROID_NDK_HOME="$ndk"
# The C++ runtime linked into libpothole.so, not a separate libc++_shared.so the APK would have to carry.
export BORING_BSSL_RUST_CPPLIB=c++_static
host="$ndk/toolchains/llvm/prebuilt/windows-x86_64"
[ -d "$host" ] || host="$ndk/toolchains/llvm/prebuilt/linux-x86_64"
resource="$(ls -d "$host"/lib/clang/*/include | head -1)"
bindgen=()
for pair in "arm64-v8a aarch64-linux-android" "armeabi-v7a armv7-linux-androideabi" "x86_64 x86_64-linux-android"; do
  set -- $pair
  export "CMAKE_TOOLCHAIN_FILE_${2//-/_}=$(cygpath -m "$here/cmake/$1.cmake" 2>/dev/null || echo "$here/cmake/$1.cmake")"
  # cargo-ndk sets its own bindgen settings under the dashed name unless one is given, so they go through env.
  bindgen+=("BINDGEN_EXTRA_CLANG_ARGS_$2=--target=${2/armv7/armv7a}26 --sysroot=$host/sysroot -isystem $resource")
done
cd "$here/.."
env "${bindgen[@]}" cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 --platform 26 -o "$here/app/src/main/jniLibs" build --profile phone -p ffi
cd "$here"
[ -f local.properties ] || echo "sdk.dir=${ANDROID_HOME:-D:/Dev/Android/sdk}" > local.properties
# The next flavor's APKs (beside today's app) and the play flavor's bundle for the Play Store.
if [ "$kind" = debug ]; then ./gradlew --no-daemon assembleNextDebug; else ./gradlew --no-daemon assembleNextRelease && ./gradlew --no-daemon bundlePlayRelease; fi
ls -la app/build/outputs/apk/*/*/*.apk app/build/outputs/bundle/*/*.aab 2>/dev/null
