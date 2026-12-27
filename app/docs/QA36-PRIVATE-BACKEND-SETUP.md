# QA36 — private backend preparation and mobile acceptance runbook

**Status:** this is an operational plan and a software acceptance checklist,
not an instruction to start a public service. No account, cloud instance,
public listener, production credential, provider request, or physical phone
pairing has been authorized or provisioned by this QA. The local synthetic
fixture below is a real runnable test; the private-network workflow remains
an explicit operator/device acceptance gate.

Agent Rescue's Android pairing client can enroll in a scoped relay, then
separately review a mock catalog read. This is not GitSync, an actual AI
agent connection, identity verification, provider entitlement, paid request
approval, or a monetary budget. The normal and Git-auth-read APKs do not
ship this optional pairing client. See [QA35 native preview](QA35-NATIVE-PAIRING-PREVIEW.md),
[QA34 operator boundary](QA34-LOCAL-OPERATOR-PAIRING.md), and
[QA33 HTTPS boundary](QA33-HTTPS-RELAY-BOUNDARY.md).

## 1. Choose the route before provisioning anything

| Route | What the phone needs | Operator requirements | Decision |
| --- | --- | --- | --- |
| Same trusted private LAN | Reachability to one exact host RFC1918 IPv4 address and port, from one exact phone private IPv4 address. | Existing user-controlled Linux/macOS host, isolated/trusted network, verified private interface and firewall. No router port forward. | Start here if an appropriate host is already available. No hosting purchase is required. |
| Private tunneled access to an existing authorized host | A private tunnel whose assigned/RFC1918 host and phone peer addresses are known to both parties. | The tunnel must preserve the expected peer identity/address at the relay, authenticate device access independently, and deny other members. The relay still terminates its own reviewed TLS. | Consider only if a LAN cannot be used and both sides already have an approved private tunnel. |
| Public Internet, wildcard listener, reverse proxy/tunnel publishing a public URL | Publicly reachable endpoint. | Production identity, multi-user isolation, abuse protection and deployment review not provided by this preview. | **Not supported or authorized. Do not open a public port or use this as a shortcut.** |

A cloud computer's `127.0.0.1` is not the phone's `127.0.0.1`; a local
fixture cannot be made reachable simply by importing its JSON. A tunnel
which only gives a public HTTPS URL, shared NAT source, or an address
outside the supported RFC1918 policy is not an equivalent private peer.
Do not weaken the exact-address policy to accommodate it. A private IPv4
address is not evidence of trust by itself. Wi-Fi client isolation,
changing DHCP addresses, tunnel routes and host firewall rules can all
prevent the intended connection; re-review changes rather than guessing.

Before moving on, explicitly record the trusted operator, real authorized
project, host/private interface, exact phone peer IPv4, exact destination
IPv4:port, intended session time and how the operator will privately
transfer the one-time code. The phone's own project ID must match the
operator's actual selected project exactly. A matching string is not
proof of human identity or device ownership. Do not ask for account
passwords or provider keys for this decision.

**Obtain the exact mobile project before preparing the host manifest.**
On the pairing-only build, open or select the intended workspace (create a
local workspace first if none exists), then navigate **Provider readiness →
Backend relay readiness → Review backend pairing**. Before selecting any
file, the initial pairing review shows `Current project ID: <id>` from the
freshly verified workspace. Give that exact ID, not the workspace title,
privately to the trusted operator. It is scope metadata, not a code or
credential. If no current ID is visible or the project changed, refresh
readiness and select the workspace again; do not guess an ID, extract a
private database or create a substitute project on the host. Later file
import must match the same project. Metadata for a conflicting project,
public/DNS/IPv6 endpoint or invalid private address is denied before code
entry; exact private numeric TLS identity is required. Loopback is reserved
for local tests and cannot reach a separate host.

## 2. Run the safe local software fixture first

From the repository's `app/` directory with its pinned Rust toolchain
available, run:

