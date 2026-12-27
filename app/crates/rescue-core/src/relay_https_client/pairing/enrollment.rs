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
    ca: Zeroizing<Vec<u8>>,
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
            ca: Zeroizing::new(ca_der.to_vec()),
            project: project_id.into(),
        })
    }
    pub fn encode(&self) -> Result<Vec<u8>, RelayClientError> {
        let mut hex = Zeroizing::new(String::with_capacity(self.ca.len() * 2));
        for byte in self.ca.iter() {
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
        let mut ca = Zeroizing::new(Vec::with_capacity(hex.len() / 2));
        for pair in hex.as_chunks::<2>().0 {
            let hi = nibble(pair[0]).ok_or(RelayClientError::InvalidEndpoint)?;
            let lo = nibble(pair[1]).ok_or(RelayClientError::InvalidEndpoint)?;
            ca.push((hi << 4) | lo);
        }
        Self::new(address, wire.server_name, &ca, wire.project_id)
    }
    pub(super) fn config(&self) -> Result<RelayEnrollmentConfig, RelayClientError> {
        RelayEnrollmentConfig::prepare(self.address, &self.server_name, &self.ca, &self.project)
    }
    // Public metadata can be maliciously crafted before the actual code is
    // entered. Inspect both textual fields and decoded certificate bytes.
    // This is an exact echo guard, not an arbitrary secret scanner.
    pub(super) fn reject_pairing_code_echo(
        &self,
        code: &PairingCode,
    ) -> Result<(), RelayClientError> {
        code.rejects_metadata(&[&self.address.to_string(), &self.server_name, &self.project])
            .map_err(|_| RelayClientError::CredentialEcho)?;
        let raw = code.as_str().as_bytes();
        if self
            .ca
            .windows(raw.len())
            .any(|window| window.eq_ignore_ascii_case(raw))
        {
            return Err(RelayClientError::CredentialEcho);
        }
        // The public wire field is lowercase hexadecimal. A pairing code
        // may be echoed in that representation even if the decoded DER
        // contains binary bytes, not ASCII. Match every nibble alignment,
        // without allocating the hex string or a second secret buffer.
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let encoded_len = self.ca.len() * 2;
        if encoded_len >= raw.len()
            && (0..=encoded_len - raw.len()).any(|start| {
                raw.iter().enumerate().all(|(offset, expected)| {
                    let index = start + offset;
                    let b = self.ca[index / 2];
                    let nibble = if index % 2 == 0 { b >> 4 } else { b & 0xf };
                    HEX[nibble as usize] == *expected
                })
            })
        {
            return Err(RelayClientError::CredentialEcho);
        }
        Ok(())
    }
    /// Still unreviewed; caller supplies separate operator trust information.
    pub fn into_config(self) -> Result<RelayEnrollmentConfig, RelayClientError> {
        self.config()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decoded_certificate_bytes_are_included_in_exact_code_echo_guard() {
        // Synthetic decoded certificate bytes, not a valid trust anchor.
        // The strict public parser separately refuses invalid certificates.
        let code = PairingCode::from_owned_bytes(vec![b'a'; 32]).unwrap();
        let metadata = RelayEnrollmentMetadata {
            address: "127.0.0.1:9".parse().unwrap(),
            server_name: "localhost".into(),
            ca: Zeroizing::new([b"prefix".as_slice(), &[b'A'; 32], b"suffix"].concat()),
            project: "project".into(),
        };
        assert!(matches!(
            metadata.reject_pairing_code_echo(&code),
            Err(RelayClientError::CredentialEcho)
        ));
    }
}
