//! Untrusted portable invitation metadata. Contains no expected fingerprint,
//! code, bearer, provider key, authorization, URL, or transport fallback.
use super::*;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

pub const MAX_ENROLLMENT_METADATA_BYTES: usize = 36 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireEnrollment<'a> {
    version: u32,
    address: &'a str,
    server_name: &'a str,
    ca_der_hex: &'a str,
    project_id: &'a str,
}

/// Operator-exportable public configuration only. The independently
/// obtained endpoint fingerprint and project are still required by
/// RelayEnrollmentConfig::review; this file cannot authorize itself.
pub struct RelayEnrollmentMetadata {
    address: SocketAddr,
    server_name: String,
    ca: Vec<u8>,
    project: String,
}
impl RelayEnrollmentMetadata {
    pub fn new(
        address: SocketAddr,
        server_name: &str,
        ca_der: &[u8],
        project_id: &str,
    ) -> Result<Self, RelayClientError> {
        // Validate every field, including CA parse and credential-like SAN,
        // without opening a socket or accessing any secret source.
        RelayEnrollmentConfig::prepare(address, server_name, ca_der, project_id)?;
        Ok(Self {
            address,
            server_name: server_name.into(),
            ca: ca_der.to_vec(),
            project: project_id.into(),
        })
    }
    pub fn encode(&self) -> Result<Vec<u8>, RelayClientError> {
        let mut hex = String::with_capacity(self.ca.len() * 2);
        for byte in &self.ca {
            write!(&mut hex, "{byte:02x}").map_err(|_| RelayClientError::InvalidEndpoint)?;
        }
        let address = self.address.to_string();
        let wire = WireEnrollment {
            version: 1,
            address: &address,
            server_name: &self.server_name,
            ca_der_hex: &hex,
            project_id: &self.project,
        };
        let raw = serde_json::to_vec(&wire).map_err(|_| RelayClientError::InvalidEndpoint)?;
        if raw.len() > MAX_ENROLLMENT_METADATA_BYTES {
            return Err(RelayClientError::InvalidEndpoint);
        }
        Ok(raw)
    }
    pub fn parse(bytes: &[u8]) -> Result<Self, RelayClientError> {
        if bytes.is_empty() || bytes.len() > MAX_ENROLLMENT_METADATA_BYTES {
            return Err(RelayClientError::InvalidEndpoint);
        }
        let wire: WireEnrollment<'_> =
            serde_json::from_slice(bytes).map_err(|_| RelayClientError::InvalidEndpoint)?;
        if wire.version != 1 {
            return Err(RelayClientError::InvalidEndpoint);
        }
        let address: SocketAddr = wire
            .address
            .parse()
            .map_err(|_| RelayClientError::InvalidEndpoint)?;
        if address.to_string() != wire.address {
            return Err(RelayClientError::InvalidEndpoint);
        }
        let hex = wire.ca_der_hex.as_bytes();
        if hex.is_empty() || hex.len() > MAX_CA_BYTES * 2 || hex.len() % 2 != 0 {
            return Err(RelayClientError::InvalidEndpoint);
        }
        let nibble = |v: u8| match v {
            b'0'..=b'9' => Some(v - b'0'),
            b'a'..=b'f' => Some(v - b'a' + 10),
            _ => None,
        };
        let mut ca = Vec::with_capacity(hex.len() / 2);
        for pair in hex.as_chunks::<2>().0 {
            let hi = nibble(pair[0]).ok_or(RelayClientError::InvalidEndpoint)?;
            let lo = nibble(pair[1]).ok_or(RelayClientError::InvalidEndpoint)?;
            ca.push((hi << 4) | lo);
        }
        Self::new(address, wire.server_name, &ca, wire.project_id)
    }
    /// Still unreviewed; caller supplies separate operator trust information.
    pub fn into_config(self) -> Result<RelayEnrollmentConfig, RelayClientError> {
        RelayEnrollmentConfig::prepare(self.address, &self.server_name, &self.ca, &self.project)
    }
}
