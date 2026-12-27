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


require(set(ANDROID["features"]) == {"authenticated-git"}, "explicit Android feature allowlist")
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

common = {
    "nativeCreate", "nativeAction", "nativeConfiguration", "nativeDestroy", "nativeBack", "nativeResume",
    "nativeApprovedMarkdown", "nativeExportResult", "nativeImportedMarkdown", "nativeImportedGitIndex",
    "nativeImportedVaultSource", "nativeFetchPublicRemote", "nativePublicRemoteResult", "nativeFetchPublicTree",
    "nativePublicTreeResult", "nativeFetchPublicNote", "nativePublicNoteResult", "nativeRunPrivateCheckout",
    "nativePrivateCheckoutResult", "nativeFetchAuthenticatedGit", "nativeFetchAuthenticatedGitNote",
    "nativeAuthenticatedGitResult", "nativeDiscardAuthenticatedGitState",
}
native_methods = set(re.findall(r"\bprivate\s+native\s+[\w\[\]]+\s+(\w+)\s*\(", JAVA))
require(native_methods == common, "exact Java bridge inventory; no provider JNI")
require("provider_openai_host" not in JAVA and "OPENAI_API_KEY" not in JAVA, "no host module or key env in Activity")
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
require(action.index("looksCredentialLikeProviderName(text)") < action.index("returntext.toString()"),
        "known credential paste guard before generic String")
require("providerProfileInput(displayedTitle)" in compact(between(JAVA, "private void clearPrivateMetadataInput(", "private String ordinaryActionValue(")),
        "profile metadata cleared on lifecycle/navigation")

build = compact(BUILD)
require(build.index("cargotree--locked-p rescue-android".replace(" ", ""))
        < build.index("apk_provider_host_verify_feature_tree")
        < build.index("cargobuild--locked-p rescue-android".replace(" ", "")),
        "resolved Android target graph checked before build")
require("--no-default-features" in compact(between(BUILD, "cargo tree", 'NATIVE=')),
        "Android build uses explicit no-default feature selection")
require(build.index("llvm-nm\"-D--defined-only") < build.index("apk_android_verify_jni_inventory"),
        "actual packaged native export inventory checked")
print(f"Provider Android source contract: {checked} cases passed")
