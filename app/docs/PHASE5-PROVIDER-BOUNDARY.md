# Phase 5 provider connectivity boundary (QA31)

## Current scope

Agent Rescue is an Android-first coordinator. A registered provider profile
or named provider agent is local configuration, not an active connection,
execution lease, health report, usage meter, authentication or permission to
send task context. Simulation continues offline. Existing provider
observations, if present, are historical and must not authorize execution,
assignment or automatic handoff.

The first integration is a deliberately bounded **host/backend-only**
OpenAI model catalog read. OpenAI's official [List models API reference](https://developers.openai.com/api/reference/resources/models/methods/list)
describes the authenticated GET endpoint. This identifies available model
metadata at the time of that request, not an inference-capable or active
agent, account identity, usable credits, token budget or execution health.
No automatic pagination, inference request, fallback or retry is necessary
for the initial capability check.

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
