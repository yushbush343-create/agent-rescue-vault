#!/usr/bin/env python3
"""Host relay exclusion/source contract; no server, credentials or native IO."""
from pathlib import Path
import re
import tomllib
from itertools import permutations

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
# Exact synthetic host-controller integration dependency only. Do not
# exempt a target-specific normal/build edge, alias or broader target cfg.
android_manifest = tomllib.loads((APP / "crates/rescue-android/Cargo.toml").read_text())
host_dev = android_manifest.get("target", {}).get('cfg(not(target_os = "android"))', {}).get("dev-dependencies", {})
if "rescue-relay" in host_dev:
    require(host_dev.pop("rescue-relay") == {
        "path": "../rescue-relay", "features": ["provider-openai-host"]
    }, "exact non-Android test-only relay server fixture dependency")
require("rescue-relay" not in set(dependencies(android_manifest)), "Android has no other server crate dependency")
require("rescue-relay" not in set(dependencies(CORE)), "core has no server crate dependency")
require(set(ANDROID["features"]) in ({"authenticated-git"}, {"authenticated-git", "relay-catalog-client"},
                                          {"authenticated-git", "relay-catalog-client", "relay-pairing-client"}),
        "explicit optional client feature allowlist")
if "relay-pairing-client" in ANDROID["features"]:
    require(ANDROID["features"]["relay-pairing-client"] == ["relay-catalog-client", "rescue-core/relay-pairing-client", "dep:zeroize"],
            "optional pairing client contains only catalog and typed pairing dependencies")
if "relay-catalog-client" in ANDROID["features"]:
    require(ANDROID["features"]["relay-catalog-client"] == ["rescue-core/relay-https-client"],
            "optional catalog client has no host/server feature edge")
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
require("relay-pairing-client" not in seen, "ordinary and auth Git builds exclude pairing client")
require("relay-pairing" not in seen, "ordinary and auth Git builds exclude optional pairing")
require("relay-https-client" not in seen, "ordinary and auth Git builds exclude optional client")

# These modules may land in parallel with the standalone Android policy.
# If present, both file and declaration must exist with exact desktop cfg.
for module in ("relay_session", "relay_attempt_journal", "relay_mock_backend", "relay_provider_bridge"):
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

pairing_protocol = CORE_ROOT / "src/relay_pairing_protocol.rs"
if pairing_protocol.is_file():
    require('#[cfg(feature="relay-pairing")]pubmodrelay_pairing_protocol;'
            in compact(CORE_LIB).replace(",)", ")"),
            "pure pairing protocol independently gated")
for module in ("relay_pairing", "relay_enrollment_journal"):
    path = CORE_ROOT / f"src/{module}.rs"
    declared = bool(re.search(r"\b(?:pub\s+)?mod\s+" + module + r"\s*;", CORE_LIB))
    require(declared == path.is_file(), module + " file/declaration consistency")
    if declared:
        cfg = ('#[cfg(all(feature="provider-openai-host",feature="relay-pairing",'
               'any(target_os="linux",target_os="windows",target_os="macos")))]pubmod' + module + ';')
        require(cfg in compact(CORE_LIB).replace(",)", ")"),
                module + " host-only with explicit pairing feature")

pairing_client = CORE_ROOT / "src/relay_https_client/pairing.rs"
if pairing_client.is_file():
    client_root = compact((CORE_ROOT / "src/relay_https_client.rs").read_text())
    require('#[cfg(feature="relay-pairing-client")]modpairing;' in client_root
            and '#[cfg(feature="relay-pairing-client")]pubusepairing::*;' in client_root,
            "pairing client exclusively optional independent feature")
    client_source = compact(pairing_client.read_text())
    native_stage = pairing_client.parent / "pairing/native_staging.rs"
    if native_stage.is_file():
        native_stage_source = compact(native_stage.read_text())
        require("SocketAddr::V4(address)" in native_stage_source
                and "ip==Ipv4Addr::LOCALHOST||private" in native_stage_source
                and "ip.is_private()" in native_stage_source
                and "endpoint.server_name()!=ip.to_string()" in native_stage_source,
                "native pairing scope permits only exact local or private numeric IPv4")
        require("native_config(&RelayEnrollmentMetadata::parse(metadata)?)?" in native_stage_source
                and "validate_native_endpoint(self.endpoint())?" in native_stage_source,
                "native stage validates metadata and repeats validation before code-bearing review")
        picker_condition = compact(ACCESSIBLE)
        validation = picker_condition.index("NativePairingStaging::validate_metadata(bytes).is_err()")
        fingerprint = picker_condition.index("self.pairing_provision=Some(PairingProvisionState::Fingerprint", validation)
        require(validation < fingerprint, "private scope checked before fingerprint entry")
    require("pubstructReviewedRelayEnrollment(RelayEnrollmentConfig);" in client_source
            and "implRelayPairingReview{fnprepare(" in client_source
            and "self.endpoint.digest()!=expected_endpoint_digest||self.project!=expected_project" in client_source,
            "pairing review requires independently expected endpoint and project")
