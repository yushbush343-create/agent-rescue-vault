# Phase 4 Android / Obsidian acceptance (not yet executed)

Target: Tecno Spark 10 Pro, Android 13, Helio G88, 8 GB RAM.
The checklist is a proposed test protocol, not evidence of a pass.

## Preparation

- Keep any earlier QA preview installed. Install over it only if the package
  and signing identity match; otherwise install the new preview alongside it.
- Use a disposable local vault and repository copies for all tests. Do not use
  a private or production vault for destructive experiments.
- Record Android build, preview version, expected and observed outcome,
  whether UI remained responsive, and approximate time/memory/temperature.
  Record failures without recording note bodies, credentials or provider IDs.

## Android native and provider tests

1. Create a project and task, attach a simulated assignee; reopen and inspect
   persistence. Check Back, rotation, large text at 200%, TalkBack labels and
   focus traversal, keyboard, and cancellation.
2. Import a disposable Markdown note using Android's document picker; cancel
   another selection. Verify the source bytes remain unchanged. Label and
   associate the private copies with the selected project; verify another
   project has no association without explicit user action.
3. Export reviewed history through SAF to a disposable vault folder. Inspect
   the Markdown in Obsidian, links and encoding; confirm cancellation never
   changes the source, and existing files cannot be silently replaced.
4. If a preview exposes provider-relative vault selection, select only the
   disposable tree; resolve one exact nested path. Check missing and ambiguous
   documents, cancellation, invalid encoding, oversized and stale selection.
   Verify provider identity claims are limited to observed tree metadata.
5. Read disposable copies of a Git index with real staged conflicts (SHA-1
   and SHA-256), and corrupt/unsupported indexes. Check stage counts and
   all pages, cancellation and clearing on navigation/reopen.
6. Explicitly check a public GitHub remote. Try offline, slow connectivity,
   cancel/discard, rotation, Back and reopen; check no stale result appears on
   unrelated screens. A network failure is not a valid remote observation.
7. Where available, review selected local project notes for a simulated
   task assignee, page through the exact payload, then confirm/reject;
   verify stale edits/reassignment reject old approvals and no provider
   receives any note. Inspect only metadata-only local receipts, never
   private note content in logs.

## Obsidian / GitSync

Use the user's disposable test vault and authorized Git remote; manual GitSync
is currently separate from Agent Rescue. Verify pull/push and conflict handling
with intentionally created test conflicts. Inspect unchanged source hashes before
and after read-only operations. No claim of native Git synchronization until
object retrieval, authenticated remote behavior, merge safeguards and device
runtime are actually exercised.

Reference: [Android Storage Access Framework](https://developer.android.com/training/data-storage/shared/documents-files)
and [Android accessibility testing for Views](https://developer.android.com/guide/topics/ui/accessibility/views/testing-views).
