# Phase 1 checkpoint — 2026-12-25
- Host Rust 1.101.0: 44 passing entries including compile-fail guard and FIFO child test helper; zero failures.
- Android QA: NDK r27d API26 native ARM64 debug cross-build linked; Android-target Clippy passed.
- SDK35 aapt2 packaging, zipalign, APK v2/v3 signatures, CRC and ELF launcher symbol verified.
- QA1 APK SHA-256 d70aeea811dd912fc0fc5c1475abd75a098ff53c4cc8da3ca1708714714eb611.
- No emulator or real phone launch. UI host tests are not proof of Android touch behavior.
- RED: unresolved APIs; security tests independently reproduced symlink handling and FIFO hangs.
  GREEN: no-follow/nonblocking regular file checks, revision locking, private deserialization.

## Wave 2
- `cargo test --locked --workspace`: 74 passing entries, no failures, includes 7 native UI model tests, 6 SQLite regression tests, 5 independent integration tests and one compile-fail guard.
- `cargo clippy --locked --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check`: pass.
- NDK r27d/API26 arm64 build and Android-target Clippy pass; ELF links no dynamic SQLite.
- QA2 debug APK SDK35 v2/v3 signature, alignment and CRC verify; same QA1 debug key in this session; versionCode 2, SHA256 d40c50f78022e4452e97341917a27ab4b3f779eab18b3a4bb3838b9c916846d2.
- Real phone launch unverified; no persistent recovery package file or Android Git sync yet.

## Durable handoff follow-up
- 76 host test entries, 0 failures; host and Android-target Clippy pass; NDK arm64 link pass.
- Schema 1 migration and durable atomic handoff/reopen regression tests pass.
- QA3 signed, aligned, ZIP CRC checked. VersionCode 3, same debug key from this session.
- SHA256 7b00b3dff84c1efb047541ce586e990fd99d4e84587ca3d911b821444efeaa7c.
- Not real-device tested.

## Phase 1 focused QA6 swarm
- Rust 1.101.0, fresh environment, `cargo fmt --all -- --check`, `cargo test --locked --workspace`, `cargo clippy --locked --workspace --all-targets -- -D warnings`: pass, 114 entries, zero failures/skips.
- Independent host QA confirms 4096-task fixtures, UTF-8 title bounds, saved revision protection, catalog capacity/concurrent admission, preference atomicity and isolation, historical progress compatibility and new retry progress resets.
- Android controller host tests 11/11 including native presentation plus bitmap fallback; Android NDK r27d cross-build/Clippy passed. JNI ABI/launcher checks do not substitute for device runtime.
- Device acceptance steps: [PHASE1-QA.md](PHASE1-QA.md).
- QA6 build script compiled Java/D8 and rebuilt ARM64 with 16 KiB load-segment alignment; 2,286,099 bytes, SHA256 ca77b08454c83508ea525dd263f84d12291f4b3ec2d58a17dbb3f7e3f6a44d28. Exact DEX and stripped ELF payloads, CRC, APK signatures v2/v3, alignment, package, version and launcher verified.

## QA7 corrective regression
- Actual QA6 device launch reached Projects but failed to open SQLite; owner screenshot.
- RED: Android-style ancestor symlink fixture reproduced SQLite CannotOpen extended 1550.
- GREEN: 117 host test entries including catalog creation/reopen through system alias, native first-launch controller, and state-root/database/sidecar symlink rejection; 0 failures/skips. No on-device QA7 run yet.

## QA8 visual redesign
118 host entries passed, zero failures/skips, including live Rust presentation assertions for empty state, navigation, local metrics and task rows. Host/Android Clippy and signed ARM64 native/DEX build passed. APK SHA256 9ef96c89f0dc62eb34708686880b8935b265e407d77e497af1cec784759b640d. Physical Android layout and accessibility remain unverified.

## QA9 mission-control design
119 host test entries, zero failures/skips; host and Android Clippy and signed native/DEX APK build, CRC, alignment and launcher icon verified. Recovery priority and workload use actual project records; tests cover zero and interrupted states. Calculated main foreground text/color contrast pairs in both themes range 6.92:1 to 16.29:1 (not runtime accessibility certification). Physical Android QA pending. SHA256 627b3198087deb1075eef7769811d43952dbb9f979ca328cea9609467ee45d03.

## QA10 / Signal Desk revision
- Baseline 119 locked Rust test entries pass. New regression
  `settings_back_restores_workspace_and_route` reproduced a route-loss failure
  before the fix; final 120 Rust test entries passed, zero failures/skips.
- 53 host JVM layout/motion policy cases across widths 280–1024dp, font scales
  1–2, short orientation and motion enabled/disabled. Run from app:
  `javac -d /tmp/rescue-layout android/src/dev/agentrescue/mobile/LayoutPolicy.java android/tests/LayoutPolicyTest.java && java -cp /tmp/rescue-layout dev.agentrescue.mobile.LayoutPolicyTest`.
- `cargo test --locked --workspace`, host Clippy (`--all-targets -- -D warnings`),
  ARM64 Android Clippy and native/Java/D8 compilation passed. Signed ARM64
  debug package v2/v3, 16KiB alignment, DEX/native exact payload, launcher, CRC
  and package metadata checked by `android/build-apk.sh`.
- QA10 package dev.agentrescue.mobile.qa10, 10/0.1.9, 2,310,741 bytes.
  SHA256 4bc4619914586dcd704a38025548285fab252fadc4a43d528167c645092fbb30.
  Separate QA signing track preserves prior installations.
- No Android emulator or physical device available; native layout and animation
  appearance/smoothness remain unverified on a phone. JVM cases exercise layout
  policy only, not actual View measurement.

## QA11 — Continuity Console, research-first overhaul
- Owner QA10 phone screenshot confirms app opened, workspace created, and rejected empty overview visual design; not full workflow acceptance.
- Six specialist first research wave, then implementation and independent review. Research inventory 28 screen/function references, 6 direct reference screenshot compositions observed. Three browser mockups and selected populated concept inspected.
- 122 locked Rust test entries passed, zero failures/skips; host Clippy, formatting, ARM64 Android Clippy passed. New tests distinguish actual destination/entity identity and generate fixture presentations. Empty overview tests verify one relevant next step and no empty task chart.
- JVM policy cases: 53 layout + 36 motion, both pass. Compile using Android project root:
  `javac -d /tmp/rescue-policy android/src/dev/agentrescue/mobile/{LayoutPolicy,MotionPolicy}.java android/tests/{LayoutPolicyTest,MotionPolicyTest}.java`; run both main test classes.
- Host presentation QA: `AGENT_RESCUE_HOST_FIXTURES=/tmp/fixtures.html cargo test --locked -p rescue-android export_host_presentation_fixtures`; concatenate `docs/concepts/host-preview-shell.html`, fixture HTML and closing div, open in Chromium. 13 separate real controller-derived fixture screens at 360px, no horizontal overflow in host preview. Two long views scroll. This is a browser approximation, neither native UI screenshots nor Android runtime interaction.
- QA11 signed ARM64 debug APK, v2/v3, alignment/CRC/launcher/exact payload verification passed via build script. Package dev.agentrescue.mobile.qa11, version 11/0.1.10, 2,318,933 bytes. SHA256 3fa56b1542fa14bc6aa463fae89b3a96ebbead312b979ac9f2180941e3ed99be. Independent signing track preserves QA10 without uninstall.
- Actual Android visual/motion/IME/TalkBack and performance acceptance pending; no available native runtime or physical-device access. No 90/100 score asserted. No real provider execution.

