# Roadmap

[Agent Rescue development plan and workflow diagrams](Agent%20Rescue%20Development%20Plan.md)

The master development prompt supersedes the early 20-phase grouping. The prior checklist is retained below for traceability, not a second completion counter.

- [ ] Phase 1 — Foundation (in progress)
- [ ] Phase 2 — Task management (in progress)
- [ ] Phase 3 — Rescue engine (in progress)
- [ ] Phase 4 — Obsidian memory (in progress)
- [ ] Phase 5 — Agent connectivity (in progress)
- [ ] Phase 6 — Collaboration (in progress)
- [ ] Phase 7 — MCP
- [ ] Phase 8 — Execution environments
- [ ] Phase 9 — Self-inspection
- [ ] Phase 10 — Production readiness

## Phase 1 checkpoint
- [x] Audit existing knowledge map
- [x] Reconcile architecture and source location (owner chose `app/` in this repo)
- [x] Select Rust-native bootstrap; compare future UI candidates
- [x] Rust workspace, offline state, validated task and agent models
- [x] Minimal native dashboard and navigation; ARM64 cross-build and signed debug APK
- [x] Host regression and security tests
- [x] SQLite database, transactional migration, revision-safe writes
- [x] Offline touch-driven task/agent simulation and recovery handoff workflow
- [x] Persist simulated handoff packages and source snapshots atomically
- [x] Desktop CLI reviewed metadata export (Phase 4 subset; no automatic Git sync)
- [x] Pending-task rename API and CLI with durable metadata history (Phase 2 subset)
- [x] Native limited touch title editor with revision-safe save/cancel
- [x] Discover and display latest durable simulated handoff receipt after reopen
- [x] Explicit local task progress and durable history, including simulated handoff (Phase 2 subset)
- [x] Native Android widget dashboard, Unicode task/project/agent forms and theme preferences (host controller, cross-build)
- [x] Bounded local project catalog, multi-project selection, truthful metrics and revision-safe editing
- [x] Regression repairs: project-limit concurrency, stale retry estimates, assigned CLI lifecycle guard
- [ ] Physical verification of keyboard, TalkBack, themes, rotation and app lifecycle
- [x] QA8 native command-center redesign, including truthful metrics and bottom navigation (host/build verified)
- [x] QA9 mission-control design, original vector icon family, workload and priority recovery UI (host/build verified)
- [x] QA10 adaptive layout policy, inset handling and accessible transitions (host/build verified)
- [x] QA11 first overhaul implementation: setup rail, recovery-first native presentation, host and build verified
- [x] QA12: 20 directly inspected reference compositions, dedicated stable-ID recovery queue and native UI refinement (host/build verified)
- [ ] UI/UX overhaul acceptance: actual native screenshots and motion/accessibility QA (see [[UI-UX Design Overhaul Master Prompt]])
- [ ] Physical Android workflow verification (QA6 launch succeeded, storage failed; QA7 corrective retest pending)

## Phase 2 checkpoint
- [x] Create and rename pending tasks, local SQLite persistence
- [x] Dependency editor with cycle validation, stale revision protection and readiness-gated start/resume (QA13)
- [x] Explicit simulated-agent picker and pending assignment release (QA13)
- [x] Locally reported progress, status transitions and existing task activity history
- [x] Assignment/release/handoff activity types and explicit simulated recipient workflow (QA14)
- [ ] Physical Android end-to-end task management and usability verification

## Phase 3 checkpoint
- [x] Durable selected simulated-agent handoff and receipt
- [x] Immutable recovery checkpoint with user-authored summary and next action, validated snapshot and explicit review (QA15)
- [x] Explicit selected stopped-local interruption recovery and paginated immutable checkpoint history (QA16)
- [ ] Real agent disconnect/stall evidence and distributed execution protection (requires provider integration)
- [ ] Physical Android recovery workflow verification

