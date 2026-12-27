//! Host-only in-memory relay session authority foundation. No HTTP listener,
//! provider requests, key storage, external account, or deployed backend.
//! The owning backend explicitly issues sessions and approves text requests;
//! never expose those trusted management methods to an untrusted client.
//! A catalog read or wire confirmation flag cannot create text approval.
use std::{
    collections::HashMap,
    fmt::Write,
    sync::Mutex,
    time::{Duration, Instant},
};
use thiserror::Error;
use zeroize::Zeroizing;

pub const MAX_RELAY_SESSIONS: usize = 64;
pub const MAX_RELAY_REQUESTS_PER_SESSION: usize = 64;
pub const MAX_RELAY_SESSION_TTL: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelayScope {
    CatalogRead,
    TextApproval,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RelaySessionError {
    #[error("invalid relay session or request scope")]
    InvalidScope,
    #[error("relay session unavailable, expired or revoked")]
    SessionUnavailable,
    #[error("relay operation outside approved scope")]
    ScopeDenied,
    #[error("relay request already reserved, cancelled or consumed")]
    ReplayDenied,
    #[error("exact server text approval required")]
    ApprovalRequired,
    #[error("relay session or request capacity reached")]
    Capacity,
    #[error("relay session authority unavailable")]
    Unavailable,
}

/// Opaque, ephemeral 256-bit capability. No Debug, Clone, serialization or
/// public raw-byte accessor. Explicit consuming header delivery is solely
/// for an independently authorized client on the intended secure channel.
///
/// ```compile_fail
/// use rescue_core::relay_session::RelayBearer;
/// fn leak(bearer: &RelayBearer) { let _ = format!("{bearer:?}"); }
/// ```
/// ```compile_fail
/// use rescue_core::relay_session::RelayBearer;
/// fn duplicate(bearer: RelayBearer) { let _ = bearer.clone(); }
/// ```
pub struct RelayBearer(Zeroizing<[u8; 32]>);

/// Explicit ephemeral delivery representation, neither Debug nor serializable.
/// HTTP implementation must mark sensitive and never log/copy into URLs.
///
/// ```compile_fail
/// use rescue_core::relay_session::RelayBearerHeader;
/// fn serialize(header: &RelayBearerHeader) { let _ = serde_json::to_string(header); }
/// ```
pub struct RelayBearerHeader(Zeroizing<String>);
impl RelayBearerHeader {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl RelayBearer {
    /// Consume the issued bearer to deliver one authorization header.
    pub fn into_header(self) -> RelayBearerHeader {
        let mut value = Zeroizing::new(String::with_capacity(71));
        value.push_str("Bearer ");
        for byte in self.0.iter() {
            write!(&mut value, "{byte:02x}").expect("writing to String cannot fail");
        }
        RelayBearerHeader(value)
    }
    /// Detect the exact current presented bearer value inside reviewed input
    /// before retaining it. The temporary hex encoding is zeroized, never
    /// returned; this is not a general secret scanner.
    pub(crate) fn contains_presented_value(&self, text: &str) -> bool {
        if text.len() < 64 {
            return false;
        }
        let mut encoded = Zeroizing::new(String::with_capacity(64));
        for byte in self.0.iter() {
            write!(&mut encoded, "{byte:02x}").expect("writing to String cannot fail");
        }
        text.as_bytes()
            .windows(64)
            .any(|window| window.eq_ignore_ascii_case(encoded.as_bytes()))
    }

    /// Pairing transport echo guard without returning raw bearer bytes.
    /// Compare each encoded 128-bit window against opaque keyed code tags.
    #[cfg(feature = "relay-pairing")]
    pub(crate) fn collides_with_pairing_tags(&self, key: &[u8; 32], tags: &[[u8; 32]]) -> bool {
        let mut encoded = Zeroizing::new(String::with_capacity(64));
        for byte in self.0.iter() {
            write!(&mut encoded, "{byte:02x}").expect("writing to String cannot fail");
        }
        encoded.as_bytes().windows(32).any(|window| {
            let mut h = blake3::Hasher::new_keyed(key);
            h.update(b"agent-rescue/relay-pairing-code/v1\0");
            h.update(window);
            tags.contains(h.finalize().as_bytes())
        })
    }
    /// Parse a presented header into an ephemeral candidate. Format validity
    /// is not authentication: only a matching registered keyed hash grants
    /// authority. The caller must clear any owned transport header buffer.
    pub fn from_header(value: &str) -> Result<Self, RelaySessionError> {
        let raw = value
            .strip_prefix("Bearer ")
            .filter(|s| s.len() == 64)
            .ok_or(RelaySessionError::InvalidScope)?;
        let mut bytes = Zeroizing::new([0u8; 32]);
        for (index, pair) in raw.as_bytes().as_chunks::<2>().0.iter().enumerate() {
            let nibble = |b: u8| match b {
                b'0'..=b'9' => Some(b - b'0'),
                b'a'..=b'f' => Some(b - b'a' + 10),
                _ => None,
            };
            let hi = nibble(pair[0]).ok_or(RelaySessionError::InvalidScope)?;
            let lo = nibble(pair[1]).ok_or(RelaySessionError::InvalidScope)?;
            bytes[index] = (hi << 4) | lo;
        }
        if bytes.iter().all(|b| *b == 0) {
            return Err(RelaySessionError::InvalidScope);
        }
        Ok(Self(bytes))
    }
}

/// Opaque equality-only binding for a retained offline preview. Different
/// bearers, registries and scopes cannot share the same binding. It is not
/// an execution grant or reusable proof of liveness; obtain a fresh binding
/// from the same registry before comparing, then recheck on consumption.
///
/// ```compile_fail
/// use rescue_core::relay_session::RelaySessionBinding;
/// fn leak(binding: &RelaySessionBinding) { let _ = format!("{binding:?}"); }
/// ```
/// ```compile_fail
/// use rescue_core::relay_session::RelaySessionBinding;
/// fn serialize(binding: &RelaySessionBinding) { let _ = serde_json::to_string(binding); }
/// ```
#[derive(PartialEq, Eq)]
pub struct RelaySessionBinding([u8; 32]);

/// One-shot authority for an already consumed, exact scoped operation.
/// Text consumption is not invocation authority. Immediately before provider
/// invocation the journal must revalidate this exact grant and atomically
/// mark invocation begun. Revocation after that boundary is potentially in
/// flight, not evidence of cancellation.
/// This is not evidence that a provider operation occurred.
///
/// ```compile_fail
/// use rescue_core::relay_session::ConsumedRelayGrant;
/// let _: ConsumedRelayGrant = serde_json::from_str("{}").unwrap();
/// ```
pub struct ConsumedRelayGrant {
    session_key: SessionKey,
    project_id: String,
    request_id: String,
    scope: RelayScope,
    review_digest: Option<String>,
}
impl ConsumedRelayGrant {
    pub fn project_id(&self) -> &str {
        &self.project_id
    }
    pub fn request_id(&self) -> &str {
        &self.request_id
    }
    pub fn scope(&self) -> RelayScope {
        self.scope
    }
    pub fn review_digest(&self) -> Option<&str> {
        self.review_digest.as_deref()
    }
}

enum RequestState {
    PendingText(String),
    Cancelled,
    ConsumedCatalog,
    ConsumedText(String),
    InvocationStarted,
}
struct Session {
    project_id: String,
    scope: RelayScope,
    expires: Instant,
    requests: HashMap<String, RequestState>,
}
type SessionKey = [u8; 32];

/// Trusted operator's one-shot revocation handle for a paired catalog
/// session. Registry-keyed identity only; no raw bearer, Debug, Clone or
/// serialization. It cannot authorize a request.
#[cfg(feature = "relay-pairing")]
pub(crate) struct RelaySessionRevocationHandle {
    key: SessionKey,
    project_id: String,
}
/// Own on the trusted server only. Raw bearers are never retained in this
/// registry; only domain-separated keyed hashes index bounded session state.
/// Process restart loses all sessions/approvals. No persistence or logging.
pub struct RelaySessionRegistry {
    key: Zeroizing<[u8; 32]>,
    sessions: Mutex<HashMap<SessionKey, Session>>,
    clock: Box<dyn Fn() -> Instant + Send + Sync>,
}
impl RelaySessionRegistry {
    pub fn new() -> Result<Self, RelaySessionError> {
        Self::with_clock(Instant::now)
    }
    fn with_clock(
        clock: impl Fn() -> Instant + Send + Sync + 'static,
    ) -> Result<Self, RelaySessionError> {
        let mut key = Zeroizing::new([0; 32]);
        getrandom::fill(key.as_mut()).map_err(|_| RelaySessionError::Unavailable)?;
        Ok(Self {
            key,
            sessions: Mutex::new(HashMap::new()),
            clock: Box::new(clock),
        })
    }
    fn hash(&self, bearer: &RelayBearer) -> SessionKey {
        let mut h = blake3::Hasher::new_keyed(&self.key);
        h.update(b"agent-rescue/relay-session-bearer/v1\0");
        h.update(bearer.0.as_ref());
        *h.finalize().as_bytes()
    }
    /// Reject an exact currently live issued bearer pasted as raw hex into
    /// bounded reviewed fields, including a bearer from another session.
    /// No raw token is stored or returned; membership is checked by keyed
    /// lookup. This is a defensive echo check, not a general secret scanner
    /// or a constant-time interface. Revoked/expired/foreign tokens are not
    /// recognized by this registry.
    pub(crate) fn contains_live_bearer(&self, text: &str) -> Result<bool, RelaySessionError> {
        if text.len() > crate::relay_protocol::MAX_RELAY_PROMPT_BYTES {
            return Err(RelaySessionError::InvalidScope);
        }
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| RelaySessionError::Unavailable)?;
        Ok(self.contains_live_bearer_locked(&sessions, text, (self.clock)()))
    }

    fn contains_live_bearer_locked(
        &self,
        sessions: &HashMap<SessionKey, Session>,
        text: &str,
        now: Instant,
    ) -> bool {
        let nibble = |b: u8| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        };
        text.as_bytes().windows(64).any(|window| {
            let mut bytes = Zeroizing::new([0u8; 32]);
            for (i, pair) in window.as_chunks::<2>().0.iter().enumerate() {
                let (Some(hi), Some(lo)) = (nibble(pair[0]), nibble(pair[1])) else {
                    return false;
                };
                bytes[i] = (hi << 4) | lo;
            }
            sessions
                .get(&self.hash(&RelayBearer(bytes)))
                .is_some_and(|s| now < s.expires)
        })
    }

    /// Explicit backend-controlled issuance. TTL is measured using only the
    /// server monotonic clock, never a client timestamp.
    pub fn issue(
        &self,
        project_id: &str,
        scope: RelayScope,
        ttl: Duration,
    ) -> Result<RelayBearer, RelaySessionError> {
        self.issue_with_deadline(project_id, scope, ttl, None)
            .map(|(bearer, _)| bearer)
    }
    fn issue_with_deadline(
        &self,
        project_id: &str,
        scope: RelayScope,
        ttl: Duration,
        deadline: Option<Instant>,
    ) -> Result<(RelayBearer, Instant), RelaySessionError> {
        validate_id(project_id)?;
        if ttl.is_zero() || ttl > MAX_RELAY_SESSION_TTL {
            return Err(RelaySessionError::InvalidScope);
        }
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| RelaySessionError::Unavailable)?;
        let now = (self.clock)();
        if deadline.is_some_and(|deadline| now >= deadline) {
            return Err(RelaySessionError::SessionUnavailable);
        }
        sessions.retain(|_, session| now < session.expires);
        if self.contains_live_bearer_locked(&sessions, project_id, now) {
            return Err(RelaySessionError::InvalidScope);
        }
        if sessions.len() >= MAX_RELAY_SESSIONS {
            return Err(RelaySessionError::Capacity);
        }
        let mut bytes = Zeroizing::new([0; 32]);
        getrandom::fill(bytes.as_mut()).map_err(|_| RelaySessionError::Unavailable)?;
        if bytes.iter().all(|b| *b == 0) {
            return Err(RelaySessionError::Unavailable);
        }
        // Entropy acquisition and mutex wait must not mint beyond the
        // original one-time pairing code deadline. Check just before insert.
        let now = (self.clock)();
        if deadline.is_some_and(|deadline| now >= deadline) {
            return Err(RelaySessionError::SessionUnavailable);
        }
        let expires = now
            .checked_add(ttl)
            .ok_or(RelaySessionError::InvalidScope)?;
        let bearer = RelayBearer(bytes);
        let key = self.hash(&bearer);
        if sessions.contains_key(&key) {
            return Err(RelaySessionError::Unavailable);
        }
        sessions.insert(
            key,
            Session {
                project_id: project_id.into(),
                scope,
                expires,
                requests: HashMap::new(),
            },
        );
        Ok((bearer, expires))
    }
    fn with_session<T>(
        &self,
        bearer: &RelayBearer,
        project_id: &str,
        scope: RelayScope,
        f: impl FnOnce(&mut Session) -> Result<T, RelaySessionError>,
    ) -> Result<T, RelaySessionError> {
        validate_id(project_id)?;
        if bearer.contains_presented_value(project_id) {
            return Err(RelaySessionError::InvalidScope);
        }
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| RelaySessionError::Unavailable)?;
        let now = (self.clock)();
        let session = sessions
            .get_mut(&self.hash(bearer))
            .filter(|s| now < s.expires)
            .ok_or(RelaySessionError::SessionUnavailable)?;
        if session.project_id != project_id || session.scope != scope {
            return Err(RelaySessionError::ScopeDenied);
        }
        f(session)
    }
    /// Validate the current scoped session for a strictly offline preview.
    /// No grant, request reservation, or provider authority is created.
    pub fn validate_scope(
        &self,
        bearer: &RelayBearer,
        project_id: &str,
        scope: RelayScope,
    ) -> Result<(), RelaySessionError> {
        self.with_session(bearer, project_id, scope, |_| Ok(()))
    }

    /// Derive an equality-only binding for the currently live exact session
    /// and scope. Never expose a bearer or lookup hash to a retained preview.
    /// No request/reservation or provider authority is created.
    pub fn binding_for(
        &self,
        bearer: &RelayBearer,
        project_id: &str,
        scope: RelayScope,
    ) -> Result<RelaySessionBinding, RelaySessionError> {
        self.binding_for_with_deadline(bearer, project_id, scope)
            .map(|(binding, _)| binding)
    }

    /// Atomic live binding and server-owned monotonic deadline for bounded
    /// retained preview cleanup. The deadline is never a client timestamp.
    /// Explicit revocation must also discard matching retained previews.
    pub fn binding_for_with_deadline(
        &self,
        bearer: &RelayBearer,
        project_id: &str,
        scope: RelayScope,
    ) -> Result<(RelaySessionBinding, Instant), RelaySessionError> {
        self.with_session(bearer, project_id, scope, |session| {
            let mut hash = blake3::Hasher::new_keyed(&self.key);
            hash.update(b"agent-rescue/relay-retained-preview-binding/v1\0");
            hash.update(bearer.0.as_ref());
            hash.update(&(project_id.len() as u64).to_le_bytes());
            hash.update(project_id.as_bytes());
            hash.update(&[match scope {
                RelayScope::CatalogRead => 0,
                RelayScope::TextApproval => 1,
            }]);
            Ok((
                RelaySessionBinding(*hash.finalize().as_bytes()),
                session.expires,
            ))
        })
    }

    /// Backend operator approval only, following an exact independent review.
    /// A client request/digest/consent flag alone never invokes this trusted
    /// management operation. The later client confirmation must match exactly.
    pub fn approve_text(
        &self,
        bearer: &RelayBearer,
        project_id: &str,
        request_id: &str,
        review_digest: &str,
    ) -> Result<(), RelaySessionError> {
        validate_request_id(request_id)?;
        validate_digest(review_digest)?;
        self.validate_scope(bearer, project_id, RelayScope::TextApproval)?;
        if self.contains_live_bearer(review_digest)?
            || bearer.contains_presented_value(review_digest)
        {
            return Err(RelaySessionError::InvalidScope);
        }
        self.with_session(bearer, project_id, RelayScope::TextApproval, |session| {
            reserve_request(
                session,
                request_id,
                RequestState::PendingText(review_digest.into()),
            )
        })
    }
    /// Exact consuming grant, never a reusable permission. No request sent here.
    pub fn consume_text(
        &self,
        bearer: &RelayBearer,
        project_id: &str,
        request_id: &str,
        review_digest: &str,
    ) -> Result<ConsumedRelayGrant, RelaySessionError> {
        validate_request_id(request_id)?;
        validate_digest(review_digest)?;
        self.validate_scope(bearer, project_id, RelayScope::TextApproval)?;
        if self.contains_live_bearer(review_digest)?
            || bearer.contains_presented_value(review_digest)
        {
            return Err(RelaySessionError::InvalidScope);
        }
        self.with_session(bearer, project_id, RelayScope::TextApproval, |session| {
            match session.requests.get(request_id) {
                Some(RequestState::PendingText(digest)) if digest == review_digest => {}
                Some(RequestState::PendingText(_)) | None => {
                    return Err(RelaySessionError::ApprovalRequired);
                }
                _ => return Err(RelaySessionError::ReplayDenied),
            }
            session.requests.insert(
                request_id.into(),
                RequestState::ConsumedText(review_digest.into()),
            );
            Ok(ConsumedRelayGrant {
                session_key: self.hash(bearer),
                project_id: project_id.into(),
                request_id: request_id.into(),
                scope: RelayScope::TextApproval,
                review_digest: Some(review_digest.into()),
            })
        })
    }
    /// Irreversible invocation boundary after durable journal reservation.
    /// Rechecks exact consumed text authority under the registry mutex. The
    /// lock is released before any network operation; revocation winning
    /// before this transition denies invocation, afterward it is uncertain.
    pub(crate) fn begin_provider_invocation(
        &self,
        grant: &ConsumedRelayGrant,
    ) -> Result<(), RelaySessionError> {
        if grant.scope != RelayScope::TextApproval {
            return Err(RelaySessionError::ScopeDenied);
        }
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| RelaySessionError::Unavailable)?;
        let now = (self.clock)();
        let session = sessions
            .get_mut(&grant.session_key)
            .filter(|s| now < s.expires)
            .ok_or(RelaySessionError::SessionUnavailable)?;
        if session.project_id != grant.project_id || session.scope != grant.scope {
            return Err(RelaySessionError::ScopeDenied);
        }
        match session.requests.get_mut(&grant.request_id) {
            Some(state @ RequestState::ConsumedText(_)) => {
                let RequestState::ConsumedText(digest) = state else {
                    unreachable!()
                };
                if Some(digest.as_str()) != grant.review_digest() {
                    return Err(RelaySessionError::ApprovalRequired);
                }
                *state = RequestState::InvocationStarted;
                Ok(())
            }
            _ => Err(RelaySessionError::ReplayDenied),
        }
    }

    /// Cancel only a pending approval. A cancelled request ID remains spent
    /// within the session; cannot silently approve/consume it again.
    pub fn cancel_text(
        &self,
        bearer: &RelayBearer,
        project_id: &str,
        request_id: &str,
    ) -> Result<(), RelaySessionError> {
        validate_request_id(request_id)?;
        self.with_session(bearer, project_id, RelayScope::TextApproval, |session| {
            match session.requests.get(request_id) {
                Some(RequestState::PendingText(_)) => {}
                None => return Err(RelaySessionError::ApprovalRequired),
                _ => return Err(RelaySessionError::ReplayDenied),
            }
            session
                .requests
                .insert(request_id.into(), RequestState::Cancelled);
            Ok(())
        })
    }
    /// Explicit catalog request under dedicated read-only session scope.
    /// No model execution permission, even if catalog observation succeeds.
    pub fn consume_catalog(
        &self,
        bearer: &RelayBearer,
        project_id: &str,
        request_id: &str,
    ) -> Result<ConsumedRelayGrant, RelaySessionError> {
        validate_request_id(request_id)?;
        self.with_session(bearer, project_id, RelayScope::CatalogRead, |session| {
            reserve_request(session, request_id, RequestState::ConsumedCatalog)?;
            Ok(ConsumedRelayGrant {
                session_key: self.hash(bearer),
                project_id: project_id.into(),
                request_id: request_id.into(),
                scope: RelayScope::CatalogRead,
                review_digest: None,
            })
        })
    }
    /// Pairing-only issuance, with exact original one-time code deadline
    /// verified while holding the session mutex immediately before mint.
    #[cfg(feature = "relay-pairing")]
    pub(crate) fn issue_paired_catalog_before(
        &self,
        project_id: &str,
        ttl: Duration,
        deadline: Instant,
    ) -> Result<(RelayBearer, RelaySessionRevocationHandle, Instant), RelaySessionError> {
        let (bearer, expires) =
            self.issue_with_deadline(project_id, RelayScope::CatalogRead, ttl, Some(deadline))?;
        let handle = RelaySessionRevocationHandle {
            key: self.hash(&bearer),
            project_id: project_id.into(),
        };
        Ok((bearer, handle, expires))
    }
    #[cfg(all(test, feature = "relay-pairing"))]
    fn issue_paired_catalog(
        &self,
        project_id: &str,
        ttl: Duration,
    ) -> Result<(RelayBearer, RelaySessionRevocationHandle), RelaySessionError> {
        let deadline = (self.clock)()
            .checked_add(MAX_RELAY_SESSION_TTL)
            .ok_or(RelaySessionError::InvalidScope)?;
        self.issue_paired_catalog_before(project_id, ttl, deadline)
            .map(|(bearer, handle, _)| (bearer, handle))
    }
    /// Exact same issuing registry and project/scope, no bearer needed.
    /// Revocation wins only against future consumption; it cannot undo an
    /// already-consumed in-flight grant.
    #[cfg(feature = "relay-pairing")]
    pub(crate) fn revoke_paired_catalog(
        &self,
        handle: RelaySessionRevocationHandle,
    ) -> Result<(), RelaySessionError> {
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| RelaySessionError::Unavailable)?;
        let now = (self.clock)();
        let session = sessions
            .get(&handle.key)
            .filter(|s| now < s.expires)
            .ok_or(RelaySessionError::SessionUnavailable)?;
        if session.project_id != handle.project_id || session.scope != RelayScope::CatalogRead {
            return Err(RelaySessionError::ScopeDenied);
        }
        sessions
            .remove(&handle.key)
            .ok_or(RelaySessionError::SessionUnavailable)?;
        Ok(())
    }
    /// Revoke exact bearer, preventing future requests. Any already consumed
    /// grant is not evidence of cancellation before dispatch.
    pub fn revoke(&self, bearer: &RelayBearer) -> Result<(), RelaySessionError> {
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| RelaySessionError::Unavailable)?;
        sessions
            .remove(&self.hash(bearer))
            .map(|_| ())
            .ok_or(RelaySessionError::SessionUnavailable)
    }
}
fn validate_id(value: &str) -> Result<(), RelaySessionError> {
    // Reuse the wire scope validation so the backend never issues a
    // session for a label that its request boundary would refuse. The fixed
    // synthetic request ID is only for validation; no grant is created.
    crate::relay_protocol::catalog_review_digest(value, "00000000000000000000000000000001")
        .map(|_| ())
        .map_err(|_| RelaySessionError::InvalidScope)
}
fn validate_request_id(value: &str) -> Result<(), RelaySessionError> {
    if value.len() == 32
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && value.bytes().any(|b| b != b'0')
    {
        Ok(())
    } else {
        Err(RelaySessionError::InvalidScope)
    }
}
fn validate_digest(value: &str) -> Result<(), RelaySessionError> {
    if value.len() == 64
        && value.bytes().any(|b| b != b'0')
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Ok(())
    } else {
        Err(RelaySessionError::InvalidScope)
    }
}
fn reserve_request(
    session: &mut Session,
    request_id: &str,
    state: RequestState,
) -> Result<(), RelaySessionError> {
    if session.requests.contains_key(request_id) {
        return Err(RelaySessionError::ReplayDenied);
    }
    if session.requests.len() >= MAX_RELAY_REQUESTS_PER_SESSION {
        return Err(RelaySessionError::Capacity);
    }
    session.requests.insert(request_id.into(), state);
    Ok(())
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "relay-pairing")]
    #[test]
    fn paired_mint_deadline_checked_after_session_mutex_wait() {
        let clock = std::sync::Arc::new(Mutex::new(Instant::now()));
        let c = clock.clone();
        let registry = RelaySessionRegistry::with_clock(move || *c.lock().unwrap()).unwrap();
        let deadline = *clock.lock().unwrap() + Duration::from_secs(1);
        let held = registry.sessions.lock().unwrap();
        std::thread::scope(|scope| {
            let (started, wait) = std::sync::mpsc::channel();
            let r = &registry;
            let job = scope.spawn(move || {
                started.send(()).unwrap();
                r.issue_paired_catalog_before("project", Duration::from_secs(60), deadline)
                    .is_err()
            });
            wait.recv().unwrap();
            *clock.lock().unwrap() = deadline;
            drop(held);
            assert!(job.join().unwrap());
        });
        assert!(registry.sessions.lock().unwrap().is_empty());
    }
    #[cfg(feature = "relay-pairing")]
    #[test]
    fn paired_revocation_exact_registry_expiry_and_consume_race() {
        let clock = std::sync::Arc::new(Mutex::new(Instant::now()));
        let server_clock = clock.clone();
        let registry =
            RelaySessionRegistry::with_clock(move || *server_clock.lock().unwrap()).unwrap();
        let foreign = RelaySessionRegistry::new().unwrap();
        let (bearer, handle) = registry
            .issue_paired_catalog("project", Duration::from_secs(60))
            .unwrap();
        assert!(foreign.revoke_paired_catalog(handle).is_err());
        assert!(
            registry
                .validate_scope(&bearer, "project", RelayScope::CatalogRead)
                .is_ok()
        );
        let (expired, handle) = registry
            .issue_paired_catalog("project", Duration::from_secs(1))
            .unwrap();
        *clock.lock().unwrap() += Duration::from_secs(1);
        assert!(registry.revoke_paired_catalog(handle).is_err());
        assert!(
            registry
                .validate_scope(&expired, "project", RelayScope::CatalogRead)
                .is_err()
        );
        let (bearer, handle) = registry
            .issue_paired_catalog("project", Duration::from_secs(60))
            .unwrap();
        let gate = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            let r = &registry;
            let b = &bearer;
            let g = &gate;
            let consume = s.spawn(move || {
                g.wait();
                r.consume_catalog(b, "project", &"2".repeat(32)).is_ok()
            });
            gate.wait();
            assert!(registry.revoke_paired_catalog(handle).is_ok());
            let _ = consume.join().unwrap(); // whichever linearized first
        });
        assert!(
            registry
                .consume_catalog(&bearer, "project", &"3".repeat(32))
                .is_err()
        );
    }

    use super::*;
    use std::sync::{Arc, Barrier};

    const ID: &str = "11111111111111111111111111111111";
    const OTHER: &str = "22222222222222222222222222222222";
    fn digest() -> String {
        "a".repeat(64)
    }
    fn ttl() -> Duration {
        Duration::from_secs(30)
    }

    #[test]
    fn exact_server_approval_is_required_and_cannot_cross_project_or_scope() {
        let r = RelaySessionRegistry::new().unwrap();
        let text = r.issue("project", RelayScope::TextApproval, ttl()).unwrap();
        let catalog = r.issue("project", RelayScope::CatalogRead, ttl()).unwrap();
        let d = digest();
        assert!(
            r.validate_scope(&text, "project", RelayScope::TextApproval)
                .is_ok()
        );
        assert_eq!(
            r.validate_scope(&catalog, "project", RelayScope::TextApproval)
                .err(),
            Some(RelaySessionError::ScopeDenied)
        );
        assert_eq!(
            r.validate_scope(&text, "other", RelayScope::TextApproval)
                .err(),
            Some(RelaySessionError::ScopeDenied)
        );
        assert_eq!(
            r.consume_text(&text, "project", ID, &d).err(),
            Some(RelaySessionError::ApprovalRequired)
        );
        assert_eq!(
            r.approve_text(&catalog, "project", ID, &d).err(),
            Some(RelaySessionError::ScopeDenied)
        );
        assert_eq!(
            r.approve_text(&text, "other", ID, &d).err(),
            Some(RelaySessionError::ScopeDenied)
        );
        assert_eq!(
            r.consume_catalog(&text, "project", ID).err(),
            Some(RelaySessionError::ScopeDenied)
        );
        let read = r.consume_catalog(&catalog, "project", ID).unwrap();
        assert_eq!(read.scope(), RelayScope::CatalogRead);
        assert_eq!(read.review_digest(), None);
        assert_eq!(
            r.consume_catalog(&catalog, "project", ID).err(),
            Some(RelaySessionError::ReplayDenied)
        );
        r.approve_text(&text, "project", ID, &d).unwrap();
        assert_eq!(
            r.consume_text(&text, "project", ID, &"b".repeat(64)).err(),
            Some(RelaySessionError::ApprovalRequired)
        );
        assert_eq!(
            r.consume_text(&text, "project", OTHER, &d).err(),
            Some(RelaySessionError::ApprovalRequired)
        );
        let grant = r.consume_text(&text, "project", ID, &d).unwrap();
        assert_eq!(grant.project_id(), "project");
        assert_eq!(grant.request_id(), ID);
        assert_eq!(grant.scope(), RelayScope::TextApproval);
        assert_eq!(grant.review_digest(), Some(d.as_str()));
        assert_eq!(
            r.cancel_text(&text, "project", ID).err(),
            Some(RelaySessionError::ReplayDenied)
        );
        assert_eq!(
            r.approve_text(&text, "project", ID, &d).err(),
            Some(RelaySessionError::ReplayDenied)
        );
    }

    #[test]
    fn concurrent_consume_is_one_shot_and_cancelled_ids_stay_spent() {
        let r = RelaySessionRegistry::new().unwrap();
        let bearer = r.issue("project", RelayScope::TextApproval, ttl()).unwrap();
        let d = digest();
        r.approve_text(&bearer, "project", ID, &d).unwrap();
        let barrier = Arc::new(Barrier::new(8));
        let winners = std::thread::scope(|s| {
            let jobs = (0..8)
                .map(|_| {
                    s.spawn(|| {
                        barrier.wait();
                        r.consume_text(&bearer, "project", ID, &d).is_ok()
                    })
                })
                .collect::<Vec<_>>();
            jobs.into_iter()
                .map(|j| j.join().unwrap())
                .filter(|b| *b)
                .count()
        });
        assert_eq!(winners, 1);
        r.approve_text(&bearer, "project", OTHER, &d).unwrap();
        r.cancel_text(&bearer, "project", OTHER).unwrap();
        assert_eq!(
            r.consume_text(&bearer, "project", OTHER, &d).err(),
            Some(RelaySessionError::ReplayDenied)
        );
        assert_eq!(
            r.approve_text(&bearer, "project", OTHER, &d).err(),
            Some(RelaySessionError::ReplayDenied)
        );
    }

    #[test]
    fn cancel_and_consume_race_cannot_both_claim_success() {
        let r = RelaySessionRegistry::new().unwrap();
        let bearer = r.issue("project", RelayScope::TextApproval, ttl()).unwrap();
        let digest = digest();
        r.approve_text(&bearer, "project", ID, &digest).unwrap();
        let barrier = Barrier::new(2);
        let (cancelled, consumed) = std::thread::scope(|scope| {
            let c = scope.spawn(|| {
                barrier.wait();
                r.cancel_text(&bearer, "project", ID).is_ok()
            });
            let d = scope.spawn(|| {
                barrier.wait();
                r.consume_text(&bearer, "project", ID, &digest).is_ok()
            });
            (c.join().unwrap(), d.join().unwrap())
        });
        assert_ne!(cancelled, consumed);
        assert_eq!(
            r.consume_text(&bearer, "project", ID, &digest).err(),
            Some(RelaySessionError::ReplayDenied)
        );
    }

    #[test]
    fn monotonic_expiry_revocation_and_capacity_fail_closed() {
        let now = Instant::now();
        let clock = Arc::new(Mutex::new(now));
        let server_clock = clock.clone();
        let r = RelaySessionRegistry::with_clock(move || *server_clock.lock().unwrap()).unwrap();
        let bearer = r.issue("project", RelayScope::TextApproval, ttl()).unwrap();
        r.approve_text(&bearer, "project", ID, &digest()).unwrap();
        *clock.lock().unwrap() = now + ttl();
        assert_eq!(
            r.consume_text(&bearer, "project", ID, &digest()).err(),
            Some(RelaySessionError::SessionUnavailable)
        );
        let new = r.issue("project", RelayScope::CatalogRead, ttl()).unwrap();
        for n in 1..=MAX_RELAY_REQUESTS_PER_SESSION {
            assert!(
                r.consume_catalog(&new, "project", &format!("{n:032x}"))
                    .is_ok()
            );
        }
        assert_eq!(
            r.consume_catalog(
                &new,
                "project",
                &format!("{:032x}", MAX_RELAY_REQUESTS_PER_SESSION + 1)
            )
            .err(),
            Some(RelaySessionError::Capacity)
        );
        r.revoke(&new).unwrap();
        assert_eq!(
            r.consume_catalog(&new, "project", ID).err(),
            Some(RelaySessionError::SessionUnavailable)
        );
        for _ in 0..MAX_RELAY_SESSIONS {
            r.issue("project", RelayScope::CatalogRead, ttl()).unwrap();
        }
        assert_eq!(
            r.issue("project", RelayScope::CatalogRead, ttl()).err(),
            Some(RelaySessionError::Capacity)
        );
        *clock.lock().unwrap() = now + ttl() + ttl();
        assert!(r.issue("project", RelayScope::CatalogRead, ttl()).is_ok());
        assert_eq!(
            r.issue("project", RelayScope::CatalogRead, Duration::ZERO)
                .err(),
            Some(RelaySessionError::InvalidScope)
        );
        assert_eq!(
            r.issue(
                "project",
                RelayScope::CatalogRead,
                MAX_RELAY_SESSION_TTL + ttl()
            )
            .err(),
            Some(RelaySessionError::InvalidScope)
        );
    }

    #[test]
    fn invocation_rechecks_live_exact_grant_and_is_one_shot() {
        let start = Instant::now();
        let clock = Arc::new(Mutex::new(start));
        let server_clock = clock.clone();
        let r = RelaySessionRegistry::with_clock(move || *server_clock.lock().unwrap()).unwrap();
        let first = r.issue("project", RelayScope::TextApproval, ttl()).unwrap();
        let second = r.issue("project", RelayScope::TextApproval, ttl()).unwrap();
        let catalog = r.issue("project", RelayScope::CatalogRead, ttl()).unwrap();
        let d = digest();
        for b in [&first, &second] {
            r.approve_text(b, "project", ID, &d).unwrap();
        }
        let revoked = r.consume_text(&first, "project", ID, &d).unwrap();
        let mut live = r.consume_text(&second, "project", ID, &d).unwrap();
        r.revoke(&first).unwrap();
        assert_eq!(
            r.begin_provider_invocation(&revoked),
            Err(RelaySessionError::SessionUnavailable)
        );
        let foreign = RelaySessionRegistry::new().unwrap();
        assert_eq!(
            foreign.begin_provider_invocation(&live),
            Err(RelaySessionError::SessionUnavailable)
        );
        assert_eq!(
            r.begin_provider_invocation(&r.consume_catalog(&catalog, "project", ID).unwrap()),
            Err(RelaySessionError::ScopeDenied)
        );
        // Internal-only tampering models exact validation, not a public constructor.
        live.review_digest = Some("b".repeat(64));
        assert_eq!(
            r.begin_provider_invocation(&live),
            Err(RelaySessionError::ApprovalRequired)
        );
        live.review_digest = Some(d.clone());
        assert!(r.begin_provider_invocation(&live).is_ok());
        assert_eq!(
            r.begin_provider_invocation(&live),
            Err(RelaySessionError::ReplayDenied)
        );
        r.approve_text(&second, "project", OTHER, &d).unwrap();
        let expired = r.consume_text(&second, "project", OTHER, &d).unwrap();
        *clock.lock().unwrap() = start + ttl();
        assert_eq!(
            r.begin_provider_invocation(&expired),
            Err(RelaySessionError::SessionUnavailable)
        );
    }

    #[test]
    fn concurrent_invocation_and_revocation_linearize_under_registry_lock() {
        let r = RelaySessionRegistry::new().unwrap();
        let b = r.issue("project", RelayScope::TextApproval, ttl()).unwrap();
        let d = digest();
        r.approve_text(&b, "project", ID, &d).unwrap();
        let grant = r.consume_text(&b, "project", ID, &d).unwrap();
        let gate = Barrier::new(9);
        let winners = std::thread::scope(|s| {
            let jobs = (0..8)
                .map(|_| {
                    s.spawn(|| {
                        gate.wait();
                        r.begin_provider_invocation(&grant)
                    })
                })
                .collect::<Vec<_>>();
            let revoke = s.spawn(|| {
                gate.wait();
                r.revoke(&b).unwrap();
            });
            revoke.join().unwrap();
            let mut winners = 0;
            for job in jobs {
                match job.join().unwrap() {
                    Ok(()) => winners += 1,
                    Err(
                        RelaySessionError::ReplayDenied | RelaySessionError::SessionUnavailable,
                    ) => {}
                    other => panic!("unexpected invocation result: {other:?}"),
                }
            }
            winners
        });
        assert!(winners <= 1);
        assert_eq!(
            r.begin_provider_invocation(&grant),
            Err(RelaySessionError::SessionUnavailable)
        );
    }

    #[test]
    fn explicit_header_delivery_is_not_authentication_and_registry_retains_only_hash() {
        let r = RelaySessionRegistry::new().unwrap();
        let issued = r.issue("project", RelayScope::CatalogRead, ttl()).unwrap();
        let raw = *issued.0;
        let hashed = r.hash(&issued);
        assert_ne!(raw, hashed);
        let header = issued.into_header();
        assert_eq!(header.as_str().len(), 71);
        let candidate = RelayBearer::from_header(header.as_str()).unwrap();
        assert_eq!(r.hash(&candidate), hashed);
        assert_eq!(
            r.sessions
                .lock()
                .unwrap()
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            vec![hashed]
        );
        assert!(r.consume_catalog(&candidate, "project", ID).is_ok());
        let foreign = RelaySessionRegistry::new().unwrap();
        assert_eq!(
            foreign.consume_catalog(&candidate, "project", ID).err(),
            Some(RelaySessionError::SessionUnavailable)
        );
        for value in [
            "Bearer 1234",
            "bearer aabb",
            "Bearer trailing ",
            "Bearer 0000000000000000000000000000000000000000000000000000000000000000",
        ] {
            assert_eq!(
                RelayBearer::from_header(value).err(),
                Some(RelaySessionError::InvalidScope)
            );
        }
        for bad in [
            "not-hex",
            "00000000000000000000000000000000",
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        ] {
            assert_eq!(
                r.consume_catalog(&candidate, "project", bad).err(),
                Some(RelaySessionError::InvalidScope)
            );
        }
    }
}

