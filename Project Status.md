# Project Status
## 2026-12-25 — Phase 1, six-agent wave
**0/10 phases accepted; foundation partial.** The user requested code and notes in this repository; Rust code lives in `app/`. No generated APK or dependency folders committed.

- Research: evaluated eframe/winit, Slint and Dioxus; a small Rust NativeActivity preview is viable first.
- Agent data: eight roles/statuses; explicitly simulated, unverified provider registration; one-owner assignment and stopped handoff.
- Task data: dependency-cycle checks, legal transitions, bounded activity history.
- Memory: read-only bounded Markdown search and wiki-link resolution, not live Git sync yet.
- Android UI: event-driven dashboard, Tasks/About, local project create and reopen.
- Independent QA: reproduced then fixed symlink/FIFO bugs; immutable loading API and stale-revision protection.
- Verification: 44 host test entries (including compile-fail and FIFO helper), no failures; host Clippy; native ARM64 build and Android Clippy; SDK 35 signed debug APK verified. No phone runtime test.
- QA1 SHA256: d70aeea811dd912fc0fc5c1475abd75a098ff53c4cc8da3ca1708714714eb611.
- Limits: no remote agents, no automated execution, no distributed leases. JSON checksum detects corruption, not authentication. Real phone testing pending. Local database and richer UI pending.

Next: implement local database and real editable task/agent workflows, then checkpoint/handoff UI. See [[Roadmap]] and [[Master Development Prompt]].

## Wave 2 — Phase 1 and early MVP integration
**0/10 phases accepted.** Six agents worked on SQLite research, native workflow, simulation, recovery package, safe memory export, and independent QA.
- Bundled SQLite via rusqlite 0.44; transactional schema and legacy migration; private storage, corruption checks and stale revision protection.
- Android can create numbered local tasks and simulated agents, assign, start, interrupt, validate a recovery package, handoff, resume, complete and reload persistent state.
- Recovery package bound to exact snapshot/revision, bounded context, explicit validation; UI creates it in memory, durable package storage and custom context not yet implemented.
- Metadata-only Markdown preview/export excludes titles, logs and recovery payload; no automatic sync or publication.
- Tested 74 passing entries (one FIFO helper and compile-fail guard included); zero failures; formatting and host/ARM64 Clippy pass; signed QA2 debug APK.
- QA2 SHA256 d40c50f78022e4452e97341917a27ab4b3f779eab18b3a4bb3838b9c916846d2.
- Remaining: real phone run, custom input and accessible UI, durable recovery context, explicit reviewed export from Android, Git integration.

Next: test physical QA2, add durable handoff artifact and text input access. Preserve the user's mobile sync edits.

## Durable handoff checkpoint
Follow-up integration: schema 2 upgrades schema 1 transactionally. A simulated handoff now saves the bounded recovery package, exact source snapshot and new owner in one SQLite transaction. Reopening reads a validated receipt; stale revisions cannot transfer again. History capped at 128 records per project. Actual UI touch-model test checks stored receipt after handoff. 76 host test entries, zero failures; ARM64 build and Clippy pass. QA3 debug APK SHA256 7b00b3dff84c1efb047541ce586e990fd99d4e84587ca3d911b821444efeaa7c.
No physical-device test or actual agent execution. User-authored context and accessible input remain open, as does Android vault sync. Next: richer text/IME UI and reviewed export.

## Reviewed desktop vault export
The CLI now previews metadata-only task history and requires the exact BLAKE3 digest of the preview to write a new Markdown note to an existing, user-selected vault directory. Wrong or stale digests and existing destinations are rejected; no Git operation or network publication is performed. Regression: 77 host test entries, zero failures; host Clippy passes. Android file picker, synchronization and automatic conflict recovery remain open. QA3 is unchanged.

## Task editing foundation
Pending tasks can now be renamed through the Rust API and desktop CLI without changing IDs, assignment or prerequisite links. Invalid and non-pending edits fail; identical names do not add a duplicate activity entry. The persisted rename event exports only its type, never the title. Host regression: 79 passing entries, zero failures; host Clippy passes. Android text input is not yet wired.

## QA4 — touch task title editing
The native task detail screen now opens a simple touch keyboard for pending-task titles (Latin capital letters, digits, space, hyphen and underscore; deletion and save/cancel). It preserves the prior title unless saved and rejects stale edits from concurrent writers. Both portrait and landscape view models exercise the actual shared hitboxes, and the persisted SQLite record is verified after reopening. 81 host test entries passed, zero failures; host and ARM64 Clippy and native build passed. QA4 SDK-35 debug APK signed v2/v3 and aligned, 2,052,546 bytes, SHA256 0d6d2c6ff95a0d86b9f34df96c5132a1146453a8286de7716adaccc28eb57b8b. This is not the final accessible Unicode/IME editor, and a physical run remains unverified.

## Recovery receipt discovery
Task details reload and show the latest persisted local handoff after app reopen, including previous owner, recipient and source revision; the desktop CLI can explicitly display the selected private receipt and recovery summary. This is historical evidence, not a claim that the former handoff is still current or a real provider ran. 82 host test entries passed; host and ARM64 Clippy and native build passed. QA4 attachment predates this follow-up; physical runtime remains pending.

## Explicit task progress
Running tasks now support local, explicitly reported 0–100% progress with validation, a durable activity event and metadata-only export. The Android task details include a touch +10% reporting control and a clearly labeled local estimate; 100% never changes task state or claims successful provider execution. The simulation test confirms 10% survives interruption, handoff and reopen. Existing snapshots without a progress field remain supported. 83 host test entries passed, no failures; host and ARM64 Clippy and native build passed. QA4 predates this source update, no phone runtime verification.

## QA5 packaging
Version 0.1.4 (code 5) packages the already-tested receipt and local progress changes. Signed Android ARM64 debug APK, alignment and v2/v3 signatures verified; 2,097,602 bytes; SHA256 d3e51ee435c07da1e5f6ed8b1da62efb19486564b2ff42bb9417c656970a122a. No physical-device run.

