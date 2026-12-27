#![cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
use rescue_core::{
    relay_attempt_journal::RelayAttemptState,
    relay_mock_backend::MockRelayBackend,
    relay_protocol::{
        RelayCatalogRequest, RelayRequest, RelayResponse, RelayTextConfirmation, RelayTextPreview,
    },
    relay_session::{RelayBearer, RelayBearerHeader, RelayScope},
};
use rescue_relay::{LoopbackRelay, ServeOutcome};
use std::{
    io::{Read, Write},
    net::TcpStream,
    thread,
    time::Duration,
};

const PROJECT: &str = "fixture-project";
const CATALOG_ID: &str = "11111111111111111111111111111111";
const TEXT_ID: &str = "22222222222222222222222222222222";

fn exchange(
    relay: &LoopbackRelay,
    backend: &MockRelayBackend,
    header: Option<&str>,
    body: &[u8],
    extra: &str,
) -> (ServeOutcome, Vec<u8>) {
    let addr = relay.local_addr().unwrap();
    thread::scope(|scope| {
        let worker = scope.spawn(|| relay.serve_mock_once(backend).unwrap());
        let mut socket = TcpStream::connect(addr).unwrap();
        write!(socket, "POST /v1/relay HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n", body.len()).unwrap();
        if let Some(header) = header {
            write!(socket, "Authorization: {header}\r\n").unwrap();
        }
        write!(socket, "{extra}\r\n").unwrap();
        let _ = socket.write_all(body);
        let mut raw = Vec::new();
        let _ = socket.read_to_end(&mut raw);
        (worker.join().unwrap(), raw)
    })
}
fn body(raw: &[u8]) -> &[u8] {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    &raw[split + 4..]
}
fn private_dir() -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    dir
}
fn session(backend: &MockRelayBackend, scope: RelayScope) -> RelayBearerHeader {
    backend
        .issue_session(PROJECT, scope, Duration::from_secs(60))
        .unwrap()
        .into_header()
}

#[test]
fn mock_catalog_and_replay_scope_are_enforced_over_real_loopback() {
    let dir = private_dir();
    let backend = MockRelayBackend::new(dir.path()).unwrap();
    let relay = LoopbackRelay::bind().unwrap();
    let header = session(&backend, RelayScope::CatalogRead);
    let wire = RelayRequest::Catalog(RelayCatalogRequest::new(PROJECT, CATALOG_ID).unwrap())
        .encode()
        .unwrap();
    let (result, response) = exchange(&relay, &backend, Some(header.as_str()), &wire, "");
    assert_eq!(result, ServeOutcome::Handled);
    assert!(response.starts_with(b"HTTP/1.1 200 OK"));
    assert!(
        RelayResponse::parse(body(&response))
            .unwrap()
            .catalog_status()
            .is_some()
    );
    let (result, response) = exchange(&relay, &backend, Some(header.as_str()), &wire, "");
    assert_eq!(result, ServeOutcome::Rejected);
    assert!(!response.starts_with(b"HTTP/1.1 200 OK"));
    let wrong_scope = session(&backend, RelayScope::TextApproval);
    assert_eq!(
        exchange(&relay, &backend, Some(wrong_scope.as_str()), &wire, "").0,
        ServeOutcome::Rejected
    );
    let records = backend.attempts().unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].state(), RelayAttemptState::MockCompleted);
}