server_manifest = APP / "crates/rescue-relay/Cargo.toml"
member = "crates/rescue-relay" in WORKSPACE["workspace"]["members"]
require(member and server_manifest.is_file(), "relay server workspace package present")
server = tomllib.loads(server_manifest.read_text())
require(server["package"]["name"] == "rescue-relay", "separate host server package identity")
server_features = server.get("features", {})
demo = server_manifest.parent / "src/demo.rs"
server_main = server_manifest.parent / "src/main.rs"
require(demo.is_file() == server_main.is_file(), "demo module/executable consistency")
expected_edges = {"dep:rescue-core", "rescue-core/provider-openai-host", "dep:zeroize"}
expected_deps = {"rescue-core", "zeroize"}
tls = server_manifest.parent / "src/tls.rs"
if tls.is_file():
    expected_edges.add("dep:rustls")
    expected_deps.add("rustls")
if demo.is_file():
    expected_edges.add("dep:tempfile")
    expected_deps.add("tempfile")
    demo_main = compact(server_main.read_text()).replace(",)", ")")
    tls_demo = server_manifest.parent / "src/tls_demo.rs"
    tls_demo_cli = server_manifest.parent / "src/tls_demo_cli.rs"
    require(tls_demo.is_file() and tls_demo_cli.is_file(), "explicit TLS mock demo fixture modules")
    expected_edges.add("rescue-core/relay-https-client")
    demo_cfg = '#[cfg(all(feature="provider-openai-host",any(target_os="linux",target_os="macos")))]'
    require(demo_cfg + "moddemo;" in demo_main and demo_main.count(demo_cfg) >= 2,
            "host demo module and execution gated to opted-in Unix desktop")
    require(demo_cfg + "modtls_demo_cli;" in demo_main
            and demo_cfg + "{usestd::path::Path;returnmatchtls_demo_cli::run(" in demo_main,
            "TLS demo CLI and invocation gated to opted-in Unix desktop")
else:
    require(not demo.is_file(), "standalone baseline before host demo integration")
operator_source = server_manifest.parent / "src/operator_tls.rs"
if operator_source.is_file() and "RelayPairingRegistry" in operator_source.read_text():
    expected_edges.add("rescue-core/relay-pairing-client")
operator_run_path = server_manifest.parent / "src/operator_run.rs"
if operator_run_path.is_file():
    expected_edges.add("dep:libc")
    expected_deps.add("libc")
private_plan = server_manifest.parent / "src/private_deployment.rs"
if private_plan.is_file():
    expected_edges.update({"dep:serde", "dep:serde_json"})
    expected_deps.update({"serde", "serde_json"})
require(set(server_features.get(host_feature, [])) == expected_edges,
        "server auth and optional demo route explicitly opt-in through host feature")
require(host_feature not in server_features.get("default", []), "server auth transport not default")
require(not expected_deps.intersection(server.get("dependencies", {})),
        "server host auth/demo dependencies not unconditional")
found = {}
for cfg, target in server.get("target", {}).items():
    deps = target.get("dependencies", {})
    for dep in expected_deps:
        if dep in deps:
            require(compact(cfg).startswith("cfg(any(")
                    and set(re.findall(r'target_os\s*=\s*"([^"]+)"', cfg))
                        == ({"linux", "macos"} if dep == "libc" else {"linux", "windows", "macos"})
                    and isinstance(deps[dep], dict) and deps[dep].get("optional") is True,
                    "server auth/demo dependency optional and desktop-only")
            found[dep] = True
require(set(found) == expected_deps, "all server auth/demo dependencies desktop-bound")
server_lib = compact((server_manifest.parent / "src/lib.rs").read_text()).replace(",)", ")")
transport_cfg = '#[cfg(any(target_os="linux",target_os="macos",target_os="windows"))]'
require(transport_cfg + "modtransport;" in server_lib and transport_cfg + "pubusetransport::*;" in server_lib,
        "actual local TCP module and exports desktop-only")
