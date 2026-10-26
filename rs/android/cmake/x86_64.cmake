# BoringSSL (net's TLS) for x86_64 when building on Windows: cargo-ndk names the compiler without ".exe", which CMake
# rejects, so build.sh hands btls-sys this toolchain file instead (CMAKE_TOOLCHAIN_FILE_x86_64-linux-android).
set(ANDROID_ABI x86_64)
set(ANDROID_PLATFORM 26)
include("$ENV{ANDROID_NDK_HOME}/build/cmake/android.toolchain.cmake")
