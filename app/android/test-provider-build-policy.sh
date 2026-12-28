#!/usr/bin/env bash
# Synthetic graph and export inventories. No compilation, signing or API call.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$HERE/auth-build-policy.sh"
count=0
# Preview packages are intentionally side-by-side; the displayed QA
# release must agree with manifest version so users can distinguish them.
python3 - "$HERE/AndroidManifest.xml" <<'PYTHON'
import sys, xml.etree.ElementTree as ET
ns = "{http://schemas.android.com/apk/res/android}"
m = ET.parse(sys.argv[1]).getroot()
assert m.find("application").get(ns+"label") == "Agent Rescue QA" + m.get(ns+"versionCode")
PYTHON
count=$((count+1))
off_tree=$'rescue-android v0.1.0\n└── rescue-core feature "remote-https"'
on_tree="$off_tree"$'\n└── rescue-core feature "authenticated-git"'
apk_provider_host_verify_feature_tree "$off_tree"; count=$((count+1))
apk_provider_host_verify_feature_tree "$on_tree"; count=$((count+1))
# Pure relay protocol/capability metadata is not a host relay server.
apk_provider_host_verify_feature_tree "$off_tree"$'\n└── relay_protocol'; count=$((count+1))
apk_provider_host_verify_feature_tree "$on_tree"$'\n└── relay_protocol'; count=$((count+1))
for invalid in '' 'rescue-android' 'rescue-core'     "$off_tree"$'\n└── rescue-core feature "provider-openai-host"'     "$on_tree"$'\n└── rescue-core feature "provider_openai_host"' "$off_tree"$'\n└── provider_usage_receipt' \
    "$off_tree"$'\n└── rescue-core feature "bridge-github-host"' "$on_tree"$'\n└── bridge_github_host' \
    "$off_tree"$'\n└── rescue-relay v0.1.0' "$on_tree"$'\n└── rescue_relay' \
    "$off_tree"$'\n└── relay_session' "$on_tree"$'\n└── relay_attempt_journal' "$off_tree"$'\n└── relay_mock_backend' \
    "$off_tree"$'\n└── relay_provider_bridge' "$off_tree"$'\n└── rescue-core feature "relay-https-client"' \
    "$on_tree"$'\n└── rescue-android feature "relay-catalog-client"' \
    "$on_tree"$'\n└── rescue-relay feature "provider-openai-host"' \
    "$off_tree"$'\n└── rescue-core feature "relay-pairing"' "$on_tree"$'\n└── relay_pairing' \
    "$off_tree"$'\n└── operator_tls' "$off_tree"$'\n└── operator_run' "$off_tree"$'\n└── operator_provisioning' "$off_tree"$'\n└── relay_enrollment_journal' "$off_tree"$'\n└── private_deployment' "$off_tree"$'\n└── PrivateRelayNetwork'; do
    if apk_provider_host_verify_feature_tree "$invalid" 2>/dev/null; then exit 1; fi
    count=$((count+1))
done
prefix='Java_dev_agentrescue_mobile_RescueActivity_'
common=(nativeCreate nativeAction nativeConfiguration nativeDestroy nativeBack nativeResume
    nativeApprovedMarkdown nativeExportResult nativeImportedMarkdown nativeImportedGitIndex
    nativeImportedVaultSource nativeFetchPublicRemote nativePublicRemoteResult nativeFetchPublicTree
    nativePublicTreeResult nativeFetchPublicNote nativePublicNoteResult nativeRunPrivateCheckout
    nativePrivateCheckoutResult)
auth=(nativeFetchAuthenticatedGit nativeFetchAuthenticatedGitNote nativeAuthenticatedGitResult
    nativeDiscardAuthenticatedGitState)
