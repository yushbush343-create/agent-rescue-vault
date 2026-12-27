//! Strict one-time catalog pairing metadata. No endpoint discovery, network,
//! provider keys, or server authority. Owned secret buffers are zeroized.
use serde::{Deserialize, Serialize};
use thiserror::Error;
use zeroize::Zeroizing;

pub const MAX_PAIRING_WIRE_BYTES: usize = 2048;
pub const MAX_PAIRING_SESSION_TTL_SECONDS: u32 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PairingProtocolError {
    #[error("invalid pairing wire message")]
    Invalid,
    #[error("pairing credential appears in metadata")]
    CredentialEcho,
    #[error("pairing entropy unavailable")]
    Entropy,
}

fn hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        && value.bytes().any(|b| b != b'0')
}
fn scope(project: &str, request: &str, backend: &str) -> bool {
    crate::relay_protocol::catalog_review_digest(project, request).is_ok() && hex(backend, 64)
}
fn contains(value: &str, secret: &str) -> bool {
    value
        .as_bytes()
        .windows(secret.len())
        .any(|w| w.eq_ignore_ascii_case(secret.as_bytes()))
}
pub struct PairingCode(Zeroizing<String>);
pub struct PairingCodeTransfer(Zeroizing<String>);
impl PairingCodeTransfer {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl PairingCode {
    /// Consume a bounded native byte-array allocation. The owned buffer
    /// is zeroized on every rejection; valid canonical ASCII transfers the
    /// same allocation into a zeroized String without a second secret copy.
    pub fn from_owned_bytes(value: Vec<u8>) -> Result<Self, PairingProtocolError> {
        let mut bytes = Zeroizing::new(value);
        if bytes.len() != 32
            || !bytes
                .iter()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
            || bytes.iter().all(|b| *b == b'0')
        {
            return Err(PairingProtocolError::Invalid);
        }
        let value = String::from_utf8(std::mem::take(&mut *bytes)).map_err(|error| {
            let _discard = Zeroizing::new(error.into_bytes());
            PairingProtocolError::Invalid
        })?;
        Ok(Self(Zeroizing::new(value)))
    }
    pub fn from_transfer(value: String) -> Result<Self, PairingProtocolError> {
        let value = Zeroizing::new(value);
        if !hex(&value, 32) {
            return Err(PairingProtocolError::Invalid);
        }
        Ok(Self(value))
    }
    pub fn new(value: String) -> Result<Self, PairingProtocolError> {
        Self::from_transfer(value)
    }
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
    #[cfg(feature = "provider-openai-host")]
    pub(crate) fn generate() -> Result<Self, PairingProtocolError> {
        use std::fmt::Write;
        let mut bytes = Zeroizing::new([0u8; 16]);
        getrandom::fill(bytes.as_mut()).map_err(|_| PairingProtocolError::Entropy)?;
        let mut value = Zeroizing::new(String::with_capacity(32));
        for b in bytes.iter() {
            write!(&mut value, "{b:02x}").map_err(|_| PairingProtocolError::Entropy)?;
        }
        if !hex(&value, 32) {
            return Err(PairingProtocolError::Entropy);
        }
        Ok(Self(value))
    }
    pub fn into_transfer(self) -> PairingCodeTransfer {
        PairingCodeTransfer(self.0)
    }
    pub(crate) fn rejects_metadata(&self, values: &[&str]) -> Result<(), PairingProtocolError> {
        if values.iter().any(|value| contains(value, &self.0)) {
            return Err(PairingProtocolError::CredentialEcho);
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireRequest<'a> {
    version: u32,
    operation: &'a str,
    project_id: &'a str,
    request_id: &'a str,
    backend_digest: &'a str,
    pairing_code: &'a str,
}
pub struct PairingRequest {
    project: String,
    request: String,
    backend: String,
    code: PairingCode,
}
impl PairingRequest {
    pub fn new(
        project_id: &str,
        request_id: &str,
        backend_digest: &str,
        code: PairingCode,
    ) -> Result<Self, PairingProtocolError> {
        if !scope(project_id, request_id, backend_digest) {
            return Err(PairingProtocolError::Invalid);
        }
        code.rejects_metadata(&[project_id, request_id, backend_digest])?;
        Ok(Self {
            project: project_id.into(),
            request: request_id.into(),
            backend: backend_digest.into(),
            code,
        })
    }
    pub fn project_id(&self) -> &str {
        &self.project
    }
    pub fn request_id(&self) -> &str {
        &self.request
    }
    pub fn backend_digest(&self) -> &str {
        &self.backend
    }
    #[cfg(feature = "relay-pairing-client")]
    pub(crate) fn reject_code_echo(&self, values: &[&str]) -> Result<(), PairingProtocolError> {
        self.code.rejects_metadata(values)
    }
    pub fn into_code(self) -> PairingCode {
        self.code
    }
    pub fn parse(bytes: &[u8]) -> Result<Self, PairingProtocolError> {
        if bytes.len() > MAX_PAIRING_WIRE_BYTES {
            return Err(PairingProtocolError::Invalid);
        }
        let v: WireRequest<'_> =
            serde_json::from_slice(bytes).map_err(|_| PairingProtocolError::Invalid)?;
        if v.version != 1 || v.operation != "pair" {
            return Err(PairingProtocolError::Invalid);
        }
        Self::new(
            v.project_id,
            v.request_id,
            v.backend_digest,
            PairingCode::from_transfer(v.pairing_code.into())?,
        )
    }
    pub fn encode(&self) -> Result<Zeroizing<Vec<u8>>, PairingProtocolError> {
        let v = WireRequest {
            version: 1,
            operation: "pair",
            project_id: &self.project,
            request_id: &self.request,
            backend_digest: &self.backend,
            pairing_code: self.code.as_str(),
        };
        let raw =
            Zeroizing::new(serde_json::to_vec(&v).map_err(|_| PairingProtocolError::Invalid)?);
        if raw.len() > MAX_PAIRING_WIRE_BYTES {
            return Err(PairingProtocolError::Invalid);
        }
        Ok(raw)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireResponse<'a> {
    version: u32,
    operation: &'a str,
    project_id: &'a str,
    request_id: &'a str,
    backend_digest: &'a str,
    scope: &'a str,
    ttl_seconds: u32,
    bearer: &'a str,
}
pub struct PairingResponse {
    project: String,
    request: String,
    backend: String,
    ttl: u32,
    bearer: Zeroizing<String>,
}
impl PairingResponse {
    pub fn new(
        project_id: &str,
        request_id: &str,
        backend_digest: &str,
        bearer_header: String,
        ttl_seconds: u32,
    ) -> Result<Self, PairingProtocolError> {
        let bearer = Zeroizing::new(bearer_header);
        let token = bearer
            .strip_prefix("Bearer ")
            .ok_or(PairingProtocolError::Invalid)?;
        if !scope(project_id, request_id, backend_digest)
            || !hex(token, 64)
            || !(1..=MAX_PAIRING_SESSION_TTL_SECONDS).contains(&ttl_seconds)
        {
            return Err(PairingProtocolError::Invalid);
        }
        if [project_id, request_id, backend_digest]
            .iter()
            .any(|v| contains(v, token))
        {
            return Err(PairingProtocolError::CredentialEcho);
        }
        Ok(Self {
            project: project_id.into(),
            request: request_id.into(),
            backend: backend_digest.into(),
            ttl: ttl_seconds,
            bearer,
        })
    }
    pub fn project_id(&self) -> &str {
        &self.project
    }
    pub fn request_id(&self) -> &str {
        &self.request
    }
    pub fn backend_digest(&self) -> &str {
        &self.backend
    }
    pub fn ttl_seconds(&self) -> u32 {
        self.ttl
    }
    #[cfg(feature = "relay-pairing-client")]
    pub(crate) fn into_bearer_header(self) -> Zeroizing<String> {
        self.bearer
    }
    pub fn parse(bytes: &[u8]) -> Result<Self, PairingProtocolError> {
        if bytes.len() > MAX_PAIRING_WIRE_BYTES {
            return Err(PairingProtocolError::Invalid);
        }
        let v: WireResponse<'_> =
            serde_json::from_slice(bytes).map_err(|_| PairingProtocolError::Invalid)?;
        if v.version != 1 || v.operation != "pair_result" || v.scope != "catalog_read" {
            return Err(PairingProtocolError::Invalid);
        }
        Self::new(
            v.project_id,
            v.request_id,
            v.backend_digest,
            v.bearer.into(),
            v.ttl_seconds,
        )
    }
    pub fn encode(&self) -> Result<Zeroizing<Vec<u8>>, PairingProtocolError> {
        let v = WireResponse {
            version: 1,
            operation: "pair_result",
            project_id: &self.project,
            request_id: &self.request,
            backend_digest: &self.backend,
            scope: "catalog_read",
            ttl_seconds: self.ttl,
            bearer: &self.bearer,
        };
        let raw =
            Zeroizing::new(serde_json::to_vec(&v).map_err(|_| PairingProtocolError::Invalid)?);
        if raw.len() > MAX_PAIRING_WIRE_BYTES {
            return Err(PairingProtocolError::Invalid);
        }
        Ok(raw)
    }
}