#[cfg(test)]
mod binding_tests {
    use super::*;
    use std::sync::{Arc, Barrier};

    const REQUEST: &str = "11111111111111111111111111111111";

    #[test]
    fn live_bearer_membership_rejects_cross_session_secret_scope_and_digest() {
        let registry = RelaySessionRegistry::new().unwrap();
        let alpha = registry
            .issue("project", RelayScope::TextApproval, Duration::from_secs(30))
            .unwrap();
        let beta = registry
            .issue("project", RelayScope::CatalogRead, Duration::from_secs(30))
            .unwrap()
            .into_header();
        let beta_token = beta.as_str().strip_prefix("Bearer ").unwrap();
        let upper = Zeroizing::new(beta_token.to_ascii_uppercase());
        let embedded = Zeroizing::new(format!("private {} text", upper.as_str()));
        assert!(registry.contains_live_bearer(&embedded).unwrap());
        assert!(!alpha.contains_presented_value(beta_token));
        assert_eq!(
            registry
                .issue(
                    beta_token,
                    RelayScope::TextApproval,
                    Duration::from_secs(30)
                )
                .err(),
            Some(RelaySessionError::InvalidScope)
        );
        assert_eq!(
            registry
                .approve_text(&alpha, "project", REQUEST, beta_token)
                .err(),
            Some(RelaySessionError::InvalidScope)
        );
        assert_eq!(
            registry
                .consume_text(&alpha, "project", REQUEST, beta_token)
                .err(),
            Some(RelaySessionError::InvalidScope)
        );
        assert_eq!(
            registry
                .contains_live_bearer(
                    &"a".repeat(crate::relay_protocol::MAX_RELAY_PROMPT_BYTES + 1)
                )
                .err(),
            Some(RelaySessionError::InvalidScope)
        );
        assert!(
            !registry
                .contains_live_bearer("ordinary synthetic text")
                .unwrap()
        );
        registry
            .revoke(&RelayBearer::from_header(beta.as_str()).unwrap())
            .unwrap();
        assert!(!registry.contains_live_bearer(beta_token).unwrap());
        // Explicit current-scope digest still works after denying accidental
        // credential metadata; no request reservation happened on refusal.
        registry
            .approve_text(&alpha, "project", REQUEST, &"a".repeat(64))
            .unwrap();
        assert!(
            registry
                .consume_text(&alpha, "project", REQUEST, &"a".repeat(64))
                .is_ok()
        );
    }

