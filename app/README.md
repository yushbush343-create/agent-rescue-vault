# Agent Rescue — Phase 1 foundation preview
Rust-only native Android command center. This checkpoint includes offline project/task persistence,
validated state transitions, agent registry (simulated only), task dependency graph, bounded activity
history, Markdown knowledge indexing and a minimal native Android dashboard.

## Build
```sh
cargo test --locked --workspace
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
```
Android: install Rust target aarch64-linux-android and Android NDK r27d/API 26.
Set CC_aarch64_linux_android and CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER to
aarch64-linux-android26-clang, CXX_aarch64_linux_android to the corresponding clang++,
and AR_aarch64_linux_android to llvm-ar. Then:
```sh
cargo build --locked -p rescue-android --target aarch64-linux-android
```
Package the native library under lib/arm64-v8a/librescue_android.so with the checked-in
android/AndroidManifest.xml using SDK 35 aapt2, zipalign and apksigner. The debug build
uses a debug key; do not reuse credentials or commit a key. No Java application code,
network permission, AI-provider connection, or background execution is present.

## Honest limits
The app is a bootstrap dashboard, not the whole MVP. SQLite stores checksummed, bounded project snapshots and migrates legacy JSON without deleting it. Both CLI and Android use SQLite now; do not run the legacy Store as a concurrent writer. The native Android UI creates numbered tasks and explicitly simulated agents, assigns, starts, interrupts, validates a handoff, resumes and completes. Durable recovery packages and source snapshots are stored in SQLite at simulated handoff. Arbitrary text editing, user-authored context and Android Git sync are still open.
No emulator or physical phone run has occurred. Native bitmap text is temporary and
not a claim of accessibility. The checksum detects corruption, not adversarial modification.
Caller must establish that execution is stopped before recovery/handoff; ownership is
local, not an external worker lease. Provider observations are not connected yet.

## Reviewed offline Obsidian export (desktop CLI)
With an existing user-selected vault directory:
```sh
cargo run --locked -p rescue-cli -- /path/to/store preview-history project-id
cargo run --locked -p rescue-cli -- /path/to/store export-history project-id /path/to/vault History.md REVIEW_DIGEST
```
Read the preview first and substitute its displayed digest. A changed snapshot or
wrong digest rejects the export, as does an existing destination. The export
omits free-form titles and recovery payloads; inspect identifiers before sharing.
This is a local file write, not automatic Git synchronization or proof of human review.

Task editing: `rescue-cli STORE rename PROJECT TASK "New title"` updates a pending
task and records a metadata-only rename event. Running and completed task titles
are intentionally immutable in this version. Android text editing remains open.

QA4 adds a deliberately limited on-screen task-title editor for pending tasks.
Tap a task in Tasks, then Edit Title. Save uses an optimistic revision check;
Cancel discards the draft. Latin capital letters, digits, space, hyphen and
underscore are supported. Full system keyboard, Unicode entry, assistive
technology, and actual Android runtime QA are still pending.

The desktop CLI `rescue-cli STORE show-handoff PROJECT TASK` displays the latest
validated saved receipt, including **private** context. Do not paste its output
into a public vault; use the separate reviewed metadata export.

`rescue-cli STORE progress PROJECT TASK PERCENT` records a local estimate for
a running task. It cannot automatically complete a task, even at 100%.
