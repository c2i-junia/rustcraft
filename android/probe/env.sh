# The Android SDK and NDK r30 of the probe, and the clang of the NDK for the C parts (lz4, ring)
export ANDROID_HOME=$HOME/Android/Sdk
export ANDROID_SDK_ROOT=$HOME/Android/Sdk
export ANDROID_NDK_HOME=$HOME/Android/Sdk/ndk/30.0.16248370
export ANDROID_NDK_ROOT=$ANDROID_NDK_HOME
TC=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin
API=28
export CC_aarch64_linux_android=$TC/aarch64-linux-android$API-clang
export CXX_aarch64_linux_android=$TC/aarch64-linux-android$API-clang++
export AR_aarch64_linux_android=$TC/llvm-ar
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$TC/aarch64-linux-android$API-clang
export CC_x86_64_linux_android=$TC/x86_64-linux-android$API-clang
export CXX_x86_64_linux_android=$TC/x86_64-linux-android$API-clang++
export AR_x86_64_linux_android=$TC/llvm-ar
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER=$TC/x86_64-linux-android$API-clang
export CARGO_BUILD_JOBS=8