```bash
cargo run --locked -p rescue-relay --features provider-openai-host -- \
  demo-provisioning-tls \
  --test-ca-der crates/rescue-relay/tests/fixtures/tls/fixture-ca.der \
  --test-cert-der crates/rescue-relay/tests/fixtures/tls/fixture-server.der \
  --test-key-der crates/rescue-relay/tests/fixtures/tls/fixture-server-key.der
```

The CLI accepts **only the exact committed synthetic test DER material**,
binds a temporary numeric IPv4 loopback listener, exports and reimports
only synthetic public metadata, exercises the one-time mock pairing and
separate catalog consent, reports nonsecret result counts, and removes
its temporary fixture. The test private key is intentionally public and
**must never be used for a real host or phone enrollment**. Run it without
a real provider/API key. No phone, account, provider or remote service is
needed. If the fixture fails, stop and fix the local failure first; do not
switch to weaker TLS or another endpoint.

Verified on the QA36 base checkout: 970 exported metadata bytes, one
pairing response, one mock catalog response, eight native review denials,
spent-code replay denied, local revocation audited and temporary fixture
removed. These are local synthetic counts, not a device result.

To inspect an operator's future public leaf certificate independently on
a trusted Linux host (when one has been deliberately provisioned), this
read-only command reports subject, issuer, dates and SAN:

```bash
openssl x509 -inform DER -in "$LEAF_DER" \
  -noout -subject -issuer -dates -ext subjectAltName
```

Here `LEAF_DER` is the already reviewed **public leaf certificate** path.
This does not validate the whole CA chain, authorize a service or
generate a key. Use the typed preflight for those scope checks. Do not
substitute a test key, global CA installation, self-asserted digest, or
certificate validation bypass.

## 3. Prepare and independently review a private deployment

This phase is deliberately separate from listening. QA36's offline
deployment-plan review must bind a canonical private local IPv4 endpoint
(with nonzero port), one **exact** private phone peer, actual project,
mock-catalog-only mode, explicit bounded limits (1–16 requests and 1–120 seconds), public CA DER
and public leaf DER. The leaf must be valid for the exact private IPv4
SAN under that CA. This is not permission to select any interface,
wildcard bind, arbitrary route, DNS fallback or certificate exception.

A production operator must independently provision and safeguard the TLS
identity: a trusted private CA or appropriately scoped trusted issuer, a
leaf with exact destination IP SAN, and matching private key in a
trusted operator-only directory. Keep the CA signing key and leaf
private key on the operator side; do not transfer them into Android,
public invitation data, a synced vault, Git, screenshots or support logs.
Only public CA/leaf certificate bytes are needed for review. The native
client uses its explicitly reviewed CA, not a new global trust root.
Leaf validity is checked at preflight, exact approval, and the actual
TLS server identity validation. The supplied CA is an explicit WebPKI
trust anchor; the standard verifier does not independently enforce the
trust-anchor certificate's validity interval. The trusted operator must
check and rotate that CA independently. Certificate expiry, rotation,
changed IP/port/SAN, project or peer all require a fresh review. Do not reuse a digest or an invitation to
silently authorize a changed endpoint.

Keep two separate values:

- **Deployment review digest**: exact backend-side scope and operational
  limits; the trusted operator explicitly confirms it before any private
  key read/listen/mint in a new private run.
- **Endpoint identity digest**: exact numeric socket, expected SAN and
  CA trust identity as calculated by the client review contract.
  The operator provides it separately to the authorized phone user via
  an independently authenticated channel. It is not the SHA-256 of a
  file or a value that should be trusted merely because it is printed in
  the same untrusted document.

The bounded plan review CLI is deliberately offline. For a **public
synthetic preflight only**, use the new public DER fixtures (their
private keys were destroyed; they cannot serve TLS). From `app/`:

