use super::*;
mod enrollment;
mod native_staging;
use crate::relay_pairing_protocol::{
    MAX_PAIRING_WIRE_BYTES, PairingCode, PairingRequest, PairingResponse,
};
pub use enrollment::*;
pub use native_staging::*;

/// Bounded non-secret configuration received from an untrusted enrollment
/// source. This is not an approved endpoint: the expected fingerprint and
/// project must come from a separately trusted operator/channel. The input
/// carries no expected fingerprint, secret, or authority to self-certify.
pub struct RelayEnrollmentConfig {
    endpoint: RelayEndpointReview,
    project: String,
}
impl RelayEnrollmentConfig {
    pub fn prepare(
        address: SocketAddr,
        server_name: &str,
        ca_der: &[u8],
        project_id: &str,
    ) -> Result<Self, RelayClientError> {
        if crate::relay_protocol::key_shaped(server_name) {
            return Err(RelayClientError::CredentialEcho);
        }
        let endpoint = RelayEndpointReview::prepare(address, server_name, ca_der)?;
        RelayCatalogRequest::new(project_id, "11111111111111111111111111111111")
            .map_err(|_| RelayClientError::ReviewUnavailable)?;
        Ok(Self {
            endpoint,
            project: project_id.into(),
        })
    }
    /// The caller must obtain both expected values independently from its
    /// trusted operator. Equality verifies binding, not channel provenance.
    pub fn review(
        self,
        expected_endpoint_digest: &str,
        expected_project: &str,
    ) -> Result<ReviewedRelayEnrollment, RelayClientError> {
        if self.endpoint.digest() != expected_endpoint_digest || self.project != expected_project {
            return Err(RelayClientError::ReviewMismatch);
        }
        Ok(ReviewedRelayEnrollment(self))
    }
}

/// Consumed only for one exact pairing review; no raw code or network yet.
pub struct ReviewedRelayEnrollment(RelayEnrollmentConfig);
impl ReviewedRelayEnrollment {
    pub fn prepare_pairing(
        self,
        request_id: &str,
        code: PairingCode,
        ttl: Duration,
    ) -> Result<RelayPairingReview, RelayClientError> {
        RelayPairingReview::prepare(self.0.endpoint, &self.0.project, request_id, code, ttl)
    }
}

