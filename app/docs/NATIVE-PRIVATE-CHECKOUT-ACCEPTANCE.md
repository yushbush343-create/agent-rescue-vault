# Native private Markdown checkout subset — QA29 preview and acceptance contract

**QA29 implements a read-only one-note native plan preview, not native
checkout publication.** The current Rust core and
desktop CLI can prepare, publish, and read back explicitly selected historical
Markdown subsets. They do not create a Git worktree, open a live vault, execute
hooks, synchronize, commit, merge, push, or establish remote authority. The
Android tree screen now exposes a protected preview for one explicitly
selected exact eligible path/blob from its retained typed historical snapshot.
It does not fetch again, select or create a destination, save any note, approve
publication or imply a full Git checkout. Multi-note selection and a separately
approved isolated publication worker remain future work.

## User journey and data boundaries

1. **Historical snapshot.** Start from the already-reviewed typed
   VerifiedPublicGitSnapshot obtained by the existing public tree workflow
   (or an explicitly authorized local snapshot supported later). Keep one
   exact immutable snapshot per session. Display historical origin, selected
   commit/tree, and a warning that this is not the current branch or verified
   vault identity. A metadata-only tree response without the typed object
   cannot start a checkout; never silently re-fetch or switch a branch.
2. **Select notes.** Progressive disclosure in the existing Memory tree
   results. Separate action, "Prepare private Markdown subset"; no default
   checked items. Allow only exact eligible Markdown path + blob pairs from
   that retained tree, maximum 16 notes, 64 KiB each, 1 MiB total, path depth
   16. Show selected note count/bytes and reversible selection across pages.
   Never infer a selection from title, search result ordering, filename
   similarity, hidden folder or previous project. Reset selection when the
   retained tree, selected project, session or activity instance changes.
3. **Review copy.** Show exact historical source and selected note labels
   only inside the protected screen. To authorize content copying, let the
   user inspect each selected exact note in bounded inert/plain-text pages
   (as in existing private note reviews). The independent Rust API now
   provides `PrivateCheckoutPlan::review_note_body(index)` for an exact
   immutable selected UTF-8 body in manifest order and source label getters
   (`CheckoutManifest::owner/repo/branch`). Out-of-range returns none; no
   filesystem access, network call or approval is triggered. The native
   integration now implements bounded inert paging and protected presentation
   for one exact path/blob; never substitute an unrelated network fetch or mutable disk
   note. Escape directional/control characters; preserve raw
   UTF-8 bytes for digest/materialization. Show pages opened, with no confirmation or approval offered in QA29.
   Future native publication must require the user to visit all pages
   and explicitly confirm. Show a private generated destination leaf ID,
   selected note count, and bytes; source metadata/digest and page visits
   belong solely to the exact current review. A changed selection, destination
   ID, project, retained snapshot, review generation or cancellation invalidates
   approval. Do not automatically re-approve by comparing a newly calculated
   digest to itself.
4. **Publish isolated subset.** Java's existing nativeCreate uses
   getFilesDir() for internal state. A future worker may use an independently
   approved dedicated application-private rehearsal parent under that trusted
   internal root, not a SAF URI, synced vault, source checkout, Downloads,
   externally granted tree, or arbitrary typed filesystem path. Prepare the
   root owner-only and no-follow only after authorized action; if initialization
   fails, show the error and do not fall back to shared storage. Use the
   consuming ApprovedPrivateCheckout and existing atomic no-replace publisher
   on a single bounded background worker. No paths or body bytes should
   cross Java/JNI worker callbacks; return status/counts only. Do not reuse
   destination ID after cancellation/unknown publication without explicit
   observation. No auto overwrite, automatic cleanup of completed copies,
   source editing, provider access or network activity.
5. **Outcome.** Distinguish unpublished error/cancel from published with
   durability confirmed and published with final durability unknown. Avoid
   saying "saved" on an unverified callback. After publish, count-only
   readback via the same retained PrivateCheckoutPlan (or regenerate exactly
   from the same immutable snapshot/selections/destination and retained
   digest, without deriving approval from the new plan). Verify manifest
   bytes, selected file bytes and complete observed path namespace; reject
   tampering, missing/unexpected entries, aliases and ordinary detected races.
   Readback is a point-in-time observation, not a transaction, new approval,
   proof of who wrote a directory, transitive path authority, or permanent
   guarantee. No repair on failure. If tampering/identity changes, tell the
   user "Could not verify this private subset; no repair attempted."