## QA12 — Recovery queue and design refinement
- Six-agent audit/research swarm; 20 distinct reference screen compositions now directly inspected (6 QA11 + 14 QA12 official publisher App Store galleries). See UI-UX-RESEARCH.md.
- 124 Rust test entries pass, zero failed/skipped. Regression fixtures exercise eight interrupted tasks across two pages amid normal tasks, ID selection, stale record rejection, back/page clamp after resuming, established workspace onboarding, one selected theme and confirmed motion state. Host and ARM64 Clippy pass.
- JVM: 53 layout and 36 motion policy cases pass. 14 Rust-controller fixture screens rendered in browser at 360px, no horizontal overflow; detail/overview scroll vertically. Actual Android layout or interaction is not inferred from this separate HTML renderer.
- Native ARM64 build, Java/D8, v2/v3 signed APK, launcher, exact DEX/native payload, 16KiB alignment and CRC checks pass. Package dev.agentrescue.mobile.qa12, version 12/0.1.11, 2,327,125 bytes, SHA256 e5b81c218ab20978c8f834576e3ad8c77da2534ed37f18900668d6ef9278f0de.
- Actual native runtime screenshot, TalkBack, IME and device frame timing remain unverified (no device/emulator). QA12 isolated from QA11 because previous ephemeral signing key unavailable. No claim physical acceptance or production quality score.

## QA13 — Phase 2 task management slice
- 126 locked Rust test entries passed, zero failures/skips; host and ARM64 Clippy passed.
- Dependency editor fixtures cover saved prerequisites, no-op save, cycle rejection, stale revision, cancellation, assignment selection, release, and readiness before/after prerequisite completion.
- Existing concurrent catalog admission test failed once during integration. Fixed inconsistent SQLite preflight header/schema reads by reading them in one snapshot; full suite passed and 30 repeated targeted concurrency runs passed.
- JVM layout/motion policy: 53 + 36 cases pass. Browser-rendered 3 new editor views from actual controller fixtures were inspected; this is not a native Android render.
- QA13 signed debug APK, package dev.agentrescue.mobile.qa13 version 13/0.1.12, 2,355,797 bytes. SHA256 efcf1b706fc2786fa754560d9ea6ad03ba4f64dca665a35a1e203e35ba4aa9e6. ARM64, DEX/native payload, v2/v3 signatures and 16KiB alignment verified by build script.
- Physical device, TalkBack, IME and motion performance still pending; no real provider connected. The existing simulated handoff still selects an idle recipient automatically; explicit recipient picker and complete assignment history remain follow-up. Earlier QA installs remain intact.

## QA14 — explicit handoff and history
- 127 locked Rust test entries passed, zero failures/skips. Host and ARM64 Clippy passed. Existing QA13 layout/motion tests unchanged.
- New end-to-end host test selects a non-first recipient, checks cancel preserves original ownership, saves the selected recipient's durable receipt without automatically resuming, completes the simulation, persists ownership event types and reuses a completed agent.
- Assignment, release and handoff events contain no agent name/ID in the public reviewed metadata export. Older snapshots lacking these new events remain readable; old builds cannot necessarily read the new event variants. No historical ownership events invented.
- QA14 package dev.agentrescue.mobile.qa13, version 14/0.1.13, 2,359,893 bytes. SHA256 1d8ea233d7351ce06a5b3662a32480b1177a96d1f9042ed49fc142931f04e11a. Same signing identity as QA13 so it can update without deleting existing data. Signed ARM64 build and package checks passed.
- Device acceptance remains pending; no actual phone or emulator execution.

## QA15 — private recovery checkpoint context
- 130 Rust test entries passed, zero failures/skips, host and ARM64 Clippy passed.
- Schema 3 migrates existing v1/v2 SQLite state. Durable checkpoints bind a validated interrupted task, exact source revision, checksum and source snapshot. Duplicate identical save is idempotent; changed content at same source revision fails closed. Stale revision and non-current recovery context cannot silently become current.
- New controller workflow test verifies custom multiline summary, blank next action rejection, persistence across reopen, selected handoff preserving actual saved context, and no automatic resume.
- Three controller-derived host preview screens inspected. Native Android multiline input, keyboard and animation QA still not run.
- QA15 signed ARM64 debug APK, package dev.agentrescue.mobile.qa15, version 15/0.1.14, 2,376,277 bytes. SHA256 1bf255f54ca90c96f38f883faa52e22e45b4904c049912e83ef99e878a68e6dd. Package checks passed. New package because previous temporary signing identity was unavailable.
- Checkpoint data is private, descriptive and non-executing; no external files, commands or provider calls, no cloud sync. Existing apps/data unchanged.

## QA16 — checkpoint history and stopped-local recovery
- 131 Rust test entries passed, 0 failures/skips; host/ARM64 Clippy, native ARM64 and APK verification passed.
- New database regression: two running simulated tasks; explicitly recover only the selected stopped one, keep the other running, reject stale and duplicate recovery, save two immutable checkpoints, list descending revision IDs and verify historical snapshot reads.
- Native controller exposes paginated read-only checkpoint history with current/historical context and an explicit local stopped-simulation recovery action. No remote detection, rollback, file restoration or provider action.
- QA16 signed APK dev.agentrescue.mobile.qa15 version 16/0.1.15, 2,388,565 bytes; SHA256 0ce4a70eb8e7e4b76f3efb7bb44ff9989aea073580a9b1d9785428488d01e8d8. Same signing track as QA15. Native visual, IME, accessibility and device acceptance remain pending.

## QA17 — native Memory and reviewed export
- Six specialist agents, two waves including independent source and visual review.
- Host Rust 1.101.0: 137 passing entries, zero failures/skips, fmt and Clippy pass; Android ARM64 Clippy and build pass.
- JNI callbacks for exact reviewed bytes and completion are linked; Android SDK35 packaging, v2/v3 signatures, CRC, alignment and native ELF checks passed.
- Native JVM layout and motion policy: 54 + 36 cases; five-tab navigation adapts to 3+2 rows when narrow.
- Rust tests: redaction, snapshot/revision mismatch, bounded export, duplicate approval, cancel and bogus success, Unicode local search, ranked vault core search, capped traversal.
- Browser host preview: 25 controller-derived screens; new Memory/export screens across 16 viewport/text-scale checks, no browser errors or horizontal overflow. Not actual Android screenshots.
- QA17 package dev.agentrescue.mobile.qa17, 17/0.1.16, SHA256 6e98ddbd2c9150d15ec03fa578b77566c2d3535e9a4a9823218d4b8b8c3886b0.
- Real Android SAF/Obsidian launch, write, cancel, provider failure, rotation, lifecycle and GitSync tests pending. Note export is user-selected one-file write, not atomic Git sync; no claim of provider no-clobber. Stalls and partial files possible.

## QA18 — private imported note library
- Six specialists, two more development/review waves. Host Rust 144 test entries, no failures/skips, fmt and host/ARM64 Clippy passed.
- Core: exact duplicate, 64 KiB/16 quota, concurrent admission, malformed snapshot, symlink/hardlink refusal, stable IDs and persistence. Controller: cancel/late import, exact export unaffected, Unicode pagination, private copy removal and reopen.
- JVM layout 54 + motion 36 cases passed. SDK35 signed ARM64 build verified (v2/v3, CRC, ELF and JNI, alignment).
- Thirty controller fixtures; five new note states, 20 viewport/large-text browser checks, no horizontal overflow or browser errors. Not Android screenshots.
- QA18 same package/key as QA17, SHA256 c20a666484e34c405c2db90629de6b84411076c487b760c129f0562ffa78b550.
- Device checks: Android SAF source provider, strict picker MIME, cancellation, slow provider, process death, reopen, accessibility, and real Obsidian interaction. No source modification, Git sync or physical test claimed.

