//! Explicit certificate-configured HTTPS fixture. Never plaintext fallback,
//! public listen, provider connection, certificate discovery, or deployment.
use crate::transport::{
    BoundedStream, HttpRelayRequest, HttpRelayResponse, HttpRoute, IO_DEADLINE,
    RelayTransportError, RoutePolicy, ServeOutcome, accept_reviewed_until, io_error, mock_response,
    read_request, remaining,
};
use rescue_core::relay_mock_backend::MockRelayBackend;
use rustls::{
    ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, SocketAddrV4, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use zeroize::Zeroizing;

/// Move a guarded DER allocation only at the next owning call boundary.
/// The previous guard retains an empty key; all earlier error paths still
/// zeroize the original allocation. AWS-LC's rustls key provider itself
/// wraps the consumed DER in Zeroizing when it loads the signing key.
pub(crate) fn take_guarded_private_key(
    key: &mut Zeroizing<PrivateKeyDer<'static>>,
) -> PrivateKeyDer<'static> {
    std::mem::replace(&mut **key, PrivatePkcs8KeyDer::from(Vec::new()).into())
}

const MAX_CERTIFICATES: usize = 8;
const MAX_CERT_BYTES: usize = 16 * 1024;
const MAX_KEY_BYTES: usize = 16 * 1024;

/// Explicit private IPv4 scope: distinct RFC1918 endpoint and peer, an
/// explicit port, no wildcard, public, link-local or multicast address.
/// This bounds source-address admission, not device identity. The caller
/// must independently approve the interface/firewall and TLS trust anchor.
/// Obvious .0/.255 endpoints are conservatively rejected; subnet masks and
/// actual interface/routing ownership are not inferred.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PrivateRelayNetwork {
    local: SocketAddrV4,
    peer: Ipv4Addr,
}
impl PrivateRelayNetwork {
    pub fn review(local: SocketAddrV4, peer: Ipv4Addr) -> Result<Self, RelayTransportError> {
        let private_unicast = |ip: Ipv4Addr| ip.is_private() && !matches!(ip.octets()[3], 0 | 255);
        if local.port() == 0
            || *local.ip() == peer
            || !private_unicast(*local.ip())
            || !private_unicast(peer)
        {
            return Err(RelayTransportError::Transport);
        }
        Ok(Self { local, peer })
    }
    pub fn local(&self) -> SocketAddrV4 {
        self.local
    }
    pub fn peer(&self) -> Ipv4Addr {
        self.peer
    }
}

/// TLS listener. Public legacy construction is fixed numeric loopback;
/// only a reviewed private-network operator path can construct a distinct
/// private bind. The client must independently validate CA and identity.
pub struct TlsLoopbackRelay {
    listener: TcpListener,
    local: SocketAddr,
    peer: Ipv4Addr,
    config: Arc<ServerConfig>,
}
impl TlsLoopbackRelay {
    pub fn bind(
        certificates: Vec<CertificateDer<'static>>,
        private_key: PrivateKeyDer<'static>,
    ) -> Result<Self, RelayTransportError> {
        let config = Self::review_config(certificates, private_key)?;
        // This legacy entry is fixed forever; no environment/config fallback.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(io_error)?;
        let local = listener.local_addr().map_err(io_error)?;
        Self::finish_bind(listener, local, Ipv4Addr::LOCALHOST, config)
    }

    pub(crate) fn bind_private(
        network: PrivateRelayNetwork,
        certificates: Vec<CertificateDer<'static>>,
        private_key: PrivateKeyDer<'static>,
    ) -> Result<Self, RelayTransportError> {
        let config = Self::review_config(certificates, private_key)?;
        let local = SocketAddr::V4(network.local());
        let listener = TcpListener::bind(network.local()).map_err(io_error)?;
        Self::finish_bind(listener, local, network.peer(), config)
    }