## Phase 4 checkpoint
- [x] Bounded read-only core Markdown indexing and wiki-link resolution; ranked title/path/body search and pagination (QA17 core API)
- [x] Native Memory workspace with searchable retained local activity and paginated results (QA17)
- [x] Identity-redacted exact Markdown preview, double revision validation, explicit user-selected Android document export, cancellation/failure handling (QA17 host/build verification)
- [ ] Physical Android document-picker export and Obsidian open/manual GitSync verification
- [x] Import user-selected Markdown copies, private durable local search, paginated reader and confirmed removal (QA18 host/build)
- [x] Resolve supported imported-note title links and unique backlinks, with missing/ambiguous states and bounded navigation (QA19)
- [x] User-labelled relative Markdown paths, path-qualified local wiki links, ambiguity and metadata search (QA22)
- [x] Explicit private note associations with current project, filtering/search and stale-safe removal (QA23)
- [x] Explicit provider-relative SAF selected folder/note path resolution and reviewed private copy provenance (QA25 host/Java/APK; provider runtime unverified)
- [x] Explicit project-scoped simulated agent context preview, database/library identity binding and metadata-only preparation history (QA25)
- [ ] Verify actual original vault identity, physical Android import/reopen and real authorized cross-agent delivery
- [x] Explicit read-only comparison of two local copies and possible conflict-marker lines (QA20, not Git index detection)
- [x] Read-only actual staged Git conflicts from explicitly selected index snapshots (QA21; SHA-1/SHA-256, v2–4)
- [x] Explicit anonymous public GitHub smart-HTTP reference discovery (QA24; desktop live test, native Android built)
- [x] Bounded Git upload-pack, REF/OFS delta verification, canonical object IDs, wanted tree validation and public GitHub live full/depth-one snapshot checks (QA25)
- [x] Explicit local three-way reconciliation planning and bounded CLI file observations, no automatic writes (QA25)
- [x] Explicit native public selected-tree inspection and metadata-only paging (QA25 host/ARM build checks)
- [x] Selected Git Markdown retrieval, exact reviewed private copy, durable origin-bound provenance and local snapshot/plain/provider distinctions (QA25 host/CLI live evidence, Android runtime pending)
- [x] Read-only verified snapshot path comparison, explicit three-copy native private reconciliation review and bounded CLI observations (QA26; no apply/merge)
- [x] Exact private-note review and explicit SAF document export with stale copy, size and cancellation guards (QA26 host/build; physical destination parity pending)
- [x] Bounded read-only local checkout/index observations and count-first CLI (QA27 host real Git; raw bytes are not Git clean status)
- [x] Explicit historical Git snapshot association with a project-linked verified private provider copy, and exact per-note plan review/metadata receipt (QA27 host controller; original vault attachment not proven)
- [x] Scoped exact existing-note replacement draft and deterministic Git object/pack generation; local temporary receive-pack rehearsal accepts exact update and rejects stale branch lease (QA27; no real remote writes)
- [x] Opt-in one-time credentialed Git refs and exact shallow-tree metadata UI, secure masked input and stale/cancel gate (QA28 host/mock/ARM64 build; no live authentication or account connection proof)
- [x] Scoped authenticated receive-pack transport and independent read-only ref reconciliation foundation; bounded durable write-ahead uncertainty journal with sealed outcomes (QA28 mock/isolated Git; no real remote mutation or native execute UI)
- [x] Isolated selected historical Markdown checkout subset, exact verified digest, no-clobber atomic publication, and explicit CLI rehearsal (QA28 real temporary Git host tests; not a full worktree, Android runtime pending)
- [x] Native offline single-note replacement review, Planned local attempt and explicit cancel; credentialed selected exact Markdown read/review (QA28 opt-in mock/host/ARM64, read approval discarded; no native push or authenticated private-copy persistence)
- [x] QA29 separate exact keep-private-copy consent, distinct historical authenticated v3 provenance, restricted private local reader and egress denial (mock/host/ARM64; device/account unverified)
- [x] QA29 count-only exact checkout readback, bounded descendant race checks, one-note native historical plan review (real Git host fixtures, no native publication)
- [x] QA30 explicit bounded multi-note historical selection/review, separate native isolated publication consent, descriptor-bound private worker and durable metadata-only history (real temporary Git host/controller tests; physical Android unverified)
- [ ] Native isolated checkout physical Android acceptance, full Git checkout, authenticated synchronization/commit/push, live local status and actual shared agent memory
- [ ] UI accessibility/large-text and lifecycle acceptance on Android