## QA19 — local links and backlinks
- Six specialists, two further waves, 147 Rust test entries, zero failures/skips. Host/ARM64 Clippy and fmt pass. Existing 90 JVM policy cases unchanged; SDK35 ARM64 signed build, JNI/ELF/alignment/CRC checks pass.
- Core exact heading match, alias/fragment, missing/ambiguous target, deletion, cap, bounded local backlink checks. Controller follow/back and stale ambiguity/deletion fail closed.
- 33 controller fixture screens; 15 relationship viewport/text/theme checks with no horizontal overflow or browser errors, host preview only.
- QA19 SHA256 f2800fe7a867e267622c352c4112c806f06f1a47ec07bd3e2b9039961c48e52d.
- Lexical Markdown subset, not full vault topology; native Android runtime and performance unverified.

## QA20 — local comparison
- Seventh wave, 150 Rust passing entries, zero failures/skips; host/ARM64 Clippy and fmt pass; unchanged 90 JVM layout/motion policy checks.
- Core exact text and line endings, changed middle bounds, possible marker-like syntax, large repeated-line input, deletion/stale copy rejection, no mutation.
- Android controller selection, stable IDs, fresh comparison, stale deletion, source preservation; signed ARM64 APK and CRC/JNI/ELF alignment verified.
- 35 controller fixture states; 10 comparison viewport/theme checks no overflow or JS errors, not native device screenshots.
- QA20 SHA256 b1d41c44ac058bbe6bc030fe919571696f7c101e5859836e712e27c3be831dda. Same preview package/signing identity as QA17–19.
- No physical Android, actual Git repository conflict/merge, or live sync verified.

## QA21 — real staged Git conflict inspection
- 159 Rust tests passed; no failures or skips. Actual Git fixtures cover
  SHA-1 v2/v4, SHA-256, clean marker text, malformed/corrupt/split/oversize,
  symlink rejection, UI pagination and snapshot lifecycle.
- 90 JVM layout/motion policy checks; fmt, host and ARM64 Clippy passed.
- Official NDK r27d/API 35/build tools 35.0.0 checksums verified; APK build
  initially rejected Java lambda bootclasspath linkage, fixed with native
  Runnable syntax and rebuilt. Signed ARM64 APK passed JNI, ELF, ZIP and
  v2/v3 signature gates. QA21 label and version verified.
- SHA256 62b0fc52c4a85033a89c873ca03312605b54498bc0498bd4e04e6c341ec4197c.
- No Android runtime or live GitSync/transport verification.

## QA22 — explicit vault path labels
- 162 passing Rust tests, zero failure/skips; 90 JVM policy checks. Legacy
  snapshots, distinct same-body paths, duplicate path revisions, exact
  qualified/filename links, unique backlinks, unsafe paths, cancel/retention
  and note reader labels tested. Host and ARM64 Clippy and formatting pass.
- APK verification: version 22/0.1.21, QA21 signing/package retained, JNI/ELF/ZIP
  and v2/v3 signature checks. SHA256
  8e1eab55df13f2162eda28acdb5512b26439d5a99248b749c1227caff5ac66ad.
- No device or actual-vault identity verification, no sync or source file writes.

## QA23 — project-associated private notes
- 165 Rust tests + 90 JVM checks passed; no skipped or failed cases, fmt,
  host/ARM64 Clippy pass. Added bounded project links, persistent associations,
  stale updates, invalid IDs, atomic quota refusal, note filtering and removal
  while another local action changes the association.
- Signed ARM64 APK, version 23/0.1.22, QA21–22 signing identity retained.
  Package, JNI, ELF/ZIP alignment, v2/v3 signature verified.
  SHA256 5ea4d3b50d21445a2a335954be88f45b88ff3224c5c2169ce493800f9c6445bb.
- No physical Android, real agent sharing or live sync verified.

## QA24 — anonymous live public Git reference discovery
- 171 Rust tests passed, zero failures/skips, 90 JVM checks; formatting, host
  and Android ARM64 Clippy pass. Actual upload-pack fixture plus strict
  pkt-line and remote destination validation, controller ephemeral state.
- Live desktop CLI observation with configured HTTPS proxy:
  HEAD/main c23d494b3243e6c86c754c62f09b2837e24e45a2; no repository mutation.
  Default cloud SOCKS configuration refused connection, while the already
  configured HTTPS proxy completed a normal TLS-validated GET.
- Android signed ARM64 package version 24/0.1.23, native worker/result JNI
  symbols, ZIP/ELF alignment, signatures v2/v3 verified. SHA256
  530d1065307c8aace308287f2ddb3010f65f3a0f68f66a9d539bb4235a889474.
  No actual Android network/picker runtime verified; no object sync.

## QA25/26 seven-wave integrated verification

| Wave | Rust passing entries | JVM policy cases |
|---|---:|---:|
| 1 | 201 | 134 |
| 2 | 238 | 134 (unchanged JVM policies) |
| 3 | 263 | 173 |
| 4 | 287 | 193 |
| 5 | 310 | 219 |
| 6 | 327 | 253 |
| 7 | 345 | 305 |

Each integrated wave ran the locked workspace tests, zero failed/skipped on
the final run, and formatting/host strict Clippy. Earlier interim failures
were reproduced/fixed before checkpoint commits. Agent-specific regression
runs were independent, not substitutes for the integrated totals. Actual
public read-only HTTPS GitHub full/shallow fetch, selected tree and note
identity verified; Android native UI controller tests and API35 Java
compilation, not a physical phone or actual GitSync login check.
Run repeatable Android host policy gate with
`bash app/android/test-policies.sh /path/to/api35/android.jar`.

QA26 final APK: dev.agentrescue.mobile.qa25, 26/0.1.25, same certificate
as QA25 wave3, SHA256
a6e8505607cbde837a48376589e9d969865ab3697491e6b65200692083ad1086.
ARM64 Clippy, JNI, 16 KiB ELF and ZIP alignment, CRC, v2/v3 signatures and
manifest identity passed. Debug preview only; no device/runtime claim.

## QA27 integrated wave 1
- Six specialists delivered independently verified commits, then all were integrated.
- 373 locked workspace Rust entries passed with all features, including four
  compile-fail doctests; zero failures/ignored; strict host Clippy and formatting.
- 419 JVM policy cases passed across eight harnesses, plus API35 bridge compilation.
- Checkout inspection exercised actual temporary SHA-1/SHA-256 Git repositories;
  raw tracked bytes and index conflicts are observations, not a clean-status proof.
- Credentialed Git read transport is opt-in, fully synthetic/mock tested only.
  No real credential, private repository, authenticated request, or remote write.
- Reviewed associations and sync-plan receipts stay app-private; the selected
  public/local Git snapshot is historical evidence, not a live checkout or sync.

## QA27 integrated wave 2
- 394 locked workspace Rust tests with all features; zero failures/ignored.
  Strict host Clippy and formatting passed. API35 Java bridge and 463 JVM
  policy cases across nine harnesses passed.
- Found credential-shaped repository input could construct an authenticated
  grant; fixed label and exact token matching before request creation and
  verified independent RED/GREEN tests. No live authenticated requests.
- Explicit typed tree and provider-anchor association, historical per-note
  comparison, bounded count-first checkout status CLI, one-shot credential
  worker/field policies and offline reviewed single-note write plan.
- Actual temporary Git independently verified proposed blob/tree/one-parent
  commit hashes and exactly one changed existing Markdown file. The verified
  plan is inert: no actual receive-pack, remote update, or source write.
- Intermediate QA27 preview built and signed using its isolated package and
  fresh preview key, preserving QA26. Device testing remains open.

## QA27 integrated wave 3
- 416 locked workspace Rust tests passed, zero failures/ignored; formatting
  and strict host Clippy passed. Android auth-feature ARM64 Clippy passed
  for the standalone credential-read registry; 499 JVM cases and API35
  bridge compile passed for the integrated Java widget preparation.