off="$(printf '0001 T %s\n' "${common[@]/#/$prefix}")"
on="$off"$'\n'"$(printf '0002 T %s\n' "${auth[@]/#/$prefix}")"
apk_android_verify_jni_inventory 0 "$off"; count=$((count+1))
apk_android_verify_jni_inventory 1 "$on"; count=$((count+1))
apk_android_verify_jni_inventory 0 "$off"$'\n'"0003 T ${prefix}nativeDiscardAuthenticatedGitState"; count=$((count+1))
apk_android_verify_jni_inventory 1 "$on"$'\n0004 T ANativeActivity_onCreate'; count=$((count+1))
for extra in "${prefix}nativeProviderTransport" "${prefix}nativeOpenAI" "${prefix}nativeActionExtra"     "Java_other_Provider_nativeSend" "_ZNfoo_provider_openai_host_bar" "_ZNfoo_provider_usage_receipt_bar" \
    "${prefix}nativeBeginRelay" "${prefix}nativeRelayResult" \
    "_ZNfoo_relay_session_bar" "_ZNfoo_relay_attempt_journal_bar" "_ZNfoo_rescue_relay_bar" \
    "_ZNfoo_relay_mock_backend_bar" "_ZNfoo_relay_provider_bridge_bar" "_ZNfoo_relay_https_client_bar" "${prefix}nativeRelayScopePreview" "${prefix}nativeRelayAuth" "_ZNfoo_relay_pairing_bar" "_ZNfoo_operator_tls_bar" "_ZNfoo_operator_run_bar" "_ZNfoo_operator_provisioning_bar" "_ZNfoo_relay_enrollment_journal_bar" "_ZNfoo_private_deployment_bar" "_ZNfoo_PrivateOperatorRunReview_bar" "_ZNfoo_PrivateRelayNetwork_bar" "_ZNfoo_ApprovedPrivateDeployment_bar" "_ZNfoo_write_private_invitation_bar" "${prefix}nativeRedeemPairing"; do
    if apk_android_verify_jni_inventory 0 "$off"$'\n'"0004 T $extra" 2>/dev/null; then exit 1; fi
    if apk_android_verify_jni_inventory 1 "$on"$'\n'"0004 T $extra" 2>/dev/null; then exit 1; fi
    count=$((count+2))
done
if apk_android_verify_jni_inventory 0 "$on" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_android_verify_jni_inventory 1 "$off" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_android_verify_jni_inventory 0 "${off/nativeAction/nativeActionExtra}" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_android_verify_jni_inventory 1 "${on/nativeRunPrivateCheckout/nativeRunPrivateCheckoutExtra}" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_android_verify_jni_inventory 2 "$off" 2>/dev/null; then exit 1; fi; count=$((count+1))
# Positive pairing graph requires exact independently activated feature nodes.
pair_tree="$off_tree"$'\nrescue-android feature "relay-pairing-client"\nrescue-android feature "relay-catalog-client"\nrescue-core feature "relay-pairing-client"\nrescue-core feature "relay-pairing"\nrescue-core feature "relay-https-client"'
apk_provider_host_verify_feature_tree "$pair_tree" 1; count=$((count+1))
missing_feature="$(grep -vF 'rescue-core feature "relay-pairing-client"' <<<"$pair_tree")"
for invalid in "$off_tree" "$on_tree" "$missing_feature" "$pair_tree"$'\nrescue-core feature "provider-openai-host"' "$pair_tree"$'\nrescue-relay' "$pair_tree"$'\nrelay_enrollment_journal' "$pair_tree"$'\noperator_run' "$pair_tree"$'\nprivate_deployment' "$pair_tree"$'\nPrivateRelayNetwork' "$pair_tree"$'\nrescue-core feature "authenticated-git"'; do
    if apk_provider_host_verify_feature_tree "$invalid" 1 2>/dev/null; then exit 1; fi
    count=$((count+1))
done
if apk_provider_host_verify_feature_tree "$pair_tree" 0 2>/dev/null; then exit 1; fi; count=$((count+1))
pairing=(nativeImportedRelayEnrollment nativeSubmitRelayFingerprint nativeSubmitRelayCode)
pair="$off"$'\n'"$(printf '0003 T %s\n' "${pairing[@]/#/$prefix}")"
apk_android_verify_jni_inventory 0 "$pair" 1; count=$((count+1))
for invalid in "$off" "$on" "$pair"$'\n'"$on" "${pair/nativeSubmitRelayFingerprint/nativeSubmitRelayFingerprintExtra}" "$pair"$'\n0004 T _ZNfoo_relay_pairing_bar' "$pair"$'\n0004 T _ZNfoo_provider_openai_host_bar' "$pair"$'\n0004 T _ZNfoo_relay_enrollment_journal_bar' "$pair"$'\n0004 T Java_other_Provider_nativeSend'; do
    if apk_android_verify_jni_inventory 0 "$invalid" 1 2>/dev/null; then exit 1; fi
    count=$((count+1))
done
if apk_android_verify_jni_inventory 0 "$pair" 0 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_android_verify_jni_inventory 1 "$pair" 1 2>/dev/null; then exit 1; fi; count=$((count+1))
stage="$(mktemp -d)"
trap 'rm -rf -- "$stage"' EXIT
for mode in 0 1; do
    apk_relay_pair_configure "$mode"
    apk_relay_pair_write_java "$stage/RelayPairingBuildConfig.java"
    if [[ "$mode" == 1 ]]; then
        [[ "${APK_RELAY_PAIR_CARGO_ARGS[*]}" == "--features relay-pairing-client" ]]
        grep -Fq 'static final boolean ENABLED = true;' "$stage/RelayPairingBuildConfig.java"
    else
        [[ "${#APK_RELAY_PAIR_CARGO_ARGS[@]}" == 0 ]]
        grep -Fq 'static final boolean ENABLED = false;' "$stage/RelayPairingBuildConfig.java"
    fi
    count=$((count+1))
done
for invalid in '' 2 true --features; do
    if apk_relay_pair_configure "$invalid" 2>/dev/null; then exit 1; fi
    count=$((count+1))
done
printf 'Provider host exclusion build policy: %d cases passed\n' "$count"
