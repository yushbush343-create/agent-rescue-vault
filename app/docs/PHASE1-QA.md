# Phase 1 foundation verification
## Acceptance map
- Vault audit and repository separation: application source under app/, original notes retained.
- Rust core/CLI/native Android architecture; JNI links Android platform widgets for system keyboard and accessibility semantics. Java is platform lifecycle, widget and callback glue only.
- Offline multi-project catalog, app-private SQLite, safe catalog capacity admission, non-destructive JSON migration, CAS revisions.
- Domain models and dashboard distinguish simulated work, locally reported progress and unverified/historical provider records.
- Android native navigation, project/task/agent title input, theme controls, saved receipts and progress.
- Automated host regression, Android target build, and package structure checks.
- **Pending:** actual Android launch and system-level accessibility/IME verification; no real AI provider or background execution. Do not mark Phase 1 production-verified from host tests.

## Physical QA checklist (Tecno Spark 10 Pro, Android 13)
Use the isolated preview APK. Do not uninstall prior builds; data is not transferred across package IDs.
1. Install and launch from app drawer. Check no crash, no permission requests; confirm app name.
2. Create two projects with distinct names, including Filipino/CJK or accented input. Switch between them; verify data isolation.
3. Create two simulated agents and tasks, rename a pending task using Android keyboard; cancel a draft and verify original name. Enter invalid blank and overlong text; verify rejected without saving.
4. Assign, start, report 37%, interrupt, handoff, resume and complete. Verify progress and task state separately, saved receipt after reopen.
5. Toggle dark/light/system theme, force stop and reopen; verify persistence.
6. Test portrait/landscape, 200% font scale, keyboard open/close, Android Back and restoring from background. Ensure text remains legible and controls reachable.
7. Enable TalkBack. Confirm traversal order, headings, focus, button names, input labels, keyboard composition and progress field. Record exact defects with screenshots.
8. Try large project lists; monitor responsiveness and memory. No remote execution should start or be implied.

Host test/controller evidence does not establish phone runtime, TalkBack behavior, IME composition, GPU performance or battery behavior.

## QA17 Memory / Phase 4 physical acceptance
1. Create a dummy workspace, task and agent with unique private canary names. Record progress and a private checkpoint.
2. Open Memory; search and clear, paginate if needed, verify local-only scope.
3. Review Markdown; confirm canary names/IDs/checkpoint context are absent. Back out; no export occurs.
4. Review again and choose a location. Cancel the Android system picker; verify cancellation without success. Repeat, choose a disposable folder and save, open the Markdown file and compare its full content to the reviewed note.
5. Repeat to verify provider collision behavior. Test unavailable provider, rotation, process recreation, relaunch during picker, and Android Back. After interruption check destination before retrying; an approved in-flight write may have completed.
6. Once satisfied, save a reviewed dummy note to the chosen Obsidian vault and open it there. Manual GitSync remains separate; never publish private task or account information.

## QA18 private Markdown library
1. Install QA18 over QA17 (same signing identity/package). Create a dummy note with Unicode heading, wiki link and unique canary text. Select it through Memory > Imported notes.
2. Check copy/read/search, reopen after force-stop, duplicate import, invalid/oversized text and cancellation. Source remains unmodified.
3. Review activity export before/after import; private note text must be absent, never open links automatically.
4. Cancel removal then confirm; only private active copy should disappear, original document unchanged. Reopen to verify.
5. Exercise orientation, provider interruption, launcher relaunch, multi-window, large text, TalkBack and responsiveness at note quota. Do not treat a compiled APK as device acceptance.

## QA20 comparison and handoff
Install over QA17–19 without uninstalling; verify copies and projects survive.
Import two dummy revisions, including CRLF/no final newline and marker-looking
Markdown, compare and read both; verify neither original nor app copy changes.
Select another copy or cancel. Review history export remains identity-redacted.
Save one reviewed dummy file via system picker, open in Obsidian, then optionally
run GitSync manually. Check provider errors, stalled I/O, picker Back, process
recreation and TalkBack. A marker warning is not verified Git index conflict.
