# Synthetic TLS test fixture only

Publicly disclosed, disposable test certificates and server private key. The leaf SAN is only 127.0.0.1 and is signed by the fixture CA; the unrelated CA must fail verification. Never use these files for deployment, trust configuration, real credentials or a production listener. These bytes are included only by host integration tests.