    #[test]
    fn presented_bearer_echo_guard_is_exact_case_insensitive_and_never_returns_secret() {
        let r = RelaySessionRegistry::new().unwrap();
        let header = r
            .issue("project", RelayScope::TextApproval, Duration::from_secs(30))
            .unwrap()
            .into_header();
        let bearer = RelayBearer::from_header(header.as_str()).unwrap();
        let token = header.as_str().strip_prefix("Bearer ").unwrap();
        assert!(bearer.contains_presented_value(token));
        let upper = Zeroizing::new(token.to_ascii_uppercase());
        assert!(bearer.contains_presented_value(&upper));
        let embedded = Zeroizing::new(format!("prefix {token} suffix"));
        assert!(bearer.contains_presented_value(&embedded));
        assert!(!bearer.contains_presented_value(&token[..63]));
        assert!(!bearer.contains_presented_value("ordinary synthetic prompt"));
    }

    #[test]
    fn retained_preview_binding_requires_exact_live_bearer_registry_and_scope() {
        let r = RelaySessionRegistry::new().unwrap();
        let ttl = Duration::from_secs(30);
        assert_eq!(
            r.issue("sk-fixture", RelayScope::TextApproval, ttl).err(),
            Some(RelaySessionError::InvalidScope)
        );
        let first = r.issue("project", RelayScope::TextApproval, ttl).unwrap();
        assert_eq!(
            r.approve_text(&first, "project", REQUEST, &"0".repeat(64))
                .err(),
            Some(RelaySessionError::InvalidScope)
        );
        let second = r.issue("project", RelayScope::TextApproval, ttl).unwrap();
        let catalog = r.issue("project", RelayScope::CatalogRead, ttl).unwrap();
        let binding = r
            .binding_for(&first, "project", RelayScope::TextApproval)
            .unwrap();
        let again = r
            .binding_for(&first, "project", RelayScope::TextApproval)
            .unwrap();
        assert!(binding == again);
        assert!(
            binding
                != r.binding_for(&second, "project", RelayScope::TextApproval)
                    .unwrap()
        );
        assert!(
            binding
                != r.binding_for(&catalog, "project", RelayScope::CatalogRead)
                    .unwrap()
        );
        assert_eq!(
            r.binding_for(&first, "other", RelayScope::TextApproval)
                .err(),
            Some(RelaySessionError::ScopeDenied)
        );
        assert_eq!(
            r.binding_for(&first, "project", RelayScope::CatalogRead)
                .err(),
            Some(RelaySessionError::ScopeDenied)
        );
        let lookup = r.hash(&first);
        assert!(binding.0 != lookup);
        assert!(binding.0 != *first.0);
        let foreign = RelaySessionRegistry::new().unwrap();
        assert_eq!(
            foreign
                .binding_for(&first, "project", RelayScope::TextApproval)
                .err(),
            Some(RelaySessionError::SessionUnavailable)
        );
        let foreign_bearer = foreign
            .issue("project", RelayScope::TextApproval, ttl)
            .unwrap();
        assert!(
            binding
                != foreign
                    .binding_for(&foreign_bearer, "project", RelayScope::TextApproval)
                    .unwrap()
        );
        let digest = "a".repeat(64);
        // A retained preview is not an approval; no request was reserved.
        assert_eq!(
            r.consume_text(&first, "project", REQUEST, &digest).err(),
            Some(RelaySessionError::ApprovalRequired)
        );
        r.approve_text(&first, "project", REQUEST, &digest).unwrap();
        assert_eq!(
            r.consume_text(&second, "project", REQUEST, &digest).err(),
            Some(RelaySessionError::ApprovalRequired)
        );
        assert!(r.consume_text(&first, "project", REQUEST, &digest).is_ok());
        r.revoke(&first).unwrap();
        assert_eq!(
            r.binding_for(&first, "project", RelayScope::TextApproval)
                .err(),
            Some(RelaySessionError::SessionUnavailable)
        );
    }