- Exact local per-note comparison plan review and durable metadata-only
  receipt are available in the native controller. Separately, reviewed
  one-note replacement draft is bound to persisted project/vault scope
  and exact Git snapshot plus selected bytes; no persistent payload.
- Real temporary Git receive-pack accepted the exact one-ref, one-note
  update generated from bounded SHA-1 PACK v2; an independently advanced
  sibling branch then refused a stale old-OID update. No actual user repo
  write, network mutation or credentials. Report status alone is not
  independent proof of a real remote ref.
- Native one-shot auth registry and guarded credential fields are prepared
  but not yet connected to UI/network at this checkpoint. No live auth.

## QA27 integrated wave 4
- 442 locked workspace Rust entries with all features and 410 default
  entries passed, zero failures/ignored. An integrated CLI stale-lease
  diagnostic regression was reproduced and fixed; full suites rerun.
  Strict host Clippy and formatting passed.
- 511 default JVM policy cases, 76 enabled-variant credential cases
  rerun, 15 shell build-policy cases, both Java API35 variants compiled.
- Actual ARM64 opt-in authenticated-read preview built and JNI exports,
  ELF/ZIP alignment, manifest identity and signatures verified; a default
  interim preview also built with forbidden auth worker symbols absent.
  No phone/runtime check or live credentials.
- Feature-off credential UI cannot be reached; feature-on includes exact
  repository review and one-time credentialed refs read. Credential
  shapes and server-echoed credential metadata are refused; no public
  evidence relabeling, credential storage, or secret-bearing logs.
- Authenticated single-note write transport foundation has mock-tested
  explicit scope, fresh old ref lease, a single CAS POST, no retry or
  force, and separated post-send uncertainty/acceptance/ref observation.
  No live request or actual user repository push, and no write UI.
- Local journal binds attempts by exact branch, draft and digest; unresolved
  states block future plans. Local rehearsal cannot forge remote verification.

## QA28 integrated wave 5
- 459 locked workspace Rust all-feature and 416 default tests passed,
  zero failures/ignored. Strict host Clippy, fmt and diff checks passed.
- 542 default JVM checks, 104 enabled-variant credential checks rerun,
  15 shell build-policy checks; both actual API35 Java variants compiled.
- Feature-on native refs → exact branch/tip → fresh masked credentials
  → bounded shallow tree metadata workflow built for ARM64, with JNI
  symbols/alignment/signatures verified. This is not a live account test.
- Sealed independent reconciliation uses one explicit read-only GET,
  no retry or causal attribution. Journal writes Uncertain before
  possible dispatch, only accepts exact sealed outcomes in current scope,
  and only a matching independently observed new ref can establish
  VerifiedRef; other observations remain blocked. No real POST or
  credential access used; no native push UI.
- Read-only bounded CLI journal summary uses existing private data only;
  does not initialize missing state or migrate/open unsafe DB sidecars.

## QA28 integrated wave 6
- 476 locked Rust all-feature and 421 default workspace tests passed,
  zero failures/ignored. Strict all-feature host Clippy and fmt passed.
- 613 default JVM policy checks, 104 enabled-variant credential checks
  rerun, 15 shell build-policy checks; both actual API35 Java variants
  compiled.
- Native offline replacement review accepts one exact Different note and
  explicit commit metadata; all review pages required; records Planned
  local attempt only, drops inert plan bytes, allows confirmed NotSent
  cancellation; stale sources rejected without modifying selected copies.
- Authenticated exact selected Markdown core review is separate from
  public/local evidence, rejects credential echo after decompression,
  consumes approval digest and remains in-memory only.
- Private historical checkout subset copies explicitly selected eligible
  Markdown into a new isolated private directory using Linux no-follow
  descriptor paths, atomic no-replace publish, and fsync; genuine local
  Git fixture, source/index/HEAD unchanged. Not a complete Git worktree;
  Android syscall/runtime acceptance remains unverified.
- Authenticated dispatch facade uses exact reviewed scope, durable
  write-ahead uncertainty, single-branch process reservation, one transport
  attempt and sealed result. All tests used mock/local data, including
  stale/cancelled scope, panic/lost result, and concurrent read/write refusal.
  No live credentials, actual remote write, or write UI.

## QA28 final seven-wave integrated verification

| Wave | Rust all-feature passing entries | JVM default policy cases |
|---|---:|---:|
| 1 | 373 | 419 |
| 2 | 394 | 463 |
| 3 | 416 | 499 |
| 4 | 442 | 511 |
| 5 | 459 | 542 |
| 6 | 476 | 613 |
| 7 | 489 | 654 |

Final default-feature Rust suite: 426 passing entries. All final Rust
suites had zero failed or ignored; fmt, host strict Clippy (both feature
configurations), ARM64 strict Clippy (both configurations), API35 Java
compilation (both variants), 142 repeated opt-in credential cases and 18
shell feature/symbol checks passed. Independent specialist test runs were
not substituted for these integrated totals. During integration, stale
lease diagnostic regression was reproduced/fixed, and default-only
unreachable credential review states were explicitly documented so strict
ARM64 lint passes without enabling credential navigation.

The seven waves used six specialists in each wave (42 assignments).
Authenticated refs, exact branch/tip shallow metadata and exact selected
Markdown reading are opt-in, explicitly reviewed and one-time. Authenticated
note approval is in memory and discarded, not persistent private import.
Offline draft/attempt review, isolated selected Markdown checkout subset,
and write-ahead credentialed dispatch/reconciliation core passed mocks
and genuine local Git fixture tests. No live authenticated request,
user credential, remote push, real original vault modification or physical
Android/device test occurred. There is intentionally no native push
button, no background retry, and no provider delivery or actual GitSync
claim.

Signed QA28 ARM64 debug previews (package dev.agentrescue.mobile.qa27,
versionCode 28/versionName 0.1.27; distinct from QA26, same QA27 preview
signing identity):
- Default, auth feature off: 5,792,349 bytes, SHA256
  21f351d88159855f978523ae950978314ef2773bef40f81c1141648fc80af5d3.
- Opt-in credentialed read: 5,886,557 bytes, SHA256
  83ebd43f9a84808e91d31b2850bb43ae343a23b7ecafcce1567d366e7c7d94d5.
- Signing cert SHA256
  ce9a239ff953be4eb40c8e28ab0aca45e977ed8bc5a6d775c577a7da618f37cb.
- Package badging, launcher, exact JNI feature symbol inventory, ARM64
  ELF 16KiB alignment, ZIP 16KiB alignment, CRC and v2/v3 signatures
  verified for both. Java 8 source/target deprecation warnings only; no
  physical install, runtime, TalkBack, memory/heat or live account pass.

The remote mobile sync commit eaae680 changed only the executable mode of
the test runner. The final local checkpoint history was rebased onto it
without overwriting user changes; exact file contents match pre-rebase,
only the runner mode differs. Invoke the runner via bash as documented.

## QA29 — three six-specialist waves (18 assignments)

QA28 public main `b28d142` was independently fetched: all 64 approved
commits published by fast-forward, exact tested tree, 489 fresh all-feature
Rust tests and 654 host Android cases. The QA29 integrated progression:

| Wave | Rust all features | Rust default | Android JVM policy |
| --- | ---: | ---: | ---: |
| 1 | 500 | 429 | 659 |
| 2 | 517 | 434 | 673 |
| 3 | 525 | 441 | 679 |

Final integrated suites: zero failed/ignored; format and strict host Clippy
both configurations; ARM64 strict Clippy both configurations; API35 Java
compilation both variants, 142 additional opt-in reruns and 18 build policy
cases. Final ARM64 default lint initially found the opt-in-only save-result
enum variant unreachable; scoped default-only annotation then full Rust
regression and both ARM64 lint/build gates passed. Independent specialist
test totals are not added to the integrated counts.

