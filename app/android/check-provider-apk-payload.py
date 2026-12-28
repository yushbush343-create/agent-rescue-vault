#!/usr/bin/env python3
"""Fail closed on known provider host markers/key shapes in actual APK payloads.

This bounded byte scan is supplemental to the Cargo graph, desktop-only
module cfg and exact JNI inventory, not a general secret scanner. It never
prints matched values or payload contents.
"""
from pathlib import Path
import base64
import re
import sys
import tempfile
import zipfile

MAX_PAYLOAD = 256 * 1024 * 1024
HOST_MARKERS = (
    b"AGENT_RESCUE_BRIDGE_GITHUB_TOKEN", b"bridge-github-host", b"bridge_github_host",
    b"AuthorizedBridgeComment", b"BridgeCommentReview",
    b"OPENAI_API_KEY", b"api.openai.com", b"provider_openai_host",
    b"provider-openai-host", b"/v1/models", b"/v1/responses",
    b"probe-openai-models", b"generate-openai-text", b"preview-openai-text",
    b"execute-openai-text", b"provider_usage_receipt", b"provider-usage-receipt",
    b".provider-usage.json", b".provider-usage-key", b".provider-usage.lock",
    b"relay_session", b"relay_attempt_journal", b"relay_mock_backend", b"relay_provider_bridge", b"rescue-relay", b"rescue_relay",
    b".relay-attempts.json", b".relay-attempts-key", b".relay-attempts.lock",
    b"agent-rescue/relay-session-bearer/v1", b"agent-rescue/relay-attempt-journal/v1",
    b"agent-rescue/relay-retained-preview-binding/v1", b"LoopbackRelay", b"TlsLoopbackRelay", b"serve_mock_once",
    b"MockRelayBackend", b"approve_retained_text", b"RelayBearerHeader", b"RelaySessionBinding",
    b"HttpRelayRequest", b"RelayTransportError", b"loopback relay transport failure",
    b"loopback relay deadline exceeded", b"invalid bounded relay response",
    b"usage: rescue-relay demo", b"Mock-only local demo", b"Durable mock attempts verified:",
    b"tls_demo_cli", b"exercise_tls_mock_fixture", b"TlsMockSummary",
    b"--test-key-der", b"begin_provider_invocation",
    b"relay_pairing.rs", b"RelayPairingRegistry", b"PairingCancellation",
    b"OperatorTlsRelay", b"operator_tls", b"relay_enrollment_journal",
    b"RelayEnrollmentJournal", b".relay-enrollments",
    b"RelaySessionRevocationHandle", b"agent-rescue/relay-pairing-code/v1",
    b"PairingSessionRevocation", b"OperatorServeOutcome", b"operator_demo",
    b"exercise_operator_tls_fixture", b"OperatorMockSummary", b"demo-pairing-tls",
    b"operator_run", b"OperatorRunReview", b"AuthorizedOperatorRun",
    b"OperatorRunCancellation", b"OperatorRunSummary",
    b"operator_provisioning", b"OperatorProvisioningReview", b"ApprovedOperatorProvisioning",
    b"ProvisioningExportError", b"OperatorProvisioningSummary", b"exercise_operator_provisioning_fixture", b"demo-provisioning-tls",
    b"private_deployment", b"PrivateDeploymentPlan", b"PrivateRelayNetwork",
    b"PrivateOperatorRunReview", b"AuthorizedPrivateOperatorRun", b"review-private", b"private_preflight_cli",
    b"ApprovedPrivateDeployment", b"write_private_invitation", b"export-private",
    b"ProviderDispatchBridge", b"ProviderDispatchReview", b"PreparedProviderDispatch",
    b"ApprovedProviderDispatch", b"ProviderBudgetPolicy",
    b"Agent Rescue Loopback Test", b"Agent Rescue Test Root",
    b"Agent Rescue synthetic unrelated test CA", b"Agent Rescue Unrelated Test Root",
    b"-----BEGIN PRIVATE KEY-----", b"-----BEGIN RSA PRIVATE KEY-----",
    b"-----BEGIN EC PRIVATE KEY-----", b"-----BEGIN ENCRYPTED PRIVATE KEY-----",
    b"-----BEGIN OPENSSH PRIVATE KEY-----",
)
# Shared typed client route is safe *only* in an explicitly accepted client
# build. Current preview APKs never enable this option.
CLIENT_MARKERS = (
    b"relay_https_client", b"RelayClientBearer", b"ApprovedRelayEndpoint",
    b"agent-rescue/relay-https-endpoint/v1", b"/v1/relay", b"/v1/pair", b"relay_pairing_protocol", b"relay-pairing", b"relay_https_client::RelayPairingReview", b"agent-rescue/pair-consent/v1", b"RelayEnrollmentMetadata", b"ca_der_hex",
)
FIXTURE_ROOT = Path(__file__).resolve().parent.parent / "crates/rescue-relay/tests/fixtures"
FIXTURE_DIRS = (FIXTURE_ROOT / "tls",)
if (FIXTURE_ROOT / "private-deployment").is_dir():
    FIXTURE_DIRS += (FIXTURE_ROOT / "private-deployment",)
