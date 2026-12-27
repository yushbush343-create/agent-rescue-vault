use std::{
    fmt,
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

pub const MAX_HEADER_BYTES: usize = 8192;
pub const MAX_BODY_BYTES: usize = 16 * 1024;
const MAX_HEADER_COUNT: usize = 16;
const IO_DEADLINE: Duration = Duration::from_secs(2);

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

fn io_error(e: io::Error) -> RelayTransportError {
    if matches!(
        e.kind(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
    ) {
        RelayTransportError::Deadline
    } else {
        RelayTransportError::Transport
    }
}

fn remaining(deadline: Instant) -> Result<Duration, RelayTransportError> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|duration| !duration.is_zero())
        .ok_or(RelayTransportError::Deadline)
}

/// No Debug/Display: request bytes are caller-private untrusted data.
pub struct HttpRelayRequest {
    body: Vec<u8>,
}
impl HttpRelayRequest {
    pub fn body(&self) -> &[u8] {
        &self.body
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
    body: Vec<u8>,
}
impl HttpRelayResponse {
    pub fn new(status: RelayHttpStatus, body: Vec<u8>) -> Result<Self, RelayTransportError> {
        if body.is_empty() || body.len() > MAX_BODY_BYTES {
            return Err(RelayTransportError::InvalidResponse);
        }
        Ok(Self { status, body })
    }

    fn bad_request() -> Self {
        Self {
            status: RelayHttpStatus::BadRequest,
            body: br#"{"error":"invalid relay request"}"#.to_vec(),
        }
    }

    fn write(self, stream: &mut TcpStream) -> Result<(), RelayTransportError> {
        let header = format!(
            "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
            self.status.wire(),
            self.body.len()
        );
        let deadline = Instant::now() + IO_DEADLINE;
        write_until(stream, header.as_bytes(), deadline)?;
        write_until(stream, &self.body, deadline)
    }
}

fn write_until(
    stream: &mut TcpStream,
    mut bytes: &[u8],
    deadline: Instant,
) -> Result<(), RelayTransportError> {
    while !bytes.is_empty() {
        stream
            .set_write_timeout(Some(remaining(deadline)?))
            .map_err(io_error)?;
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
    stream: &mut TcpStream,
    mut bytes: &mut [u8],
    deadline: Instant,
) -> Result<(), RelayTransportError> {
    while !bytes.is_empty() {
        stream
            .set_read_timeout(Some(remaining(deadline)?))
            .map_err(io_error)?;
        match stream.read(bytes) {
            Ok(0) => return Err(RelayTransportError::Transport),
            Ok(n) => bytes = &mut bytes[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(io_error(e)),
        }
    }
    Ok(())
}

fn parse_headers(header: &[u8], local: SocketAddr) -> Option<usize> {
    if !header.ends_with(b"\r\n\r\n")
        || !header
            .iter()
            .all(|b| matches!(b, b'\r' | b'\n' | b' '..=b'~'))
    {
        return None;
    }
    let text = std::str::from_utf8(header).ok()?;
    let mut lines = text.strip_suffix("\r\n\r\n")?.split("\r\n");
    if lines.next()? != "POST /v1/relay HTTP/1.1" {
        return None;
    }
    let mut host = false;
    let mut content_type = false;
    let mut content_length = None;
    let mut close = false;
    for (i, line) in lines.enumerate() {
        if i >= MAX_HEADER_COUNT {
            return None;
        }
        let (name, value) = line.split_once(": ")?;
        // Explicit allowlist prevents hop-by-hop ambiguities, whitespace
        // variants, folded lines, Transfer-Encoding, auth and proxy metadata.
        // Every allowed header is single-valued and unique.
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
    if host && content_type {
        content_length
    } else {
        None
    }
}

fn read_request(stream: &mut TcpStream, local: SocketAddr) -> Option<HttpRelayRequest> {
    let deadline = Instant::now() + IO_DEADLINE;
    // Header accumulation is bounded before body allocation. An absolute
    // deadline applies to the whole header and body, not each fresh read.
    let mut header = Vec::new();
    while header.len() < MAX_HEADER_BYTES {
        let mut byte = [0_u8; 1];
        read_until(stream, &mut byte, deadline).ok()?;
        header.push(byte[0]);
        if header.ends_with(b"\r\n\r\n") {
            let length = parse_headers(&header, local)?;
            let mut body = vec![0; length];
            read_until(stream, &mut body, deadline).ok()?;
            return Some(HttpRelayRequest { body });
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServeOutcome {
    Handled,
    Rejected,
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
        let deadline = Instant::now() + IO_DEADLINE;
        let (mut stream, peer) = loop {
            remaining(deadline)?;
            match self.listener.accept() {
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
        stream.set_nonblocking(false).map_err(io_error)?;
        let local = self.local_addr()?;
        if peer.ip() != std::net::IpAddr::V4(Ipv4Addr::LOCALHOST)
            || stream.local_addr().map_err(io_error)? != local
        {
            return Ok(ServeOutcome::Rejected);
        }
        let Some(request) = read_request(&mut stream, local) else {
            // Static, non-sensitive rejection; if the client already closed,
            // no result can be delivered, but no handler was called.
            let _ = HttpRelayResponse::bad_request().write(&mut stream);
            let _ = stream.shutdown(Shutdown::Both);
            return Ok(ServeOutcome::Rejected);
        };
        let response = handler(request);
        let result = response.write(&mut stream);
        let _ = stream.shutdown(Shutdown::Both);
        result?;
        Ok(ServeOutcome::Handled)
    }
}
