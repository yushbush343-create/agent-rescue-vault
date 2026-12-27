//! Explicit certificate-configured HTTPS fixture. Never plaintext fallback,
//! public listen, provider connection, certificate discovery, or deployment.
use crate::transport::{
    BoundedStream, HttpRelayRequest, HttpRelayResponse, HttpRoute, IO_DEADLINE,
    RelayTransportError, RoutePolicy, ServeOutcome, accept_loopback_until, io_error, mock_response,
    read_request, remaining,
};
use rescue_core::relay_mock_backend::MockRelayBackend;
use rustls::{
    ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivateKeyDer},
};
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

const MAX_CERTIFICATES: usize = 8;
const MAX_CERT_BYTES: usize = 16 * 1024;
const MAX_KEY_BYTES: usize = 16 * 1024;

/// Numeric IPv4 loopback only, with an explicit DER leaf/chain and private
/// key. The client must validate the expected certificate identity and CA;
/// the server does not assert a production trust or deployment decision.
pub struct TlsLoopbackRelay {
    listener: TcpListener,
    config: Arc<ServerConfig>,
}
impl TlsLoopbackRelay {
    pub fn bind(
        certificates: Vec<CertificateDer<'static>>,
        private_key: PrivateKeyDer<'static>,
    ) -> Result<Self, RelayTransportError> {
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
        .with_single_cert(certificates, private_key)
        .map_err(|_| RelayTransportError::Transport)?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        config.max_early_data_size = 0;
        // Disable TLS resumption so every fixture connection performs the
        // reviewed certificate handshake; no 0-RTT request replay.
        config.session_storage = Arc::new(rustls::server::NoServerSessionStorage {});
        config.send_tls13_tickets = 0;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(io_error)?;
        listener.set_nonblocking(true).map_err(io_error)?;
        Ok(Self {
            listener,
            config: Arc::new(config),
        })
    }
    pub fn local_addr(&self) -> Result<SocketAddr, RelayTransportError> {
        self.listener.local_addr().map_err(io_error)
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
        let Some(stream) = accept_loopback_until(
            &self.listener,
            local,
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