def fixture_signatures():
    signatures = []
    for directory in FIXTURE_DIRS:
        files = sorted(directory.glob("*.der"))
        if not files or (directory.name == "tls" and not any("key" in path.name for path in files)):
            raise SystemExit("Provider APK payload check failed: TLS fixture inventory unavailable")
        if directory.name == "private-deployment" and any("key" in path.name for path in files):
            raise SystemExit("Provider APK payload check failed: TLS fixture inventory unavailable")
        for path in files:
            if not path.is_file() or not 0 < path.stat().st_size <= 16 * 1024:
                raise SystemExit("Provider APK payload check failed: invalid TLS fixture")
            data = path.read_bytes()
            encoded = base64.b64encode(data)
            # DER and conventional PEM-body encoding. Never print either.
            chunks = [encoded[i:i+64] for i in range(0, len(encoded), 64)]
            # Portable enrollment metadata also uses canonical lower-hex
            # DER; reject both cases and UTF16LE variants in actual APK.
            der_hex = data.hex().encode("ascii")
            representations = (encoded, b"\n".join(chunks), b"\r\n".join(chunks),
                               der_hex, der_hex.upper())
            signatures.append(data)
            signatures.extend(representations)
            signatures.extend(value.decode("ascii").encode("utf-16-le") for value in representations)
    return tuple(signatures)

FIXTURE_SIGNATURES = fixture_signatures()

KEY_SHAPES = (
    re.compile(rb"(?<![A-Za-z0-9_-])sk[-_](?:(?:proj|svcacct|ant|or)-[A-Za-z0-9_-]{16,}|[A-Za-z0-9]{32,})", re.I),
    re.compile(rb"(?<![A-Za-z0-9_-])AIza[A-Za-z0-9_-]{35}"),
    re.compile(rb"(?<![A-Za-z0-9_-])(?:gh[pousr]_|github_pat_|glpat-|xox[abprs]-|xapp-)[A-Za-z0-9_-]{20,}", re.I),
    # Relay authority is an exact bearer header with 64 lowercase hex chars.
    # Do not reject generic headers, standalone digests or Git networking.
    re.compile(rb"(?<![A-Za-z0-9_])Bearer [0-9a-f]{64}(?![0-9A-Fa-f])", re.I),
    # A raw 32-hex string can be a request identifier, not a code. Reject
    # only explicitly labelled pairing secrets rather than all digests.
    re.compile(rb'(?<![A-Za-z0-9_])(?:pairing_code|pairing code)"?\s*[:=]\s*"?[0-9a-f]{32}(?![0-9a-f])', re.I),
)


def contains_key_shape(payload):
    if any(pattern.search(payload) for pattern in KEY_SHAPES):
        return True
    # Resource/DEX strings can be UTF-16. Inspect contiguous printable ASCII
    # runs in both byte orders, not arbitrary every-other-byte extraction
    # (which would invent false secrets across unrelated binary data).
    for encoding, shift in ((rb"(?:[ -~]\x00){16,}", 0), (rb"(?:\x00[ -~]){16,}", 1)):
        for match in re.finditer(encoding, payload):
            decoded = match.group()[shift::2]
            if any(pattern.search(decoded) for pattern in KEY_SHAPES):
                return True
    return False


def violation(payload, allow_client=False):
    lower = payload.lower()
    for marker in HOST_MARKERS + (() if allow_client else CLIENT_MARKERS):
        if marker.lower() in lower or marker.decode("ascii").lower().encode("utf-16-le") in lower:
            return "host provider/relay route or authority marker"
    if any(signature in payload for signature in FIXTURE_SIGNATURES):
        return "embedded TLS test fixture material"
    if contains_key_shape(payload):
        return "known provider/relay key shape"
    return None


