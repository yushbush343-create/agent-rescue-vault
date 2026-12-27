#![cfg(feature = "relay-pairing-client")]
use rescue_core::{
    relay_https_client::{RelayClientError, RelayEndpointReview, RelayPairingReview},
    relay_pairing_protocol::{PairingCode, PairingRequest, PairingResponse},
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
const CODE: &str = "22222222222222222222222222222222";
fn code() -> PairingCode {
    PairingCode::from_transfer(CODE.into()).unwrap()
}
#[test]
fn strict_pairing_wire_metadata_and_echo_validation() {
    let backend = "3".repeat(64);
    let req = PairingRequest::new("fixture", ID, &backend, code()).unwrap();
    let bytes = req.encode().unwrap();
    let parsed = PairingRequest::parse(&bytes).unwrap();
    assert_eq!(parsed.project_id(), "fixture");
    assert_eq!(parsed.request_id(), ID);
    assert_eq!(parsed.backend_digest(), backend);
    assert_eq!(parsed.into_code().into_transfer().as_str(), CODE);
    assert!(PairingRequest::new(CODE, ID, &backend, code()).is_err());
    let raw = std::str::from_utf8(&bytes).unwrap();
    for bad in [
        raw.replace("\"version\":1", "\"version\":1,\"version\":1"),
        raw.replace("\"pair\"", "\"catalog\""),
        raw.replace("\"version\":1", "\"version\":1,\"scope\":\"text\""),
    ] {
        assert!(PairingRequest::parse(bad.as_bytes()).is_err());
    }
    let response = PairingResponse::new(
        "fixture",
        ID,
        &backend,
        format!("Bearer {}", "4".repeat(64)),
        60,
    )
    .unwrap();
    let bytes = response.encode().unwrap();
    let raw = std::str::from_utf8(&bytes).unwrap();
    assert!(!raw.contains(CODE));
    assert!(
        PairingResponse::parse(raw.replace("catalog_read", "text_approval").as_bytes()).is_err()
    );
    assert!(
        PairingResponse::parse(
            raw.replace("\"ttl_seconds\":60", "\"ttl_seconds\":121")
                .as_bytes()
        )
        .is_err()
    );
}
#[test]
fn pairing_review_cancel_stale_and_echo_before_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let build = |project: &str| {
        RelayPairingReview::prepare(
            RelayEndpointReview::prepare(addr, "127.0.0.1", CA).unwrap(),
            project,
            ID,
            code(),
            Duration::from_secs(30),
        )
    };
    assert!(build(CODE).is_err());
    let review = build("fixture").unwrap();
    let digest = review.digest().to_owned();
    let other = build("fixture").unwrap();
    assert_ne!(other.digest(), digest);
    assert!(matches!(
        other.confirm(&digest),
        Err(RelayClientError::ReviewMismatch)
    ));
    let grant = review.confirm(&digest).unwrap();
    assert!(grant.cancellation().cancel());
    assert!(matches!(grant.send(), Err(RelayClientError::Cancelled)));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
fn actual_pairing(mode: u8) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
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
        let mut stream = StreamOwned::new(ServerConnection::new(Arc::new(config)).unwrap(), socket);
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let mut b = [0];
            stream.read_exact(&mut b).unwrap();
            head.push(b[0]);
            assert!(head.len() < 8192);
        }
        let head = std::str::from_utf8(&head).unwrap();
        assert!(head.starts_with("POST /v1/pair HTTP/1.1\r\n"));
        assert!(!head.contains("Authorization"));
        let len: usize = head
            .lines()
            .find_map(|l| l.strip_prefix("Content-Length: "))
            .unwrap()
            .parse()
            .unwrap();
        let mut body = vec![0; len];
        stream.read_exact(&mut body).unwrap();
        let req = PairingRequest::parse(&body).unwrap();
        let resp = PairingResponse::new(
            req.project_id(),
            req.request_id(),
            if mode == 1 {
                "3333333333333333333333333333333333333333333333333333333333333333"
            } else {
                req.backend_digest()
            },
            format!(
                "Bearer {}",
                if mode == 2 {
                    format!("{CODE}{CODE}")
                } else {
                    "4".repeat(64)
                }
            ),
            60,
        )
        .unwrap();
        assert_eq!(req.into_code().into_transfer().as_str(), CODE);
        let body = resp.encode().unwrap();
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",body.len()).unwrap();
        stream.write_all(&body).unwrap();
        stream.conn.send_close_notify();
        stream.flush().unwrap();
    });
    let review = RelayPairingReview::prepare(
        RelayEndpointReview::prepare(addr, "127.0.0.1", CA).unwrap(),
        "fixture",
        ID,
        code(),
        Duration::from_secs(30),
    )
    .unwrap();
    let digest = review.digest().to_owned();
    let result = review.confirm(&digest).unwrap().send();
    if mode != 0 {
        assert!(matches!(
            result,
            Err(RelayClientError::Response | RelayClientError::CredentialEcho)
        ));
        worker.join().unwrap();
        return;
    }
    let session = result.unwrap();
    assert_eq!(session.project_id(), "fixture");
    assert!(session.remaining() <= Duration::from_secs(60));
    let (catalog, bearer) = session
        .prepare_catalog("55555555555555555555555555555555", Duration::from_secs(30))
        .unwrap();
    assert_eq!(catalog.project_id(), "fixture");
    assert!(catalog.validate_bearer_for_review(&bearer).is_ok());
    worker.join().unwrap();
}

#[test]
fn actual_synthetic_tls_pairing_returns_only_scoped_session_and_rejects_echo_or_wrong_binding() {
    for mode in 0..3 {
        actual_pairing(mode);
    }
}