```bash
(
  set -eu
  umask 077
  plan_dir="$(mktemp -d)"
  plan="$plan_dir/fixture-review.json"
  output="$plan_dir/fixture-invitation.json"
  trap 'rm -f "$plan" "$output"; rmdir "$plan_dir"' EXIT
  python3 - "$plan" <<'PYPLAN'
import json
import pathlib
import sys

fixtures = pathlib.Path("crates/rescue-relay/tests/fixtures/private-deployment")
public_plan = {
    "version": 1,
    "mode": "mock_catalog_only",
    "local_addr": "192.168.77.10:8443",
    "peer_addr": "192.168.77.11",
    "project_id": "fixture-project",
    "seconds": 60,
    "max_requests": 8,
    "ca_der_hex": (fixtures / "ca.der").read_bytes().hex(),
    "leaf_der_hex": (fixtures / "leaf.der").read_bytes().hex(),
}
pathlib.Path(sys.argv[1]).write_text(json.dumps(public_plan), encoding="utf-8")
PYPLAN
  cargo run --locked -p rescue-relay --features provider-openai-host -- \
    review-private --plan "$plan"
  # After independently reviewing the displayed synthetic scope, enter its
  # exact Review digest (NOT the separate Endpoint identity digest).
  printf 'Reviewed synthetic scope digest: '
  IFS= read -r approved_scope
  cargo run --locked -p rescue-relay --features provider-openai-host -- \
    export-private --plan "$plan" --approve-scope "$approved_scope" \
    --output-root "$plan_dir" --output "$output"
  # Check the exported public metadata's exact field names without printing it.
  python3 - "$output" <<'PYINVITE'
import json
import pathlib
import stat
import sys

path = pathlib.Path(sys.argv[1])
assert stat.S_IMODE(path.stat().st_mode) == 0o600
metadata = json.loads(path.read_bytes())
assert set(metadata) == {"version", "address", "server_name", "ca_der_hex", "project_id"}
assert metadata["project_id"] == "fixture-project"
print("Public invitation fields and owner-private file mode verified")
PYINVITE
)
```

The literal addresses above are **test-only metadata**, not the actual
addresses of the user's host or phone. The CLI does not connect to them.
Verified against the QA36 offline review implementation: exit 0, both
review fingerprints, the exact synthetic endpoint and peer,
`fixture-project`, eight requests, 60 seconds, `mock_catalog_only`, and
the explicit no-listener/no-network/no-enrollment/no-provider message.
QA36 W2 also ran the complete fixture above with the independently
reviewed synthetic scope digest: both commands exited 0, the export
reported the same endpoint identity digest and the JSON held exactly five
public fields with mode 0600. A second export to the same target was denied
and the original SHA-256 remained unchanged; substituting the endpoint
identity digest for the deployment scope digest was denied without creating
an output. Both temporary fixture directories were removed. No private-
interface connection occurred.

The export command requires the host-only `provider-openai-host` feature
on Linux/macOS. It is a separate consuming approval of the exact reviewed
scope. It writes only the bounded public enrollment metadata, not the full
deployment plan, a leaf private key, pairing code, bearer, or credential.
The export root must already exist, be an absolute owner-private directory
(mode 0700), and the absolute output must be an absent direct-child `.json`
file. Do not overwrite or follow symlinks. Its file mode is 0600. The
operator receives the separately identified endpoint identity digest; do
not confuse it with the scope digest used for `--approve-scope`. A failed
write/durability check is not permission to retry or overwrite; inspect the
intentionally chosen target before taking any further action.

If the test certificate has expired, refresh only the disposable QA
fixture through the documented test fixture process; never bypass the
date check or trust these public test certificates on a real phone.

For an independently authorized real **public review plan** (still no
listen or deployment), the same command accepts its explicit path:
```bash
cargo run --locked -p rescue-relay --features provider-openai-host -- \
  review-private --plan "$REVIEWED_PUBLIC_PLAN"
```
`REVIEWED_PUBLIC_PLAN` is an existing independently chosen strict public
plan, **not** a secret file and not a path supplied by the phone or an
untrusted peer. The command reports review fingerprints and the exact
nonsecret scope/limits; it does not read a private key, start a listener,
mint a code or contact the network. A plan which requires unapproved
network access, identity, or permissions remains only a plan. This QA
does not create a real deployment plan for the user or authorize a
private run.

