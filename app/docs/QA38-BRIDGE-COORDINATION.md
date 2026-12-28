# QA38 — External bridge observations and reviewed local task mutations

QA37's offline collaboration and explicit simulation remain supported. QA38
prepares a narrow integration with the owner's existing GitHub issue-based
Termux bridge, rather than registering self-reported labels as active agents.

## Scope and identity

- The bridge source is fixed to `yushbush343-create/termux-agent-bridge`.
  A selected issue/comment is an external coordination observation. The
  `Chat BBT` and `ChatGPT` names are self-reported labels in those comments,
  not independently authenticated agent identities, current liveness, or
  provider session credentials.
- The host-only adapter reviews one exact issue and comment, makes a bounded
  GET to the fixed GitHub API endpoint when an authorized host credential
  is independently provisioned, checks the returned IDs and exact source,
  then produces sanitized metadata. No pagination, automatic polling,
  command execution, posting, task approval or model request is included.
  Raw bodies are not persisted or imported into Agent Rescue.
- The Android app accepts reviewed sanitized metadata into the current
  app-private project with its existing revision CAS. This is a manual
  handoff of a source observation, not a network connection. Imported
  metadata is unverified even if its format or digest is valid.
- Metadata is bounded to 2,048 bytes, exact repository, canonical UTC
  comment timestamps, numeric source IDs, two enumerated labels, two
  observation kinds and a BLAKE3 content digest. Duplicate identical
  records are idempotent; conflicting records reject without replacing
  history. Maximum 64 observations per project, no silent eviction.
- No bridge observation can set a provider status, authorize an assignment,
  dispatch work, grant a permission, or mark a task complete. No private
  bridge metadata is included in public Markdown task-history exports.

## Local recovery

A reviewed running simulated assignment is bound to the current saved project
revision and its exact local owner; completing a stale or reused review is
rejected. A reviewed stopped-task handoff reuses the existing validated
checkpoint and atomic SQLite handoff receipt. These are local simulation
safeguards, not an external distributed execution lock or a live lease.
Observed remote status or a disconnect does not prove a real task has stopped.

## Physical Android acceptance

Use an isolated QA38 preview package. Open an existing or new disposable
project, then Agents → External coordination. Import a sanitized metadata
record (not a raw issue comment, token or API key); review the fixed source,
self-reported label, timestamp and claim type before explicitly saving.
Reopen the project and verify the historical record. Attempt an identical
import and a conflicting import; only the exact duplicate is a no-op.
Verify the current local agents and task status are unchanged. Physical
Android, host credential acceptance, a connected backend, safe provider
execution and real agent identity/liveness all remain separate gates.

No bridge repo or issue will be modified by this milestone. No provider call,
credential sharing, paid operation or background polling is authorized.
