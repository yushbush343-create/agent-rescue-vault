#!/usr/bin/env python3
"""Fail closed on known provider host markers/key shapes in actual APK payloads.

This bounded byte scan is supplemental to the Cargo graph, desktop-only
module cfg and exact JNI inventory, not a general secret scanner. It never
prints matched values or payload contents.
"""
from pathlib import Path
import re
import sys

MAX_PAYLOAD = 256 * 1024 * 1024
HOST_MARKERS = (
    b"OPENAI_API_KEY", b"api.openai.com", b"provider_openai_host",
    b"provider-openai-host", b"/v1/models", b"/v1/responses",
    b"probe-openai-models", b"generate-openai-text",
)
KEY_SHAPES = (
    re.compile(rb"(?<![A-Za-z0-9_-])sk-(?:(?:proj|svcacct|ant|or)-[A-Za-z0-9_-]{16,}|[A-Za-z0-9]{32,})"),
    re.compile(rb"(?<![A-Za-z0-9_-])AIza[A-Za-z0-9_-]{35}"),
)


def violation(payload):
    lower = payload.lower()
    for marker in HOST_MARKERS:
        if marker.lower() in lower or marker.decode("ascii").lower().encode("utf-16-le") in lower:
            return "host provider route/credential-environment marker"
    if any(pattern.search(payload) for pattern in KEY_SHAPES):
        return "known provider key shape"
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
        (b"short sk-test-only label", False),
        (b"\x00sk-" + b"X" * 40 + b"\x00", True),
        (b"\x00sk-proj-" + b"X" * 30 + b"\x00", True),
        (b"\x00sk-ant-" + b"X" * 30 + b"\x00", True),
        (b"\x00sk-or-" + b"X" * 30 + b"\x00", True),
        (b"\x00AIza" + b"X" * 35 + b"\x00", True),
    ]
    for marker in HOST_MARKERS:
        cases.extend(((b"\x00" + marker + b"\x00", True),
                      (marker.decode("ascii").encode("utf-16-le"), True)))
    for payload, rejected in cases:
        if bool(violation(payload)) != rejected:
            raise SystemExit("Provider APK payload synthetic regression failed")
    print(f"Provider APK payload policy: {len(cases)} cases passed")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    elif len(sys.argv) == 3:
        for argument in sys.argv[1:]:
            check_file(Path(argument))
        print("Provider APK known-marker/key-shape check passed for DEX and native library.")
    else:
        raise SystemExit("Usage: check-provider-apk-payload.py CLASSES_DEX NATIVE_SO | --self-test")
