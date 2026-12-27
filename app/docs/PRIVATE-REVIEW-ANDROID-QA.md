# Private review Android acceptance (physical device pending)

Host policy and Android API 35 Java compilation do not certify a rendered
screen, TalkBack, IME service, screenshot protection or provider behavior.
Run on the Tecno Spark 10 Pro at normal and 200% font size, dark/light,
portrait/landscape; repeat with TalkBack and system animations disabled.
Use only disposable public/example notes and locally created dummy notes.
Run the host gate first: bash app/android/test-policies.sh /path/to/android-35/android.jar.

1. Open **Imported notes**, **Read note**, **Note relationships**, **Choose
   comparison**, **Compare copies**, and **Remove copy**. Screenshot and recent
   task capture should be blocked while content is visible. Repeat for private
   folder review, Git note request/wait/review/result, exact context review,
   local receipt/history, and path label entry. Navigate directly out to
   Overview and check that no prior private frame appears; screenshots should
   work again after the non-private screen has rendered.
2. Type Plans/Café Note.md in the manual path label and selected-vault path
   fields; rotate or temporarily background the Activity without submitting.
   Same-destination in-memory draft, selected range and focus should survive
   redraw; keyboard must not auto-capitalize/replace characters or surface an
   autofill prompt. Process death should not restore the private input draft.
   No credentials or sensitive real names should be used in this test.
3. Open a synthetic long private note containing Unicode, lengthy unbroken
   lines, visible marker brackets and Markdown. At 200% font, check wrapped
   exact-review text, page counter, scroll indicator, and reachable Previous,
   Next, approve/import and discard controls. No automatic link action,
   ellipsis, horizontal clipping, inserted hyphens or overlapped buttons.
   On Next/Previous, repeated source metadata remains above but the current
   page counter is brought into view; explicit scroll upwards can revisit the
   source metadata. First entry must begin at the normal top.
4. With TalkBack, swipe through page counter, source labels, exact page content
   and buttons in order; Previous/Next should focus or announce the new page
   counter without silently activating controls. Verify every page can be
   traversed and no focus trap appears when scrolling or orientation changes.
   Receipt history should announce each row and both page navigation controls.
5. Start a bounded explicit source operation and discard while pending, then
   reopen and retry. Old callback must not populate the fresh screen; shared
   work-reservation limits must remain intact. No silent automatic retrieval,
   source modification, import approval, or external delivery. If a provider
   stalls, report the blocker rather than claiming cancellation stopped I/O.

Record device model, Android version, font/display size, theme, orientation,
TalkBack state and actual pass/fail for each item. This document is a checklist,
not evidence of a completed physical acceptance run.

6. Review a disposable imported private note export through every page, then
   choose a new document only after explicit approval. The generated filename
   must be note-{id}.md, never the private source title/path. Reopen the selected
   copy and compare exact UTF-8 bytes, including BOM and line endings where
   present. Cancel before approval or in the system picker and verify no bytes
   were written. Rotate or recreate Activity during picker/write and verify
   stale results cannot select a fresh export; an interrupted provider write
   may leave an empty or partial file, so check the selected destination.


## Credentialed read preview: additional physical acceptance (not completed)

Use only an explicitly opted-in build; the ordinary build must never expose
credential entry. First exercise cancellation and masking with disposable
synthetic input without submitting an external request. A live private-repo
test requires the owner's separate intentional approval and user-entered
read-scoped token for a disposable authorized test repository, directly in
the protected native field, never in chat, screenshots, logs or notes.

1. At normal and 200% font size, dark/light and portrait/landscape, open the
   exact credentialed target review, one-time review and masked entry.
   Verify the displayed owner/repository and read purpose. Username and token
   fields must be distinct, token masked, no saved/autofill suggestions or
   keyboard personalization, no credential in recent-app snapshots or
   screenshots. A known token-shaped paste in the ordinary target field
   should be cleared, not treated as a repository.
2. Enter dummy text then cancel, Back, background, rotate or recreate the
   Activity before submission. Both fields must clear; reopening requires
   a new explicit review/token, not restored text. Check that a stale callback
   cannot populate the replacement screen. With TalkBack, labels and cancel/
   submit controls must be reachable and must not announce plaintext token.
3. After separate authorized refs read, choose a branch and confirm the
   exact reviewed tip before opening a fresh masked credential entry.
   Verify the previous username/token are not restored, stale review/tip
   cannot silently retrieve a different tree, and only bounded tree metadata
   (not note bodies or checkout) becomes visible. No submission may happen
   automatically on page navigation, rotation or app resume.
