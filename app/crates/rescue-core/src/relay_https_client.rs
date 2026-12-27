//! Explicit one-shot TLS relay client. No provider credentials, DNS discovery,
//! plaintext fallback, proxy, redirects or automatic retries. The reviewed CA
//! is the only trust anchor; normal rustls SAN and certificate validation apply.
use crate::relay_protocol::{MAX_RELAY_WIRE_BYTES, RelayRequest, RelayResponse};
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, StreamOwned,
    pki_types::{CertificateDer, ServerName},
};
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    sync::Arc,
    time::{Duration, Instant},
};
use thiserror::Error;
use zeroize::Zeroizing;

const MAX_CA_BYTES: usize = 16 * 1024;
const MAX_HEADER_BYTES: usize = 8192;
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RelayClientError {
    #[error("invalid reviewed relay endpoint")]
    InvalidEndpoint,
    #[error("relay endpoint review mismatch")]
    ReviewMismatch,
    #[error("invalid scoped relay bearer")]
    InvalidBearer,
    #[error("credentialed relay logging is not disabled")]
    LoggingUnsafe,
    #[error("relay HTTPS transport unavailable; outcome unknown, no retry")]
    Transport,
    #[error("relay response denied or invalid; no retry")]
    Response,
}

/// One local/session bearer, never an OpenAI provider key. No Debug, Clone,
/// serialization or raw accessor. Owned header bytes are erased on drop.
pub struct RelayClientBearer(Zeroizing<String>);
impl RelayClientBearer {
    pub fn new(header: String) -> Result<Self, RelayClientError> {
        let header = Zeroizing::new(header);
        let value = header
            .strip_prefix("Bearer ")
            .ok_or(RelayClientError::InvalidBearer)?;
        if value.len() != 64
            || !value
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            || value.bytes().all(|b| b == b'0')
        {
            return Err(RelayClientError::InvalidBearer);
        }
        Ok(Self(header))
    }
}

/// Endpoint review explicitly binds the socket address, TLS SAN identity,
/// trusted CA DER and fixed route. No hostname/DNS address discovery.
pub struct RelayEndpointReview {
    address: SocketAddr,
    name: ServerName<'static>,
    server_name: String,
    ca_digest: String,
    config: Arc<ClientConfig>,
    digest: String,
}
impl RelayEndpointReview {
    pub fn prepare(
        address: SocketAddr,
        server_name: &str,
        ca_der: &[u8],
    ) -> Result<Self, RelayClientError> {
        if address.port() == 0
            || address.ip().is_unspecified()
            || address.ip().is_multicast()
            || server_name.is_empty()
            || server_name.len() > 253
            || ca_der.is_empty()
            || ca_der.len() > MAX_CA_BYTES
        {
            return Err(RelayClientError::InvalidEndpoint);
        }
        let name = ServerName::try_from(server_name.to_owned())
            .map_err(|_| RelayClientError::InvalidEndpoint)?;
        let mut roots = RootCertStore::empty();
        roots
            .add(CertificateDer::from(ca_der.to_vec()))
            .map_err(|_| RelayClientError::InvalidEndpoint)?;
        let config = ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| RelayClientError::InvalidEndpoint)?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let mut hash = blake3::Hasher::new();
        hash.update(b"agent-rescue/relay-https-endpoint/v1\0POST /v1/relay\0");
        for bytes in [
            address.to_string().as_bytes(),
            server_name.as_bytes(),
            ca_der,
        ] {
            hash.update(&(bytes.len() as u64).to_le_bytes());
            hash.update(bytes);
        }
        Ok(Self {
            address,
            name,
            server_name: server_name.into(),
            ca_digest: blake3::hash(ca_der).to_hex().to_string(),
            config: Arc::new(config),
            digest: hash.finalize().to_hex().to_string(),
        })
    }
    pub fn address(&self) -> SocketAddr {
        self.address
    }
    pub fn server_name(&self) -> &str {
        &self.server_name
    }
    pub fn ca_digest(&self) -> &str {
        &self.ca_digest
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn confirm(self, digest: &str) -> Result<ApprovedRelayEndpoint, RelayClientError> {
        if self.digest != digest {
            return Err(RelayClientError::ReviewMismatch);
        }
        Ok(ApprovedRelayEndpoint(self))
    }
}
pub struct ApprovedRelayEndpoint(RelayEndpointReview);

struct DeadlineSocket {
    socket: TcpStream,
    deadline: Instant,
}
impl DeadlineSocket {
    fn remaining(&self) -> io::Result<Duration> {
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| io::ErrorKind::TimedOut.into())
    }
}
impl Read for DeadlineSocket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.socket.set_read_timeout(Some(self.remaining()?))?;
        self.socket.read(buf)
    }
}
impl Write for DeadlineSocket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.socket.set_write_timeout(Some(self.remaining()?))?;
        self.socket.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.remaining()?;
        self.socket.flush()
    }
}
fn transport(_: io::Error) -> RelayClientError {
    RelayClientError::Transport
}

