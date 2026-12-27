//! Fixed synthetic local TLS fixture, not a public endpoint/provider request.
//! The caller must supply explicit synthetic TLS test material; no private
//! key or fixture is embedded in the application. Only reviewed mock
//! statuses and counts leave this function, never session/prompt/digests.
use crate::{ServeOutcome, TlsLoopbackRelay};
use rescue_core::{
    relay_attempt_journal::{RelayAttemptOperation, RelayAttemptState},
    relay_https_client::{RelayClientBearer, RelayClientError, RelayEndpointReview},
    relay_mock_backend::MockRelayBackend,
    relay_protocol::{
        RelayCatalogRequest, RelayCatalogStatus, RelayMockTextStatus, RelayPreviewStatus,
        RelayRequest, RelayResponse, RelayTextConfirmation, RelayTextPreview,
    },
    relay_session::{RelayBearer, RelayBearerHeader, RelayScope},
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use std::{path::Path, thread, time::Duration};
const PROJECT: &str = "tls-fixture-project";
const CATALOG_ID: &str = "11111111111111111111111111111111";
const TEXT_ID: &str = "22222222222222222222222222222222";
const REVOKED_ID: &str = "33333333333333333333333333333333";
const MODEL: &str = "fixture-model";
const PROMPT: &str = "Synthetic exact TLS fixture prompt.\r\n";
const CAP: u32 = 32;
type DemoResult<T> = Result<T, &'static str>;

/// Non-secret synthetic counts only. Does not report account connectivity,
/// real usage, cost, provider inference or production identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TlsMockSummary {
    pub catalog_responses: usize,
    pub previews: usize,
    pub mock_completions: usize,
    pub rejected_requests: usize,
    pub durable_mock_attempts: usize,
}

fn exchange(
    relay: &TlsLoopbackRelay,
    backend: &MockRelayBackend,
    auth: &RelayBearerHeader,
    request: &RelayRequest,
    ca_der: &[u8],
) -> DemoResult<Option<RelayResponse>> {
    let address = relay
        .local_addr()
        .map_err(|_| "TLS mock listener unavailable")?;
    if address.ip() != std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST) || address.port() == 0 {
        return Err("TLS mock listener is not numeric loopback");
    }
    let review = RelayEndpointReview::prepare(address, "127.0.0.1", ca_der)
        .map_err(|_| "TLS mock endpoint review invalid")?;
    let digest = review.digest().to_owned();
    // Fixed fixture authorizes precisely the supplied synthetic local CA/IP
    // for one exchange; it does not approve a user or production endpoint.
    let approved = review
        .confirm(&digest)
        .map_err(|_| "TLS mock endpoint review mismatch")?;
    let bearer =
        RelayClientBearer::new(auth.as_str().to_owned()).map_err(|_| "TLS mock bearer invalid")?;
    thread::scope(|scope| {
        let server = scope.spawn(|| relay.serve_mock_once(backend));
        let response = approved.send(bearer, request);
        let outcome = server
            .join()
            .map_err(|_| "TLS mock handler failed")?
            .map_err(|_| "TLS mock transport failed")?;
        match (outcome, response) {
            (ServeOutcome::Handled, Ok(response)) => Ok(Some(response)),
            (ServeOutcome::Rejected, Err(RelayClientError::Response)) => Ok(None),
            _ => Err("TLS mock client/server outcome mismatch"),
        }
    })
}
fn required(response: Option<RelayResponse>) -> DemoResult<RelayResponse> {
    response.ok_or("TLS mock response expected")
}
fn denied(response: Option<RelayResponse>) -> DemoResult<()> {
    if response.is_some() {
        Err("TLS mock denial expected")
    } else {
        Ok(())
    }
}

