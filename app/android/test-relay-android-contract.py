#!/usr/bin/env python3
"""Host relay exclusion/source contract; no server, credentials or native IO."""
from pathlib import Path
import re
import tomllib

HERE = Path(__file__).resolve().parent
APP = HERE.parent
CORE_ROOT = APP / "crates/rescue-core"
CORE_LIB = (CORE_ROOT / "src/lib.rs").read_text()
CORE = tomllib.loads((CORE_ROOT / "Cargo.toml").read_text())
ANDROID = tomllib.loads((APP / "crates/rescue-android/Cargo.toml").read_text())
WORKSPACE = tomllib.loads((APP / "Cargo.toml").read_text())
JAVA = (HERE / "src/dev/agentrescue/mobile/RescueActivity.java").read_text()
LAYOUT = (HERE / "src/dev/agentrescue/mobile/LayoutPolicy.java").read_text()
BUILD = (HERE / "build-apk.sh").read_text()
ACCESSIBLE = (APP / "crates/rescue-android/src/ui/accessible.rs").read_text()
checked = 0


def require(ok, description):
    global checked
    if not ok:
        raise SystemExit("Relay Android contract failed: " + description)
    checked += 1


def compact(value):
    return re.sub(r"\s+", "", value)


def dependencies(manifest):
    # Include dev/build/target/aliases defensively; Android/core need no
    # dependency on a separate host server under any alias or edge.
    for table in ("dependencies", "dev-dependencies", "build-dependencies"):
        for name, value in manifest.get(table, {}).items():
            yield name
            if isinstance(value, dict):
                yield value.get("package", name)
    for target in manifest.get("target", {}).values():
        yield from dependencies(target)


host_feature = "provider-openai-host"
require("rescue-relay" not in set(dependencies(ANDROID)), "Android has no server crate dependency")
require("rescue-relay" not in set(dependencies(CORE)), "core has no server crate dependency")
require(set(ANDROID["features"]) == {"authenticated-git"}, "no relay Android transport feature")
core_features = CORE["features"]
seen = set()
todo = ["remote-https", "authenticated-git", "default"]
while todo:
    feature = todo.pop()
    if feature in seen:
        continue
    seen.add(feature)
    todo.extend(value for value in core_features.get(feature, []) if value in core_features)
require(host_feature not in seen, "Android reachable core features exclude relay host feature")

# These modules may land in parallel with the standalone Android policy.
# If present, both file and declaration must exist with exact desktop cfg.
for module in ("relay_session", "relay_attempt_journal", "relay_mock_backend"):
    path = CORE_ROOT / f"src/{module}.rs"
    declared = bool(re.search(r"\b(?:pub\s+)?mod\s+" + module + r"\s*;", CORE_LIB))
    require(declared == path.is_file(), module + " file/declaration consistency")
    if declared:
        cfg = ('#[cfg(all(feature="provider-openai-host",any(target_os="linux",'
               'target_os="windows",target_os="macos")))]pubmod' + module + ";")
        require(host_feature in core_features and cfg in compact(CORE_LIB).replace(",)", ")"),
                module + " desktop-only host gate")
    else:
        require(not declared, module + " absent from standalone Android base")

server_manifest = APP / "crates/rescue-relay/Cargo.toml"
member = "crates/rescue-relay" in WORKSPACE["workspace"]["members"]
require(member == server_manifest.is_file(), "relay server workspace package consistency")
if server_manifest.is_file():
    server = tomllib.loads(server_manifest.read_text())
    require(server["package"]["name"] == "rescue-relay", "separate host server package identity")
    server_features = server.get("features", {})
    if host_feature in server_features:
        require(set(server_features[host_feature]) == {
            "dep:rescue-core", "rescue-core/provider-openai-host", "dep:zeroize",
        }, "server auth route explicitly opt-in through host feature")
        require(host_feature not in server_features.get("default", []), "server auth transport not default")
        require("rescue-core" not in server.get("dependencies", {})
                and "zeroize" not in server.get("dependencies", {}),
                "server host auth dependencies not unconditional")
        found = {}
        for cfg, target in server.get("target", {}).items():
            deps = target.get("dependencies", {})
            for dep in ("rescue-core", "zeroize"):
                if dep in deps:
                    require(compact(cfg).startswith("cfg(any(")
                            and set(re.findall(r'target_os\s*=\s*"([^"]+)"', cfg))
                                == {"linux", "windows", "macos"}
                            and isinstance(deps[dep], dict) and deps[dep].get("optional") is True,
                            "server auth dependency optional and desktop-only")
                    found[dep] = True
        require(set(found) == {"rescue-core", "zeroize"}, "both server auth dependencies desktop-bound")
    else:
        require(host_feature not in server_features, "standalone server lacks auth route before integration")
