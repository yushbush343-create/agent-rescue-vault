# QA32 local relay development boundary

The next Phase 5 step is an authenticated **loopback-only development
fixture**. It is not a deployed backend and cannot connect an Android app
over the internet. No provider API key, real provider request, account,
cloud deployment, production TLS certificate or paid operation is needed.

## Separation

- `relay_protocol`: strict bounded versioned request/metadata response;
  exact project/request/model/input/output-cap digest. A digest is not an
  authentication or consent proof. Mock results are explicitly marked,
  never live agent status, account or usage evidence.
- Host-only `relay_session`: randomly generated expiring scoped local
  session bearer, in-memory keyed verification, revocation, explicit
  backend-owned approval and single-consumption grants. The untrusted
  request cannot assert approval. No account switching, automatic retry
  or fallback. Time is server-owned; request IDs are nonzero opaque
  identifiers.
- Host-only `relay_attempt_journal`: bounded metadata only, private
  root, durable uncertainty before possible dispatch, no input/output,
  provider key, session token, headers or raw project name in history.
  No overwrite/replay or manufactured success.
- `rescue-relay` desktop/server development crate: fixed local TCP
  loopback endpoint, limited requests/headers/body/deadlines, no public
  bind or arbitrary host forwarding. A development mock router is not a
  provider integration. TLS, production transport, user identity and
  actual provider credentials are separate future authorization gates.
- Native app: offline readiness and scope explanations; no provider key
  or relay bearer/URL entry, no automatic connection or fake status.
  Host credential and server implementation excluded from Android APK.

The actual provider adapter remains separate from the mock route. A
future real server must additionally enforce authenticated deployment
identity, external TLS, user-scoped authorization, explicit paid consent,
real provider permissions, budget and durable uncertainty. Review
[OpenAI key safety](https://help.openai.com/en/articles/5112595-best-practices-for-api-key-safety)
and the existing PROVIDER-BACKEND-ACCEPTANCE document. No real service is
deployed as part of QA32.

## Authenticated loopback mock workflow

The protocol is strictly versioned, with a fixed POST route on IPv4
127.0.0.1 and one bounded HTTP request per connection. The backend
issues a random opaque bearer locally to a specific project and scope,
retains only a keyed session lookup value and uses server monotonic
expiry. HTTP cannot mint a session or approve work. The wire preview
contains only an explicitly selected synthetic mock input; the host
retains it transiently for independent operator inspection. The operator
then separately approves the matching exact digest via trusted in-process
code, never a caller-supplied consent flag. Confirm contains IDs/digest
only. Wrong, expired, revoked, stale or spent sessions/requests fail closed.
The consuming grant reserves an exact private journal row as Uncertain
before deterministic mock handling, then only sealed matching mock
evidence can finalize it as MockCompleted. No actual provider usage or
response body is returned or persisted; no source task context, key,
model/output text or raw project name enters the journal.

QA32 is a local development test fixture. No Android network client,
actual provider backend deployment or TLS external service has been
provisioned. See the separate real-provider/backend acceptance gated
plan before permitting any actual network provider dispatch.

## Local demo

On Linux/macOS from `app/`:

    cargo run --locked -p rescue-relay --features provider-openai-host -- demo

The self-contained demo uses generated ephemeral local bearers, a fixed
synthetic catalog/text request and a temporary owner-private journal. It
runs actual loopback TCP, demonstrates trusted operator approval and denied
preapproval/replay, reopens exact mock records, and removes its own fixture.
It prints safe aggregate mock counts only, not a URL/port, token, prompt or
user data. It does not read a provider environment credential. No provider
API or paid operation is invoked. Default builds do not enable the demo;
this is not a persistent service or publicly bindable server.

The final development boundary retains bounded process-lifetime preview
ID tombstones (4,096, at most 64 active previews) after expiry/revocation/
consumption. A process restart forgets previews that never reached the
journal; durable journal request IDs cover possible dispatched work.
The backend retains the exact journal-root identity and refuses substitution
even before a mock dispatch. The read-only aggregate history never creates
the journal or implies real provider usage. The mock journal remains
separate from actual host provider usage receipts.
