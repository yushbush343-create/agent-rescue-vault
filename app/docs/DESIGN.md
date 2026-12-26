# Agent Rescue — Continuity Console
**Direction:** Operational mobile application, not an AI marketing dashboard. The signature is a stitched rail connecting real milestones and checkpoints. It gives the empty workspace a useful first-run route and the populated workspace a clear interruption priority. Research, audit and alternatives: [UI-UX-RESEARCH.md](UI-UX-RESEARCH.md) and [concepts](concepts/README.md). Earlier QA8–10 studies remain in Git history (f1428ed).

## Visual system
- Dark forest canvas #152725; surface #213934; ink #EDF6ED; supporting text #A4B9B1; lime #C6ED9C for primary action and active selection; deep forest on lime. Light theme uses paper-green with deep evergreen accent.
- Status colors belong only to actual semantic status and accompanying readable labels. No gradient, neon, gold or simulated live activity. Avoid repeated rectangles and bordered metrics. Keep a single accent treatment.
- Native Android system sans for readable multilingual text; 28–34sp primary heading, 18–22sp section, 14–16sp row/body, 11–13sp metadata. Monospace only for identifiers and activity sequence.
- 12–24dp adaptive gutters. 48dp minimum interactive targets; content-sized rows. 6–10dp radius on controls, thin separators for grouped lists. Scrollable navigation rail where width/height requires, bottom navigation otherwise.
- Native platform widgets supply focus, input, accessibility and touch feedback. Rust owns presentation and domain truth; Java renders the platform view. No framework rewrite.

## Direction contract
- **Thesis:** pick up interrupted work, never count empty work as visual content.
- **Own world:** forest/lime, stitched path, flat editorial task lists and readable states.
- **Story:** user can see local workspace status and the next real action.
- **First viewport:** app identity, workspace/revision, setup or interrupt headline, next action and continuity markers. Empty view does not render task totals or an invented chart.
- **Form:** concept A, in the three original browser-rendered concepts; seed none (manually researched).
- **Finish:** unreviewed and undocumented is unfinished; this build ends with finish review, verdict, DESIGN.md, and shipping raster provenance.

## Screen/state design
Projects: local catalog, create/refresh and actual revision, no cloud claims. Overview: setup path if needed, interrupted priority, current work and actual activity sequence, compact distribution only with tasks. Tasks: status, owner, progress as reported, existing native details actions. Agents: local simulation vs recorded provider evidence and assignment. Forms: native input/keyboard, contextual instructions, validated save/cancel. Detail: task title/state, ownership, dependency, reported progress, real actions and durable handoff evidence. Settings: local theme and privacy. No planned provider, collaboration, environment or search controls masquerade as working.

## Motion
Destination change is quick and interruptible, with no content hidden pending animation. Same state rebind and passive resume should not imply progress. System-disabled animators and TalkBack touch exploration skip effect; no idle loops. 60 FPS is a physical-device acceptance target, not measured here.

## QA
See UI-UX-RESEARCH.md for the acceptance matrix. Browser concept and host presentation previews are explicitly not Android screenshots. Actual Android visual/performance verification is necessary.

## QA12 refinement
A dedicated Recovery queue (six records/page) shows exclusively on-record interrupted tasks; stable ID selection resolves against refreshed project state and fails closed if no longer interrupted. Returning after resuming a task preserves and clamps the page. No need to scan the unfiltered Tasks list. Overview shows at most two interrupted examples and a primary queue action. Established projects cease showing first-run onboarding after the first actual running event. Task title takes precedence over generic detail heading; task state/progress, owner and history are actual local record evidence. Native radio selections expose checked state, not text-only "selected" labels; large-font metadata reflows. Effects cancel on pause or rebuild; confirmed same-route feedback is tagged by real committed command outcome and targets the task state row, with no animation when passive or failed. Android frame timings still not measured.

## QA13 task workflow
Prerequisites has a bounded paginated checkbox list with stable task IDs and real lifecycle status. Save applies the full selection transactionally; Cancel does not modify saved work. The agent picker lists only idle, unassigned local simulators and assigns the explicitly selected record. The task detail distinguishes readiness, lifecycle state and user-reported progress, exposes named prerequisites and uses a native progress track only for an actual estimate. Start/resume is hidden if any prerequisite is incomplete. Assignment can be released while pending. These changes preserve the green Continuity Console, native accessibility widgets and local-only disclosure. Android screenshot and physical acceptance remain open.

## QA14
Handoff now opens a real recipient-selection screen, explains that the task stays interrupted, and uses the selected available simulated agent to save a durable receipt. Previously completed unassigned simulators are marked available and can be explicitly reused. The journal now includes assignment, release and handoff event types, distinct from verified execution.

## QA15 — context continuity
A two-step native recovery form uses the existing stitch rail to guide summary and a specific next action. Multiline input and explicit save/cancel retain keyboard accessibility. The detail panel exposes saved revision and current/historical status. A revision-matching package is reused by an explicitly selected handoff; older context remains readable history and is never treated as current. Private text is not included in public metadata export. No fake execution state.

## QA16
Checkpoint History is a bounded read-only list with six revisions per page. Opening a revision validates its immutable snapshot and shows the saved private summary and next action, expressly current or historical. Returning to task never rolls it back. A separate explicit recovery action marks only the selected stopped simulation, not all workspace tasks. No real provider disconnect/stall detection is claimed.

## QA17 — Memory
Memory becomes the fifth workspace destination using the same original forest/lime
identity, flat local event ledger, searchable text, compact scope indicator, and
three-step review rail. Search results precede the Obsidian transfer action;
the actual reviewed Markdown is retained verbatim. Empty and no-match states
are distinct. Narrow or scaled layouts fall back to a 3+2 navigation grid.
Export accurately separates device-local activity, document creation and manual
GitSync. No imported note or sync status is implied.
Research: [Material 3 search](https://m3.material.io/components/search/guidelines),
[Android accessibility](https://developer.android.com/guide/topics/ui/accessibility/views/apps-views),
[Android document picker](https://developer.android.com/training/data-storage/shared/documents-files#create-file).
Four new host controller scenarios inspected at 320/360/430px plus large-text
approximation. Native accessibility, motion and physical screenshots remain open.

## QA18 — private notes
A dedicated reader separates local imported copies from the activity ledger
and public-facing metadata export. Status explicitly says available across local
projects and offline, not connected to a live vault. Search, compact count,
six-note pages, bounded raw text and a separate removal confirmation keep
navigation deliberate. Host screenshots of empty, populated, search, reader
and removal states inspected. Real native render and accessibility remain open.

## QA19 — relationships
A distinct source note header, outgoing recognized links and backlinks ledger
with local copy labels. Missing/ambiguous titles are not actionable. Link
selection revalidates the local destination and Back restores source context.
Raw note text remains inert; no decorative or invented network graph.
Host dark/light and large-text proxies inspected; native device acceptance pending.

## QA20 — note comparison
Explicit A/B copied-note selection with title and stable copy ID. Compact one-
column local comparison summary, counts of matching start/end and unmatched middle
lines, marker-like syntax warning, no fake merge decision or network status.
Source and comparison can be read separately. Dark/light controller-derived
host previews inspected, no Android native render acceptance claim.