    fn finish_bind(
        listener: TcpListener,
        local: SocketAddr,
        peer: Ipv4Addr,
        config: ServerConfig,
    ) -> Result<Self, RelayTransportError> {
        if listener.local_addr().map_err(io_error)? != local {
            return Err(RelayTransportError::Transport);
        }
        listener.set_nonblocking(true).map_err(io_error)?;
        Ok(Self {
            listener,
            local,
            peer,
            config: Arc::new(config),
        })
    }

    fn review_config(
        certificates: Vec<CertificateDer<'static>>,
        private_key: PrivateKeyDer<'static>,
    ) -> Result<ServerConfig, RelayTransportError> {
        let mut private_key = Zeroizing::new(private_key);
        if certificates.is_empty()
            || certificates.len() > MAX_CERTIFICATES
            || certificates
                .iter()
                .any(|cert| cert.is_empty() || cert.len() > MAX_CERT_BYTES)
            || private_key.secret_der().is_empty()
            || private_key.secret_der().len() > MAX_KEY_BYTES
        {
            return Err(RelayTransportError::Transport);
        }
        let mut config = ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(|_| RelayTransportError::Transport)?
        .with_no_client_auth()
        .with_single_cert(certificates, take_guarded_private_key(&mut private_key))
        .map_err(|_| RelayTransportError::Transport)?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        config.max_early_data_size = 0;
        // Disable TLS resumption so every fixture connection performs the
        // reviewed certificate handshake; no 0-RTT request replay.
        config.session_storage = Arc::new(rustls::server::NoServerSessionStorage {});
        config.send_tls13_tickets = 0;
        Ok(config)
    }
    pub fn local_addr(&self) -> Result<SocketAddr, RelayTransportError> {
        if self.listener.local_addr().map_err(io_error)? != self.local {
            return Err(RelayTransportError::Transport);
        }
        Ok(self.local)
    }

    /// One accepted TLS connection and one strict authenticated mock request.
    /// Handshake failure (including plaintext) never reaches the HTTP parser.
    pub fn serve_mock_once(
        &self,
        backend: &MockRelayBackend,
    ) -> Result<ServeOutcome, RelayTransportError> {
        self.serve_routed(
            RoutePolicy::RelayOnly { require_auth: true },
            None,
            |request| mock_response(backend, request),
        )
    }

    /// Pairing route is TLS-only and the supplied handler stays crate-private.
    /// No HTTP operator enrollment or approval authority is exposed.
    pub(crate) fn serve_operator_once_until(
        &self,
        backend: &MockRelayBackend,
        limit: Option<(Instant, Arc<AtomicBool>)>,
        pairing: impl FnOnce(HttpRelayRequest) -> (HttpRelayResponse, ServeOutcome),
    ) -> Result<ServeOutcome, RelayTransportError> {
        self.serve_routed(RoutePolicy::OperatorTls, limit, |request| {
            match request.route() {
                HttpRoute::Relay => mock_response(backend, request),
                HttpRoute::Pair => pairing(request),
            }
        })
    }

