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
application so a lost preview key cannot force removal of prior user data.
QA29 previews explicitly disable application debugging; do not treat a preview
signing key as a production distribution identity. Android has Internet permission
for explicit supported Git reads, not real AI-provider connection or background
agent execution.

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

## QA25/26 Phase 4 preview workflows
- Memory → Public Git remote: enter a public GitHub owner/repository, review
  the advertised branch and exact SHA-1 tip, explicitly inspect its depth-one
  verified selected tree, and choose one eligible Markdown path. Review the
  entire exact note (inert escaped view) before saving a private copy. Source
  provenance distinguishes a sealed anonymous shallow fetch from a locally
  labelled Git snapshot. No automatic remote write, checkout, project link,
  credential storage, history fetch fallback or synchronization.
- Memory → imported notes: explicitly associate a private copy with a project.
  Provider-relative folder selection is read-only and reviews an exact
  point-in-time copy, not a live vault identity. Manual labels remain
  distinguishable. Note bodies remain private on the device.
- Project-linked three-copy native reconciliation explicitly selects Base/Local/Remote copies of the same relative path label and rechecks a read-only classification. Caller labels are not verified ancestry or live vault state.
- A private note can be reviewed in full and exported as exact Markdown to an explicitly selected new SAF document using a generic suggested filename. The app revalidates the note before handing the approved bytes to the write worker; no automatic overwrite or source-vault write is intended. Device behavior remains unverified.
- A selected unfinished assigned simulated task can review explicit project
  notes and prepare a local context artifact. Only metadata preparation
  history persists; no real agent receives the body.
- CLI read-only smoke tests and tools:
  `inspect-public-pack OWNER REPO BRANCH REVIEWED_SHA1`,
  `inspect-public-shallow-tree OWNER REPO BRANCH REVIEWED_SHA1`,
  `inspect-public-note OWNER REPO BRANCH REVIEWED_SHA1 PATH REVIEWED_BLOB_SHA1`.
  Ref/pack/tree/note observations are bounded and do not prove live status
  after the request. The note CLI emits reviewed metadata only.
- `reconcile-note VAULT_LABEL NOTE_PATH BASE_REV BASE_SOURCE LOCAL_REV LOCAL_SOURCE REMOTE_REV REMOTE_SOURCE`
  accepts explicit `absent` or `file:PATH` observations, compares exact bytes
  without automatically resolving or writing. Caller labels are not verified
  vault identity or common ancestry.
- `compare-pack-shallow-snapshots OWNER REPO BRANCH BEFORE_AD BEFORE_RESPONSE BEFORE_SHA1 AFTER_AD AFTER_RESPONSE AFTER_SHA1`
  compares two bounded, caller-labelled local pack snapshots; reports safe
  path changes, including eligibility changes, without note body or writes.


Native Android runtime on the target Tecno and actual authenticated GitSync
push/pull with the user's vault remain unverified. See
[device acceptance checklist](docs/PHASE4-DEVICE-ACCEPTANCE.md).

## QA27 isolated private Markdown checkout rehearsal (desktop CLI)

This is **not** a full Git worktree, automatic synchronization, or a clone.
Choose an existing, isolated application-private destination parent (owned by
the current user, mode 0700); do not point it at a vault or source checkout.
Use explicit copied shallow advertisement/response packets, the exact reviewed
commit and one or more selected path/blob pairs (maximum 16 notes, each at
most 64 KiB). For example, with placeholders substituted:

    rescue-cli STORE preview-pack-private-checkout AD RESPONSE OWNER REPO BRANCH SHA1 DEST_ID PATH BLOB
    rescue-cli STORE materialize-pack-private-checkout AD RESPONSE OWNER REPO BRANCH SHA1 DEST_ID PRIVATE_PARENT REVIEWED_DIGEST PATH BLOB
    rescue-cli STORE verify-pack-private-checkout AD RESPONSE OWNER REPO BRANCH SHA1 DEST_ID PRIVATE_PARENT REVIEWED_DIGEST PATH BLOB

Append more exact PATH BLOB pairs to each command when needed. The first
prints only origin, commit/tree, destination ID, counts, and a review digest;
it neither displays bodies nor creates an output. The second regenerates the
same plan and requires that retained digest and a separately chosen private
parent. Review the selected contents/source independently before approving:
a digest alone does not establish human assent or remote identity.

Only the selected exact Markdown bytes and a deterministic metadata manifest
are published into a new directory named by DEST_ID. No .git, hooks, config,
unselected files or source edits. Publication requires Linux/Android
renameat2(RENAME_NOREPLACE); unsupported kernels/filesystems fail closed.
Existing destination names (including symlinks) are never overwritten; an
uncertain final fsync after successful publication is reported distinctly.
CLI checks for recognizable Git/Obsidian markers and input packet containment,
but that is not proof of destination authority. Actual Android runtime,
provider access and authenticated synchronization remain unverified.

The third command (QA29) independently regenerates the exact expected subset and
verifies the published manifest, selected note bytes and complete bounded directory
namespace without repairing or modifying anything. Missing/extra, linked, unsafe
or changed entries fail closed. Success reports counts, not private file contents,
paths or source authority. This is a point-in-time readback, not a full Git status,
a continuing integrity guarantee or proof of original-vault synchronization.

## QA36 private relay preparation
The optional pairing APK reviews a fixed numeric private IPv4 TLS endpoint
(or exact phone-local loopback for a fixture), independently verifies the
operator endpoint fingerprint, and uses a separate one-time code. The
host-only review-private and export-private CLI commands are offline;
they do not start a listener or read a TLS private key. See the tested
[private backend setup and acceptance runbook](docs/QA36-PRIVATE-BACKEND-SETUP.md).
Actual private-network service activation requires a separately approved
operator environment and deliberate private transfer sink; the CLI is
not a deployment or provider execution tool.


## QA37 five-agent collaboration
In Projects choose **Run local rehearsal** to create a fresh disposable project
and exercise the five role histories, shared task messages and recovery. Or create
a project, go to Agents, and create a five-agent simulated team; open each agent's
chat or a task's Shared task channel to record explicit local entries. The
desktop equivalent is:

    rescue-cli STORE rehearse-collaboration NEW_PROJECT_ID --confirm-local-demo

This is scripted local simulation; it never contacts a model provider or
executes external work. History bodies are private local data, not public vault
export content. See [QA37 local collaboration](docs/QA37-LOCAL-COLLABORATION.md)
for bounds, trust limits and physical-device acceptance steps.


## QA38 external coordination
Open Agents → External coordination to review and import sanitized historical
bridge metadata. This does not make either participant an authenticated or
connected agent. For a bounded copied comment envelope:

    rescue-cli inspect-bridge-observation FILE

For a separately authorized host-only GET, build with the
`bridge-github-host` feature and review one issue/comment:

    rescue-cli preview-bridge-comment ISSUE COMMENT
    rescue-cli read-bridge-comment ISSUE COMMENT REVIEWED_DIGEST --confirm-read

The host-only credential is sourced from `AGENT_RESCUE_BRIDGE_GITHUB_TOKEN`
only after exact review; never embed or pass a token as an argument. Use a
separate narrowly scoped GitHub credential with permission only to read the
selected repository's issues. The command emits sanitized local metadata,
not comment bodies. No automatic polling, posting, dispatch or live model
execution is included. See [QA38 bridge coordination](docs/QA38-BRIDGE-COORDINATION.md).