## Phase 1 targeted swarm (QA6)
Two coordinated development/review passes with six specialist agents. The new
native-widget launcher implements project selection and creation, named simulated
agents and tasks, Unicode-ready EditText, dark/light/system theme preferences,
truthful dashboard metrics, navigation, locally reported progress and durable
handoff review. A minimal Java bridge supplies Android platform widgets and
callbacks; application state, validation and UI decisions are Rust. The prior
bitmap activity is unexported. Catalog discovery is bounded and safe at the
256-project cap, including concurrent creators. Fixed preference namespace
collision, stale progress on retry (with old-snapshot compatibility), and raw
CLI transitions bypassing the assigned-agent workflow.
- Full locked host regression: 114 entries passed, 0 failed or skipped; formatting and host Clippy passed.
- Android ARM64 cross-build and Clippy passed; Java and DEX compiled. Packaging evidence recorded separately.
- 0/10 phases fully accepted until real-device checks. No physical launch/TalkBack/IME testing; catalog decode remains synchronous and requires profiling, unsaved drafts are not process-death persistent. No real AI provider integration.
- See `app/docs/PHASE1-QA.md` for device steps. New preview application ID isolates QA6 from QA5 (earlier ephemeral signing key was unavailable after environment reset).
- QA6 isolated preview APK (versionCode 6, versionName 0.1.5; package dev.agentrescue.mobile.preview), 2,286,099 bytes; SHA256 ca77b08454c83508ea525dd263f84d12291f4b3ec2d58a17dbb3f7e3f6a44d28. DEX and native payload checked byte-exact; six JNI entrypoints, 16KiB ELF/ZIP alignment, v2/v3 signatures and launcher verified. Preview signing certificate SHA256 377a14e2bcc125dddd2f7e95d598ebceb146722f1e3d8b294a14b78326d974de. No physical install.

## QA7 — phone-reported startup storage failure
The owner physically launched QA6 on the Tecno and supplied a screenshot: the native project screen opened, but SQLite could not open its app-private database under /data/user/0/.../files/state. This is a failed device acceptance, not a successful workflow. A host fixture with an Android-style ancestor symlink reproduced the same error, SQLite extended code 1550 (SQLITE_CANTOPEN_SYMLINK). SQLite NOFOLLOW rejects symlinked pathname ancestors. Resolve only the trusted state parent directory before SQLite opens the database; reject a symlink at the state directory itself, and retain NOFOLLOW and nonregular database/sidecar leaf rejection. The new host native-controller fixture verifies the empty catalog exposes Create project and can create/reopen through that symlinked path. Full host suite 117 entries, zero failures/skips. Physical QA7 retest pending.
- QA7 signed ARM64 debug APK, isolated package dev.agentrescue.mobile.qa7, version 7/0.1.6; 2,286,097 bytes, SHA256 9285398ed1099efe74201cd4051fb2e78dde02393167711777fd496cf990a5d5. Build, DEX, 16KiB ELF and APK alignment, exact payloads, CRC and signatures v2/v3 verified. New package preserves QA6 after cloud reset lost temporary signing key. No physical QA7 verification yet.

## QA8 — native UI redesign
Owner requested a less generic interface. New graphite/mint design, compact brand header, anchored bottom navigation, visually distinct actions, real dashboard metrics, styled list rows, contextual empty states and native forms. All state and navigation decisions remain Rust; the Java bridge renders standard widgets, system typography and accessibility labels. No fabricated telemetry. Preserves QA7 package/signature and storage fix.
- 118 host entries passed, no failures/skips, host/Android Clippy passed. Native ARM64, DEX, package/launcher, exact payloads, 16KiB alignment and signatures verified.
- QA8 SHA256 9ef96c89f0dc62eb34708686880b8935b265e407d77e497af1cec784759b640d; 2,294,289 bytes; package dev.agentrescue.mobile.qa7, version 8/0.1.7, same signing certificate as QA7.
- No actual QA8 screenshot/physical runtime yet. User asked to test and share screenshot. Design documented in app/docs/DESIGN.md.

## QA9 — researched mission-control design
Owner asked for a more unique modern UI. Reviewed current Linear mobile redesign, Material navigation and app-bar guidance, Android native Views accessibility. Refined the native visual identity with an original connected-node icon (including launcher), labeled vector nav, contextual settings action, factual task-state workload visualization, interrupted-task recovery priority links, and activity journal. Existing native forms and QA7 database-path fix retained. All 119 host entries pass with no failures/skips; host/ARM64 Clippy, native/DEX and APK verification pass. The preview mockup uses illustrative example data, not a device screenshot. Actual phone visual and workflow acceptance remain pending.
- QA9: package dev.agentrescue.mobile.qa9; 9/0.1.8; 2,306,651 bytes; SHA256 627b3198087deb1075eef7769811d43952dbb9f979ca328cea9609467ee45d03. Separate signing track after environment reset preserves prior apps and data.

## QA10 — Signal Desk responsive layout and motion
Researched adaptive Android Views, system insets and Material motion. Reworked
layout spacing, native row typography, small-screen/font-scale reflow, wide/short
navigation rail, single inset owner, atomic screen rendering and accessible
180ms destination transitions. Corrected Settings Back route loss with a
reproduced regression and retained scroll on same-screen updates. Added
high-contrast validation error styling. 120 Rust entries and 53 host JVM policy
cases pass; host/Android Clippy and signed APK packaging pass.
- QA10: dev.agentrescue.mobile.qa10, 10/0.1.9, 2,310,741 bytes;
  SHA256 4bc4619914586dcd704a38025548285fab252fadc4a43d528167c645092fbb30.
- Actual phone layout and motion verification still pending. 0/10 phases accepted;
  no real provider integration. Separate package keeps prior installation intact.

## QA11 — researched Continuity Console redesign
Owner rejected the QA10 overview after opening it on phone. Saved full 17-section
overhaul prompt (2e78c01); six specialists researched, audited and produced three
distinct concepts, then implemented selected A. New green visual identity,
stitch rail with real setup milestones, recovery-first rows, no empty metric
chart, contextual form actions, project/agent/task metadata, local receipt and
activity history, theme selection, stable destination identity, and reduced-motion
180ms transition / 120ms committed revision feedback. All 122 Rust entries and
89 JVM policy cases pass, both Clippy targets and signed APK verified. 13
controller-derived host browser previews reviewed; no actual native run.
- QA11: dev.agentrescue.mobile.qa11, 11/0.1.10; 2,318,933 bytes;
  SHA256 3fa56b1542fa14bc6aa463fae89b3a96ebbead312b979ac9f2180941e3ed99be.
- Overhaul partial: 28 screen/function references documented, six directly
  visually inspected; 20-screen direct visual target and actual Android visual /
  performance acceptance open. Future Phase 2+ screens remain design-only plans.
  Phase 1 remains 0/10 overall accepted until actual function/device gate.

## QA12 — recovery-focused refinement
Six-agent wave verified remaining 14 publisher reference screenshots (20 direct
visual compositions overall). Dedicated recovery queue filters all interrupted
tasks, paginates safely and resolves stable IDs from fresh state. Return from
details restores/clamps the queue; closed interruptions reject stale actions.
Polished recovery hierarchy, task history, native radio theme selection and
large-font row reflow. Fixed onboarding reappearing after prior actual work;
committed task feedback targets state rather than unrelated workspace header.
124 Rust tests and 89 JVM policy cases pass; host/Android Clippy and signed
APK packaging pass. 14 controller-derived browser fixture previews reviewed.
QA12 package dev.agentrescue.mobile.qa12, 12/0.1.11, 2,327,125 bytes, SHA256
e5b81c218ab20978c8f834576e3ad8c77da2534ed37f18900668d6ef9278f0de.
Physical Android visual/interaction/animation acceptance still open, not a
production-readiness claim; previous apps/data preserved. No new real provider.

