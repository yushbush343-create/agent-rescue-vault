#!/usr/bin/env bash
# Reproducible native Android preview packaging. User-owned signing key is external.
set -euo pipefail
umask 077
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WORKSPACE="$(cd "$HERE/.." && pwd)"
source "$HERE/auth-build-policy.sh"
: "${APK_AUTH_GIT:=0}"
apk_auth_git_configure "$APK_AUTH_GIT"
: "${APK_RELAY_PAIR:=0}"
apk_relay_pair_configure "$APK_RELAY_PAIR"
if [[ "$APK_AUTH_GIT:$APK_RELAY_PAIR" == 1:1 ]]; then
    echo "Authenticated Git and relay pairing APK modes must remain separate." >&2
    exit 64
fi
APK_FEATURE_ARGS=("${APK_AUTH_GIT_CARGO_ARGS[@]}" "${APK_RELAY_PAIR_CARGO_ARGS[@]}")
APK_PAYLOAD_ARGS=()
if [[ "$APK_RELAY_PAIR" == 1 ]]; then APK_PAYLOAD_ARGS=(--allow-relay-client); fi
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME to the r27d NDK directory}"
: "${ANDROID_PLATFORM:?Set ANDROID_PLATFORM to the API 35 directory containing android.jar}"
: "${ANDROID_BUILD_TOOLS:?Set ANDROID_BUILD_TOOLS to SDK build-tools 35.0.0}"
: "${SIGNING_KEYSTORE:?Set SIGNING_KEYSTORE to a private keystore outside this repo}"
: "${SIGNING_ALIAS:?Set SIGNING_ALIAS}"
: "${APK_SIGN_PASSWORD:?Set APK_SIGN_PASSWORD in the environment without printing it}"
: "${APK_VERSION_CODE:=35}"
: "${APK_VERSION_NAME:=0.1.35}"
if [[ "$APK_RELAY_PAIR" == 1 ]]; then
    : "${APK_PACKAGE:=dev.agentrescue.mobile.qa35pair}"
else
    : "${APK_PACKAGE:=dev.agentrescue.mobile.preview}"
