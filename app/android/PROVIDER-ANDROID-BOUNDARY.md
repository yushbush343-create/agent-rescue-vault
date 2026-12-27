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

## QA31 wave 2: separate disconnected profiles; host text transport exclusion

Choose provider profile kind, Register disconnected provider profile and
Review provider profile removal are explicitly private secure screens.
The only editable profile value is the exact nonsecret Profile label
field, separate from Agent display name (which remains 128 UTF-8 bytes).
Profile labels allow up to 64 ASCII bytes of letters, digits, spaces,
hyphens and underscores. The whole-edit filter rejects known credential
prefixes and segments over 24 characters, including token shapes assembled
over multiple edits. It permits empty/intermediate edge spaces while typing;
Rust retains final nonempty, whitespace, alpha and exact profile validation.
A second provider-profile guard checks the complete value before any
ordinary JNI String is constructed. There is no secret, model, URL or
multiline input. The fixed provider picker and removal review have no input.
No registration draft is restored. On OS pause/configuration Java detaches
the transient profile picker/form/removal hierarchy with FLAG_SECURE held;
Rust returns to the durable readiness screen before redraw. Provider readiness
uses only the exact role-2 Profiles page X of Y heading and Previous/Next
profiles controls for page focus; inert text and action-like controls are
not paging anchors.

The host text/Responses implementation is a child of the existing
`provider_openai_host` module behind the same explicit desktop OS allowlist
and feature. It is not enabled by Android's authenticated-Git variant.
The source contract checks the child stays inside the gated module and
that Android Java/Rust sources contain no host module import, OpenAI key
environment, endpoint or host command route. Both APK variants still check
the actual Android target feature tree and exact JNI export inventory.

As an additional defense, packaging now checks the generated DEX and
stripped native library before signing for known host provider endpoint,
credential-environment and module markers (ASCII or UTF-16LE), and
recognizable OpenAI/Anthropic/OpenRouter/Gemini key shapes in ordinary
ASCII bytes. It reports only a generic category on failure, never the
matched bytes. This bounded static check uses synthetic fixtures only;
it cannot recognize arbitrary or obfuscated secrets and is not a
substitute for the host-only compile gate. No provider credential,
generation, backend deployment or live request is authorized by this
local profile management work.

Physical acceptance pending: profile picker/form/removal and readiness
page counters at 200% font/TalkBack, rotation/background and stale control
activation; try synthetic long-segment/credential-like and multibyte
pastes without any genuine token. Confirm only descriptive labels persist
and no network/provider account action starts. Verify the actual packaged
payload gate in both APK feature variants.

## QA31 wave 3: final registration and host receipt audit

The offline screen inventory and exact field names are unchanged. New
registrations use the same conservative token-shape rules for both
Agent display name (128 UTF-8 bytes, Unicode alphanumeric/ordinary
combining accents) and Profile label (64 ASCII bytes, existing format).
Known provider/Git/Slack/password/token prefixes are recognized at the
start or after a non-ASCII-alphanumeric boundary with ASCII
case-insensitive comparison; email/URL-like shapes and contiguous ASCII
alphanumeric runs longer than 24 are refused. The prospective edit and
pre-JNI submission guard inspect characters without creating immutable
secret-shaped Strings. Intermediate empty or edge-space edits are allowed;
Rust validates the final registration and retains historical previously
accepted labels privately without rewriting them. This remains a
conservative guard, not a general secret detector.

The source contract now checks provider_usage_receipt independently uses
the explicit desktop OS allowlist under provider-openai-host, alongside
the existing host text child. Android source must not import either
host module or expose their endpoint, key environment, CLI execute/preview
route or receipt storage paths. Existing native resume/configuration
close profile drafts and refresh readiness before rendering; Java
detaches transient private roots, and stale mounted actions require the
current foreground attached root. These cross-language checks are static
source assertions, not device lifecycle execution.

The resolved Android-target Cargo feature graph for both variants was
checked with host text and receipt sources present. Packaging also rejects
host receipt module/filename and exact CLI request markers in the actual
DEX/native release payload, alongside known provider credential markers.
The bounded payload scanner tests synthetic bytes and actual synthetic
files (including missing/empty/failing payloads). Failure messages expose
only the category, not matched bytes. The exact JNI export inventory is
unchanged; existing authenticated Git is a separate opt-in feature.

No provider key, account, receipt transfer to Android, live inference,
generation, network operation or deployment is introduced. Physical
Android capture/autofill/IME and stale lifecycle acceptance remain pending.

## QA32 wave 1: disconnected backend relay readiness

Backend relay readiness is a protected, read-only capability checklist.
Its exact title sets FLAG_SECURE and the existing private root; generic
single-line, numeric and multiline input creation is denied. No token,
URL, endpoint, account, server address, context/prompt entry, saved draft,
network action, provider credential or execution JNI is introduced.
The transient hierarchy detaches on pause/configuration while capture
protection remains. Native's existing resume/configuration paths close the
preview to refreshed Provider readiness before redraw; no new JNI.

