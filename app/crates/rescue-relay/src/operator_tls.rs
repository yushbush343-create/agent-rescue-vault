//! Explicit local operator TLS enrollment; no public listener, provider,
//! automatic loop, remote approval route, or persistent bearer authority.
use crate::{
    HttpRelayRequest, HttpRelayResponse, RelayHttpStatus, RelayTransportError, ServeOutcome,
    TlsLoopbackRelay,
};
use rescue_core::{
    relay_enrollment_journal::{EnrollmentRow, RelayEnrollmentJournal},
    relay_https_client::RelayEndpointReview,
    relay_mock_backend::MockRelayBackend,
    relay_pairing::{
        IssuedPairing, PairingCancellation, PairingSessionRevocation, RelayPairingRegistry,
    },
    relay_pairing_protocol::{PairingRequest, PairingResponse},
};
use rustls::{
    RootCertStore,
    client::{WebPkiServerVerifier, danger::ServerCertVerifier},
    pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime},
};
use std::{net::SocketAddr, path::Path, sync::Arc, time::Duration};

/// One request's result, with a separate consuming local revocation handle
/// only on successful pairing response delivery. A socket write is not
/// evidence that a remote client received or retained the session.
pub struct OperatorServeOutcome {
    outcome: ServeOutcome,
    revocation: Option<PairingSessionRevocation>,
}
impl OperatorServeOutcome {
    pub fn outcome(&self) -> ServeOutcome {
        self.outcome
    }
    pub fn into_revocation(self) -> Option<PairingSessionRevocation> {
        self.revocation
    }
}

/// Explicit DER CA and leaf/chain/private key. Fixed numeric IPv4 loopback;
/// backend identity is derived, never accepted from the request or operator
/// as an arbitrary digest. Caller explicitly services one connection.
pub struct OperatorTlsRelay {
    tls: TlsLoopbackRelay,
    backend: MockRelayBackend,
    registry: RelayPairingRegistry,
    journal: RelayEnrollmentJournal,
    endpoint_digest: String,
}
impl OperatorTlsRelay {
    pub fn bind(
        root: &Path,
        ca_der: &[u8],
        certificates: Vec<CertificateDer<'static>>,
        key: PrivateKeyDer<'static>,
    ) -> Result<Self, RelayTransportError> {
        let leaf = certificates.first().ok_or(RelayTransportError::Transport)?;
        if certificates.len() > 8
            || certificates
                .iter()
                .any(|c| c.is_empty() || c.len() > 16 * 1024)
            || ca_der.is_empty()
            || ca_der.len() > 16 * 1024
        {
            return Err(RelayTransportError::Transport);
        }
        let mut trust = RootCertStore::empty();
        trust
            .add(CertificateDer::from(ca_der.to_vec()))
            .map_err(|_| RelayTransportError::Transport)?;
        let verifier = WebPkiServerVerifier::builder_with_provider(
            Arc::new(trust),
            Arc::new(rustls::crypto::aws_lc_rs::default_provider()),
        )
        .build()
        .map_err(|_| RelayTransportError::Transport)?;
        let name = ServerName::try_from("127.0.0.1").map_err(|_| RelayTransportError::Transport)?;
        verifier
            .verify_server_cert(leaf, &certificates[1..], &name, &[], UnixTime::now())
            .map_err(|_| RelayTransportError::Transport)?;
        let tls = TlsLoopbackRelay::bind(certificates, key)?;
        let endpoint = RelayEndpointReview::prepare(tls.local_addr()?, "127.0.0.1", ca_der)
            .map_err(|_| RelayTransportError::Transport)?;
        let endpoint_digest = endpoint.digest().to_owned();
        let backend = MockRelayBackend::new(root).map_err(|_| RelayTransportError::Transport)?;
        let registry = backend
            .pairing_registry(&endpoint_digest)
            .map_err(|_| RelayTransportError::Transport)?;
        let journal =
            RelayEnrollmentJournal::open(root).map_err(|_| RelayTransportError::Transport)?;
        journal.list().map_err(|_| RelayTransportError::Transport)?;
        Ok(Self {
            tls,
            backend,
            registry,
            journal,
            endpoint_digest,
        })
    }
    pub fn local_addr(&self) -> Result<SocketAddr, RelayTransportError> {
        self.tls.local_addr()
    }
    pub fn endpoint_digest(&self) -> &str {
        &self.endpoint_digest
    }
    /// Trusted local operator only, never exposed by HTTP.
    pub fn issue_pairing(
        &self,
        project_id: &str,
        approved_backend_digest: &str,
        ttl: Duration,
    ) -> Result<IssuedPairing, RelayTransportError> {
        self.journal
            .issue(&self.registry, project_id, approved_backend_digest, ttl)
            .map_err(|_| RelayTransportError::Transport)
    }
    pub fn cancel_pairing(&self, handle: PairingCancellation) -> Result<(), RelayTransportError> {
        self.journal
            .cancel(&self.registry, handle)
            .map_err(|_| RelayTransportError::Transport)
    }
    pub fn revoke_session(
        &self,
        handle: PairingSessionRevocation,
    ) -> Result<(), RelayTransportError> {
        self.journal
            .revoke_session(&self.registry, handle)
            .map_err(|_| RelayTransportError::Transport)
    }
    pub fn enrollment_history(&self) -> Result<Vec<EnrollmentRow>, RelayTransportError> {
        self.journal
            .list()
            .map_err(|_| RelayTransportError::Transport)
    }
    pub fn serve_once(&self) -> Result<OperatorServeOutcome, RelayTransportError> {
        let mut revocation = None;
        let result = self.tls.serve_operator_once(&self.backend, |request| {
            self.pair_response(request, &mut revocation)
        });
        match result {
            Ok(outcome) => Ok(OperatorServeOutcome {
                outcome,
                revocation,
            }),
            Err(error) => {
                if let Some(handle) = revocation {
                    let _ = self.revoke_session(handle);
                }
                Err(error)
            }
        }
    }
    fn pair_response(
        &self,
        request: HttpRelayRequest,
        revocation: &mut Option<PairingSessionRevocation>,
    ) -> (HttpRelayResponse, ServeOutcome) {
        let deny = || (HttpRelayResponse::mock_denied(), ServeOutcome::Rejected);
        let Ok(typed) = PairingRequest::parse(request.body()) else {
            return deny();
        };
        let project = typed.project_id().to_owned();
        let id = typed.request_id().to_owned();
        let backend = typed.backend_digest().to_owned();
        let Ok(redemption) = self.journal.redeem(&self.registry, typed) else {
            return deny();
        };
        let ttl = redemption.ttl_seconds();
        let (bearer, handle) = redemption.into_parts();
        let header = bearer.into_header();
        let response =
            PairingResponse::new(&project, &id, &backend, header.as_str().to_owned(), ttl)
                .and_then(|r| r.encode())
                .ok()
                .and_then(|mut bytes| {
                    HttpRelayResponse::new(RelayHttpStatus::Ok, std::mem::take(&mut *bytes)).ok()
                });
        match response {
            Some(response) => {
                *revocation = Some(handle);
                (response, ServeOutcome::Handled)
            }
            None => {
                let _ = self.revoke_session(handle);
                deny()
            }
        }
    }
}
