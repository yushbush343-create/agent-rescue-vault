# QA35 — native Android pairing-only preview

QA35 adds an explicit opt-in Android pairing build. This is not a
production backend deployment, connected phone, identity provider,
provider-account connection or authorization to send paid requests.

## How to use the preview

Install the distinct pairing-only package `dev.agentrescue.mobile.qa35pair`.
The normal and Git-auth-read QA35 packages intentionally omit the pairing
UI/JNI transport capability. Use a local test project in Agent Rescue,
then open Provider readiness → Backend relay readiness → Review backend
pairing. No connection is initiated by opening the screen.

1. Select the nonsecret enrollment JSON explicitly through the Android
   document picker. It contains public CA DER, numeric endpoint, SAN and
   exact project only. The operator must separately communicate the
   expected endpoint fingerprint and project; never treat the imported
   document as its own proof of trust.
2. Enter the independently verified 64-hex endpoint fingerprint in the
   dedicated transient field. The app verifies the exact selected project
   and reviewed trust identity before allowing a code.
3. Enter the operator-generated 32-character lowercase-hex one-time code
   in the separate masked transient field. Never enter a provider API key
   or account password. The app rejects invalid, expired, stale or echoed
   values before it can become an approved request.
4. Review the actual endpoint, expected TLS SAN, CA and operator
   fingerprint, project, request and expiry. Confirming sends one bounded
   HTTPS pairing request; it must establish normal certificate trust
   first. Catalog read is a distinct second reviewed action. Local
   discard discards the device's ephemeral lease; it does not remotely
   revoke the server session. The operator has separate revocation.

There is no reachable production backend configured by this preview.
The verified operator implementation binds numeric IPv4 loopback only.
A physical phone cannot connect to the cloud computer's loopback
address. A separately authorized reachable backend, independent operator
identity and trust provisioning are necessary before an actual device
pairing. Do not use the committed synthetic TLS test certificates in a
real deployment.

## Implemented safeguards

- Fresh controller stage token, live Activity/session/request JNI checks,
  exact expected picker return, scope revision and expiry. SAF reads a
  user-selected read-only regular document URI bounded to 36 KiB off
  the UI thread; no copied vault or persistable broad URI grant. Late,
  duplicate, stale, invalid or unrelated results are discarded.
- Fingerprint and code enter dedicated byte-array JNI methods, not
  generic command text or Java String credentials. Native bounded
  copies and owned buffers are zeroized, Java mutable buffers wiped;
  generic input for pairing screens is denied. No claim of whole-process
  memory erasure or trust in arbitrary external IMEs. Secure/transient
  titles suppress supported Android capture/saved-state/autofill and
  ordinary clipboard/context actions; device behaviors must be tested.
- Strict independent fingerprint/project checking; random pairing
  request ID; exact consent token consumed once; original monotonic
  lifetime retained. Credential echo guards cover project/SAN/decoded
  CA bytes and serialized CA hexadecimal substrings, even odd-nibble
  offsets. No networking on file selection, fingerprint check, code
  preparation, review alone or cancel/drop before explicit send.
- Operator public metadata export is direct-child, owner-private,
  regular, no-clobber, descriptor-bound and separately confirmed.
  The one-time code is transferred only through explicit in-memory
  private sink; not in the invitation file, stdout, argument, or
  journal. Real synthetic local export/reimport plus native staging
  verified separate code and catalog consent, replay rejection and
  operator revoke. Different concurrently live backend identity,
  root substitution and late occupied destination rejected.
- Pairing-only build requires the explicit independent
  `APK_RELAY_PAIR=1` flag. It rejects simultaneously enabling Git
  authentication in the packaged APK. Exact three additional JNI
  exports and safe client-only markers allowed only in this variant;
  all host provider, server, registry/journal, private keys and test
  fixture bytes remain denied across APK archive members.

## Remaining

Physical Tecno Spark 10 Pro Android 13 testing: install, document picker,
keyboard and accessibility, independent fingerprint/code screen,
recents/capture and lifecycle while offline; later actual TLS pairing
requires a chosen operator and reachable verified backend. A real
production service, credential vault, provider API billing/permissions,
actual provider calls, real agent execution or handoff and actual Git
sync are still separate acceptance gates.
