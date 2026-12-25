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
