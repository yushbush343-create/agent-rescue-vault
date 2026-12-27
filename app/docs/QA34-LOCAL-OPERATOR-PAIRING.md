# QA34 — local operator enrollment and scoped Android pairing foundation

This is a software-verified local TLS enrollment workflow, not a hosted
backend, identity provider, production pairing service or provider account
connection.

## Working boundary

- The local trusted operator reviews a numeric loopback endpoint, validated
  CA and IP SAN, authorized project, and bounded service limits. An
  independent expected fingerprint and project are mandatory on the client.
  Strict portable enrollment metadata carries public CA DER, endpoint and
  project only; it cannot approve itself and contains neither code nor
  bearer.
- One-time 128-bit random codes are kept only through explicit secret
  transfer, with keyed registry lookup and a maximum 120-second validity.
  The server allows at most 32 pending codes and 16 redemption attempts
  per rolling minute; three wrong-scope attempts burn a valid code.
  Exact claims are atomically spent before durable journal allocation:
  unapproved, malformed or rate-limited requests cannot exhaust enrollment
  history. A spent claim cannot mint after expiry even after contended locks.
- Actual pairing produces only the backend's same-registry CatalogRead
  session, with a maximum 120-second lifetime and conservatively reported
  remaining TTL, not text/provider authority. The client keeps the bearer
  private and consumes it for an independently reviewed catalog read.
  Local discard is not server revocation. The operator's separate opaque
  revocation handle retires the actual session; restart never restores
  pairing code or bearer authority. Failed delivery/persistence revokes
  an undisclosed session; unknown transport outcomes are not retryable.
- The private journal records a bounded sequence and local action
  classification only; no raw code, token, user/project/endpoint labels,
  request IDs or reusable authority. Busy journal locks are bounded;
  cancel/revoke remain fail-safe even if an audit write is unavailable.
  Trusted local filesystem runtime and rollback by arbitrary same-UID
  tampering remain outside demonstrated guarantees.
- The local operator runner checks explicitly supplied regular DER files
  (private key owner-only; no symlink/FIFO following), and rejects the
  committed public test certificate/private key as operator material.
  Its explicit review binds endpoint, project, service budget and
  deadline. The consuming runner uses an intentionally private transfer
  callback, no secret log or CLI argument. It bounds service to at most
  120 seconds and 16 connections, revokes paired sessions on exit,
  cancel or failed transfer, and drops its temporary in-memory registry.
  The callback and OS filesystem work themselves cannot be forcibly
  interrupted. Production TTY entry and public listening remain disabled.
- Optional Android Rust pairing controller was exercised against the
  actual local operator TLS server from a host test. Pairing and catalog
  consent are separate; stale callbacks, Back, lifecycle reset, project
  changes, expiry and local discard are tested. Java screen policy
  classifies five relay review/observation titles as secure and transient.
  The optional client compiles/links for ARM64 but is not enabled in
  either installed preview. No production trusted provisioning, pairing
  input/connection JNI or physical Android session is present.

## Next acceptance

Choose and authorize a controlled backend and independent authenticated
operator/user identity; review production abuse/rate policy, device
binding, trusted fingerprint delivery, key/CA rotation and deployment.
Android trusted provisioning/entry and runtime acceptance need a real
Tecno test. Actual provider credential storage, billing policy, health,
usage and workload handoff remain a separate explicit scope. No provider
request or deployment was made for QA34; no credentials were collected.
See [pairing threat model](QA34-PAIRING-ACCEPTANCE.md) and
[QA33 HTTPS boundary](QA33-HTTPS-RELAY-BOUNDARY.md).