def check_file(path, allow_client=False):
    if not path.is_file() or not 0 < path.stat().st_size <= MAX_PAYLOAD:
        raise SystemExit("Provider APK payload check failed: invalid payload size")
    with path.open("rb") as value:
        payload = value.read(MAX_PAYLOAD + 1)
    if not payload or len(payload) > MAX_PAYLOAD:
        raise SystemExit("Provider APK payload check failed: invalid payload size")
    reason = violation(payload, allow_client)
    if reason:
        raise SystemExit("Provider APK payload check failed: " + reason)


def check_apk(path, allow_client=False):
    # Inspect all actual uncompressed ZIP members, including resources and
    # future assets; never extract or print entry names. This is invoked on
    # the unsigned package, so the user's signing certificate is not scanned.
    try:
        with zipfile.ZipFile(path) as apk:
            entries = apk.infolist()
            if len(entries) > 4096 or len({entry.filename for entry in entries}) != len(entries):
                raise ValueError
            total = sum(entry.file_size for entry in entries)
            if total > MAX_PAYLOAD or not entries:
                raise ValueError
            for entry in entries:
                if entry.is_dir():
                    continue
                with apk.open(entry) as stream:
                    payload = stream.read(MAX_PAYLOAD + 1)
                if len(payload) != entry.file_size:
                    raise ValueError
                reason = violation(payload, allow_client)
                if reason:
                    raise SystemExit("Provider APK payload check failed: " + reason)
    except (OSError, ValueError, RuntimeError, zipfile.BadZipFile):
        raise SystemExit("Provider APK payload check failed: invalid archive")


