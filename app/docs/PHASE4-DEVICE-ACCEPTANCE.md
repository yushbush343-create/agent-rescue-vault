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

## Final QA26 preview checks

- Inspect a public shallow selected tree, compare its current reviewed tip
  and root, and choose an exact Markdown path/blob. Test wrong/stale selection
  and cancel/recreate during the bounded worker. A depth-one failure must not
  silently fetch full history.
- Review all note pages and save one exact private copy. Verify reopen keeps
  public-shallow origin distinct from local-snapshot, manual and provider
  copies; duplicate import does not create another note. Removing/reimporting
  should invalidate prior selected-copy reviews. No automatic project link.
- Review an exact note before export to a disposable SAF-created document.
  Include BOM, decomposed accents, emoji, CRLF, tabs and no final newline;
  compare destination byte-for-byte. Try cancellation, stale note selection,
  loss/recreation of the Activity and conflicting filename. Do not retry an
  interrupted write until checking the chosen destination; never assume a
  remote or original vault change succeeded.
- If using the three-way planner, explicitly distinguish an observed absence
  from an unavailable file and an ineligible path from a deleted Markdown
  note. Results are review-only and must not mutate the selected copies.
- Check screenshot/recents protection and autofill/content-capture opt-out on
  private screens on real Android. At 200% text with TalkBack, read every
  page boundary including escaped directional controls and ensure the picker,
  focus, scroll and cancellation remain usable. Host policy checks cannot
  establish these Android runtime outcomes.

## QA27 follow-up: local review and opt-in authenticated read
- Select a disposable provider-relative note, link it to a project, and
  explicitly associate its observed vault root with a reviewed historical
  Git snapshot. Reopen to inspect the assertion. A different provider root,
  project, exact-case path or branch tip must not reuse the review.
- Select up to eight private project-linked copies, inspect their exact
  local/snapshot comparison classifications, and confirm the metadata-only
  receipt. Change a link or remove/reimport a selected copy before confirm:
  the stale review must refuse. No transfer or source modification.
- For a future enabled authenticated-read preview, use a disposable test
  repository and a user-created repository-scoped read-only token. Enter it
  only in the dedicated masked native field; never paste it into chat,
  a note, the repository label, the clipboard history, or exported logs.
  Inspect the exact owner/repository and purpose before submitting. On slow
  network, cancel, rotate, background, reopen and try a fresh explicitly
  reviewed request. Verify that a discarded result never appears on another
  screen. A token rejection, rate limit, TLS error or cancellation must not
  retry, fall back to anonymous access or report a connected account.
- If examining a reviewed replacement draft, use a disposable note and
  compare its exact original and proposed content. An offline write intent
  or a successful local bare-repository rehearsal is not evidence of a
  remote push. Never test with real private notes or credentials in Git.

For disposable authenticated read acceptance, follow GitHub's
[personal access token guidance](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens).
Prefer a short-lived fine-grained token restricted to the disposable
repository with Contents read and the required Metadata read permission.
Revoke it after testing. A successful public repository read cannot prove
access to a private repository or that write permission exists.

## QA29 preview follow-up (physical, still pending)

- In the opt-in preview, use a disposable repository and a short-lived scoped
  read-only token. Review exact note source and every escaped body page. Try
  discard, then a new selection and separate keep-copy consent. Reopen app and
  confirm exact bytes and historical authenticated origin. Try duplicate,
  cancellation/back, background/rotation and missing/stale selection. Never
  send the token or private body in chat. Revoke test token afterward.
- Confirm restricted copies remain local: no project-link, export, compare or
  agent-share action is offered from the restricted reader; no remote mutation.
  A credentialed historical local copy is not an account connection or sync.
- In the default preview, observe the same read-only historical checkout plan
  feature on an eligible public snapshot. Verify exact path/blob/digest,
  bounded pages and discard. No folder or note copy is created.
- Test 200% text, TalkBack, long Unicode/control sequences, secure-window and
  Recents protections, split screen, rotation and cancellation. No private
  content should be offered to external systems by the app. Host tests and
  non-debug signed ARM64 packaging do not establish these device outcomes.
- The two QA29 variants share one separate preview package and signing key.
  They may replace one another in an install-over test; keep earlier QA28
  installed separately to preserve its data. Use only disposable test data.

## QA30 isolated checkout device acceptance (pending)

Use a disposable public repository with nested Unicode/CRLF Markdown notes.
Select two exact eligible path/blob pairs, remove/reselect, inspect every
page and explicitly confirm the fixed private destination. Verify publication
status, durability and exact readback separately. Never select a live source
vault or expect a Git worktree. Leave during work and reopen history; uncertain
entries must not be interpreted as a safe retry. Test no-clobber, cancellation,
rotation/background, process death and history refresh, 200% text/TalkBack,
secure screen and Recents. Use disposable data only. Physical device, original
vault synchronization and live authenticated writes are still unverified.