#[test]
fn mock_text_requires_trusted_local_exact_approval_then_consumes_confirmation() {
    let dir = private_dir();
    let backend = MockRelayBackend::new(dir.path()).unwrap();
    let relay = LoopbackRelay::bind().unwrap();
    let header = session(&backend, RelayScope::TextApproval);
    let preview = RelayTextPreview::new(
        PROJECT,
        TEXT_ID,
        "fixture-model",
        "private fixture prompt",
        32,
    )
    .unwrap();
    let digest = preview.digest().to_owned();
    let wire = RelayRequest::TextPreview(preview).encode().unwrap();
    let (status, response) = exchange(&relay, &backend, Some(header.as_str()), &wire, "");
    assert_eq!(status, ServeOutcome::Handled);
    assert!(
        RelayResponse::parse(body(&response))
            .unwrap()
            .preview_status()
            .is_some()
    );
    assert!(
        !response
            .windows(b"private fixture prompt".len())
            .any(|x| x == b"private fixture prompt")
    );
    let confirm =
        RelayRequest::TextConfirm(RelayTextConfirmation::new(PROJECT, TEXT_ID, &digest).unwrap())
            .encode()
            .unwrap();
    assert_eq!(
        exchange(&relay, &backend, Some(header.as_str()), &confirm, "").0,
        ServeOutcome::Rejected
    );
    let trusted = RelayBearer::from_header(header.as_str()).unwrap();
    backend
        .approve_retained_text(&trusted, PROJECT, TEXT_ID, &digest)
        .unwrap();
    let different_session = session(&backend, RelayScope::TextApproval);
    assert_eq!(
        exchange(
            &relay,
            &backend,
            Some(different_session.as_str()),
            &confirm,
            ""
        )
        .0,
        ServeOutcome::Rejected
    );
    let wrong_digest = RelayRequest::TextConfirm(
        RelayTextConfirmation::new(PROJECT, TEXT_ID, &"a".repeat(64)).unwrap(),
    )
    .encode()
    .unwrap();
    assert_eq!(
        exchange(&relay, &backend, Some(header.as_str()), &wrong_digest, "").0,
        ServeOutcome::Rejected
    );
    assert!(backend.attempts().unwrap().is_empty());
    let (status, response) = exchange(&relay, &backend, Some(header.as_str()), &confirm, "");
    assert_eq!(status, ServeOutcome::Handled);
    assert!(
        RelayResponse::parse(body(&response))
            .unwrap()
            .mock_text_status()
            .is_some()
    );
    assert_eq!(
        exchange(&relay, &backend, Some(header.as_str()), &confirm, "").0,
        ServeOutcome::Rejected
    );
    let records = backend.attempts().unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].state(), RelayAttemptState::MockCompleted);
}

#[test]
fn malformed_missing_duplicate_bearer_unknown_scope_and_oversize_never_dispatch() {
    let dir = private_dir();
    let backend = MockRelayBackend::new(dir.path()).unwrap();
    let relay = LoopbackRelay::bind().unwrap();
    let header = session(&backend, RelayScope::CatalogRead);
    let wire = RelayRequest::Catalog(RelayCatalogRequest::new(PROJECT, CATALOG_ID).unwrap())
        .encode()
        .unwrap();
    let other_dir = private_dir();
    let other_backend = MockRelayBackend::new(other_dir.path()).unwrap();
    let foreign = session(&other_backend, RelayScope::CatalogRead);
    for candidate in [None, Some("Bearer private-fixture"), Some(foreign.as_str())] {
        assert_eq!(
            exchange(&relay, &backend, candidate, &wire, "").0,
            ServeOutcome::Rejected
        );
    }
    let duplicate = zeroize::Zeroizing::new(format!("authorization: {}\r\n", header.as_str()));
    assert_eq!(
        exchange(&relay, &backend, Some(header.as_str()), &wire, &duplicate).0,
        ServeOutcome::Rejected
    );
    assert_eq!(
        exchange(
            &relay,
            &backend,
            Some(header.as_str()),
            b"{\"operation\":\"approve\"}",
            ""
        )
        .0,
        ServeOutcome::Rejected
    );
    assert_eq!(
        exchange(
            &relay,
            &backend,
            Some(header.as_str()),
            &vec![b'x'; rescue_relay::MAX_BODY_BYTES + 1],
            ""
        )
        .0,
        ServeOutcome::Rejected
    );
    assert!(backend.attempts().unwrap().is_empty());
    assert_eq!(
        exchange(&relay, &backend, Some(header.as_str()), &wire, "").0,
        ServeOutcome::Handled
    );
}
