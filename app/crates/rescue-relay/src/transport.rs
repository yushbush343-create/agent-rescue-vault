use std::{
    fmt,
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

#[cfg(feature = "provider-openai-host")]
use rescue_core::{
    relay_mock_backend::MockRelayBackend, relay_protocol::RelayRequest, relay_session::RelayBearer,
};
#[cfg(feature = "provider-openai-host")]
use zeroize::Zeroizing;

#[cfg(feature = "provider-openai-host")]
type RequestBytes = Zeroizing<Vec<u8>>;
#[cfg(not(feature = "provider-openai-host"))]
type RequestBytes = Vec<u8>;

fn private_bytes(bytes: Vec<u8>) -> RequestBytes {
    #[cfg(feature = "provider-openai-host")]
    {
        Zeroizing::new(bytes)
    }
    #[cfg(not(feature = "provider-openai-host"))]
    {
        bytes
    }
}

pub const MAX_HEADER_BYTES: usize = 8192;
pub const MAX_BODY_BYTES: usize = 16 * 1024;
const MAX_HEADER_COUNT: usize = 16;
pub(crate) const IO_DEADLINE: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelayTransportError {
    Transport,
    Deadline,
    InvalidResponse,
}

impl fmt::Display for RelayTransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Transport => "loopback relay transport failure",
            Self::Deadline => "loopback relay deadline exceeded",
            Self::InvalidResponse => "invalid bounded relay response",
        })
    }
}

impl std::error::Error for RelayTransportError {}

pub(crate) fn io_error(e: io::Error) -> RelayTransportError {
    if matches!(
        e.kind(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
    ) {
        RelayTransportError::Deadline
    } else {
        RelayTransportError::Transport
    }
}

pub(crate) fn remaining(deadline: Instant) -> Result<Duration, RelayTransportError> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|duration| !duration.is_zero())
        .ok_or(RelayTransportError::Deadline)
}

/// No Debug/Display: request bytes are caller-private untrusted data.
pub struct HttpRelayRequest {
    body: RequestBytes,
    #[cfg(feature = "provider-openai-host")]
    route: HttpRoute,
    #[cfg(feature = "provider-openai-host")]
    bearer: Option<RelayBearer>,
}
impl HttpRelayRequest {
    pub fn body(&self) -> &[u8] {
        &self.body
    }
}

/// Internal route policy. Pairing can only be enabled by the TLS operator
/// fixture, never by the legacy plaintext listener.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HttpRoute {
    Relay,
    #[cfg(feature = "provider-openai-host")]
    Pair,
}
#[derive(Clone, Copy)]
pub(crate) enum RoutePolicy {
    RelayOnly {
        require_auth: bool,
    },
    #[cfg(feature = "provider-openai-host")]
    OperatorTls,
}
impl HttpRelayRequest {
    #[cfg(feature = "provider-openai-host")]
    pub(crate) fn route(&self) -> HttpRoute {
        self.route
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelayHttpStatus {
    Ok,
    BadRequest,
    Unauthorized,
    Forbidden,
    Conflict,
    PayloadTooLarge,
    ServiceUnavailable,
}
impl RelayHttpStatus {
    fn wire(self) -> &'static str {
        match self {
            Self::Ok => "200 OK",
            Self::BadRequest => "400 Bad Request",
            Self::Unauthorized => "401 Unauthorized",
            Self::Forbidden => "403 Forbidden",
            Self::Conflict => "409 Conflict",
            Self::PayloadTooLarge => "413 Payload Too Large",
            Self::ServiceUnavailable => "503 Service Unavailable",
        }
    }
}

/// Handler-supplied JSON bytes; HTTP transport does not interpret JSON
/// semantics or grant authority. No caller-defined headers or redirects.
pub struct HttpRelayResponse {
    status: RelayHttpStatus,
    body: RequestBytes,
}
impl HttpRelayResponse {
    pub fn new(status: RelayHttpStatus, body: Vec<u8>) -> Result<Self, RelayTransportError> {
        if body.is_empty() || body.len() > MAX_BODY_BYTES {
            return Err(RelayTransportError::InvalidResponse);
        }
        Ok(Self {
            status,
            body: private_bytes(body),
        })
    }

