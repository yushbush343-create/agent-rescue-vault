//! Host-only local operator-controlled server foundation. No public
//! listener, provider dispatch, auto-loop, remote approval or bearer mint.
//! W1 pairing requests are strictly framed but denied until the independent
//! one-time pairing registry is integrated. The server's root and DER TLS
//! configuration are explicitly supplied by the trusted local operator.
use crate::{HttpRelayResponse, RelayTransportError, ServeOutcome, TlsLoopbackRelay};
use rescue_core::relay_mock_backend::MockRelayBackend;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use std::{net::SocketAddr, path::Path};

/// Existing private operator root plus explicit DER certificate/key. The
/// listener is fixed numeric IPv4 loopback and a caller explicitly serves
/// one connection. No external bind/automatic route to enrollment authority.
pub struct OperatorTlsRelay {
    tls: TlsLoopbackRelay,
    backend: MockRelayBackend,
}
impl OperatorTlsRelay {
    pub fn bind(
        root: &Path,
        certificates: Vec<CertificateDer<'static>>,
        key: PrivateKeyDer<'static>,
    ) -> Result<Self, RelayTransportError> {
        let backend = MockRelayBackend::new(root).map_err(|_| RelayTransportError::Transport)?;
        let tls = TlsLoopbackRelay::bind(certificates, key)?;
        Ok(Self { tls, backend })
    }
    pub fn local_addr(&self) -> Result<SocketAddr, RelayTransportError> {
        self.tls.local_addr()
    }
    /// One explicit connection. W1 pairing is intentionally unavailable; an
    /// arbitrary client cannot turn a URL or JSON into session authority.
    pub fn serve_once(&self) -> Result<ServeOutcome, RelayTransportError> {
        self.tls.serve_operator_once(&self.backend, |_request| {
            (HttpRelayResponse::mock_denied(), ServeOutcome::Rejected)
        })
    }
}
