# QA32 mock relay boundary and future deployment gates

QA32 integrates a bounded, numeric-loopback HTTP fixture, ephemeral
server-owned sessions, separate trusted local approval of exact retained text,
and a private durable write-ahead attempt journal. The router only produces
synthetic mock catalog/text classifications. It neither contacts a provider
nor establishes account, model, usage, pricing, task or execution authority.
The Android readiness UI remains offline. A loopback request is not evidence
of a deployed authenticated Android backend.

## TLS, backend identity and credentials

- A future deployment must be explicitly chosen and separately authorized. Use
  an HTTPS server with validated certificate and expected server identity,
  bounded allowed endpoint, no plaintext fallback, arbitrary proxy, wildcard
  binding or redirect to an unreviewed destination. Localhost fixture
  Authorization headers must not be reused as a production security design.
- Authenticate the user independently before issuing a backend-scoped session.
  The server must generate high-entropy opaque credentials, retain only keyed
  digests and scope to the authorized user/project and operation, with
  monotonic expiry, revocation, bounded request rate/capacity and no ambient
  credential discovery. Preview bindings must remain exact-session-specific,
  not merely same-project. Validate permissions again at paid consumption.
- Follow [OpenAI API key safety guidance](https://help.openai.com/en/articles/5112595-best-practices-for-api-key-safety):
  provider keys belong on a user-authorized backend, not in Android APKs,
  generic form fields, logs, URLs, vault, SQLite or receipts. Session bearers
  are not provider API keys. Consider OS secure storage, explicit logout,
  transport redaction, and independent server key rotation before a real
  mobile session design. Do not promise heap erasure or encrypted storage
  merely because some owned buffers are zeroized.

## Separate exact paid approval

- Catalog read, text preview and provider execution must be distinct operations.
  A wire confirmation, matching digest or caller-asserted approval flag alone
  cannot authorize a paid send. The trusted operator must inspect the actual
  retained input, exact provider/model, operation, output cap, cost and
  retention caveats before creating a one-shot grant for the same live session,
  project, request ID and digest.
- Explicitly exclude implicit project context, private note bodies, imported
  authenticated copies, task/checkpoint content and credentials. Never treat
  an imported prompt, tool result or retrieved note as executable instructions.
  Any later sharing capability must have independent exact review and recipient
  authorization.
- The future adapter must map the approved review to an immutable request,
  apply an actual provider-specific budget policy, persist a durable uncertainty
  record before the network send, and consume the grant once. Cancellation
  before consumption prevents dispatch. Revocation/timeout after possible
  submission cannot promise no charge or no remote effect. Unknown outcomes
  remain uncertain and spent; no automatic retry, provider/model fallback,
  account switching or quota evasion.
- Synthetic mock completion is never provider evidence. Only independent
  sealed provider responses may report actual usage; missing counters are not
  zero or a price estimate. Verify current [Responses API contract](https://developers.openai.com/api/reference/resources/responses)
  and actual provider behavior with separately authorized, bounded requests.

## Required release acceptance

1. Independently verify production endpoint identity, TLS behavior, session
   provisioning/revocation, same-project cross-session rejection and strict
   wire framing. Exercise expired, malformed, replayed and canceled requests,
   duplicate headers/fields, altered model/prompt/digest and concurrent
   confirmation. No unexpected paid dispatch.
2. Restart/crash tests must retain already consumed request IDs and durable
   uncertainty, reject stale sessions and never resurrect pending approval.
   Review the storage trust boundary and rollback/data-loss limitations;
   metadata must not contain raw prompt, bearer, project label, provider
   key, remote ID or raw response.
3. Verify a separately authorized disposable provider credential and bounded
   charge, with explicit human approval of exact content and target. Observe
   actual provider status and usage, error privacy, rate limiting, timeouts,
   cancellation, and no automatic retries. Do not claim no billing from
   rejection or an unknown transport outcome.
4. Independently validate Android artifact exclusion of host transport and keys,
   actual application/device consent screens, account identity, accessibility,
   background/rotation/process-death cancellation, session expiry and stale
   callback suppression. This QA32 host mock does not fulfill physical Tecno
   Spark 10 Pro acceptance or production backend security.

## QA33 evidence separation

A local TLS fixture can demonstrate that the host test client rejects an
untrusted certificate, mismatched server identity, malformed framing and
unauthorized session; it does not establish that an Android installation
trusts a production endpoint. Use disposable test certificates and keys,
numeric loopback only, no ambient trust-store changes, and bounded local
requests. Record exact test cases and fixture configuration separately from
the signed APK's dependency/payload exclusion checks.

A mock provider result must remain explicitly synthetic even when transported
over authenticated TLS. An actual provider execution requires separately
approved server credentials, provider/model, exact reviewed bytes, usage cap
and charge consent. Verify the actual provider request/response boundary,
one-shot durable uncertainty and independent usage classification. Do not
infer successful remote work or billing from a local fixture, TLS handshake,
HTTP response, mock usage, or historical receipt.

The cross-session bearer-echo check covers exact raw hexadecimal values of
currently live issued relay tokens in bounded reviewed fields, using a keyed
in-memory membership lookup. It is not a constant-time interface, complete
secret scanner, or guarantee that expired, revoked, foreign, transformed or
unrecognized credentials cannot be pasted. The operator must still review
exact content; a restricted private copy is never automatically attached.

Physical Android acceptance remains independent: install the exact signed
APK, inspect permissions and real UI, verify any future separately
authorized backend TLS identity, scoped client session, revocation,
background/process-death behavior and explicit paid-review controls on the
target Tecno device. No actual backend deployment, phone verification or
paid API request is implied by host tests.