QA29 adds restricted credentialed historical private-copy storage and an
explicit separate native keep consent. Genuine mock-authenticated sealed
import/reopen, exact provenance/body, concurrent duplicate/quota handling,
unsafe permissions, root/key substitution, denied egress and stale receipts
were exercised. Independent temporary sealed mock cross-feature and UI
reopen checks both passed; no fixture key or private data committed. Default
release cannot initiate credentialed reads, but can read previously kept
restricted copies. Encoded Basic credential echo and credential-shaped
label/path boundaries were tested with synthetic data only.

Checkout readback verifies exact expected historical subset bytes, manifest
and bounded descendant namespace/metadata without mutation. Native one-note
preview reviews exact retained typed snapshot/path/blob/body with inert
pagination, no filesystem destination or publication, no new network request.
Lifecycle invalidation prevents stale actions; paused transient Rust state
may remain in memory until resume/configuration or destroy. Actual Android
runtime, multi-note selection, native isolated publication, authenticated
live sync, actual original vault and real agent delivery remain open.

Signed non-debug ARM64 previews (separate package
`dev.agentrescue.mobile.qa29`, versionCode 29, versionName 0.1.29):
- Opt-in authenticated read: 5,952,085 bytes, SHA256
  `d927f02bd53c3d937acaf54cf96585d2ca798e43922a513cb7456efef5a5a513`.
- Default: 5,845,589 bytes, SHA256
  `0b6381eff99bc7d5fd8d7944ad56ac2fa17c32af5ff893cf7a57f75345b8d4bb`.
- Signing cert SHA256
  `6a099d11eadd4bb3619fd5444769f4e7374a0b7ca208cdde0eaaecc658c71a68`.
- Exact packaged native/DEX bytes, ARM64 ELF and ZIP 16 KiB alignment, CRC,
  v2/v3 signatures, package/launcher, strict auth JNI symbol inventory and
  non-debug badging verified. A synthetic debuggable manifest was recognized
  by the same rejection predicate. No real physical Android install, account
  authentication, remote write or performance/heat check was performed.

The mobile sync at `2c39e37` changed only the executable mode of
`app/android/test-auth-build-policy.sh` to 0644. Preserve it; invoke via bash
from the existing runner. Rebase onto the observed mobile head without force.

## QA30 — three six-specialist waves (18 assignments)

QA29 public main `e0a567a` was independently fetched: all 23 approved
commits published by fast-forward, exact tested tree and mobile sync preserved;
525 fresh all-feature Rust tests and 679 Android policy cases.

| Wave | Rust all features | Rust default | Android JVM policy |
| --- | ---: | ---: | ---: |
| 1 | 538 | 454 | 761 |
| 2 | 552 | 468 | 790 |
| 3 | 565 | 479 | 795 |

Final integrated suites: zero failed/ignored, formatting, strict host
all-target Clippy and ARM64 Clippy in both feature configurations, both
API35 Java variants, 142 repeated opt-in credential and 102 checkout cases,
24 shell feature/symbol checks and 30 cross-language source-contract checks.
Initial ARM64 lint found a collapsible JNI branch; fixed and both final ARM64
lint/build gates passed. A host all-target test-module ordering warning was
also fixed and retested. Independent specialist counts are not added.

Actual disposable Git checkout fixtures and controller tests exercised up
to 16 notes/1 MiB, exact UTF-8/BOM/CRLF bytes, explicit complete review and
separate consent, stale project/session denial, fixed app-private root,
durable write-ahead uncertainty, atomic no-clobber, prepublication exact
namespace/inode verification, sealed immediate readback, history reopen,
and tamper/removed-lock/race refusal. Before actual worker claim,
cancellation drops the plan; after claim it suppresses delivery and does
not undo or promise absence of publication. A generated destination is not
an arbitrary path, Git working tree, source vault, remote authority or
sync. History does not create storage or reread output bodies. No raw
credentials, bodies via the worker JNI boundary, or production test keys
were committed. No user-vault changes, real remote writes, or physical
Android runtime occurred. Hostile same-UID storage rollback/deletion and
permanent filesystem integrity remain outside the demonstrated guarantees.

Signed non-debug ARM64 previews, package `dev.agentrescue.mobile.qa30`,
versionCode 30/versionName 0.1.30:
- Opt-in authenticated read: 6,091,349 bytes, SHA256
  `c802378e1529902ef23570eee9d91526d5a1d649760bf3d6539c791e82d45f0a`.
- Default: 5,984,853 bytes, SHA256
  `9a8c7fdff059a927912231f74e230aa98610c8459b1c90858b6a378259687216`.
- Signing cert SHA256
  `e460d02e9da3ba6156631d792bcf7cb342c7d07d829d502bf424da862b3e87b9`.
- Exact packaged bytes, CRC, v2/v3 signatures, ELF/ZIP 16KiB alignment,
  non-debug badging, package and required checkout/feature JNI symbol
  inventory verified. Actual Tecno installation, Android root permissions
  and SELinux, kernel renameat2, lifecycle, accessibility, performance and
  real account acceptance remain open. No native full Git worktree/live
  synchronization or agent-provider delivery claimed.

## QA31 — three six-specialist waves (18 assignments)

QA30 public main `1a2544e` was independently fetched: 21 approved
commits published by fast-forward, exact tested tree and mobile sync
preserved, fresh all-feature QA30 regression 565/565.

| Wave | Rust all features | Rust default | Android JVM policy |
| --- | ---: | ---: | ---: |
| 1 | 580 | 490 | 829 |
| 2 | 597 | 495 | 861 |
| 3 | 616 | 501 | 924 |

Final integrated suites: zero failed/ignored, formatting, strict host
all-target Clippy and ARM64 Clippy both configurations, both API35 Java
variants, 142 opt-in credential and 102 checkout repeats, 24 authenticated
build, 30 checkout bridge source, 29 provider build, 43 provider source and
50 provider payload policy cases. Both actual Android packages passed
locked feature graph, exact JNI inventory and DEX/stripped-native payload
scans. Final integration caught an owner-only receipt-directory fixture
mismatch, a source-gate/doc-comment ordering issue, and a false positive
from adjacent harmless token-prefix string constants in Android compiled
data. Explicit fixture permissions, cfg/doc ordering and NUL-separated
prefix data fixed the root causes; no scanner exceptions or safety weakening.
Full tests and both builds rerun green.

Offline profiles and named provider agents across six descriptive kinds are
distinct local metadata and remain disconnected. Legacy historical
observations cannot authorize execution, assignment or handoff, and
provider-like labels are guarded against common token shapes (not a
universal secret detector). A host-only Linux/macOS/Windows adapter provides
explicit one-page OpenAI catalog GET and one separately approved text POST
with exact model/input/digest, bounded 16–512 output tokens, store:false,
stream:false, no tools, previous context, redirect, retry or fallback.
Text CLI bounded nofollow file review/execute and receipt storage currently
fail closed outside supported Unix hosts. Controlled mock transports
exercise valid, partial, incomplete, rejected, unknown, malformed,
contradictory scope, usage, token echo, and oversized responses.
Explicit metadata-only host receipts distinguish historical reported usage
from unavailable; no inferred price, credentials, prompt, output text,
model IDs or account details stored. No actual API key, paid call, account
connection, deployment, remote provider execution or native phone run.

Signed non-debug ARM64 previews, separate package
`dev.agentrescue.mobile.qa31`, versionCode 31/versionName 0.1.31:
- Auth-read (Git opt-in only): 6,169,173 bytes, SHA256
  `636d05d72cde40ebcfc8d1d680d9269c7a2e8cf0601cd71122286e00d3a276ac`.
- Default: 6,062,677 bytes, SHA256
  `a70dfa161df0f7ff6ec5d1e35cd08d9ac39f338066095a6285690aca0d46c9de`.
