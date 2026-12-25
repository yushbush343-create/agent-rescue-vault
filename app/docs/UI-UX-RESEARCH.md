# Agent Rescue UI/UX overhaul — research and audit
Owner brief: [[UI-UX Design Overhaul Master Prompt]], commit 2e78c01. Evidence baseline is the owner's actual QA10 phone screenshot, not a generated concept. Six independent specialist assignments covered references, creative direction, workflow architecture, native components, motion and QA. No screenshots of the owner's notification overlay or private phone data are published.

## Baseline audit
The screenshot is 899×2048. The New Task button occupies y519–606; workload and four KPI panels occupy y618–1368. The same empty state is expressed eleven times as zeros, with no meaningful next-step guidance outside New Task. Recent activity and environment are pushed below the initial focal area. Repeated cards and borders flatten hierarchy; the heading, brand header, workspace caption, mission label and oversized button compete. Accent color is not a substitute for identity. The avatar overlay is of unknown origin and is not attributed to Agent Rescue. Text is generally legible, and nav uses labeled icons; retain those strengths, native IME, insets and platform accessibility.

Baseline heuristic scores (visible screenshot only, subjective): originality 36; visual identity 42; typography 66; composition 44; hierarchy 43; density 38; color 69; mobile usability 56; navigation 69; empty state 24; craftsmanship 47. Interaction, motion, screen-reader behavior, cross-screen consistency, performance and completeness not verifiable from the still. No invented metrics. Owner physically opened QA10 and created a workspace; full workflow not tested.

## Screen reference inventory
Research is source-linked documentation and image descriptions; direct pixels of the external reference screenshots were not available in the search results. Do not count these as independently visually inspected screens. Each entry represents a separate shipped screen/function, not a generic marketing aesthetic. Historical references are labeled.

