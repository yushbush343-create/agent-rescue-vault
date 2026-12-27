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
