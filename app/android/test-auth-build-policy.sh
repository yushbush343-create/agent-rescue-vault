#!/usr/bin/env bash
set -euo pipefail
umask 077
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$HERE/auth-build-policy.sh"
stage="$(mktemp -d "${TMPDIR:-/tmp}/auth-build-policy.XXXXXX")"
trap 'rm -rf -- "$stage"' EXIT
count=0
apk_auth_git_configure 0
[[ "${APK_AUTH_GIT_JAVA_LITERAL}" == false && "${#APK_AUTH_GIT_CARGO_ARGS[@]}" == 0 ]]; count=$((count+1))
apk_auth_git_write_java "$stage/AuthGitBuildConfig.java"
grep -Fq 'ENABLED = false;' "$stage/AuthGitBuildConfig.java"; count=$((count+1))
apk_auth_git_configure 1
[[ "${APK_AUTH_GIT_JAVA_LITERAL}" == true && "${APK_AUTH_GIT_CARGO_ARGS[*]}" == '--features authenticated-git' ]]; count=$((count+1))
apk_auth_git_write_java "$stage/AuthGitBuildConfig.java"
grep -Fq 'ENABLED = true;' "$stage/AuthGitBuildConfig.java"; count=$((count+1))
if apk_auth_git_configure yes 2>/dev/null; then exit 1; fi; count=$((count+1))
off='0000 T Java_dev_agentrescue_mobile_RescueActivity_nativeCreate'
fetch='0001 T Java_dev_agentrescue_mobile_RescueActivity_nativeFetchAuthenticatedGit'
result='0002 T Java_dev_agentrescue_mobile_RescueActivity_nativeAuthenticatedGitResult'
discard='0003 T Java_dev_agentrescue_mobile_RescueActivity_nativeDiscardAuthenticatedGitState'
note='0004 T Java_dev_agentrescue_mobile_RescueActivity_nativeFetchAuthenticatedGitNote'
both="$off"$'\n'"$fetch"$'\n'"$result"$'\n'"$discard"$'\n'"$note"
apk_auth_git_verify_symbols 0 "$off"; count=$((count+1))
apk_auth_git_verify_symbols 0 "$off"$'\n'"$discard"; count=$((count+1))
apk_auth_git_verify_symbols 1 "$both"; count=$((count+1))
if apk_auth_git_verify_symbols 0 "$both" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_auth_git_verify_symbols 1 "$off" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_auth_git_verify_symbols 1 "$fetch" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_auth_git_verify_symbols 1 "$fetch"$'\n'"$result" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_auth_git_verify_symbols 1 "$fetch"$'\n'"${result}Extra" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_auth_git_verify_symbols 0 "$result" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_auth_git_verify_symbols 2 "$both" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_auth_git_verify_symbols 1 "$off"$'\n'"$fetch"$'\n'"$result"$'\n'"$discard" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_auth_git_verify_symbols 0 "$note" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_auth_git_verify_symbols 1 "$off"$'\n'"$fetch"$'\n'"$result"$'\n'"$note" 2>/dev/null; then exit 1; fi; count=$((count+1))
checkout_run='0005 T Java_dev_agentrescue_mobile_RescueActivity_nativeRunPrivateCheckout'
checkout_result='0006 T Java_dev_agentrescue_mobile_RescueActivity_nativePrivateCheckoutResult'
checkout="$checkout_run"$'\n'"$checkout_result"
apk_checkout_verify_symbols "$off"$'\n'"$checkout"; count=$((count+1))
apk_checkout_verify_symbols "$both"$'\n'"$checkout"; count=$((count+1))
if apk_checkout_verify_symbols "$off" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_checkout_verify_symbols "$checkout_run" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_checkout_verify_symbols "$checkout_result" 2>/dev/null; then exit 1; fi; count=$((count+1))
if apk_checkout_verify_symbols "$checkout_run"$'\n'"${checkout_result}Extra" 2>/dev/null; then exit 1; fi; count=$((count+1))
printf 'Authenticated Git build policy: %d cases passed\n' "$count"
