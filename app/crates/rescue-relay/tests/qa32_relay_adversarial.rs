#![cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
use rescue_core::{
    relay_attempt_journal::RelayAttemptState,
    relay_mock_backend::MockRelayBackend,
    relay_protocol::{RelayRequest, RelayResponse, RelayTextConfirmation, RelayTextPreview},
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
fn revoked_or_expired_approval_never_transfers_and_spent_id_survives_backend_restart() {
    use rescue_core::relay_protocol::RelayMockTextStatus;
    let dir = private_dir();
    let relay = LoopbackRelay::bind().unwrap();
    let backend = MockRelayBackend::new(dir.path()).unwrap();
    let first = session(&backend, RelayScope::TextApproval);
    let prompt = "PRIVATE_SYNTHETIC_PROMPT_CANARY";
    let make_preview =
        || RelayTextPreview::new(PROJECT, TEXT_ID, "fixture-model", prompt, 32).unwrap();
    let digest = make_preview().digest().to_owned();
    let preview_wire = RelayRequest::TextPreview(make_preview()).encode().unwrap();
    let confirm_wire =
        RelayRequest::TextConfirm(RelayTextConfirmation::new(PROJECT, TEXT_ID, &digest).unwrap())
            .encode()
            .unwrap();
    let preview = exchange(&relay, &backend, Some(first.as_str()), &preview_wire, "");
    assert_eq!(preview.0, ServeOutcome::Handled);
    let first_bearer = RelayBearer::from_header(first.as_str()).unwrap();
    backend
        .approve_retained_text(&first_bearer, PROJECT, TEXT_ID, &digest)
        .unwrap();
    backend
        .revoke_session(&first_bearer, PROJECT, RelayScope::TextApproval)
        .unwrap();
    assert!(
        backend
            .retained_text(&first_bearer, PROJECT, TEXT_ID)
            .is_err()
    );
    assert_eq!(
        exchange(&relay, &backend, Some(first.as_str()), &confirm_wire, "").0,
        ServeOutcome::Rejected
    );
    assert!(backend.attempts().unwrap().is_empty());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    // A new same-project session cannot reuse the cancelled preview ID.
    // A new exact request ID requires its own preview and operator approval.
    let second = session(&backend, RelayScope::TextApproval);
    assert_eq!(
        exchange(&relay, &backend, Some(second.as_str()), &preview_wire, "").0,
        ServeOutcome::Rejected
    );
    assert_eq!(
        exchange(&relay, &backend, Some(second.as_str()), &confirm_wire, "").0,
        ServeOutcome::Rejected
    );
    let new_id = "44444444444444444444444444444444";
    let new_preview = RelayTextPreview::new(PROJECT, new_id, "fixture-model", prompt, 32).unwrap();
    let digest = new_preview.digest().to_owned();
    let preview_wire = RelayRequest::TextPreview(new_preview).encode().unwrap();
    let confirm_wire =
        RelayRequest::TextConfirm(RelayTextConfirmation::new(PROJECT, new_id, &digest).unwrap())
            .encode()
            .unwrap();
    assert_eq!(
        exchange(&relay, &backend, Some(second.as_str()), &preview_wire, "").0,
        ServeOutcome::Handled
    );
    assert_eq!(
        exchange(&relay, &backend, Some(second.as_str()), &confirm_wire, "").0,
        ServeOutcome::Rejected
    );
    let second_bearer = RelayBearer::from_header(second.as_str()).unwrap();
    assert!(
        backend
            .approve_retained_text(&first_bearer, PROJECT, new_id, &digest)
            .is_err()
    );
    backend
        .approve_retained_text(&second_bearer, PROJECT, new_id, &digest)
        .unwrap();
    let third = session(&backend, RelayScope::TextApproval);
    assert_eq!(
        exchange(&relay, &backend, Some(third.as_str()), &confirm_wire, "").0,
        ServeOutcome::Rejected
    );
    assert!(backend.attempts().unwrap().is_empty());

    let (status, response) = exchange(&relay, &backend, Some(second.as_str()), &confirm_wire, "");
    assert_eq!(status, ServeOutcome::Handled);
    let result = RelayResponse::parse(body(&response)).unwrap();
    assert_eq!(
        result.mock_text_status(),
        Some(RelayMockTextStatus::MockCompleted)
    );
    assert!(result.mock_usage().is_none());
    let records = backend.attempts().unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].state(), RelayAttemptState::MockCompleted);
    assert_eq!(records[0].request_id(), new_id);
    // Response omits the raw prompt and bearer. Its bounded project scope
    // is intentional; durable journal omits project/model labels as well,
    // retaining scoped digest and opaque request ID.
    assert!(!String::from_utf8_lossy(&response).contains(prompt));
    assert!(!String::from_utf8_lossy(&response).contains(second.as_str()));
    let file = dir.path().join(".relay-attempts.json");
    let bytes = std::fs::read(&file).unwrap();
    let raw = String::from_utf8_lossy(&bytes);
    for marker in [
        prompt,
        "fixture-model",
        PROJECT,
        first.as_str(),
        second.as_str(),
        third.as_str(),
    ] {
        assert!(!raw.contains(marker));
    }
    for header in [&first, &second, &third] {
        assert!(!raw.contains(header.as_str().strip_prefix("Bearer ").unwrap()));
    }
    drop(backend);
    let restarted = MockRelayBackend::new(dir.path()).unwrap();
    assert_eq!(
        exchange(&relay, &restarted, Some(second.as_str()), &confirm_wire, "").0,
        ServeOutcome::Rejected
    );
    let fresh = session(&restarted, RelayScope::TextApproval);
    assert_eq!(
        exchange(&relay, &restarted, Some(fresh.as_str()), &preview_wire, "").0,
        ServeOutcome::Rejected
    );
    assert_eq!(
        exchange(&relay, &restarted, Some(fresh.as_str()), &confirm_wire, "").0,
        ServeOutcome::Rejected
    );
    assert_eq!(restarted.attempts().unwrap(), records);
    assert_eq!(std::fs::read(&file).unwrap(), bytes);

    // Preapprove a separate live preview, then let the server-owned
    // monotonic TTL expire before its first confirmation; no request sent.
    let short = restarted
        .issue_session(PROJECT, RelayScope::TextApproval, Duration::from_secs(1))
        .unwrap();
    let other_id = "33333333333333333333333333333333";
    let other = RelayTextPreview::new(PROJECT, other_id, "fixture-model", prompt, 32).unwrap();
    let other_digest = other.digest().to_owned();
    restarted
        .handle(&short, RelayRequest::TextPreview(other))
        .unwrap();
    restarted
        .approve_retained_text(&short, PROJECT, other_id, &other_digest)
        .unwrap();
    let expired = short.into_header();
    let other_confirm = RelayRequest::TextConfirm(
        RelayTextConfirmation::new(PROJECT, other_id, &other_digest).unwrap(),
    )
    .encode()
    .unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    assert_eq!(
        exchange(
            &relay,
            &restarted,
            Some(expired.as_str()),
            &other_confirm,
            ""
        )
        .0,
        ServeOutcome::Rejected
    );
    assert_eq!(restarted.attempts().unwrap(), records);
    let expired_preview = RelayRequest::TextPreview(
        RelayTextPreview::new(PROJECT, other_id, "fixture-model", prompt, 32).unwrap(),
    )
    .encode()
    .unwrap();
    assert_eq!(
        exchange(
            &relay,
            &restarted,
            Some(fresh.as_str()),
            &expired_preview,
            ""
        )
        .0,
        ServeOutcome::Rejected
    );
    assert_eq!(restarted.attempts().unwrap(), records);
}