4. At 200% font and TalkBack, visit previous/next Branches and Markdown paths
   pages. Source labels and SHA-1 fields must wrap without ellipsis or clipped
   controls; page counter should receive focus/announcement without activation.
   Screenshot protection must remain active for private refs/tree results
   and only clear after a nonprivate replacement screen is drawn.
5. Cancel while credentialed read is running, background immediately on
   completion, and retry from a fresh review. A departed result must not
   reappear. A running native read may finish despite cancellation; do not
   imply network I/O was forcibly stopped. Other storage/network work remains
   blocked until the actual worker returns. No credentialed write or push
   controls should exist in this preview.

Record device/build feature flag, actual runtime observations and failures.
Do not mark these physical acceptance items complete from the JVM/SDK gates.


## Offline replacement draft and attempt history (physical acceptance pending)

Use a disposable already-imported private note and local offline draft only.
No credential entry, authenticated write, push, remote mutation or actual
provider access is required by these tests.

1. Verify screenshot/recent-task protection in Replacement commit details,
   Review offline replacement, Local replacement planned, Sync attempt
   journal and Review cancel planned attempt. Exit to Overview; the private
   frame must remain protected until the replacement view is drawn.
2. At normal and 200% text size, enter dummy author name/email, Unix seconds,
   timezone and commit message. These are exact explicit metadata fields:
   no autocorrect/capitalization, autofill, personalized keyboard learning,
   extracted fullscreen input or saved Java view-state restoration. Rotate,
   background or Back before submitting a changed value; unsaved Java text
   must be discarded. Already submitted values may be intentionally retained
   and re-presented by Rust's local draft; that is distinct from Java restoring
   unsubmitted text. No password or actual token should be entered.
3. Check UTF-8 boundaries with ordinary dummy text (author 128 bytes, email
   254, Unix-seconds text 12, timezone text 5, message 512). Oversized pasted
   changes must be rejected as a whole, not silently truncated, and the
   prior field contents remain exact. Test multibyte Unicode and a selected
   replacement around the byte limit. Known fake token-shaped metadata
   should clear with an explanatory error and not advance the draft.
4. Review the exact offline replacement using a note with long unbroken
   lines, Unicode, empty lines and visible Markdown. At 200% font and
   TalkBack, every page counter, exact content block, previous/next button
   and cancel/review control must remain readable and reachable without
   horizontal clipping, hyphenation, link activation or a focus trap. Explicit
   page navigation should focus the current counter; source metadata remains
   reachable above it. First entry should begin at the normal top.
5. Local replacement planned and sync attempt journal must clearly describe
   local intent/attempt metadata, not remote success, deployment, push or
   synchronization. These screens should remain static (no success-like
   feedback animation). Previous/next attempt pages should focus or announce
   the page counter. Review cancellation separately; canceling a planned
   attempt changes only local attempt state and never touches a repository.
   Verify no hidden credential/read/write request is launched.

Record actual results, font/display scaling, orientation, theme and
TalkBack/keyboard settings. This host/SDK work does not certify the above
Android behavior or authorize any actual write.

## Credentialed exact note read (physical acceptance pending)

Default builds must have no credentialed entry. In an explicitly opted-in
build use only an owner-approved disposable authorized repository/read-only
token entered directly into protected native fields. No real credential is
needed for host tests and no write or push is authorized.

1. After an explicitly reviewed shallow tree read, choose a Markdown entry.
   Verify the new one-time review and masked entry both show the exact
   repository, branch, commit, relative path and blob. New credentials are
   required. Selecting another path or blob must never reuse the old request.
2. Before entry, submit, during read, and after worker completion but before
   result review, exercise Back, cancel, background, rotation and process
   recreation. The entered fields must clear, no stale result may reappear,
   and another worker cannot overlap a running read. Retry only from fresh
   explicit review, with no automatic network access on recreation.
3. At 200% font and TalkBack, use a long multiline dummy Markdown note,
   Unicode and long unbroken text. The secure note review should wrap
   exact inert body pages without link activation, clipping or focus traps.
   Previous/Next review page must focus the current page heading rather
   than a body line that resembles a page counter; all metadata and review
   controls remain reachable. The private result must remain screenshot/
   recent-task protected until a nonprivate replacement screen is drawn.
