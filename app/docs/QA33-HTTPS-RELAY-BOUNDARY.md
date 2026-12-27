# QA33 — reviewed HTTPS relay and one-shot provider boundary

## Delivered software

- Host TLS 1.2/1.3 fixture binds numeric IPv4 loopback only. Explicit DER
  certificate/key configuration, bounded handshake/record I/O, disabled
  resumption and early data, strict single-request HTTP and no plaintext
  fallback; application authentication remains independently scoped.
- Optional independent Rust client validates the reviewed CA and SAN via
  rustls, binds the numeric socket, expected TLS identity, CA fingerprint,
  project, request and expiry to a one-shot catalog review. The caller
  must have explicit trusted provisioning; a digest is not identity or
  credential authority. No DNS discovery, proxy, redirect, auto retry,
  plaintext or provider credentials. A canceled pre-dispatch operation
  does not send; transport loss after possible dispatch is unknown.
- The local mock demo uses the actual client and server over TLS. The
  command requires the three exact deliberately synthetic test DER
  fixtures; it discloses only bounded counts and removes its temporary
  private journal. No production trust, remote account or cost is implied.
- Host-only provider bridge separately checks reviewed relay and provider
  digests, server model/input/output/request-count policy, exact paid-cost
  acknowledgement and independently supplied scoped credential. The
  journal reserves opaque keyed metadata before any request. It checks
  root/state, deadline and exact issuing session at irreversible begin;
  only the winning invocation can call the fixed provider adapter. Once
  begin wins, revocation cannot promise cancellation of a possible send.
  Unknown outcomes remain uncertain; no retry or fallback. A verified
  terminal classification is sealed by the exact adapter invocation;
  raw response and request contents are not persisted. Tests use only
  synthetic adapter outcomes; there is no network RPC enabling live
  provider execution from a client.
- Android ships an explicit review/readiness screen, not a connected
  service. Optional typed catalog controller has host TLS fixtures and
  ARM64 compilation checks, exact pre-render bearer echo denial,
  stale project/review/expiry refusal, private worker channel, explicit
  confirmation and discard of late results after Back or lifecycle
  resets. The optional feature is excluded from the two normal preview
  APKs. No trusted provisioning or network-triggering JNI route is
  installed, and no actual device session exists.

## Still required

The operator must choose and authorize a real controlled backend,
identity and trust-anchor provisioning; secure server credential storage,
provider-specific pricing/billing policy and explicit approved real
requests are separate from output-token caps. The user's account and
provider API permissions are not inferred. A production service still
needs TLS deployment/revocation, rate/concurrency controls, trusted user
authentication and session issuance, secure mobile provisioning and
physical Tecno lifecycle/accessibility tests. Real provider health, usage,
execution, context delivery and handoff are not established. Actual Git
sync and physical device acceptance from Phase 4 remain open.

References: [rustls certificate configuration](https://docs.rs/rustls/0.23.49/rustls/struct.ConfigBuilder.html)
and [OpenAI API key safety](https://help.openai.com/en/articles/5112595-best-practices-for-api-key-safety).
