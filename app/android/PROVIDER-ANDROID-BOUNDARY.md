# Phase 5 Android provider boundary (QA31 wave 1)

Provider readiness and disconnected-agent registration are offline descriptive
metadata, not an account connection. Fixed provider labels identify intended
future adapters. The only new editable value is the nonsecret Agent display
name (128 UTF-8 bytes); no model/API key/password/token/URL input, provider
transport, inference, account switching, quota bypass or automatic network
operation is introduced. A generic single-line input may render on the
registration screen only for this exact field. Generic input is denied on
Provider readiness; multiline and numeric profile fields are denied.

Provider readiness, Register disconnected provider agent and Agents are
classified private, regardless of their content. The protected root excludes
saved state, assist/autofill hierarchy and content capture; entry suppresses
IME suggestions, learning and extraction. Java does not restore the
registration draft and clears it on lifecycle/navigation. OS pause and
configuration detach the transient registration hierarchy while maintaining
FLAG_SECURE; Rust's existing resume/configuration paths own draft discard and
return to readiness. The prospective whole-edit filter applies the exact
UTF-8 budget and conservative known credential-pattern rejection without
constructing immutable text copies; a second guard before ordinary native
action rejects known token-shaped values without passing them as generic
JNI Strings. This is not a comprehensive secret detector. Rust independently
validates the descriptive name. Agents (durable metadata) stays protected
without detaching.

The host-only `provider-openai-host` feature/module is not an Android
capability. Before either APK variant is built, the packaging script
resolves and checks the actual Android-target Cargo normal/build feature
graph with explicit `--no-default-features`. It fails on host adapter
activation. After compilation it checks the actual packaged native dynamic
JNI export inventory against the exact preexisting allowlist, and rejects
unknown JNI routes and host transport symbols. A source contract checks the
Android Cargo dependency/feature declarations and the host module's desktop
OS gate when present, plus Java's input/bridge boundaries. Synthetic shell
inventories exercise default and authenticated-Git variants. These are
software gates, not proof against a compromised OS or malicious keyboard.

OpenAI's official [API key safety guidance](https://help.openai.com/en/articles/5112595-best-practices-for-api-key-safety)
explicitly directs clients to route API calls through a backend rather than
embedding an API key in mobile or browser code. Therefore offline Android
registration has no OpenAI key entry or direct credentialed transport; any
future provider backend must be separately authorized, scoped and verified.
No real provider account or request is exercised by these checks.

Physical acceptance pending: verify normal/200% font, TalkBack, split-screen
pause/rotation, Recents/screenshot, assist/autofill and IME behavior of the
three protected screens. Enter only synthetic nonsecret display names and
synthetic token-shaped fixtures, never actual credentials; verify whole edit
rejection, no profile draft restoration, no key field and no automatic
network or account setup. Confirm both APK feature variants enforce the
same provider-host exclusion.
