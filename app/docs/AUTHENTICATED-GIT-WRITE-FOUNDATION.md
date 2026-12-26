# QA27 authenticated single-note write transport foundation

This is an opt-in Rust core transport interface, not an enabled Android or
CLI push action. It has only been exercised with a module-private fake
HTTP transport and the prior temporary bare-repository protocol rehearsal.
No real write token, authenticated GitHub POST, permission/protection
integration, remote ref update, or native checkout was performed.

## Two explicit approvals and destination identity

An offline `ApprovedGitWriteIntent` alone is insufficient. A caller must
obtain separate explicit permission for the exact destination, path, old
SHA-1 branch tip, generated new SHA-1 commit, immutable plan digest and
write operation, and a provider-issued repository-restricted write token.
`GitWriteScope` and consuming `AuthorizedGitNoteWrite` bind these external
review values independently. `GitWriteCredentials` is a distinct type,
not convertible from read grants. These types do not introspect provider
permissions or prove that user review actually occurred. No credential
acquisition, storage, account switching or automatic execution is provided.

The execution interface independently compares all scope values to the
consuming approved intent. The generated plan can replace only the existing
reviewed note, with one parent commit, changed ancestor trees and exact new
blob. No branch creation, deletion, force, merge, other-file change or
automatic fallback. Current token bytes are rejected in every generated
raw object, scope/object-ID/digest/path metadata, and final encoded request.
Known credential-shaped labels are also rejected before creating the
destination. This does not establish that arbitrary reviewed note content
contains no other secret; actual content must be separately reviewed.

## Transport and post-attempt state

Only the fixed validated HTTPS GitHub receive-pack URLs are derived,
never a caller URL, redirect, proxy, custom CA or credential helper.
Uses the existing authenticated-git feature (static wire logging off,
sanitized errors, bounded deadlines/headers/body, no ambient proxy).
Owned credential and header construction buffers are zeroized on drop;
HTTP/TLS internal or caller copies cannot be guaranteed erased.

1. Fresh receive-pack smart-HTTP advertisement (exact service prelude,
   SHA-1/report-status capability, all bounded validated refs) must contain
   the exact reviewed existing branch and old OID. Credential echoes
   and token-shaped returned labels reject. Preflight failure returns a
   sanitized error without a POST.
2. Encode the approved bounded PACK and exactly one old/new/ref CAS
   command with report-status. Attempt a single receive-pack POST.
   From this attempt boundary, any timeout, HTTP status error, malformed,
   oversized or echoed-token response is `Unknown`, not permission to
   retry. Valid exact one-ref report-status v1 permits
   `ReportedAccepted` or `ReportedRejected`. No raw provider reason
   retained, no second POST.
3. Only a valid accepted report triggers one fresh independently scoped
   receive-pack advertisement GET already covered by the explicit scope.
   Store observation separately: matches reviewed new, matches reviewed
   old, different tip, missing branch, or unavailable. Accepted report
   alone is not a verified observed ref; matching new ref does not prove
   causation. Unknown and rejected do not automatically trigger further
   requests. A later separately authorized authenticated read discovery
   can reconcile unknown state without a write or retry.

The sealed `AuthenticatedGitWriteOutcome` contains only approved source
metadata, report category and independent observation category. It cannot
be deserialized or constructed externally and carries no credential, body
bytes, provider error text or raw response. This does not itself commit a
sync receipt or alter any private-copy association.

## Verification

`cargo test --locked -p rescue-core --features authenticated-git --lib git_authenticated_write_transport::tests`
uses only synthetic tokens with real offline Git snapshot objects. The
mock tests cover exact URLs and one-ref POST framing, destination/path/tip/
digest approval mismatch, token echo and raw object/tree protection,
advertisement/status/cap/size errors, reject/unknown without retry, and
valid report vs independently read ref outcomes. The prior
`git_receive_rehearsal` tests still verify local Git accepts the generated
pack and rejects stale sibling updates in scratch bare repositories.
None of this is a live authenticated GitHub write or actual authorization
proof. Real credential acquisition, protected UI, explicit user permission,
production branch-protection verification and outcome persistence remain
separate work.

### Separately authorized reconciliation read

An uncertain POST is not permission to retry. After review of the original
destination, branch, selected path, old/new SHA-1 IDs and approval digest, the
caller can create a new consuming `authorize_github_write_reconciliation` grant
using ephemeral **read** credentials. `reconcile_authenticated_git_write` makes
one fixed GitHub upload-pack advertisement GET, never a POST; it validates the
bounded SHA-1 response, rejects credential echoes and unsafe ref labels, and
returns sealed metadata for that exact reviewed identity. New/old/different
tip and missing branch are observational classifications; access denial, bad
framing, unsupported object format and network failure are all unavailable.
A matching new tip is not evidence of who updated it, and an old or missing
tip does not authorize another write. No real credential or remote request was
used in the mock tests.

### Exact authenticated selected-note read (no import)

`authorize_github_note_fetch` binds caller-reviewed repository, branch, SHA-1
tip, Markdown path and blob ID to ephemeral read credentials. The consuming
`fetch_authenticated_git_note` operation checks the fresh exact tip through
upload-pack discovery and bounded depth-one retrieval, confirms the path/blob
in its verified wanted tree and extracts only the selected blob. It rejects
invalid UTF-8, unsupported body controls, blank/oversized content, and even a
short current-token echo in decompressed selected bytes. The separate sealed
`AuthenticatedGitNoteReview` retains exact immutable body/identity and a
domain-separated digest. Display the whole escaped plain-text preview; only an
explicit exact digest confirmation creates an `ApprovedAuthenticatedGitNote`.
Neither type converts to public/local origin or authorizes import, persistence,
write or automatic network action. The review is not proof of private-repo
status or provider permission enforcement. Tests use genuine local Git bytes
with a fake HTTP adapter and no live credential/network usage.
