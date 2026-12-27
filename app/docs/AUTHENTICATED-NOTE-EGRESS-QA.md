# Authenticated private-copy egress boundary (QA29 acceptance plan)

## Scope and evidence

Baseline QA28 (`b28d142`) has no persisted authenticated notes. Its credentialed
review artifacts are intentionally discarded, so authentication-specific egress
tests cannot yet be meaningfully executed against a persisted copy. This is an
implementation/acceptance plan, not evidence of completed integration or phone
testing. See [authenticated note private-copy design](AUTHENTICATED-NOTE-PRIVATE-COPY-DESIGN.md)
and [Android private review QA](PRIVATE-REVIEW-ANDROID-QA.md).

A successful one-time authenticated read and a confirmed **keep a private copy**
decision authorize local admission only. They do not authorize a destination,
recipient, project association, subsequent credential request, write or sync.
A credentialed observation does not establish private-repository status,
account ownership, current Git tip or write permission. A later egress feature
must have an independent product decision and exact, explicit scope review;
QA29 default is denial.

## Enforce at the data boundary, not just UI

| Path | Baseline source and state | Required QA29 guard |
|---|---|---|
| Exact private-note export | `memory_note_export::review_private_note_export` reads one validated locked snapshot, prepares body, generic filename and digest; `confirm` rechecks identity and entire note. Android SAF transfer is separate. | Reject `note.authenticated_git_source().is_some()` immediately after snapshot read and **before** constructing preview/body/digest. Existing confirm must call the same guarded review again. No picker or artifact on denial. |
| Simulated agent context | `memory_context::ContextPreview::prepare` validates current unfinished assigned simulated recipient, then reads selected project note copies and serializes exact local JSON. `confirm` reconstructs the preview; receipt API calls confirmation. | Reject a selection containing any authenticated copy as a unit before serializing any note into a payload or creating a receipt; guard preparation and fresh confirmation, never silently omit selected copies. Even local simulated context is denied in QA29. |
| Project association and sync/reconciliation | `MemoryLibrary::set_project_link`; `context_notes` and `project_notes_snapshot` feed selected private reconciliation and historical sync planning, respectively. | Disallow adding a project link for authenticated origin, validate persisted authenticated records have no project associations, reject/exclude authenticated copies in project-scope snapshots as defense in depth. Keep independently authorized local remove possible. No conversion into SAF-provider or anonymous/local Git evidence; no sync/replacement plan or local context by relabeling. |
| Note reader, title search, private removal | `MemoryLibrary::get/list/search/remove`; reader and private local navigation. | Preserve exact local bytes and truthful origin; keep raw body, repository labels, paths and provenance in app-private storage/ui only. Never treat links as executable instructions or activate external URLs automatically. Generic reader access is not an approved egress artifact. |

The verified getter must be unambiguous: Some denotes verified authenticated
provenance; None must never be returned for a corrupted or unrecognized
authenticated record that was silently downgraded. Validate evidence version,
MAC, source scope, identity and body before making a note available. The exact
imported data may itself contain credentials; rejecting unexpected credential
entry/echo does not constitute secret scanning or guarantee safe note content.

## Required adversarial fixture matrix (host/mock)

Use a sealed authenticated read fixture produced by the existing private mock
transport; do not expose a public authenticated artifact constructor for tests.
Use synthetic canaries and temporary app-private roots only. No real credentials
or remote writes. Assert negative errors are static, do not reveal private
owner/repo/path/body, and do not create egress artifacts.

1. Approved authenticated copy: reopen, get, list, local title search and remove
   work; private body bytes including UTF-8, BOM, CRLF and missing final newline
   survive when eligible. Verified authenticated origin remains distinct.
2. Direct exact-export review rejects authenticated note ID before preview;
   ordinary, local snapshot, public-origin and verified provider controls still
   prepare as before. Confirm cannot return an approved export if fresh
   authenticated-origin policy fails. No destination or SAF callback requested.
3. Adding project association using the public store API rejects authenticated
   note, makes no change to existing snapshot or unrelated copy, and cannot be
   retried through alternate project IDs. An invalid persisted authenticated
   project link fails closed. A genuine previously linked non-authenticated
   control still supports legitimate association.
4. Context prepare with assigned simulated recipient, authenticated selection,
   and mixed authorized + authenticated selection rejects; no partial JSON or
   context-preparation receipt. Confirm rechecks the same policy; stale
   authenticated selection, wrong root or origin tampering cannot bypass.
5. Private reconciliation and sync comparison/draft attempts never infer an
   authenticated note is a project provider copy, remote-authorized snapshot,
   or absent observation from matching path/blob/body alone. Any attempted
   origin graft, legacy downgrade or copied evidence across IDs/roots fails.
6. Exact authenticated and anonymous/local/SAF copies with identical content
   and path retain distinct source identities. Exporting an independently
   imported non-authenticated control, after its own exact review, is not a
   promotion or implicit conversion of the authenticated record.
7. Tampered origin/version/key, path/body/blob/ID, truncated store, copied state
   or cross-root evidence after reopen rejects before export or context guard
   can see a silently relabeled note. Remove only either provenance evidence
   or its separate restriction marker: reject. Deliberately deleting both
   from an otherwise valid legacy unsigned private snapshot is a distinct
   adversarial disk-rewrite/anti-deletion problem; a per-note MAC alone cannot
   prove they were ever present or distinguish an ordinary manual import of
   identical bytes. Document this limitation; do not claim arbitrary disk
   tamper or rollback prevention. Original validated data remains unchanged.
8. Inspect local preparation/export/journal files and sanitized errors: no
   authenticated body, private source labels, raw response, token, authorization
   header, provider URI or account identifier introduced into those metadata
   artifacts by failed operations. The private note file itself necessarily
   contains the private selected body and its verified provenance.
9. A denied egress request must not prevent local private reading/removal of a
   valid authenticated copy. Quotas and atomic failure semantics remain checked;
   no destructive source action.

## Controller and Android acceptance (not device evidence)

- Use one-time masked credentials and a distinct full source/body review +
  explicit keep-copy confirmation. A canceled, stale, backgrounded or
  rotated entry/review cannot save a copy through an old callback.
- Label retained authenticated copies as historical credentialed reads, not
  verified connected accounts or public snapshots. Hide or explicitly disable
  project association/export/agent context/sync affordances; core denial
  remains authoritative even if a stale native action is invoked.
- Verify large text and TalkBack can read the entire private escaped review;
  external URLs inert, private note screens FLAG_SECURE, no autofill,
  accessibility text/logging overexposure, screen recording or autosave of
  credential fields. No claim of heap erasure or encrypted storage.
- On exit/loading/reopen, persisted private notes are available locally, but
  no old review/credential/destination/receipt is reusable. Handle canceled
  operations without network retries. No app-state migration or storage writes
  merely from an unavailable authenticated egress action.
- Verify actual physical device with a separately authorized disposable private
  read target when available. No real authenticated remote change, account
  connection or GitSync/Obsidian end-to-end claim follows from host fixtures.
