//! Explicit local operator TLS enrollment; no public listener, provider,
//! automatic loop, remote approval route, or persistent bearer authority.
use crate::{
    HttpRelayRequest, HttpRelayResponse, RelayHttpStatus, RelayTransportError, ServeOutcome,
    TlsLoopbackRelay, tls::take_guarded_private_key,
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
use std::{
    net::SocketAddr,
    path::Path,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

use zeroize::Zeroizing;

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

fn validate_identity(
    ca_der: &[u8],
    certificates: &[CertificateDer<'static>],
    server_name: &str,
) -> Result<(), RelayTransportError> {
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
    let name =
        ServerName::try_from(server_name.to_owned()).map_err(|_| RelayTransportError::Transport)?;
    verifier
        .verify_server_cert(leaf, &certificates[1..], &name, &[], UnixTime::now())
        .map_err(|_| RelayTransportError::Transport)?;
    Ok(())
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
        let mut key = Zeroizing::new(key);
        validate_identity(ca_der, &certificates, "127.0.0.1")?;
        let tls = TlsLoopbackRelay::bind(certificates, take_guarded_private_key(&mut key))?;
        Self::from_bound(root, ca_der, tls, "127.0.0.1")
    }

    /// Private binding is accessible only inside the exact authorized run.
    /// CA/SAN and existing private journals are validated before listener bind.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(crate) fn bind_private(
        root: &Path,
        network: crate::PrivateRelayNetwork,
        ca_der: &[u8],
        certificates: Vec<CertificateDer<'static>>,
        key: PrivateKeyDer<'static>,
    ) -> Result<Self, RelayTransportError> {
        let mut key = Zeroizing::new(key);
        let name = network.local().ip().to_string();
        validate_identity(ca_der, &certificates, &name)?;
        let journal =
            RelayEnrollmentJournal::open(root).map_err(|_| RelayTransportError::Transport)?;
        journal.list().map_err(|_| RelayTransportError::Transport)?;
        let backend = MockRelayBackend::new(root).map_err(|_| RelayTransportError::Transport)?;
        let expected = SocketAddr::V4(network.local());
        let endpoint = RelayEndpointReview::prepare(expected, &name, ca_der)
            .map_err(|_| RelayTransportError::Transport)?;
        let endpoint_digest = endpoint.digest().to_owned();
        let registry = backend
            .pairing_registry(&endpoint_digest)
            .map_err(|_| RelayTransportError::Transport)?;
        // The TLS binder validates the exact leaf/key and binds only the
        // reviewed non-wildcard private IPv4 socket/peer, without fallback.
        let tls = TlsLoopbackRelay::bind_private(
            network,
            certificates,
            take_guarded_private_key(&mut key),
        )?;
        if tls.local_addr()? != expected {
            return Err(RelayTransportError::Transport);
        }
        Ok(Self {
            tls,
            backend,
            registry,
            journal,
            endpoint_digest,
        })
    }

    fn from_bound(
        root: &Path,
        ca_der: &[u8],
        tls: TlsLoopbackRelay,
        server_name: &str,
    ) -> Result<Self, RelayTransportError> {
        let endpoint = RelayEndpointReview::prepare(tls.local_addr()?, server_name, ca_der)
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
        self.serve_once_until(None)
    }
    pub(crate) fn serve_once_until(
        &self,
        limit: Option<(Instant, Arc<AtomicBool>)>,
    ) -> Result<OperatorServeOutcome, RelayTransportError> {
        let mut revocation = None;
        let result = self
            .tls
            .serve_operator_once_until(&self.backend, limit, |request| {
                self.pair_response(request, &mut revocation)
            });
        self.finish_delivery(result, revocation)
    }
    fn finish_delivery(
        &self,
        result: Result<ServeOutcome, RelayTransportError>,
        revocation: Option<PairingSessionRevocation>,
    ) -> Result<OperatorServeOutcome, RelayTransportError> {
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

#[cfg(all(test, unix))]
mod delivery_tests {
    use super::*;
    use rescue_core::{
        relay_enrollment_journal::{EnrollmentAction, EnrollmentObservation},
        relay_pairing_protocol::PairingCode,
    };
    use rustls::{ClientConfig, ClientConnection, StreamOwned, pki_types::PrivatePkcs8KeyDer};
    use std::{
        io::Write,
        net::{Shutdown, TcpStream},
        os::unix::fs::PermissionsExt,
        sync::{atomic::Ordering, mpsc},
        thread,
    };
    #[test]
    fn actual_tls_aborted_delivery_revokes_after_mint() {
        run_aborted_delivery(true);
    }
    #[test]
    fn actual_tls_aborted_static_denial_is_still_locally_rejected() {
        run_aborted_delivery(false);
    }
    fn run_aborted_delivery(expect_mint: bool) {
        // Deterministically abort after the actual TLS request has been handled,
        // before response write. Cancellation prevents any buffered reply.
        let ca = include_bytes!("../tests/fixtures/tls/fixture-ca.der");
        let cert = include_bytes!("../tests/fixtures/tls/fixture-server.der");
        let key = include_bytes!("../tests/fixtures/tls/fixture-server-key.der");
        let root = tempfile::tempdir().unwrap();
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let server = OperatorTlsRelay::bind(
            root.path(),
            ca,
            vec![CertificateDer::from(cert.to_vec())],
            PrivatePkcs8KeyDer::from(key.to_vec()).into(),
        )
        .unwrap();
        let code = if expect_mint {
            server
                .issue_pairing(
                    "fixture-project",
                    server.endpoint_digest(),
                    Duration::from_secs(30),
                )
                .unwrap()
                .into_parts()
                .0
        } else {
            PairingCode::from_transfer("a".repeat(32)).unwrap()
        };
        let transfer = code.into_transfer();
        let request = PairingRequest::new(
            "fixture-project",
            "11111111111111111111111111111111",
            server.endpoint_digest(),
            PairingCode::from_transfer(transfer.as_str().to_owned()).unwrap(),
        )
        .unwrap()
        .encode()
        .unwrap();
        let addr = server.local_addr().unwrap();
        let (minted_tx, minted_rx) = mpsc::sync_channel(0);
        let (abort_tx, abort_rx) = mpsc::sync_channel(0);
        let cancelled = Arc::new(AtomicBool::new(false));
        thread::scope(|scope| {
            let server_ref = &server;
            let cancel_ref = cancelled.clone();
            let server_task = scope.spawn(move || {
                let server = server_ref;
                let mut revocation = None;
                let result = server.tls.serve_operator_once_until(
                    &server.backend,
                    Some((Instant::now() + Duration::from_secs(5), cancel_ref.clone())),
                    |request| {
                        let response = server.pair_response(request, &mut revocation);
                        assert_eq!(revocation.is_some(), expect_mint);
                        minted_tx.send(()).unwrap();
                        abort_rx.recv_timeout(Duration::from_secs(2)).unwrap();
                        response
                    },
                );
                let finished = server.finish_delivery(result, revocation);
                if expect_mint {
                    assert!(finished.is_err());
                } else {
                    let denied = finished.unwrap();
                    assert_eq!(denied.outcome(), ServeOutcome::Rejected);
                    assert!(denied.into_revocation().is_none());
                }
            });
            let mut trust = RootCertStore::empty();
            trust.add(CertificateDer::from(ca.to_vec())).unwrap();
            let config = ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::aws_lc_rs::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(trust)
            .with_no_client_auth();
            let conn =
                ClientConnection::new(Arc::new(config), ServerName::try_from("127.0.0.1").unwrap())
                    .unwrap();
            let socket = TcpStream::connect(addr).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            socket
                .set_write_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut peer = StreamOwned::new(conn, socket);
            let head = format!(
                "POST /v1/pair HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                request.len()
            );
            peer.write_all(head.as_bytes()).unwrap();
            peer.write_all(&request).unwrap();
            peer.flush().unwrap();
            minted_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            cancelled.store(true, Ordering::Release);
            let _ = peer.sock.shutdown(Shutdown::Both);
            drop(peer);
            abort_tx.send(()).unwrap();
            server_task.join().unwrap();
        });
        let rows = server.enrollment_history().unwrap();
        if expect_mint {
            assert_eq!(rows.len(), 3);
            assert_eq!(rows.last().unwrap().action(), EnrollmentAction::Revoke);
            assert_eq!(
                rows.last().unwrap().observation(),
                EnrollmentObservation::LocalActionObserved
            );
        } else {
            assert!(rows.is_empty());
        }
    }
}
