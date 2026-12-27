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
