#!/usr/bin/env python3
"""Source/build boundary checks; no provider request or credential handling."""
from pathlib import Path
import re
import tomllib

HERE = Path(__file__).resolve().parent
APP = HERE.parent
JAVA = (HERE / "src/dev/agentrescue/mobile/RescueActivity.java").read_text()
BUILD = (HERE / "build-apk.sh").read_text()
ANDROID = tomllib.loads((APP / "crates/rescue-android/Cargo.toml").read_text())
CORE = tomllib.loads((APP / "crates/rescue-core/Cargo.toml").read_text())
CORE_LIB = (APP / "crates/rescue-core/src/lib.rs").read_text()
checked = 0


def require(ok, label):
    global checked
    if not ok:
        raise SystemExit("Provider Android contract failed: " + label)
    checked += 1


def compact(value):
    return re.sub(r"\s+", "", value)


def between(source, start, end):
    return source[source.index(start):source.index(end, source.index(start))]


require(set(ANDROID["features"]) in ({"authenticated-git"}, {"authenticated-git", "relay-catalog-client"},
                                          {"authenticated-git", "relay-catalog-client", "relay-pairing-client"}),
        "explicit Android feature allowlist")
if "relay-pairing-client" in ANDROID["features"]:
    require(ANDROID["features"]["relay-pairing-client"] == ["relay-catalog-client", "rescue-core/relay-pairing-client", "dep:zeroize"],
            "optional pairing client contains only catalog and typed pairing dependencies")
if "relay-catalog-client" in ANDROID["features"]:
    require(ANDROID["features"]["relay-catalog-client"] == ["rescue-core/relay-https-client"],
            "optional reviewed catalog client enables only typed HTTPS client")
require(ANDROID["features"]["authenticated-git"] == ["rescue-core/authenticated-git", "dep:zeroize"],
        "auth Git does not enable provider transport")
require(ANDROID["dependencies"]["rescue-core"]["features"] == ["remote-https"],
        "Android core dependency feature scope")
for target in ANDROID.get("target", {}).values():
    deps = target.get("dependencies", {})
    require("rescue-core" not in deps, "no target-specific hidden core feature override")

host = "provider-openai-host"
core_features = CORE["features"]
require(host not in core_features.get("default", []), "host feature never default")
# Ensure reachable existing core feature edges cannot enable the host adapter.
seen = set()
todo = ["remote-https", "authenticated-git", "default"]
while todo:
    feature = todo.pop()
    if feature in seen:
        continue
    seen.add(feature)
    todo.extend(value for value in core_features.get(feature, []) if value in core_features)
require(host not in seen, "core feature graph excludes host adapter")
require("relay-pairing-client" not in seen, "ordinary/auth Git graph excludes pairing client")
require("relay-pairing" not in seen, "ordinary/auth Git graph excludes optional pairing")
require("relay-https-client" not in seen, "ordinary/auth Git feature graph excludes optional relay client")
client = "relay-https-client"
require(client in core_features and set(core_features[client]) == {"dep:rustls", "dep:zeroize", "dep:log"},
        "safe typed HTTPS client has no host provider/server dependency")
if "relay-pairing" in core_features:
    require(set(core_features["relay-pairing"]) == {"dep:zeroize"},
            "pairing protocol dependency has no host authority or provider transport")
if "relay-pairing-client" in core_features:
    require(set(core_features["relay-pairing-client"]) == {"relay-pairing", "relay-https-client"},
            "pairing client has only typed protocol and HTTPS dependencies")
client_seen = set()
client_todo = [client, "relay-pairing-client", "remote-https", "authenticated-git", "default"]
while client_todo:
    feature = client_todo.pop()
    if feature in client_seen:
        continue
    client_seen.add(feature)
    client_todo.extend(value for value in core_features.get(feature, []) if value in core_features)
require(host not in client_seen, "optional client closure excludes host feature")
client_source = (APP / "crates/rescue-core/src/relay_https_client.rs").read_text().split("#[cfg(test)]", 1)[0]
require("include_bytes!" not in client_source and "include_str!" not in client_source
        and "PrivateKeyDer" not in client_source and "ServerConfig" not in client_source
        and "with_no_client_auth()" in client_source,
        "typed client production code embeds no test keys or TLS server configuration")
require("RootCertStore::empty()" in client_source and ".with_root_certificates(roots)" in client_source
        and ".dangerous()" not in client_source and "set_certificate_verifier" not in client_source
        and "log::STATIC_MAX_LEVEL != log::LevelFilter::Off" in client_source,
        "typed client keeps reviewed CA validation and statically disabled logging")