| Screen | Source | Adopted principle |
|---|---|---|
| Linear My Issues | [My Issues](https://linear.app/docs/my-issues) | Attention order before normal work |
| Linear project overview | [Project update](https://linear.app/changelog/2024-05-02-the-next-generation-of-linear-projects) | Project context and checkpoint alongside work |
| Linear milestones | [Project update](https://linear.app/changelog/2024-05-02-the-next-generation-of-linear-projects) | Related progress, not duplicate totals |
| Linear triage | [Triage](https://linear.app/docs/triage) | Decision queue with explicit actions |
| Raycast iOS recents grid | [Keyboard](https://manual.raycast.com/ios/keyboard) | Recent local commands |
| Raycast iOS search | [Keyboard](https://manual.raycast.com/ios/keyboard) | Search scoped to actual available content |
| Things task detail | [Things features](https://culturedcode.com/things/features/) | Compact row expands into focused details |
| Things headings/checklists | [Headings](https://culturedcode.com/things/support/articles/4001304/) | Group by workflow not decorative panels |
| Todoist Android Upcoming | [Upcoming](https://www.todoist.com/help/todoist/get-started/plan-your-week-with-the-upcoming-view-OKOg1mR8) | Group real records chronologically |
| Todoist Today | [Today](https://www.todoist.com/help/todoist/get-started/plan-your-day-with-the-today-view-UVUXaiSs) | Priority first |
| Superhuman inbox | [Mobile navigation](https://help.superhuman.com/hc/en-us/articles/46005719737357-Mobile-Navigation) | Compact queue and contextual filters |
| Craft calendar/event note | [Calendar](https://support.craft.do/en/plan-and-do/calendar) | Related notes, tasks and evidence together |
| Notion workspace | [Mobile workspaces](https://www.notion.com/help/workspaces-on-mobile) | Stable scoped navigation |
| Notion home | [Home release](https://www.notion.com/releases/2026-05-04) | Prioritize frequent routes |
| Obsidian native mobile | [Mobile release](https://obsidian.md/ko/changelog/2026-12-22-mobile-v1.16.2/) | Retain scroll and contextual tools |
| Obsidian local graph | [Graph](https://obsidian.md/help/plugins/graph) | Local relationships, not ornamental graph |
| Arc mobile tab switcher (historical; sunset) | [Arc Search](https://resources.arc.net/hc/en-us/articles/25482329571479-Arc-for-iOS-Android-Arc-Search) | Workspace switcher, not duplicated nav |
| GitHub Mobile checks list | [GitHub Actions](https://github.blog/news-insights/product-news/bringing-github-actions-to-github-mobile/) | Status → run → logs |
| GitHub Mobile deployment review | [Deployment review](https://github.blog/changelog/2021-04-01-reviewing-deployments-on-github-mobile/) | Confirm real action with context |
| GitHub Mobile notification settings | [Notification settings](https://github.blog/changelog/2021-04-01-new-push-notification-types-schedules-on-github-mobile/) | User-controlled alerts |
| Warp agent panel | [Agent management](https://docs.warp.dev/platform/managing-cloud-agents/) | Active/blocked run linked to context |
| Warp session threads | [Interacting with agents](https://docs.warp.dev/agents/local-agents/interacting-with-agents/) | Resume prior work |
| Vercel deployment detail | [Dashboard redesign](https://vercel.com/blog/dashboard-redesign) | Build/log evidence near outcome |
| Claude Projects and Artifacts | [Projects](https://www.anthropic.com/news/projects) | Shared context grouped by project |
| Figma mobile browse/comment/mirror | [Mobile app](https://help.figma.com/hc/en-us/articles/1500007537281-Guide-to-the-Figma-mobile-app) | Context-specific actions and preview |
| Perplexity Projects | [Projects](https://www.perplexity.ai/help-center/en/articles/10352961-what-are-projects) | Scoped sources and trust |
| ChatGPT mobile Home/More | [Mobile experience](https://help.openai.com/en/articles/20001723-using-the-new-experience-in-the-chatgpt-mobile-app) | Pin frequent destinations |
| Nothing OS widget | [Nothing Ear widget](https://support.nothing.tech/hc/en-us/articles/32978814774673-How-do-I-add-the-Nothing-Ear-widget-to-my-home-screen) | Recognizable and functional compact modules; documentation only |

## Principles / resources
- Installed Impeccable (Operate: precision, purposeful first viewport, redesign replaces visual identity), Design Taste (avoid AI default templates; web marketing rules not a native UI framework), Awesome DESIGN.md (bundled static studies, not official live design), Awesome Claude Design (coherent source-backed design language), UI/UX Pro Max (mobile touch, contrast, hierarchy, reduced motion), Figma design generation guidelines (semantic components), gstack design review/motion (evidence-first audit and interaction purpose).
- [Material adaptive Views](https://developer.android.com/develop/ui/views/layout/responsive-adaptive-design-with-views), [navigation](https://m3.material.io/components/navigation-bar/guidelines), [motion](https://m3.material.io/styles/motion/overview/how-it-works) and [Android accessibility](https://developer.android.com/guide/topics/ui/accessibility/views/apps-views) inform 48dp targets, destination labels, flexible native layouts and motion gating.
- [Android rendering performance](https://developer.android.com/topic/performance/issues/render), [ValueAnimator](https://developer.android.com/reference/android/animation/ValueAnimator), [ViewPropertyAnimator](https://developer.android.com/reference/android/view/ViewPropertyAnimator): no constant animation, cancel stale effects, measure native frame times.
- Refactoring UI, Laws of UX, Nielsen Norman Group, Apple HIG and commercial reference libraries remain research follow-up; access to paywalled galleries and raw reference screenshots is not assumed. No claim that every listed skill/reference has been fully visually verified.

## Three concepts and decision
A **Continuity Console**: workspace identity and a stitched vertical rail showing setup milestones or actual recovery history; recovery prioritized, focused native action, muted forest with chartreuse on dark and deep green on light; original mark represents reconnecting work. Strength: product identity and empty-state usefulness. Risk: rail must represent actual events or explicitly instructional steps.
B **Field Notebook**: light paper, ruled editorial register, title/notes and revision, numbered worksheet. Strength: clear dense lists. Risk: urgency can become understated.
C **Relay Network**: pale blue relationship diagram linking real agent/task/checkpoint, distinct empty setup diagram. Strength: spatial understanding. Risk: sparse records and graph accessibility burden. No live network until implemented.

Choose A, because recovery continuity is the product's actual purpose and it works while no real providers are connected. No default stat cards. The design comps are illustrative, not Android runtime evidence. Keep route/command semantics Rust-owned and platform native inputs. No work outside existing Phase 1 functionality.

## Acceptance
Phone screenshots at 320/360/412dp and landscape, light/dark/system, 100/130/200% font scale, system bars and IME. Empty workspace, no project, one pending without agent, mixed running/interrupted/finished, long multilingual labels and error paths. Real actions reachable, no overlap or clipping, >=48dp, >=4.5:1 text contrast, >=3:1 essential non-text, no fake charts, interrupted task reachable in <=2 taps, focus/scroll retained. Motion: 150–180ms eased screen transitions, 100–140ms local confirmed change, 180–220ms completion/handoff feedback, no idle loops or delay; respect disabled animators and TalkBack. Target 60fps, measure 20 real transitions via gfxinfo/Perfetto where available (95% within 16.7ms, no frozen >700ms). Proposed targets are not measurements.

## Future-ready patterns (design only)
Agent detail / provider / environment / collaboration: structured identity, status plus evidence source, actual last observed time, contextual actions; never imply a connection without verified provider evidence. Dedicated recovery queue: interrupted rows filtered from actual tasks, then verified receipt history. Workflow graph: local dependency view with accessible list equivalent. Memory/search: searchable indexed records only, filtered by actual sources. Notifications: real local/remote events and system permission, user-configurable. Modal sheets/context actions: native focus, explicit cancel, non-destructive confirmation and 48dp target. Loading/offline/success/errors: state-specific content, no pretend progress. These features/screens are not implemented by the current Phase 1 shell.

### Follow-up visual reference verification
The research agent used a cloud browser and directly inspected six sufficiently visible shipped compositions: Linear My Issues dark list, Linear project Overview, Things Today (iPhone), Things Prepare Presentation (desktop), Things Upcoming (desktop), and Things grouped iPhone project list. Linear Milestones, Things task detail and Raycast keyboard hero were partial only; other source images failed to load or were clipped. Therefore 28 screen/function references are documented but only 6 directly visually checked; minimum 20 direct screens is still open. No paid subscriptions or login attempted.
- [Refactoring UI public overview](https://refactoringui.com/): hierarchy separate from markup; paid book not accessed.
- [Laws of UX](https://lawsofux.com/laws/) and [Fitts's Law](https://lawsofux.com/fittss-law/): grouping, choice complexity, usable targets.
- [NN/g ten usability heuristics](https://www.nngroup.com/articles/ten-usability-heuristics/): visible status, recognition over recall, error prevention and recovery.
- [Apple HIG tab bars](https://developer.apple.com/design/human-interface-guidelines/tab-bars) and [layout](https://developer.apple.com/design/human-interface-guidelines/layout): stable destinations and progressive disclosure. Android native guidance takes priority.
- [Mobbin Todoist home](https://mobbin.com/explore/screens/3fa2cbae-e45e-4165-9f2e-5940d3848ab5), [Mobbin Notion home](https://mobbin.com/explore/screens/66b134a1-409f-46e4-9d7c-f21d178142c7): public metadata, not screenshot pixels. Other design galleries remain follow-up.

### QA11 host presentation review
13 fixture screens were exported from real Rust controller state, rendered using a separate HTML preview shell, and visually inspected. This prompted copy refinements, more specific form actions, a single primary recovery action, and evidence labels. Browser preview is not pixel-equivalent to Android native widgets; native screenshot and measured motion remain open. Explicitly do not assign redesign's 90/100 target as achieved.

### QA12: 20 direct reference compositions verified
The research specialist visually inspected 14 additional publisher-supplied App Store mobile screenshots with discernible layouts; combined with six QA11 compositions, 20 distinct reference compositions are verified. No logos, clipped thumbnails or duplicate light/dark variants counted. These are publisher illustrations of shipped interfaces, not live installed-app testing:
- [Linear Mobile](https://apps.apple.com/us/app/linear-mobile/id1645587184), 4: project list with inline status; priority inbox; agent chat with project context and keyboard; issue composer with metadata and IME toolbar.
- [Obsidian](https://apps.apple.com/us/app/obsidian-connected-notes/id1557175442), 3: note reader, nested project checklist, separate note editing state/format toolbar.
- [Todoist](https://apps.apple.com/us/app/todoist-to-do-list-calendar/id572688855), 2: voice-capture interpreted task list with real metadata, calendar and task-detail bottom sheet.
- [Raycast](https://apps.apple.com/us/app/raycast-keyboard-ai-and-more/id6503428327), 2: command/recents search list, note editing with inline checklist and formatting strip.
- [Superhuman](https://apps.apple.com/us/app/superhuman-mail/id1120837655), 3: split inbox, auto-draft review, voice-writing compose/explicit confirmation.

QA12 implementation applies contextual primary actions, more readable state/owner metadata, native radio choices, adaptive row reflow, and a dedicated queue for all interrupted tasks. Visual feedback targets actual task state after a successful committed change, not workspace revision differences.