if tls.is_file():
    tls_cfg = '#[cfg(all(feature="provider-openai-host",any(target_os="linux",target_os="macos",target_os="windows")))]'
    require(tls_cfg + "modtls;" in server_lib and tls_cfg + "pubusetls::*;" in server_lib,
            "TLS server module and exports are desktop-only host opt-in")
    require("TcpListener::bind((Ipv4Addr::LOCALHOST,0))" in compact(tls.read_text()),
            "TLS fixture listener is fixed numeric loopback")
require(demo_cfg + "modtls_demo;" in server_lib
        and demo_cfg + "pubusetls_demo::{TlsMockSummary,exercise_tls_mock_fixture};" in server_lib,
        "TLS demo fixture and exports gated to opted-in Unix desktop")
operator_tls = server_manifest.parent / "src/operator_tls.rs"
if operator_tls.is_file():
    require(tls_cfg + "modoperator_tls;" in server_lib,
            "operator TLS server remains desktop-only opt-in")
    require(tls_cfg + "pubuseoperator_tls" in server_lib,
            "operator TLS exports remain desktop-only opt-in")
    require("TlsLoopbackRelay::bind(" in compact(operator_tls.read_text())
            and "TcpListener::bind" not in operator_tls.read_text(),
            "operator TLS retains fixed loopback path; no raw socket binding")
operator_demo = server_manifest.parent / "src/operator_demo.rs"
if operator_demo.is_file():
    require(demo_cfg + "modoperator_demo;" in server_lib
            and demo_cfg + "pubuseoperator_demo::{OperatorMockSummary,exercise_operator_tls_fixture};" in server_lib,
            "operator pairing demo fixture and exports desktop-only opt-in")
    require('value=="demo-tls"||value=="demo-pairing-tls"' in demo_main
            and demo_cfg + "{usestd::path::Path;returnmatchtls_demo_cli::run(" in demo_main,
            "operator pairing demo CLI uses existing gated fixture dispatch")
operator_run = server_manifest.parent / "src/operator_run.rs"
if operator_run.is_file():
    require(demo_cfg + "modoperator_run;" in server_lib and demo_cfg + "pubuseoperator_run::{" in server_lib,
            "bounded private operator runner desktop-only opt-in")
    runner = operator_run.read_text().split("#[cfg(test)]", 1)[0]
    require("OperatorTlsRelay::bind(" in compact(runner) and "TcpListener::bind" not in runner,
            "operator runner retains explicit loopback bind; no raw socket binding")
    require("libc::O_NOFOLLOW" in runner and "libc::O_NONBLOCK" in runner,
            "private DER open rejects links and nonblocking special-file races")
    require("implFnOnce(PairingCodeTransfer)->std::result::Result<(),()>" in compact(runner),
            "runner transfers code only through explicit consuming private sink")
    require(not any(x in runner for x in ("println!", "eprintln!", "std::env::", "File::create", "fs::write")),
            "runner has no console/env or persistence route for secrets")
provisioning = server_manifest.parent / "src/operator_provisioning.rs"
if provisioning.is_file():
    require(demo_cfg + "modoperator_provisioning;" in server_lib
            and demo_cfg + "pubuseoperator_provisioning::{" in server_lib,
            "operator provisioning desktop-only opt-in")
    require('value=="demo-tls"||value=="demo-pairing-tls"||value=="demo-provisioning-tls"' in demo_main
            and 'ifargs[0]=="demo-provisioning-tls"{tls_demo_cli::DemoKind::Provisioning}' in demo_main
            and demo_cfg + "{usestd::path::Path;returnmatchtls_demo_cli::run(" in demo_main,
            "new provisioning CLI uses same explicit gated fixture entry point")
if private_plan.is_file():
    require(demo_cfg + "modprivate_deployment;" in server_lib
            and demo_cfg + "pubuseprivate_deployment" in server_lib,
            "private deployment review is Unix host-only")
    require("pubstructPrivateRelayNetwork" in compact(tls.read_text())
            and "pub(crate)fnbind_private(" in compact(tls.read_text())
            and "TcpListener::bind(network.local())" in compact(tls.read_text()),
            "private listener must consume typed private network; loopback unchanged")
    require("accept_reviewed_until(" in compact(tls.read_text())
            and "peer.ip()!=std::net::IpAddr::V4(reviewed_peer)" in compact((server_manifest.parent / "src/transport.rs").read_text()),
            "exact peer admitted before TLS dispatch")
transport = compact((server_manifest.parent / "src/transport.rs").read_text())
require("TcpListener::bind((Ipv4Addr::LOCALHOST,0))" in transport
        and '#[cfg(feature="provider-openai-host")]pubfnserve_mock_once(' in transport,
        "host local TCP and authenticated mock router gated")