- Signing cert SHA256
  `0dee970566fd06f53d344992adc9f61b2940ebd1841d5c295e4ec70d8a9746eb`.
- Exact package/launcher, non-debug badging, CRC, v2/v3 signatures,
  ELF/ZIP 16KiB alignment, feature JNI inventory and host-provider
  exclusion checked. Physical Tecno and actual provider/backend acceptance
  remain open; no production deployment or provider API client in the APK.

## QA32 — three six-specialist waves (18 assignments)

QA31 public main `f71d06c` independently fetched: all 21 approved
commits published by fast-forward, exact tested tree, 616 fresh
all-feature Rust tests. QA32 integrated progress:

| Wave | Rust all features | Rust default | Android JVM policy |
| --- | ---: | ---: | ---: |
| 1 | 642 | 514 | 926 |
| 2 | 658 | 515 | 928 (source-gate fixture literal corrected in wave 3) |
| 3 | 672 | 517 | 928 |

Final integrated suites: zero failed/ignored, formatting, strict host
all-target Clippy and ARM64 Clippy both configurations, both API35 Java
variants, 142 opt-in credential and 102 checkout repeats, 24 authenticated
build, 30 checkout bridge source, 53 host exclusion build, 43 provider
source, 131 APK payload and 68 relay source checks. Both actual APKs
passed locked Android feature graph, exact JNI inventory and DEX/native
payload scans. Wave 2 Android source gate correctly refused a host receipt
filename literal in a test; replaced with full root-entry equality,
never weakened the gate.

Actual Linux loopback TCP fixture and mock router end-to-end tests verified
fixed no-public-bind transport, bounded strict HTTP, one scoped ephemeral
bearer, exact live-session preview binding, server-owned approval and
monotonic expiry/revocation, no HTTP approval or token-mint route, one-shot
journaled uncertainty before deterministic mock work and sealed matching
MockCompleted finalization. Revoked/expired preview ID reuse and journal
root replacement vulnerabilities reproduced and fixed. Bounded
process-lifetime preview tombstones, durable dispatched-request replay
denial, exact presented bearer echo and malformed or ambiguous wire
rejection tested. History is mock metadata only and does not imply real
provider status, token usage or execution authorization. Production TLS,
public deployment, real provider account/key/usage, authenticated mobile
network client, physical device and live Git sync all remain open.

Executed final host-only local demo with provider key environment removed:
one catalog response, one text preview, one mock text completion, three
rejected confirmations/replays, two durable mock records verified after
reopen, temporary fixture removed. No real provider calls or paid requests,
no production service or client session provisioned. Native readiness and
synthetic rehearsal remain offline without credentials, URL or connection.

Signed non-debug ARM64 previews, separate package
`dev.agentrescue.mobile.qa32`, versionCode 32/versionName 0.1.32:
- Git auth-read opt-in: 6,206,037 bytes, SHA256
  `136bbc06761848ffa9d03857093b9fe85a9be89d33043ffab37290af45a31e98`.
- Default: 6,107,733 bytes, SHA256
  `e2c16d2a6d190df7b5f0c728fa6be2ccfbc91dab35ee88f1fa7b8a7d83adfa8e`.
- Signing cert SHA256
  `9944f779a340d2f1c7f830cd1c0c2d80487f7baabc89112b25756743563cdfc8`.
- Exact packaged bytes, CRC, v2/v3 signing, ELF/ZIP 16KiB alignment,
  launcher/non-debug badging, provider/relay host implementation exclusion
  verified. No physical installation or Android runtime acceptance.

## QA33 — three six-specialist waves (18 assignments)

QA32 published independently to main `689d03f` (22 approved commits,
exact tree). QA33 verified integration:

| Wave | All-feature Rust tests | Default Rust tests |
| --- | ---: | ---: |
| Baseline QA32 | 672 | 517 previously verified |
| 1 | 690 | 518 |
| 2 | 703 | 518 |
| 3 | 716 | 518 |

Final all-feature/default tests: zero failures or ignores; strict
all-target Clippy both host configurations, format and diff checks pass.
ARM64 strict Clippy both standard preview configurations and combined
optional catalog/Git auth configuration. Final rebuilt stripped native
libraries match the corresponding actual packaged bytes **exactly**.
Android API35 Java policy: 928 JVM cases; 142 opt-in credential and 102
checkout repeats; auth build 24, checkout source 30, provider build 60,
provider source 68, payload 304, relay source 86. Duplicate test fixture
inventory caused an initial integrated policy failure; corrected to
exact canonical four DER files, not relaxed. Both native and DEX
payloads plus all unsigned archive members passed known-marker/key and
synthetic fixture exclusion, feature graph and exact JNI checks.

Actual reviewed TLS client/server diagnostic: 1 catalog, 1 exact preview,
1 mock completion, 5 rejected requests, 2 durable records verified after
restart, temporary fixture removed. TLS 1.2/1.3, wrong SAN/CA, stalled
partial handshake and request, plaintext/invalid records, cancellation,
one-dispatch pipelining, wrong project/session/scope, revocation and
replay tested via actual local sockets. Fixed reproduced revoked-session
dispatch vulnerability: exact issuing grant revalidated atomically at
the irreversible adapter-invocation boundary after durable checks.
Synthetic adapter tests only; no real provider requests, costs, usage or
credentials. Optional Android typed catalog controller proved host local
TLS and stale result rejection; regular APKs remain unprovisioned and
exclude the optional client/host modules. No live service or phone test.

Signed ARM64 preview package `dev.agentrescue.mobile.qa33`, versionCode
33/versionName 0.1.33:
- Default: 6,107,733 bytes, SHA256
  `97c3978a74a01af9ab026df9840b8bd698acff9e84a78e36346ef0c35821747c`.
- Auth-read (Git only): 6,210,133 bytes, SHA256
  `dee6395be804a69fe8bbd14009227bcd0bc71f69660c64406c12df9d3e6e1206`.
- Signing certificate SHA256
  `2017ba97f679e70a384f4f804d2dc3453f01c89e8523624f117468d146d0530a`.
- v2/v3, ZIP/ELF 16 KiB alignment, CRC, actual bytes and non-debug launcher
  verified. New package preserves prior QA versions.

## QA34 — three six-specialist waves (18 assignments)

QA33 public main `2c18d8b` fetched and matched; baseline 716 all-feature
tests. Integrated QA34 progression:

| Wave | All-feature Rust passing | Default host workspace passing |
| --- | ---: | ---: |
| 1 | 735 | 519 |
| 2 | 754 | 519 |
| 3 | 768 | 673 |

Zero failures. One optional OpenSSL smoke is ignored in the ordinary suites;
explicitly executed separately on fresh disposable CA/leaf/PKCS8 material:
**1/1 passed**. Default host workspace test count rises after the deliberately
non-Android-only operator fixture dev dependency; actual Android normal/build
feature graphs exclude host/server authority. Strict host all-target Clippy
both configurations, formatting and diff passed. Strict ARM64 Clippy for
default, Git-auth and combined optional pairing/Git-auth, native link and
exact rebuilt stripped bytes verified for both shipped previews. Optional
pairing client linked ARM64 but is not in either preview.

Android API35 Java policy: 1,073 JVM cases; 319 layout cases include exact
secure/transient relay review screens, 142 opt-in credential and 102 checkout
repeats, auth build24, checkout source30, provider build75/source73,
payload420, relay source138. Initial W1 integrated source gate refused
a mismatched enrollment journal cfg; repaired exact dual-feature desktop
gate, not weakened. APK actual DEX/native and all-member marker/key/fixture
checks, JNI inventories and locked target-tree checks pass.

