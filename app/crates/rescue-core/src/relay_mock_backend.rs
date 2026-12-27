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
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use thiserror::Error;

pub const MAX_RETAINED_RELAY_PREVIEWS: usize = 64;
/// Bounded process-lifetime replay IDs, without prompts. No preview IDs
/// are reused after expiry/revocation. Restart loses never-dispatched
/// preview IDs; durable attempts remain journal-protected.
pub const MAX_SEEN_RELAY_PREVIEW_IDS: usize = 4096;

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

struct RetentionState {
    entries: HashMap<String, Retained>,
    seen_preview_ids: HashSet<String>,
}
struct Retained {
    binding: RelaySessionBinding,
    expires: Instant,
    // Never retain prompt after consume; seen_preview_ids keeps the ID.
    preview: Option<RelayTextPreview>,
}

/// Own only on a trusted host. Sessions and prompt previews live in memory;
/// the durable journal contains request metadata only. No provider connector.
pub struct MockRelayBackend {
    sessions: Arc<RelaySessionRegistry>,
    journal: RelayAttemptJournal,
    retained: Mutex<RetentionState>,
}
impl MockRelayBackend {
    pub fn new(root: impl AsRef<Path>) -> Result<Self, MockRelayError> {
        let journal = RelayAttemptJournal::open_bound(root).map_err(|_| MockRelayError::Journal)?;
        journal.list().map_err(|_| MockRelayError::Journal)?;
        Ok(Self {
            sessions: Arc::new(RelaySessionRegistry::new()?),
            journal,
            retained: Mutex::new(RetentionState {
                entries: HashMap::new(),
                seen_preview_ids: HashSet::new(),
            }),
        })
    }

    /// Trusted operator provisioning only. The supplied backend identity
    /// must be derived from the exact configured TLS endpoint; a client
    /// assertion is never accepted here. Pairing mints into this backend's
    /// actual session registry without exposing generic registry authority.
    #[cfg(feature = "relay-pairing")]
    pub fn pairing_registry(
        &self,
        backend_digest: &str,
    ) -> Result<crate::relay_pairing::RelayPairingRegistry, MockRelayError> {
        crate::relay_pairing::RelayPairingRegistry::new(backend_digest, Arc::clone(&self.sessions))
            .map_err(|_| MockRelayError::Unavailable)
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
            .entries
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
        entries.entries.retain(|_, entry| entry.binding != binding);
        Ok(())
    }