4. Verify review completion does not imply import, persistence, GitSync
   synchronization, commit or remote write. Leave/reopen and confirm
   transient private note content never restores automatically. Record
   actual behavior and failures; SDK compile/JVM checks are not this test.

## QA29 wave 1: screen capture and lifecycle regression

A host policy test reproduced a missing privacy classification: Sync readiness
displays a saved association's repository, branch and commit, but QA28 did
not classify that screen as secure. Memory (local history) and Git conflict
snapshot (selected local metadata) are also private. This change classifies
all three and latches a mounted root as private whenever any role-6 exact
body or dedicated credential widget is presented, so a changed screen title
alone cannot lower its protection. A new root may remove FLAG_SECURE only
after its own replacement frame and only if it has never been marked private.
The private root excludes child hierarchy data from assist/autofill structure
dispatch (including requests for unimportant autofill views), excludes
content capture, and skips saved/restored view state. Secure screen inputs
disable IME learning, extraction and suggestions; credential fields still use
their dedicated masked route. Recents screenshots are turned off starting
with API 33. Authentication status callbacks and entry submissions require
a live foreground session and exact current request, in addition to the
existing cancel/ownership gate.

This is defense-in-depth, not full protection from privileged OS access,
malicious keyboards, rooted devices, debugging, or user-authorized
accessibility services. Inert Markdown remains readable by TalkBack; no
accessibility tree suppression was introduced. No new import, export,
storage, credential retention, or Git operation is authorized here.

Physical acceptance (pending):
- On Android 13 and any supported older test device, inspect Sync readiness
  with a dummy saved association. Attempt screenshot, Recents/task switch,
  screen sharing, and system assist/autofill on private note review, existing
  Imported notes, Memory, Git conflict snapshot, and subsequent safe
  navigation. Private body and source labels should not appear in capture,
  assist hierarchy or autofill. On API 33+ Recents should show no activity
  screenshot, even on nonprivate routes.
- Enter dummy text in credential fields, private search metadata and any
  future persisted private copy review. Rotate, background and return before
  submit; verify no restored masked credentials, no inadvertent retry, no
  latest-result replacement by an old callback, and no native result
  rendered while backgrounded. Check navigation and paging at 200% font
  and TalkBack; a private root must remain fully accessible to the user.
- Confirm old ordinary input state is not restored into a private screen
  and no exported/logged content occurs. The host JVM/SDK check verifies
  policy and the actual Java bridge's method signatures, not these device
  services.

