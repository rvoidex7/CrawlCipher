#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
NDK_VERSION="28.2.13676358"
ANDROID_SDK="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-${HOME}/Android/Sdk}}"
NDK_ROOT="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-${ANDROID_SDK}/ndk/${NDK_VERSION}}}"
NDK_BIN="${NDK_ROOT}/toolchains/llvm/prebuilt/linux-x86_64/bin"
ANDROID_CLANG="${NDK_BIN}/aarch64-linux-android26-clang"
OUTPUT_DIR="${ROOT_DIR}/output/android"

if ! command -v dotnet >/dev/null 2>&1; then
    echo "ERROR: .NET SDK 10 is required to build the Android NativeAOT library." >&2
    exit 1
fi

if ! command -v cargo >/dev/null 2>&1; then
    echo "ERROR: Rust and Cargo are required to build the Android TUI library." >&2
    exit 1
fi

if [[ ! -x "${ANDROID_CLANG}" ]]; then
    echo "ERROR: Android NDK ${NDK_VERSION} clang not found at ${ANDROID_CLANG}" >&2
    echo "Set ANDROID_NDK_HOME or ANDROID_NDK_ROOT to the NDK installation directory." >&2
    exit 1
fi

echo "Building CrawlCipher native libraries for Android ARM64..."
echo "NDK: ${NDK_ROOT}"

dotnet publish "${ROOT_DIR}/CrawlCipher.Core/CrawlCipher.Core.csproj" \
    -c Release \
    -f net10.0 \
    -r android-arm64 \
    --self-contained true \
    -p:AndroidNativeAot=true \
    -p:PublishAot=true \
    -p:NativeLib=Shared \
    "-p:X_AndroidNdkPath=${NDK_ROOT}"

CC_aarch64_linux_android="${ANDROID_CLANG}" \
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="${ANDROID_CLANG}" \
CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-soname,libcrawlcipher_runtime.so" \
    cargo build \
        --manifest-path "${ROOT_DIR}/CrawlCipher.Tui/Cargo.toml" \
        --release \
        --lib \
        --target aarch64-linux-android

mkdir -p "${OUTPUT_DIR}"
cp "${ROOT_DIR}/CrawlCipher.Core/bin/Release/net10.0/android-arm64/publish/CrawlCipher.Core.so" \
    "${OUTPUT_DIR}/libCrawlCipher.Core.so"
cp "${ROOT_DIR}/CrawlCipher.Tui/target/aarch64-linux-android/release/libcrawlcipher_runtime.so" \
    "${OUTPUT_DIR}/libcrawlcipher_runtime.so"

echo
echo "Android ARM64 libraries built in ${OUTPUT_DIR}:"
echo "  libCrawlCipher.Core.so"
echo "  libcrawlcipher_runtime.so"
echo "Copy both files into CrawlCipher-Android/app/src/main/jniLibs/arm64-v8a/ before building the wrapper."