## QA13 — Phase 2 functionality with native UI
Three continuing specialists reviewed task management and UI. Integrated
revision-safe prerequisite editor, selected local agent assignment, release of
pending ownership, readiness-gated start/resume, named prerequisite status, and
native reported-progress track. Repaired a concurrent SQLite header preflight
race seen in regression and rejected stale native action IDs. 126 Rust and 89
JVM policy cases passed, both Clippy targets, APK packaging passed; 30 repeated
catalog admission tests passed. New controller-derived editor previews inspected.
QA13 13/0.1.12, dev.agentrescue.mobile.qa13; SHA256
efcf1b706fc2786fa754560d9ea6ad03ba4f64dca665a35a1e203e35ba4aa9e6.
Phase 2 in progress; physical Phase 1/2 acceptance, explicit handoff recipient,
and complete assignment/history logging remain open. No production-ready claim.

## QA14 — task ownership and recovery handoff
Explicit recipient selection with revision-safe transactional receipt, no automatic
resume; assignment, release and handoff activity types persisted. Completed idle
simulators can be reused. QA13 and QA14 share package dev.agentrescue.mobile.qa13
and signing identity for in-place update. 127 Rust entries pass, host/ARM64
Clippy and signed APK verification pass. SHA256
1d8ea233d7351ce06a5b3662a32480b1177a96d1f9042ed49fc142931f04e11a.
Phase 2 implementation checklist covered in the local MVP; actual device
acceptance remains open, as does richer provider workflow. Phase 1 is not
fully device-verified. Next: improve durable recovery context and explicit
recovery workflow in Phase 3 while preserving local security and data.

## QA15 — Phase 3 rescue engine checkpoint context
Private immutable recovery checkpoint storage with schema 3 migration, exact
snapshot/revision validation, duplicate-save guard, bounded history; two-step
native multiline summary/next-action editor and review screen. Checkpoint
does not change ownership or resume execution. Selected handoff reuses exact
matching context; stale context remains historical. 130 Rust tests pass, host
and ARM64 Clippy pass, signed APK verified, three controller-derived previews
inspected. QA15 dev.agentrescue.mobile.qa15 version 15/0.1.14 SHA256
1bf255f54ca90c96f38f883faa52e22e45b4904c049912e83ef99e878a68e6dd.
Actual device QA and automated real agent interruption/stall detection remain
open. Existing QA14 independent app preserved. Next: explicit local restoration
and bounded checkpoint history; no automatic remote execution claims.

## QA16 — checkpoint history and explicit local recovery
Added revision-scoped checkpoint browsing and selected stopped-local simulation
recovery; no provider changes, automatic rollback or execution. 131 Rust tests,
host and ARM64 Clippy, signed APK verification pass. QA16 dev.agentrescue.mobile.qa15,
16/0.1.15, SHA256 0ce4a70eb8e7e4b76f3efb7bb44ff9989aea073580a9b1d9785428488d01e8d8.
Upgrades QA15 with same key/package. Phase 3 local rescue flow implemented in
supported simulation subset, external agent detection and distributed execution
remain unavailable; physical Android acceptance pending.

## QA17 — Phase 4 Memory workspace and reviewed Obsidian transfer
Six agents, two waves: core memory, privacy export, Android storage, design,
security and QA. Memory presents retained project activity with local title/status
search, pagination, and an explicit offline scope. Search results were moved
above the transfer panel after visual review. Native export previews the exact
identity-redacted Markdown, excluding raw identifiers, free-form titles, agent
names, logs and recovery text; at most 24 retained events and 8 KiB. Fresh
persisted state is checked both before the system picker and after selection.
The user may save one reviewed note via Android's document provider; the app
does not push to GitHub or claim synchronization. Core Markdown indexing now
supports ranked Unicode-insensitive search and fixed entry-cap processing;
the imported-vault search UI is not yet connected.
137 Rust test entries, zero failures/skips; 90 JVM layout/motion policy cases;
host and ARM64 Clippy, signed ARM64 APK, 25 controller fixture screens and 16
browser viewport/text-scale checks (no horizontal overflow or browser errors).
QA17 separate package dev.agentrescue.mobile.qa17, version 17/0.1.16; SHA256
6e98ddbd2c9150d15ec03fa578b77566c2d3535e9a4a9823218d4b8b8c3886b0.
QA15/16 remain intact because the prior preview key is unavailable. This is
not a phone screenshot or picker runtime verification. Provider writes can
fail, leave partial files, or stall; interrupted writes may have finished.
No physical Android or emulator run, vault import, automatic sync, or live AI.
Next: user-selected note import and local indexed reading; physical picker and
Obsidian acceptance remain open. No full roadmap phase declared accepted.

## QA18 — private imported note library
Six specialists across two further waves (four waves total for QA17–18).
The Memory workspace now opens a separate local note library shared across the
device's local projects: choose one UTF-8 text document in the Android picker,
save a private copy, search title/body, open inert plain Markdown in 4096-character
pages, explicitly confirm removal. No provider URI retained, external document
modified, network request or persistent storage permission. Exact duplicates
reuse their ID. Cap 16 copies, 64 KiB each, 1 MiB aggregate; atomic locked snapshot,
monotone IDs, corrupt/symlink/hardlink rejection, concurrent admission regression.
Project history export remains byte-identical before/after importing private
note text. Removal affects the active copy, not secure erasure or original file.
144 Rust entries, no failures/skips; 90 JVM policy cases; host/ARM64 Clippy,
signed ARM64 package and alignment checks pass; 30 controller fixtures,
20 new-note browser layout checks with no horizontal overflow/browser errors.
QA18 updates QA17 using the same package dev.agentrescue.mobile.qa17 and signing
identity, version 18/0.1.17; SHA256
c20a666484e34c405c2db90629de6b84411076c487b760c129f0562ffa78b550.
Physical file picker, lifecycle, native appearance, accessibility, and provider
behavior remain unverified. Provider may not expose .md under text MIME; stalled
provider can leave pending operation, private snapshot I/O is bounded but still
on the UI thread. No live vault link, auto-sync, provider connectivity or
production acceptance. Next: supported local wiki-link/project relationships,
then explicit Git/vault conflict workflow; actual phone acceptance stays open.