6. **Lifecycle.** Retain only the exact immutable plan while a review or
   guarded worker is active; release promptly on navigation/cancel/rotation/
   new project or later result. A worker that has crossed atomic publication
   cannot be cancelled as if no directory exists. Reserve an exact destination
   ID and operation/session generation before dispatch. Reject stale callback
   publication into another screen or project. After process death, a lost
   reviewed snapshot cannot be reconstituted from the stored manifest alone.
   Show historical outcome only if a prior durable metadata receipt actually
   exists (not currently implemented); otherwise report unknown. Independent
   re-verification requires the original reviewed inputs/digest, or fresh
   explicit review of the same historical contents, never a silent branch
   refresh. No auto retry after uncertain publication.

## Minimum host and emulator/device acceptance gates

| Fixture/action | Required observed outcome |
| --- | --- |
| Two nested CRLF and Unicode Markdown notes, one unselected eligible note, hidden file and config file | Selected exact bytes and only those paths plus deterministic manifest in one private new directory. No source or .git mutation; no other paths copied. |
| Select, reverse page order, reselect, search, wrong-case or stale blob | Stable exact reviewed selection; no title-based mapping, duplicate, hidden, unreviewed or ambiguous path. |
| Decline review, Back, missing typed tree, stale digest, changed destination ID | No materialization, no background re-fetch. |
| Concurrent double-tap with different plan selections, existing destination/link | At most one atomic publication; never overwrite, merge, or replace. |
| Unexpected file, modified bytes or manifest, directory rename, FIFO, symlink and hardlink | Readback rejects without opening unexpected bodies or mutating/repairing files. |
| Same reviewed snapshot under different project/session or authority | Fresh context review required; no old callback/digest reused as authorization. |
| Android kernel/filesystem lacks renameat2 NOREPLACE or final parent fsync fails | Refusal before publication, or explicit "published; durability unknown" after atomic rename. No fallback. |
| 200% text, TalkBack, portrait/landscape, slow/low-memory Tecno device | Legible headings, selectable native controls, deterministic focus, no hidden privileged action. Verified progress/status is truthful; no fabricated percentages. |
| Worker cancel, rotation, background, process kill before/during/after publication | No stale result on unrelated screen. Observe exact candidate after possible publication before retry. |
| Privacy inspection with disposable non-sensitive fixture | Secure-screen/recents policy retained. No body, labels, filesystem paths, provider IDs, credentials or raw packets in logs/telemetry/callbacks. |

For device testing use the Tecno Spark 10 Pro and disposable fixture notes only.
Record Android version, APK version/signature, exact expected and observed
outcome, responsiveness and approximate memory/time, and whether security
and accessibility checks actually ran. Host tests verify the Rust logic but
cannot establish physical runtime, OS storage privacy, screen-reader behavior,
provider/GitSync integration, or production readiness. Failure of any gate
keeps native checkout acceptance open. Full Git worktrees, live vault
synchronization, real authenticated push and agent delivery are out of scope.

## Evidence currently available

- Existing Rust checkout planner, materializer and count-only readback tests
  validate exact eligible notes, reviewed digest, no-replace publication,
  selected namespace and ordinary detected file/directory changes.
- Desktop CLI preview/materialization/readback uses explicit historical packet
  inputs, one separately selected private parent, and no network or real Git
  process. Git in tests runs only within temporary fixture repositories.
- QA29 Android host controller reviews an exact one-note plan, including
  Unicode/control pages from a real temporary Git fixture, invalid selection,
  stale source/project, back and lifecycle cancellation. No folder/library
  writes occurred. Java secure-screen checks and ARM64 build are separate from
  physical Android acceptance. The plan may remain transient in Rust memory
  while paused; the protected hierarchy detaches and plan invalidates before
  resume/configuration redraw or session destruction. No native publication.