require('#[cfg(feature="relay-https-client")]pubmodrelay_https_client;'
        in compact(CORE_LIB).replace(",)", ")"), "optional client module has independent feature gate")
for module_name in ("relay_session", "relay_attempt_journal", "relay_mock_backend", "relay_provider_bridge"):
    module_cfg = '#[cfg(all(feature="provider-openai-host",any(target_os="linux",target_os="windows",target_os="macos")))]pubmod' + module_name + ';'
    require(module_cfg in compact(CORE_LIB).replace(",)", ")"), "host relay authority desktop-only module")
    require((APP / "crates/rescue-core/src" / (module_name + ".rs")).is_file(), "host relay authority file exists")
module = APP / "crates/rescue-core/src/provider_openai_host.rs"
declared = bool(re.search(r"\b(?:pub\s+)?mod\s+provider_openai_host\s*;", CORE_LIB))
# Standalone Android contract can be developed before the host module lands.
# Once any part exists, require the explicit feature and desktop OS allowlist.
require((host in core_features) == declared == module.is_file(), "host module/feature consistency")
if declared:
    cfg = '#[cfg(all(feature="provider-openai-host",any(target_os="linux",target_os="windows",target_os="macos")))]pubmodprovider_openai_host;'
    # Rustfmt may leave trailing commas in the multi-line cfg.
    require(cfg in compact(CORE_LIB).replace(",)", ")"), "host provider module desktop-only cfg")
else:
    require(not declared, "no host provider module in standalone Android base")

# The response/text SDK code is a child of the same desktop-only module;
# Android may display provider labels but may not import host transport.
response_child = module.parent / "provider_openai_host/text.rs"
if response_child.is_file():
    require(declared and bool(re.search(r"\bmod\s+text\s*;", module.read_text())),
            "host response implementation stays inside desktop-only provider module")
else:
    require(not response_child.is_file(), "no standalone response child before host integration")
receipt = module.parent / "provider_usage_receipt.rs"
receipt_declared = bool(re.search(r"\b(?:pub\s+)?mod\s+provider_usage_receipt\s*;", CORE_LIB))
require(receipt_declared == receipt.is_file(), "host receipt module/file consistency")
if receipt_declared:
    receipt_cfg = '#[cfg(all(feature="provider-openai-host",any(target_os="linux",target_os="windows",target_os="macos")))]pubmodprovider_usage_receipt;'
    require(declared and receipt_cfg in compact(CORE_LIB).replace(",)", ")"),
            "usage receipt is independently desktop-only under host feature")
else:
    require(not receipt_declared, "no receipt module before host integration")
android_rust = "\n".join(path.read_text() for path in (APP / "crates/rescue-android/src").rglob("*.rs"))
for marker in ("provider_openai_host", "provider_usage_receipt", ".provider-usage.json",
               ".provider-usage-key", ".provider-usage.lock", "OPENAI_API_KEY", "api.openai.com",
               "/v1/responses", "/v1/models", "probe-openai-models", "generate-openai-text",
               "relay_session", "relay_attempt_journal", "relay_mock_backend", "relay_provider_bridge",
               ".relay-attempts.json", ".relay-attempts-key", "TlsLoopbackRelay",
               "preview-openai-text", "execute-openai-text"):
    require(marker not in android_rust and marker not in JAVA, "no host adapter/endpoint/key route in Android")
require("provider_openai_host/text.rs" not in CORE_LIB
        and "provider_openai_host::text" not in CORE_LIB,
        "no alternate unguarded host response module")

common = {
    "nativeCreate", "nativeAction", "nativeConfiguration", "nativeDestroy", "nativeBack", "nativeResume",
    "nativeApprovedMarkdown", "nativeExportResult", "nativeImportedMarkdown", "nativeImportedGitIndex",
    "nativeImportedVaultSource", "nativeFetchPublicRemote", "nativePublicRemoteResult", "nativeFetchPublicTree",
    "nativePublicTreeResult", "nativeFetchPublicNote", "nativePublicNoteResult", "nativeRunPrivateCheckout",
    "nativePrivateCheckoutResult", "nativeFetchAuthenticatedGit", "nativeFetchAuthenticatedGitNote",
    "nativeAuthenticatedGitResult", "nativeDiscardAuthenticatedGitState",
    "nativeImportedRelayEnrollment", "nativeSubmitRelayFingerprint", "nativeSubmitRelayCode",
}
native_methods = set(re.findall(r"\bprivate\s+native\s+[\w\[\]]+\s+(\w+)\s*\(", JAVA))
require(native_methods == common, "exact Java bridge inventory; no provider JNI")
for signature in (
    r"private\s+native\s+void\s+nativeImportedRelayEnrollment\s*\(\s*long\s+\w+\s*,\s*long\s+\w+\s*,\s*byte\s*\[\]\s*\w+\s*,\s*int\s+\w+\s*\)",
    r"private\s+native\s+void\s+nativeSubmitRelayFingerprint\s*\(\s*long\s+\w+\s*,\s*long\s+\w+\s*,\s*byte\s*\[\]\s*\w+\s*\)",
    r"private\s+native\s+void\s+nativeSubmitRelayCode\s*\(\s*long\s+\w+\s*,\s*long\s+\w+\s*,\s*byte\s*\[\]\s*\w+\s*\)",
):
    require(re.search(signature, JAVA), "exact bounded enrollment JNI byte-array ABI")
