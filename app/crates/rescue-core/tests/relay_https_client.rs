#![cfg(feature = "relay-https-client")]
use rescue_core::relay_https_client::RelayEndpointReview;
#[test]
fn exact_endpoint_review_required() {
    let ca = include_bytes!("../../rescue-relay/tests/fixtures/tls/fixture-ca.der");
    let reviewed =
        RelayEndpointReview::prepare("127.0.0.1:12345".parse().unwrap(), "127.0.0.1", ca).unwrap();
    assert!(reviewed.confirm("wrong").is_err());
    assert!(
        RelayEndpointReview::prepare("0.0.0.0:12345".parse().unwrap(), "127.0.0.1", ca).is_err()
    );
}

use rescue_core::{
    relay_https_client::{RelayCatalogReview, RelayClientBearer},
    relay_protocol::{RelayCatalogRequest, RelayRequest, RelayResponse},
};
use rustls::{
    ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::Arc,
    thread,
    time::Duration,
};

const CA: &[u8] = include_bytes!("../../rescue-relay/tests/fixtures/tls/fixture-ca.der");
const CERT: &[u8] = include_bytes!("../../rescue-relay/tests/fixtures/tls/fixture-server.der");
const KEY: &[u8] = include_bytes!("../../rescue-relay/tests/fixtures/tls/fixture-server-key.der");
const ID: &str = "11111111111111111111111111111111";

fn exchange(name: &str, ca: &[u8], valid: bool) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        socket
            .set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let config = ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(CERT.to_vec())],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(KEY.to_vec())),
        )
        .unwrap();
        let mut tls = ServerConnection::new(Arc::new(config)).unwrap();
        while tls.is_handshaking() {
            if tls.complete_io(&mut socket).is_err() {
                assert!(!valid);
                return;
            }
        }
        assert!(valid);
        let mut stream = StreamOwned::new(tls, socket);
        let mut header = Vec::new();
        while !header.ends_with(b"\r\n\r\n") {
            let mut b = [0];
            stream.read_exact(&mut b).unwrap();
            header.push(b[0]);
            assert!(header.len() < 8192);
        }
        let head = std::str::from_utf8(&header).unwrap();
        assert!(head.starts_with("POST /v1/relay HTTP/1.1\r\n"));
        let len: usize = head
            .lines()
            .find_map(|l| l.strip_prefix("Content-Length: "))
            .unwrap()
            .parse()
            .unwrap();
        let mut body = vec![0; len];
        stream.read_exact(&mut body).unwrap();
        let RelayRequest::Catalog(req) = RelayRequest::parse(&body).unwrap() else {
            panic!("wrong operation")
        };
        let body = RelayResponse::mock_catalog(&req).encode().unwrap();
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",body.len()).unwrap();
        stream.write_all(&body).unwrap();
        stream.conn.send_close_notify();
        stream.flush().unwrap();
    });
    let review = RelayCatalogReview::prepare(
        RelayEndpointReview::prepare(address, name, ca).unwrap(),
        "fixture",
        ID,
        Duration::from_secs(30),
    )
    .unwrap();
    let digest = review.digest().to_owned();
    let bearer = RelayClientBearer::new(format!("Bearer {}", "1".repeat(64))).unwrap();
    let grant = review.confirm(&digest, bearer).unwrap();
    let cancellation = grant.cancellation();
    let response = grant.send();
    assert_eq!(response.is_ok(), valid);
    assert!(!cancellation.cancel());
    worker.join().unwrap();
}
#[test]
fn verified_tls_fixture_and_wrong_san() {
    exchange("127.0.0.1", CA, true);
    exchange("localhost", CA, false);
    exchange(
        "127.0.0.1",
        include_bytes!("../../rescue-relay/tests/fixtures/tls/fixture-unrelated-ca.der"),
        false,
    );
}

#[test]
fn catalog_review_expiry_cancel_and_echo_deny_before_connect() {
    use rescue_core::relay_https_client::RelayClientError;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let prepare = |project: &str, ttl: Duration| {
        RelayCatalogReview::prepare(
            RelayEndpointReview::prepare(address, "127.0.0.1", CA).unwrap(),
            project,
            ID,
            ttl,
        )
        .unwrap()
    };
    let bearer = || RelayClientBearer::new(format!("Bearer {}", "1".repeat(64))).unwrap();
    let review = prepare("fixture", Duration::from_secs(30));
    let old = review.digest().to_owned();
    drop(review);
    let review = prepare("fixture", Duration::from_secs(30));
    assert_ne!(review.digest(), old);
    assert!(matches!(
        review.confirm(&old, bearer()),
        Err(RelayClientError::ReviewMismatch)
    ));
    let review = prepare("fixture", Duration::from_secs(30));
    let digest = review.digest().to_owned();
    let grant = review.confirm(&digest, bearer()).unwrap();
    assert!(grant.cancellation().cancel());
    assert!(matches!(grant.send(), Err(RelayClientError::Cancelled)));
    let review = prepare("fixture", Duration::from_millis(1));
    let digest = review.digest().to_owned();
    thread::sleep(Duration::from_millis(10));
    assert!(matches!(
        review.confirm(&digest, bearer()),
        Err(RelayClientError::Expired)
    ));
    let review = prepare("fixture", Duration::from_millis(100));
    let digest = review.digest().to_owned();
    let grant = review.confirm(&digest, bearer()).unwrap();
    thread::sleep(Duration::from_millis(150));
    assert!(matches!(grant.send(), Err(RelayClientError::Expired)));
    let endpoint = RelayEndpointReview::prepare(address, "127.0.0.1", CA).unwrap();
    let digest = endpoint.digest().to_owned();
    let request = RelayRequest::Catalog(RelayCatalogRequest::new(&"1".repeat(64), ID).unwrap());
    assert!(matches!(
        endpoint.confirm(&digest).unwrap().send(bearer(), &request),
        Err(RelayClientError::CredentialEcho)
    ));
    let review = prepare(&"1".repeat(64), Duration::from_secs(30));
    let digest = review.digest().to_owned();
    assert!(matches!(
        review.confirm(&digest, bearer()),
        Err(RelayClientError::CredentialEcho)
    ));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