    fn serve_routed(
        &self,
        policy: RoutePolicy,
        limit: Option<(Instant, Arc<AtomicBool>)>,
        handler: impl FnOnce(HttpRelayRequest) -> (HttpRelayResponse, ServeOutcome),
    ) -> Result<ServeOutcome, RelayTransportError> {
        let local = self.local_addr()?;
        let cap = |deadline: Instant| {
            limit
                .as_ref()
                .map_or(deadline, |(end, _)| deadline.min(*end))
        };
        let cancelled = || {
            limit
                .as_ref()
                .is_some_and(|(_, cancel)| cancel.load(Ordering::Acquire))
        };
        let Some(stream) = accept_reviewed_until(
            &self.listener,
            local,
            self.peer,
            limit
                .as_ref()
                .map_or_else(|| Instant::now() + IO_DEADLINE, |(end, _)| *end),
            cancelled,
        )?
        else {
            return Ok(ServeOutcome::Rejected);
        };
        let conn = ServerConnection::new(Arc::clone(&self.config))
            .map_err(|_| RelayTransportError::Transport)?;
        let mut tls = TlsStream(StreamOwned::new(
            conn,
            DeadlineSocket {
                stream,
                deadline: cap(Instant::now() + IO_DEADLINE),
                limit: limit.clone(),
            },
        ));
        while tls.0.conn.is_handshaking() {
            if remaining(tls.0.sock.deadline).is_err() {
                return Ok(ServeOutcome::Rejected);
            }
            match tls.0.conn.complete_io(&mut tls.0.sock) {
                Ok((read, written)) if read > 0 || written > 0 || !tls.0.conn.is_handshaking() => {}
                _ => return Ok(ServeOutcome::Rejected),
            }
        }
        let Some(request) = read_request(&mut tls, local, policy) else {
            let _ = HttpRelayResponse::bad_request().write(&mut tls);
            let _ = tls.close();
            return Ok(ServeOutcome::Rejected);
        };
        if cancelled()
            || limit
                .as_ref()
                .is_some_and(|(end, _)| Instant::now() >= *end)
        {
            return Err(RelayTransportError::Deadline);
        }
        let (response, outcome) = handler(request);
        let result = response.write(&mut tls);
        let close_result = tls.close();
        // A locally denied operator request has issued no capability. The
        // peer may close immediately on a static 403, so loss of that denial
        // reply does not turn it into a transport failure or a mint. Successful
        // replies retain strict delivery checks and revocation on failure.
        if matches!(policy, RoutePolicy::OperatorTls) && outcome == ServeOutcome::Rejected {
            return Ok(outcome);
        }
        result?;
        if matches!(policy, RoutePolicy::OperatorTls) {
            close_result?;
        }
        Ok(outcome)
    }
}

// rustls can perform multiple TLS record-level socket operations within a
// single application read/write. Enforce absolute deadlines at the syscall
// boundary, not only around calls to the TLS stream.
struct DeadlineSocket {
    stream: TcpStream,
    deadline: Instant,
    limit: Option<(Instant, Arc<AtomicBool>)>,
}
impl DeadlineSocket {
    fn timeout(&self) -> io::Result<std::time::Duration> {
        if self
            .limit
            .as_ref()
            .is_some_and(|(_, cancel)| cancel.load(Ordering::Acquire))
        {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "loopback cancelled",
            ));
        }
        remaining(self.deadline)
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "loopback deadline exceeded"))
    }
}
impl Read for DeadlineSocket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(Some(self.timeout()?))?;
        self.stream.read(buf)
    }
}
impl Write for DeadlineSocket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(Some(self.timeout()?))?;
        self.stream.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.timeout()?;
        self.stream.flush()
    }
}
struct TlsStream(StreamOwned<ServerConnection, DeadlineSocket>);
impl Read for TlsStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}
impl Write for TlsStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
impl BoundedStream for TlsStream {
    fn set_io_deadline(&mut self, deadline: Instant) -> Result<(), RelayTransportError> {
        remaining(deadline)?;
        self.0.sock.deadline = self
            .0
            .sock
            .limit
            .as_ref()
            .map_or(deadline, |(end, _)| deadline.min(*end));
        Ok(())
    }
}
impl TlsStream {
    fn close(&mut self) -> Result<(), RelayTransportError> {
        self.0.conn.send_close_notify();
        let flushed = self.0.flush().map_err(io_error);
        let _ = self.0.sock.stream.shutdown(Shutdown::Both);
        flushed
    }
}

#[cfg(test)]
mod private_network_tests {
    use super::*;
    use std::net::SocketAddrV4;

