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