    #[test]
    fn monotonic_expiry_and_concurrent_binding_never_reserve_or_consume_approval() {
        let start = Instant::now();
        let clock = Arc::new(Mutex::new(start));
        let server_clock = clock.clone();
        let r = RelaySessionRegistry::with_clock(move || *server_clock.lock().unwrap()).unwrap();
        let ttl = Duration::from_secs(30);
        let bearer = r.issue("project", RelayScope::TextApproval, ttl).unwrap();
        let (expected, deadline) = r
            .binding_for_with_deadline(&bearer, "project", RelayScope::TextApproval)
            .unwrap();
        assert_eq!(deadline, start + ttl);
        let barrier = Barrier::new(8);
        std::thread::scope(|scope| {
            let handles = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        r.binding_for(&bearer, "project", RelayScope::TextApproval)
                            .unwrap()
                    })
                })
                .collect::<Vec<_>>();
            for h in handles {
                assert!(h.join().unwrap() == expected);
            }
        });
        let digest = "b".repeat(64);
        assert_eq!(
            r.consume_text(&bearer, "project", REQUEST, &digest).err(),
            Some(RelaySessionError::ApprovalRequired)
        );
        r.approve_text(&bearer, "project", REQUEST, &digest)
            .unwrap();
        *clock.lock().unwrap() = start + ttl;
        assert_eq!(
            r.binding_for(&bearer, "project", RelayScope::TextApproval)
                .err(),
            Some(RelaySessionError::SessionUnavailable)
        );
        assert_eq!(
            r.consume_text(&bearer, "project", REQUEST, &digest).err(),
            Some(RelaySessionError::SessionUnavailable)
        );
        let fresh = r.issue("project", RelayScope::TextApproval, ttl).unwrap();
        assert!(
            r.binding_for(&fresh, "project", RelayScope::TextApproval)
                .unwrap()
                != expected
        );
        assert_eq!(
            r.consume_text(&fresh, "project", REQUEST, &digest).err(),
            Some(RelaySessionError::ApprovalRequired)
        );
    }
}
