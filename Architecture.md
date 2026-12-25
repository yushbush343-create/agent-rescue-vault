# Architecture
- Rust first-party code only; native Android GUI: egui, winit, wgpu, android-activity.
- Tokio, Reqwest, Axum, Zenoh, rmcp, redb, gitoxide, notify, Russh, IronRDP, chromiumoxide/fantoccini, Bollard, XCap on supported hosts, Rig, Candle/mistral.rs, Serde, BLAKE3, tracing.
- External browser/OS/container dependencies may use other languages. Validate Android compatibility before committing to libraries.
- Portrait/landscape, low RAM/bandwidth, battery saving, notifications, dark/light themes, background synchronization within OS limits.
- [[Computing and Vision]] [[Roadmap]]

## Implementation checkpoint
The owner chose to keep source in `app/` in this repository. Application data, toolchains,
build artifacts and credentials must remain outside the public vault. Rust workspace:
rescue-core, rescue-cli, rescue-android. NativeActivity software-rendered bootstrap;
eframe/winit/GLES is the research recommendation for the richer UI. SQLite and
actual production UI compatibility remain to be validated. More: `app/docs/ARCHITECTURE.md`.

## Native Android foundation (QA6)
Use Android standard widgets through a thin Java lifecycle/widget/callback adapter
and Rust JNI 0.22.5 for the launcher. All project/agent/task state, navigation,
presentation decisions, storage and validation are Rust. This avoids adopting a
heavy graphics stack just to support native keyboard and accessibility semantics.
The older NativeActivity is unexported, retained for regression coverage. Actual
TalkBack, IME and phone performance are still pending. The app-private theme
preference and bounded catalog never publish personal data to the vault.
