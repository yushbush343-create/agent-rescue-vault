# Architecture
- Rust first-party code only; native Android GUI: egui, winit, wgpu, android-activity.
- Tokio, Reqwest, Axum, Zenoh, rmcp, redb, gitoxide, notify, Russh, IronRDP, chromiumoxide/fantoccini, Bollard, XCap on supported hosts, Rig, Candle/mistral.rs, Serde, BLAKE3, tracing.
- External browser/OS/container dependencies may use other languages. Validate Android compatibility before committing to libraries.
- Portrait/landscape, low RAM/bandwidth, battery saving, notifications, dark/light themes, background synchronization within OS limits.
- [[Computing and Vision]] [[Roadmap]]
