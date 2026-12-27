# Authenticated note private-copy persistence — QA29 boundary

QA27/QA28 supported a discard-only authenticated Git note review. QA29 adds
a separate, optional keep-copy review after the complete exact source/body
review. It consumes the sealed approved artifact and a second retained digest
for the exact private library. No credential retention, source edit, export,
agent share or project association is authorized. A historical authenticated
read is not evidence of a connected account, repository privacy, a current
branch tip or a particular permission.

## Implemented boundary and required safeguards

- Consume only the sealed `ApprovedAuthenticatedGitNote` after full exact
  source identity and escaped-body review, and a separate explicit confirmation
  to keep a private local copy. Do not accept arbitrary note strings as
  authenticated observations, raw Git packs, user-entered origin flags, or
  conversions to `ApprovedGitNote`.
- Retain the distinct origin discriminator `AuthenticatedShallowRead`,
  not `LocalSnapshot` or `PublicGitHubShallowFetch`. This means a selected
  snapshot was read via the bounded credentialed adapter, not that the repo
  was private, the token belonged to a particular person, the server checked
  a particular permission, or the branch remains at that tip.
- The private evidence should bind the exact note ID, origin discriminator,
  repo owner/name, branch, commit/tree/blob IDs, relative path label and exact
  UTF-8 bytes into a new domain-separated keyed MAC version. Validate the blob
  SHA-1/type and reviewed path/size/text again at import; never store a raw
  provider URI, account identifier, token, HTTP header, raw response, or
  credential digest. Preserve older evidence versions unchanged and fail
  closed on unknown versions/key loss. Legacy origin must never be upgraded.
- Reuse the existing app-private locked, bounded, atomic memory snapshot
  admission only after designing compatible evidence versioning. Distinct
  source origins are distinct copies even if exact bytes and path match;
  dedupe only exact origin+identity+body. No automatic project association
  or equivalence to SAF provider-root provenance.
- Treat repository/branch/path labels and note contents as private data.
  Render untrusted text as literal paged content, without autofill/logging/
  external link activation; preserve exact bytes, never the escaped display.
  The existing private store is not a guarantee of cryptographic encryption
  at rest. Consider OS-private storage and key backup/recovery behavior before
  allowing persisted authenticated notes. The per-note MAC is evidence
  integrity, not anti-rollback or deletion detection.
- Keep subsequent export, sync, agent sharing and remote writes disabled by
  default. A later export requires its own explicit exact-content review and
  user-selected destination; a subsequent write requires separate scoped
  write-ahead journal confirmation. Neither import nor a read credential
  implies authorization to share or upload private content.

## Verification gates

Before declaring authenticated private-copy import implemented, exercise sealed
mock-fetch → review → confirm → explicit import → reopen; exact source/body
parity and dedupe; local/public/provider/authenticated distinctions; tampered
origin/path/blob/body/version/ID, key loss and wrong-root behavior; legacy
snapshot reopening; quota/atomic failure and private storage lifecycle; no
credentials or raw provider data in disk/log/receipts; cancellation and stale
UI selection; explicit later export/share guards. Physical Android credential
and storage lifecycle testing remains separate. No live authenticated write
or automatic sync is needed for these acceptance tests.

## QA29 implementation evidence and limits

- The app-private snapshot retains a separate restricted marker and v3
  keyed authenticated evidence, mutually exclusive with manual, provider and
  public/local Git provenance. Unknown/invalid evidence, missing key,
  partial marker removal and linked restricted notes fail closed. A complete
  trusted key-and-store copy remains restricted; this is not encryption,
  protection against deletion/rollback, or a defense against a malicious
  attacker removing both origin fields from the legacy unsigned store.
- Sealed mock retrieval tests cover exact bytes, second confirmation,
  concurrent deduplication, quota, root substitution, permission failure,
  corrupt metadata and atomic save failure. Actual egress tests reject
  private export, project linking, context receipts and sync association.
- The feature-on native controller now offers discard or separate keep;
  retained origin remains visible as credentialed historical in both build
  variants. Restricted notes cannot be exported, compared or linked from
  that reader. A one-time synthetic sealed-import fixture reopened in each
  feature configuration without saving the fixture or key to Git.
- Physical Android view/keyboard/lifecycle, secure screen and private storage
  behavior, and a real disposable authorized read remain unverified. Do not
  use real private notes or credentials in the preview until that acceptance.