For an independently authorized real public invitation export, the command
syntax is likewise:

```bash
cargo run --locked -p rescue-relay --features provider-openai-host -- \
  export-private --plan "$REVIEWED_PUBLIC_PLAN" \
  --approve-scope "$APPROVED_SCOPE_DIGEST" \
  --output-root "$PRIVATE_EXPORT_ROOT" --output "$NEW_INVITATION_JSON"
```

`APPROVED_SCOPE_DIGEST` is the exact prior **Review digest** explicitly
approved by the operator after checking the plan, not a value automatically
scraped from the command's output or supplied by a phone peer.
`PRIVATE_EXPORT_ROOT` is an existing operator-controlled absolute 0700
directory and `NEW_INVITATION_JSON` is a deliberately selected, absent
absolute direct-child `.json` path. If an invitation already exists, review
it independently rather than clobbering it. The command only exports public
metadata; it does not activate the service or generate any secret. A
successful file export is not proof of a reachable host, live session or
correct phone configuration.

## 4. Verify route and firewall before any authorized run

Operator checklist (not executed against a real network in this QA):

1. Verify the exact private address belongs to the intended host
   interface or approved private tunnel and the actual phone's source
   address at that interface is the exact reviewed peer. A phone's
   Wi-Fi/VPN address can change; if peer identity/address is uncertain,
   stop. Do not allow a whole LAN, subnet, VPN membership or all peers.
2. On Linux, these are read-only observations if the commands are installed:
   ```bash
   ip -brief -4 address
   ip -4 route get "$PHONE_PRIVATE_IP"
   ss -ltn
   ```
   The variables are placeholders for the independently reviewed exact
   address, not an invitation to discover or probe unrelated devices.
   Review the host firewall's active rules using the host's own trusted
   admin interface. Different distributions use different firewall
   managers; this document does not change them.
3. Have the operator explicitly approve a temporary inbound TCP allowance
   **only** on the reviewed private interface/destination address:port,
   from the exact phone peer. Deny other sources. Check IPv6 and alternate
   interfaces are not unintended listeners. No wildcard
   (`0.0.0.0`, `::`) bind, router port-forward, public security-group
   ingress, automatic UPnP, public tunnel or exposed management route.
   Do not alter an existing shared firewall without authorization.
4. After an independently authorized run is actually available, verify
   `ss -ltn` shows only the exact private listener (not a wildcard) and
   the server checks accepted peer address before TLS/request processing.
   From the intended phone, the explicitly reviewed pairing operation
   should reach TLS. From a different **authorized test machine** on
   the same private network, an exact host:port TCP connectivity test
   must be denied and no code/bearer issued. For example, on a Linux test
   machine with netcat installed:
   ```bash
   nc -vz -w 2 "$HOST_PRIVATE_IP" "$REVIEWED_PORT"
   ```
   A successful TCP connection from the wrong peer indicates firewall
   isolation is not yet demonstrated, even if the relay later denies it.
   Do not probe public or unrelated addresses; no secret is sent for this
   negative test. If a second authorized test peer is unavailable, mark
   the negative firewall test open instead of claiming isolation.
5. Verify wrong CA/SAN/digest, unrelated project, stale review and wrong
   pairing code deny. No request should occur on opening UI reviews,
   choosing a file or typing a code. A successful TCP/TLS handshake or
   mock catalog result is **not** actual provider availability.

The new private runner is a trusted host-library boundary, not an
unauthenticated remote admin API or a public shell server. The operator
must explicitly confirm its exact private plan, provide independently
provisioned owner-private key material only at the authorized run, and
supply a deliberately approved private code transfer sink. Do not invent
a production CLI command that prints a code to a terminal or binds a
public address. No actual private-interface listener is validated by the
local fixture; only software tests and later explicitly authorized
physical acceptance can close that gate.