require("provider_openai_host" not in JAVA and "OPENAI_API_KEY" not in JAVA, "no host module or key env in Activity")
pairing_field = (HERE / "src/dev/agentrescue/mobile/SecurePairingField.java").read_text()
field = compact(pairing_field)
require(all(marker in field for marker in ("FLAG_SECURE", "TYPE_TEXT_VARIATION_PASSWORD",
            "TYPE_TEXT_FLAG_NO_SUGGESTIONS", "IME_FLAG_NO_PERSONALIZED_LEARNING",
            "setFreezesText(false)", "setSaveEnabled(false)", "setSaveFromParentEnabled(false)",
            "IMPORTANT_FOR_AUTOFILL_NO", "IMPORTANT_FOR_CONTENT_CAPTURE_NO", "setLongClickable(false)")),
        "pairing input is masked and does not participate in persisted UI state/autofill/capture")
require("exactHex(current.getText(),size)" in field and "RelayEnrollmentPolicy.wipe(result)" in field
        and "e.clear()" in field and ".toString(" not in field and "getClipboard" not in field,
        "pairing input consumes bounded bytes and clears without generic String/clipboard")
require("staticfinalclassEntryextendsEditText" in field
        and all(marker in field for marker in (
            "onTextContextMenuItem(intid){returnfalse;}",
            "onKeyShortcut(intkeyCode,KeyEventevent){returntrue;}",
            "onDragEvent(DragEventevent){returnfalse;}",
            "performContextMenuAction(intid){returnfalse;}",
            "commitContent(InputContentInfoinfo,intflags,Bundleopts){returnfalse;}",
        )),
        "dedicated masked pairing field blocks clipboard, shortcut, drag and IME content routes")
submit_pairing = compact(between(JAVA, "private void submitRelayField(", "private void clearRelayField("))
require("RelayPairingBuildConfig.ENABLED" in submit_pairing and "consumeField(ticket,session)" in submit_pairing
        and "field.consume()" in submit_pairing and "finally{RelayEnrollmentPolicy.wipe(bytes);}" in submit_pairing
        and "nativeAction(" not in submit_pairing,
        "pairing secrets only through dedicated one-shot byte-array callbacks")
for callback in ("nativeSubmitRelayFingerprint", "nativeSubmitRelayCode"):
    require(JAVA.count(callback + "(") == 2 and callback + "(" in submit_pairing,
            "dedicated pairing callback only declared and invoked from masked field")
require("staticfinalbooleanENABLED=false;" in compact(
    (HERE / "src/dev/agentrescue/mobile/RelayPairingBuildConfig.java").read_text()),
        "checked-in Java pairing build flag defaults off")

input_method = compact(between(JAVA, "private void addInput(", "private void addContextInput("))
require(input_method.index("ordinaryInputAllowed(") < input_method.index("newEditText("),
        "provider fields fail closed before widget creation")
require("providerProfileInput(pendingTitle)" in input_method and "privateDraftFilter(title)" in input_method,
        "profile name whole-edit filter")
require("setText(LayoutPolicy.providerProfileInput(pendingTitle)?\"\"" in input_method,
        "profile name cannot be restored from Java draft")
multi_method = compact(between(JAVA, "private void addContextInput(", "private void addButton("))
require(multi_method.index("ordinaryInputAllowed(") < multi_method.index("newEditText("),
        "provider multiline input denied before widget creation")
action = compact(between(JAVA, "private String ordinaryActionValue(", "private void addRow("))
require('if(relayFieldTicket!=null||LayoutPolicy.relayEnrollmentReviewScreen(displayedTitle)||LayoutPolicy.relayEnrollmentReviewScreen(pendingTitle))return"";' in action
        and action.index("relayFieldTicket!=null") < action.index("input.getText()"),
        "generic action rejects pairing/metadata screens before reading ordinary input")

require(action.index("looksCredentialLikeProviderName(text)") < action.index("returntext.toString()")
        and action.index("looksCredentialLikeProviderProfileLabel(text)") < action.index("returntext.toString()"),
        "known credential and profile segment guard before generic String")