The Android-target feature graph and exact JNI export inventory now reject
host relay_session, relay_attempt_journal and rescue-relay crate/symbol
markers in both APK variants, in addition to all provider and Git gates.
Source checks verify both host module declarations use the same explicit
desktop OS allowlist and provider-openai-host feature when integrated, and
that the separate rescue-relay workspace package is not an Android or core
dependency (including aliases/target/build/dev edges). The pure
relay_protocol wire/metadata module may be part of core; neither generic
relay wording nor inert capability text is treated as a host transport.

The generated DEX/stripped native payload gate also rejects the exact
host module/crate, private relay-attempt journal filenames and host session/
journal authority MAC-domain markers. The fixture suite distinguishes
inert relay-readiness/protocol strings from actual host-only identifiers,
and failure output is category-only without matched bytes. Source checks
verify the exact readiness input denial and lifecycle redraw contract
when the controller route lands. These are software boundaries, not
proof of deployed service security or real Android connectivity.

Physical acceptance pending: inspect the protected readiness checklist
at normal/200% font and TalkBack, try screenshots/Recents/assist/autofill,
rotate/background and confirm no blank stale root or resumed review
permission. No credential field, URL, live session, relay deployment,
provider request or account-switch control exists in this preview.

## QA32 wave 2: fixed synthetic local relay scope rehearsal

Local relay scope rehearsal is explicitly private and read-only, with the
same protected root and FLAG_SECURE as backend readiness. It has no single,
numeric or multiline input, saved draft, live request, credential field,
URL, provider invocation or execution JNI. The synthetic typed preview
is produced by the existing Rust controller from fixed local data, not a
server observation. Java detaches its transient view on OS invalidation;
native closes it to refreshed Provider readiness before resume/config
redraw. Back closes the rehearsal and drops its typed preview (returning
to current Backend relay readiness or the safe readiness fallback). Stale
controls still require the exact current, foreground, attached root.

The graph, exact JNI inventory and payload exclusions now include the
desktop-only relay_mock_backend module and the server's optional host
authentication route. The source contract checks each host module's
provider-openai-host desktop cfg and, when the server auth feature lands,
that it is opt-in with rescue-core/zeroize dependencies only in the
Linux/macOS/Windows target table. The separate rescue-relay crate is
still absent from Android's resolved normal/build feature graph. Pure
relay_protocol metadata (including synthetic mock usage and scope preview)
remains allowed; only actual host identifiers, route /v1/relay, named
loopback/mock execution methods and authority binding domains are denied
in Android source/package checks, not generic relay wording.

Both actual locked Android-target feature graphs passed on the integrated
wave-1 baseline containing host session/journal/server package. The
expanded payload-check self-tests use synthetic byte/file fixtures and
will run on actual generated DEX/native payloads in the integrated APK
build. No real relay listener, provider, credential or device execution
is performed by the Android policy tests.

Physical acceptance pending: at 200% font/TalkBack open rehearsal,
background/rotate and Back; verify protected screen capture/autofill,
no input field or stale mounted action, no retained authorized scope,
and safe redraw. The fixed synthetic review must never imply a live
server, provider request, usage, session, or deployed authentication.

## QA32 wave 3: final host demo/transport exclusion audit

No Android screen, input field, credential, JNI or network route was
added. Backend relay readiness and Local relay scope rehearsal retain
their existing protected, read-only transient policies. An informative
statement that a host mock was tested is allowed; it is not device or
live-server evidence. The source contract now checks both actual Rust
renderer arms contain no input or credential widget and keeps the
existing stale Back/resume/configuration checks.

The separate host package's actual TCP transport module and exports must
stay behind the desktop-only target cfg. Its authenticated mock handler
and strict bearer parse path remain behind the opt-in provider-openai-host
feature. The optional demo executable/module additionally requires the
Linux/macOS host cfg and optional host-only tempfile dependency when it
lands. Source checks reject any Android-level local TCP listener and
host-specific auth/router/demo identifiers while leaving existing
outbound Git transport, generic HTTP header names, standalone review
digests and pure synthetic relay_protocol metadata intact.

The payload gate additionally rejects exact host transport/authority type
names, static loopback transport diagnostics, demo-specific usage/output
markers, and the actual relay bearer shape (Bearer followed by exactly
64 lowercase hexadecimal characters). Its failure messages never print
the match. Synthetic tests intentionally allow generic Authorization:
Basic, the word Bearer without a value, standalone digests, and truthful
host-mock-tested UI text.

Both locked Android target graphs passed on the integrated wave-2 baseline
with session, journal, mock backend and optional server auth present.
Both actual API35 Java variants compiled, and actual D8-generated DEX
payloads for both variants passed the final host-marker/key-shape scan
without signing or native execution. The root integrated APK packaging
must independently run the same scan on the generated DEX and stripped
native library and verify the exact JNI inventory. The strict existing
provider source gate also caught a host receipt filename literal in an
Android negative test; the controller owner removes that literal without
weakening the gate. No physical device, public listener, deployed TLS,
real provider request, token or usage evidence follows from these checks.