Actual loopback TLS demo: two pairing responses, one mock catalog response,
two rejected replay/revoked requests, six local enrollment observations,
temporary fixture removed. Eight-way competing redemption yields one
session; unknown/rate-limited requests write no durable enrollment history.
Wrong CA, wrong project, expiry during journal and session lock waits,
credential-shaped labels, raw code/bearer echoes, aborted response,
operator cancellation and stale Android callbacks tested. Reproduced and
fixed contended relay attempt lock (baseline 2-second timeout, bounded
500ms poll; 25/25 targeted journal tests pass), alongside enrollment
lock bound. Filesystem I/O itself remains an OS/trusted-root limitation.
Actual host controller paired against actual local operator TLS server;
catalog separate consent and local discard distinct from operator revoke.
Fresh certificate positive smoke and exact operator lifecycle runner
completed. No deployed service, provider API request, paid request,
real account credentials or physical phone installation.

Signed non-debug ARM64 package `dev.agentrescue.mobile.qa34`, versionCode
34/versionName 0.1.34:
- Default: 6,107,733 bytes, SHA256
  `047024710571e0bb76eed2257d9dc04feefd6e1f5f9a17a04970d85fa3d55249`.
- Auth-read (Git only): 6,210,133 bytes, SHA256
  `b362a8a09becb9a2d89a2078bd39e9f75be07e79ff8f734233b4bef04c9cffc6`.
- Signing certificate SHA256
  `e1f76177e61afc5f25fc8fd006f795a337442a6c0f4fb6a725fd8ee7e4a5fe18`.
- APK v2/v3, CRC, ELF/ZIP 16KiB, exact payload, package/launcher and
  non-debug badging verified. New package preserves prior QA versions.

## QA35 — two six-specialist waves (12 assignments)

QA34 public main `ea894cc` fetched and matched. Integrated test counts:

| Wave | All-feature Rust passes | Default host workspace passes |
| --- | ---: | ---: |
| Baseline | 768 | 673 previously verified |
| 1 | 782 | 686 |
| 2 | 791 | 693 |

Zero failures in both final suites. One optional host OpenSSL fresh
certificate smoke was explicitly executed separately: 1/1 passed. The
host default suite includes a non-Android-only operator dev test dependency,
not installed backend authority. Strict host all-target Clippy both
configurations, formatting/diff, and strict ARM64 Clippy all three
packaged configurations passed. The final rebuilt and stripped native
libraries exactly match all three packaged native payloads.

Android API35 Java policies: **1,278 JVM cases** across 12 harnesses,
including 406 layout and 118 enrollment cases; authenticated-Git
credential/checkout 142+102 repeated in its variant, pairing enrollment
118 repeated in its variant. Auth build 24, checkout source 30, provider
host build 105, provider Android source 89, payload 592, relay source 161.
Actual all-member signed APK scans passed default/auth and pairing-only
respectively; final signed pairing APK was refused by the default
scanner as intended. Exact dedicated JNI exports, independent build
flags, locked target feature trees, DEX/native bytes and host/server,
provider credentials and known test fixture exclusions verified.

Real loopback TLS diagnostic: exported 970 bytes of public enrollment
metadata, one actual pairing response, one mock read-only catalog
response, eight rejected local staged reviews, spent-code replay denied,
server revocation audited, temporary fixture removed. Native controller
uses production staged import/fingerprint/code APIs in the host
OperatorTlsRelay fixture, not a test-only shortcut. Reproduced and fixed
same-screen stale identity, generic JNI premature text decoding,
missing secure screen titles, encoded CA hex credential echo, rejected
TLS close handling, and reviewed destination replacement. Physical
picker/IME/runtime, reachable production backend and actual provider
account or paid calls remain unverified. No real credentials or requests.

Signed non-debug ARM64 versionCode 35/versionName 0.1.35:
- Default (`dev.agentrescue.mobile.qa35`): 6,115,925 bytes,
  SHA256 `53e5b13f0f293bc1ce4d2106c7a9d5f1c98b3207c02f7de5e0bd5ba4876194a9`.
- Auth-read (same package, Git auth only): 6,214,229 bytes,
  SHA256 `6f415c80bc27e1b2a281a161ad949386322f5562a7e8122415eebf0d221f3ae8`.
- Pairing-only (`dev.agentrescue.mobile.qa35pair`): 6,308,437 bytes,
  SHA256 `373809f15712b0210e525b149b285d402427da60aa94c57cb721e9118e8d351e`.
- Signing certificate SHA256
  `d6b5592017536aa766446dbf78c1d8b7e7a5ad785b17057b28176c5d905a6ef3`.
- v2/v3 signing, CRC, ZIP/ELF 16KiB alignment, exact packaged payloads,
  package/launcher/non-debug badging verified. Distinct new packages
  preserve prior QA installations. Pairing and Git authentication opt-in
  cannot be combined in a packaged preview.

## QA36 — two six-specialist waves (12 assignments)

QA35 main c65ba5f fetched; exact integrated source tested. All-feature
workspace: **820 passed, zero failed, one optional ignored**. Default
host workspace: **720 passed, zero failed, one optional ignored** (host
dev-test feature edges, not Android backend authority). The optional
OpenSSL fresh DER smoke was run separately, **1/1 passed**. Both strict
host workspace all-target Clippy configurations and fmt/diff checks passed.

Android API35 Java policy suite: **1,278 JVM cases** across 12 harnesses;
authenticated-Git credential/checkout 142+102 and pairing enrollment 118
repeated for their respective opt-in variants. Auth build 24, checkout
source 30, provider host build 120, provider Android source 89, payload
739, relay source 179. The additional app-label regression was initially
red (manifest showed QA35), fixed and verified on final QA36 artifacts.

Independent real local diagnostic: 970 exported public metadata bytes,
one actual local TLS pairing response, one mock catalog response, eight
native denials, spent code replay denied, local revocation audited,
temporary fixture removed. Final actual CLI review and offline export
also succeeded under a Linux seccomp filter which terminates socket,
socketpair, bind, connect, listen, accept and accept4 calls. Output:
five public enrollment fields only, mode 0600; endpoint digest cannot
substitute for scope approval; repeat export denied without byte changes.
Private network policy denies public/wildcard/link-local/IPv6 and
unexpected peers, and real local socket admission rejects the wrong peer
before TLS. No actual private IPv4 listener test: isolated network
namespace creation worked but interface configuration was refused.
No private endpoint, service or phone pairing claimed.

Public certificate-only preflight verifies leaf chain/SAN/current validity
and revalidates on exact consuming approval; a supplied root CA is a
standard WebPKI trust anchor, not independently expiry-checked. Operator
must check/rotate it independently. Equivalent re-encoded public fixture
key regression reproduced and denied by canonical SPKI; private DER
remains guarded over rejection paths until ownership transfer. Native
pairing stage requires exact numeric matching loopback/private IPv4 and
shows verified current project ID before metadata import; generic core
client remains reusable. Default and auth APKs have no pairing route.
No live provider, real credential, billing, real agent execution, or
external deployment. Physical Android/real private network remains open.

Signed non-debug ARM64 versionCode 36/versionName 0.1.36:
- Default (dev.agentrescue.mobile.qa36): 6,115,933 bytes, SHA256
  5ec7043d6dced6fbc48fbd6c9f81db8daa81e82bed2ceba7e69f0fdd73ac437c.
- Auth-read (same package, Git auth only): 6,214,237 bytes, SHA256
  3f738ee73798a0b9883f58a9ca58810f980bcfd3e8a9fabbbd0aa033e143d0e0.
- Pairing-only (dev.agentrescue.mobile.qa36pair): 6,312,541 bytes,
  SHA256 a4beb267b35723cebd2a016e3eb48f50827fd44ac8b08f99546bfdaffd844f63.