fn read_reply(stream: &mut impl Read) -> Result<RelayResponse, RelayClientError> {
    let mut header = Vec::with_capacity(MAX_HEADER_BYTES);
    while header.len() < MAX_HEADER_BYTES {
        let mut b = [0];
        stream.read_exact(&mut b).map_err(transport)?;
        header.push(b[0]);
        if header.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let text = std::str::from_utf8(&header).map_err(|_| RelayClientError::Response)?;
    let mut lines = text
        .strip_suffix("\r\n\r\n")
        .ok_or(RelayClientError::Response)?
        .split("\r\n");
    if lines.next() != Some("HTTP/1.1 200 OK") {
        return Err(RelayClientError::Response);
    }
    if lines.next() != Some("Content-Type: application/json") {
        return Err(RelayClientError::Response);
    }
    let len: usize = lines
        .next()
        .and_then(|x| x.strip_prefix("Content-Length: "))
        .filter(|x| !x.starts_with('0') && x.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|x| x.parse().ok())
        .filter(|n| *n > 0 && *n <= MAX_RELAY_WIRE_BYTES)
        .ok_or(RelayClientError::Response)?;
    if lines.next() != Some("Connection: close")
        || lines.next() != Some("Cache-Control: no-store")
        || lines.next().is_some()
    {
        return Err(RelayClientError::Response);
    }
    let mut body = Zeroizing::new(vec![0; len]);
    stream.read_exact(&mut body).map_err(transport)?;
    let mut trailing = [0];
    if stream.read(&mut trailing).map_err(transport)? != 0 {
        return Err(RelayClientError::Response);
    }
    RelayResponse::parse(&body).map_err(|_| RelayClientError::Response)
}
impl ApprovedRelayEndpoint {
    /// Consumes the exact endpoint review and bearer, sends at most one typed
    /// request. Server approval, scope and execution remain independent.
    pub fn send(
        self,
        bearer: RelayClientBearer,
        request: &RelayRequest,
    ) -> Result<RelayResponse, RelayClientError> {
        if log::STATIC_MAX_LEVEL != log::LevelFilter::Off {
            return Err(RelayClientError::LoggingUnsafe);
        }
        let body = Zeroizing::new(request.encode().map_err(|_| RelayClientError::Response)?);
        let endpoint = self.0;
        let deadline = Instant::now() + TIMEOUT;
        let socket = TcpStream::connect_timeout(&endpoint.address, TIMEOUT).map_err(transport)?;
        let mut socket = DeadlineSocket { socket, deadline };
        let mut tls = ClientConnection::new(endpoint.config, endpoint.name)
            .map_err(|_| RelayClientError::Transport)?;
        // Do not send bearer bytes until the peer certificate has passed normal
        // TLS chain and SAN verification.
        while tls.is_handshaking() {
            tls.complete_io(&mut socket).map_err(transport)?;
        }
        let mut stream = StreamOwned::new(tls, socket);
        let head = format!(
            "POST /v1/relay HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nAuthorization: ",
            endpoint.address,
            body.len()
        );
        stream.write_all(head.as_bytes()).map_err(transport)?;
        stream.write_all(bearer.0.as_bytes()).map_err(transport)?;
        stream.write_all(b"\r\n\r\n").map_err(transport)?;
        stream.write_all(&body).map_err(transport)?;
        stream.flush().map_err(transport)?;
        drop(bearer);
        let result = read_reply(&mut stream)?;
        let matches = match request {
            RelayRequest::Catalog(r) => {
                result.catalog_status().is_some()
                    && result.project_id() == r.project_id()
                    && result.request_id() == r.request_id()
                    && result.review_digest() == r.digest()
            }
            RelayRequest::TextPreview(r) => {
                result.preview_status().is_some() && result.matches_preview(r)
            }
            RelayRequest::TextConfirm(r) => {
                result.mock_text_status().is_some()
                    && result.project_id() == r.project_id()
                    && result.request_id() == r.request_id()
                    && result.review_digest() == r.review_digest()
            }
        };
        if !matches {
            return Err(RelayClientError::Response);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::relay_protocol::RelayCatalogRequest;
    #[test]
    fn exact_framing_rejects_redirect_duplicate_and_trailing_data() {
        let req = RelayCatalogRequest::new("fixture", "11111111111111111111111111111111").unwrap();
        let body = RelayResponse::mock_catalog(&req).encode().unwrap();
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
            body.len()
        );
        let wire = [head.as_bytes(), &body].concat();
        assert!(read_reply(&mut wire.as_slice()).is_ok());
        for altered in [
            head.replace("200 OK", "302 Found"),
            head.replace(
                "Connection: close",
                "Transfer-Encoding: chunked\r\nConnection: close",
            ),
            head.replace(
                "Connection: close",
                "Content-Length: 2\r\nConnection: close",
            ),
        ] {
            let wire = [altered.as_bytes(), &body].concat();
            assert!(read_reply(&mut wire.as_slice()).is_err());
        }
        let wire = [wire.as_slice(), b"x"].concat();
        assert!(read_reply(&mut wire.as_slice()).is_err());
    }
}