    #[test]
    fn only_distinct_private_unicast_ipv4_addresses_and_explicit_port() {
        let candidates = [
            Ipv4Addr::new(10, 8, 1, 4),
            Ipv4Addr::new(172, 16, 1, 4),
            Ipv4Addr::new(172, 31, 1, 4),
            Ipv4Addr::new(192, 168, 1, 4),
        ];
        for ip in candidates {
            let peer = Ipv4Addr::new(192, 168, 9, 10);
            let local = SocketAddrV4::new(ip, 8443);
            let review = PrivateRelayNetwork::review(local, peer).unwrap();
            assert_eq!(review.local(), local);
            assert_eq!(review.peer(), peer);
            assert!(PrivateRelayNetwork::review(SocketAddrV4::new(ip, 0), peer).is_err());
            assert!(PrivateRelayNetwork::review(local, ip).is_err());
        }
        let valid = Ipv4Addr::new(192, 168, 1, 20);
        for invalid in [
            Ipv4Addr::UNSPECIFIED,
            Ipv4Addr::LOCALHOST,
            Ipv4Addr::BROADCAST,
            Ipv4Addr::new(8, 8, 8, 8),
            Ipv4Addr::new(100, 64, 1, 2),
            Ipv4Addr::new(169, 254, 1, 2),
            Ipv4Addr::new(172, 15, 1, 2),
            Ipv4Addr::new(172, 32, 1, 2),
            Ipv4Addr::new(224, 0, 0, 1),
            Ipv4Addr::new(10, 1, 2, 0),
            Ipv4Addr::new(10, 1, 2, 255),
            Ipv4Addr::new(192, 168, 7, 0),
            Ipv4Addr::new(192, 168, 7, 255),
        ] {
            assert!(PrivateRelayNetwork::review(SocketAddrV4::new(invalid, 8443), valid).is_err());
            assert!(PrivateRelayNetwork::review(SocketAddrV4::new(valid, 8443), invalid).is_err());
        }
    }

    #[test]
    fn guarded_private_key_transfer_leaves_empty_placeholder() {
        let fixture = include_bytes!("../tests/fixtures/tls/fixture-server-key.der");
        let mut owned = Zeroizing::new(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
            fixture.to_vec(),
        )));
        let transferred = Zeroizing::new(take_guarded_private_key(&mut owned));
        assert!(owned.secret_der().is_empty());
        // Deliberately public test fixture; compare without printing bytes.
        assert!(transferred.secret_der() == fixture);
    }

    #[test]
    fn invalid_tls_material_refuses_private_bind_before_socket_creation() {
        let network = PrivateRelayNetwork::review(
            SocketAddrV4::new(Ipv4Addr::new(192, 168, 8, 12), 8443),
            Ipv4Addr::new(192, 168, 8, 13),
        )
        .unwrap();
        let key = PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(vec![]));
        // Configuration rejection occurs before binding, so this test never
        // attempts a non-loopback listener.
        assert!(matches!(
            TlsLoopbackRelay::bind_private(network, vec![], key),
            Err(RelayTransportError::Transport)
        ));
    }

    #[test]
    fn wrong_reviewed_peer_is_rejected_before_tls_or_http() {
        // This deliberately injects an alternate loopback-only admission
        // constraint internally, never constructs or binds a private relay.
        let cert = CertificateDer::from(
            include_bytes!("../tests/fixtures/tls/fixture-server.der").to_vec(),
        );
        let key = PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(
            include_bytes!("../tests/fixtures/tls/fixture-server-key.der").to_vec(),
        ));
        let mut listener = TlsLoopbackRelay::bind(vec![cert], key).unwrap();
        listener.peer = Ipv4Addr::new(127, 0, 0, 2);
        let local = listener.local_addr().unwrap();
        std::thread::scope(|scope| {
            let server = scope.spawn(|| {
                listener
                    .serve_routed(RoutePolicy::OperatorTls, None, |_| {
                        panic!("unreviewed peer must never reach handler")
                    })
                    .unwrap()
            });
            let mut client = TcpStream::connect(local).unwrap();
            assert_eq!(client.local_addr().unwrap().ip(), Ipv4Addr::LOCALHOST);
            client
                .set_read_timeout(Some(std::time::Duration::from_secs(2)))
                .unwrap();
            // Server closes without TLS records or HTTP status/body.
            let mut byte = [0; 1];
            match client.read(&mut byte) {
                Ok(0) => (),
                Err(error) if error.kind() == io::ErrorKind::ConnectionReset => (),
                other => panic!("unexpected server data or delay: {other:?}"),
            }
            assert_eq!(server.join().unwrap(), ServeOutcome::Rejected);
        });
    }
}