- Signing certificate SHA256
  8b9cc3db78bdc5eb6b173c2dfa06a1a76a3418a817e082ff603e659f7a8ab40a.
- Strict ARM64 Clippy all variants, exact signed native/DEX bytes,
  all-member payload checks including public test-cert signatures,
  v2/v3 signing, ZIP/ELF 16KiB alignment, CRC, correct QA36 label,
  package/launcher and non-debug badging verified. Pairing APK denied
  by default payload policy. Repackaged label fix preserved exact
  native and DEX bytes of each previously verified build.

## QA37 — local five-agent collaboration

QA36 published main 0d6f8a07a04b0d97c8dc8e06c35646c8eae4664b cloned and
verified. Six specialists, one focused implementation wave with build and
security follow-up. Final source (including the private-key armor guard
regression) tested:

- All-feature workspace: **853 passed, 0 failed, 1 optional ignored**.
- Default host workspace: **753 passed, 0 failed, 1 optional ignored**.
- Fresh host synthetic certificate smoke invoked separately by full test name:
  **1/1 passed**.
- Strict workspace all-target Clippy (default and all-feature), fmt and
  diff checks passed. A redundant conjunction in a test was corrected and
  both entire suites rerun.
- New coverage: 7 core collaboration tests, 16 independent adversarial tests,
  4 CLI integration tests and 6 native controller/widget tests. Case coverage
  includes atomic registration, independent histories, actual DB reopen,
  revision CAS, stale same-scope compose replay, bounds, credential/bidi
  input denial, corrupted checksummed data, legacy snapshots, historical
  recovery and context approval, public Markdown egress and scoped UI.
- Actual CLI scripted rehearsal under seccomp network-syscall termination:
  5 simulated roles, 5 completed simulated tasks, 10 isolated chat entries,
  6 shared task messages, Developer-to-Reviewer handoff, independently reopened
  checkpoint/receipt and resulting dashboard. A duplicate project ID failed
  with CAS conflict, leaving existing work intact. The filter itself was
  verified with a real denied socket syscall.
- API35 Java policy suite: **1,378 cases** across 12 harnesses; Git-auth
  credential/checkout 142+102 and pairing 118 repeated in opt-in modes.
  Layout privacy and exact-field test initially failed, then green; byte-cap
  UTF-8 and lifecycle detach safeguards tested. Auth build 24, checkout source
  30, provider host 120, provider Android source 89, payload 739, relay 179.
- Initial Android APK payload guard failed closed when a text-only accidental
  credential detector contained full host private-key header literals. Replaced
  literal list with broader private-key armor shape denial, without parsing or
  importing keys or weakening scanner. Reproduced new DSA/PGP guard test red,
  then green alongside original formats; full suites rerun on final source.
- QA37 manifest version/label regression red then green. Separate preview
  package preserves QA36 data; unique preview key is not a production identity.

No phone, actual AI inference, paid call, real provider key, external work,
actual provider-to-provider chat, public deployment, or live GitSync claimed.

Signed non-debug ARM64 versionCode 37/versionName 0.1.37:
- Default (dev.agentrescue.mobile.qa37): 6,206,045 bytes, SHA256
  963565cc2fd1fdde028bbb59d4103d30ba3c7b48a17c2a0af1724730df4c4363.
- Auth-read (same package, authenticated Git only): 6,308,445 bytes, SHA256
  af04aed57f8c0286b4f7aa5a411ae9a8b34f893a3f323f655044039982439e1b.
- Pairing-only (dev.agentrescue.mobile.qa37pair): 6,402,653 bytes, SHA256
  dd54634312ff77dcbc7f23e905f671f9385bced5ce4bc74d02c152d42b694af0.
- Signing certificate SHA256
  d3d59d23ab4bb9e9ceca1ba349d1f70093f87b2c20aa647b25a45a77fb6e674e.
- Strict ARM64 Clippy all three variants; signed APK known-marker/key-shape
  scan, exact native/DEX packaging, v2/v3 signatures, CRC, ZIP/16 KiB ELF
  alignment, launcher, version and label verified. Source manifest (247
  Cargo/crate/Android files) before and after all three builds matches
  SHA256 e0ea429b483ee67e14c7919f977f8137323545c0374826db2df34778ab9bff30.

## QA38 — Read-only external bridge evidence and local reviewed handoff

Cloned exact QA37 published main 1830df77520789a16709b28762ce5c3ba442845a,
tree 6fb70290dbe6660916264c3411691c2a74474c26. Six specialist implementation
and verification wave. Final source:
- **894 all-feature Rust tests passed**, 0 failed, one optional ignored.
- **787 default host Rust tests passed**, 0 failed, one optional ignored.
- Fresh certificate smoke separately selected and executed: **1/1 passed**.
- Strict host workspace default/all-feature Clippy, fmt and diff checks passed.
- New tests: 7 bridge core, 6 reviewed local claim/handoff, 14 independent
  adversarial, 7 bounded host GET tests (mock transport), 3 CLI, 4 native
  controller tests. Reproduced raw bidi, oversized source ID and inconsistent
  READY digest acceptance failures, then fixed. Real concurrent SQLite writes,
  duplicate no-op/conflict, stale/replayed claim rejection, historical
  checkpoint preservation, QA37 legacy checksum compatibility, invalid
  rehashed snapshots, and no private body/public export leakage verified.
- Native Android default controller library 82/82, with explicit revision-bound
  review, project switch/cancel/rotation/resume invalidation and field size
  guard. Java exact screen/input/layout guard reproduced red then green;
  API35 **1,447 policy cases** across 12 harnesses, credential/checkout
  142+102 and pairing 118 repeated; auth build 24, checkout bridge 30,
  provider host graph 122, provider Android 89, payload 759, relay 179.
- Agent Rescue's bridge host feature newly fails Android graph policy and
  its host credential marker is denied by the actual APK payload scanner.
- Independently fetched two exact extant owner-repo bridge comments via
  authorized GitHub connector. Transformed their exact source data with
  compiled offline CLI under a seccomp filter verified to deny sockets.
  Both outputs contained only the eight permitted metadata fields, no raw
  body. No extracted records or private comment contents committed to Git.
  No host real REST request made; connector access and host mock tests are
  intentionally distinct evidence.

No real agent identity, current presence, background polling, model inference,
actual provider or host credential, paid request, external task execution,
deployed service, actual phone installation or live queue ownership claimed.

Signed non-debug ARM64 versionCode 38/versionName 0.1.38:
- Default (dev.agentrescue.mobile.qa38): 6,242,907 bytes, SHA256
  33bfd86fb8e73334d9f4e43f85459b3cd6ee2418bc9270ac9ffd397e9b1cfb45.
- Auth-read (same package, Git auth only): 6,349,403 bytes, SHA256
  28389e4a25f1c6521a3b829762da7eb4a239144d10001548c08f69c20b291ca0.
- Pairing-only (dev.agentrescue.mobile.qa38pair): 6,439,515 bytes, SHA256
  3ebc884660f86a25c8ddaaaee870ca0baaed331eb88a4840471a8e66fac89a92.
- Signing certificate SHA256
  3fa78484f2147d362fe3ef67d2a19a8709a2fcf0eb2ae3bb4d3e606b85c4f7d4.
- Strict ARM64 Clippy, exact JNI and feature boundary, signed all-member
  payload checks, v2/v3 signatures, ZIP integrity and 16 KiB ELF alignment,
  non-debug QA38 label and package verified for all three. Pairing requires
  explicit scan policy and is denied by default.
- The 257-file Cargo/crate/Android source manifest before and after the
  builds matches SHA256 f96a1cc67eeee03ec9bdceb34a60b78ff4ac9409daf8103aacf3a2087d4b00c4.

- Forced Android build with `bridge-github-host` rejected by the intended
  compile-time host-only error, not a toolchain failure.