/// Exercise exact trusted synthetic approval over actual reviewed HTTPS.
/// Root must be an existing owner-only disposable fixture directory. No
/// external network, real provider, account credential, or environment key.
pub fn exercise_tls_mock_fixture(
    root: &Path,
    ca_der: &[u8],
    certificate: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
) -> DemoResult<TlsMockSummary> {
    let backend = MockRelayBackend::new(root).map_err(|_| "TLS mock backend unavailable")?;
    let relay = TlsLoopbackRelay::bind(vec![certificate], key)
        .map_err(|_| "TLS mock certificate/listener invalid")?;
    let issue = |scope| {
        backend
            .issue_session(PROJECT, scope, Duration::from_secs(60))
            .map(|b| b.into_header())
            .map_err(|_| "TLS mock issue failed")
    };
    let catalog_auth = issue(RelayScope::CatalogRead)?;
    let catalog =
        RelayCatalogRequest::new(PROJECT, CATALOG_ID).map_err(|_| "TLS mock request invalid")?;
    let catalog_digest = catalog.digest().to_owned();
    let catalog = RelayRequest::Catalog(catalog);
    let response = required(exchange(&relay, &backend, &catalog_auth, &catalog, ca_der)?)?;
    if response.catalog_status() != Some(RelayCatalogStatus::MockOnly)
        || response.review_digest() != catalog_digest
    {
        return Err("TLS mock catalog mismatch");
    }
    denied(exchange(&relay, &backend, &catalog_auth, &catalog, ca_der)?)?;

    let auth = issue(RelayScope::TextApproval)?;
    let preview = RelayTextPreview::new(PROJECT, TEXT_ID, MODEL, PROMPT, CAP)
        .map_err(|_| "TLS mock preview invalid")?;
    let digest = preview.digest().to_owned();
    let response = required(exchange(
        &relay,
        &backend,
        &auth,
        &RelayRequest::TextPreview(preview),
        ca_der,
    )?)?;
    let operator =
        RelayBearer::from_header(auth.as_str()).map_err(|_| "TLS mock operator unavailable")?;
    let retained = backend
        .retained_text(&operator, PROJECT, TEXT_ID)
        .map_err(|_| "TLS mock retained review unavailable")?;
    if retained.project_id() != PROJECT
        || retained.request_id() != TEXT_ID
        || retained.model() != MODEL
        || retained.prompt() != PROMPT
        || retained.max_output_tokens() != CAP
        || retained.digest() != digest
        || !response.matches_preview(&retained)
        || response.preview_status() != Some(RelayPreviewStatus::PreviewOnly)
    {
        return Err("TLS mock retained preview mismatch");
    }
    let confirmation = RelayRequest::TextConfirm(
        RelayTextConfirmation::new(PROJECT, TEXT_ID, &digest)
            .map_err(|_| "TLS mock confirmation invalid")?,
    );
    denied(exchange(&relay, &backend, &auth, &confirmation, ca_der)?)?;
    backend
        .approve_retained_text(&operator, PROJECT, TEXT_ID, &digest)
        .map_err(|_| "TLS mock trusted fixture approval failed")?;
    let response = required(exchange(&relay, &backend, &auth, &confirmation, ca_der)?)?;
    if response.mock_text_status() != Some(RelayMockTextStatus::MockCompleted)
        || !response.matches_preview(&retained)
        || response.mock_usage().is_some()
    {
        return Err("TLS mock completion mismatch");
    }
    denied(exchange(&relay, &backend, &auth, &confirmation, ca_der)?)?;
    backend
        .revoke_session(&operator, PROJECT, RelayScope::TextApproval)
        .map_err(|_| "TLS mock revoke failed")?;
    let fresh_preview = RelayRequest::TextPreview(
        RelayTextPreview::new(PROJECT, REVOKED_ID, MODEL, PROMPT, CAP)
            .map_err(|_| "TLS mock request invalid")?,
    );
    denied(exchange(&relay, &backend, &auth, &fresh_preview, ca_der)?)?;

    drop(backend);
    // Same disposable root, no retained session or consent survives restart.
    let reopened = MockRelayBackend::new(root).map_err(|_| "TLS mock journal reopen failed")?;
    let attempts = reopened
        .attempts()
        .map_err(|_| "TLS mock journal read failed")?;
    if attempts.len() != 2
        || attempts[0].operation() != RelayAttemptOperation::Catalog
        || attempts[0].request_id() != CATALOG_ID
        || attempts[0].review_digest() != catalog_digest
        || attempts[1].operation() != RelayAttemptOperation::Text
        || attempts[1].request_id() != TEXT_ID
        || attempts[1].review_digest() != digest
        || attempts
            .iter()
            .any(|a| a.state() != RelayAttemptState::MockCompleted)
    {
        return Err("TLS mock durable records mismatch");
    }
    // Fresh scoped bearer cannot replay the durable consumed catalog ID.
    let reopened_auth = reopened
        .issue_session(PROJECT, RelayScope::CatalogRead, Duration::from_secs(60))
        .map_err(|_| "TLS mock restart issue failed")?
        .into_header();
    denied(exchange(
        &relay,
        &reopened,
        &reopened_auth,
        &catalog,
        ca_der,
    )?)?;
    if reopened
        .attempts()
        .map_err(|_| "TLS mock journal read failed")?
        .len()
        != 2
    {
        return Err("TLS mock durable replay mismatch");
    }
    Ok(TlsMockSummary {
        catalog_responses: 1,
        previews: 1,
        mock_completions: 1,
        rejected_requests: 5,
        durable_mock_attempts: 2,
    })
}
