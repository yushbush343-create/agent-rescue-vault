#![cfg(all(
    feature = "provider-openai-host",
    unix,
    any(target_os = "linux", target_os = "macos")
))]
use rescue_core::{
    relay_mock_backend::MockRelayBackend,
    relay_protocol::{RelayCatalogRequest, RelayCatalogStatus, RelayRequest, RelayResponse},
    relay_session::RelayScope,
};
use rescue_relay::{MAX_BODY_BYTES, ServeOutcome, TlsLoopbackRelay};
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, StreamOwned,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName},
};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    sync::Arc,
    time::Duration,
};
const CA: &[u8] = include_bytes!("fixtures/tls/fixture-ca.der");
const WRONG_CA: &[u8] = include_bytes!("fixtures/tls/fixture-unrelated-ca.der");
const SERVER: &[u8] = include_bytes!("fixtures/tls/fixture-server.der");
const KEY: &[u8] = include_bytes!("fixtures/tls/fixture-server-key.der");
const PROJECT: &str = "fixture-project";
const REQUEST: &str = "1234567890abcdef1234567890abcdef";
fn private_root() -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    dir
}
fn key() -> PrivateKeyDer<'static> {
    PrivatePkcs8KeyDer::from(KEY.to_vec()).into()
}
fn relay() -> TlsLoopbackRelay {
    TlsLoopbackRelay::bind(vec![CertificateDer::from(SERVER.to_vec())], key()).unwrap()
}
fn socket(addr: SocketAddr) -> TcpStream {
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
}
fn client(
    addr: SocketAddr,
    trusted: bool,
    name: &str,
    version: &'static rustls::SupportedProtocolVersion,
) -> StreamOwned<ClientConnection, TcpStream> {
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from(
            if trusted { CA } else { WRONG_CA }.to_vec(),
        ))
        .unwrap();
    let config = ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_protocol_versions(&[version])
    .unwrap()
    .with_root_certificates(roots)
    .with_no_client_auth();
    let conn = ClientConnection::new(
        Arc::new(config),
        ServerName::try_from(name.to_owned()).unwrap(),
    )
    .unwrap();
    StreamOwned::new(conn, socket(addr))
}
fn request_bytes(addr: SocketAddr, auth: &str, body: &[u8]) -> Vec<u8> {
    let mut wire=format!("POST /v1/relay HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nAuthorization: {auth}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).into_bytes();
    wire.extend(body);
    wire
}
#[test]
fn actual_tls12_and_tls13_validate_identity_and_authenticated_mock_route() {
    for version in [&rustls::version::TLS12, &rustls::version::TLS13] {
        let dir = private_root();
        let backend = MockRelayBackend::new(dir.path()).unwrap();
        let bearer = backend
            .issue_session(PROJECT, RelayScope::CatalogRead, Duration::from_secs(60))
            .unwrap()
            .into_header();
        let relay = relay();
        let addr = relay.local_addr().unwrap();
        assert_eq!(addr.ip().to_string(), "127.0.0.1");
        let body = RelayRequest::Catalog(RelayCatalogRequest::new(PROJECT, REQUEST).unwrap())
            .encode()
            .unwrap();
        std::thread::scope(|scope| {
            let server = scope.spawn(|| relay.serve_mock_once(&backend).unwrap());
            let mut client = client(addr, true, "127.0.0.1", version);
            client
                .write_all(&request_bytes(addr, bearer.as_str(), &body))
                .unwrap();
            client.flush().unwrap();
            let mut response = Vec::new();
            client.read_to_end(&mut response).unwrap();
            assert_eq!(client.conn.protocol_version(), Some(version.version));
            let split = response.windows(4).position(|v| v == b"\r\n\r\n").unwrap() + 4;
            assert!(response.starts_with(b"HTTP/1.1 200 OK\r\n"));
            assert_eq!(
                RelayResponse::parse(&response[split..])
                    .unwrap()
                    .catalog_status(),
                Some(RelayCatalogStatus::MockOnly)
            );
            assert_eq!(server.join().unwrap(), ServeOutcome::Handled);
        });
        assert_eq!(backend.attempts().unwrap().len(), 1);
    }
}
#[test]
fn wrong_ca_or_expected_hostname_and_plaintext_do_not_dispatch() {
    let dir = private_root();
    let backend = MockRelayBackend::new(dir.path()).unwrap();
    let relay = relay();
    let addr = relay.local_addr().unwrap();
    for (trusted, name) in [(false, "127.0.0.1"), (true, "localhost")] {
        std::thread::scope(|scope| {
            let server = scope.spawn(|| relay.serve_mock_once(&backend).unwrap());
            let mut client = client(addr, trusted, name, &rustls::version::TLS13);
            assert!(client.conn.complete_io(&mut client.sock).is_err());
            drop(client);
            assert_eq!(server.join().unwrap(), ServeOutcome::Rejected);
        });
    }
    std::thread::scope(|scope| {
        let server = scope.spawn(|| relay.serve_mock_once(&backend).unwrap());
        let mut stream = socket(addr);
        stream
            .write_all(b"POST /v1/relay HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .unwrap();
        let mut bytes = Vec::new();
        let _ = stream.read_to_end(&mut bytes);
        assert!(!bytes.starts_with(b"HTTP/"));
        assert_eq!(server.join().unwrap(), ServeOutcome::Rejected);
    });
    assert!(backend.attempts().unwrap().is_empty());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
#[test]
fn oversized_or_unauthenticated_tls_requests_fail_closed() {
    let dir = private_root();
    let backend = MockRelayBackend::new(dir.path()).unwrap();
    let bearer = backend
        .issue_session(PROJECT, RelayScope::CatalogRead, Duration::from_secs(60))
        .unwrap()
        .into_header();
    let relay = relay();
    let addr = relay.local_addr().unwrap();
    for header in [
        format!(
            "POST /v1/relay HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nAuthorization: {}\r\nContent-Length: {}\r\n\r\n",
            bearer.as_str(),
            MAX_BODY_BYTES + 1
        ),
        format!(
            "POST /v1/relay HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
        ),
    ] {
        std::thread::scope(|scope| {
            let server = scope.spawn(|| relay.serve_mock_once(&backend).unwrap());
            let mut client = client(addr, true, "127.0.0.1", &rustls::version::TLS13);
            client.write_all(header.as_bytes()).unwrap();
            client.flush().unwrap();
            let mut response = Vec::new();
            client.read_to_end(&mut response).unwrap();
            assert!(response.starts_with(b"HTTP/1.1 400 Bad Request\r\n"));
            assert_eq!(server.join().unwrap(), ServeOutcome::Rejected);
        });
    }
    assert!(backend.attempts().unwrap().is_empty());
    assert!(TlsLoopbackRelay::bind(vec![], key()).is_err());
    assert!(TlsLoopbackRelay::bind(vec![CertificateDer::from(CA.to_vec())], key()).is_err());
}

#[test]
fn partial_tls_handshake_is_deadline_bounded_and_peer_close_never_dispatches() {
    use std::time::Instant;
    let dir = private_root();
    let backend = MockRelayBackend::new(dir.path()).unwrap();
    let relay = relay();
    let addr = relay.local_addr().unwrap();
    // A truncated TLS record never becomes HTTP, and cannot hold the server
    // indefinitely even while the peer socket remains open.
    std::thread::scope(|scope| {
        let start = Instant::now();
        let server = scope.spawn(|| relay.serve_mock_once(&backend).unwrap());
        let mut peer = socket(addr);
        peer.write_all(&[22, 3, 3, 0, 32, 1, 0]).unwrap();
        assert_eq!(server.join().unwrap(), ServeOutcome::Rejected);
        assert!(start.elapsed() >= Duration::from_millis(1500));
        assert!(start.elapsed() < Duration::from_secs(5));
        drop(peer);
    });
    // Graceful TCP peer close before handshake and malformed TLS bytes
    // must also return without backend dispatch.
    for bytes in [b"".as_slice(), b"\xff\x00\x00\x00\x00".as_slice()] {
        std::thread::scope(|scope| {
            let server = scope.spawn(|| relay.serve_mock_once(&backend).unwrap());
            let mut peer = socket(addr);
            peer.write_all(bytes).unwrap();
            drop(peer);
            assert_eq!(server.join().unwrap(), ServeOutcome::Rejected);
        });
    }
    assert!(backend.attempts().unwrap().is_empty());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn slow_truncated_authenticated_tls_body_deadline_and_redacted_error() {
    use std::time::Instant;
    let dir = private_root();
    let backend = MockRelayBackend::new(dir.path()).unwrap();
    let header = backend
        .issue_session(PROJECT, RelayScope::TextApproval, Duration::from_secs(60))
        .unwrap()
        .into_header();
    let relay = relay();
    let addr = relay.local_addr().unwrap();
    let prompt_marker = "synthetic-private-truncated-prompt";
    std::thread::scope(|scope| {
        let server = scope.spawn(|| relay.serve_mock_once(&backend).unwrap());
        let mut peer = client(addr, true, "127.0.0.1", &rustls::version::TLS13);
        while peer.conn.is_handshaking() {
            peer.conn.complete_io(&mut peer.sock).unwrap();
        }
        let start = Instant::now();
        let prefix = zeroize::Zeroizing::new(format!(
            "POST /v1/relay HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nAuthorization: {}\r\nContent-Length: 1024\r\n\r\n{prompt_marker}",
            header.as_str()
        ));
        peer.write_all(prefix.as_bytes()).unwrap();
        peer.flush().unwrap();
        drop(prefix);
        let mut response = Vec::new();
        peer.read_to_end(&mut response).unwrap();
        assert_eq!(server.join().unwrap(), ServeOutcome::Rejected);
        assert!(start.elapsed() >= Duration::from_millis(1500));
        assert!(start.elapsed() < Duration::from_secs(5));
        assert!(response.starts_with(b"HTTP/1.1 400 Bad Request\r\n"));
        assert!(
            !response
                .windows(prompt_marker.len())
                .any(|w| w == prompt_marker.as_bytes())
        );
        assert!(
            !response
                .windows(header.as_str().len())
                .any(|w| w == header.as_str().as_bytes())
        );
    });
    assert!(backend.attempts().unwrap().is_empty());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn tls_scope_separation_replay_and_specialized_catalog_consent_are_real() {
    use rescue_core::{
        relay_https_client::{RelayCatalogReview, RelayClientBearer, RelayEndpointReview},
        relay_protocol::{RelayMockTextStatus, RelayTextConfirmation, RelayTextPreview},
        relay_session::RelayBearer,
    };
    let dir = private_root();
    let backend = MockRelayBackend::new(dir.path()).unwrap();
    let relay = relay();
    let addr = relay.local_addr().unwrap();
    let catalog_header = backend
        .issue_session(PROJECT, RelayScope::CatalogRead, Duration::from_secs(60))
        .unwrap()
        .into_header();
    let catalog_id = "a234567890abcdef1234567890abcdef";
    let make_catalog = || {
        let endpoint = RelayEndpointReview::prepare(addr, "127.0.0.1", CA).unwrap();
        let review =
            RelayCatalogReview::prepare(endpoint, PROJECT, catalog_id, Duration::from_secs(30))
                .unwrap();
        let digest = review.digest().to_owned();
        review
            .confirm(
                &digest,
                RelayClientBearer::new(catalog_header.as_str().to_owned()).unwrap(),
            )
            .unwrap()
    };
    // Cancel wins before socket dispatch, so no server accept is needed.
    let cancelled = make_catalog();
    assert!(cancelled.cancellation().cancel());
    assert!(cancelled.send().is_err());
    assert!(backend.attempts().unwrap().is_empty());
    std::thread::scope(|scope| {
        let server = scope.spawn(|| relay.serve_mock_once(&backend).unwrap());
        assert_eq!(
            make_catalog().send().unwrap().catalog_status(),
            Some(RelayCatalogStatus::MockOnly)
        );
        assert_eq!(server.join().unwrap(), ServeOutcome::Handled);
    });
    let first = backend
        .issue_session(PROJECT, RelayScope::TextApproval, Duration::from_secs(60))
        .unwrap()
        .into_header();
    let other = backend
        .issue_session(PROJECT, RelayScope::TextApproval, Duration::from_secs(60))
        .unwrap()
        .into_header();
    let wrong_project = backend
        .issue_session(
            "other-project",
            RelayScope::TextApproval,
            Duration::from_secs(60),
        )
        .unwrap()
        .into_header();
    let preview = RelayTextPreview::new(
        PROJECT,
        REQUEST,
        "synthetic-model",
        "synthetic-private-text",
        32,
    )
    .unwrap();
    let digest = preview.digest().to_owned();
    let exchange = |header: &str, request: RelayRequest, expect: ServeOutcome| {
        let body = request.encode().unwrap();
        std::thread::scope(|scope| {
            let server = scope.spawn(|| relay.serve_mock_once(&backend).unwrap());
            let mut peer = client(addr, true, "127.0.0.1", &rustls::version::TLS13);
            let wire = zeroize::Zeroizing::new(request_bytes(addr, header, &body));
            peer.write_all(&wire).unwrap();
            peer.flush().unwrap();
            let mut response = Vec::new();
            peer.read_to_end(&mut response).unwrap();
            assert_eq!(server.join().unwrap(), expect);
            for marker in ["synthetic-model", "synthetic-private-text", header] {
                assert!(
                    !response
                        .windows(marker.len())
                        .any(|w| w == marker.as_bytes())
                );
            }
            response
        })
    };
    let response = exchange(
        first.as_str(),
        RelayRequest::TextPreview(preview),
        ServeOutcome::Handled,
    );
    assert!(response.starts_with(b"HTTP/1.1 200 OK\r\n"));
    let operator = RelayBearer::from_header(first.as_str()).unwrap();
    backend
        .approve_retained_text(&operator, PROJECT, REQUEST, &digest)
        .unwrap();
    let confirm = || {
        RelayRequest::TextConfirm(RelayTextConfirmation::new(PROJECT, REQUEST, &digest).unwrap())
    };
    for other_header in [&other, &wrong_project, &catalog_header] {
        let response = exchange(other_header.as_str(), confirm(), ServeOutcome::Rejected);
        assert!(response.starts_with(b"HTTP/1.1 403 Forbidden\r\n"));
    }
    assert_eq!(backend.attempts().unwrap().len(), 1);
    let response = exchange(first.as_str(), confirm(), ServeOutcome::Handled);
    let split = response.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let result = RelayResponse::parse(&response[split..]).unwrap();
    assert_eq!(
        result.mock_text_status(),
        Some(RelayMockTextStatus::MockCompleted)
    );
    assert!(result.mock_usage().is_none());
    let response = exchange(first.as_str(), confirm(), ServeOutcome::Rejected);
    assert!(response.starts_with(b"HTTP/1.1 403 Forbidden\r\n"));
    assert_eq!(backend.attempts().unwrap().len(), 2);
}

#[test]
fn actual_tls_peer_close_and_pipelining_do_not_duplicate_dispatch() {
    let dir = private_root();
    let backend = MockRelayBackend::new(dir.path()).unwrap();
    let header = backend
        .issue_session(PROJECT, RelayScope::CatalogRead, Duration::from_secs(60))
        .unwrap()
        .into_header();
    let relay = relay();
    let addr = relay.local_addr().unwrap();
    let body = RelayRequest::Catalog(RelayCatalogRequest::new(PROJECT, REQUEST).unwrap())
        .encode()
        .unwrap();
    let wire = zeroize::Zeroizing::new(request_bytes(addr, header.as_str(), &body));
    // A peer close midway through authenticated HTTP content is not a request.
    std::thread::scope(|scope| {
        let server = scope.spawn(|| relay.serve_mock_once(&backend).unwrap());
        let mut peer = client(addr, true, "127.0.0.1", &rustls::version::TLS13);
        peer.write_all(&wire[..wire.len() - 1]).unwrap();
        peer.flush().unwrap();
        drop(peer);
        assert_eq!(server.join().unwrap(), ServeOutcome::Rejected);
    });
    assert!(backend.attempts().unwrap().is_empty());
    // A valid request followed by a second complete HTTP request over one
    // TLS connection executes once; the server closes after the first.
    std::thread::scope(|scope| {
        let server = scope.spawn(|| relay.serve_mock_once(&backend).unwrap());
        let mut peer = client(addr, true, "127.0.0.1", &rustls::version::TLS13);
        let mut two = zeroize::Zeroizing::new(Vec::with_capacity(wire.len() * 2));
        two.extend_from_slice(&wire);
        two.extend_from_slice(&wire);
        peer.write_all(&two).unwrap();
        peer.flush().unwrap();
        let mut response = Vec::new();
        peer.read_to_end(&mut response).unwrap();
        assert_eq!(server.join().unwrap(), ServeOutcome::Handled);
        assert_eq!(
            response
                .windows(b"HTTP/1.1".len())
                .filter(|w| *w == b"HTTP/1.1")
                .count(),
            1
        );
    });
    assert_eq!(backend.attempts().unwrap().len(), 1);
}

#[test]
fn pairing_route_is_operator_tls_only_and_invalid_wire_never_echoes_body() {
    use rescue_relay::{LoopbackRelay, OperatorTlsRelay};
    let dir = private_root();
    let operator = OperatorTlsRelay::bind(
        dir.path(),
        CA,
        vec![CertificateDer::from(SERVER.to_vec())],
        key(),
    )
    .unwrap();
    let addr = operator.local_addr().unwrap();
    assert_eq!(addr.ip().to_string(), "127.0.0.1");
    let marker = "synthetic-pairing-private-body";
    let body = format!(r#"{{"version":1,"operation":"pair","project_id":"{marker}"}}"#);
    let wire = format!(
        "POST /v1/pair HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let bad_auth=wire.replace("Connection: close\r\n","Authorization: Bearer 1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef\r\n");
    // Invalid pairing JSON is denied without dispatch; framing/auth/path violations reject earlier.
    for (message, expected) in [
        (wire.clone(), b"HTTP/1.1 403 Forbidden\r\n".as_slice()),
        (bad_auth, b"HTTP/1.1 400 Bad Request\r\n".as_slice()),
        (
            wire.replace("/v1/pair", "/v1/pair?code=fixture"),
            b"HTTP/1.1 400 Bad Request\r\n".as_slice(),
        ),
        (
            wire.replace("/v1/pair", "/v1/approve"),
            b"HTTP/1.1 400 Bad Request\r\n".as_slice(),
        ),
        (
            wire.replace("/v1/pair", "/v1/issue"),
            b"HTTP/1.1 400 Bad Request\r\n".as_slice(),
        ),
        (
            wire.replace("/v1/pair", "/v1/relay"),
            b"HTTP/1.1 400 Bad Request\r\n".as_slice(),
        ),
        (
            wire.replace(
                &format!("Content-Length: {}", body.len()),
                "Content-Length: 16385",
            ),
            b"HTTP/1.1 400 Bad Request\r\n".as_slice(),
        ),
    ] {
        std::thread::scope(|scope| {
            let server = scope.spawn(|| operator.serve_once().unwrap());
            let mut peer = client(addr, true, "127.0.0.1", &rustls::version::TLS13);
            peer.write_all(message.as_bytes()).unwrap();
            peer.flush().unwrap();
            let mut response = Vec::new();
            peer.read_to_end(&mut response).unwrap();
            assert!(response.starts_with(expected));
            assert!(
                !response
                    .windows(marker.len())
                    .any(|w| w == marker.as_bytes())
            );
            assert_eq!(server.join().unwrap().outcome(), ServeOutcome::Rejected);
        });
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    // QA33 legacy TLS and plaintext endpoints cannot accidentally enable pairing.
    let backend = MockRelayBackend::new(dir.path()).unwrap();
    let old_tls = relay();
    let old_addr = old_tls.local_addr().unwrap();
    std::thread::scope(|scope| {
        let server = scope.spawn(|| old_tls.serve_mock_once(&backend).unwrap());
        let mut peer = client(old_addr, true, "127.0.0.1", &rustls::version::TLS13);
        let request = wire.replace(&addr.to_string(), &old_addr.to_string());
        peer.write_all(request.as_bytes()).unwrap();
        peer.flush().unwrap();
        let mut response = Vec::new();
        peer.read_to_end(&mut response).unwrap();
        assert!(response.starts_with(b"HTTP/1.1 400 Bad Request\r\n"));
        assert_eq!(server.join().unwrap(), ServeOutcome::Rejected);
    });
    let plain = LoopbackRelay::bind().unwrap();
    let plain_addr = plain.local_addr().unwrap();
    std::thread::scope(|scope| {
        let server = scope.spawn(|| {
            plain
                .serve_once(|_| panic!("pair route reached plaintext handler"))
                .unwrap()
        });
        let mut peer = socket(plain_addr);
        let request = wire.replace(&addr.to_string(), &plain_addr.to_string());
        peer.write_all(request.as_bytes()).unwrap();
        let mut response = Vec::new();
        peer.read_to_end(&mut response).unwrap();
        assert!(response.starts_with(b"HTTP/1.1 400 Bad Request\r\n"));
        assert_eq!(server.join().unwrap(), ServeOutcome::Rejected);
    });
}

#[test]
fn real_operator_pairing_catalog_replay_and_revoke() {
    let dir = private_root();
    let summary = rescue_relay::exercise_operator_tls_fixture(
        dir.path(),
        CA,
        CertificateDer::from(SERVER.to_vec()),
        key(),
    )
    .unwrap();
    assert_eq!(summary.pairing_responses, 2);
    assert_eq!(summary.catalog_responses, 1);
    assert_eq!(summary.denied_requests, 2);
    assert_eq!(summary.observed_enrollment_actions, 6);
    // No secret authority can be recovered from reopened durable metadata.
    let journal =
        rescue_core::relay_enrollment_journal::RelayEnrollmentJournal::open(dir.path()).unwrap();
    assert_eq!(journal.list().unwrap().len(), 6);
}
#[test]
fn operator_rejects_ca_not_signing_numeric_loopback_leaf() {
    let dir = private_root();
    assert!(
        rescue_relay::OperatorTlsRelay::bind(
            dir.path(),
            WRONG_CA,
            vec![CertificateDer::from(SERVER.to_vec())],
            key()
        )
        .is_err()
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn syntactically_valid_unknown_pair_codes_never_create_durable_history() {
    use rescue_core::relay_pairing_protocol::{PairingCode, PairingRequest};
    let root = private_root();
    let operator = rescue_relay::OperatorTlsRelay::bind(
        root.path(),
        CA,
        vec![CertificateDer::from(SERVER.to_vec())],
        key(),
    )
    .unwrap();
    let addr = operator.local_addr().unwrap();
    for i in 1..=17 {
        let code = "0123456789abcdef0123456789abcdef";
        let body = PairingRequest::new(
            PROJECT,
            &format!("{i:032x}"),
            operator.endpoint_digest(),
            PairingCode::from_transfer(code.to_owned()).unwrap(),
        )
        .unwrap()
        .encode()
        .unwrap();
        std::thread::scope(|scope| {
            let server = scope.spawn(|| operator.serve_once().unwrap());
            let mut peer = client(addr, true, "127.0.0.1", &rustls::version::TLS13);
            let header = format!(
                "POST /v1/pair HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            peer.write_all(header.as_bytes()).unwrap();
            peer.write_all(&body).unwrap();
            peer.flush().unwrap();
            let mut response = Vec::new();
            peer.read_to_end(&mut response).unwrap();
            assert!(response.starts_with(b"HTTP/1.1 403 Forbidden\r\n"));
            assert!(!response.windows(code.len()).any(|w| w == code.as_bytes()));
            let result = server.join().unwrap();
            assert_eq!(result.outcome(), ServeOutcome::Rejected);
            assert!(result.into_revocation().is_none());
        });
    }
    assert!(operator.enrollment_history().unwrap().is_empty());
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
}
