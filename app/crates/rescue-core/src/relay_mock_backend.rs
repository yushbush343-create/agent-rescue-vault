//! Host-only deterministic mock router. It never calls a provider, creates a
//! tool, opens a connection, persists a prompt, or claims actual usage.
//! Ephemeral previews expire/prune on subsequent activity or backend drop;
//! this is not a guarantee of immediate memory erasure. Trusted
//! local session issuance and exact preview approval are separate from the
//! untrusted wire handler and must never be routed through HTTP.

use crate::{
    relay_attempt_journal::{RelayAttempt, RelayAttemptJournal, RelayAttemptOperation},
    relay_protocol::{
        RelayMockTextStatus, RelayProtocolError, RelayRequest, RelayResponse, RelayTextPreview,
        catalog_review_digest,
    },
    relay_session::{
        RelayBearer, RelayScope, RelaySessionBinding, RelaySessionError, RelaySessionRegistry,
    },
};
use std::{
    collections::HashMap,
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};
use thiserror::Error;

pub const MAX_RETAINED_RELAY_PREVIEWS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum MockRelayError {
    #[error("relay session rejected")]
    Session(#[from] RelaySessionError),
    #[error("relay protocol rejected")]
    Protocol(#[from] RelayProtocolError),
    #[error("relay request already retained or spent")]
    ReplayDenied,
    #[error("matching retained preview and trusted approval required")]
    ApprovalRequired,
    #[error("relay preview capacity reached")]
    Capacity,
    #[error("relay mock backend unavailable")]
    Unavailable,
    #[error("relay attempt journal unavailable; no new mock dispatch")]
    Journal,
}

/// Sealed in-process mock completion, never constructible from wire metadata.
/// Only created after durable reservation plus exact deterministic mock result.
pub(crate) struct RelayMockCompletion {
    request_id: String,
    review_digest: String,
    operation: RelayAttemptOperation,
}
impl RelayMockCompletion {
    pub(crate) fn request_id(&self) -> &str {
        &self.request_id
    }
    pub(crate) fn review_digest(&self) -> &str {
        &self.review_digest
    }
    pub(crate) fn operation(&self) -> RelayAttemptOperation {
        self.operation
    }
    pub(crate) fn status(&self) -> RelayMockTextStatus {
        RelayMockTextStatus::MockCompleted
    }
}

#[cfg(test)]
#[allow(dead_code)]
pub(crate) fn fixture_mock_completion(
    request_id: &str,
    review_digest: &str,
    operation: RelayAttemptOperation,
) -> RelayMockCompletion {
    RelayMockCompletion {
        request_id: request_id.into(),
        review_digest: review_digest.into(),
        operation,
    }
}

struct Retained {
    binding: RelaySessionBinding,
    expires: Instant,
    // None is a spent in-memory tombstone. Never retain prompt after consume.
    preview: Option<RelayTextPreview>,
}

/// Own only on a trusted host. Sessions and prompt previews live in memory;
/// the durable journal contains request metadata only. No provider connector.
pub struct MockRelayBackend {
    sessions: RelaySessionRegistry,
    journal: RelayAttemptJournal,
    retained: Mutex<HashMap<String, Retained>>,
}
impl MockRelayBackend {
    pub fn new(root: impl AsRef<Path>) -> Result<Self, MockRelayError> {
        let journal = RelayAttemptJournal::new(root);
        journal.list().map_err(|_| MockRelayError::Journal)?;
        Ok(Self {
            sessions: RelaySessionRegistry::new()?,
            journal,
            retained: Mutex::new(HashMap::new()),
        })
    }

    /// Trusted local operator only. Do not expose over HTTP.
    pub fn issue_session(
        &self,
        project_id: &str,
        scope: RelayScope,
        ttl: Duration,
    ) -> Result<RelayBearer, MockRelayError> {
        // Apply the pure protocol's exact project label policy at issuance.
        catalog_review_digest(project_id, "10000000000000000000000000000000")?;
        self.prune()?;
        Ok(self.sessions.issue(project_id, scope, ttl)?)
    }

    fn prune(&self) -> Result<(), MockRelayError> {
        let now = Instant::now();
        self.retained
            .lock()
            .map_err(|_| MockRelayError::Unavailable)?
            .retain(|_, entry| now < entry.expires);
        Ok(())
    }

    /// Trusted operator cancellation of a session, also releasing retained
    /// prompt state linked to this exact live session and scope.
    pub fn revoke_session(
        &self,
        bearer: &RelayBearer,
        project_id: &str,
        scope: RelayScope,
    ) -> Result<(), MockRelayError> {
        self.prune()?;
        let mut entries = self
            .retained
            .lock()
            .map_err(|_| MockRelayError::Unavailable)?;
        let binding = self.sessions.binding_for(bearer, project_id, scope)?;
        self.sessions.revoke(bearer)?;
        entries.retain(|_, entry| entry.binding != binding);
        Ok(())
    }

    /// Trusted local read of the exact retained prompt for independent review.
    /// Do not expose over HTTP; the returned copy is ephemeral.
    pub fn retained_text(
        &self,
        bearer: &RelayBearer,
        project_id: &str,
        request_id: &str,
    ) -> Result<RelayTextPreview, MockRelayError> {
        self.prune()?;
        let binding = self
            .sessions
            .binding_for(bearer, project_id, RelayScope::TextApproval)?;
        let entries = self
            .retained
            .lock()
            .map_err(|_| MockRelayError::Unavailable)?;
        let preview = entries
            .get(request_id)
            .filter(|entry| entry.binding == binding && Instant::now() < entry.expires)
            .and_then(|entry| entry.preview.as_ref())
            .filter(|preview| preview.project_id() == project_id)
            .ok_or(MockRelayError::ApprovalRequired)?;
        Ok(RelayTextPreview::new(
            preview.project_id(),
            preview.request_id(),
            preview.model(),
            preview.prompt(),
            preview.max_output_tokens(),
        )?)
    }

    /// Trusted local operator only, after inspecting retained_text and
    /// explicitly approving the full exact digest. No wire operation calls this.
    pub fn approve_retained_text(
        &self,
        bearer: &RelayBearer,
        project_id: &str,
        request_id: &str,
        review_digest: &str,
    ) -> Result<(), MockRelayError> {
        self.prune()?;
        let binding = self
            .sessions
            .binding_for(bearer, project_id, RelayScope::TextApproval)?;
        let entries = self
            .retained
            .lock()
            .map_err(|_| MockRelayError::Unavailable)?;
        let preview = entries
            .get(request_id)
            .filter(|entry| entry.binding == binding && Instant::now() < entry.expires)
            .and_then(|entry| entry.preview.as_ref())
            .filter(|preview| {
                preview.project_id() == project_id && preview.digest() == review_digest
            })
            .ok_or(MockRelayError::ApprovalRequired)?;
        self.sessions.approve_text(
            bearer,
            preview.project_id(),
            preview.request_id(),
            preview.digest(),
        )?;
        Ok(())
    }

    /// Historical metadata only for trusted operator inspection.
    pub fn attempts(&self) -> Result<Vec<RelayAttempt>, MockRelayError> {
        self.journal.list().map_err(|_| MockRelayError::Journal)
    }

    /// Handle an already strictly decoded untrusted message. Neither preview
    /// nor wire confirmation can create a trusted operator approval.
    pub fn handle(
        &self,
        bearer: &RelayBearer,
        request: RelayRequest,
    ) -> Result<RelayResponse, MockRelayError> {
        self.prune()?;
        match request {
            RelayRequest::Catalog(request) => {
                let auth = {
                    let entries = self
                        .retained
                        .lock()
                        .map_err(|_| MockRelayError::Unavailable)?;
                    self.sessions.validate_scope(
                        bearer,
                        request.project_id(),
                        RelayScope::CatalogRead,
                    )?;
                    if entries.contains_key(request.request_id()) {
                        return Err(MockRelayError::ReplayDenied);
                    }
                    let grant = self.sessions.consume_catalog(
                        bearer,
                        request.project_id(),
                        request.request_id(),
                    )?;
                    self.journal
                        .reserve(grant)
                        .map_err(|_| MockRelayError::Journal)?
                };
                self.journal
                    .check_reserved(&auth)
                    .map_err(|_| MockRelayError::Journal)?;
                let result = RelayResponse::mock_catalog(&request);
                let evidence = RelayMockCompletion {
                    request_id: request.request_id().into(),
                    review_digest: request.digest().into(),
                    operation: RelayAttemptOperation::Catalog,
                };
                self.journal
                    .finish_mock(auth, &evidence)
                    .map_err(|_| MockRelayError::Journal)?;
                Ok(result)
            }
            RelayRequest::TextPreview(preview) => {
                let mut entries = self
                    .retained
                    .lock()
                    .map_err(|_| MockRelayError::Unavailable)?;
                let (binding, expires) = self.sessions.binding_for_with_deadline(
                    bearer,
                    preview.project_id(),
                    RelayScope::TextApproval,
                )?;
                // Hold retention lock across read-only replay check to exclude
                // concurrent local catalog reservation using the same ID.
                if self
                    .journal
                    .list()
                    .map_err(|_| MockRelayError::Journal)?
                    .iter()
                    .any(|attempt| attempt.request_id() == preview.request_id())
                {
                    return Err(MockRelayError::ReplayDenied);
                }
                if entries.contains_key(preview.request_id()) {
                    return Err(MockRelayError::ReplayDenied);
                }
                if entries.len() >= MAX_RETAINED_RELAY_PREVIEWS {
                    return Err(MockRelayError::Capacity);
                }
                if Instant::now() >= expires {
                    return Err(MockRelayError::ApprovalRequired);
                }
                let result = RelayResponse::text_preview(&preview);
                entries.insert(
                    preview.request_id().into(),
                    Retained {
                        binding,
                        expires,
                        preview: Some(preview),
                    },
                );
                Ok(result)
            }
            RelayRequest::TextConfirm(confirmation) => {
                let binding = self.sessions.binding_for(
                    bearer,
                    confirmation.project_id(),
                    RelayScope::TextApproval,
                )?;
                let (grant, preview) = {
                    let mut entries = self
                        .retained
                        .lock()
                        .map_err(|_| MockRelayError::Unavailable)?;
                    let entry = entries
                        .get_mut(confirmation.request_id())
                        .filter(|entry| entry.binding == binding && Instant::now() < entry.expires)
                        .ok_or(MockRelayError::ApprovalRequired)?;
                    let preview = entry
                        .preview
                        .as_ref()
                        .filter(|preview| confirmation.matches_preview(preview))
                        .ok_or(MockRelayError::ApprovalRequired)?;
                    let grant = self.sessions.consume_text(
                        bearer,
                        preview.project_id(),
                        preview.request_id(),
                        preview.digest(),
                    )?;
                    // Clear retained prompt before attempting durable reservation.
                    // A spent grant is never automatically restored after failure.
                    let preview = entry
                        .preview
                        .take()
                        .ok_or(MockRelayError::ApprovalRequired)?;
                    (grant, preview)
                };
                let auth = self
                    .journal
                    .reserve(grant)
                    .map_err(|_| MockRelayError::Journal)?;
                self.journal
                    .check_reserved(&auth)
                    .map_err(|_| MockRelayError::Journal)?;
                let result = RelayResponse::mock_text_result(
                    &preview,
                    &confirmation,
                    RelayMockTextStatus::MockCompleted,
                    None,
                )?;
                let evidence = RelayMockCompletion {
                    request_id: preview.request_id().into(),
                    review_digest: preview.digest().into(),
                    operation: RelayAttemptOperation::Text,
                };
                self.journal
                    .finish_mock(auth, &evidence)
                    .map_err(|_| MockRelayError::Journal)?;
                Ok(result)
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{
        relay_attempt_journal::RelayAttemptState,
        relay_protocol::{
            RelayCatalogRequest, RelayCatalogStatus, RelayPreviewStatus, RelayTextConfirmation,
        },
    };
    use std::fs;
    const PROJECT: &str = "fixture-project";
    const PROMPT: &str = "private synthetic prompt\r\n";
    const ID: &str = "1234567890abcdef1234567890abcdef";
    fn root() -> tempfile::TempDir {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        dir
    }
    fn text(id: &str) -> RelayTextPreview {
        RelayTextPreview::new(PROJECT, id, "mock-model", PROMPT, 32).unwrap()
    }
    fn confirmation(id: &str, digest: &str) -> RelayRequest {
        RelayRequest::TextConfirm(RelayTextConfirmation::new(PROJECT, id, digest).unwrap())
    }
    fn issue(backend: &MockRelayBackend, scope: RelayScope) -> RelayBearer {
        backend
            .issue_session(PROJECT, scope, Duration::from_secs(60))
            .unwrap()
    }
    #[test]
    fn exact_trusted_operator_approval_before_durable_mock_only_result() {
        let dir = root();
        let backend = MockRelayBackend::new(dir.path()).unwrap();
        let bearer = issue(&backend, RelayScope::TextApproval);
        let other = issue(&backend, RelayScope::TextApproval);
        let preview = text(ID);
        let digest = preview.digest().to_owned();
        assert!(backend.handle(&bearer, confirmation(ID, &digest)).is_err());
        let result = backend
            .handle(&bearer, RelayRequest::TextPreview(preview))
            .unwrap();
        assert_eq!(
            result.preview_status(),
            Some(RelayPreviewStatus::PreviewOnly)
        );
        assert!(backend.attempts().unwrap().is_empty());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        assert!(backend.handle(&bearer, confirmation(ID, &digest)).is_err());
        assert!(
            backend
                .handle(&other, RelayRequest::TextPreview(text(ID)))
                .is_err()
        );
        assert!(backend.retained_text(&other, PROJECT, ID).is_err());
        assert!(
            backend
                .approve_retained_text(&other, PROJECT, ID, &digest)
                .is_err()
        );
        assert!(
            backend
                .approve_retained_text(&bearer, PROJECT, ID, &"a".repeat(64))
                .is_err()
        );
        let retained = backend.retained_text(&bearer, PROJECT, ID).unwrap();
        assert_eq!(retained.prompt(), PROMPT);
        assert_eq!(retained.digest(), digest);
        backend
            .approve_retained_text(&bearer, PROJECT, ID, &digest)
            .unwrap();
        assert!(backend.handle(&other, confirmation(ID, &digest)).is_err());
        assert!(
            backend
                .handle(&bearer, confirmation(ID, &"a".repeat(64)))
                .is_err()
        );
        assert!(backend.attempts().unwrap().is_empty());
        let result = backend.handle(&bearer, confirmation(ID, &digest)).unwrap();
        assert_eq!(
            result.mock_text_status(),
            Some(RelayMockTextStatus::MockCompleted)
        );
        assert!(result.mock_usage().is_none());
        assert_eq!(result.review_digest(), digest);
        assert!(backend.retained_text(&bearer, PROJECT, ID).is_err());
        assert!(backend.handle(&bearer, confirmation(ID, &digest)).is_err());
        assert!(
            backend
                .handle(&other, RelayRequest::TextPreview(text(ID)))
                .is_err()
        );
        let attempts = backend.attempts().unwrap();
        assert_eq!(attempts.len(), 1);
        assert_eq!(attempts[0].state(), RelayAttemptState::MockCompleted);
        assert_eq!(attempts[0].operation(), RelayAttemptOperation::Text);
        assert_eq!(attempts[0].review_digest(), digest);
        for entry in fs::read_dir(dir.path()).unwrap() {
            let path = entry.unwrap().path();
            if path.is_file() {
                let bytes = fs::read(path).unwrap();
                assert!(!bytes.windows(PROMPT.len()).any(|s| s == PROMPT.as_bytes()));
                assert!(
                    !bytes
                        .windows(PROJECT.len())
                        .any(|s| s == PROJECT.as_bytes())
                );
            }
        }
    }
    #[test]
    fn catalog_scope_replay_and_cross_operation_id_collision_fail_closed() {
        let dir = root();
        let backend = MockRelayBackend::new(dir.path()).unwrap();
        let catalog = issue(&backend, RelayScope::CatalogRead);
        let text_bearer = issue(&backend, RelayScope::TextApproval);
        assert!(
            backend
                .handle(&catalog, RelayRequest::TextPreview(text(ID)))
                .is_err()
        );
        let request = || RelayRequest::Catalog(RelayCatalogRequest::new(PROJECT, ID).unwrap());
        assert!(backend.handle(&text_bearer, request()).is_err());
        backend
            .handle(&text_bearer, RelayRequest::TextPreview(text(ID)))
            .unwrap();
        assert!(backend.handle(&catalog, request()).is_err());
        assert!(backend.attempts().unwrap().is_empty());
        backend
            .revoke_session(&text_bearer, PROJECT, RelayScope::TextApproval)
            .unwrap();
        assert!(backend.retained.lock().unwrap().is_empty());
        let response = backend.handle(&catalog, request()).unwrap();
        assert_eq!(
            response.catalog_status(),
            Some(RelayCatalogStatus::MockOnly)
        );
        assert!(backend.handle(&catalog, request()).is_err());
        assert_eq!(
            backend.attempts().unwrap()[0].state(),
            RelayAttemptState::MockCompleted
        );
        drop(backend);
        let reopened = MockRelayBackend::new(dir.path()).unwrap();
        let new = issue(&reopened, RelayScope::CatalogRead);
        assert!(reopened.handle(&new, request()).is_err());
        assert_eq!(reopened.attempts().unwrap().len(), 1);
    }
    #[test]
    fn concurrent_exact_confirmation_consumes_only_one_mock_grant() {
        let dir = root();
        let backend = MockRelayBackend::new(dir.path()).unwrap();
        let bearer = issue(&backend, RelayScope::TextApproval);
        let preview = text(ID);
        let digest = preview.digest().to_owned();
        backend
            .handle(&bearer, RelayRequest::TextPreview(preview))
            .unwrap();
        backend
            .approve_retained_text(&bearer, PROJECT, ID, &digest)
            .unwrap();
        let gate = std::sync::Barrier::new(2);
        let accepted = std::thread::scope(|scope| {
            let run = || {
                gate.wait();
                backend.handle(&bearer, confirmation(ID, &digest)).is_ok()
            };
            let a = scope.spawn(run);
            let b = scope.spawn(run);
            usize::from(a.join().unwrap()) + usize::from(b.join().unwrap())
        });
        assert_eq!(accepted, 1);
        assert_eq!(backend.attempts().unwrap().len(), 1);
        assert_eq!(
            backend.attempts().unwrap()[0].state(),
            RelayAttemptState::MockCompleted
        );
    }

    #[test]
    fn bounded_retention_expires_or_clears_on_revocation() {
        let dir = root();
        let backend = MockRelayBackend::new(dir.path()).unwrap();
        let bearer = issue(&backend, RelayScope::TextApproval);
        for n in 1..=MAX_RETAINED_RELAY_PREVIEWS {
            backend
                .handle(
                    &bearer,
                    RelayRequest::TextPreview(text(&format!("{n:032x}"))),
                )
                .unwrap();
        }
        assert_eq!(
            backend
                .handle(
                    &bearer,
                    RelayRequest::TextPreview(text(&format!(
                        "{:032x}",
                        MAX_RETAINED_RELAY_PREVIEWS + 1
                    )))
                )
                .err(),
            Some(MockRelayError::Capacity)
        );
        backend
            .revoke_session(&bearer, PROJECT, RelayScope::TextApproval)
            .unwrap();
        assert!(backend.retained.lock().unwrap().is_empty());
        let short = backend
            .issue_session(
                PROJECT,
                RelayScope::TextApproval,
                Duration::from_millis(250),
            )
            .unwrap();
        backend
            .handle(&short, RelayRequest::TextPreview(text(ID)))
            .unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(backend.retained_text(&short, PROJECT, ID).is_err());
        assert!(backend.retained.lock().unwrap().is_empty());
        assert!(backend.attempts().unwrap().is_empty());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