## QA19 — local note relationships
Six agents, two more waves (#5–6): title-only wiki link resolution, recognized
backlinks, explicit missing/ambiguous states, stable target IDs, current-source
revalidation, bounded navigation history, return to previous relationship list.
One heading index per copied-note snapshot avoids repeated whole-note scans.
Exact case-sensitive H1 title matching only; not Obsidian filename/path parity.
Simple lexical scanner skips fences, paths, URLs, embeds and escaped references;
aliases/fragments resolve to note, not anchor. Inline code/complex Markdown may
produce lexical false positives. Only first 64 distinct supported references
per copy are considered; imported markdown remains inert text; no network.
147 Rust entries and 90 JVM policy cases pass, host/ARM64 Clippy, signed APK
and alignment pass; 33 controller states, 15 new relationship viewport/theme
checks with no horizontal overflow or browser errors. QA19 updates QA17/18
using same package/key, version 19/0.1.18 SHA256
f2800fe7a867e267622c352c4112c806f06f1a47ec07bd3e2b9039961c48e52d.
Physical picker, performance and native actual interface still unverified.
Next: bounded explicit note comparison and possible conflict marker detection
for manual GitSync; no native Git index access or live sync yet.

## QA20 — private note comparison, end of seven-wave batch
Final sixth-specialist wave (#7) adds explicit selection of two local copies,
exact newline-sensitive equality, common line prefix/suffix and changed middle
region counts; possible marker-like lines (runs of 7+ same Git marker chars)
are advisory only, including possible false positives in Markdown. No minimal
diff, merge, automatic overwrite, source edits, Git repository or sync claim.
Two-copy snapshot loaded under one lock, linear bounded comparison, stale
selection fails, existing copies unchanged. 150 Rust entries, zero failures/skips,
90 JVM policy tests (unchanged layout/motion glue), host/ARM64 Clippy, signed APK
verification pass; 35 controller states and 10 compare viewport/theme checks.
QA20 updates QA17–19 using same package/key dev.agentrescue.mobile.qa17,
20/0.1.19 SHA256 b1d41c44ac058bbe6bc030fe919571696f7c101e5859836e712e27c3be831dda.
Seven waves completed with six specialists; four verified commits (QA17–20).
All phase acceptance gates remain honestly open; Phase 4 local subset expanded,
native Git integration and Android live workflow not done. Next: actual
device file-picker/import/export/Obsidian handoff evidence; safe Git adapter
research and explicit vault access/conflict detection. Android SAF grants
document URIs, not ordinary filesystem repository paths; manual GitSync is
currently separate. No credentials added or new account needed.

## QA21 — real Git conflict snapshots (Phase 4)
- Rust Gitoxide reads explicitly selected, checksum-verified Git indexes (SHA-1
  and SHA-256, v2–4); bounded input, expanded paths and conflict output. Split
  and sparse/other required extensions are rejected. Actual unmerged index
  stages, not text heuristics, identify base/ours/theirs. Does not open entry
  paths, run Git in production, modify or synchronize the repository.
- Memory → Git conflict snapshot: select an index copy via Android document
  picker, explicit hash format, paginated unmerged paths, cancellation and
  invalid-index handling, results cleared on exit. No raw index persisted.
- CLI tests create actual conflicting Git repositories; v2/v4 SHA-1 and
  SHA-256, ordinary marker text, corruption, unsupported and bounded inputs.
  Host controller tests exercise actual index stages, pagination and clearing.
- 159 Rust tests passed; 90 JVM layout/motion policy checks; host and ARM64
  Clippy, fmt, JNI symbols, ELF/ZIP alignment and signed APK checks passed.
- QA21 APK dev.agentrescue.mobile.qa21, version 21/0.1.20, separate installation
  because prior preview signing key unavailable in this environment.
  SHA256 62b0fc52c4a85033a89c873ca03312605b54498bc0498bd4e04e6c341ec4197c.
- No physical Android or live GitSync verification. Native Git transport,
  source-vault path fidelity, shared agent memory and conflict resolution
  remain open. Snapshot must be selected explicitly; it is not live status.

## QA22 — path-labelled private notes (Phase 4)
- User can import a selected document with a manually entered vault-relative
  Markdown path. This is metadata only, never opened as a path or asserted
  to be the actual source. Path traversal, absolute paths, hidden segments,
  URLs and misleading control characters are rejected.
- Identity includes content and optional label. Identical content from
  different labelled paths is distinct; identical path and body deduplicates;
  different bodies at the same path stay separate with ambiguous link results.
  Case-sensitive label/filename/heading references, unique backlinks, searchable
  labels and explicit duplicate warnings. Legacy version-1 copies reopen without
  labels, and no source document changes.
- 162 Rust tests, 90 JVM policy checks, host and ARM64 Clippy, fmt, signed
  package verification passed. Same package and signing key as QA21, version
  22/0.1.21; install over QA21 to preserve that preview's data.
  SHA256 8e1eab55df13f2162eda28acdb5512b26439d5a99248b749c1227caff5ac66ad.
- Original vault identity not automatically verified; live Git sync,
  conflict resolution, shared agent memory and physical Android remain open.

## QA23 — project-associated private notes
- Explicit association of private copies with validated current project IDs.
  Association is metadata, not filesystem or network access; unlinks do not
  delete notes. A note can belong to up to 16 projects; locked optimistic
  state check prevents stale attach/detach, IDs are bounded and sorted.
- Memory → Project notes lists only associated copies; search is filtered
  and stale association removal checked before opening. All notes remain
  accessible explicitly, including links from other copied notes. Legacy
  snapshots reopen with no associations. No real agent sharing.
- 165 Rust passing tests, 90 JVM policy checks, host/ARM64 Clippy, fmt and
  signed ARM64 APK verification passed. QA23 updates QA21–22 package/key,
  23/0.1.22 SHA256 5ea4d3b50d21445a2a335954be88f45b88ff3224c5c2169ce493800f9c6445bb.
- Original source-vault identity, Git transport and actual physical Android
  picker/accessibility/live Obsidian acceptance remain open.

## QA24 — first live public Git remote reference discovery
- Rust smart-HTTP GET ref advertisement only, following
  https://git-scm.com/docs/http-protocol.html. Fixed HTTPS GitHub destination
  composed from bounded owner/repository names, no redirects or credentials
  provided by Agent Rescue; strict content type/status, bounded packet parsing,
  256 KiB response, 1024 refs, 15 s request budget, exact object-format and
  HEAD/default-branch validation. No object fetch, remote modification,
  local checkout, or synchronization.
- Memory → Public Git remote requires an explicit click with owner/repository.
  Rust handles HTTPS (ureq 3.6.0 / Rustls; platform verifier on desktop,
  WebPKI roots on Android); Java only schedules the worker and reports to
  the active Android session. Cleartext traffic disabled; result ephemeral
  and paginated. Android INTERNET permission added for this feature only.
- Actual Git upload-pack fixture and invalid refs, duplicate/inconsistent
  HEAD, empty repos, SHA-256, URL injection, controller pending/exit handling.
  Actual anonymous HTTPS CLI check for public agent-rescue-vault via configured
  HTTPS proxy succeeded: HEAD/main c23d494b3243e6c86c754c62f09b2837e24e45a2.
  Generic SOCKS default in cloud refused connection; using already configured
  HTTPS proxy succeeded with normal TLS checks. No remote mutation.
- 171 Rust tests, 90 JVM policy checks, host/ARM64 Clippy, fmt and signed
  APK gate passed. Updates QA21–23 package and key, 24/0.1.23.
  SHA256 530d1065307c8aace308287f2ddb3010f65f3a0f68f66a9d539bb4235a889474.
- Device HTTPS request/picker/performance still unverified. Git transport
  currently only ref discovery; fetch/checkout/merge, original vault access,
  authenticated sync and actual shared agent memory are not done.

## QA25 development — swarm wave 1/7
Six specialists integrated after QA24 remote main 913835a.
- Core Git SHA-1 upload-pack request and bounded checksummed envelope, genuine
  Git fixture independently accepted by git index-pack. Not decoded objects,
  transport, checkout or sync.
- Pure explicit three-way note reconciliation with absence, exact bytes,
  classifications and stale review binding; no automatic write or merge.
- Read-only Android SAF tree policy and provider adapter: exact relative path,
  bounded depth/rows/bytes, ambiguity and identity-chain revalidation, no writes
  or persistent URI grant. Not yet wired to Activity or device-verified.
- Explicit local simulated-agent context preview, project/task/recipient binding,
  selected project note snapshot, stale validation and 64 KiB encoded limit.
  This is not actual provider delivery.
- Git/remote UI discard/back behavior, paging, stage descriptions and safe
  stale result handling. Four QA24 defects reproduced and fixed: malformed
  ref advertisement, orphan peeled tag, non-relative index paths and explicit
  .md path ambiguity. Integrated 201 Rust tests passed; 134 JVM policy cases
  and Java API35 compilation passed. No device test. Next wave integrates
  further object validation, CLI planning, provenance and context workflow.

## QA25 development — swarm wave 2/7
- Bounded anonymous smart-HTTP upload-pack transport after explicit reviewed
  SHA-1 branch and a fresh ref check. No redirects or repository credentials,
  15 s per request, 2 MiB pack cap. Genuine fixture-decoded non-delta objects
  verify exact inflated length/zlib bounds, canonical IDs and wanted commit;
  delta objects deliberately reject, graph/path completeness not yet proven.
  An actual live pack transfer remains unverified in this wave.
- Read-only reconciliation CLI accepts explicit bounded file observations or
  caller-confirmed known absence; rejects unsafe paths/types, never writes
  notes, repository or task state, never prints note content.
- Keyed local provider-relative provenance and reviewed copy binding; raw
  IDs/URIs never stored, legacy manual labels distinct, missing/corrupt key
  fails closed. Actual SAF UI picker integration pending.
- Simulated task owner context selection and exact paginated local-only review
  on native controller with safe Unicode display and stale checks; no provider
  delivery. Context receipt store now exists (metadata only, bounded 128,
  atomic and locked) but native history integration pending.
- Independent genuine Git/adversarial tests verify wrong-tip packs rejected
  by decoder and note/recipient boundaries; device acceptance checklist added.
- Integrated 238 Rust tests passed, 134 JVM policy tests from unchanged policy
  helpers, Java API35 compilation, host Clippy and formatting passed.
  Wave1 ARM64 Clippy passed; new architecture/device acceptance remains open.

## QA25 development — swarm wave 3/7
- Bounded REF/OFS delta decoding validates canonical Git IDs and wanted tip,
  rejects missing external bases, bombs, malformed copy ranges, cycles/depth
  and work quota violations. Real Git fixtures accepted by Git itself.
- Actual read-only Rust CLI upload-pack fetch of the public main tip
  913835a5a568e56be0077b1a9579ba66b9fcdbc9 succeeded through configured HTTPS
  proxy and decoded 729 Git objects. Earlier non-delta-only decoder correctly
  refused the same advertised pack. No remote/local repository modification.
- Dedicated wanted commit/tree snapshot validator with safe relative Markdown
  path metadata, mode/order/duplicate/closure and expansion safeguards.
  It does not verify parent history or extract files.
- Android read-only SAF folder picker and one-shot worker integrated with
  reviewed provider-relative exact copy, cancellation, session checks,
  secure preview and explicit consuming approval. No broad or persistent
  URI permission or raw provider ID storage. Provider/device behavior untested.
- Local context approval now records metadata-only durable receipts, including
  task history; split Android state/library roots supported. Security audit
  reproduced cross-library preview replay with identical note/project data;
  private canonical root identity is now bound to preview and confirmation.
- Integrated 263 Rust tests passed, 173 JVM policy cases, API35 Java compile,
  host Clippy and fmt all passed. No physical device runtime or authenticated
  push/sync claim. Wave2 ARM64 Clippy also passed.

## QA25 development — swarm wave 4/7
- Explicit depth-one shallow SHA-1 negotiation and bounded HTTPS transport
  with genuine Git depth-one fixtures. Checks advertised shallow capability,
  exact reviewed tip, legal shallow response framing; rejects unexpected
  history. Existing full-history fetch retained; live shallow transfer
  not yet observed.
- Live public repository tree inspection, full-history transport:
  main 913835a5a568e56be0077b1a9579ba66b9fcdbc9, tree
  3c78734663cda4f0647e4e2a867a56778463870e, 95 entries, 852168 expanded
  bytes, 20 eligible Markdown paths, zero skipped. No local checkout,
  remote modification, or parent-history verification.
- Android explicit reviewed branch/tip tree inspection with bounded metadata
  JSON, paginated results, worker gate and stale/cancel handling; no note
  body or pack crosses Java. No automatic import.
- Exact one-shot Git Markdown note review core, binds selected repository/
  branch labels and validated commit/blob/path/body. No persistence yet;
  source labels are not independent remote attestation.
- Audit reproduced cross-database preview replay in otherwise identical
  split DB state. Added database-bound review API and file identity check;
  UI uses it. Wrong DB, copied DB file, unbound split state and replaced
  note library all reject. Metadata-only receipts remain local.
- Integrated 287 Rust tests passed, 193 JVM policy cases, Java API35 compile,
  host Clippy and fmt passed. Wave3 QA25 signed ARM64 APK built and delivered:
  package dev.agentrescue.mobile.qa25 25/0.1.24, separate from QA24 because
  prior signing key unavailable. SHA256
  dfa056c43c78d3dbc60cb7e56b7d9dbbc00906138d227aa597bc8a679ffe5469.
  No physical phone test.

## QA25 development — swarm wave 5/7
- Live explicit shallow fetch on public main 913835a5a568e56be0077b1a9579ba66b9fcdbc9:
  97 decoded objects vs 729 full (632 fewer, 86.7% reduction), same verified
  tree 3c78734663cda4f0647e4e2a867a56778463870e, 95 entries and 20 Markdown
  candidates. No fallback, checkout, remote writes or parent-history claim.
- Immutable verified public snapshot origin and selected note candidate;
  local fixtures cannot claim public-fetch origin. Exact path/blob/body
  review, typed consuming approval and digest binding.
- Native tree now uses explicitly selected depth-one fetch. Selected-note
  retrieval uses typed Rust candidate registry with session/request token,
  capped one-slot worker, status-only Java callback, stale/discard protection
  and secure paged inert review. Approval currently creates/discards local
  artifact; not imported or sent yet.
- Core durable private Git note import binds exact reviewed source labels,
  object IDs and body with separate keyed MAC; distinct from SAF/manual
  copies, old snapshots remain readable. Typed remote origin persistence and
  native consuming import integration next wave.
- Adversarial shallow historical-blob and review-scope tests passed.
  Integrated 310 Rust test entries, 219 JVM policy cases, Java API35
  compile, host Clippy and fmt passed. Wave4 ARM64 Clippy passed.
  No physical Android or authenticated sync claims.

## QA25 development — swarm wave 6/7
- Actual typed public shallow retrieval of Roadmap.md on reviewed main
  913835a5a568e56be0077b1a9579ba66b9fcdbc9: exact verified Git blob
  dbe100a1074f5a722116b30cc4a1e0e32e5b39a8, 6940 bytes. No content printed,
  source write or live import performed by the test.
- Native full review now consumes approved Git note into private copy;
  persistent source origin v2 keyed MAC distinguishes sealed public shallow
  fetch vs local snapshot. Legacy v1 evidence remains local-only. Same exact
  copy deduped; manual/SAF/local-Git/public-Git distinctions retained.
  No automatic project association or external delivery.
- Read-only before/after verified tree comparison, classified eligible versus
  ineligible paths without claiming deletion from an unsupported observation;
  exact reviewed commits/repo/branch/origin required. Private three-way planner
  on explicitly selected project-linked copies with same exact path label
  and explicit known absence; neither infers actual shared vault/ancestry.
- Exact private note export core (one-shot reviewed payload, fresh selected
  note and private library identity, no destination/file write yet).
- Android private-screen/window protection, exact path entry without autofill,
  page navigation focus, large-text wrapping and TalkBack policy. Physical
  200% text and provider lifecycle manual checklist added.
- Integrated 327 Rust tests, 253 JVM policy cases, API35 Java compile,
  host fmt/Clippy passed. Wave5 ARM64 Clippy passed. Actual Android runtime
  still not observed. Native authenticated push/sync and real agent providers
  remain out of scope of this verified preview.

## QA26 — seven-wave swarm completed
Six specialists worked in seven sequential integrated waves (42 specialist-
wave assignments), plus integration and verification. All seven checkpoints
were tested before local commit. This is progress within Phase 4, not phase
completion.

- Deterministic comparison summary, case/eligibility transitions, concealed
  historical/skipped object checks, offline paired-shallow-snapshot CLI.
- Explicit private-note export UI: exact paged review, full page visit gate,
  generic note-ID filename, fresh byte/identity/metadata revalidation at write
  approval, transient user-selected new SAF document only. Hardened export
  request tickets, stale callback suppression, single content URI and write
  grant, strict UTF-8, 64 KiB private-note/8 KiB history limits. No automatic
  source or vault write, and physical provider output parity is unverified.
- Native project-linked private reconciliation: three distinct explicit
  Base/Local/Remote-labelled copies of the same path, caller-selected vault
  label, read-only classification and fresh recheck; no inferred absence,
  source ancestry, merge or synchronization.
- Final independent review includes real Git fixtures, scope/eligibility
  boundaries, exact UTF-8 export, stale root/DB/provenance, forged origin,
  cancellation, and no private body or credentials in metadata receipts.
- Integrated 345 Rust test entries (including three compile-fail doc tests),
  zero failures/skips; 305 JVM policy cases across six repeatable harnesses,
  Android Java API35 compilation, host Clippy and formatting passed.
- Live public GitHub proofs in this batch: full 729 and shallow 97 decoded
  objects, identical verified selected tree (95 entries, 20 Markdown paths),
  exact reviewed Roadmap.md 6940-byte blob. No authenticated Git push from the
  app, no native checkout/automatic merge, no actual provider delivery or
  physical Tecno Android runtime verified.
- QA26 signed ARM64 preview package dev.agentrescue.mobile.qa25, 26/0.1.25.
  Same certificate as the QA25 wave3 APK; install over QA25, no uninstall.
  SHA256 a6e8505607cbde837a48376589e9d969865ab3697491e6b65200692083ad1086.
  ARM64 Clippy, JNI symbol inventory, ELF 16 KiB alignment, ZIP alignment and
  CRC checks, and v2/v3 APK signatures passed. Debuggable preview only.

## QA27 — Phase 4 follow-up, wave 1
Six specialists implemented scoped credentialed Git-read foundations (opt-in,
no live auth), local bounded checkout/index inspection, explicit private vault
association and metadata-only review receipts, one-shot Android credential and
association policies, sync-readiness UI, and stale review fault regressions.
Integrated 373 Rust all-feature tests, 419 JVM cases and API35 compilation;
host formatting and strict Clippy passed. No live authenticated requests, real
checkout mutation, automatic source changes, provider connection, or physical
Android verification. QA26 approved code published to main at commit 8cd529f
with exact tested file trees.

### QA27 wave 2
Integrated 394 Rust tests, 463 JVM cases; host Clippy and formatting passed.
The native association workflow uses a retained typed reviewed Git tree plus
explicit project-linked provider anchor, with late callback and stale approval
guards. Historical exact-note comparisons and local review receipts do not
claim live vault identity. Scoped credentials remain unwired to actual account
requests. Offline exact one-note replacement drafts generate canonical Git
objects verified by real temporary Git; no transport or write takes place.

### QA27 wave 3
416 integrated Rust tests and 499 JVM policy checks, no failures. Actual
temporary Git bare-repository rehearsal applied exactly one note update and
rejected a stale lease. Native scoped comparison review produces only local
receipts; separate offline write plan and pack encoding have no network
authority. Scoped replacement draft, native credential registry and guarded
Java inputs are prepared. Real authenticated reads/writes, physical device
verification, live original vault status and cross-agent delivery remain open.

### QA27 wave 4
Integrated 442 Rust all-feature and 410 default tests, 511 default JVM
checks (+76 opt-in reruns and 15 build-policy cases). Feature-on/off Android
build guards verified, with signed ARM64 authenticated-read preview.
The opt-in native refs read requires an exact review and one-time masked
credential entry; no live credentialed request has occurred. Mock-tested
authenticated one-note write transport and durable sync-attempt journal
separately distinguish unknown, accepted report, and observed ref. No write
UI is exposed; native checkout/physical GitSync and real agents remain open.

### QA28 wave 5
459 all-feature and 416 default Rust tests, 542 JVM checks (+104 opt-in
reruns and 15 build cases). Authenticated refs and exact reviewed shallow-tree
metadata UI/ARM64 build ready for disposable device/account verification.
Journaled write-ahead uncertainty and exact sealed outcome/inconclusive read
reconciliation now exist as core software; no real live write or auth test
and no native execution control. Phase 4 still open for device, actual vault
checkout/synchronization, and shared agent delivery.

### QA28 wave 6
476 Rust all-feature, 421 default tests and 613 JVM cases passed. Native
offline exact-note replacement preview and Planned/cancelled attempt journal
are available without dispatch. Authenticated exact selected note review,
isolated private historical Markdown checkout subsets, and journal-gated
dispatch facade have mock/host/fixture evidence; no live remote credentials,
remote write or full Git worktree. Android device acceptance is still open.

### QA28 final wave 7
Full six-specialist × seven-wave batch (42 assignments), 489 integrated
all-feature Rust tests, 426 default Rust tests and 654 default JVM cases,
142 opt-in reruns and 18 build-policy cases. Formatting, host and ARM64
strict Clippy both configurations, both signed ARM64 preview APKs passed.
Credentialed selected Markdown read is exact path/blob scoped, read-only,
one-time and displayed for inert confirmation only. CLI checkout subset,
durable attempt and independent ref reconciliation evidence remain bounded
and conservative. No live authenticated requests or remote writes, no
native push UI, no full live checkout or physical phone acceptance.
Preserved mobile-sync main commit eaae680 (runner executable bit only).
Actual Phase 4 acceptance still open; do not mark the entire phase or
real agent connectivity complete. See the device acceptance protocol and
authenticated-note private-copy design for next gates.

### QA29 — three waves, restricted memory and historical checkout preview
Six specialists worked in each wave (18 assignments). QA28 approved 64
commits are on main at b28d142; QA29 tested locally and pending publication
approval. Final integrated 525 all-feature Rust, 441 default Rust, 679 Android
host policy tests, strict host/ARM64 Clippy and non-debug signed ARM64 APKs.
Exact credentialed notes may be kept only after separate consent; distinct
restricted local provenance survives reopen, with no project association,
export, agent transfer, remote write or sync. Historical checkout subset
readback and protected single-note native plan preview are available; native
publication, full synchronization, real provider/agent connections and
physical Android acceptance are not complete. See the Phase 4 device
acceptance and native checkout acceptance protocols. No real credentials or
remote writes were used in QA29 testing.

### QA30 — three waves, isolated checkout and durable history
Six specialists per wave (18 assignments); QA29 published at e0a567a.
QA30 locally verified: 565 all-feature Rust tests, 479 default, 795 Android
host checks, source-contract/policy checks and both signed non-debug ARM64
previews. Explicit exact multi-note review (16 notes/1 MiB) now leads to
separate consent, sealed one-shot fixed private publication and historical
metadata-only receipt. Actual temporary Git/host controller fixtures
verified exact bytes and readback; no live source vault or remote changes.
Physical Tecno acceptance remains open, as do native full Git worktree,
authenticated synchronization/push and real agent connectivity. QA30
publication is pending owner approval.

### QA31 — three waves, Phase 5 provider foundations
QA30 published at 1a2544e. Six specialists per wave (18 assignments);
QA31 local 616 all-feature Rust, 501 default, 924 Android host policy cases,
strict host/ARM64 Clippy and signed non-debug ARM64 previews. Offline
provider profiles and project agents remain disconnected; historical
provider evidence has no execution authority. Host-only OpenAI catalog and
exact separately approved bounded text adapter, explicit CLI consent,
validated optional usage and sealed historical receipts tested with controlled
mock replies. No real credentials, paid calls, deployed relay, actual account
connection, live agent execution or physical phone run. Provider keys remain
server-side by design; secure authorized relay and real provider acceptance
are next. Phase 4 live sync and physical gates remain open. QA31 public
publication awaits owner approval.

### QA32 — three waves, authenticated local mock relay
QA31 21 approved commits published at f71d06c. QA32 six specialists per
wave (18 assignments), final integrated 672 all-feature Rust tests, 517
default, 928 Android host policy checks, strict host/ARM64 Clippy and
both signed previews. Actual local loopback demo verifies scoped
ephemeral sessions, separate exact operator approval, one-shot durable
journal and explicit mock completion, replay and revocation/expiry
denial. It does not contact an AI provider or expose an external service.
Android provides offline relay scope rehearsal only; host secret/session/
server code is excluded. Phase 5 remains in progress pending a separately
authorized real secure backend, real provider/account acceptance, and
physical Android. Phase 4 live sync still open. QA32 publication awaits
owner approval.

## QA33 — Secure reviewed relay transport (18 assignments, 3 waves)

Phase 5 software progress: real local TLS 1.2/1.3 mock relay and reviewed
client, exact expiring catalog consent and no auto retry; separate
host-only budgeted provider approval, sealed one-shot invocation and
durable uncertainty. Revocation-before-invocation and cross-session
credential echo regressions reproduced and fixed. The optional Android
catalog controller passed actual host TLS fixture and lifecycle tests,
and ARM64 compilation; normal APKs remain disconnected with no trusted
provisioning. Real deployment, provider account/paid acceptance,
production identity/credential and billing controls, physical Tecno
test, actual Git sync and real-agent workflow remain open.

716 all-feature and 518 default Rust tests; 928 JVM cases; strict host
and ARM64 Clippy; signed QA33 default and Git-auth-read APKs, verified
native/DEX/all-member payload and signatures. No live provider calls,
actual usage, real credentials, public service, or device test.
See [QA33 evidence](app/docs/QA33-HTTPS-RELAY-BOUNDARY.md) and
[tests](app/docs/TEST-RESULTS.md).

## QA34 — Scoped one-time operator enrollment and pairing (18 assignments)

Phase 5 now has actual local TLS pairing, independent endpoint/project
review, public non-secret enrollment metadata, ephemeral random one-time
code and catalog-only session, opaque operator revocation, conservative
expiry, replay/rate controls, fail-safe private audit and bounded
operator lifecycle with intentional private secret transfer (no public
network bind or TTY CLI). Fixed credential echo, unauthorized journal
exhaustion, expiry-under-lock and contended journal issues. Optional
Android controller actually paired with local TLS server on host,
then separately approved catalog; local discard does not imply remote
revocation. Secure/transient Java policies and ARM64 optional link pass;
normal previews remain unprovisioned and exclude optional client.

768 all-feature Rust tests + one separately invoked fresh certificate
smoke, 673 default host workspace tests; 1,073 JVM policy checks; both
signed QA34 preview APKs verified. Actual deployment, independent
production operator/identity and mobile provisioning, phone/runtime
acceptance, provider credentials/paid request/real handoff and actual
Git sync remain open. No live provider calls, charges or real credentials.
See [QA34 local operator and pairing](app/docs/QA34-LOCAL-OPERATOR-PAIRING.md).

## QA35 — Native Android pairing-only preview (12 assignments, 2 waves)

Native opt-in APK now includes explicit bounded SAF public enrollment
metadata selection, independent verified fingerprint, separate masked
one-time code, dedicated exact owner/request byte-array JNI, final
review/consent and separate catalog review. The actual production
controller was exercised against a local operator TLS server on host.
Operator exports metadata through descriptor-bound private no-clobber
file review; code transfer remains intentionally separate and ephemeral.
Fixed credential-echo, lifecycle/stale callback, secure-view and generic
JNI input regressions, plus operator destination/denied TLS close
handling. Pairing-only APK separate from normal and Git-auth packages.

791 Rust all-feature tests plus one explicit fresh certificate smoke,
693 default host workspace, 1,278 Android JVM cases; strict host/ARM64
Clippy and three signed APKs verified. Final signed pairing APK accepted
only in the pairing payload policy. No actual device installation or
reachable production backend has been tested or configured. The user
must choose/authorize the server and trust identity before physical
pairing, and separately authorize actual provider credential/billing
acceptance. Real provider execution/handoff and Git sync remain open.
See [QA35 Native pairing preview](app/docs/QA35-NATIVE-PAIRING-PREVIEW.md).

## QA36 — Private backend readiness (12 assignments, 2 waves)

Phase 5 software foundation: strict offline manifest review and explicit
public invitation export, exact private RFC1918 endpoint and one permitted
source IPv4 peer, independently reviewed scope (CA/leaf, project, port,
peer, limits, mock-catalog mode), consuming operator authorization before
TLS-key access and private bind. The bounded operator still requires a
trusted local private code-transfer sink; there is no production activation
CLI or deployed service. The phone can see its exact project ID before
import, and native staging rejects public/nonprivate, mismatched numeric
TLS identities and unsupported endpoints before credential entry.

Reproduced and fixed a public fixture key re-encoded in equivalent PKCS8,
private DER ownership on early denial, stale leaf approval, and preview
app label. Exact private preflight/export run successfully with networking
syscalls denied; five public fields, mode 0600, wrong review and overwrite
denied. Real loopback mock pairing and separate catalog consent still pass.
820 all-feature Rust and 720 default host workspace tests, one optional
fresh certificate smoke passed separately; 1,278 JVM policy cases and
strict host/ARM64 Clippy. Three signed QA36 ARM64 previews verified.

No actual non-loopback listener, private host service, production TLS
identity, provider API calls, charges, real credentials, physical phone
test or GitSync acceptance. Secure operator deployment/peer/firewall and
actual Tecno pairing remain open, followed by separately approved real
provider acceptance and agent handoff. See the
[QA36 runbook](app/docs/QA36-PRIVATE-BACKEND-SETUP.md).

## QA37 — Local five-agent collaboration and recovery rehearsal

Owner-directed QA37 starts Phase 6 collaboration without claiming live provider
connectivity. Six specialists participated in one implementation/verification
wave, with targeted toolchain/build follow-up. A project can explicitly register
Leader, Researcher, Developer, Tester and Reviewer as simulated agents, then
record independent per-agent chat histories and per-task advisory messages.
Bounded validated app-private storage preserves old empty-project encodings,
uses existing SQLite revision CAS, and retains task messages across recovery.
Private conversation bodies do not automatically transfer between agents or
enter public Markdown task-history exports. Recording text grants no execution,
ownership, progress or provider authority.

The native UI offers protected local chat/task views, bounded exact message
composition, stale/cancel/reopen and project-scope protection, and an explicit
disposable scripted rehearsal in Projects. The actual core exercise creates
five dependent simulated tasks, ten isolated chat entries and six shared task
messages, interrupts Developer at 50%, checkpoints, hands to Reviewer and
checks completed state and saved receipts after reopening SQLite. The standalone
CLI rehearsal ran under a syscall-denying Linux seccomp filter, with duplicate
project IDs rejected. No model inference, credential use, live network/provider
requests or external execution.

853 all-feature Rust tests and 753 default host tests passed, plus one separately
run fresh-certificate smoke; 1,378 JVM policy cases, full strict host Clippy,
fmt/diff and ARM64 APK checks. Physical Tecno/device runtime remains unverified.
Actual autonomous provider collaboration, provider eligibility/authorization,
execution environments, backend deployment and real shared delivery remain open.
See [QA37 local collaboration](app/docs/QA37-LOCAL-COLLABORATION.md).

## QA38 — Read-only external bridge integration

Owner chose ChatGPT + Chat BBT via the Termux bridge. QA38 adds a bounded
historical observation model separate from simulated agent and provider state,
a reviewed native metadata import, and an opt-in host-only fixed repository
GitHub comment reader. Exact source IDs, timestamps, marker/digest binding,
strict schema, duplicate/conflict handling, and project revision CAS prevent
silently changing recorded evidence. No raw comment bodies, credentials,
provider status, execution permission or task approval are imported. Existing
task-history public Markdown export remains metadata-only and excludes bridge
observations. The Android host-only credential/transport feature is excluded.

A consuming reviewed local task completion or stopped checkpoint handoff binds
the exact persisted project revision, owner and checkpoint. Existing SQLite
CAS/atomic receipts remain authoritative; no distributed lease or automatic
external task retries are implied.

Six specialists participated in a focused implementation/QA wave. Actual
GitHub connector-read readiness and planning-result comments were converted
offline into sanitized metadata with the verified CLI under a syscall-blocking
filter. The host REST transport was tested against bounded synthetic responses,
not live host authentication. Self-reported labels are not identities, live
agent status, or dispatch authority. No live provider calls, bridge repo
mutations, paid operations, credentials or phone execution were undertaken.
894 all-feature Rust tests, 787 default host tests, separately run optional
fresh certificate smoke, 1,447 Android JVM policy cases; strict host Clippy and
fmt/diff passed. QA38 remains a read-only bridge integration foundation;
physical native testing, a separately authenticated live connection and real
workflow dispatch remain open. See [QA38 bridge coordination](app/docs/QA38-BRIDGE-COORDINATION.md).
