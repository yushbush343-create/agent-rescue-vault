# Synthetic loopback TLS test fixture only
These public test bytes are intentionally not credentials for a real service.
The P-256 leaf has SAN IP 127.0.0.1 only and is signed by a synthetic root.
Private CA signing key is not retained; leaf PKCS#8 DER is test-only and must
never be supplied to a real server. Created using OpenSSL locally, no network.
Regenerate with a freshly generated test CA and leaf: CA critical CA:true,
keyCertSign/cRLSign; leaf critical CA:false, digitalSignature, serverAuth,
subjectAltName=IP:127.0.0.1. Export root and leaf DER with openssl x509,
leaf key PKCS#8 DER with openssl pkcs8 -topk8 -nocrypt. Verify with
openssl verify -CAfile ca.pem -verify_ip 127.0.0.1 server.pem.
The server API requires explicit provided DER chain/key; it never includes
or discovers these test files at runtime.
The unrelated CA fixture is a second self-signed synthetic P-256 root; its
signing key was destroyed. This tests wrong trust anchor (not just no trust).

The local demo-tls CLI accepts only this exact synthetic CA/leaf/key trio,
using SHA-256 fingerprints from the already-pinned rustls hash provider.
The unrelated CA is intentionally rejected. Regenerating fixtures requires
explicitly updating those fingerprints and re-running the certificate and
local socket tests. No DER key bytes are embedded in the runtime binary;
the explicit local-only library constructor remains separately configurable.
