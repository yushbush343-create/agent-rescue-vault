# Future Android provider relay — acceptance gates, not a deployed service

QA31 provides a host-only OpenAI model catalog read and a separately approved
one-shot text response contract. Neither is an Android account connection,
agent execution capability, task dispatch, or proof of provider availability.
Local profiles/agents remain disconnected; reported token receipts are
historical metadata only. No service, credentials, paid call, or relay session
was provisioned for this acceptance plan.

## Backend trust and credentials

OpenAI's [API key safety guidance](https://help.openai.com/en/articles/5112595-best-practices-for-api-key-safety)
requires keeping provider keys off mobile clients. A future user-controlled
backend must store backend-owned, appropriately scoped provider credentials
in a secret manager or process environment. No provider key, credential entry,
fallback environment discovery, access token in URL, or host provider adapter
belongs in the Android APK, database, logs, shared vault or usage history.
Do not accept account lists or rotate accounts to evade usage limits.

- Establish a separately authorized backend identity and TLS server endpoint,
  with server-owned fixed provider destinations. Reject redirect/proxy
  fallbacks and arbitrary user/provider URLs. Verify expected TLS identity;
  no certificate-validation downgrade.
- Use an explicitly provisioned, revocable, expiring client session scoped to
  the backend and permitted operations; never accept caller-asserted profile,
  agent status, or a catalog probe as execution authority.
- Bind session to user/project authorization on the backend. Separate read
  catalog, usage observation and paid execution scopes; fail closed on
  mismatched identity, missing permission, stale session, or replayed grant.
- Treat all content as untrusted data. Server-side error messages must expose
  bounded static categories, not headers, provider bodies, IDs or credentials.
  Scrub no less than current exact credential-echo checks; no general claim
  that arbitrary sensitive text can be automatically detected.

## Explicit paid request boundary

A catalog observation is not a text-generation grant. Show provider, exact
model, endpoint purpose, exact user-selected input (including any context
explicitly added later), output limit, retention caveats and cost risk before
obtaining separate confirmation. Never silently attach project memory,
checkpoint/task context or authenticated private copies. Deny restricted
copies at their storage boundary.

Require a one-shot server-side request identifier and exact reviewed digest
bound to authenticated session/project, model, input bytes and output cap.
A digest is not authentication or consent itself. Do not send on registration,
preview, app resume, reconnect, catalog load or receipt read. Persist a bounded
write-ahead attempt state before possible dispatch; cancellation before send
must prevent submission, and cancellation/transport loss after possible send
must report uncertain outcome rather than promise no cost. No automatic retry
or alternate account/model/provider; failures and 429 limits remain visible.

An output-token cap is not a price quote or complete cost bound. Future budget
approval must use provider-specific verified pricing and actual authorized
limits, not inferred balance or fabricated usage. Request/response bounds,
timeouts, concurrency limits, rate enforcement and explicit no-tools behavior
must be independently verified. The [Responses API contract](https://developers.openai.com/api/reference/resources/responses)
may evolve; pin and review the exact supported request shape. `store:false` is
not a promise of no retention or zero provider logs.

## Evidence and release criteria

- Mock tests: valid requests exactly one POST, stale/missing approval zero
  sends; wrong endpoint/session/project/recipient/model/body/digest rejected;
  no redirects, tools, background or unsolicited context; errors, oversized
  bodies, credential echoes, partial/unknown responses and rate limits
  fail closed without retry or raw provider text.
- Independently confirm each provider-reported usage counter; absent usage
  remains unavailable, never zero. Historical receipts store bounded
  metadata, not prompt, text, model, provider IDs, key, price or account
  connection. Repeated digest represents separately consumed responses, not
  an authority to resend or a proven unique remote request ID.
- Verify Android release artifact excludes host credential transport and
  environment key access; native UI separately authorizes relay action and
  displays provider/recipient permission and status without claiming
  execution or account connection. Validate rotation, process death,
  background/cancel and stale callback suppression on a physical phone.
- Only a separately authorized disposable backend account and bounded
  request can provide live acceptance evidence. Verify actual provider
  permissions, model access, budget, response/usage semantics, endpoint
  identity and cancellation behavior. No host fixture or mock replaces
  real deployment/security/device QA.
