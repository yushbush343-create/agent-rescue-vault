//! Fixed synthetic demo, no environment credentials, user data, provider
//! adapter, external network, or persistent store. Trusted approval is
//! in-process only and never routable over HTTP.
use rescue_core::{
    relay_attempt_journal::{RelayAttemptOperation, RelayAttemptState},
    relay_mock_backend::MockRelayBackend,
    relay_protocol::{
        RelayCatalogRequest, RelayCatalogStatus, RelayMockTextStatus, RelayPreviewStatus,
        RelayRequest, RelayResponse, RelayTextConfirmation, RelayTextPreview,
    },
    relay_session::{RelayBearer, RelayBearerHeader, RelayScope},
};
use rescue_relay::{LoopbackRelay, MAX_BODY_BYTES, MAX_HEADER_BYTES, ServeOutcome};
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    os::unix::fs::PermissionsExt,
    thread,
    time::{Duration, Instant},
};

const PROJECT: &str = "fixture-project";
const CATALOG_ID: &str = "11111111111111111111111111111111";
const TEXT_ID: &str = "22222222222222222222222222222222";
const MODEL: &str = "fixture-model";
const PROMPT: &str = "Synthetic fixture prompt.";
const CAP: u32 = 32;
const MAX_CLIENT_RESPONSE: usize = MAX_HEADER_BYTES + MAX_BODY_BYTES;
const CLIENT_DEADLINE: Duration = Duration::from_secs(5);
type DemoResult<T> = Result<T, &'static str>;

fn remaining(deadline: Instant) -> DemoResult<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or("Local mock demo deadline exceeded")
}

