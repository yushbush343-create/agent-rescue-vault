# Sourced by build-apk.sh and test-policies.sh. No signing or I/O besides an
# explicitly requested generated Java source.
apk_auth_git_configure() {
    APK_AUTH_GIT_CARGO_ARGS=()
    case "$1" in
        0) APK_AUTH_GIT_JAVA_LITERAL=false ;;
        1) APK_AUTH_GIT_JAVA_LITERAL=true
           APK_AUTH_GIT_CARGO_ARGS=(--features authenticated-git) ;;
        *) echo "APK_AUTH_GIT must be 0 or 1." >&2; return 64 ;;
    esac
}

apk_auth_git_write_java() {
    case "${APK_AUTH_GIT_JAVA_LITERAL:-}" in
        true|false) ;;
        *) return 64 ;;
    esac
    printf '%s\n' \
        'package dev.agentrescue.mobile;' \
        'final class AuthGitBuildConfig {' \
        "    static final boolean ENABLED = ${APK_AUTH_GIT_JAVA_LITERAL};" \
        '    private AuthGitBuildConfig() {}' \
        '}' > "$1"
}

# Explicit third preview mode. Never infer opt-in from ambient Cargo flags.
apk_relay_pair_configure() {
    APK_RELAY_PAIR_CARGO_ARGS=()
    case "$1" in
        0) APK_RELAY_PAIR_JAVA_LITERAL=false ;;
        1) APK_RELAY_PAIR_JAVA_LITERAL=true
           APK_RELAY_PAIR_CARGO_ARGS=(--features relay-pairing-client) ;;
        *) echo "APK_RELAY_PAIR must be 0 or 1." >&2; return 64 ;;
    esac
}

apk_relay_pair_write_java() {
    case "${APK_RELAY_PAIR_JAVA_LITERAL:-}" in
        true|false) ;;
        *) return 64 ;;
    esac
    printf '%s\n' \
        'package dev.agentrescue.mobile;' \
        'final class RelayPairingBuildConfig {' \
        "    static final boolean ENABLED = ${APK_RELAY_PAIR_JAVA_LITERAL};" \
        '    private RelayPairingBuildConfig() {}' \
        '}' > "$1"
}

# Require exact authenticated read JNI exports when opt-in, none in default build.
# nm output includes the symbol name as the final whitespace-delimited field.
apk_auth_git_verify_symbols() {
    local enabled="$1" symbols="$2" names symbol present
    case "$enabled" in 0|1) ;; *) return 64 ;; esac
    names="$(awk 'NF {print $NF}' <<<"$symbols")"
    for symbol in nativeFetchAuthenticatedGit nativeFetchAuthenticatedGitNote nativeAuthenticatedGitResult; do
        present=0
        if grep -Fxq "Java_dev_agentrescue_mobile_RescueActivity_$symbol" <<<"$names"; then
            present=1
        fi
        if [[ "$present" != "$enabled" ]]; then
            echo "Unexpected authenticated Git JNI symbol inventory for APK_AUTH_GIT=$enabled: $symbol" >&2
            return 65
        fi
    done
    # Lifecycle discard may be an inert feature-off stub, but must exist in
    # every auth-enabled build so pause/rotation cannot leave a native result.
    if [[ "$enabled" == 1 ]] && ! grep -Fxq "Java_dev_agentrescue_mobile_RescueActivity_nativeDiscardAuthenticatedGitState" <<<"$names"; then
        echo "Missing authenticated Git lifecycle discard JNI symbol." >&2
        return 65
    fi
}

# Local private checkout is not the opt-in authenticated Git feature.
# Both APK variants require both exact token-only JNI exports.
apk_checkout_verify_symbols() {
    local symbols="$1" names symbol
    names="$(awk 'NF {print $NF}' <<<"$symbols")"
    for symbol in nativeRunPrivateCheckout nativePrivateCheckoutResult; do
        if ! grep -Fxq "Java_dev_agentrescue_mobile_RescueActivity_$symbol" <<<"$names"; then
            echo "Missing private checkout JNI symbol: $symbol" >&2
            return 65
        fi
    done
}

