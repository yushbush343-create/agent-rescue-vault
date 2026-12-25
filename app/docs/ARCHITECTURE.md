# Architecture decision: Phase 1 bootstrap
- rescue-core: portable Rust domain logic and file persistence; UI has no provider authority.
- rescue-cli: offline smoke/test runner.
- rescue-android: NativeActivity, app-private state, event-driven CPU window rendering.
- Next: migrate full interactive screens to eframe 0.38.1/winit/GLES after profiling.
  Eframe supports NativeActivity and MIT/Apache-2.0; Slint introduces UI DSL and licensing
  choices, Dioxus mobile uses WebView. Sources: https://docs.rs/crate/eframe/0.38.1 ;
  https://docs.slint.dev/latest/docs/slint/guide/platforms/mobile/android/ ;
  https://dioxuslabs.com/learn/0.7/guides/platforms/mobile/ .
- SQLite migration and Android real-device testing remain Phase 1 gates.
- No agents run commands automatically. No auth or quota circumvention. No secrets in vault.
