# Agent Rescue — Phase 1 foundation preview
Rust application logic with native Android platform widgets and a minimal Java lifecycle/callback bridge. This checkpoint includes offline project/task persistence,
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
To package the Android preview with the standard native widgets, use the checked-in
`android/build-apk.sh`. It compiles the platform-only Java bridge to DEX, cross-builds
Rust, packages the native library, signs with a private external key, and checks
the package/launcher, exact bundled bytes and alignment. See script required
environment variables. The preview package is distinct from the original QA5
application so a lost debug key cannot force removal of prior user data.
No network permission, AI-provider connection or background agent execution.

## Honest limits
SQLite stores checked, bounded project snapshots and imports legacy JSON without
deleting it; do not run the legacy Store as a concurrent writer. The Android
preview uses standard Android widgets for native text input and accessibility
semantics. It supports Unicode project/task/agent names, local project switching,
system/light/dark themes, tasks and simulated agents, user-reported progress and
durable recovery handoffs. The earlier bitmap screen is unexported and is not
the launcher. No real provider execution. The project catalog is bounded; large
catalog reads are still synchronous and need device profiling. Unsaved form drafts
are not durable across process death. No emulator or physical phone run has been
performed; actual IME, TalkBack and theme rendering require device testing.
Caller must establish that execution is stopped before recovery/handoff; local
ownership is not a distributed lease. The checksum detects corruption, not
adversarial modification. See [Phase 1 QA](docs/PHASE1-QA.md).

`rescue-cli STORE projects` lists validated local project metadata;
`rescue-cli STORE dashboard PROJECT` shows task counts and explicit local
estimates, not live provider telemetry.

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
are intentionally immutable in this version. Android native text editing is now provided in the QA6 preview.

QA4 adds a deliberately limited on-screen task-title editor for pending tasks.
Tap a task in Tasks, then Edit Title. Save uses an optimistic revision check;
Cancel discards the draft. Latin capital letters, digits, space, hyphen and
underscore are supported. QA6 replaces the limited launcher editor with native Android EditText. Actual IME and assistive technology runtime QA remain pending.

The desktop CLI `rescue-cli STORE show-handoff PROJECT TASK` displays the latest
validated saved receipt, including **private** context. Do not paste its output
into a public vault; use the separate reviewed metadata export.

`rescue-cli STORE progress PROJECT TASK PERCENT` records a local estimate for
a running task. It cannot automatically complete a task, even at 100%.

## Read-only Git conflict snapshot (QA21)
`rescue-cli STORE inspect-git-index /path/to/copied/index sha1`
(or `sha256`) reads a single checksum-verified index and reports actual
unmerged base/ours/theirs stages, not conflict-marker-looking Markdown.
Android: Memory → Git conflict snapshot → choose hash format and explicitly
select an index copy. Limit: 2 MiB, UTF-8 conflicted paths, 4096 conflict paths,
bounded expanded paths. Split/sparse indexes are unsupported. Results are
ephemeral, no repository or file is changed, and this is not live
status, Git transport, or merge resolution. Android document-picker access
to an index copy depends on the user's document provider.

QA22: Import with vault path label allows manually labelled Markdown copies,
e.g. `Plans/Guide.md`. Labels are local metadata, not verified source paths.
`[[Plans/Guide]]` and `[[Plans/Guide.md]]` resolve only exact label matches;
unqualified links consider headings and labelled filenames. Different revisions
of the same label remain separate and resolve ambiguously until one is removed.

QA23: within a selected project, open a copied note and explicitly associate
or unlink it. Memory → Project notes shows associated notes only; this is
private local organization, not agent sharing. Unlinking leaves the note body
unchanged. No source or Git repository is edited.

QA24: `rescue-cli STORE check-public-remote OWNER REPO` or Memory → Public
Git remote → enter `owner/repository`. Explicit anonymous HTTPS read-only
Git ref discovery for public GitHub repos. No tokens, HTTP redirects,
packfiles, commits, local checkout or push. A failed request is not a status
observation. Desktop uses system TLS verification, Android bundled WebPKI
roots; Android network runtime still needs a device check. Ref parser
supports smart HTTP v0 advertisement with SHA-1/SHA-256 and ASCII ref names.