# Phase 5 provider transport is a host-only backend foundation. Inspect the
# actual Android target's resolved normal/build feature graph before packaging,
# in both ordinary and authenticated-Git variants.
apk_provider_host_verify_feature_tree() {
    local tree="$1" relay="${2:-0}"
    case "$relay" in 0|1) ;; *) return 64 ;; esac
    if ! grep -Fq 'rescue-android' <<<"$tree" || ! grep -Fq 'rescue-core' <<<"$tree"; then
        echo "Missing Android Cargo feature graph." >&2
        return 65
    fi
    if grep -Eiq 'bridge[-_]github[-_]host|provider[-_]openai[-_]host|provider[-_]usage[-_]receipt|relay[-_]session|relay[-_]attempt[-_]journal|relay[-_]mock[-_]backend|relay[-_]provider[-_]bridge|relay[-_]enrollment[-_]journal|operator[-_]tls|operator[-_]run|operator[-_]provisioning|private[-_]deployment|PrivateDeploymentPlan|ApprovedPrivateDeployment|write_private_invitation|PrivateRelayNetwork|PrivateOperatorRunReview|AuthorizedPrivateOperatorRun|rescue[-_]relay|RelayPairingRegistry|PairingCancellation|PairingSessionRevocation' <<<"$tree"; then
        echo "Host-only provider/relay transport must not be enabled for Android." >&2
        return 65
    fi
    if [[ "$relay" == 0 ]]; then
        if grep -Eiq 'relay[-_]https[-_]client|relay[-_]catalog[-_]client|relay[-_]pairing' <<<"$tree"; then
            echo "Optional relay client must be explicitly enabled." >&2
            return 65
        fi
    else
        # The caller appends the inverse normal/build graph to expose exact
        # enabled feature nodes, not only dependency package names.
        local feature
        for feature in 'rescue-android feature "relay-pairing-client"' 'rescue-android feature "relay-catalog-client"' 'rescue-core feature "relay-pairing-client"' 'rescue-core feature "relay-pairing"' 'rescue-core feature "relay-https-client"'; do
            grep -Fq "$feature" <<<"$tree" || { echo "Missing required reviewed relay client feature." >&2; return 65; }
        done
        if grep -Eiq 'relay_pairing($|[^[:alnum:]_])|authenticated[-_]git' <<<"$tree"; then
            echo "Unexpected pairing registry or authenticated Git feature." >&2
            return 65
        fi
    fi
}

# The APK has no provider-network JNI route. Require the exact existing Java
# bridge inventory, not substring matches; reject every unknown JNI export.
apk_android_verify_jni_inventory() {
    local enabled="$1" symbols="$2" relay="${3:-0}" names symbol name candidate allowed
    local prefix='Java_dev_agentrescue_mobile_RescueActivity_'
    local common=(nativeCreate nativeAction nativeConfiguration nativeDestroy nativeBack nativeResume
        nativeApprovedMarkdown nativeExportResult nativeImportedMarkdown nativeImportedGitIndex
        nativeImportedVaultSource nativeFetchPublicRemote nativePublicRemoteResult nativeFetchPublicTree
        nativePublicTreeResult nativeFetchPublicNote nativePublicNoteResult nativeRunPrivateCheckout
        nativePrivateCheckoutResult)
    local auth=(nativeFetchAuthenticatedGit nativeFetchAuthenticatedGitNote nativeAuthenticatedGitResult
        nativeDiscardAuthenticatedGitState)
    local pairing=(nativeImportedRelayEnrollment nativeSubmitRelayFingerprint nativeSubmitRelayCode)
    names="$(awk 'NF {print $NF}' <<<"$symbols")"
    case "$enabled:$relay" in 0:0|1:0|0:1) ;; *) return 64 ;; esac
    if grep -Eiq 'provider[-_]openai[-_]host|provider[-_]usage[-_]receipt|relay[-_]session|relay[-_]attempt[-_]journal|relay[-_]mock[-_]backend|relay[-_]provider[-_]bridge|relay[-_]enrollment[-_]journal|operator[-_]tls|operator[-_]run|operator[-_]provisioning|private[-_]deployment|PrivateDeploymentPlan|ApprovedPrivateDeployment|write_private_invitation|PrivateRelayNetwork|PrivateOperatorRunReview|AuthorizedPrivateOperatorRun|rescue[-_]relay|RelayPairingRegistry|PairingCancellation|PairingSessionRevocation' <<<"$names"; then
        echo "Host-only provider/relay transport symbol found in APK." >&2
        return 65
    fi
    if [[ "$relay" == 0 ]]; then
        if grep -Eiq 'relay[-_]https[-_]client|relay[-_]catalog[-_]client|relay[-_]pairing' <<<"$names"; then
            echo "Optional relay client symbol in unapproved APK." >&2
            return 65
        fi
    elif grep -Ei 'relay[-_]pairing' <<<"$names" | grep -Eiv 'relay[-_]pairing[-_](protocol|client)' >/dev/null; then
        echo "Host pairing registry symbol in optional client APK." >&2
        return 65
    fi
    for symbol in "${pairing[@]}"; do
        if grep -Fxq "$prefix$symbol" <<<"$names"; then
            [[ "$relay" == 1 ]] || return 65
        else
            [[ "$relay" == 0 ]] || return 65
        fi
    done
    for symbol in "${common[@]}"; do
        if ! grep -Fxq "$prefix$symbol" <<<"$names"; then
            echo "Missing required Android JNI symbol: $symbol" >&2
            return 65
        fi
    done
    while IFS= read -r name; do
        [[ "$name" == Java_* ]] || continue
        allowed=0
        for candidate in "${common[@]}" "${auth[@]}" "${pairing[@]}"; do
            if [[ "$name" == "$prefix$candidate" ]]; then allowed=1; break; fi
        done
        if [[ "$allowed" != 1 ]]; then
            echo "Unexpected JNI export in Android APK; provider/relay transport is host-only." >&2
            return 65
        fi
    done <<<"$names"
    apk_auth_git_verify_symbols "$enabled" "$symbols" || return
    apk_checkout_verify_symbols "$symbols"
}