/// One explicit pairing review. Secret code has no accessor, is never shown
/// or persisted, and is consumed at dispatch. No provider or text permission.
/// Created only from independently reviewed enrollment.
///
/// ```compile_fail
/// use rescue_core::relay_https_client::{RelayEndpointReview, RelayPairingReview};
/// use rescue_core::relay_pairing_protocol::PairingCode;
/// fn bypass(endpoint: RelayEndpointReview, code: PairingCode) {
///     let _ = RelayPairingReview::prepare(endpoint, "project", "11111111111111111111111111111111", code, std::time::Duration::from_secs(30));
/// }
/// ```
pub struct RelayPairingReview {
    endpoint: RelayEndpointReview,
    request: PairingRequest,
    expires: Instant,
    digest: String,
}
impl RelayPairingReview {
    fn prepare(
        endpoint: RelayEndpointReview,
        project_id: &str,
        request_id: &str,
        code: PairingCode,
        ttl: Duration,
    ) -> Result<Self, RelayClientError> {
        if ttl.is_zero() || ttl > MAX_CATALOG_REVIEW_TTL {
            return Err(RelayClientError::Expired);
        }
        let expires = Instant::now()
            .checked_add(ttl)
            .ok_or(RelayClientError::Expired)?;
        let request = PairingRequest::new(project_id, request_id, endpoint.digest(), code)
            .map_err(|_| RelayClientError::CredentialEcho)?;
        let mut nonce = [0u8; 32];
        getrandom::fill(&mut nonce).map_err(|_| RelayClientError::ReviewUnavailable)?;
        let mut hash = blake3::Hasher::new();
        hash.update(b"agent-rescue/pair-consent/v1\0POST /v1/pair\0");
        for value in [endpoint.digest(), project_id, request_id] {
            hash.update(&(value.len() as u64).to_le_bytes());
            hash.update(value.as_bytes());
        }
        hash.update(&nonce);
        hash.update(&ttl.as_nanos().to_le_bytes());
        let digest = hash.finalize().to_hex().to_string();
        request
            .reject_code_echo(&[
                endpoint.server_name(),
                endpoint.ca_digest(),
                endpoint.digest(),
                &endpoint.address.to_string(),
                &digest,
            ])
            .map_err(|_| RelayClientError::CredentialEcho)?;
        Ok(Self {
            endpoint,
            request,
            expires,
            digest,
        })
    }
    pub fn endpoint(&self) -> &RelayEndpointReview {
        &self.endpoint
    }
    pub fn project_id(&self) -> &str {
        self.request.project_id()
    }
    pub fn request_id(&self) -> &str {
        self.request.request_id()
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn remaining(&self) -> Duration {
        self.expires.saturating_duration_since(Instant::now())
    }
    pub fn confirm(
        self,
        reviewed_digest: &str,
    ) -> Result<AuthorizedRelayPairing, RelayClientError> {
        if self.digest != reviewed_digest {
            return Err(RelayClientError::ReviewMismatch);
        }
        if self.remaining().is_zero() {
            return Err(RelayClientError::Expired);
        }
        Ok(AuthorizedRelayPairing {
            review: self,
            cancellation: RelayCatalogCancellation(Arc::new(AtomicU8::new(PENDING))),
        })
    }
}

pub struct AuthorizedRelayPairing {
    review: RelayPairingReview,
    cancellation: RelayCatalogCancellation,
}
impl AuthorizedRelayPairing {
    pub fn cancellation(&self) -> RelayCatalogCancellation {
        self.cancellation.clone()
    }
    pub fn send(self) -> Result<PairedCatalogSession, RelayClientError> {
        if self.review.remaining().is_zero() {
            self.cancellation.cancel();
            return Err(RelayClientError::Expired);
        }
        self.cancellation
            .0
            .compare_exchange(PENDING, DISPATCHED, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| RelayClientError::Cancelled)?;
        if log::STATIC_MAX_LEVEL != log::LevelFilter::Off {
            return Err(RelayClientError::LoggingUnsafe);
        }
        let RelayPairingReview {
            endpoint,
            request,
            expires,
            ..
        } = self.review;
        let body = request.encode().map_err(|_| RelayClientError::Response)?;
        let now = Instant::now();
        let deadline = expires.min(now + TIMEOUT);
        let timeout = deadline
            .checked_duration_since(now)
            .filter(|d| !d.is_zero())
            .ok_or(RelayClientError::Expired)?;
        let socket = TcpStream::connect_timeout(&endpoint.address, timeout).map_err(transport)?;
        let mut socket = DeadlineSocket { socket, deadline };
        let mut tls = ClientConnection::new(endpoint.config.clone(), endpoint.name.clone())
            .map_err(|_| RelayClientError::Transport)?;
        while tls.is_handshaking() {
            tls.complete_io(&mut socket).map_err(transport)?;
        }
        if Instant::now() >= expires {
            return Err(RelayClientError::Expired);
        }
        let mut stream = StreamOwned::new(tls, socket);
        let header = format!(
            "POST /v1/pair HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            endpoint.address,
            body.len()
        );
        stream.write_all(header.as_bytes()).map_err(transport)?;
        stream.write_all(&body).map_err(transport)?;
        stream.flush().map_err(transport)?;
        drop(body);
        let raw = read_bounded_reply(&mut stream, MAX_PAIRING_WIRE_BYTES)?;
        // A peer must never reflect the pairing code, including as part of
        // the newly issued bearer or any metadata. Strict borrowed JSON also
        // rejects escaped strings, so raw and parsed checks align.
        let raw_str = std::str::from_utf8(&raw).map_err(|_| RelayClientError::Response)?;
        request
            .reject_code_echo(&[raw_str])
            .map_err(|_| RelayClientError::Response)?;
        let response = PairingResponse::parse(&raw).map_err(|_| RelayClientError::Response)?;
        if response.project_id() != request.project_id()
            || response.request_id() != request.request_id()
            || response.backend_digest() != request.backend_digest()
        {
            return Err(RelayClientError::Response);
        }
        let session_expires = now
            .checked_add(Duration::from_secs(u64::from(response.ttl_seconds())))
            .ok_or(RelayClientError::Response)?;
        if Instant::now() >= session_expires {
            return Err(RelayClientError::Response);
        }
        let project = request.project_id().to_owned();
        let bearer = RelayClientBearer(response.into_bearer_header());
        reject_endpoint_echo(&endpoint, &bearer).map_err(|_| RelayClientError::Response)?;
        if contains_bearer(project.as_bytes(), &bearer).map_err(|_| RelayClientError::Response)? {
            return Err(RelayClientError::Response);
        }
        Ok(PairedCatalogSession {
            endpoint,
            project,
            bearer,
            expires: session_expires,
        })
    }
}

/// Opaque in-memory pairing result, fixed catalog scope and single-use local
/// transfer. Server session expiry/authority remains independently enforced.
/// No public path extracts the session bearer.
///
/// ```compile_fail
/// use rescue_core::relay_https_client::PairedCatalogSession;
/// fn extract(session: PairedCatalogSession) { let _ = session.bearer; }
/// ```
pub struct PairedCatalogSession {
    endpoint: RelayEndpointReview,
    project: String,
    bearer: RelayClientBearer,
    expires: Instant,
}
impl PairedCatalogSession {
    pub fn project_id(&self) -> &str {
        &self.project
    }
    pub fn remaining(&self) -> Duration {
        self.expires.saturating_duration_since(Instant::now())
    }
    /// Locally discard this ephemeral session. No remote revocation is
    /// attempted or claimed; server expiry remains authoritative.
    pub fn disconnect(self) {}