fi
: "${APK_SIGN_KEY_PASSWORD:=$APK_SIGN_PASSWORD}"
export APK_SIGN_PASSWORD APK_SIGN_KEY_PASSWORD
if [[ $# != 1 ]]; then echo "Usage: $0 /absolute/path/to/output.apk" >&2; exit 64; fi
OUTPUT="$(realpath -m "$1")"
if [[ -e "$OUTPUT" ]]; then echo "Output exists; choose a new path: $OUTPUT" >&2; exit 73; fi
if [[ ! -d "$(dirname "$OUTPUT")" ]]; then echo "Output directory does not exist" >&2; exit 73; fi
ANDROID_JAR="$ANDROID_PLATFORM/android.jar"
TOOLS="$ANDROID_BUILD_TOOLS"
BIN="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
for tool in "$TOOLS"/{aapt2,d8,zipalign,apksigner} "$BIN"/{aarch64-linux-android26-clang,aarch64-linux-android26-clang++,llvm-ar,llvm-readelf,llvm-strip,llvm-nm}; do
    test -x "$tool"
done
test -f "$ANDROID_JAR"
test -f "$SIGNING_KEYSTORE"
[[ "$APK_PACKAGE" =~ ^[a-zA-Z][a-zA-Z0-9_]*(\.[a-zA-Z][a-zA-Z0-9_]*)+$ ]]
[[ "$APK_VERSION_CODE" =~ ^[1-9][0-9]*$ ]]
export CC_aarch64_linux_android="$BIN/aarch64-linux-android26-clang"
export CXX_aarch64_linux_android="$BIN/aarch64-linux-android26-clang++"
export AR_aarch64_linux_android="$BIN/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
# NDK r27 predates 16 KiB ELF alignment by default. Ensure the final cdylib
# is suitable for both 4 KiB and 16 KiB Android devices.
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="${CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"
STAGE="$(mktemp -d "$(dirname "$OUTPUT")/.agent-rescue-apk.XXXXXX")"
trap 'rm -rf -- "$STAGE"' EXIT
mkdir -p "$STAGE/classes" "$STAGE/dex" "$STAGE/payload/lib/arm64-v8a"
cd "$WORKSPACE"
# Explicit target dir supports safe builds without assuming Cargo config paths.
: "${CARGO_TARGET_DIR:=$WORKSPACE/target}"
export CARGO_TARGET_DIR="$(realpath -m "$CARGO_TARGET_DIR")"
FEATURE_TREE="$(cargo tree --locked -p rescue-android --target aarch64-linux-android \
    --no-default-features -e normal,build,features "${APK_FEATURE_ARGS[@]}")"
# The inverse graph proves exact feature activation; the forward normal/build
# graph excludes host-only packages. Neither includes host test dev edges.
CORE_FEATURE_TREE="$(cargo tree --locked -p rescue-android --target aarch64-linux-android \
    --no-default-features -e normal,build,features -i rescue-core "${APK_FEATURE_ARGS[@]}")"
apk_provider_host_verify_feature_tree "$FEATURE_TREE"$'\n'"$CORE_FEATURE_TREE" "$APK_RELAY_PAIR"
cargo build --locked -p rescue-android --target aarch64-linux-android --no-default-features "${APK_FEATURE_ARGS[@]}"
NATIVE="$CARGO_TARGET_DIR/aarch64-linux-android/debug/librescue_android.so"
test -f "$NATIVE"
"$BIN/llvm-readelf" -h "$NATIVE" | grep -q AArch64
mapfile -d '' JAVA_SOURCES < <(find "$HERE/src" -type f -name '*.java' ! -name AuthGitBuildConfig.java ! -name RelayPairingBuildConfig.java -print0)
(("${#JAVA_SOURCES[@]}" > 0))
apk_auth_git_write_java "$STAGE/AuthGitBuildConfig.java"
apk_relay_pair_write_java "$STAGE/RelayPairingBuildConfig.java"
JAVA_SOURCES+=("$STAGE/AuthGitBuildConfig.java" "$STAGE/RelayPairingBuildConfig.java")
# Java is only Android platform lifecycle/widget glue; application logic is Rust.
if command -v javac >/dev/null; then
    JAVAC=(javac)
else
    JAVAC=(java -m jdk.compiler/com.sun.tools.javac.Main)
fi
"${JAVAC[@]}" -encoding UTF-8 -source 8 -target 8 -bootclasspath "$ANDROID_JAR" -d "$STAGE/classes" "${JAVA_SOURCES[@]}"
mapfile -d '' CLASS_FILES < <(find "$STAGE/classes" -type f -name '*.class' -print0)
(("${#CLASS_FILES[@]}" > 0))
"$TOOLS/d8" --min-api 26 --lib "$ANDROID_JAR" --output "$STAGE/dex" "${CLASS_FILES[@]}"
test -f "$STAGE/dex/classes.dex"
cp "$STAGE/dex/classes.dex" "$STAGE/payload/classes.dex"
PACKAGED_NATIVE="$STAGE/payload/lib/arm64-v8a/librescue_android.so"
cp "$NATIVE" "$PACKAGED_NATIVE"
"$BIN/llvm-strip" --strip-debug "$PACKAGED_NATIVE"
SYMBOLS="$("$BIN/llvm-nm" -D --defined-only "$PACKAGED_NATIVE")"
apk_android_verify_jni_inventory "$APK_AUTH_GIT" "$SYMBOLS" "$APK_RELAY_PAIR"
python3 "$HERE/check-provider-apk-payload.py" "${APK_PAYLOAD_ARGS[@]}" "$STAGE/dex/classes.dex" "$PACKAGED_NATIVE"
# Every load segment must have at least 16 KiB p_align and be congruent.
"$BIN/llvm-readelf" -lW "$PACKAGED_NATIVE" | python3 -c 'import sys
loads=[l.split() for l in sys.stdin if l.strip().startswith("LOAD ")]
assert loads and all(int(l[-1],16)>=16384 and (int(l[1],16)-int(l[2],16))%16384==0 for l in loads), "ELF LOAD alignment not 16 KiB"'
"$TOOLS/aapt2" compile --dir "$HERE/res" -o "$STAGE/res.zip"
"$TOOLS/aapt2" link -I "$ANDROID_JAR" --manifest "$HERE/AndroidManifest.xml" "$STAGE/res.zip" \
    --rename-manifest-package "$APK_PACKAGE" --replace-version --version-code "$APK_VERSION_CODE" \
    --version-name "$APK_VERSION_NAME" -o "$STAGE/unsigned.apk"
(
    cd "$STAGE/payload"
    zip -q -9 "$STAGE/unsigned.apk" classes.dex lib/arm64-v8a/librescue_android.so
)
python3 "$HERE/check-provider-apk-payload.py" "${APK_PAYLOAD_ARGS[@]}" --apk "$STAGE/unsigned.apk"
"$TOOLS/zipalign" -P 16 -f 4 "$STAGE/unsigned.apk" "$STAGE/aligned.apk"
"$TOOLS/apksigner" sign --ks "$SIGNING_KEYSTORE" --ks-key-alias "$SIGNING_ALIAS" \
    --ks-pass env:APK_SIGN_PASSWORD --key-pass env:APK_SIGN_KEY_PASSWORD \
    --v4-signing-enabled false --out "$STAGE/signed.apk" "$STAGE/aligned.apk"
"$TOOLS/zipalign" -c -P 16 4 "$STAGE/signed.apk"
"$TOOLS/apksigner" verify --verbose --print-certs "$STAGE/signed.apk"
unzip -tq "$STAGE/signed.apk"
unzip -p "$STAGE/signed.apk" classes.dex | cmp - "$STAGE/dex/classes.dex"
unzip -p "$STAGE/signed.apk" lib/arm64-v8a/librescue_android.so | cmp - "$PACKAGED_NATIVE"
BADGING="$("$TOOLS/aapt2" dump badging "$STAGE/signed.apk")"
grep -F "name='$APK_PACKAGE'" <<<"$BADGING" >/dev/null
grep -F "versionCode='$APK_VERSION_CODE'" <<<"$BADGING" >/dev/null
grep -F "versionName='$APK_VERSION_NAME'" <<<"$BADGING" >/dev/null
if grep -Fq "application-debuggable" <<<"$BADGING"; then
    echo "Refusing debuggable private-memory preview" >&2; exit 65
fi
grep -F "launchable-activity: name='dev.agentrescue.mobile.RescueActivity'" <<<"$BADGING" >/dev/null
printf '%s\n' "$BADGING"
# Publish only after every verification gate passes.
mv -n "$STAGE/signed.apk" "$OUTPUT"
test ! -e "$STAGE/signed.apk"
sha256sum "$OUTPUT"