    fn reject_bearer_echo(
        &self,
        bearer: &RelayBearer,
        fields: &[&str],
    ) -> Result<(), MockRelayError> {
        for text in fields {
            if bearer.contains_presented_value(text) || self.sessions.contains_live_bearer(text)? {
                return Err(MockRelayError::Protocol(RelayProtocolError::CredentialLike));
            }
        }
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
            .entries
            .get(request_id)
            .filter(|entry| entry.binding == binding && Instant::now() < entry.expires)
            .and_then(|entry| entry.preview.as_ref())
            .filter(|preview| preview.project_id() == project_id)
            .ok_or(MockRelayError::ApprovalRequired)?;
        self.reject_bearer_echo(
            bearer,
            &[preview.project_id(), preview.model(), preview.prompt()],
        )?;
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
            .entries
            .get(request_id)
            .filter(|entry| entry.binding == binding && Instant::now() < entry.expires)
            .and_then(|entry| entry.preview.as_ref())
            .filter(|preview| {
                preview.project_id() == project_id && preview.digest() == review_digest
            })
            .ok_or(MockRelayError::ApprovalRequired)?;
        self.reject_bearer_echo(
            bearer,
            &[
                preview.project_id(),
                preview.model(),
                preview.prompt(),
                preview.digest(),
            ],
        )?;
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
        // Authenticate scope before any registry-wide echo checks. Wire
        // callers cannot probe live membership using an invalid session.
        let (project, scope, fields): (&str, RelayScope, Vec<&str>) = match &request {
            RelayRequest::Catalog(request) => (
                request.project_id(),
                RelayScope::CatalogRead,
                vec![request.project_id()],
            ),
            RelayRequest::TextPreview(preview) => (
                preview.project_id(),
                RelayScope::TextApproval,
                vec![preview.project_id(), preview.model(), preview.prompt()],
            ),
            RelayRequest::TextConfirm(confirmation) => (
                confirmation.project_id(),
                RelayScope::TextApproval,
                vec![confirmation.project_id(), confirmation.review_digest()],
            ),
        };
        self.sessions.validate_scope(bearer, project, scope)?;
        self.reject_bearer_echo(bearer, &fields)?;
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
                    if entries.seen_preview_ids.contains(request.request_id()) {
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
                if entries.seen_preview_ids.contains(preview.request_id()) {
                    return Err(MockRelayError::ReplayDenied);
                }
                if entries.entries.len() >= MAX_RETAINED_RELAY_PREVIEWS
                    || entries.seen_preview_ids.len() >= MAX_SEEN_RELAY_PREVIEW_IDS
                {
                    return Err(MockRelayError::Capacity);
                }
                if Instant::now() >= expires {
                    return Err(MockRelayError::ApprovalRequired);
                }
                let result = RelayResponse::text_preview(&preview);
                entries.seen_preview_ids.insert(preview.request_id().into());
                entries.entries.insert(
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
                        .entries
                        .get_mut(confirmation.request_id())
                        .filter(|entry| entry.binding == binding && Instant::now() < entry.expires)
                        .ok_or(MockRelayError::ApprovalRequired)?;
                    let preview = entry
                        .preview
                        .as_ref()
                        .filter(|preview| confirmation.matches_preview(preview))
                        .ok_or(MockRelayError::ApprovalRequired)?;
                    self.reject_bearer_echo(
                        bearer,
                        &[
                            preview.project_id(),
                            preview.model(),
                            preview.prompt(),
                            preview.digest(),
                        ],
                    )?;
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
                    entries.entries.remove(confirmation.request_id());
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
    fn other_live_session_bearer_in_model_or_prompt_never_retained() {
        let dir = root();
        let backend = MockRelayBackend::new(dir.path()).unwrap();
        let text_bearer = issue(&backend, RelayScope::TextApproval);
        let other = issue(&backend, RelayScope::CatalogRead).into_header();
        let token = other.as_str().strip_prefix("Bearer ").unwrap();
        let embedded =
            zeroize::Zeroizing::new(format!("private {} content", token.to_ascii_uppercase()));
        let preview = RelayTextPreview::new(PROJECT, ID, "mock-model", &embedded, 32).unwrap();
        assert!(matches!(
            backend.handle(&text_bearer, RelayRequest::TextPreview(preview)),
            Err(MockRelayError::Protocol(RelayProtocolError::CredentialLike))
        ));
        let preview = RelayTextPreview::new(PROJECT, ID, token, PROMPT, 32).unwrap();
        assert!(matches!(
            backend.handle(&text_bearer, RelayRequest::TextPreview(preview)),
            Err(MockRelayError::Protocol(RelayProtocolError::CredentialLike))
        ));
        assert!(backend.retained_text(&text_bearer, PROJECT, ID).is_err());
        assert!(backend.attempts().unwrap().is_empty());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        let normal = backend
            .handle(&text_bearer, RelayRequest::TextPreview(text(ID)))
            .unwrap();
        assert_eq!(
            normal.preview_status(),
            Some(RelayPreviewStatus::PreviewOnly)
        );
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
        assert!(backend.retained.lock().unwrap().entries.is_empty());
        assert!(backend.handle(&catalog, request()).is_err());
        let fresh_request = || {
            RelayRequest::Catalog(
                RelayCatalogRequest::new(PROJECT, "2234567890abcdef1234567890abcdef").unwrap(),
            )
        };
        let response = backend.handle(&catalog, fresh_request()).unwrap();
        assert_eq!(
            response.catalog_status(),
            Some(RelayCatalogStatus::MockOnly)
        );
        assert!(backend.handle(&catalog, fresh_request()).is_err());
        assert_eq!(
            backend.attempts().unwrap()[0].state(),
            RelayAttemptState::MockCompleted
        );
        drop(backend);
        let reopened = MockRelayBackend::new(dir.path()).unwrap();
        let new = issue(&reopened, RelayScope::CatalogRead);
        assert!(reopened.handle(&new, fresh_request()).is_err());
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
    fn expired_and_revoked_preview_ids_never_reenter_process_scope() {
        let dir = root();
        let backend = MockRelayBackend::new(dir.path()).unwrap();
        let first = issue(&backend, RelayScope::TextApproval);
        backend
            .handle(&first, RelayRequest::TextPreview(text(ID)))
            .unwrap();
        backend
            .revoke_session(&first, PROJECT, RelayScope::TextApproval)
            .unwrap();
        let next = issue(&backend, RelayScope::TextApproval);
        assert!(
            backend
                .handle(&next, RelayRequest::TextPreview(text(ID)))
                .is_err()
        );
        let catalog = issue(&backend, RelayScope::CatalogRead);
        assert!(
            backend
                .handle(
                    &catalog,
                    RelayRequest::Catalog(RelayCatalogRequest::new(PROJECT, ID).unwrap())
                )
                .is_err()
        );
        assert!(backend.attempts().unwrap().is_empty());
    }

    #[test]
    fn replacing_live_journal_root_after_consent_never_dispatches_mock() {
        use std::os::unix::fs::PermissionsExt;
        let parent = root();
        let path = parent.path().join("current");
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        let backend = MockRelayBackend::new(&path).unwrap();
        let bearer = issue(&backend, RelayScope::TextApproval);
        let preview = text(ID);
        let digest = preview.digest().to_owned();
        backend
            .handle(&bearer, RelayRequest::TextPreview(preview))
            .unwrap();
        backend
            .approve_retained_text(&bearer, PROJECT, ID, &digest)
            .unwrap();
        fs::rename(&path, parent.path().join("original")).unwrap();
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(
            backend.handle(&bearer, confirmation(ID, &digest)).err(),
            Some(MockRelayError::Journal)
        );
        assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
        assert_eq!(
            fs::read_dir(parent.path().join("original"))
                .unwrap()
                .count(),
            0
        );
        assert!(backend.handle(&bearer, confirmation(ID, &digest)).is_err());
    }
    #[test]
    fn presented_bearer_echo_is_rejected_before_retaining_or_journaling() {
        let dir = root();
        let backend = MockRelayBackend::new(dir.path()).unwrap();
        let header = issue(&backend, RelayScope::TextApproval).into_header();
        let bearer = RelayBearer::from_header(header.as_str()).unwrap();
        let encoded = header.as_str().strip_prefix("Bearer ").unwrap();
        for value in [encoded.to_owned(), encoded.to_ascii_uppercase()] {
            let preview = RelayTextPreview::new(
                PROJECT,
                ID,
                "mock-model",
                &format!("prefix {value} suffix"),
                32,
            )
            .unwrap();
            assert_eq!(
                backend
                    .handle(&bearer, RelayRequest::TextPreview(preview))
                    .err(),
                Some(MockRelayError::Protocol(RelayProtocolError::CredentialLike))
            );
        }
        let model = RelayTextPreview::new(PROJECT, ID, encoded, PROMPT, 32).unwrap();
        assert!(
            backend
                .handle(&bearer, RelayRequest::TextPreview(model))
                .is_err()
        );
        assert!(backend.retained.lock().unwrap().entries.is_empty());
        assert!(backend.retained.lock().unwrap().seen_preview_ids.is_empty());
        assert!(backend.attempts().unwrap().is_empty());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn concurrent_catalog_and_text_preview_share_one_global_request_id() {
        let dir = root();
        let backend = MockRelayBackend::new(dir.path()).unwrap();
        let catalog = issue(&backend, RelayScope::CatalogRead);
        let text_bearer = issue(&backend, RelayScope::TextApproval);
        let gate = std::sync::Barrier::new(2);
        let (catalog_result, preview_result) = std::thread::scope(|scope| {
            let a = scope.spawn(|| {
                gate.wait();
                backend
                    .handle(
                        &catalog,
                        RelayRequest::Catalog(RelayCatalogRequest::new(PROJECT, ID).unwrap()),
                    )
                    .is_ok()
            });
            let b = scope.spawn(|| {
                gate.wait();
                backend
                    .handle(&text_bearer, RelayRequest::TextPreview(text(ID)))
                    .is_ok()
            });
            (a.join().unwrap(), b.join().unwrap())
        });
        assert_ne!(catalog_result, preview_result);
        assert_eq!(
            backend.attempts().unwrap().len(),
            usize::from(catalog_result)
        );
    }
    #[test]
    fn revoke_and_confirm_race_respects_consuming_grant_boundary() {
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
        let (confirmed, revoked) = std::thread::scope(|scope| {
            let a = scope.spawn(|| {
                gate.wait();
                backend.handle(&bearer, confirmation(ID, &digest)).is_ok()
            });
            let b = scope.spawn(|| {
                gate.wait();
                backend
                    .revoke_session(&bearer, PROJECT, RelayScope::TextApproval)
                    .is_ok()
            });
            (a.join().unwrap(), b.join().unwrap())
        });
        assert!(revoked);
        assert_eq!(backend.attempts().unwrap().len(), usize::from(confirmed));
        assert!(backend.handle(&bearer, confirmation(ID, &digest)).is_err());
        assert!(backend.retained.lock().unwrap().entries.is_empty());
    }

    #[test]
    fn journal_tamper_after_preview_and_consent_never_returns_mock_success() {
        let dir = root();
        let backend = MockRelayBackend::new(dir.path()).unwrap();
        let bearer = issue(&backend, RelayScope::TextApproval);
        let catalog = issue(&backend, RelayScope::CatalogRead);
        let catalog_id = "2234567890abcdef1234567890abcdef";
        backend
            .handle(
                &catalog,
                RelayRequest::Catalog(RelayCatalogRequest::new(PROJECT, catalog_id).unwrap()),
            )
            .unwrap();
        let preview = text(ID);
        let digest = preview.digest().to_owned();
        backend
            .handle(&bearer, RelayRequest::TextPreview(preview))
            .unwrap();
        backend
            .approve_retained_text(&bearer, PROJECT, ID, &digest)
            .unwrap();
        let file = dir.path().join(".relay-attempts.json");
        fs::write(&file, b"invalid synthetic journal").unwrap();
        assert_eq!(
            backend.handle(&bearer, confirmation(ID, &digest)).err(),
            Some(MockRelayError::Journal)
        );
        assert!(backend.handle(&bearer, confirmation(ID, &digest)).is_err());
        assert!(backend.retained_text(&bearer, PROJECT, ID).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"invalid synthetic journal");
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
        assert!(backend.retained.lock().unwrap().entries.is_empty());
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
        assert!(backend.retained.lock().unwrap().entries.is_empty());
        let fresh = issue(&backend, RelayScope::TextApproval);
        assert!(
            backend
                .handle(&fresh, RelayRequest::TextPreview(text(ID)))
                .is_err()
        );
        {
            let mut state = backend.retained.lock().unwrap();
            state.seen_preview_ids.clear();
            state
                .seen_preview_ids
                .extend((1..=MAX_SEEN_RELAY_PREVIEW_IDS).map(|i| format!("{i:032x}")));
        }
        assert_eq!(
            backend
                .handle(&fresh, RelayRequest::TextPreview(text(ID)))
                .err(),
            Some(MockRelayError::Capacity)
        );
        assert!(backend.attempts().unwrap().is_empty());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