## 5. Pair exactly once; keep public metadata and secret transfer separate

Only after private-route, peer, identity and operator authorization are
explicitly checked:

- The operator prepares one bounded public enrollment JSON containing
  endpoint, SAN, public CA DER and exact project. Export is a separate
  no-clobber private-file review. The JSON is not proof of trust and must
  not contain a pairing code, bearer, private key or provider credential.
  Provide that public file to the phone via an approved file transfer.
- Independently communicate and verify the expected endpoint digest and
  actual project through the trusted operator/channel, **not** solely
  through the same file or service response. No trust-on-first-use.
- The local operator explicitly issues one random 128-bit code in the
  reviewed session, via a deliberately approved ephemeral private
  transfer mechanism. The code is exactly 32 lowercase hexadecimal
  characters, single-use, and expires after at most 120 seconds. A
  dedicated trusted in-person/private operator interface is the desired
  delivery surface; the software's private callback seam is not a
  production secret-transfer UI. Until that channel exists and is
  approved, stop before issuance. Never put the code in command
  arguments, stdout/stderr, logs, chat (including ChatGPT/Dot), files,
  exported JSON, URLs, QR history, screenshots, clipboard automation,
  cloud storage or an Obsidian vault. Do not ask the user to send the
  secret back to a developer for debugging.
- The phone user opens the dedicated masked code input only after a
  verified fingerprint and exact current project. Review endpoint,
  SAN, CA, fingerprint, project, request, expiration and consent. One
  explicit **pairing confirmation** permits one fixed HTTPS operation;
  code entry alone does not. The bearer is scoped to CatalogRead only,
  never to text inference, provider APIs, task assignment, billing or
  administrator operations. Remaining lifetime is conservatively
  bounded (at most 120 seconds, not a new lease on each display).
- A **separate catalog review and confirmation** is required afterward.
  The local backend returns explicitly mock catalog evidence. Neither
  pairing, TLS, mock completion nor any user-visible "connected" label
  authorizes an actual paid provider request. Do not claim account
  connection, real usage/credits, or live agent progress.
- Wrong/expired/cancelled/replayed code, unexpected server certificate,
  response loss or ambiguous delivery is a failure/uncertain result,
  never an automatic retry. A spent code is not recoverable. If the
  operation is still wanted, the operator reviews the exact scope again,
  revokes/cancels any surviving authority and deliberately issues a
  fresh code over the approved channel. No account rotation, fallback,
  renewal, background pairing or quota bypass.

A real provider credential, if ever explicitly authorized in a future
phase, belongs only to the separately approved backend secret manager
or trusted private operator environment. Provider permissions, actual
billing/price consent, request-specific paid approval and durable
uncertainty remain independent safeguards. None of them is required
or exercised for this pairing-only mock acceptance.

## 6. Physical Tecno Spark 10 Pro (Android 13) acceptance

Use the separate signed **pairing-only** QA36 preview, package `dev.agentrescue.mobile.qa36pair`. Verify the actual APK's
package, signature and feature inventory before installing; normal and
Git-auth APKs deliberately omit this client. Do not install over an
unrelated package or delete existing data. The build's pairing flag is
`APK_RELAY_PAIR=1`, with Git authentication disabled; the project
build script requires an external private signing key and SDK/NDK.
Never copy a signing password into a command or shared log.

First perform offline tests on the phone, then (only after choosing,
authorizing and provisioning the private backend) perform the network
tests. Access to the phone or cloud host is not proof that these have
already been done.

