#!/usr/bin/env bash
# Host-only Android bridge compile and JVM policy regression tests.
# Requires a caller-provided API 35 android.jar and a JDK; no signing key,
# device, emulator, network request or APK generation.
set -euo pipefail
umask 077
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$HERE/auth-build-policy.sh"
if [[ $# != 1 || ! -f "$1" || ! -r "$1" ]]; then
    echo "Usage: $0 /path/to/android-35/android.jar" >&2
    exit 64
fi
ANDROID_JAR="$(realpath "$1")"
SDK_PROPERTIES="$(dirname "$ANDROID_JAR")/source.properties"
if [[ -f "$SDK_PROPERTIES" ]] && ! grep -Eq '^AndroidVersion.ApiLevel=35[[:space:]]*$' "$SDK_PROPERTIES"; then
    echo "Expected Android API 35 platform." >&2
    exit 65
fi
command -v java >/dev/null
if command -v javac >/dev/null; then
    JAVAC=(javac)
else
    JAVAC=(java -m jdk.compiler/com.sun.tools.javac.Main)
fi
if command -v javap >/dev/null; then
    JAVAP=(javap)
else
    JAVAP=(java -m jdk.jdeps/com.sun.tools.javap.Main)
fi
STAGE="$(mktemp -d "${TMPDIR:-/tmp}/agent-rescue-policy.XXXXXX")"
trap 'rm -rf -- "$STAGE"' EXIT
mkdir -p "$STAGE/bridge" "$STAGE/tests"

mapfile -d '' JAVA_SOURCES < <(find "$HERE/src" -type f -name '*.java' -print0 | sort -z)
(("${#JAVA_SOURCES[@]}" > 0))
# Compile the actual Android Activity and supporting classes against SDK stubs,
# using the same Java source/target level as build-apk.sh.
"${JAVAC[@]}" -encoding UTF-8 -source 8 -target 8 -bootclasspath "$ANDROID_JAR" \
    -d "$STAGE/bridge" "${JAVA_SOURCES[@]}"
test -f "$STAGE/bridge/dev/agentrescue/mobile/RescueActivity.class"
echo "Android Java bridge compiled against supplied SDK jar (API 35 expected)."
credential_entry_code() {
    "${JAVAP[@]}" -c -p -classpath "$1" dev.agentrescue.mobile.RescueActivity | awk -v method="$2" '
        index($0,"  private void "method"(")==1 { capture=1; next }
        capture && /^  [^ ]/ { capture=0 }
        capture && /^[[:space:]]+[0-9]+:/ { sub(/^[[:space:]]+/,""); print }
    '
}
for method in addCredentialFields addNoteCredentialFields mountCredentialFields beginRelayEnrollmentImport addPairingFingerprintField addPairingCodeField mountRelayField readRelayEnrollmentResult deliverPendingRelayResult submitRelayField; do
    off_code="$(credential_entry_code "$STAGE/bridge" "$method")"
    if [[ "$off_code" != "0: return" ]]; then
        echo "Default Java artifact unexpectedly exposes credential-entry code: $method" >&2
        exit 65
    fi
done
echo "Default credential and relay enrollment entry/mount bytecode are no-ops."

# Explicit inventory keeps omitted or renamed tests from silently disappearing.
# Minimum case counts are an additional regression guard; adding cases is fine.
HARNESS=(LayoutPolicyTest MotionPolicyTest PublicTreeGateTest VaultImportGateTest VaultTreePolicyTest MarkdownExportPolicyTest CredentialEntryPolicyTest VaultAssociationPolicyTest CredentialWorkerPolicyTest PrivateDraftInputPolicyTest CheckoutWorkerPolicyTest RelayEnrollmentPolicyTest)
MINIMUM=(174 59 46 39 44 47 47 67 142 160 102 64)
SOURCES=()
for name in "${HARNESS[@]}"; do
    test -f "$HERE/tests/$name.java"
    SOURCES+=("$HERE/tests/$name.java")
done
mapfile -d '' DISCOVERED < <(find "$HERE/tests" -type f -name '*Test.java' -print0)
if (("${#DISCOVERED[@]}" != "${#HARNESS[@]}")); then
    echo "Android policy harness inventory changed; update the runner." >&2
    exit 65
fi
# Use the host JVM's real java.* APIs; android.jar is only a classpath
# dependency for the nested, Android-independent bridge policy tests.
"${JAVAC[@]}" -encoding UTF-8 -cp "$STAGE/bridge:$ANDROID_JAR" \
    -d "$STAGE/tests" "${SOURCES[@]}"

total=0
for i in "${!HARNESS[@]}"; do
    name="${HARNESS[$i]}"
    output="$(java -cp "$STAGE/tests:$STAGE/bridge:$ANDROID_JAR" "dev.agentrescue.mobile.$name")"
    printf '%s\n' "$output"
    # Each harness reports one positive count, and failures propagate from Java.
    if [[ ! "$output" =~ ^[^$'\n']*:[[:space:]]([1-9][0-9]*)[[:space:]]cases[[:space:]]passed$ ]]; then
        echo "Missing or invalid case count: $name" >&2
        exit 65
    fi
    count="${BASH_REMATCH[1]}"
    if ((count < MINIMUM[i])); then
        echo "Unexpected case count: $name" >&2
        exit 65
    fi
    total=$((total+count))
done
printf 'Android host policy total: %d cases across %d harnesses; device verification pending.\n' "$total" "${#HARNESS[@]}"

# Compile the actual opt-in Java variant from the same sources, using only
# the staging-generated flag. Reflection checks both default/off and on
# without initializing RescueActivity or loading native libraries.
mkdir -p "$STAGE/auth-bridge"
apk_auth_git_configure 1
apk_auth_git_write_java "$STAGE/AuthGitBuildConfig.java"
mapfile -d '' AUTH_SOURCES < <(find "$HERE/src" -type f -name '*.java' ! -name AuthGitBuildConfig.java -print0 | sort -z)
AUTH_SOURCES+=("$STAGE/AuthGitBuildConfig.java")
"${JAVAC[@]}" -encoding UTF-8 -source 8 -target 8 -bootclasspath "$ANDROID_JAR"     -d "$STAGE/auth-bridge" "${AUTH_SOURCES[@]}"
on_code="$(credential_entry_code "$STAGE/auth-bridge" addCredentialFields)"
note_code="$(credential_entry_code "$STAGE/auth-bridge" addNoteCredentialFields)"
mount_code="$(credential_entry_code "$STAGE/auth-bridge" mountCredentialFields)"
if ! grep -Fq 'SecureCredentialFields.configure' <<<"$mount_code" \
        || ! grep -Fq 'CredentialWorkerPolicy$Review.fromRenderer' <<<"$on_code" \
        || ! grep -Fq 'CredentialWorkerPolicy$Review.note' <<<"$note_code" \
        || ! grep -Fq 'mountCredentialFields' <<<"$on_code" \
        || ! grep -Fq 'mountCredentialFields' <<<"$note_code"; then
    echo "Opt-in Java artifact missing dedicated credential-entry path or typed source/purpose contract." >&2
    exit 65
fi
printf 'Opt-in Android Java bridge compiled; repeating credential ABI, refs/tree/note source contract, and worker ownership policy with enabled flag.\n'
java -Dagentrescue.auth.expected=true -cp "$STAGE/tests:$STAGE/auth-bridge:$ANDROID_JAR" \
    dev.agentrescue.mobile.CredentialWorkerPolicyTest
java -cp "$STAGE/tests:$STAGE/auth-bridge:$ANDROID_JAR" \
    dev.agentrescue.mobile.CheckoutWorkerPolicyTest
for method in beginRelayEnrollmentImport addPairingFingerprintField addPairingCodeField mountRelayField readRelayEnrollmentResult deliverPendingRelayResult submitRelayField; do
    [[ "$(credential_entry_code "$STAGE/auth-bridge" "$method")" == "0: return" ]] || exit 65
done

# Pairing-only variant compiles generated true relay config and false auth
# config, independently from default and authenticated Git variants.
mkdir -p "$STAGE/pair-bridge"
apk_auth_git_configure 0
apk_auth_git_write_java "$STAGE/AuthGitBuildConfig.java"
apk_relay_pair_configure 1
apk_relay_pair_write_java "$STAGE/RelayPairingBuildConfig.java"
mapfile -d '' PAIR_SOURCES < <(find "$HERE/src" -type f -name '*.java' ! -name AuthGitBuildConfig.java ! -name RelayPairingBuildConfig.java -print0 | sort -z)
PAIR_SOURCES+=("$STAGE/AuthGitBuildConfig.java" "$STAGE/RelayPairingBuildConfig.java")
"${JAVAC[@]}" -encoding UTF-8 -source 8 -target 8 -bootclasspath "$ANDROID_JAR" -d "$STAGE/pair-bridge" "${PAIR_SOURCES[@]}"
for method in addCredentialFields addNoteCredentialFields mountCredentialFields; do
    [[ "$(credential_entry_code "$STAGE/pair-bridge" "$method")" == "0: return" ]] || exit 65
done
begin="$(credential_entry_code "$STAGE/pair-bridge" beginRelayEnrollmentImport)"
fingerprint="$(credential_entry_code "$STAGE/pair-bridge" addPairingFingerprintField)"
code="$(credential_entry_code "$STAGE/pair-bridge" addPairingCodeField)"
mount="$(credential_entry_code "$STAGE/pair-bridge" mountRelayField)"
submit="$(credential_entry_code "$STAGE/pair-bridge" submitRelayField)"
delivery="$(credential_entry_code "$STAGE/pair-bridge" deliverPendingRelayResult)"
if ! grep -Fq 'RelayEnrollmentPolicy.begin' <<<"$begin" \
        || ! grep -Fq 'mountRelayField' <<<"$fingerprint" \
        || ! grep -Fq 'mountRelayField' <<<"$code" \
        || ! grep -Fq 'SecurePairingField' <<<"$mount" \
        || ! grep -Fq 'RelayEnrollmentPolicy.mountField' <<<"$mount" \
        || ! grep -Fq 'nativeSubmitRelayFingerprint' <<<"$submit" \
        || ! grep -Fq 'nativeSubmitRelayCode' <<<"$submit" \
        || ! grep -Fq 'nativeImportedRelayEnrollment' <<<"$delivery"; then
    echo "Pairing-only Java artifact lacks exact guarded enrollment ABI." >&2
    exit 65
fi
echo "Pairing-only Java bridge compiled; Git credential entry remains off."
java -cp "$STAGE/tests:$STAGE/pair-bridge:$ANDROID_JAR" dev.agentrescue.mobile.RelayEnrollmentPolicyTest

bash "$HERE/test-auth-build-policy.sh"

python3 "$HERE/test-checkout-bridge-contract.py"

bash "$HERE/test-provider-build-policy.sh"
python3 "$HERE/test-provider-android-contract.py"

python3 "$HERE/check-provider-apk-payload.py" --self-test

python3 "$HERE/test-relay-android-contract.py"
