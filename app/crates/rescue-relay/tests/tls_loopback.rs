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