## Phase 5 checkpoint
- [x] Descriptive provider profile registry and named workspace provider agents (six kinds, offline only; no credentials or endpoints)
- [x] Provider readiness separates local profiles, legacy historical evidence and host-tested capability; no provider execution/assignment/handoff authority from registration
- [x] Host-only OpenAI model catalog adapter, explicit one-page read, fixed TLS scope, no live connectivity inference (mock tests)
- [x] Host-only one-shot text Requests adapter and exact file/digest/paid-consent CLI, bounded output and optional validated reported token counts (mock tests, no paid API call)
- [x] Optional sealed, metadata-only private host usage receipts and read-only historical count/usage CLI; no inferred prices, no automatic retry/fallback
- [x] Android host-provider exclusion, secure offline metadata registration and token-shape guards; both feature variants host/build verified
- [x] QA32 bounded versioned relay protocol, scoped expiring ephemeral sessions, exact server-side approval and sealed one-shot grants (local mock scope only)
- [x] QA32 private durable relay uncertainty/mock-completed history and actual authenticated IPv4 loopback mock transport with no live provider or public listener
- [x] QA32 native offline relay readiness/synthetic scope rehearsal, host/server implementation excluded from Android
- [x] QA33 actual synthetic authenticated HTTPS numeric-loopback mock relay, reviewed CA/SAN and bounded one-shot client, replay and revocation checks (host)
- [x] QA33 host provider bridge with separate exact cost acknowledgement, sealed adapter invocation, durable uncertainty and immediate issuing-session revalidation (synthetic adapter only, no live call)
- [x] QA33 optional typed Android catalog lifecycle and explicit review, pre-render credential guard and stale callback suppression (host synthetic TLS and ARM64 compile; default APK unprovisioned)
- [x] QA34 one-time scoped catalog enrollment, exact independent endpoint/project review, real local TLS pairing, server-side revoke/expiry/replay protection, private metadata journal (host software)
- [x] QA34 bounded consuming local operator lifecycle and explicit private code transfer, conservative TTL and busy-lock regressions (host fixture, no public listener)
- [x] QA34 optional Android typed pairing/catalog controller against actual local operator server and secure transient Java view policy (host/ARM64 compile; default APK unprovisioned)
- [x] QA35 explicit opt-in native Android public enrollment import, independently verified fingerprint, dedicated masked code byte-array JNI, exact review and separate catalog consent (host/software/ARM64 packaging; physical device pending)
- [x] QA35 operator private no-clobber metadata export and actual staged local TLS provisioning with lifecycle/replay/expiry/credential-echo and artifact gates (no user service deployed)
- [x] QA36 host-only exact private RFC1918 IPv4 deployment preflight, peer-restricted TLS transport and consuming operator approval before TLS-key access/bind, offline reviewed public invitation export, and native private IPv4 pairing gate (software only; no private-network deployment or phone verification)
- [ ] Choose and authorize the actual host/private network, trusted operator identity and private code-transfer channel; provision a non-fixture TLS identity, exact peer firewall and verify actual private-network mock pairing on the Tecno
- [ ] User-authorized server backend deployment and identity, secure server-side credentials, actual provider catalog/text request acceptance, real agent health/usage and scoped execution/handoff
- [ ] Physical Android profile/readiness/secure UI verification; authenticated relay session and explicit context-delivery authorization
- [ ] Authorized fallback policy respecting account restrictions and rate limits, never quota circumvention


## Phase 6 checkpoint
- [x] Explicit atomic five-role simulated team in an existing project (Leader, Researcher, Developer, Tester, Reviewer); no implied provider connectivity
- [x] Bounded durable per-agent histories and separate per-task shared advisory messages, exact revision-bound writes, old checkpoint compatibility, no automatic dispatch or public export
- [x] Actual local scripted rehearsal with five dependent simulated tasks, independent chats, shared messages, 50% interruption, durable checkpoint and Developer-to-Reviewer handoff, reopen and exact receipt checks (QA37 software)
- [x] Native Android local team, chat and shared task-channel views, explicit disposable rehearsal, protected bounded input and stale/cancel/lifecycle policy (QA37 host controller tests; physical device pending)
- [x] QA38 read-only Termux bridge observation import, fixed source identifiers, exact readiness marker consistency, bounded metadata, no identity/status promotion or public-body egress
- [x] QA38 host-only one-shot reviewed GitHub comment read adapter and offline copied observation inspection; tests mock the HTTP response, not actual host credential acceptance
- [x] QA38 reviewed local simulated assignment completion and exact stopped checkpoint handoff with revision CAS, duplicate/stale-owner denial (software)
- [ ] Actual authenticated bridge transport on phone or separately authorized host, both agent participants independently reported and verified; live queue dispatch, execution and recovery only after authorization
- [ ] Physical Android acceptance, real provider-supported conversation execution, scoped task delivery and independent agent responses
- [ ] Actual private/group communication between connected agents, consented shared context delivery, parallel/swarm orchestration and execution environment leases

See [[Master Development Prompt]], [[Project Status]], [[Architecture]].

## Original roadmap (historical grouping)
Preliminary estimate: MVP 1–2 weeks; advanced platform 2–4+ months, subject to integrations and testing.

- [ ] Phase 1 — Rust architecture and Android foundation
- [ ] Phase 2 — Native Android interface
- [ ] Phase 3 — Project and Git management
- [ ] Phase 4 — Checkpoint and recovery engine
- [ ] Phase 5 — Agent communication
- [ ] Phase 6 — Shared tasks and collaboration
- [ ] Phase 7 — MCP server and client
- [ ] Phase 8 — AI provider integrations
- [ ] Phase 9 — Multi-account management
- [ ] Phase 10 — Local computing environment
- [ ] Phase 11 — Terminal and SSH
- [ ] Phase 12 — Browser automation
- [ ] Phase 13 — Remote desktop
- [ ] Phase 14 — Cloud computing
- [ ] Phase 15 — Agent Eyes and visual inspection
- [ ] Phase 16 — Parallel development and worktrees
- [ ] Phase 17 — Autonomous orchestration
- [ ] Phase 18 — Obsidian integration
- [ ] Phase 19 — Security and permissions
- [ ] Phase 20 — Android optimization and final QA

## Rules
TDD; full regression after milestones; commit/push and update roadmap; no false completion; preserve work; lightweight Android; modular components; security from phase one, not deferred until phase 19.
- [[Agent Rescue]]