require("fitsProviderProfileLabelReplacement(" in compact(between(JAVA, "private InputFilter privateDraftFilter(", "private void configurePrivateMetadataInput(")),
        "profile label whole-edit ASCII/segment filter")
require("providerProfileInput(displayedTitle)" in compact(between(JAVA, "private void clearPrivateMetadataInput(", "private String ordinaryActionValue(")),
        "profile metadata cleared on lifecycle/navigation")

accessible = (APP / "crates/rescue-android/src/ui/accessible.rs").read_text()
for callback in ("nativeImportedRelayEnrollment", "nativeSubmitRelayFingerprint", "nativeSubmitRelayCode"):
    declaration = '#[cfg(feature="relay-pairing-client")]#[unsafe(no_mangle)]pubextern"system"fnJava_dev_agentrescue_mobile_RescueActivity_' + callback
    require(declaration in compact(accessible), "enrollment JNI export only in explicit pairing feature")
for native in ("nativeResume", "nativeConfiguration"):
    start = accessible.index("fn Java_dev_agentrescue_mobile_RescueActivity_" + native)
    end = accessible.index("#[unsafe(no_mangle)]", start)
    body = compact(accessible[start:end])
    require(all(screen in body for screen in
                ("Screen::ProviderRegistration", "Screen::ProviderProfileKind",
                 "Screen::ProviderProfileRegistration", "Screen::ProviderProfileRemoval"))
            and body.index("s.controller.close_profile_edit()") < body.rindex("render(env,&activity,s)"),
            native + " retires profile draft before redraw")
close = compact(between(accessible, "fn close_profile_edit(", "fn apply("))
require(close.index("choose_screen(Screen::ProviderReadiness)") < close.index("refresh_provider_profiles()"),
        "close metadata draft to refreshed readiness")
click = compact(between(JAVA, "private View.OnClickListener click(final int action,final boolean reviewPageControl)", "private void clearPrivateMetadataInput("))
require(click.index("canDispatchMountedAction(authForeground,actionRoot==root,view.isAttachedToWindow(),session)")
        < click.index("nativeAction(session,action,ordinaryActionValue())"),
        "stale mounted provider action cannot target replacement screen")
lifecycle = compact(between(JAVA, "private void clearTransientLifecycleState(", "private void postAuthenticatedStatus("))
require("LayoutPolicy.detachTransientReview(displayedTitle)" in lifecycle
        and "root.removeAllViews()" in lifecycle, "transient provider root detached on OS lifecycle")

build = compact(BUILD)
require(build.index("cargotree--locked-p rescue-android".replace(" ", ""))
        < build.index("apk_provider_host_verify_feature_tree")
        < build.index("cargobuild--locked-p rescue-android".replace(" ", "")),
        "resolved Android target graph checked before build")
require("--no-default-features" in compact(between(BUILD, "cargo tree", 'NATIVE=')),
        "Android build uses explicit no-default feature selection")
require(build.index("llvm-nm\"-D--defined-only") < build.index("apk_android_verify_jni_inventory"),
        "actual packaged native export inventory checked")
require(build.index("apk_android_verify_jni_inventory")
        < build.index("check-provider-apk-payload.py")
        < build.index('apksigner"sign'),
        "actual DEX/native provider marker check before signing")
require(build.index('check-provider-apk-payload.py""${APK_PAYLOAD_ARGS[@]}"--apk"$STAGE/unsigned.apk"')
        < build.index('apksigner"sign'),
        "all unsigned APK members checked before signing")
require('apk_relay_pair_configure"$APK_RELAY_PAIR"' in build
        and 'apk_relay_pair_write_java"$STAGE/RelayPairingBuildConfig.java"' in build
        and 'if[["$APK_AUTH_GIT:$APK_RELAY_PAIR"==1:1]]' in build
        and 'if[["$APK_RELAY_PAIR"==1]];thenAPK_PAYLOAD_ARGS=(--allow-relay-client);fi' in build,
        "explicit independent pairing APK option only")
require('apk_provider_host_verify_feature_tree"$FEATURE_TREE"' in build and '"$CORE_FEATURE_TREE""$APK_RELAY_PAIR"' in build
        and 'apk_android_verify_jni_inventory"$APK_AUTH_GIT""$SYMBOLS""$APK_RELAY_PAIR"' in build,
        "paired artifact feature and JNI inventory checked with mode")
require('check-provider-apk-payload.py""${APK_PAYLOAD_ARGS[@]}""$STAGE/dex/classes.dex"' in build,
        "actual DEX/native marker scan receives exact mode")
print(f"Provider Android source contract: {checked} cases passed")
