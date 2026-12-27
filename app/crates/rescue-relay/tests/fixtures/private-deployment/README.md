# Synthetic private deployment public certificate fixtures

These public DER certificates are generated solely for QA36 preflight tests.
A disposable P-256 synthetic CA signed two separate synthetic leaf certificates,
both with numeric IP SAN 192.168.77.10, serverAuth EKU and digitalSignature
key usage. The rotated leaf uses a separate generated key and certificate.
Both leaves were independently checked with OpenSSL's CA and IP verifier.
The synthetic signing and leaf private keys were generated in an isolated
temporary owner-only directory and removed; no private key or production
identity is included. They cannot be used to operate a TLS listener.
These are test-only public bytes, never a production trust choice.