Android API references:
- [Activity.setRecentsScreenshotEnabled](https://developer.android.com/reference/android/app/Activity#setRecentsScreenshotEnabled(boolean))
- [View.dispatchProvideAutofillStructure](https://developer.android.com/reference/android/view/View#dispatchProvideAutofillStructure(android.view.ViewStructure,int))
- [ViewGroup.dispatchProvideStructure](https://developer.android.com/reference/android/view/ViewGroup#dispatchProvideStructure(android.view.ViewStructure))

## QA29 wave 2: authenticated private-copy consent

The metadata-only Confirm keep private Git note and Credentialed Git note
kept screens are explicitly secure regardless of whether their widgets
include an exact body page. Imported notes and Read note remain protected
in both APK feature variants. This Java change introduces no storage API,
export route, network operation, or inference that a local copy is live
synchronization.

OS lifecycle invalidation now increments an Activity-local credential
callback epoch and cancels any Java entry/worker without queuing another
cancel status. Native receives the synchronous discard; an already queued
failure from before pause/configuration is not delivered if the Activity
resumes with the same session/request. A running worker still owns its
reservation until it returns. The transient credentialed view hierarchy
is detached immediately on OS pause/configuration, including both new
consent/result screens, since a paused split-screen Activity can remain
visible. FLAG_SECURE remains active until an actual safe replacement is
drawn. This detaches the view; it does not guarantee zeroization of every
Java/OS allocation. Durable private note screens are not classified as
transient credential state. Generic buttons also bind the mounted root
that created them, and require an attached, current, foreground view
before passing a numeric native action index. An old queued click cannot
apply an action to a new confirmation page.

Physical acceptance (pending):
- Use a synthetic authorized fixture; review every exact private note page
  and inspect the separate keep consent with normal/200% font and TalkBack.
  Try screen capture, system assist/autofill, Recents and rotation on the
  metadata-only consent and kept result. No path, repository label, digest
  or content should appear in capture/assist/saved view state. Body remains
  inert and readable by authorized accessibility services.
- In split-screen, pause/confocus the app while on each transient review,
  credential form or consent. Old hierarchy should disappear immediately.
  Resume/recreate must require fresh review where relevant; no old submit,
  late failure or old consent button can trigger a replacement action.
- After explicit local keep, open Imported notes and Read note again, also
  with credential feature disabled after an appropriate app upgrade test.
  A previously saved private copy is distinct from transient credentials;
  do not auto-export, share, write or link it. Test persistence and egress
  restrictions separately in the Rust controller/store suites.

## QA29 wave 3: historical checkout plan preview

Review historical checkout plan is an inert, read-only plan screen. The
title explicitly activates FLAG_SECURE and the protected root, independently
of any role-6 exact body content. Only the role-2 heading with the exact
Review page X of Y form anchors Previous/Next review page. Other text,
malformed counters, body lines and approval-like buttons do not anchor
navigation. No success/confirmation animation is shown. Java adds no
checkout worker, destination picker, write API, JNI symbol or permission.

On OS pause/configuration the transient plan hierarchy is detached before
redraw, retaining FLAG_SECURE. The existing nativeResume/nativeConfiguration
callbacks invalidate the Rust plan before rendering the next destination;
destroy releases its session. During pause, the transient Rust plan can
remain in memory until resume or destroy; this is not synchronous
zeroization. The mounted-root/attached-view gate makes delayed old page
actions invalid. This gate does not alter existing activity-result
dispatch for SAF import/export: valid picker returns still use their
existing session/ticket/permission gates independent of the mount or
foreground status, and those awaiting-picker screens are not classified
as transient checkout/credential views.

Physical acceptance (pending): review a synthetic historical plan with
long lines, Unicode and a body line resembling a page counter; at 200%
font and TalkBack, Previous/Next must focus the true page heading and
keep all metadata/body readable and inert. Test screenshot, Recents,
system assist/autofill and split-screen pause/configuration while the
plan is visible; the old view must detach without publication. Resume
must not restore old plan authorization; rerender a safe destination.
Return from an ordinary SAF import/export picker and confirm a valid
result still reaches its own existing ticket, while a delayed stale
checkout control cannot execute. No actual network, checkout publication
or external write is authorized by this preview.

## QA30 wave 1: multi-note historical checkout planning

The historical public Git tree result is now itself a secure screen. QA29's
policy explicitly classified it as nonprivate; QA30 can render selected
paths, blob IDs and selection state there even before the body review.
Both tree selection and exact historical checkout plan hierarchy detach on
OS pause/configuration while keeping FLAG_SECURE active until replacement
draw. Rust discards the selection/preview before existing resume/configuration
redraw; no new JNI involved. The exact role-2 Review page X of Y heading and
Previous/Next controls remain distinct from inert role-6 Markdown text.
Existing ordinary SAF picker callbacks are not affected.

A separate pure JVM CheckoutWorkerPolicy establishes an internal one-shot
ownership contract for potential future checkout execution. It is not
connected to RescueActivity, JNI, Rust storage, filesystem or network. Each
policy instance admits only a positive session/request/generation, same
session and monotone request/generation; one process-wide ticket reserves
the checkout slot. Foreground exact dispatch is required before any future
work. Cancellation before dispatch frees the slot immediately; cancellation
after dispatch (including after worker return but before callback) suppresses
delivery only, never claims no write occurred and cannot free the actual
running worker slot. The worker alone finishes its exact dispatched ticket;
old tickets cannot release a newer owner. Delivery consumes the finished
active ticket only if still foreground and exact current session/request/
generation. Destroy retires the old UI but retains a dispatched reservation
until actual worker return.

Future adapter integration must compose the existing shared storage/network
gates and Rust's reviewed-plan/publication constraints. This policy alone
does not authorize publication, cancellation of IO, receipt authenticity
or rollback. A thread-scheduling failure after dispatch must settle through
the exact finish path, not claim proven pre-dispatch cancellation.

Physical acceptance (pending): choose multiple synthetic historical notes,
inspect exact selected metadata and pages at normal and 200% font/TalkBack,
verify private view capture/assist/autofill/Recents and split-screen
lifecycle behavior. Rotation/background must not reauthorize an old
selection; stale page actions cannot target a replacement screen. There
is no live checkout worker or write route to exercise during wave 1.
Synthetic JVM tests exercise policy state transitions, worker return races
and recreated owners only, not real IO or an Android device.

## QA30 wave 2: confirmed app-private checkout worker bridge

Confirm isolated checkout publication, Private checkout publication pending,
and Private checkout publication result all activate the secure root and
FLAG_SECURE even if they contain only metadata. These screens remain static
rather than animating a presumed success. Native must render the exact
pending screen after the independent confirmation before invoking
`beginPrivateCheckout(requestId)`. Java requires a live foreground session,
that title, and a fresh positive request; the monotone local generation
binds delivery to this attempt. The only worker/callback JNI values are
`nativeRunPrivateCheckout(session,requestId)` and
`nativePrivateCheckoutResult(session,requestId)`, both void. No destination,
path, note body, credentials, success status or failure text crosses this
bridge. A reservation/scheduling failure settles the same token with no
typed result; Rust, not Java, determines truthful outcome.

The exact checkout worker ticket composes the shared process-wide network
reservation and existing storage work gates. One thread dispatches per
attempt. A worker-side atomic claim immediately precedes JNI: cancellation
that wins before claim skips the call; after claim there is no guarantee that
publication did not happen. Cancel, Back, navigation, OS pause/configuration
and destruction invalidate the generation and suppress stale delivery.
The actual worker alone releases its reservations after returning, even
after destruction. No retry, interruption of a running native write, or
rollback is implied. A result complete but not yet delivered is also
discarded after leaving. The pending private view is detached on OS
invalidation, retaining FLAG_SECURE. Rust's existing lifecycle callbacks
own plan/result retirement and any actual durable publication evidence.

Returning old SAF picker results cannot enter export or vault traversal
while the checkout slot is occupied. Generic Markdown/index selected
document workers also hold the shared exact exclusion token through actual
read completion, including after Activity recreation. No new permission,
picker, filesystem path or document-provider write route is added by
checkout. Both APK variants require exact token-only checkout JNI symbols
independently of the authenticated-Git feature flag.

Physical acceptance (pending): only with a disposable authorized fixture,
review all selected bodies, explicitly confirm the isolated app-private
publication, try Back/rotation/split-screen pause immediately before and
after worker claim/return, and verify there is no automatic retry or
misleading canceled/no-write state. Verify the next current screen never
receives a stale result, private capture protection remains, and a
simultaneous selected-document or network operation cannot overlap a running
checkout. Rust output/receipt and actual bounded file readback require
separate native and device acceptance; Java host tests use synthetic tokens
only and cannot certify publication, durability or physical timing.

## QA30 wave 3: metadata-only attempt history and cross-language contract

Private checkout attempt history is protected by FLAG_SECURE and the
private root in both feature variants even though it contains no body.
Only its role-2 heading Checkout attempts page X of Y anchors Previous/
Next attempts; the older sync-attempt counter, malformed counter, role-6
body lookalike and retry-like button do not. Motion stays static so a
historical count/status cannot look like an execution or success event.
This durable read-only history is not a transient consent/pending action
and has no Java execution ABI.

The Android host runner also executes a source-level cross-language
contract test (in addition to compiled-Java method reflection and
synthetic worker transitions). It checks the actual Activity and Rust JNI
entry/dispatcher ordering: typed registration and previous-token retirement
before pending render, Java launch only after render, exact worker claim
before native call, shared reservation release only after return, exact
foreground result callback, cancel/lifecycle generation invalidation,
Rust callback authority and native session cleanup. It checks selected
document/network exclusion paths and verifies no Java data/write/status
argument on the checkout ABI. The test is intentionally not native
execution, thread scheduling, filesystem publication, or device QA.

Integration audit also identified a blank-view risk on return from
background with an ordinary Git tree result but no selected checkout:
Java detaches that secure tree hierarchy, so the existing nativeResume
path must redraw Screen::RemoteTreeResult even if there is no selection
to discard. Rust controller owner was notified to include that redraw
while preserving selection invalidation.

Physical acceptance (pending): inspect paginated synthetic attempt
history at large font/TalkBack. No note body or private filesystem path,
no retry/publish action, no success animation; screenshots, Recents,
assist/autofill and view-state capture must remain protected. Background
and return from a plain historical Git tree without selection; it must
redraw rather than stay blank. Repeat with selected notes, pending
publication and result/history, checking old confirmation controls cannot
execute and a typed outcome is not replaced by stale Java callback data.
