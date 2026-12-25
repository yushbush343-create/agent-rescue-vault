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