else:
    require(not member, "no server dependency or package before host integration")

# A pure relay_protocol module may be linked as bounded wire metadata. Do
# not reject generic words such as relay/session/readiness or pure fields.
android_source = "\n".join(path.read_text() for path in (APP / "crates/rescue-android/src").rglob("*.rs"))
for marker in ("relay_session", "relay_attempt_journal", "relay_mock_backend", "rescue-relay", "rescue_relay",
               ".relay-attempts.json", ".relay-attempts-key", ".relay-attempts.lock",
               "agent-rescue/relay-session-bearer/v1", "agent-rescue/relay-attempt-journal/v1",
               "agent-rescue/relay-retained-preview-binding/v1", "/v1/relay", "LoopbackRelay", "serve_mock_once",
               "MockRelayBackend", "approve_retained_text"):
    require(marker not in android_source and marker not in JAVA,
            "Android has no host relay module/authority/filename route")
require("nativeBeginRelay" not in JAVA and "nativeRelayResult" not in JAVA,
        "no relay execution JNI")
layout = compact(LAYOUT)
require('case"Backendrelayreadiness":' in layout, "backend readiness secure root title")
require('backendRelayReadinessScreen(screen)||localRelayScopeRehearsalScreen(screen)||"Providerreadiness".equals(screen)' in layout,
        "backend readiness and local rehearsal deny all input")
require('case"Localrelayscoperehearsal":' in layout and '||localRelayScopeRehearsalScreen(title)' in layout,
        "local scope rehearsal secure transient root title")
require('||backendRelayReadinessScreen(title)' in layout, "backend readiness transient detachment")
require("ordinaryInputAllowed(pendingTitle,title,numeric,false)" in compact(JAVA)
        and "ordinaryInputAllowed(pendingTitle,title,false,true)" in compact(JAVA),
        "single-line and multiline inputs both use fail-closed policy")
# Once the controller title is integrated, ensure detached views get an
# actual safe replacement render rather than remaining blank after resume.
if '"Backend relay readiness"' in ACCESSIBLE:
    require('Screen::BackendRelayReadiness=>"Backendrelayreadiness"' in compact(ACCESSIBLE),
            "exact backend readiness title")
    for native in ("nativeResume", "nativeConfiguration"):
        start = ACCESSIBLE.index("fn Java_dev_agentrescue_mobile_RescueActivity_" + native)
        end = ACCESSIBLE.index("#[unsafe(no_mangle)]", start)
        body = compact(ACCESSIBLE[start:end])
        require(body.index("Screen::BackendRelayReadiness") < body.index("s.controller.close_profile_edit()")
                < body.index("render(env,&activity,s)"),
                native + " discards detached readiness before provider redraw")
else:
    require("BackendRelayReadiness" not in ACCESSIBLE, "standalone controller has no partial readiness title")
if '"Local relay scope rehearsal"' in ACCESSIBLE:
    source = compact(ACCESSIBLE)
    require('Screen::RelayScopeRehearsal=>"Localrelayscoperehearsal"' in source,
            "exact scope rehearsal title")
    require("Screen::RelayScopeRehearsal=>Command::CloseRelayScopeRehearsal" in source,
            "Back closes local rehearsal")
    require("ifscreen!=Screen::RelayScopeRehearsal{self.relay_rehearsal=None;}" in source,
            "leaving rehearsal discards synthetic typed preview")
    for native in ("nativeResume", "nativeConfiguration"):
        start = ACCESSIBLE.index("fn Java_dev_agentrescue_mobile_RescueActivity_" + native)
        end = ACCESSIBLE.index("#[unsafe(no_mangle)]", start)
        body = compact(ACCESSIBLE[start:end])
        require(body.index("Screen::RelayScopeRehearsal") < body.index("s.controller.close_profile_edit()")
                < body.index("render(env,&activity,s)"),
                native + " discards local rehearsal before provider redraw")
else:
    require("RelayScopeRehearsal" not in ACCESSIBLE, "standalone controller lacks partial rehearsal title")
require("apk_provider_host_verify_feature_tree" in BUILD and "apk_android_verify_jni_inventory" in BUILD
        and "check-provider-apk-payload.py" in BUILD, "packaging invokes graph, symbol and payload exclusion")
print(f"Relay Android source contract: {checked} cases passed")