def self_test():
    cases = [
        (b"PrivateDeploymentPlan", True),
        (b"private_deployment", True),
        (b"PrivateRelayNetwork", True),
        (b"PrivateOperatorRunReview", True),
        (b"review-private", True),
        (b"export-private", True),
        (b"ApprovedPrivateDeployment", True),
        (b"write_private_invitation", True),
        (b"dex\x00OpenAI profile disconnected\x00", False),
        (b"task-revision-metadata-only-status", False),
        (b"GitHub Basic authorization", False),
        (b"provider readiness / agent display name", False),
        (b"Backend relay readiness", False),
        (b"Local relay scope rehearsal", False),
        (b"Fixed synthetic scope review; no server contact or credential", False),
        (b"Host mock relay tested (not this device or live server)", False),
        (b"Authorization: Basic synthetic-test", False),
        (b"Bearer ", False),
        (b"review digest: " + b"a" * 64, False),
        (b"Authorization: Bearer " + b"a" * 64 + b"\x00", True),
        (b"relay_protocol project_id request_id review_digest status mock_usage", False),
        (b"Relay session not established; no network or token entry", False),
        (b"short sk-test-only label", False),
        (b"\x00sk-" + b"X" * 40 + b"\x00", True),
        (b"\x00sk-proj-" + b"X" * 30 + b"\x00", True),
        (b"\x00sk-ant-" + b"X" * 30 + b"\x00", True),
        (b"\x00sk-or-" + b"X" * 30 + b"\x00", True),
        (b"\x00AIza" + b"X" * 35 + b"\x00", True),
        (b"\x00sk_" + b"X" * 40 + b"\x00", True),
        (b"\x00GHU_" + b"X" * 30 + b"\x00", True),
        (b"\x00xapp-" + b"X" * 30 + b"\x00", True),
        (b"\x00glpat-" + b"X" * 30 + b"\x00", True),
        (b"\x00ghp_\x00sk-\x00xoxb-\x00", False),
    ]
    known_secrets = (
        b'{"pairing_code":"' + b"a" * 32 + b'"}',
        b"Pairing code: " + b"B" * 32,
        b"Bearer " + b"A" * 64,
        b"sk-proj-" + b"X" * 30,
    )
    for secret in known_secrets:
        cases.extend((encoded, True) for encoded in (
            secret, secret.decode("ascii").encode("utf-16-le"),
            secret.decode("ascii").encode("utf-16-be"),
        ))
    cases.append((b'request_id":"' + b"a" * 32 + b'"', False))
    for marker in HOST_MARKERS + CLIENT_MARKERS:
        cases.extend(((b"\x00" + marker + b"\x00", True),
                      (marker.decode("ascii").encode("utf-16-le"), True)))
    for payload, rejected in cases:
        if bool(violation(payload)) != rejected:
            raise SystemExit("Provider APK payload synthetic regression failed")
    for marker in CLIENT_MARKERS:
        if violation(marker, True):
            raise SystemExit("Provider APK safe-client marker rejected by optional client policy")
    for marker in HOST_MARKERS:
        if not violation(marker, True):
            raise SystemExit("Provider APK host marker accepted by optional client policy")
    for signature in FIXTURE_SIGNATURES:
        if not violation(signature, True):
            raise SystemExit("Provider APK fixture accepted by optional client policy")
    # Exercise actual file-reading/failure path on synthetic payloads only.
    checked = len(cases) + len(CLIENT_MARKERS) + len(HOST_MARKERS) + len(FIXTURE_SIGNATURES)
    with tempfile.TemporaryDirectory(prefix="provider-payload-test-") as stage:
        path = Path(stage) / "fixture.bin"
        path.write_bytes(b"offline provider display metadata")
        check_file(path)
        checked += 1
        for sample in (b"sk-" + b"X" * 40, b".provider-usage.json", b".relay-attempts-key",
                       b"agent-rescue/relay-session-bearer/v1", b"agent-rescue/relay-attempt-journal/v1",
    b"agent-rescue/relay-retained-preview-binding/v1", b"LoopbackRelay", b"TlsLoopbackRelay", b"serve_mock_once",
    b"MockRelayBackend", b"approve_retained_text", b"RelayBearerHeader", b"RelaySessionBinding",
    b"HttpRelayRequest", b"RelayTransportError", b"loopback relay transport failure",
    b"loopback relay deadline exceeded", b"invalid bounded relay response",
    b"usage: rescue-relay demo", b"Mock-only local demo", b"Durable mock attempts verified:", b""):
            path.write_bytes(sample)
            try:
                check_file(path)
            except SystemExit as error:
                if sample and sample.decode("ascii") in str(error):
                    raise SystemExit("Provider APK payload failure disclosed match")
                checked += 1
            else:
                raise SystemExit("Provider APK payload failed to reject synthetic file")
        archive = Path(stage) / "fixture.apk"
        with zipfile.ZipFile(archive, "w") as apk:
            apk.writestr("classes.dex", b"offline relay readiness")
        check_apk(archive)
        checked += 1
        for signature in FIXTURE_SIGNATURES:
            with zipfile.ZipFile(archive, "w") as apk:
                apk.writestr("classes.dex", b"offline relay readiness")
                apk.writestr("assets/synthetic-fixture", signature)
            try:
                check_apk(archive)
            except SystemExit:
                checked += 1
            else:
                raise SystemExit("Provider APK fixture asset accepted")
        with zipfile.ZipFile(archive, "w") as apk:
            apk.writestr("classes.dex", CLIENT_MARKERS[0])
        check_apk(archive, True)
        checked += 1
        for sample in HOST_MARKERS + FIXTURE_SIGNATURES + known_secrets:
            with zipfile.ZipFile(archive, "w") as apk:
                apk.writestr("classes.dex", CLIENT_MARKERS[0])
                apk.writestr("assets/synthetic-fixture", sample)
            try:
                check_apk(archive, True)
            except SystemExit:
                checked += 1
            else:
                raise SystemExit("Provider APK optional client accepted host or fixture content")
        path.unlink()
        try:
            check_file(path)
        except SystemExit:
            checked += 1
        else:
            raise SystemExit("Provider APK payload accepted missing file")
    print(f"Provider APK payload policy: {checked} cases passed")


if __name__ == "__main__":
    args = sys.argv[1:]
    allow_client = bool(args and args[0] == "--allow-relay-client")
    if allow_client:
        args = args[1:]
    if args == ["--self-test"] and not allow_client:
        self_test()
    elif len(args) == 2 and args[0] == "--apk":
        check_apk(Path(args[1]), allow_client)
        print("Provider APK all-member known-marker/key-shape check passed.")
    elif len(args) == 2 and not any(arg.startswith("--") for arg in args):
        for argument in args:
            check_file(Path(argument), allow_client)
        print("Provider APK known-marker/key-shape check passed for DEX and native library.")
    else:
        raise SystemExit("Usage: check-provider-apk-payload.py [--allow-relay-client] CLASSES_DEX NATIVE_SO | [--allow-relay-client] --apk UNSIGNED_APK | --self-test")