require('("POST/v1/pairHTTP/1.1",RoutePolicy::OperatorTls)=>(HttpRoute::Pair,false)' in transport,
        "pair redemption only through explicit TLS operator route, no inbound bearer")
require("RelayBearer::from_header(value)" in transport
        and '#[cfg(feature="provider-openai-host")]ifname.eq_ignore_ascii_case("authorization")' in transport,
        "host bearer parse path remains behind feature")

# A pure relay_protocol module may be linked as bounded wire metadata. Do
# not reject generic words such as relay/session/readiness or pure fields.
# Any in-source synthetic TLS listener belongs only to the explicit
# accessible.rs #[cfg(test)] module; do not exempt other sources.
def production_source(path):
    text = path.read_text()
    if path.name == "accessible.rs" and "#[cfg(test)]\nmod tests {" in text:
        return text.split("#[cfg(test)]\nmod tests {", 1)[0]
    return text

android_source = "\n".join(production_source(path) for path in (APP / "crates/rescue-android/src").rglob("*.rs"))
for marker in ("relay_session", "relay_attempt_journal", "relay_mock_backend", "relay_provider_bridge", "rescue-relay", "rescue_relay",
               ".relay-attempts.json", ".relay-attempts-key", ".relay-attempts.lock",
               "agent-rescue/relay-session-bearer/v1", "agent-rescue/relay-attempt-journal/v1",
               "agent-rescue/relay-retained-preview-binding/v1", "LoopbackRelay", "TlsLoopbackRelay", "serve_mock_once",
               "MockRelayBackend", "approve_retained_text", "RelayBearerHeader", "RelaySessionBinding",
               "HttpRelayRequest", "RelayTransportError", "loopback relay transport failure",
               "loopback relay deadline exceeded", "invalid bounded relay response", "usage: rescue-relay demo",
               "Mock-only local demo", "Durable mock attempts verified:", "tls_demo_cli",
               "exercise_tls_mock_fixture", "TlsMockSummary", "--test-key-der", "begin_provider_invocation",
               "RelayPairingRegistry", "PairingCancellation", "OperatorTlsRelay", "operator_tls",
               "RelayEnrollmentJournal", "relay_enrollment_journal", ".relay-enrollments",
               "RelaySessionRevocationHandle", "agent-rescue/relay-pairing-code/v1",
               "PairingSessionRevocation", "OperatorServeOutcome", "operator_demo",
               "exercise_operator_tls_fixture", "OperatorMockSummary", "demo-pairing-tls",
               "operator_run", "OperatorRunReview", "AuthorizedOperatorRun", "OperatorRunCancellation", "OperatorRunSummary",
               "private_deployment", "PrivateDeploymentPlan", "PrivateRelayNetwork", "PrivateOperatorRunReview",
               "AuthorizedPrivateOperatorRun", "private_preflight_cli", "review-private", "ApprovedPrivateDeployment",
               "write_private_invitation", "export-private",
               "operator_provisioning", "OperatorProvisioningReview", "ApprovedOperatorProvisioning", "ProvisioningExportError",
               "OperatorProvisioningSummary", "exercise_operator_provisioning_fixture", "demo-provisioning-tls"):
    require(marker not in android_source and marker not in JAVA,
            "Android has no host relay module/authority/filename route")
require("nativeBeginRelay" not in JAVA and "nativeRelayResult" not in JAVA,
        "no relay execution JNI")
require("TcpListener" not in android_source and "TcpListener::bind" not in android_source
        and "ServerSocket" not in JAVA and "ServerSocketChannel" not in JAVA,
        "no Android local TCP listener implementation")
layout = compact(LAYOUT)
if "relayEnrollmentReviewScreen" in LAYOUT:
    helper = layout[layout.index("staticbooleanrelayEnrollmentReviewScreen("):layout.index("staticbooleanordinaryInputAllowed(")]
    for title in ("Reviewbackendconnection", "Backendcatalogobservation", "Reviewbackendpairing",
                  "Backendpairingobservation", "Reviewpairedcatalogread",
                  "Choosebackendenrollmentmetadata", "Verifybackendfingerprint", "Enterone-timepairingcode"):
        require(f'"{title}".equals(title)' in helper, "exact protected relay enrollment title")
    require("if(relayEnrollmentReviewScreen(title))returntrue;" in layout
            and "||relayEnrollmentReviewScreen(title);" in layout
            and "if(relayEnrollmentReviewScreen(screen)||" in layout,
            "relay enrollment reviews protected, detached and no generic input")
