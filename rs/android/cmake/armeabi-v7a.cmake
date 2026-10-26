# BoringSSL (net's TLS) for armeabi-v7a when building on Windows: cargo-ndk names the compiler without ".exe", which CMake
# rejects, so build.sh hands btls-sys this toolchain file instead (CMAKE_TOOLCHAIN_FILE_armv7-linux-androideabi).
set(ANDROID_ABI armeabi-v7a)
set(ANDROID_PLATFORM 26)
include("$ENV{ANDROID_NDK_HOME}/build/cmake/android.toolchain.cmake")