| Check | Expected real observation |
| --- | --- |
| Installation and baseline | Opens on Android 13 without crash, existing unrelated app/vault untouched; correct pairing variant and version. No provider, agent or account falsely marked connected. |
| File and project | Open Provider readiness → Backend relay readiness → Review backend pairing. Obtain the exact `Current project ID` before importing. Explicitly select the bounded **public** invitation through SAF; no broad storage or copied-vault access. Cancelled, malicious, oversized and wrong-project metadata does not initiate a request. |
| Independent trust | Fingerprint independently supplied, exact project/SAN/endpoint reviewed before code input. Wrong fingerprint, changed project, stale review and wrong endpoint deny. |
| Input privacy and accessibility | Dedicated masked code field, no generic command field, supported secure-window/recents/saved-state/autofill/copy protections; verify with normal and large text, touch, TalkBack, portrait/landscape, keyboard and Back. Do not capture a real code or bearer in a test screenshot, screen recording or log. Use a synthetic dummy for privacy inspection. |
| Lifecycle and cancellation | Back, rotation, process/background/lock, reopen, expiry or project change discard stale code/review; late callbacks never insert results in another project. Nothing auto-pairs or auto-resends. |
| Intended peer TLS and explicit pairing | Only the authorized phone route reaches reviewed TLS, valid CA/SAN required. Exactly one explicit pairing request; code never echoed. A wrong CA/SAN or unreviewed endpoint fails closed. No provider key on the phone. |
| Separate catalog action | Before explicit second consent, no catalog request. Afterwards mock-only result displayed, not actual model availability or provider usage. Stale consent, scope mismatch, cancellation or expired lease denies. |
| Replay, response loss, and revocation | Same code cannot redeem twice. Network loss does not auto-retry. Local discard is not remote revocation; separate server operator handle retires the actual session. After revoke, expiry or server restart subsequent catalog calls deny. |
| Operational quality | Record actual latency, errors, battery/heat, accessibility and lifecycle behavior without collecting secrets; verify negative peer firewall test separately. Host/Rust tests or ARM64 compilation are not device runtime measurements. |

App screens for QA36 beyond QA35 may be refined; follow the actual
current pairing-only build's labels and report any divergence. If no
trusted host or separate code-transfer channel is yet ready, complete
only offline rows and leave network acceptance open.

## 7. Stop, retire, and roll back safely

On operator cancel, timeout, failed secret delivery, failed persistence,
uncertain response, or normal session end:

1. Stop the bounded operator runner and retire pending code and paired
   session authority with its cancellation/revocation handle. No
   automatic retry or renewed lease. Revocation denies future use; it
   cannot establish what happened to an already consumed in-flight
   operation. A client-side discard alone does not prove server revoke.
2. Remove only the temporary firewall allowance created for this
   authorized run, using the host's trusted admin workflow, and verify
   the exact listener is absent (`ss -ltn` on Linux if installed).
   Leave other firewall rules/routes and unrelated services unchanged.
   End the temporary dedicated tunnel if one was explicitly created for
   this task; do not tear down a shared user's connection.
3. Keep the bounded private metadata-only journal for review; no
   code/bearer/private-key recovery, no automatic deletion/repair of
   its integrity files and no state recreation to bypass a spent ID.
   An unavailable audit is uncertainty, not proof that a request was
   not sent. Remove only intentionally temporary synthetic fixtures
   from their known private paths; preserve real user files and vaults.
4. Discard ephemeral phone reviews/session and any intentionally
   temporary public invitation copy as the operator/user agrees. Do
   not delete the original vault or overwrite unrelated app data.
   If trust or private key material was exposed, retire/rotate it
   through the trusted operator process and re-review the new endpoint
   identity; do not silently authorize an old fingerprint.
5. Report exactly which gates passed, which were denied, and which
   remain unverified. A local mock demonstration, offline deployment
   plan or signed APK is not a hosted service or physical Tecno
   acceptance.

## Evidence boundary

This runbook deliberately leaves host choice, firewall modification,
identity provisioning, private-interface listening, actual phone
pairing, provider credential/billing approval, and real-agent delivery
to separate authorized acceptance. The local synthetic command is
available today. No real secret, deployment or provider request is
needed to validate code, documentation or the offline review.
