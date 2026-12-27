# Phase 5 provider connectivity boundary (QA31)

## Current scope

Agent Rescue is an Android-first coordinator. A registered provider profile
or named provider agent is local configuration, not an active connection,
execution lease, health report, usage meter, authentication or permission to
send task context. Simulation continues offline. Existing provider
observations, if present, are historical and must not authorize execution,
assignment or automatic handoff.

The first integration is deliberately bounded **host/backend-only**:
OpenAI model catalog read and separately approved text Responses request. OpenAI's official [List models API reference](https://developers.openai.com/api/reference/resources/models/methods/list)
describes the authenticated GET endpoint. This identifies available model
metadata at the time of that request, not an inference-capable or active
agent, account identity, usable credits, token budget or execution health.
The catalog never automatically paginates, invokes inference, falls back
or retries. The separate text operation uses the official [Responses API](https://developers.openai.com/api/reference/resources/responses/methods/create),
exact model and explicit selected UTF-8 input (maximum 4096 bytes),
16–512 output tokens including reasoning, store:false, stream:false, no
tools or previous context. An exact digest preview and separate paid-request
confirmation are required before reading the server key. No automatic retry;
reported completion/incomplete/rejection/unknown are distinct. A provider
response is untrusted data, not an instruction or agent action.
Store:false does not guarantee zero provider retention.

OpenAI's [key safety guidance](https://help.openai.com/en/articles/5112595-best-practices-for-api-key-safety)
directs developers to keep secret API keys on a backend rather than in
a mobile client. The QA31 architecture therefore excludes provider API keys
from both Android APKs, UI, Git, Obsidian, SQLite, logs, and status receipts.
The host adapter accepts a one-time environment credential only after an
explicit local command by its owner. No actual credential or provider
network request is needed to test the mock transport, parser, scope and
error classification.

## Subsequent authorized connection

A future separately provisioned user-controlled backend can hold provider
credentials in its own environment or secret manager. Android will need an
explicit authenticated, revocable session scoped to that backend, with
TLS server identity and a bounded operation contract. No backend deployment,
account connection, paid request or secret collection occurs in QA31.
A catalog probe must not grant inference or task delivery authority.
A one-shot text response and optional validated token counters also do not
prove a live agent connection, price, balance, total account usage or task
execution. Explicit local metadata receipts are bounded and contain no
prompt, output text, model identifiers, account IDs, keys or inferred price.
Task delivery must independently review exact project/task/recipient/context,
usage constraints and explicit operation, with a durable uncertainty/lease
policy and no accidental retries. Real provider failures must remain
distinct from local connectivity and simulation.

Provider fallback is only a future explicit policy within authorized
providers and user-defined budgets, respecting provider rate limits and
terms. Never rotate free accounts to circumvent quotas or assert that
a different account reset usage. Usage is unavailable until trustworthy
provider-reported usage is obtained for a specifically authorized action.

## Acceptance

- Offline provider registration/profile metadata survives reopening and
  remains disconnected; malformed/secret-bearing labels are refused.
- A host-only adapter uses a fixed endpoint, bounded sanitized result and
  one-shot credential, no redirect/proxy fallback and no inference.
- Synthetic valid/error/malformed/oversize/echo/partial response fixtures
  prove parser and request policy; no real authorization or connectivity
  claims based on mocks.
- Android build graph and native symbols exclude the host provider adapter,
  key fields or provider transport; existing Git functionality remains
  independently scoped.
- Actual provider key/permissions, production relay identity, account
  availability, usage and Android runtime remain open until separately
  verified with disposable authorized credentials.

## QA31 host CLI preview examples

Build with explicit `provider-openai-host` only on a trusted desktop/backend
host. See the CLI help for exact flags. No provider adapter is shipped in
Android, and the app's provider profile/agent registration remains offline.

- `rescue-cli probe-openai-models --confirm-read` requests one bounded
  catalog page only. It prints count and pagination status, not model IDs.
- `rescue-cli preview-openai-text MODEL PROMPT_FILE MAX_OUTPUT_TOKENS` is
  offline. Inspect the user-selected non-secret file and the digest.
- `rescue-cli execute-openai-text MODEL PROMPT_FILE MAX_OUTPUT_TOKENS REVIEWED_DIGEST --confirm-paid-request`
  is a future explicitly invoked paid operation. It reads the server's
  own environment credential only after validating exact review digest and
  consent. No actual request was invoked during QA31. Use disposable project
  credentials and explicit budget approval; no account rotation to bypass
  restrictions. Omit actual keys from chat, command lines and source files.
- `--show-text` is an explicit inert escaped output option; default summary
  omits text. Usage counters are server-reported if valid, otherwise unknown.
  Receipt persistence requires separate explicit selection of a private host
  directory. A receipt is historical observation only, not a current balance
  or proof of cost.

- `--record-usage RECEIPT_DIR` separately authorizes the metadata receipt
  for that exact operation. An existing private owned 0700 directory and
  integrity/capacity preflight are required before the credential is read.
  Directory identity and limits are rechecked when persisting the sealed
  outcome. Preflight is not a reservation; if persistence fails after a
  request, report uncertainty about the receipt, never retry the paid request.
- `rescue-cli list-provider-usage RECEIPT_DIR [--show-totals]` reads only
  historical counts and optionally checked aggregate reported usage. Missing
  usage is not zero. No live account or billing claims.

All QA31 tests use temporary local records and controlled mock replies; no
real API credentials, model generation or account connection occurred.