else:
    require('"Backend pairing observation"' not in ACCESSIBLE,
            "paired observation requires Java protection and lifecycle guard")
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
        require(body.index("Screen::BackendRelayReadiness") < body.index("s.controller.close_profile_edit()", body.index("Screen::BackendRelayReadiness"))
                < body.rindex("render(env,&activity,s)"),
                native + " discards detached readiness before provider redraw")
        if "relay-catalog-client" in ANDROID["features"]:
            require('#[cfg(feature="relay-catalog-client")]ifs.controller.screen==Screen::RelayCatalogObservation{s.controller.close_profile_edit();}' in body,
                    native + " explicitly discards optional catalog observation")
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
        require(body.index("Screen::RelayScopeRehearsal") < body.index("s.controller.close_profile_edit()", body.index("Screen::RelayScopeRehearsal"))
                < body.rindex("render(env,&activity,s)"),
                native + " discards local rehearsal before provider redraw")
else:
    require("RelayScopeRehearsal" not in ACCESSIBLE, "standalone controller lacks partial rehearsal title")
for title, following in (("BackendRelayReadiness", "RelayScopeRehearsal"),
                         ("RelayScopeRehearsal", "ProviderProfileKind")):
    # Match the renderer arm, not Back/title or lifecycle variants.
    start = ACCESSIBLE.index("Screen::" + title + " => {")
    end = ACCESSIBLE.index("Screen::" + following + " => {", start)
    body = compact(ACCESSIBLE[start:end])
    require(not any(marker in body for marker in ("p.input(", "p.context_input(", "Widget::Input", "Widget::CredentialFields")),
            title + " actual offline renderer has no input or credential widget")
source = compact(ACCESSIBLE)
if '"Choose backend enrollment metadata"' in ACCESSIBLE:
    for name, title, following in (
        ("RelayPairingMetadataSelection", "Choosebackendenrollmentmetadata", "RelayPairingFingerprint"),
        ("RelayPairingFingerprint", "Verifybackendfingerprint", "RelayPairingCode"),
        ("RelayPairingCode", "Enterone-timepairingcode", "RelayPairingObservation"),
    ):
        require(f'Screen::{name}=>"{title}"' in source,
                "exact enrollment stage title agrees with protected Java policy")
        start = ACCESSIBLE.index("Screen::" + name + " => {")
        end = ACCESSIBLE.index("Screen::" + following + " => {", start)
        body = compact(ACCESSIBLE[start:end])
        require(not any(x in body for x in ("p.input(", "p.context_input(", "Widget::Input", "Widget::CredentialFields")),
                "enrollment stage has no unrestricted action/input widget")
        if name != "RelayPairingMetadataSelection":
            widget = "PairingFingerprintField" if name == "RelayPairingFingerprint" else "PairingCodeField"
            require(f"Widget::{widget}{{request_id:*request," in body,
                    "masked enrollment widget holds only request token")
    for method in ("addPairingFingerprintField", "addPairingCodeField"):
        require(f'jni_str!("{method}"),jni_sig!("(J)V"),&[JValue::Long(request_id)]' in source,
                "native renderer passes request token only")
    require("!relayEnrollmentPending(session,lastRelayRequest)" in compact(JAVA)
            and "relayEnrollment.expectedPickerPause(session,lastRelayRequest)" in compact(JAVA)
            and "relayEnrollment.resumeAfterPicker(session,lastRelayRequest)" in compact(JAVA)
            and 'jni_str!("relayEnrollmentPending"),jni_sig!("(JJ)Z")' in source,
            "only exact pending picker survives its pause; ordinary background invalidates enrollment")
if '"Backend pairing observation"' in ACCESSIBLE:
    require('Screen::RelayPairingObservation=>"Backendpairingobservation"' in source
            and 'Screen::RelayPairedCatalogReview=>"Reviewpairedcatalogread"' in source,
            "exact paired observation and separate catalog review titles")
    for native in ("nativeResume", "nativeConfiguration"):
        start = ACCESSIBLE.index("fn Java_dev_agentrescue_mobile_RescueActivity_" + native)
        end = ACCESSIBLE.index("#[unsafe(no_mangle)]", start)
        body = compact(ACCESSIBLE[start:end])
        screen = "Screen::RelayPairingObservation|Screen::RelayPairedCatalogReview"
        require(screen in body
                and body.index(screen) < body.index("s.controller.close_profile_edit()", body.index(screen))
                < body.rindex("render(env,&activity,s)"),
                native + " discards paired capability before redraw")
require("apk_provider_host_verify_feature_tree" in BUILD and "apk_android_verify_jni_inventory" in BUILD
        and "check-provider-apk-payload.py" in BUILD, "packaging invokes graph, symbol and payload exclusion")
print(f"Relay Android source contract: {checked} cases passed")