    pub fn review_fresh_catalog(
        self,
        ttl: Duration,
    ) -> Result<PairedCatalogReview, RelayClientError> {
        use std::fmt::Write;
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|_| RelayClientError::ReviewUnavailable)?;
        let mut request_id = String::with_capacity(32);
        for byte in random {
            write!(&mut request_id, "{byte:02x}")
                .map_err(|_| RelayClientError::ReviewUnavailable)?;
        }
        self.review_catalog(&request_id, ttl)
    }
    pub fn review_catalog(
        self,
        request_id: &str,
        ttl: Duration,
    ) -> Result<PairedCatalogReview, RelayClientError> {
        let remaining = self.remaining();
        if remaining.is_zero() || ttl.is_zero() {
            return Err(RelayClientError::Expired);
        }
        let mut review = RelayCatalogReview::prepare(
            self.endpoint,
            &self.project,
            request_id,
            ttl.min(remaining),
        )?;
        review.expires = review.expires.min(self.expires);
        review.validate_bearer_for_review(&self.bearer)?;
        Ok(PairedCatalogReview {
            review,
            bearer: self.bearer,
        })
    }
}

/// Scoped catalog review retains the bearer privately. No transfer accessor,
/// text operation, automatic renewal, retry, or durable storage.
pub struct PairedCatalogReview {
    review: RelayCatalogReview,
    bearer: RelayClientBearer,
}
impl PairedCatalogReview {
    pub fn endpoint(&self) -> &RelayEndpointReview {
        self.review.endpoint()
    }
    pub fn project_id(&self) -> &str {
        self.review.project_id()
    }
    pub fn request_id(&self) -> &str {
        self.review.request_id()
    }
    pub fn digest(&self) -> &str {
        self.review.digest()
    }
    pub fn remaining(&self) -> Duration {
        self.review.remaining()
    }
    pub fn disconnect(self) {}
    pub fn confirm(self, digest: &str) -> Result<AuthorizedRelayCatalog, RelayClientError> {
        self.review.confirm(digest, self.bearer)
    }
}
