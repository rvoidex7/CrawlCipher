#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
NDK_VERSION="28.2.13676358"
ANDROID_SDK="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-${HOME}/Android/Sdk}}"
NDK_ROOT="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-${ANDROID_SDK}/ndk/${NDK_VERSION}}}"
NDK_BIN="${NDK_ROOT}/toolchains/llvm/prebuilt/linux-x86_64/bin"
ANDROID_CLANG="${NDK_BIN}/aarch64-linux-android26-clang"
OUTPUT_DIR="${ROOT_DIR}/output/android"
BIN_NAME="crawlcipher"

if ! command -v dotnet >/dev/null 2>&1; then
    echo "ERROR: .NET SDK 10 is required to build the Android NativeAOT library." >&2
    exit 1
fi

DOTNET_SDK_VERSION="$(dotnet --version)"
if [[ "${DOTNET_SDK_VERSION%%.*}" != "10" ]]; then
    echo "ERROR: .NET SDK 10.x is required for the Android NativeAOT build." >&2
    echo "Found .NET SDK ${DOTNET_SDK_VERSION}." >&2
    exit 1
fi

if ! command -v cargo >/dev/null 2>&1; then
    echo "ERROR: Rust and Cargo are required to build the Android TUI executable." >&2
    exit 1
fi

if [[ ! -x "${ANDROID_CLANG}" ]]; then
    echo "ERROR: Android NDK ${NDK_VERSION} clang not found at ${ANDROID_CLANG}" >&2
    echo "Set ANDROID_NDK_HOME or ANDROID_NDK_ROOT to the NDK installation directory." >&2
    exit 1
fi

echo "Building CrawlCipher for Android ARM64..."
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
CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-rpath,\$ORIGIN -C link-arg=-Wl,-soname,libcrawlcipher_runtime.so" \
    cargo build \
        --manifest-path "${ROOT_DIR}/CrawlCipher.Tui/Cargo.toml" \
        --release \
        --bin "${BIN_NAME}" \
        --lib \
        --target aarch64-linux-android

mkdir -p "${OUTPUT_DIR}"
rm -f \
    "${OUTPUT_DIR}/libCrawlCipher.Core.so" \
    "${OUTPUT_DIR}/${BIN_NAME}" \
    "${OUTPUT_DIR}/run.sh" \
    "${OUTPUT_DIR}/libcrawlcipher_runtime.so"

cp "${ROOT_DIR}/CrawlCipher.Core/bin/Release/net10.0/android-arm64/publish/CrawlCipher.Core.so" \
    "${OUTPUT_DIR}/libCrawlCipher.Core.so"
cp "${ROOT_DIR}/CrawlCipher.Tui/target/aarch64-linux-android/release/${BIN_NAME}" \
    "${OUTPUT_DIR}/${BIN_NAME}"
cp "${ROOT_DIR}/CrawlCipher.Tui/target/aarch64-linux-android/release/libcrawlcipher_runtime.so" \
    "${OUTPUT_DIR}/libcrawlcipher_runtime.so"
chmod +x "${OUTPUT_DIR}/${BIN_NAME}"

cat > "${OUTPUT_DIR}/run.sh" <<'EOF'
#!/usr/bin/env sh
set -eu
SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
export LD_LIBRARY_PATH="${SCRIPT_DIR}${LD_LIBRARY_PATH:+:${LD_LIBRARY_PATH}}"
exec "${SCRIPT_DIR}/crawlcipher" "$@"
EOF
chmod +x "${OUTPUT_DIR}/run.sh"

echo
echo "Android ARM64 build completed in ${OUTPUT_DIR}:"
echo "  ${BIN_NAME} (executable)"
echo "  libCrawlCipher.Core.so (shared library)"
echo "  libcrawlcipher_runtime.so (wrapper cdylib)"
echo "  run.sh (launcher)"
echo
echo "To run in an Android shell environment, copy the output folder to the device and run:"
echo "  ./run.sh"
echo
echo "For CrawlCipher-Android, copy the two shared libraries into jniLibs/arm64-v8a/."
