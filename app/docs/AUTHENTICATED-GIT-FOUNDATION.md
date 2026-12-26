# QA27 authenticated Git read foundation

## Scope and approval boundary

The optional rescue-core feature `authenticated-git` provides two explicit,
consuming operations: a ref advertisement read and a freshly reviewed exact
SHA-1 branch-tip depth-one fetch. It does not acquire credentials, prompt for
them, look up credentials in environment variables or invoke Git credential helpers, or offer
login/OAuth, persistent credential storage, push, checkout, merge or automatic
synchronization. A caller must independently obtain the person's authorization
for the exact repository/read operation and a provider-issued scoped token;
creating a local grant is not proof of provider permissions or user approval.
No live credentials or authenticated remote requests were used in QA fixtures.

GitHub documents using a personal access token in place of the password for
Git over HTTPS and recommends narrowly scoped tokens:
[GitHub token documentation](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens).
The app accepts an opaque ephemeral username/token from an authorized caller;
it cannot inspect the token's actual policy, prove that a repository is private,
or prove a server enforced authentication merely because credentials were sent.

## Request and response boundary

- Credentials never enter URLs, logs, command args, preferences, databases,
  Git notes, or serialized artifacts. The module does not expose credential
  getters, clone, or Debug/Serialize. Owned temporary secret buffers are
  zeroized; caller-owned copies and HTTP/TLS internal buffers are not covered
  by a secure-memory-erasure guarantee.
- Only complete, component-validated GitHub owner/repo names may construct a
  scope. The transport selects either GET `info/refs?service=git-upload-pack`
  or POST `git-upload-pack` internally at the fixed HTTPS GitHub origin.
  No custom URLs, redirects, environment proxies or token forwarding.
  Scope construction also rejects known GitHub credential-like prefixes in
  repository/owner/branch components, and any component or reviewed OID
  equal to the supplied token, before creating a request. This conservative
  check does not establish that arbitrary metadata is secret-free. Credentialed advertisement
  parsing also rejects these labels on every ref (including ignored tags and
  symref), rejects an echoed current token in bounded response bytes with a
  linear search, and checks returned selected-tree Markdown path/ID metadata
  before dropping the token. Short synthetic tokens use exact-component
  checks rather than incidental substring matches in ordinary Git hex/text.
  Ureq's default configuration constructor can inspect standard proxy
  environment variables, but the adapter immediately overrides that setting
  with `None` before creating an agent or making any request; no ambient
  proxy is used.
- A fetch grant binds the exact reviewed branch and canonical SHA-1 object ID.
  A fresh advertisement must match and advertise shallow capability before the
  single upload-pack request. No alternate branch, depth, full-history fallback
  or automatic retry. Access/rate-limit/error response stops the operation.
- Explicit WebPKI public trust roots, TLS verification, independent 15-second
  request deadlines and bounded headers/body. Reject non-200 responses, exact
  MIME mismatch, unexpected content encoding, duplicate relevant headers,
  malformed/oversized bodies, shallow boundary and pack checksum mismatches.
- Existing bounded canonical object/REF-OFS delta decoder and selected-tree
  validator are reused. The result contains only exact selected-tree metadata
  and source labels. Pack bodies are discarded, not imported or published.
- Ureq-proto 0.7.3's Trace path can dump raw HTTP frame bytes (including Basic
  authorization), even when the HeaderValue is marked sensitive. The opt-in
  feature activates the existing locked log crate's `max_level_off` feature,
  disabling Rust log macros statically for an authenticated-git build. The
  HTTPS adapter refuses to send if this invariant does not hold. This is an
  explicit build-wide diagnostics tradeoff; ordinary remote-https builds do
  not enable authenticated-git. Provider response/error details are sanitized
  to fixed categories.

## Verification

`cargo test --locked -p rescue-core --features authenticated-git --lib git_authenticated_transport::tests`
uses only a module-private fake HTTP seam and the genuine offline depth-one
Git upload-pack fixture. The tests exercise exact scope/request/authorization
shape, stale tip and missing capability, redirect/error statuses, duplicate
headers, malformed and oversized bodies, bounded object/tree validation,
no retry/fallback and static transport configuration. They do not establish
actual GitHub authenticated connectivity, token acquisition or OS credential
storage. Android runtime integration is not included in this foundation.
