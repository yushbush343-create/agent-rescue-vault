#![cfg(feature = "relay-pairing-client")]
use rescue_core::{
    relay_https_client::{
        RelayClientError, RelayEndpointReview, RelayEnrollmentConfig, RelayPairingReview,
    },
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
fn reviewed_fixture(
    addr: std::net::SocketAddr,
    project: &str,
    ttl: Duration,
) -> Result<RelayPairingReview, RelayClientError> {
    // Synthetic test operator independently computes its expected fingerprint.
    let expected = RelayEndpointReview::prepare(addr, "127.0.0.1", CA)?
        .digest()
        .to_owned();
    RelayEnrollmentConfig::prepare(addr, "127.0.0.1", CA, project)?
        .review(&expected, project)?
        .prepare_pairing(ID, code(), ttl)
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
    assert!(PairingRequest::new("sk-fixture", ID, &backend, code()).is_err());
    assert!(
        PairingResponse::new(
            "sk-fixture",
            ID,
            &backend,
            format!("Bearer {}", "4".repeat(64)),
            60
        )
        .is_err()
    );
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
    let build = |project: &str| reviewed_fixture(addr, project, Duration::from_secs(30));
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
            if mode == 3 { 1 } else { 60 },
        )
        .unwrap();
        assert_eq!(req.into_code().into_transfer().as_str(), CODE);
        let body = resp.encode().unwrap();
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",body.len()).unwrap();
        stream.write_all(&body).unwrap();
        stream.conn.send_close_notify();
        stream.flush().unwrap();
    });
    let review = reviewed_fixture(addr, "fixture", Duration::from_secs(30)).unwrap();
    let digest = review.digest().to_owned();
    let result = review.confirm(&digest).unwrap().send();
    if matches!(mode, 1 | 2) {
        assert!(matches!(result, Err(RelayClientError::Response)));
        worker.join().unwrap();
        return;
    }
    let session = result.unwrap();
    assert_eq!(session.project_id(), "fixture");
    assert!(session.remaining() <= Duration::from_secs(60));
    if mode == 3 {
        thread::sleep(Duration::from_millis(1100));
        assert!(matches!(
            session.review_fresh_catalog(Duration::from_secs(30)),
            Err(RelayClientError::Expired)
        ));
    } else if mode == 4 {
        session.disconnect();
    } else {
        let catalog = session
            .review_fresh_catalog(Duration::from_secs(30))
            .unwrap();
        assert_eq!(catalog.project_id(), "fixture");
        assert_eq!(catalog.request_id().len(), 32);
        assert_ne!(catalog.request_id(), ID);
        assert!(catalog.remaining() <= Duration::from_secs(30));
        assert!(matches!(
            catalog.confirm(&"a".repeat(64)),
            Err(RelayClientError::ReviewMismatch)
        ));
    }
    worker.join().unwrap();
}

#[test]
fn actual_synthetic_tls_pairing_returns_only_scoped_session_and_rejects_echo_or_wrong_binding() {
    for mode in 0..5 {
        actual_pairing(mode);
    }
}

#[test]
fn independently_reviewed_enrollment_rejects_wrong_fingerprint_and_project() {
    let address = "127.0.0.1:12345".parse().unwrap();
    let expected = RelayEndpointReview::prepare(address, "127.0.0.1", CA)
        .unwrap()
        .digest()
        .to_owned();
    assert!(RelayEnrollmentConfig::prepare(address, "127.0.0.1", CA, "sk-fixture").is_err());
    let build = || RelayEnrollmentConfig::prepare(address, "127.0.0.1", CA, "fixture").unwrap();
    assert!(matches!(
        build().review(&"a".repeat(64), "fixture"),
        Err(RelayClientError::ReviewMismatch)
    ));
    assert!(matches!(
        build().review(&expected, "other"),
        Err(RelayClientError::ReviewMismatch)
    ));
    let review = build()
        .review(&expected, "fixture")
        .unwrap()
        .prepare_pairing(ID, code(), Duration::from_secs(30))
        .unwrap();
    assert_eq!(review.endpoint().digest(), expected);
    assert_eq!(review.project_id(), "fixture");
}

#[test]
fn enrollment_metadata_round_trip_has_no_self_approval_and_strict_bounds() {
    use rescue_core::relay_https_client::{MAX_ENROLLMENT_METADATA_BYTES, RelayEnrollmentMetadata};
    let address = "127.0.0.1:12345".parse().unwrap();
    let expected = RelayEndpointReview::prepare(address, "127.0.0.1", CA)
        .unwrap()
        .digest()
        .to_owned();
    let metadata = RelayEnrollmentMetadata::new(address, "127.0.0.1", CA, "fixture").unwrap();
    let bytes = metadata.encode().unwrap();
    let raw = std::str::from_utf8(&bytes).unwrap();
    assert!(!raw.contains(&expected));
    assert!(
        !raw.contains("pairing_code") && !raw.contains("bearer") && !raw.contains("provider_key")
    );
    let imported = || {
        RelayEnrollmentMetadata::parse(&bytes)
            .unwrap()
            .into_config()
            .unwrap()
    };
    assert!(matches!(
        imported().review(&"a".repeat(64), "fixture"),
        Err(RelayClientError::ReviewMismatch)
    ));
    assert!(matches!(
        imported().review(&expected, "other"),
        Err(RelayClientError::ReviewMismatch)
    ));
    assert!(imported().review(&expected, "fixture").is_ok());
    for bad in [
        raw.replace("\"version\":1", "\"version\":1,\"version\":1"),
        raw.replace("\"version\":1", "\"version\":2"),
        raw.replace(
            "\"version\":1",
            "\"version\":1,\"expected_endpoint_digest\":\"fake\"",
        ),
        raw.replace(
            "\"version\":1",
            "\"version\":1,\"pairing_code\":\"fixture\"",
        ),
        raw.replace("\"version\":1", "\"version\":1,\"bearer\":\"fixture\""),
        raw.replace(
            "\"version\":1",
            "\"version\":1,\"provider_key\":\"fixture\"",
        ),
        raw.replace("127.0.0.1:12345", "localhost:12345"),
        raw.replace("fixture", "sk-fixture"),
        raw.replace(
            "\"server_name\":\"127.0.0.1\"",
            "\"server_name\":\"sk-fixture.example\"",
        ),
    ] {
        assert!(RelayEnrollmentMetadata::parse(bad.as_bytes()).is_err());
    }
    assert!(
        RelayEnrollmentMetadata::parse(&vec![b' '; MAX_ENROLLMENT_METADATA_BYTES + 1]).is_err()
    );
    let mut json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    for malformed in [
        "0".to_owned(),
        "00".to_owned(),
        "FF".to_owned(),
        "0".repeat(32770),
    ] {
        json["ca_der_hex"] = serde_json::Value::String(malformed);
        assert!(RelayEnrollmentMetadata::parse(&serde_json::to_vec(&json).unwrap()).is_err());
    }
}