    pub(crate) fn bad_request() -> Self {
        Self {
            status: RelayHttpStatus::BadRequest,
            body: private_bytes(br#"{"error":"invalid relay request"}"#.to_vec()),
        }
    }

    #[cfg(feature = "provider-openai-host")]
    pub(crate) fn mock_denied() -> Self {
        Self {
            status: RelayHttpStatus::Forbidden,
            body: private_bytes(
                br#"{"error":"mock relay request denied or unavailable"}"#.to_vec(),
            ),
        }
    }

    pub(crate) fn write(self, stream: &mut impl BoundedStream) -> Result<(), RelayTransportError> {
        let header = format!(
            "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
            self.status.wire(),
            self.body.len()
        );
        let deadline = Instant::now() + IO_DEADLINE;
        write_until(stream, header.as_bytes(), deadline)?;
        write_until(stream, &self.body, deadline)?;
        stream.set_io_deadline(deadline)?;
        stream.flush().map_err(io_error)
    }
}

/// The TLS wrapper applies the same absolute deadline to every underlying
/// socket syscall, including internal rustls handshake/read/write work.
pub(crate) trait BoundedStream: Read + Write {
    fn set_io_deadline(&mut self, deadline: Instant) -> Result<(), RelayTransportError>;
}
impl BoundedStream for TcpStream {
    fn set_io_deadline(&mut self, deadline: Instant) -> Result<(), RelayTransportError> {
        let timeout = remaining(deadline)?;
        self.set_read_timeout(Some(timeout)).map_err(io_error)?;
        self.set_write_timeout(Some(timeout)).map_err(io_error)
    }
}
fn write_until(
    stream: &mut impl BoundedStream,
    mut bytes: &[u8],
    deadline: Instant,
) -> Result<(), RelayTransportError> {
    while !bytes.is_empty() {
        stream.set_io_deadline(deadline)?;
        match stream.write(bytes) {
            Ok(0) => return Err(RelayTransportError::Transport),
            Ok(n) => bytes = &bytes[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(io_error(e)),
        }
    }
    Ok(())
}

fn read_until(
    stream: &mut impl BoundedStream,
    mut bytes: &mut [u8],
    deadline: Instant,
) -> Result<(), RelayTransportError> {
    while !bytes.is_empty() {
        stream.set_io_deadline(deadline)?;
        match stream.read(bytes) {
            Ok(0) => return Err(RelayTransportError::Transport),
            Ok(n) => bytes = &mut bytes[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(io_error(e)),
        }
    }
    Ok(())
}

struct HeaderFields {
    length: usize,
    #[cfg(feature = "provider-openai-host")]
    route: HttpRoute,
    #[cfg(feature = "provider-openai-host")]
    bearer: Option<RelayBearer>,
}

fn parse_headers(header: &[u8], local: SocketAddr, policy: RoutePolicy) -> Option<HeaderFields> {
    if !header.ends_with(b"\r\n\r\n")
        || !header
            .iter()
            .all(|b| matches!(b, b'\r' | b'\n' | b' '..=b'~'))
    {
        return None;
    }
    let text = std::str::from_utf8(header).ok()?;
    let mut lines = text.strip_suffix("\r\n\r\n")?.split("\r\n");
    let (route, require_auth) = match (lines.next()?, policy) {
        ("POST /v1/relay HTTP/1.1", RoutePolicy::RelayOnly { require_auth }) => {
            (HttpRoute::Relay, require_auth)
        }
        #[cfg(feature = "provider-openai-host")]
        ("POST /v1/relay HTTP/1.1", RoutePolicy::OperatorTls) => (HttpRoute::Relay, true),
        #[cfg(feature = "provider-openai-host")]
        ("POST /v1/pair HTTP/1.1", RoutePolicy::OperatorTls) => (HttpRoute::Pair, false),
        _ => return None,
    };
    #[cfg(not(feature = "provider-openai-host"))]
    let _ = route;
    let mut host = false;
    let mut content_type = false;
    let mut content_length = None;
    let mut close = false;
    #[cfg(feature = "provider-openai-host")]
    let mut bearer = None;
    for (i, line) in lines.enumerate() {
        if i >= MAX_HEADER_COUNT {
            return None;
        }
        let (name, value) = line.split_once(": ")?;
        // Explicit allowlist prevents hop-by-hop ambiguities, whitespace
        // variants, folded lines, Transfer-Encoding and proxy metadata.
        // The fixture rejects Authorization. The authenticated mock path
        // permits exactly one strict bearer header, with no raw accessor.
        #[cfg(feature = "provider-openai-host")]
        if name.eq_ignore_ascii_case("authorization") {
            if !require_auth || bearer.is_some() {
                return None;
            }
            bearer = Some(RelayBearer::from_header(value).ok()?);
            continue;
        }
        if name.eq_ignore_ascii_case("host") && !host && value == local.to_string() {
            host = true;
        } else if name.eq_ignore_ascii_case("content-type")
            && !content_type
            && value == "application/json"
        {
            content_type = true;
        } else if name.eq_ignore_ascii_case("content-length") && content_length.is_none() {
            if value.is_empty()
                || value.starts_with('0')
                || !value.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            let length: usize = value.parse().ok()?;
            if length == 0 || length > MAX_BODY_BYTES {
                return None;
            }
            content_length = Some(length);
        } else if name.eq_ignore_ascii_case("connection")
            && !close
            && value.eq_ignore_ascii_case("close")
        {
            close = true;
        } else {
            return None;
        }
    }
    #[cfg(feature = "provider-openai-host")]
    if require_auth != bearer.is_some() {
        return None;
    }
    #[cfg(not(feature = "provider-openai-host"))]
    if require_auth {
        return None;
    }
    if host && content_type {
        Some(HeaderFields {
            length: content_length?,
            #[cfg(feature = "provider-openai-host")]
            route,
            #[cfg(feature = "provider-openai-host")]
            bearer,
        })
    } else {
        None
    }
}

pub(crate) fn read_request(
    stream: &mut impl BoundedStream,
    local: SocketAddr,
    policy: RoutePolicy,
) -> Option<HttpRelayRequest> {
    let deadline = Instant::now() + IO_DEADLINE;
    // Header accumulation is bounded before body allocation. An absolute
    // deadline applies to the whole header and body, not each fresh read.
    // Preallocate the whole bound so growth cannot copy owned bearer bytes
    // into abandoned allocations. In authenticated builds this buffer and
    // the request body are zeroized on drop; the parsed bearer is opaque.
    let mut header = private_bytes(Vec::with_capacity(MAX_HEADER_BYTES));
    while header.len() < MAX_HEADER_BYTES {
        let mut byte = [0_u8; 1];
        read_until(stream, &mut byte, deadline).ok()?;
        header.push(byte[0]);
        if header.ends_with(b"\r\n\r\n") {
            let fields = parse_headers(&header, local, policy)?;
            let mut body = private_bytes(vec![0; fields.length]);
            read_until(stream, &mut body, deadline).ok()?;
            return Some(HttpRelayRequest {
                body,
                #[cfg(feature = "provider-openai-host")]
                route: fields.route,
                #[cfg(feature = "provider-openai-host")]
                bearer: fields.bearer,
            });
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServeOutcome {
    Handled,
    Rejected,
}

#[cfg(feature = "provider-openai-host")]
pub(crate) fn mock_response(
    backend: &MockRelayBackend,
    request: HttpRelayRequest,
) -> (HttpRelayResponse, ServeOutcome) {
    let Some(bearer) = request.bearer.as_ref() else {
        return (HttpRelayResponse::mock_denied(), ServeOutcome::Rejected);
    };
    let Ok(typed) = RelayRequest::parse(request.body()) else {
        return (HttpRelayResponse::bad_request(), ServeOutcome::Rejected);
    };
    let response = backend
        .handle(bearer, typed)
        .ok()
        .and_then(|r| r.encode().ok())
        .and_then(|body| HttpRelayResponse::new(RelayHttpStatus::Ok, body).ok());
    match response {
        Some(response) => (response, ServeOutcome::Handled),
        None => (HttpRelayResponse::mock_denied(), ServeOutcome::Rejected),
    }
}

pub(crate) fn accept_loopback(
    listener: &TcpListener,
    local: SocketAddr,
) -> Result<Option<TcpStream>, RelayTransportError> {
    accept_loopback_until(listener, local, Instant::now() + IO_DEADLINE, || false)
}

pub(crate) fn accept_loopback_until(
    listener: &TcpListener,
    local: SocketAddr,
    deadline: Instant,
    cancelled: impl Fn() -> bool,
) -> Result<Option<TcpStream>, RelayTransportError> {
    accept_reviewed_until(listener, local, Ipv4Addr::LOCALHOST, deadline, cancelled)
}

/// Exact local address and IPv4 peer admission before TLS or HTTP. A caller
/// must supply the independently reviewed listener scope; no DNS/proxy or
/// forwarding-header substitution. Source IP is not user authentication.
pub(crate) fn accept_reviewed_until(
    listener: &TcpListener,
    local: SocketAddr,
    reviewed_peer: Ipv4Addr,
    deadline: Instant,
    cancelled: impl Fn() -> bool,
) -> Result<Option<TcpStream>, RelayTransportError> {
    if listener.local_addr().map_err(io_error)? != local {
        return Err(RelayTransportError::Transport);
    }
    let (stream, peer) = loop {
        if cancelled() {
            return Err(RelayTransportError::Deadline);
        }
        remaining(deadline)?;
        match listener.accept() {
            Ok(pair) => break pair,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                thread::sleep(remaining(deadline)?.min(Duration::from_millis(5)));
            }
            Err(e) => return Err(io_error(e)),
        }
    };
    // Check exact admission before switching socket mode or constructing TLS.
    // Dropping a rejected socket emits no application or TLS response.
    if peer.ip() != std::net::IpAddr::V4(reviewed_peer)
        || stream.peer_addr().map_err(io_error)? != peer
        || stream.local_addr().map_err(io_error)? != local
    {
        return Ok(None);
    }
    // Cancellation winning after accept must not proceed to handshake.
    if cancelled() || remaining(deadline).is_err() {
        return Err(RelayTransportError::Deadline);
    }
    stream.set_nonblocking(false).map_err(io_error)?;
    Ok(Some(stream))
}
/// Local-only fixture. Binding is fixed and cannot be configured to a
/// wildcard, DNS hostname, external address or a caller-selected port.
pub struct LoopbackRelay {
    listener: TcpListener,
}

impl LoopbackRelay {
    pub fn bind() -> Result<Self, RelayTransportError> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(io_error)?;
        listener.set_nonblocking(true).map_err(io_error)?;
        Ok(Self { listener })
    }

    pub fn local_addr(&self) -> Result<SocketAddr, RelayTransportError> {
        self.listener.local_addr().map_err(io_error)
    }

    /// Service exactly one connection. No auto-loop/retry/redirect or public
    /// bind. Trailing bytes (including pipelining) are never interpreted as
    /// another request. Handler execution itself is a caller-owned operation;
    /// the deadlines bound socket accept/read/write, not handler runtime.
    pub fn serve_once(
        &self,
        handler: impl FnOnce(HttpRelayRequest) -> HttpRelayResponse,
    ) -> Result<ServeOutcome, RelayTransportError> {
        self.serve_one(false, |request| (handler(request), ServeOutcome::Handled))
    }

    /// Explicit authenticated mock router, not a provider or deployment
    /// endpoint. Only the trusted local operator can issue sessions or approve
    /// retained text; the HTTP body has no such operation. Errors are static.
    #[cfg(feature = "provider-openai-host")]
    pub fn serve_mock_once(
        &self,
        backend: &MockRelayBackend,
    ) -> Result<ServeOutcome, RelayTransportError> {
        self.serve_one(true, |request| mock_response(backend, request))
    }

    fn serve_one(
        &self,
        require_auth: bool,
        handler: impl FnOnce(HttpRelayRequest) -> (HttpRelayResponse, ServeOutcome),
    ) -> Result<ServeOutcome, RelayTransportError> {
        let local = self.local_addr()?;
        let Some(mut stream) = accept_loopback(&self.listener, local)? else {
            return Ok(ServeOutcome::Rejected);
        };
        let Some(request) =
            read_request(&mut stream, local, RoutePolicy::RelayOnly { require_auth })
        else {
            // Static, non-sensitive rejection; if the client already closed,
            // no result can be delivered, but no handler was called.
            let _ = HttpRelayResponse::bad_request().write(&mut stream);
            let _ = stream.shutdown(Shutdown::Both);
            return Ok(ServeOutcome::Rejected);
        };
        let (response, outcome) = handler(request);
        let result = response.write(&mut stream);
        let _ = stream.shutdown(Shutdown::Both);
        result?;
        Ok(outcome)
    }
}

#[cfg(test)]
mod reviewed_admission_tests {
    use super::*;

    #[test]
    fn exact_local_and_peer_admit_only_matching_loopback_connection() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let local = listener.local_addr().unwrap();
        let mut wrong_local = local;
        wrong_local.set_port(if local.port() == 65535 {
            65534
        } else {
            local.port() + 1
        });
        assert!(matches!(
            accept_reviewed_until(
                &listener,
                wrong_local,
                Ipv4Addr::LOCALHOST,
                Instant::now() + IO_DEADLINE,
                || false
            ),
            Err(RelayTransportError::Transport)
        ));
        let client = TcpStream::connect(local).unwrap();
        let admitted = accept_reviewed_until(
            &listener,
            local,
            Ipv4Addr::LOCALHOST,
            Instant::now() + IO_DEADLINE,
            || false,
        )
        .unwrap()
        .unwrap();
        assert_eq!(admitted.peer_addr().unwrap(), client.local_addr().unwrap());
        assert_eq!(admitted.local_addr().unwrap(), local);

        let client = TcpStream::connect(local).unwrap();
        assert!(
            accept_reviewed_until(
                &listener,
                local,
                Ipv4Addr::new(127, 0, 0, 2),
                Instant::now() + IO_DEADLINE,
                || false
            )
            .unwrap()
            .is_none()
        );
        client.set_read_timeout(Some(IO_DEADLINE)).unwrap();
        let mut client = client;
        let mut byte = [0];
        match client.read(&mut byte) {
            Ok(0) => (),
            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => (),
            other => panic!("unexpected bytes after denied admission: {other:?}"),
        }
    }
}
