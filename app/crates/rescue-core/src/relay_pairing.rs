//! Trusted host-only pairing issuance/redemption. No route, provider account,
//! credentials, persistence or deployment. Pairing codes are ephemeral
//! 128-bit secrets; only keyed lookup tags are retained. A successful exact
//! redemption consumes the code before issuing a real CatalogRead session.
//! Failure after consumption is not permission to retry.
use crate::{
    relay_pairing_protocol::{PairingCode, PairingRequest},
    relay_protocol::catalog_review_digest,
    relay_session::{RelayBearer, RelaySessionRegistry, RelaySessionRevocationHandle},
};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use thiserror::Error;
use zeroize::Zeroizing;

pub const MAX_PENDING_PAIRINGS: usize = 32;
pub const MAX_PAIRING_TTL: Duration = Duration::from_secs(120);
pub const PAIRING_SESSION_TTL: Duration = Duration::from_secs(120);
const MAX_REDEMPTIONS_PER_WINDOW: usize = 16;
const REDEMPTION_WINDOW: Duration = Duration::from_secs(60);
const MAX_CODE_MISMATCHES: u8 = 3;
type Tag = [u8; 32];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PairingRegistryError {
    #[error("invalid trusted pairing scope or expiry")]
    InvalidScope,
    #[error("pairing unavailable or denied")]
    Denied,
    #[error("pairing rate limit reached; no automatic retry")]
    RateLimited,
    #[error("pairing capacity reached")]
    Capacity,
    #[error("pairing authority unavailable")]
    Unavailable,
}
type Result<T> = std::result::Result<T, PairingRegistryError>;
fn is_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && s.bytes().any(|b| b != b'0')
}
/// Opaque cancellation authority; no code, Debug, Clone or serialization.
pub struct PairingCancellation {
    tag: Tag,
}
/// One explicitly generated code and independent trusted cancellation handle.
pub struct IssuedPairing {
    code: PairingCode,
    cancellation: PairingCancellation,
}
impl IssuedPairing {
    pub fn into_parts(self) -> (PairingCode, PairingCancellation) {
        (self.code, self.cancellation)
    }
}
/// A real scoped local relay session, never a provider/account credential.
/// Only an explicit consuming transfer can expose the bearer for transport.
/// Opaque operator revocation authority, independent of delivered bearer.
/// No Clone/Debug/Serialize or raw access.
pub struct PairingSessionRevocation {
    handle: RelaySessionRevocationHandle,
}
pub struct PairingRedemption {
    bearer: RelayBearer,
    revocation: PairingSessionRevocation,
    expires: Instant,
}
impl PairingRedemption {
    /// Conservative whole seconds remaining at observation, not a fresh
    /// lease. Zero means do not deliver a response; revoke the handle.
    pub fn ttl_seconds(&self) -> u32 {
        self.expires
            .saturating_duration_since(Instant::now())
            .as_secs()
            .min(PAIRING_SESSION_TTL.as_secs()) as u32
    }
    /// Trusted delivery must retain the independent handle for revocation
    /// on response failure or later operator cancellation.
    pub fn into_parts(self) -> (RelayBearer, PairingSessionRevocation) {
        (self.bearer, self.revocation)
    }
    /// Compatibility for explicit local callers that deliberately discard
    /// post-delivery revocation authority. Network delivery uses into_parts.
    pub fn into_bearer(self) -> RelayBearer {
        self.bearer
    }
}
/// Atomically consumed exact code, still not a session. The trusted
/// enrollment journal must reserve before minting. No raw code retained.
pub(crate) struct ClaimedPairingRedemption {
    registry_binding: Tag,
    code_tag: Tag,
    project_id: String,
    expires: Instant,
}
struct Pending {
    project_id: String,
    expires: Instant,
    mismatches: u8,
}
struct State {
    pending: HashMap<Tag, Pending>,
    redemptions: VecDeque<Instant>,
}
/// The independently provisioned reviewed endpoint digest is immutable for
/// this registry. Caller-chosen digest in a request alone grants nothing.
/// The supplied session registry is retained to prevent cross-registry mint.
pub struct RelayPairingRegistry {
    backend_digest: String,
    sessions: Arc<RelaySessionRegistry>,
    key: Zeroizing<[u8; 32]>,
    state: Mutex<State>,
    clock: Box<dyn Fn() -> Instant + Send + Sync>,
}
impl RelayPairingRegistry {
    pub fn new(backend_digest: &str, sessions: Arc<RelaySessionRegistry>) -> Result<Self> {
        Self::with_clock(backend_digest, sessions, Instant::now)
    }
    fn with_clock(
        backend_digest: &str,
        sessions: Arc<RelaySessionRegistry>,
        clock: impl Fn() -> Instant + Send + Sync + 'static,
    ) -> Result<Self> {
        if !is_digest(backend_digest) {
            return Err(PairingRegistryError::InvalidScope);
        }
        let mut key = Zeroizing::new([0u8; 32]);
        getrandom::fill(key.as_mut()).map_err(|_| PairingRegistryError::Unavailable)?;
        Ok(Self {
            backend_digest: backend_digest.into(),
            sessions,
            key,
            state: Mutex::new(State {
                pending: HashMap::new(),
                redemptions: VecDeque::new(),
            }),
            clock: Box::new(clock),
        })
    }
    #[cfg(test)]
    pub(crate) fn with_test_clock(
        backend_digest: &str,
        sessions: Arc<RelaySessionRegistry>,
        clock: impl Fn() -> Instant + Send + Sync + 'static,
    ) -> Result<Self> {
        Self::with_clock(backend_digest, sessions, clock)
    }
    fn tag_bytes(&self, code: &[u8]) -> Tag {
        let mut h = blake3::Hasher::new_keyed(&self.key);
        h.update(b"agent-rescue/relay-pairing-code/v1\0");
        h.update(code);
        *h.finalize().as_bytes()
    }
    fn tag(&self, code: &PairingCode) -> Tag {
        self.tag_bytes(code.as_str().as_bytes())
    }
    fn contains_live_code(&self, state: &State, text: &str) -> bool {
        text.as_bytes().windows(32).any(|window| {
            let mut canonical = Zeroizing::new([0u8; 32]);
            for (out, input) in canonical.iter_mut().zip(window) {
                if !input.is_ascii_hexdigit() {
                    return false;
                }
                *out = input.to_ascii_lowercase();
            }
            state
                .pending
                .contains_key(&self.tag_bytes(canonical.as_ref()))
        })
    }
    /// Trusted local operator only; never expose this as a wire endpoint.
    /// Exact independently retained backend digest, project, and finite TTL
    /// are needed. The code is returned once, never retained by the registry.
    pub fn issue(
        &self,
        project_id: &str,
        approved_backend_digest: &str,
        ttl: Duration,
    ) -> Result<IssuedPairing> {
        if approved_backend_digest != self.backend_digest
            || ttl.is_zero()
            || ttl > MAX_PAIRING_TTL
            || catalog_review_digest(project_id, "10000000000000000000000000000000").is_err()
            || self
                .sessions
                .contains_live_bearer(project_id)
                .map_err(|_| PairingRegistryError::Unavailable)?
        {
            return Err(PairingRegistryError::InvalidScope);
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| PairingRegistryError::Unavailable)?;
        let now = (self.clock)();
        state.pending.retain(|_, p| now < p.expires);
        if self.contains_live_code(&state, project_id) {
            return Err(PairingRegistryError::InvalidScope);
        }
        if state.pending.len() >= MAX_PENDING_PAIRINGS {
            return Err(PairingRegistryError::Capacity);
        }
        let expires = now
            .checked_add(ttl)
            .ok_or(PairingRegistryError::InvalidScope)?;
        let code = PairingCode::generate().map_err(|_| PairingRegistryError::Unavailable)?;
        code.rejects_metadata(&[project_id, &self.backend_digest])
            .map_err(|_| PairingRegistryError::Unavailable)?;
        let tag = self.tag(&code);
        if state.pending.contains_key(&tag) {
            return Err(PairingRegistryError::Unavailable);
        }
        state.pending.insert(
            tag,
            Pending {
                project_id: project_id.into(),
                expires,
                mismatches: 0,
            },
        );
        Ok(IssuedPairing {
            code,
            cancellation: PairingCancellation { tag },
        })
    }
    /// Trusted cancellation of an outstanding code, not retroactive session
    /// revocation. A redemption that already consumed it cannot be cancelled.
    pub fn cancel(&self, handle: PairingCancellation) -> Result<()> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| PairingRegistryError::Unavailable)?;
        let now = (self.clock)();
        state.pending.retain(|_, p| now < p.expires);
        state
            .pending
            .remove(&handle.tag)
            .map(|_| ())
            .ok_or(PairingRegistryError::Denied)
    }
    /// Trusted local caller may discard an undelivered redemption after a
    /// failed durable audit. No bearer is returned; revoke before drop.
    pub fn discard_redemption(&self, redemption: PairingRedemption) -> Result<()> {
        self.revoke_session(redemption.revocation)
    }
    /// Trusted operator revocation after delivery, with no raw bearer.
    /// The handle is consuming and bound to the exact issuing registry.
    pub fn revoke_session(&self, handle: PairingSessionRevocation) -> Result<()> {
        self.sessions
            .revoke_paired_catalog(handle.handle)
            .map_err(|_| PairingRegistryError::Denied)
    }
    fn registry_binding(&self) -> Tag {
        *blake3::keyed_hash(&self.key, b"agent-rescue/relay-pairing-claim-registry/v1\0").as_bytes()
    }
    /// Trusted local convenience. Network enrollment must use the atomic
    /// claim first, durable journal reservation, then fixed mint boundary.
    pub fn redeem(&self, request: PairingRequest) -> Result<PairingRedemption> {
        let claim = self.claim_redemption(request)?;
        self.mint_redemption(claim)
    }
    /// Validate/consume the exact live code before any durable allocation or
    /// session mint. Invalid, replayed, or rate-limited requests produce no
    /// claim. Dropping a claim never restores its spent code.
    pub(crate) fn claim_redemption(
        &self,
        request: PairingRequest,
    ) -> Result<ClaimedPairingRedemption> {
        let project = request.project_id().to_owned();
        let backend_matches = request.backend_digest() == self.backend_digest;
        let request_id = request.request_id().to_owned();
        let reviewed_backend = request.backend_digest().to_owned();
        let code = request.into_code();
        let tag = self.tag(&code);
        drop(code);
        let mut state = self
            .state
            .lock()
            .map_err(|_| PairingRegistryError::Unavailable)?;
        let now = (self.clock)();
        state.pending.retain(|_, p| now < p.expires);
        while state
            .redemptions
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= REDEMPTION_WINDOW)
        {
            state.redemptions.pop_front();
        }
        if state.redemptions.len() >= MAX_REDEMPTIONS_PER_WINDOW {
            return Err(PairingRegistryError::RateLimited);
        }
        state.redemptions.push_back(now);
        if [&project, &request_id, &reviewed_backend]
            .iter()
            .any(|field| self.contains_live_code(&state, field))
        {
            return Err(PairingRegistryError::Denied);
        }
        // Reject currently live relay bearer echoes before producing a
        // journal-eligible claim. No raw bearer leaves the session registry.
        for field in [&project, &request_id, &reviewed_backend] {
            if self
                .sessions
                .contains_live_bearer(field)
                .map_err(|_| PairingRegistryError::Unavailable)?
            {
                return Err(PairingRegistryError::Denied);
            }
        }
        let pending = state
            .pending
            .get_mut(&tag)
            .ok_or(PairingRegistryError::Denied)?;
        if !backend_matches || pending.project_id != project {
            pending.mismatches += 1;
            if pending.mismatches >= MAX_CODE_MISMATCHES {
                state.pending.remove(&tag);
            }
            return Err(PairingRegistryError::Denied);
        }
        let pending = state
            .pending
            .remove(&tag)
            .ok_or(PairingRegistryError::Denied)?;
        Ok(ClaimedPairingRedemption {
            registry_binding: self.registry_binding(),
            code_tag: tag,
            project_id: project,
            expires: pending.expires,
        })
    }
    /// Trusted fixed wrapper calls this only after reserving a valid claim
    /// durably. Rechecks issuer and code expiry, consumes claim before
    /// minting actual CatalogRead bearer. No auto retry or scope elevation.
    pub(crate) fn mint_redemption(
        &self,
        claim: ClaimedPairingRedemption,
    ) -> Result<PairingRedemption> {
        if claim.registry_binding != self.registry_binding() || (self.clock)() >= claim.expires {
            return Err(PairingRegistryError::Denied);
        }
        let (bearer, handle, expires) = self
            .sessions
            .issue_paired_catalog_before(&claim.project_id, PAIRING_SESSION_TTL, claim.expires)
            .map_err(|_| PairingRegistryError::Unavailable)?;
        // No encoded bearer is exposed to pairing registry. Check presented
        // and currently live pairing code tags before delivering it.
        let collision = match self.state.lock() {
            Ok(mut state) => {
                let now = (self.clock)();
                state.pending.retain(|_, p| now < p.expires);
                let mut tags = state.pending.keys().copied().collect::<Vec<_>>();
                tags.push(claim.code_tag);
                bearer.collides_with_pairing_tags(&self.key, &tags)
            }
            Err(_) => true,
        };
        if collision
            || (self.clock)() >= claim.expires
            || expires.saturating_duration_since(Instant::now()).as_secs() == 0
        {
            let _ = self.sessions.revoke_paired_catalog(handle);
            return Err(PairingRegistryError::Denied);
        }
        Ok(PairingRedemption {
            bearer,
            revocation: PairingSessionRevocation { handle },
            expires,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_backend_and_ttl_rejected() {
        let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        assert!(RelayPairingRegistry::new("bad", sessions.clone()).is_err());
        let registry = RelayPairingRegistry::new(&"a".repeat(64), sessions).unwrap();
        assert!(
            registry
                .issue("project", &"b".repeat(64), Duration::from_secs(30))
                .is_err()
        );
        assert!(
            registry
                .issue("project", &"a".repeat(64), Duration::ZERO)
                .is_err()
        );
    }
}

#[cfg(test)]
mod redemption_tests {
    use super::*;
    use crate::relay_session::RelayScope;
    fn backend() -> String {
        "a".repeat(64)
    }
    fn request(code: &str, project: &str, digest: &str, id: u64) -> PairingRequest {
        PairingRequest::new(
            project,
            &format!("{id:032x}"),
            digest,
            PairingCode::from_transfer(code.to_owned()).unwrap(),
        )
        .unwrap()
    }
    #[test]
    fn redemption_ttl_is_remaining_floor_not_renewed() {
        let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        let registry = RelayPairingRegistry::new(&backend(), sessions).unwrap();
        let (code, _) = registry
            .issue("project", &backend(), MAX_PAIRING_TTL)
            .unwrap()
            .into_parts();
        let t = code.into_transfer();
        let mut redemption = registry
            .redeem(request(t.as_str(), "project", &backend(), 1))
            .unwrap();
        assert!((1..=120).contains(&redemption.ttl_seconds()));
        redemption.expires = Instant::now() + Duration::from_millis(500);
        assert_eq!(redemption.ttl_seconds(), 0);
        registry.discard_redemption(redemption).unwrap();
    }
    #[test]
    fn valid_claim_is_spent_and_cannot_mint_in_other_registry_or_after_expiry() {
        let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        let clock = Arc::new(Mutex::new(Instant::now()));
        let c = clock.clone();
        let registry =
            RelayPairingRegistry::with_test_clock(&backend(), sessions.clone(), move || {
                *c.lock().unwrap()
            })
            .unwrap();
        let foreign = RelayPairingRegistry::new(&backend(), sessions).unwrap();
        let (code, _) = registry
            .issue("project", &backend(), MAX_PAIRING_TTL)
            .unwrap()
            .into_parts();
        let t = code.into_transfer();
        let claim = registry
            .claim_redemption(request(t.as_str(), "project", &backend(), 1))
            .unwrap();
        assert!(foreign.mint_redemption(claim).is_err());
        assert!(
            registry
                .claim_redemption(request(t.as_str(), "project", &backend(), 2))
                .is_err()
        );
        let (code, _) = registry
            .issue("project", &backend(), Duration::from_secs(1))
            .unwrap()
            .into_parts();
        let t = code.into_transfer();
        let claim = registry
            .claim_redemption(request(t.as_str(), "project", &backend(), 3))
            .unwrap();
        *clock.lock().unwrap() += Duration::from_secs(1);
        assert!(registry.mint_redemption(claim).is_err());
        assert!(
            registry
                .claim_redemption(request(t.as_str(), "project", &backend(), 4))
                .is_err()
        );
    }
    #[test]
    fn post_delivery_revocation_handle_denies_actual_backend_catalog_scope() {
        use crate::{
            relay_mock_backend::MockRelayBackend,
            relay_protocol::{RelayCatalogRequest, RelayRequest},
        };
        use std::{fs, os::unix::fs::PermissionsExt};
        let root = tempfile::tempdir().unwrap();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let backend = MockRelayBackend::new(root.path()).unwrap();
        let registry = backend.pairing_registry(&backend_digest()).unwrap();
        let (code, _) = registry
            .issue("project", &backend_digest(), MAX_PAIRING_TTL)
            .unwrap()
            .into_parts();
        let t = code.into_transfer();
        let redemption = registry
            .redeem(request(t.as_str(), "project", &backend_digest(), 1))
            .unwrap();
        let (bearer, handle) = redemption.into_parts();
        let req =
            || RelayRequest::Catalog(RelayCatalogRequest::new("project", &"a".repeat(32)).unwrap());
        assert!(backend.handle(&bearer, req()).is_ok());
        registry.revoke_session(handle).unwrap();
        assert!(
            backend
                .handle(
                    &bearer,
                    RelayRequest::Catalog(
                        RelayCatalogRequest::new("project", &"b".repeat(32)).unwrap()
                    )
                )
                .is_err()
        );
    }
    fn backend_digest() -> String {
        backend()
    }
    #[test]
    fn actual_catalog_only_session_one_time_replay_cancel_and_foreign_registry() {
        let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        let registry = RelayPairingRegistry::new(&backend(), sessions.clone()).unwrap();
        let other = RelayPairingRegistry::new(&backend(), sessions.clone()).unwrap();
        let (code, cancel) = registry
            .issue("project", &backend(), Duration::from_secs(30))
            .unwrap()
            .into_parts();
        let transfer = code.into_transfer();
        assert!(other.cancel(cancel).is_err());
        let raw = transfer.as_str();
        let successes = std::thread::scope(|s| {
            let jobs = (1..=8)
                .map(|i| {
                    let registry = &registry;
                    s.spawn(move || registry.redeem(request(raw, "project", &backend(), i)).ok())
                })
                .collect::<Vec<_>>();
            jobs.into_iter()
                .filter_map(|j| j.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(successes.len(), 1);
        let redemption = successes.into_iter().next().unwrap();
        assert!((1..=120).contains(&redemption.ttl_seconds()));
        let bearer = redemption.into_bearer();
        assert!(
            sessions
                .validate_scope(&bearer, "project", RelayScope::CatalogRead)
                .is_ok()
        );
        assert!(
            sessions
                .validate_scope(&bearer, "project", RelayScope::TextApproval)
                .is_err()
        );
        assert!(
            sessions
                .validate_scope(&bearer, "other", RelayScope::CatalogRead)
                .is_err()
        );
        assert!(
            registry
                .redeem(request(raw, "project", &backend(), 9))
                .is_err()
        );
        let (code, cancel) = registry
            .issue("project", &backend(), Duration::from_secs(30))
            .unwrap()
            .into_parts();
        let transfer = code.into_transfer();
        registry.cancel(cancel).unwrap();
        assert!(
            registry
                .redeem(request(transfer.as_str(), "project", &backend(), 10))
                .is_err()
        );
    }
    #[test]
    fn wrong_backend_project_burn_and_rate_bound_expiry() {
        let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        let clock = Arc::new(Mutex::new(Instant::now()));
        let c = clock.clone();
        let registry =
            RelayPairingRegistry::with_clock(&backend(), sessions, move || *c.lock().unwrap())
                .unwrap();
        let (code, _) = registry
            .issue("project", &backend(), Duration::from_secs(30))
            .unwrap()
            .into_parts();
        let transfer = code.into_transfer();
        for i in 1..=3 {
            assert!(
                registry
                    .redeem(request(transfer.as_str(), "wrong", &"b".repeat(64), i))
                    .is_err()
            );
        }
        assert!(
            registry
                .redeem(request(transfer.as_str(), "project", &backend(), 4))
                .is_err()
        );
        for i in 5..=16 {
            assert!(
                registry
                    .redeem(request(&"f".repeat(32), "project", &backend(), i))
                    .is_err()
            );
        }
        let (code, _) = registry
            .issue("project", &backend(), MAX_PAIRING_TTL)
            .unwrap()
            .into_parts();
        let transfer = code.into_transfer();
        assert!(matches!(
            registry.redeem(request(transfer.as_str(), "project", &backend(), 17)),
            Err(PairingRegistryError::RateLimited)
        ));
        *clock.lock().unwrap() += Duration::from_secs(61);
        assert!(
            registry
                .redeem(request(transfer.as_str(), "project", &backend(), 18))
                .is_ok()
        );
        let (code, _) = registry
            .issue("project", &backend(), Duration::from_secs(1))
            .unwrap()
            .into_parts();
        let transfer = code.into_transfer();
        *clock.lock().unwrap() += Duration::from_secs(1);
        assert!(
            registry
                .redeem(request(transfer.as_str(), "project", &backend(), 19))
                .is_err()
        );
    }
    #[test]
    fn bounded_pending_and_session_failure_spends_code() {
        let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        let registry = RelayPairingRegistry::new(&backend(), sessions.clone()).unwrap();
        let mut minted = Vec::new();
        for _ in 0..MAX_PENDING_PAIRINGS {
            minted.push(
                registry
                    .issue("project", &backend(), MAX_PAIRING_TTL)
                    .unwrap(),
            );
        }
        assert!(matches!(
            registry.issue("project", &backend(), MAX_PAIRING_TTL),
            Err(PairingRegistryError::Capacity)
        ));
        let (code, cancel) = minted.pop().unwrap().into_parts();
        drop(code);
        registry.cancel(cancel).unwrap();
        let (code, _) = registry
            .issue("project", &backend(), MAX_PAIRING_TTL)
            .unwrap()
            .into_parts();
        let transfer = code.into_transfer();
        let mut sessions_held = Vec::new();
        for _ in 0..crate::relay_session::MAX_RELAY_SESSIONS {
            sessions_held.push(
                sessions
                    .issue("project", RelayScope::CatalogRead, Duration::from_secs(120))
                    .unwrap(),
            );
        }
        assert!(
            registry
                .redeem(request(transfer.as_str(), "project", &backend(), 1))
                .is_err()
        );
        sessions.revoke(&sessions_held.pop().unwrap()).unwrap();
        assert!(
            registry
                .redeem(request(transfer.as_str(), "project", &backend(), 2))
                .is_err()
        );
    }
}

#[cfg(test)]
mod echo_tests {
    use super::*;
    #[test]
    fn live_session_bearer_echo_never_creates_claim_or_burns_code() {
        use crate::relay_session::RelayScope;
        let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        let digest = "a".repeat(64);
        let registry = RelayPairingRegistry::new(&digest, sessions.clone()).unwrap();
        let issued = sessions
            .issue("other", RelayScope::CatalogRead, Duration::from_secs(60))
            .unwrap();
        let header = issued.into_header();
        let raw = header.as_str().strip_prefix("Bearer ").unwrap();
        let (code, _) = registry
            .issue("project", &digest, MAX_PAIRING_TTL)
            .unwrap()
            .into_parts();
        let t = code.into_transfer();
        for i in 1..=3 {
            let req = PairingRequest::new(
                "project",
                &format!("{i:032x}"),
                raw,
                PairingCode::from_transfer(t.as_str().to_owned()).unwrap(),
            )
            .unwrap();
            assert!(registry.claim_redemption(req).is_err());
        }
        let valid = PairingRequest::new(
            "project",
            &"4".repeat(32),
            &digest,
            PairingCode::from_transfer(t.as_str().to_owned()).unwrap(),
        )
        .unwrap();
        assert!(registry.redeem(valid).is_ok());
    }
    #[test]
    fn live_other_code_metadata_echo_is_denied_without_consuming_valid_code() {
        let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
        let digest = "a".repeat(64);
        let registry = RelayPairingRegistry::new(&digest, sessions).unwrap();
        let (code1, _) = registry
            .issue("project", &digest, MAX_PAIRING_TTL)
            .unwrap()
            .into_parts();
        let t1 = code1.into_transfer();
        assert!(
            registry
                .issue(t1.as_str(), &digest, MAX_PAIRING_TTL)
                .is_err()
        );
        let (code2, _) = registry
            .issue("project", &digest, MAX_PAIRING_TTL)
            .unwrap()
            .into_parts();
        let t2 = code2.into_transfer();
        let echoed = PairingRequest::new(
            "project",
            t1.as_str(),
            &digest,
            PairingCode::from_transfer(t2.as_str().to_owned()).unwrap(),
        )
        .unwrap();
        assert!(registry.redeem(echoed).is_err());
        let valid = PairingRequest::new(
            "project",
            &"1".repeat(32),
            &digest,
            PairingCode::from_transfer(t2.as_str().to_owned()).unwrap(),
        )
        .unwrap();
        assert!(registry.redeem(valid).is_ok());
    }
}
