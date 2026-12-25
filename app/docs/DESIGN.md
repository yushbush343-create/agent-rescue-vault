# Agent Rescue design system — QA8
A compact mobile work tool, not a landing page. Preserve native Android semantics,
Rust-owned view state and offline behavior.

- Dark: graphite `#101216` canvas, `#191D23` surfaces, `#303741` borders,
  `#EEF1F5` text, `#B0BAC6` secondary, `#91D5BE` mint accent.
- Light: `#F5F6F7` canvas, white surfaces, `#D9DFE4` border, `#1A222C` text,
  `#4F5B69` secondary, `#17664E` accent.
- Native sans-serif for text, monospaced numeric metrics. A single compact brand
  mark and a factual LOCAL label; page title separate from app identity.
- Native 50–56dp action/input targets, ripple/focus states, system text scale,
  persistent bottom tab navigation, scrollable content and system insets.
- Two-column dashboard metrics derived from actual local project records. Empty
  states explain the next action; no aesthetic-only graphs or fake signals.
- Project and task rows have a title and secondary metadata. Provider state and
  simulated operations are labeled. Buttons use accent only for actual primary
  actions; settings and pagination are visually secondary.
- No blur, gradients, animations, generic marketing copy or emoji icons.
- Native forms retain EditText, explicit labels and Rust validation. Keep an
  incomplete form's data private; reopen/retry only intentionally.

Implemented native widgets; visual fidelity, font scaling, TalkBack and Android
keyboard acceptance still require physical QA. Design guidance: UI/UX Pro Max
app-shell / minimally styled operations dashboard, adapted to mobile and the
existing accent identity.

## QA9 — Mission control direction
Research references before the redesign:
- [Linear Mobile redesign](https://linear.app/changelog/2025-10-16-mobile-app-redesign):
  quick access to core workflows and contextual create actions.
- [Material 3 navigation guidance](https://m3.material.io/components/navigation-bar/guidelines):
  labeled, stable mobile destinations and adaptive layouts.
- [Material 3 top app bars](https://m3.material.io/components/app-bars/guidelines):
  page-related actions, limited toolbar controls.
- [Android native Views accessibility](https://developer.android.com/guide/topics/ui/accessibility/views/apps-views):
  labeled native controls and 48dp touch targets.

The original design direction is a compact mission-control tool, not a copy of
those products: connected-node brand mark and launcher icon, original consistent
outline navigation icons, settings in the top toolbar, readable status pipeline,
semantic status palettes, restrained graphite/sage surfaces, and a journal-like
activity stream. Workload visualization uses only actual task-state counts
(including zero); no invented analytics. Interrupted tasks are prominently
surfaced with a real action to open the existing task detail. Text labels remain
beside status colors and navigation icons. The core offline workflow and native
keyboard are unchanged. Physical font scaling, contrast appearance, insets,
TalkBack and visual verification require a device run.