#[test]
fn malformed_confirmation_never_consumes_exact_trusted_approval() {
    let dir = private_dir();
    let backend = MockRelayBackend::new(dir.path()).unwrap();
    let relay = LoopbackRelay::bind().unwrap();
    let header = session(&backend, RelayScope::TextApproval);
    let preview = RelayTextPreview::new(
        PROJECT,
        TEXT_ID,
        "fixture-model",
        "PRIVATE_PROMPT_CANARY",
        32,
    )
    .unwrap();
    let digest = preview.digest().to_owned();
    let wire = RelayRequest::TextPreview(preview).encode().unwrap();
    assert_eq!(
        exchange(&relay, &backend, Some(header.as_str()), &wire, "").0,
        ServeOutcome::Handled
    );
    let bearer = RelayBearer::from_header(header.as_str()).unwrap();
    backend
        .approve_retained_text(&bearer, PROJECT, TEXT_ID, &digest)
        .unwrap();
    let exact =
        RelayRequest::TextConfirm(RelayTextConfirmation::new(PROJECT, TEXT_ID, &digest).unwrap())
            .encode()
            .unwrap();
    let str_exact = std::str::from_utf8(&exact).unwrap();
    // Strict schema forbids user assertion of approval, extra field or
    // duplicate digest; trailing JSON cannot become a second operation.
    let add_flag = format!("{},\"approved\":true}}", &str_exact[..str_exact.len() - 1]);
    let duplicate = format!(
        "{},\"review_digest\":\"{}\"}}",
        &str_exact[..str_exact.len() - 1],
        digest
    );
    let trailing = [exact.as_slice(), b"{}"].concat();
    for malformed in [
        add_flag.as_bytes(),
        duplicate.as_bytes(),
        trailing.as_slice(),
    ] {
        let (status, response) = exchange(&relay, &backend, Some(header.as_str()), malformed, "");
        assert_eq!(status, ServeOutcome::Rejected);
        assert!(!String::from_utf8_lossy(&response).contains(&digest));
        assert!(backend.attempts().unwrap().is_empty());
    }
    assert_eq!(
        exchange(&relay, &backend, Some(header.as_str()), &exact, "").0,
        ServeOutcome::Handled
    );
    assert_eq!(backend.attempts().unwrap().len(), 1);
}
