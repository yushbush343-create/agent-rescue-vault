# QA34 relay pairing threat model and acceptance gates

The local operator must establish the endpoint, select the authorized project,
and intentionally issue a single-use catalog-only enrollment secret. Pairing
is a separate trust bootstrap, not an agent connection, provider-account
authentication, paid request approval or OAuth implementation. This document
describes acceptance requirements, not claims of deployed or device-tested
security.

## Exact boundary and negative cases

| Boundary | Required observation (synthetic credentials and private fixture only) |
|---|---|
| Entropy and storage | Inspect OS CSPRNG issuance of 128 random bits represented as exactly 32 lowercase hex characters. Reject malformed or zero values, do not substitute a six-digit PIN. Registry retains keyed digests, not reusable raw secrets; test distinct issuance and exact single-use consumption. No token/code serialization except the explicit bounded transfer envelope. |
| Scope and endpoint | Wrong project or backend-review digest must deny without issuing a session. Project identity and scope are selected by the trusted operator, not established by a matching caller label. A caller cannot choose TTL, request text authority, or mint/redeem another code via an administrative wire route. Successful redemption creates catalog-read only; text approval and provider invocation reject it. |
| Bounded abuse | Verify the planned 32 pending cap, 120-second maximum code lifetime, 16 redemption attempts per rolling minute globally, and three known-code wrong-scope failures burning the code; inspect actual implementation for all paths and concurrent attempts. A global bound limits work but is also a denial-of-service surface; it is not production per-user/per-source quota protection. Restart must not revive authority. |
| Replay and cancellation | Concurrent successful redemption has exactly one winner; expiry, cancellation, malformed input and exact scope mismatch cannot issue a bearer. On ambiguous TLS response loss, the spent code is not retried and a fresh operator review is required. Revocation after issuance is distinct from canceling an unredeemed code; do not promise a remote operation was undone. |
| Transport | A request goes only to the explicitly reviewed numeric endpoint, approved CA and SAN, after successful TLS handshake, with strict framing and a separate fixed pairing route. No Authorization header on initial exchange, no query-string secret, plaintext, DNS/proxy discovery, redirects, trust-on-first-use, automatic retry, or certificate bypass. Test wrong CA/SAN and malformed response before bearer retention. |
| Privacy | Inspect exact request/response/debug paths and static logging gates; search metadata exports, logs and journal for injected synthetic codes and bearers. Pairing code and resulting bearer are ephemeral; no plaintext persistence, clipboard automation, background re-pairing or embedded test TLS private keys. Do not confuse zeroized owned buffers with whole-process secure erasure. |
| Mobile | Default and Git-auth APK graphs, actual JNI inventories and all archive members exclude host registry/server and optional pairing transport. Optional client, if separately accepted, may contain only protocol/client markers, never host mint/approval or provider key adapter. Screen content, process death, stale results and trust provisioning need real device verification. |

The protocol is inspired by principles from [RFC 8628 §5](https://www.rfc-editor.org/rfc/rfc8628.html#section-5)
(entropy plus bounded guessing and cross-device authorization phishing),
[NIST SP 800-63B-4](https://pages.nist.gov/800-63-4/sp800-63b.html)
(single-use verifier secrets and throttled verification), and
[Android network security configuration](https://developer.android.com/privacy-and-security/security-config)
(explicit trust anchors and separation of debug trust from release).
These are design references, not a claim of standards certification or that
Android manifest configuration alone constrains a Rust TLS client.

## Release blockers beyond software fixtures

1. A production operator identity must be authenticated independently of the
   one-time code and bind its issuance to a real authorized project/user.
   The operator must communicate trusted endpoint and CA identity over a
   separate authenticated channel; a fingerprint merely shown by the same
   untrusted server does not establish trust. Test CA rotation and revocation
   without broadening global trust. Verify public bind/deployment authorization,
   abuse budget, credential rotation, and actual isolation from other tenants.
2. A stolen valid code is bearer authority until consumed or revoked. A
   phishing or racing claimant who obtains it may redeem first; TLS alone
   cannot authenticate the human operator. No test can prove resistance to
   deliberate transfer. Review the presenting device and intended recipient
   before issuance; add independent identity and device-binding if required
   by production threat model.
3. Install the exact separately authorized signed APK on Tecno Spark 10 Pro
   Android 13. Observe masking, screenshots/recents, keyboard/autofill,
   accessibility, manual code entry, cancellation, expiry, Back/rotation/
   background, process death, network loss and no secret in persisted state.
   Confirm default APK remains offline. Device acceptance requires device
   evidence, not host controller test counts.
4. Catalog authorization never implies paid provider invocation or actual
   connectivity. Real provider credential, billing cap and exact paid request
   consent remain separately authorized and tested; no automatic retry,
   account switching or rate-limit circumvention.

See also [QA33 HTTPS boundary](QA33-HTTPS-RELAY-BOUNDARY.md) and
[relay deployment acceptance](RELAY-DEPLOYMENT-ACCEPTANCE.md).
