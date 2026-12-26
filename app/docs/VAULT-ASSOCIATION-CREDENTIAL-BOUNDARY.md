# QA27 Android vault association and credential boundary

Scope: read-only research and host-tested authority/entry policy foundation.
No credentials, actual account connection, remote mutation, credential
storage, new SAF permissions, or physical Android verification in this wave.

## SAF is not a Git repository API

- Android's Storage Access Framework exposes content-provider documents and
  user-selected directory trees through content URIs. The provider document
  identity is opaque and is not a normal filesystem path. A persistable grant
  requires the app to explicitly take it; Android 11 and newer restrict certain
  roots and system directories. Agent Rescue keeps one-shot read selections
  and never requests broad storage or persists tree grants in this flow.
  Sources: [Android document-provider model](https://developer.android.com/guide/topics/providers/document-provider),
  [SAF shared documents](https://developer.android.com/training/data-storage/shared/documents-files),
  [Android 11 storage restrictions](https://developer.android.com/about/versions/11/privacy/storage).
- The selected-root provenance already stored by Agent Rescue is historical,
  provider-relative evidence on imported private copies, not proof of a live
  Obsidian installation or a current Git working tree. A future association
  explicitly uses an existing provider-verified, project-linked anchor copy,
  an exact reviewed Git target and the association revision. Rust must verify
  actual origin, scope, project linkage and revision again before admission
  and commit. A display label or Java boolean alone cannot prove these facts.
- [ViscousPot GitSync](https://github.com/ViscousPot/GitSync) is a separate Git
  client that manages its own local repository and remote, with manual and
  background synchronization options. Its folder choice, credentials and
  status are not supplied merely because Agent Rescue sees a SAF tree.
  Keep manual GitSync as a separate, owner-managed operation. Do not read its
  private files, account tokens, browser sessions or service state; do not
  trigger app-open/accessibility automation or import broad filesystem grants.
- No live local Git status or checkout, push, pull, merge, implicit ancestry,
  automatic synchronization, or assertion that two vaults are the same follows
  from a reviewed local association. A later authorized transport must have
  its own reviewed destination/actions and exact stale-tip checks.

## Credential storage, when explicitly implemented

Android Keystore is suitable for protecting app-generated encryption keys.
Key material is designed to stay non-exportable; security level and hardware
enforcement depend on the device/key configuration. Use AndroidKeyStore with
a narrowly scoped AES/GCM key, randomized encryption IV, authenticated
context metadata and a bounded versioned ciphertext format. Do not claim
StrongBox/hardware protection unless observed. Fail closed on missing,
invalidated or inaccessible keys; never silently fall back to plaintext or a
new key that cannot authenticate old ciphertext. Keep credential operations
off the UI thread. No real key is created and no ciphertext is stored in
this wave.
Sources: [Android Keystore system](https://developer.android.com/privacy-and-security/keystore),
[KeyGenParameterSpec.Builder](https://developer.android.com/reference/android/security/keystore/KeyGenParameterSpec.Builder).

A future implementation must separately design key recovery/removal, token
revocation, app-private persistence and backup exclusion, provider scope and
permission review, user approval, and actual device integration. Revoking
local access or deleting ciphertext does not revoke a token at the service.
No password, PAT, account extraction or hidden credentials in GitSync,
Obsidian, SQLite, project/receipt metadata, logs, Git, startup state or
generic action payloads.

## Credential entry lifecycle (proposed platform integration)

- Only after the exact destination and permission scope have been reviewed,
  mount a masked password input on a protected Window. Use FLAG_SECURE before
  mount; clear only after leaving the sensitive view and rendering the next
  non-sensitive frame. Disable saved view state/autofill/content capture where
  supported and request no IME personalization/extraction. Android security
  flags reduce disclosure; they are not absolute against a compromised OS,
  accessibility service, keyboard, or explicit autofill request.
  Sources: [Secure sensitive activities](https://developer.android.com/security/fraud-prevention/activities),
  [EditorInfo IME options](https://developer.android.com/reference/android/view/inputmethod/EditorInfo),
  [View autofill/content capture](https://developer.android.com/reference/android/view/View).
- Use a separate typed, one-shot credential callback, not the generic
  String-valued nativeAction route or ordinary input replay. On explicit
  submit, feed the mutable editable CharSequence directly to the bounded
  CredentialEntryPolicy. It copies only printable ASCII (max 512 bytes)
  to a mutable byte array, invokes a trusted synchronous sink and wipes that
  buffer in finally; it does not retain the credential. This is not a promise
  that JVM, JNI, the IME or OS has erased every memory copy. The caller must
  also clear the editable field and drop references on submit, pause,
  navigation, rotation, cancel, destroy, or any failure. No secret draft
  restoration even if the destination remains the same. Do not log or render
  callback exceptions.
- Begin/submit are bound to the exact active session, request and non-secret
  scope label. Each gate belongs to one Activity session and accepts monotonically increasing
  request IDs, including after discard. Wrong or stale attempts cannot consume current entry. Matching
  attempts consume authority even if validation/approval/sink fails; the next
  attempt requires a new explicit entry. Do not collect a credential until a
  real reviewed storage/transport sink exists.

## Association lifecycle policy

VaultAssociationPolicy is main-thread-only and retains only ephemeral
non-secret review fields: session/request, exact display target, revision
and anchor copy ID. The anchor is accepted only from an intended trusted Rust
snapshot result with verified provider provenance and project association;
approval must match all of the currently reviewed fields and consumes the
review at the callback boundary. Java does not establish GitHub URL validity,
live folder identity, or persist a mapping. Rust is the authoritative boundary.
Use one gate per Activity session with monotonically increasing request IDs.
Drop the review on navigation, recreation, cancellation or stale scope; never
auto-select a replacement anchor.

## Verified scope

The host tests exercise synthetic values only: stale sessions and requests,
wrong review tuple, one-shot approval/failure, invalid labels and IDs,
credential bounds and character rejection, no String conversion, observed
overwrite of the temporary policy byte buffer, and cancellation. They do not
instantiate Android Keystore or an actual password view, connect an account,
reach a provider, or certify UI/IME/runtime behavior. Integrate with the
separate typed Rust boundaries and run physical Android acceptance before
making any credential storage, account connection or synchronized-vault claim.

## QA27 wave 2: typed worker and masked-input adapter

The new CredentialWorkerPolicy accepts an immutable reviewed operation:
one exact GitHub owner/repository, session/request, and either read-only ref
discovery or one reviewed shallow tree branch/commit. Matching user submission
consumes that review once. Username and token are independently copied out
of mutable CharSequence input to bounded ASCII byte buffers (39 and 512 bytes,
matching Rust transport input constraints), never converted to Java Strings.
The task owns them while queued; an off-main-thread trusted synchronous
operation consumes the buffers only once. The task wipes both arrays in
finally after success or failure. Queued cancellation wipes immediately;
if the operation already started, cancellation suppresses delivery and
retains the worker reservation until it returns, then wipes the buffers.
This cannot promise to interrupt native I/O, erase every memory copy or
remove bytes already sent in an approved operation.

SecureCredentialFields is a small Android API 26+ adapter for a dedicated
username field and masked token field, with FLAG_SECURE, no saved view state,
content-capture/autofill opt-out, password transformation and no personalized
IME learning or extraction. Its one-review instance binds the exact mounted editable fields, clears both
on submit/discard and drops its own references; caller must also drop view
references. Stale views cannot clear a newer review or discard its worker. Android's lifecycle may recreate
an Activity or enter pause without destruction, including multi-window or
configuration changes. Invoke discard on navigation, cancel, onPause,
onConfigurationChanged, destruction and every worker-launch failure; do not
restore credential fields from state. Do not collect credentials on a
generic action or retain the submitted bytes in a Java String, callback,
saved-state fragment, or unscheduled task.
Sources: [Android lifecycle](https://developer.android.com/guide/components/activities/activity-lifecycle),
[Android input types](https://developer.android.com/reference/android/text/InputType),
[secure sensitive activities](https://developer.android.com/security/fraud-prevention/activities),
[EditorInfo](https://developer.android.com/reference/android/view/inputmethod/EditorInfo).

The adapter is compiled but not attached to RescueActivity in this wave.
A future integration must also reserve the shared network/storage gate before
entry, clear the actual fields on each lifecycle exit, call only the typed
Rust worker using the exact reviewed request, and validate the live native
session/request again before delivering a non-secret status. The credential
task's separate process-wide reservation prevents multiple pending/running
credential buffers even across Activity recreation, but does not substitute
for the shared reference/tree/note/network gate. No actual account operation,
token entry, token persistence or Android runtime verification is claimed by
the host policy tests.

## QA27 wave 3: private Activity bridge (native route not connected yet)

RescueActivity now contains a dedicated, private renderer entry point and
worker/callback ABI for later typed native integration:

- addCredentialFields(long requestId, String owner, String repo, String branch,
  String reviewedOid, int purpose) — only call after the exact native review
  and request registration. Purpose 1 is one authenticated refs read, with
  empty branch/OID; purpose 2 is a reviewed exact shallow tree.
- nativeFetchAuthenticatedGit(long session, long requestId, String owner,
  String repo, String branch, String reviewedOid, int purpose,
  byte[] username, byte[] token) -> boolean — invoked once, off main thread,
  with temporary mutable credential buffers. Rust must consume/zero its copies
  and atomically match the pre-registered exact request. The worker keeps a
  typed candidate on the Rust side; Java receives no body, Git pack, or secret
  response.
- nativeAuthenticatedGitResult(long session, long requestId, int status) —
  1 means typed result ready, 2 failure, 0 canceled/discarded. Status 0 does
  not prove the network call never started. Rust must match session/request
  and current reviewed purpose, discard stale registry results and clear
  pending state; it must not fabricate success without a typed candidate.
- discardAuthenticatedGit() — silent Java cancellation after Rust invalidates
  its exact request.

The Java entry is not assigned to generic nativeAction input, and requires a
fresh strictly increasing native request per Activity session. It validates
conservative target shapes, rejecting common case-insensitive GitHub token
prefixes at the start of destination/branch components, without claiming this
detects every possible secret. The shared network reservation is taken before
mounting the dedicated protected fields, and blocks overlapping storage,
public-ref/tree/note and credential operations. Submit consumes and clears
the exact fields, removes entry controls, and leaves only explicit cancel
while the bounded native read runs. Navigation, redraw, pause, rotation, Back
and destruction discard entry and prevent late callback delivery. Queued work
is wiped without sending; a running worker retains the reservation until its
native call returns and buffers are wiped. Java cancellation sends a
token-scoped asynchronous status, never a synchronous re-entry during render.
Do not rerender/reuse a canceled credential request: native integration must
require a fresh explicit review/token. No target, credentials or request are
saved in Activity state.

The ABI is reflection-tested without initializing the Activity or loading JNI,
and the worker/shared gate composition is tested on host. The Kotlin/Java
framework behavior, keyboard masking, provider response, screenshot protection
and actual native lifecycle remain physical-device gates. The credential
renderer is not called anywhere in the Rust UI this wave; do not surface it
until the native review/controller/token registry and JNI symbols are
integrated, tested and guarded. No actual credential or account was used.

## QA27 wave 4: opt-in package and native lifecycle gate

Authenticated Git is disabled in the default Java **and** Rust build.
The committed AuthGitBuildConfig.java sets ENABLED=false; its private
credential-entry method compiles to a no-op. The normal APK build does not
enable the Rust authenticated-git feature. Use the explicit APK_AUTH_GIT=1
build option only for an approved credentialed-read preview:
it enables the Rust feature and generates an ENABLED=true Java class only in
the disposable build staging directory, never modifying the committed source.
The native package symbol gate requires exact fetch, result, and lifecycle
discard JNI exports in an enabled build; default builds reject either
credential fetch/result export (an inert discard-only stub is optional).
The host runner compiles both Java variants, inspects the default no-op and
opt-in credential-entry bytecode, tests the reflected enabled flag, repeats
credential policies in the opt-in variant, and exercises synthetic symbol
inventories. These checks do not perform real credentialed HTTP.

The new nativeDiscardAuthenticatedGitState(long session) is called only in
the enabled Java build on OS onPause/onConfigurationChanged, after clearing
Java entry and canceling its request. This synchronous lifecycle callback runs
outside native renderer re-entry; the native side must retire the exact
session's registered request and any completed credentialed results before
renewed presentation. A running network slot remains occupied until the
native worker actually returns. User Back/navigation still uses exact Rust
controller cancellation and the silent Java discard helper.

The reviewed private target, one-time-read review, credential entry and
credentialed refs result screens are protected by the secure-window policy.
The owner/repository draft is exact nonsecret metadata, not a credential
field; UI does not restore this draft after lifecycle refresh and refuses a
known GitHub token-prefix paste without turning it into a generic JNI String.
This is a conservative accidental-paste guard, not a general credential
scanner. Rust must independently reject invalid targets and require a fresh
explicit review after lifecycle invalidation.

No real credential, account, repository mutation, synchronization or
physical Android runtime verification is implied by the opt-in build gates.


## QA27 wave 5: separate credentialed shallow-tree review

The Java renderer contract admits exactly purpose 1 (refs with empty branch/OID)
or purpose 2 (one exact reviewed branch and lowercase SHA-1 commit). A single
typed immutable Review.fromRenderer boundary constructs the credential task;
the same review supplies its wire purpose on the native worker call. No
receive-pack/write purpose is available through this Java widget, including
malformed/unknown purpose values. Branch shape checks mirror full refs/heads
syntax for ordinary ASCII labels; Rust remains authoritative for Git validation
and actual scope. Common token-shaped label components are refused.

Credentialed refs and shallow-tree result screens are private and protected
by the secure-window policy. Their explicit Previous/Next controls focus the
new Branches/Markdown paths page counter and retain normal scroll/accessibility
navigation. Selecting a reviewed historical credentialed ref does not authorize
a tree request by itself. Rust must register a new exact review token; Java
requires newly entered username/token buffers, never reuses the earlier
credentials or approval, and rejects stale purpose/scope/review objects and
duplicate completions. Cancellation after a native worker returns but before
UI delivery still discards the result. Tests observe both old and new synthetic
credential buffers overwritten and verify the exact typed reviewed branch/OID
and purpose passed to the test worker, not a live server.

The repeatable host runner checks default Java bytecode is a no-op, enabled
bytecode contains the typed renderer contract and masked-field path, runs
all host policy harnesses and repeats credential source/ABI/ownership tests
on the generated opt-in class variant. Both feature variants compile against
API 35; shell tests verify exact JNI symbol gates. Actual authenticated HTTP,
physical Android behavior and GitSync synchronization are still separate gates.


## QA27 wave 6: private offline replacement review

The offline replacement draft/attempt UI has no new Java credential purpose,
no authenticated write widget and no remote operation. Its five screens are
protected by the secure-window policy; author/email/timezone/time/message
inputs disable saved view state, autofill, content capture, keyboard
personalization and automatic Java draft restoration. The byte-budget filter
checks the complete hypothetical edit in UTF-8 without normalization or
silent truncation, with Rust retaining authority over format, scope and exact
review. Conservative known credential-pattern metadata paste guards clear the
input without a generic credential String. Unsubmitted Java field contents
are logically cleared on lifecycle/navigation; already submitted Rust draft
data is separate. Exact review bodies remain inert paged text, not editable
input. Offline planned/receipt/history screens disable motion/confirmation
pulses and navigate to the current page counter on explicit paging controls.
No local planned state is evidence of committed or synchronized remote data.

## QA27 wave 7: separate exact credentialed Markdown read

The dedicated opt-in `addNoteCredentialFields(requestId, owner, repo, branch,
reviewedOid, path, blobId)` renderer requires a new Rust-reviewed request.
The immutable Java review binds both the approved commit and the exact
Markdown path and blob SHA-1. Java checks the bounded UTF-8 relative label,
rejecting invalid controls, surrogate code units, hidden/empty path
components, and invalid/zero object IDs without resolving any filesystem
path. Rust remains authoritative for repository, branch, path, blob and
bytes verification.

A dedicated worker JNI `nativeFetchAuthenticatedGitNote(session, requestId,
owner, repo, branch, reviewedOid, path, blobId, usernameBytes, tokenBytes)`
returns a boolean only; the Rust result registry retains the typed candidate.
The Java status callback remains `nativeAuthenticatedGitResult(session,
requestId,status)`. Legacy numeric purpose 1/2 still cannot select a note
or a write. Both entry routes use the same secure masked fields, exact
one-shot task identity and process-wide network reservation. Leaving clears
entry and invalidates pending/completed results; a running worker keeps its
reservation until completion and cannot deliver a stale result. No
credential is stored or reused. Java receives no raw note body through
this worker callback; only the reviewed Rust-rendered private page is
displayed. The private note review and reviewed result have FLAG_SECURE;
role-1 page metadata (never role-6 body text) anchors navigation.

Both default renderer entry methods and shared mount compile to immediate
return, and the package gate rejects either auth fetch symbol in the
default build while requiring both in an enabled build. This is an explicit
read-only preview; no receive-pack/write credential route, real account,
network verification, persistence claim, or physical-device result.
