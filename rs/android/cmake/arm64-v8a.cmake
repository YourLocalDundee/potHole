# BoringSSL (net's TLS) for arm64-v8a when building on Windows: cargo-ndk names the compiler without ".exe", which CMake
# rejects, so build.sh hands btls-sys this toolchain file instead (CMAKE_TOOLCHAIN_FILE_aarch64-linux-android).
set(ANDROID_ABI arm64-v8a)
set(ANDROID_PLATFORM 26)
include("$ENV{ANDROID_NDK_HOME}/build/cmake/android.toolchain.cmake")
