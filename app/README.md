# Agent Rescue — Phase 1 foundation preview
Rust-only native Android command center. This checkpoint includes offline project/task persistence,
validated state transitions, agent registry (simulated only), task dependency graph, bounded activity
history, Markdown knowledge indexing and a minimal native Android dashboard.

## Build
```sh
cargo test --locked --workspace
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
```
Android: install Rust target aarch64-linux-android and Android NDK r27d/API 26.
Set CC_aarch64_linux_android and CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER to
aarch64-linux-android26-clang, CXX_aarch64_linux_android to the corresponding clang++,
and AR_aarch64_linux_android to llvm-ar. Then:
```sh
cargo build --locked -p rescue-android --target aarch64-linux-android
```
Package the native library under lib/arm64-v8a/librescue_android.so with the checked-in
android/AndroidManifest.xml using SDK 35 aapt2, zipalign and apksigner. The debug build
uses a debug key; do not reuse credentials or commit a key. No Java application code,
network permission, AI-provider connection, or background execution is present.

## Honest limits
The app is a bootstrap dashboard, not the whole MVP. Local state is a bounded versioned
JSON checkpoint in app-private storage (not yet a SQLite database); the CLI can exercise
task creation and transitions. The basic Android UI can create a local demo project and
navigate Dashboard, Tasks, About, but not yet edit arbitrary tasks or register agents.
No emulator or physical phone run has occurred. Native bitmap text is temporary and
not a claim of accessibility. The checksum detects corruption, not adversarial modification.
Caller must establish that execution is stopped before recovery/handoff; ownership is
local, not an external worker lease. Provider observations are not connected yet.