fn write_until(stream: &mut TcpStream, mut bytes: &[u8], deadline: Instant) -> DemoResult<()> {
    while !bytes.is_empty() {
        stream
            .set_write_timeout(Some(remaining(deadline)?))
            .map_err(|_| "Local mock demo socket unavailable")?;
        match stream.write(bytes) {
            Ok(0) => return Err("Local mock demo write incomplete"),
            Ok(n) => bytes = &bytes[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err("Local mock demo write failed"),
        }
    }
    Ok(())
}

fn read_bounded(stream: &mut TcpStream, deadline: Instant) -> DemoResult<Vec<u8>> {
    let mut raw = Vec::new();
    let mut chunk = [0_u8; 1024];
    loop {
        stream
            .set_read_timeout(Some(remaining(deadline)?))
            .map_err(|_| "Local mock demo socket unavailable")?;
        let remaining_bytes = MAX_CLIENT_RESPONSE + 1 - raw.len();
        let read_cap = remaining_bytes.min(chunk.len());
        match stream.read(&mut chunk[..read_cap]) {
            Ok(0) => return Ok(raw),
            Ok(n) => {
                raw.extend_from_slice(&chunk[..n]);
                if raw.len() > MAX_CLIENT_RESPONSE {
                    return Err("Local mock demo response exceeds bound");
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err("Local mock demo read failed"),
        }
    }
}

fn parse_response(raw: &[u8]) -> DemoResult<(u16, &[u8])> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("Local mock demo response framing invalid")?;
    if split + 4 > MAX_HEADER_BYTES {
        return Err("Local mock demo response header exceeds bound");
    }
    let head = std::str::from_utf8(&raw[..split])
        .map_err(|_| "Local mock demo response framing invalid")?;
    let mut lines = head.split("\r\n");
    let status = match lines.next() {
        Some("HTTP/1.1 200 OK") => 200,
        Some("HTTP/1.1 403 Forbidden") => 403,
        _ => return Err("Local mock demo response status unexpected"),
    };
    if lines.next() != Some("Content-Type: application/json") {
        return Err("Local mock demo response type invalid");
    }
    let length: usize = lines
        .next()
        .and_then(|line| line.strip_prefix("Content-Length: "))
        .filter(|s| !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse().ok())
        .ok_or("Local mock demo response length invalid")?;
    let body = &raw[split + 4..];
    if length == 0
        || length > MAX_BODY_BYTES
        || length != body.len()
        || lines.next() != Some("Connection: close")
        || lines.next() != Some("Cache-Control: no-store")
        || lines.next().is_some()
    {
        return Err("Local mock demo response framing invalid");
    }
    Ok((status, body))
}

fn exchange(
    relay: &LoopbackRelay,
    backend: &MockRelayBackend,
    auth: &RelayBearerHeader,
    request: &RelayRequest,
) -> DemoResult<Option<RelayResponse>> {
    let address = relay
        .local_addr()
        .map_err(|_| "Local mock demo listener unavailable")?;
    if address.ip() != SocketAddr::from((Ipv4Addr::LOCALHOST, 0)).ip() || address.port() == 0 {
        return Err("Local mock demo listener not loopback");
    }
    let body = zeroize::Zeroizing::new(
        request
            .encode()
            .map_err(|_| "Local mock demo request invalid")?,
    );
    thread::scope(|scope| {
        let server = scope.spawn(|| relay.serve_mock_once(backend));
        let deadline = Instant::now() + CLIENT_DEADLINE;
        let mut client = TcpStream::connect_timeout(&address, remaining(deadline)?)
            .map_err(|_| "Local mock demo connection failed")?;
        // No authorization in a formatted or logged request buffer. The
        // trusted header wrapper owns the only application-level header copy.
        let header = format!(
            "POST /v1/relay HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nAuthorization: ",
            body.len()
        );
        write_until(&mut client, header.as_bytes(), deadline)?;
        write_until(&mut client, auth.as_str().as_bytes(), deadline)?;
        write_until(&mut client, b"\r\n\r\n", deadline)?;
        write_until(&mut client, &body, deadline)?;
        let raw = read_bounded(&mut client, deadline)?;
        let (status, body) = parse_response(&raw)?;
        let outcome = server
            .join()
            .map_err(|_| "Local mock demo handler failed")?
            .map_err(|_| "Local mock demo transport failed")?;
        match (outcome, status) {
            (ServeOutcome::Handled, 200) => RelayResponse::parse(body)
                .map(Some)
                .map_err(|_| "Local mock demo result invalid"),
            (ServeOutcome::Rejected, 403)
                if body == br#"{"error":"mock relay request denied or unavailable"}"# =>
            {
                Ok(None)
            }
            _ => Err("Local mock demo outcome mismatch"),
        }
    })
}

fn require_response(response: Option<RelayResponse>) -> DemoResult<RelayResponse> {
    response.ok_or("Local mock demo expected a mock response")
}

fn run_fixture(root: &std::path::Path) -> DemoResult<()> {
    let backend = MockRelayBackend::new(root).map_err(|_| "Local mock demo backend unavailable")?;
    let relay = LoopbackRelay::bind().map_err(|_| "Local mock demo listener unavailable")?;
    let catalog_auth = backend
        .issue_session(PROJECT, RelayScope::CatalogRead, Duration::from_secs(60))
        .map_err(|_| "Local mock demo session issue failed")?
        .into_header();
    let catalog = RelayCatalogRequest::new(PROJECT, CATALOG_ID)
        .map_err(|_| "Local mock demo synthetic request invalid")?;
    let catalog_digest = catalog.digest().to_owned();
    let catalog_request = RelayRequest::Catalog(catalog);
    let result = require_response(exchange(&relay, &backend, &catalog_auth, &catalog_request)?)?;
    if result.catalog_status() != Some(RelayCatalogStatus::MockOnly)
        || result.project_id() != PROJECT
        || result.request_id() != CATALOG_ID
        || result.review_digest() != catalog_digest
        || exchange(&relay, &backend, &catalog_auth, &catalog_request)?.is_some()
    {
        return Err("Local mock demo catalog or replay check failed");
    }

    let auth = backend
        .issue_session(PROJECT, RelayScope::TextApproval, Duration::from_secs(60))
        .map_err(|_| "Local mock demo session issue failed")?
        .into_header();
    let preview = RelayTextPreview::new(PROJECT, TEXT_ID, MODEL, PROMPT, CAP)
        .map_err(|_| "Local mock demo synthetic request invalid")?;
    let digest = preview.digest().to_owned();
    let result = require_response(exchange(
        &relay,
        &backend,
        &auth,
        &RelayRequest::TextPreview(preview),
    )?)?;
    let operator = RelayBearer::from_header(auth.as_str())
        .map_err(|_| "Local mock demo session issue failed")?;
    let retained = backend
        .retained_text(&operator, PROJECT, TEXT_ID)
        .map_err(|_| "Local mock demo retained review unavailable")?;
    if retained.project_id() != PROJECT
        || retained.request_id() != TEXT_ID
        || retained.model() != MODEL
        || retained.prompt() != PROMPT
        || retained.max_output_tokens() != CAP
        || retained.digest() != digest
        || !result.matches_preview(&retained)
        || result.preview_status() != Some(RelayPreviewStatus::PreviewOnly)
    {
        return Err("Local mock demo exact synthetic review mismatch");
    }
    let confirmation = RelayRequest::TextConfirm(
        RelayTextConfirmation::new(PROJECT, TEXT_ID, &digest)
            .map_err(|_| "Local mock demo confirmation invalid")?,
    );
    if exchange(&relay, &backend, &auth, &confirmation)?.is_some() {
        return Err("Local mock demo unapproved confirmation was not rejected");
    }
    backend
        .approve_retained_text(&operator, PROJECT, TEXT_ID, &digest)
        .map_err(|_| "Local mock demo trusted synthetic approval failed")?;
    let result = require_response(exchange(&relay, &backend, &auth, &confirmation)?)?;
    if result.mock_text_status() != Some(RelayMockTextStatus::MockCompleted)
        || !result.matches_preview(&retained)
        || result.mock_usage().is_some()
        || exchange(&relay, &backend, &auth, &confirmation)?.is_some()
    {
        return Err("Local mock demo exact confirmation or replay check failed");
    }
    // Re-open the backend with no retained sessions. Verify durable records,
    // not solely the transient wire response or in-memory completion.
    drop(backend);
    let reopened =
        MockRelayBackend::new(root).map_err(|_| "Local mock demo journal reopen failed")?;
    let attempts = reopened
        .attempts()
        .map_err(|_| "Local mock demo journal read failed")?;
    if attempts.len() != 2
        || attempts[0].operation() != RelayAttemptOperation::Catalog
        || attempts[0].request_id() != CATALOG_ID
        || attempts[0].review_digest() != catalog_digest
        || attempts[1].operation() != RelayAttemptOperation::Text
        || attempts[1].request_id() != TEXT_ID
        || attempts[1].review_digest() != digest
        || attempts
            .iter()
            .any(|attempt| attempt.state() != RelayAttemptState::MockCompleted)
    {
        return Err("Local mock demo durable records mismatch");
    }
    Ok(())
}

pub fn run() -> DemoResult<()> {
    let root = tempfile::tempdir().map_err(|_| "Local mock demo temporary fixture unavailable")?;
    std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700))
        .map_err(|_| "Local mock demo private fixture unavailable")?;
    let result = run_fixture(root.path());
    let cleanup = root
        .close()
        .map_err(|_| "Local mock demo fixture cleanup failed");
    cleanup?;
    result?;
    println!("Mock-only local demo");
    println!("Catalog responses: 1");
    println!("Text previews: 1");
    println!("Mock text completions: 1");
    println!("Rejected confirmations/replays: 3");
    println!("Durable mock attempts verified: 2");
    println!("Temporary fixture removed");
    println!("No live provider request, actual usage, or production connection.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{}";

    #[test]
    fn client_rejects_ambiguous_or_incomplete_response_framing() {
        assert_eq!(parse_response(VALID.as_bytes()).unwrap(), (200, &b"{}"[..]));
        for malformed in [
            VALID.replace("Content-Length: 2", "Content-Length: 02"),
            VALID.replace("Content-Length: 2", "Content-Length: +2"),
            VALID.replace(
                "Content-Length: 2",
                "Content-Length: 2\r\nContent-Length: 2",
            ),
            VALID.replace(
                "Content-Length: 2",
                "Content-Length: 2\r\nTransfer-Encoding: chunked",
            ),
            VALID.replace("Content-Length: 2", "Content-Length: 3"),
            VALID.replace("Content-Length: 2", "Content-Length: 9999999"),
            VALID.replace("HTTP/1.1 200 OK", "HTTP/1.1 302 Found"),
            VALID.replace("Content-Type: application/json", "Content-Type: text/html"),
            VALID.replace("Connection: close", "Connection: keep-alive"),
            VALID.replace(
                "Cache-Control: no-store",
                "Location: https://fixture.invalid",
            ),
            VALID.replace("{}", "{}{}"),
            VALID.replace("{}", "{"),
            VALID.replace("\r\n", "\n"),
        ] {
            assert!(parse_response(malformed.as_bytes()).is_err());
        }
    }
}
