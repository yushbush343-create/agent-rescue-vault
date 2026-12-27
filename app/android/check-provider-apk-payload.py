#!/usr/bin/env python3
"""Fail closed on known provider host markers/key shapes in actual APK payloads.

This bounded byte scan is supplemental to the Cargo graph, desktop-only
module cfg and exact JNI inventory, not a general secret scanner. It never
prints matched values or payload contents.
"""
from pathlib import Path
import re
import sys
import tempfile

MAX_PAYLOAD = 256 * 1024 * 1024
HOST_MARKERS = (
    b"OPENAI_API_KEY", b"api.openai.com", b"provider_openai_host",
    b"provider-openai-host", b"/v1/models", b"/v1/responses",
    b"probe-openai-models", b"generate-openai-text", b"preview-openai-text",
    b"execute-openai-text", b"provider_usage_receipt", b"provider-usage-receipt",
    b".provider-usage.json", b".provider-usage-key", b".provider-usage.lock",
    b"relay_session", b"relay_attempt_journal", b"relay_mock_backend", b"rescue-relay", b"rescue_relay",
    b".relay-attempts.json", b".relay-attempts-key", b".relay-attempts.lock",
    b"agent-rescue/relay-session-bearer/v1", b"agent-rescue/relay-attempt-journal/v1",
    b"agent-rescue/relay-retained-preview-binding/v1", b"/v1/relay", b"LoopbackRelay", b"serve_mock_once",
    b"MockRelayBackend", b"approve_retained_text", b"RelayBearerHeader", b"RelaySessionBinding",
    b"HttpRelayRequest", b"RelayTransportError", b"loopback relay transport failure",
    b"loopback relay deadline exceeded", b"invalid bounded relay response",
    b"usage: rescue-relay demo", b"Mock-only local demo", b"Durable mock attempts verified:",
)
KEY_SHAPES = (
    re.compile(rb"(?<![A-Za-z0-9_-])sk[-_](?:(?:proj|svcacct|ant|or)-[A-Za-z0-9_-]{16,}|[A-Za-z0-9]{32,})", re.I),
    re.compile(rb"(?<![A-Za-z0-9_-])AIza[A-Za-z0-9_-]{35}"),
    re.compile(rb"(?<![A-Za-z0-9_-])(?:gh[pousr]_|github_pat_|glpat-|xox[abprs]-|xapp-)[A-Za-z0-9_-]{20,}", re.I),
    # Relay authority is an exact bearer header with 64 lowercase hex chars.
    # Do not reject generic headers, standalone digests or Git networking.
    re.compile(rb"(?<![A-Za-z0-9_])Bearer [0-9a-f]{64}(?![0-9A-Fa-f])"),
)


def violation(payload):
    lower = payload.lower()
    for marker in HOST_MARKERS:
        if marker.lower() in lower or marker.decode("ascii").lower().encode("utf-16-le") in lower:
            return "host provider/relay route or authority marker"
    if any(pattern.search(payload) for pattern in KEY_SHAPES):
        return "known provider/relay key shape"
    return None


def check_file(path):
    if not path.is_file() or not 0 < path.stat().st_size <= MAX_PAYLOAD:
        raise SystemExit("Provider APK payload check failed: invalid payload size")
    with path.open("rb") as value:
        payload = value.read(MAX_PAYLOAD + 1)
    if not payload or len(payload) > MAX_PAYLOAD:
        raise SystemExit("Provider APK payload check failed: invalid payload size")
    reason = violation(payload)
    if reason:
        raise SystemExit("Provider APK payload check failed: " + reason)


def self_test():
    cases = [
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
    for marker in HOST_MARKERS:
        cases.extend(((b"\x00" + marker + b"\x00", True),
                      (marker.decode("ascii").encode("utf-16-le"), True)))
    for payload, rejected in cases:
        if bool(violation(payload)) != rejected:
            raise SystemExit("Provider APK payload synthetic regression failed")
    # Exercise actual file-reading/failure path on synthetic payloads only.
    checked = len(cases)
    with tempfile.TemporaryDirectory(prefix="provider-payload-test-") as stage:
        path = Path(stage) / "fixture.bin"
        path.write_bytes(b"offline provider display metadata")
        check_file(path)
        checked += 1
        for sample in (b"sk-" + b"X" * 40, b".provider-usage.json", b".relay-attempts-key",
                       b"agent-rescue/relay-session-bearer/v1", b"agent-rescue/relay-attempt-journal/v1",
    b"agent-rescue/relay-retained-preview-binding/v1", b"/v1/relay", b"LoopbackRelay", b"serve_mock_once",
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
        path.unlink()
        try:
            check_file(path)
        except SystemExit:
            checked += 1
        else:
            raise SystemExit("Provider APK payload accepted missing file")
    print(f"Provider APK payload policy: {checked} cases passed")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif len(sys.argv) == 3:
        for argument in sys.argv[1:]:
            check_file(Path(argument))
        print("Provider APK known-marker/key-shape check passed for DEX and native library.")
    else:
        raise SystemExit("Usage: check-provider-apk-payload.py CLASSES_DEX NATIVE_SO | --self-test")
