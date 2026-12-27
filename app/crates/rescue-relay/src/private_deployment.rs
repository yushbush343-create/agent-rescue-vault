//! Pure, bounded operator preflight for a private mock-catalog relay.
//! No socket bind, key access, file discovery, credentials, provider
//! dispatch, or claim of a reachable/deployed service. Address review is
//! source-address admission, not independent device identity.
use crate::{OperatorRunLimits, PrivateRelayNetwork};
use rescue_core::{relay_https_client::RelayEndpointReview, relay_protocol::RelayCatalogRequest};
use rustls::{
    RootCertStore,
    client::{WebPkiServerVerifier, danger::ServerCertVerifier},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use serde::{Deserialize, Serialize};
use std::{
    fmt::{self, Write},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    sync::Arc,
};

pub const MAX_PRIVATE_DEPLOYMENT_MANIFEST_BYTES: usize = 68 * 1024;
const MAX_CERT_BYTES: usize = 16 * 1024;
const MODE: &str = "mock_catalog_only";
const DOMAIN: &[u8] =
    b"agent-rescue/private-relay-deployment/v1\0POST /v1/pair\0POST /v1/relay\0catalog_read\0";

/// Static error categories only: no raw manifest, field values, path, DER,
/// or underlying parser/verifier error can appear in Display or Debug.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivateDeploymentError {
    InvalidManifest,
    InvalidNetwork,
    InvalidProject,
    InvalidLimits,
    CertificateRejected,
    ReviewMismatch,
}
impl fmt::Display for PrivateDeploymentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidManifest => "invalid bounded private deployment manifest",
            Self::InvalidNetwork => "invalid private relay network scope",
            Self::InvalidProject => "invalid private relay project scope",
            Self::InvalidLimits => "invalid private relay service limits",
            Self::CertificateRejected => "private relay public certificate rejected",
            Self::ReviewMismatch => "private relay deployment review mismatch",
        })
    }
}
impl std::error::Error for PrivateDeploymentError {}
type Result<T> = std::result::Result<T, PrivateDeploymentError>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireManifest<'a> {
    version: u32,
    mode: &'a str,
    local_addr: &'a str,
    peer_addr: &'a str,
    project_id: &'a str,
    seconds: u64,
    max_requests: usize,
    ca_der_hex: &'a str,
    leaf_der_hex: &'a str,
}
fn encode_hex(bytes: &[u8]) -> Result<String> {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(&mut hex, "{byte:02x}").map_err(|_| PrivateDeploymentError::InvalidManifest)?;
    }
    Ok(hex)
}
fn decode_der(value: &str) -> Result<Vec<u8>> {
    let raw = value.as_bytes();
    if raw.is_empty() || raw.len() > MAX_CERT_BYTES * 2 || raw.len() % 2 != 0 {
        return Err(PrivateDeploymentError::InvalidManifest);
    }
    let nibble = |byte| match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        _ => Err(PrivateDeploymentError::InvalidManifest),
    };
    raw.as_chunks::<2>()
        .0
        .iter()
        .map(|pair| Ok((nibble(pair[0])? << 4) | nibble(pair[1])?))
        .collect()
}
fn canonical_manifest(
    network: PrivateRelayNetwork,
    project: &str,
    limits: OperatorRunLimits,
    ca: &[u8],
    leaf: &[u8],
) -> Result<Vec<u8>> {
    let local = network.local().to_string();
    let peer = network.peer().to_string();
    let ca_hex = encode_hex(ca)?;
    let leaf_hex = encode_hex(leaf)?;
    let wire = WireManifest {
        version: 1,
        mode: MODE,
        local_addr: &local,
        peer_addr: &peer,
        project_id: project,
        seconds: limits.seconds(),
        max_requests: limits.requests(),
        ca_der_hex: &ca_hex,
        leaf_der_hex: &leaf_hex,
    };
    let data = serde_json::to_vec(&wire).map_err(|_| PrivateDeploymentError::InvalidManifest)?;
    if data.len() > MAX_PRIVATE_DEPLOYMENT_MANIFEST_BYTES {
        return Err(PrivateDeploymentError::InvalidManifest);
    }
    Ok(data)
}
fn validate_public_tls(network: PrivateRelayNetwork, ca: &[u8], leaf: &[u8]) -> Result<String> {
    validate_public_tls_at(network, ca, leaf, UnixTime::now())
}
fn validate_public_tls_at(
    network: PrivateRelayNetwork,
    ca: &[u8],
    leaf: &[u8],
    verification_time: UnixTime,
) -> Result<String> {
    if ca.is_empty()
        || leaf.is_empty()
        || ca.len() > MAX_CERT_BYTES
        || leaf.len() > MAX_CERT_BYTES
        || ca == leaf
    {
        return Err(PrivateDeploymentError::CertificateRejected);
    }
    let mut trust = RootCertStore::empty();
    trust
        .add(CertificateDer::from(ca.to_vec()))
        .map_err(|_| PrivateDeploymentError::CertificateRejected)?;
    let verifier = WebPkiServerVerifier::builder_with_provider(
        Arc::new(trust),
        Arc::new(rustls::crypto::aws_lc_rs::default_provider()),
    )
    .build()
    .map_err(|_| PrivateDeploymentError::CertificateRejected)?;
    let ip = network.local().ip().to_string();
    let name = ServerName::try_from(ip.clone())
        .map_err(|_| PrivateDeploymentError::CertificateRejected)?;
    verifier
        .verify_server_cert(
            &CertificateDer::from(leaf),
            &[],
            &name,
            &[],
            verification_time,
        )
        .map_err(|_| PrivateDeploymentError::CertificateRejected)?;
    // Client invitation trust remains separate from the deployment approval:
    // CA/address/IP-SAN fingerprint intentionally does not pin leaf rotation.
    let endpoint = RelayEndpointReview::prepare(SocketAddr::V4(network.local()), &ip, ca)
        .map_err(|_| PrivateDeploymentError::CertificateRejected)?;
    Ok(endpoint.digest().to_owned())
}
fn scoped_digest(bytes: &[u8]) -> Result<String> {
    let suite = rustls::crypto::aws_lc_rs::cipher_suite::TLS13_AES_128_GCM_SHA256
        .tls13()
        .ok_or(PrivateDeploymentError::InvalidManifest)?;
    let mut hash = suite.common.hash_provider.start();
    hash.update(DOMAIN);
    hash.update(&(bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
    encode_hex(hash.finish().as_ref())
}

/// Immutable scoped preflight, using only explicit public configuration.
/// Successful verification means this DER leaf chains to the supplied CA,
/// matches the numeric IPv4 SAN and has valid leaf dates at review time.
/// The explicit CA is a WebPKI trust anchor: its certificate date is not
/// independently validated, and an operator must manage CA rotation/trust.
/// It proves neither
/// private-key possession nor that an interface, peer or firewall is managed.
pub struct PrivateDeploymentPlan {
    network: PrivateRelayNetwork,
    project: String,
    limits: OperatorRunLimits,
    ca: Vec<u8>,
    leaf: Vec<u8>,
    canonical: Vec<u8>,
    digest: String,
    endpoint_digest: String,
}
impl PrivateDeploymentPlan {
    pub fn prepare(
        network: PrivateRelayNetwork,
        project: &str,
        limits: OperatorRunLimits,
        ca_der: &[u8],
        leaf_der: &[u8],
    ) -> Result<Self> {
        RelayCatalogRequest::new(project, "10000000000000000000000000000000")
            .map_err(|_| PrivateDeploymentError::InvalidProject)?;
        // The deployment summary may display the project label. Conservatively
        // exclude contiguous raw 128-bit/256-bit hex-shaped credentials too;
        // known provider prefixes are already rejected by the relay protocol.
        if project
            .as_bytes()
            .windows(32)
            .any(|window| window.iter().all(u8::is_ascii_hexdigit))
        {
            return Err(PrivateDeploymentError::InvalidProject);
        }
        let endpoint_digest = validate_public_tls(network, ca_der, leaf_der)?;
        let canonical = canonical_manifest(network, project, limits, ca_der, leaf_der)?;
        let digest = scoped_digest(&canonical)?;
        Ok(Self {
            network,
            project: project.into(),
            limits,
            ca: ca_der.to_vec(),
            leaf: leaf_der.to_vec(),
            canonical,
            digest,
            endpoint_digest,
        })
    }
    /// Strict versioned JSON. Unknown/duplicate fields, noncanonical address
    /// syntax, uppercase/invalid hex, and out-of-bounds bytes fail closed.
    /// Reordered keys and whitespace normalize to the same exact semantic plan.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.is_empty() || bytes.len() > MAX_PRIVATE_DEPLOYMENT_MANIFEST_BYTES {
            return Err(PrivateDeploymentError::InvalidManifest);
        }
        let wire: WireManifest<'_> =
            serde_json::from_slice(bytes).map_err(|_| PrivateDeploymentError::InvalidManifest)?;
        if wire.version != 1 || wire.mode != MODE {
            return Err(PrivateDeploymentError::InvalidManifest);
        }
        let local = wire
            .local_addr
            .parse::<SocketAddrV4>()
            .map_err(|_| PrivateDeploymentError::InvalidNetwork)?;
        let peer = wire
            .peer_addr
            .parse::<Ipv4Addr>()
            .map_err(|_| PrivateDeploymentError::InvalidNetwork)?;
        if local.to_string() != wire.local_addr || peer.to_string() != wire.peer_addr {
            return Err(PrivateDeploymentError::InvalidNetwork);
        }
        let network = PrivateRelayNetwork::review(local, peer)
            .map_err(|_| PrivateDeploymentError::InvalidNetwork)?;
        let limits = OperatorRunLimits::new(wire.seconds, wire.max_requests)
            .map_err(|_| PrivateDeploymentError::InvalidLimits)?;
        let ca = decode_der(wire.ca_der_hex)?;
        let leaf = decode_der(wire.leaf_der_hex)?;
        Self::prepare(network, wire.project_id, limits, &ca, &leaf)
    }
    pub fn encode(&self) -> Result<Vec<u8>> {
        Ok(self.canonical.clone())
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn endpoint_digest(&self) -> &str {
        &self.endpoint_digest
    }
    pub fn network(&self) -> &PrivateRelayNetwork {
        &self.network
    }
    pub fn project_id(&self) -> &str {
        &self.project
    }
    pub fn limits(&self) -> OperatorRunLimits {
        self.limits
    }
    pub fn ca_der(&self) -> &[u8] {
        &self.ca
    }
    pub fn leaf_der(&self) -> &[u8] {
        &self.leaf
    }
    /// One consuming exact approval. No socket, key or provider capability is
    /// acquired here. The run-only binder must still verify key possession,
    /// approved configuration and actual interface readiness.
    pub fn confirm(self, approved_digest: &str) -> Result<ApprovedPrivateDeployment> {
        self.confirm_at(approved_digest, UnixTime::now())
    }
    fn confirm_at(
        self,
        approved_digest: &str,
        verification_time: UnixTime,
    ) -> Result<ApprovedPrivateDeployment> {
        if self.digest != approved_digest {
            return Err(PrivateDeploymentError::ReviewMismatch);
        }
        // A retained plan may outlive the leaf certificate. Exact digest
        // equality is necessary but not sufficient for current validity.
        validate_public_tls_at(self.network, &self.ca, &self.leaf, verification_time)?;
        Ok(ApprovedPrivateDeployment(self))
    }
}
pub struct ApprovedPrivateDeployment(PrivateDeploymentPlan);
impl ApprovedPrivateDeployment {
    pub fn plan(&self) -> &PrivateDeploymentPlan {
        &self.0
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const CA: &[u8] = include_bytes!("../tests/fixtures/private-deployment/ca.der");
    const LEAF: &[u8] = include_bytes!("../tests/fixtures/private-deployment/leaf.der");
    const ROTATED: &[u8] = include_bytes!("../tests/fixtures/private-deployment/leaf-rotated.der");
    const WRONG_CA: &[u8] = include_bytes!("../tests/fixtures/tls/fixture-ca.der");
    fn network(local: &str, peer: &str) -> PrivateRelayNetwork {
        PrivateRelayNetwork::review(local.parse().unwrap(), peer.parse().unwrap()).unwrap()
    }
    fn plan(
        local: &str,
        peer: &str,
        project: &str,
        seconds: u64,
        requests: usize,
        leaf: &[u8],
    ) -> PrivateDeploymentPlan {
        PrivateDeploymentPlan::prepare(
            network(local, peer),
            project,
            OperatorRunLimits::new(seconds, requests).unwrap(),
            CA,
            leaf,
        )
        .unwrap()
    }
    #[test]
    fn exact_canonical_manifest_and_review_digest_bind_every_scope_field() {
        let base = || {
            plan(
                "192.168.77.10:8443",
                "192.168.77.11",
                "fixture-project",
                60,
                8,
                LEAF,
            )
        };
        let reviewed = base();
        let bytes = reviewed.encode().unwrap();
        let parsed = PrivateDeploymentPlan::parse(&bytes).unwrap();
        assert_eq!(parsed.encode().unwrap(), bytes);
        assert_eq!(parsed.digest(), reviewed.digest());
        assert_eq!(parsed.endpoint_digest(), reviewed.endpoint_digest());
        assert_eq!(parsed.network().local().to_string(), "192.168.77.10:8443");
        assert_eq!(parsed.network().peer().to_string(), "192.168.77.11");
        assert_eq!(parsed.project_id(), "fixture-project");
        assert_eq!(parsed.limits().seconds(), 60);
        assert_eq!(parsed.limits().requests(), 8);
        assert_eq!(parsed.ca_der(), CA);
        assert_eq!(parsed.leaf_der(), LEAF);
        for changed in [
            plan(
                "192.168.77.10:8444",
                "192.168.77.11",
                "fixture-project",
                60,
                8,
                LEAF,
            ),
            plan(
                "192.168.77.10:8443",
                "192.168.77.12",
                "fixture-project",
                60,
                8,
                LEAF,
            ),
            plan(
                "192.168.77.10:8443",
                "192.168.77.11",
                "other-project",
                60,
                8,
                LEAF,
            ),
            plan(
                "192.168.77.10:8443",
                "192.168.77.11",
                "fixture-project",
                61,
                8,
                LEAF,
            ),
            plan(
                "192.168.77.10:8443",
                "192.168.77.11",
                "fixture-project",
                60,
                9,
                LEAF,
            ),
            plan(
                "192.168.77.10:8443",
                "192.168.77.11",
                "fixture-project",
                60,
                8,
                ROTATED,
            ),
        ] {
            assert_ne!(changed.digest(), reviewed.digest());
            assert!(changed.confirm(reviewed.digest()).is_err());
        }
        let rotated = plan(
            "192.168.77.10:8443",
            "192.168.77.11",
            "fixture-project",
            60,
            8,
            ROTATED,
        );
        assert_eq!(rotated.endpoint_digest(), reviewed.endpoint_digest());
        assert!(base().confirm(reviewed.digest()).is_ok());
    }
    #[test]
    fn strict_manifest_rejects_unexpected_credentials_public_network_and_bad_bounds() {
        let base = plan(
            "192.168.77.10:8443",
            "192.168.77.11",
            "fixture-project",
            60,
            8,
            LEAF,
        );
        let raw = base.encode().unwrap();
        assert!(
            PrivateDeploymentPlan::parse(&vec![0; MAX_PRIVATE_DEPLOYMENT_MANIFEST_BYTES + 1])
                .is_err()
        );
        let text = std::str::from_utf8(&raw).unwrap();
        for (field, replacement) in [
            ("local_addr", serde_json::json!("0.0.0.0:8443")),
            ("local_addr", serde_json::json!("8.8.8.8:8443")),
            ("local_addr", serde_json::json!("192.168.77.10:0")),
            ("local_addr", serde_json::json!("127.0.0.1:8443")),
            ("local_addr", serde_json::json!("[::1]:8443")),
            ("local_addr", serde_json::json!("192.168.77.10:08443")),
            ("peer_addr", serde_json::json!("8.8.8.8")),
            ("peer_addr", serde_json::json!("192.168.77.10")),
            ("version", serde_json::json!(2)),
            ("mode", serde_json::json!("provider")),
            ("project_id", serde_json::json!("ghp_fixture")),
            ("seconds", serde_json::json!(0)),
            ("seconds", serde_json::json!(121)),
            ("max_requests", serde_json::json!(17)),
            ("ca_der_hex", serde_json::json!("ab".repeat(16385))),
            ("leaf_der_hex", serde_json::json!("not-hex")),
            ("private_key", serde_json::json!("synthetic-marker")),
            ("bearer", serde_json::json!("synthetic-marker")),
        ] {
            let mut value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
            value[field] = replacement;
            let wire = serde_json::to_vec(&value).unwrap();
            assert!(
                PrivateDeploymentPlan::parse(&wire).is_err(),
                "unexpected fixture field accepted: {field}"
            );
        }
        let duplicate = text.replacen("\"version\":1", "\"version\":1,\"version\":1", 1);
        assert!(PrivateDeploymentPlan::parse(duplicate.as_bytes()).is_err());
    }
    #[test]
    fn raw_pairing_or_bearer_shaped_labels_never_become_public_metadata() {
        let n = network("192.168.77.10:8443", "192.168.77.11");
        let limits = OperatorRunLimits::new(30, 2).unwrap();
        for label in [
            "a".repeat(32),
            "F".repeat(64),
            format!("project-{}", "b".repeat(32)),
        ] {
            assert!(matches!(
                PrivateDeploymentPlan::prepare(n, &label, limits, CA, LEAF),
                Err(PrivateDeploymentError::InvalidProject)
            ));
        }
        assert!(PrivateDeploymentPlan::prepare(n, "fixture-project-123", limits, CA, LEAF).is_ok());
    }
    #[test]
    fn actual_controller_generated_project_ids_and_exact_limit_edges() {
        // Android accessible.rs Command::CreateProject allocates project-{n},
        // n=1..=10000, independently of the user-visible title.
        let n = network("192.168.77.10:8443", "192.168.77.11");
        for project in ["project-1", "project-10000"] {
            for (seconds, requests) in [(1, 1), (120, 16)] {
                let p = PrivateDeploymentPlan::prepare(
                    n,
                    project,
                    OperatorRunLimits::new(seconds, requests).unwrap(),
                    CA,
                    LEAF,
                )
                .unwrap();
                let parsed = PrivateDeploymentPlan::parse(&p.encode().unwrap()).unwrap();
                assert_eq!(parsed.project_id(), project);
                assert_eq!(parsed.limits().seconds(), seconds);
                assert_eq!(parsed.limits().requests(), requests);
            }
        }
    }
    #[test]
    fn malformed_duplicate_missing_and_unknown_authority_never_echo_input() {
        let base = plan(
            "192.168.77.10:8443",
            "192.168.77.11",
            "project-1",
            60,
            8,
            LEAF,
        );
        let raw = base.encode().unwrap();
        let object: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        // Reordered keys and whitespace preserve exact semantic approval.
        let pretty = serde_json::to_vec_pretty(&object).unwrap();
        let round = PrivateDeploymentPlan::parse(&pretty).unwrap();
        assert_eq!(round.digest(), base.digest());
        assert_eq!(round.encode().unwrap(), raw);
        let raw_text = std::str::from_utf8(&raw).unwrap();
        for (field, value) in object.as_object().unwrap() {
            let duplicate = format!(
                "{{\"{field}\":{},{}",
                serde_json::to_string(value).unwrap(),
                &raw_text[1..]
            );
            assert!(matches!(
                PrivateDeploymentPlan::parse(duplicate.as_bytes()),
                Err(PrivateDeploymentError::InvalidManifest)
            ));
            let mut absent = object.clone();
            absent.as_object_mut().unwrap().remove(field);
            assert!(matches!(
                PrivateDeploymentPlan::parse(&serde_json::to_vec(&absent).unwrap()),
                Err(PrivateDeploymentError::InvalidManifest)
            ));
        }
        let marker = "synthetic-private-marker-never-echo";
        for field in [
            "approved",
            "deploy",
            "provider_key",
            "private_key",
            "key_path",
            "pairing_code",
            "bearer",
            "public_bind",
            "authorization",
            "endpoint_digest",
            "review_digest",
        ] {
            let mut payload = object.clone();
            payload[field] = serde_json::json!(marker);
            let error = PrivateDeploymentPlan::parse(&serde_json::to_vec(&payload).unwrap())
                .err()
                .unwrap();
            assert_eq!(error, PrivateDeploymentError::InvalidManifest);
            let rendered = format!("{error:?} {error}");
            assert!(!rendered.contains(marker));
            assert_eq!(
                rendered,
                "InvalidManifest invalid bounded private deployment manifest"
            );
        }
        let malformed = format!("{{\"{marker}\":");
        let e = PrivateDeploymentPlan::parse(malformed.as_bytes())
            .err()
            .unwrap();
        assert!(!format!("{e:?} {e}").contains(marker));
    }
    #[test]
    fn ipv4_aliases_and_numeric_noninteger_limits_fail_closed() {
        let raw = plan(
            "192.168.77.10:8443",
            "192.168.77.11",
            "project-1",
            60,
            8,
            LEAF,
        )
        .encode()
        .unwrap();
        let object: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        for (field, replacement, expected) in [
            (
                "local_addr",
                serde_json::json!("192.168.077.10:8443"),
                PrivateDeploymentError::InvalidNetwork,
            ),
            (
                "local_addr",
                serde_json::json!(" 192.168.77.10:8443"),
                PrivateDeploymentError::InvalidNetwork,
            ),
            (
                "local_addr",
                serde_json::json!("192.168.77.10:8443 "),
                PrivateDeploymentError::InvalidNetwork,
            ),
            (
                "local_addr",
                serde_json::json!("[::ffff:192.168.77.10]:8443"),
                PrivateDeploymentError::InvalidNetwork,
            ),
            (
                "local_addr",
                serde_json::json!("192.168.77.0:8443"),
                PrivateDeploymentError::InvalidNetwork,
            ),
            (
                "peer_addr",
                serde_json::json!("192.168.77.255"),
                PrivateDeploymentError::InvalidNetwork,
            ),
            (
                "peer_addr",
                serde_json::json!("169.254.9.1"),
                PrivateDeploymentError::InvalidNetwork,
            ),
            (
                "peer_addr",
                serde_json::json!("100.64.1.2"),
                PrivateDeploymentError::InvalidNetwork,
            ),
            (
                "peer_addr",
                serde_json::json!("192.168.077.11"),
                PrivateDeploymentError::InvalidNetwork,
            ),
            (
                "seconds",
                serde_json::json!(1.5),
                PrivateDeploymentError::InvalidManifest,
            ),
            (
                "seconds",
                serde_json::json!(-1),
                PrivateDeploymentError::InvalidManifest,
            ),
            (
                "max_requests",
                serde_json::json!("8"),
                PrivateDeploymentError::InvalidManifest,
            ),
            (
                "max_requests",
                serde_json::json!(0),
                PrivateDeploymentError::InvalidLimits,
            ),
            (
                "seconds",
                serde_json::json!(u64::MAX),
                PrivateDeploymentError::InvalidLimits,
            ),
        ] {
            let mut payload = object.clone();
            payload[field] = replacement;
            assert_eq!(
                PrivateDeploymentPlan::parse(&serde_json::to_vec(&payload).unwrap())
                    .err()
                    .unwrap(),
                expected
            );
        }
    }
    #[test]
    fn real_synthetic_pkcs8_and_certificate_chain_bytes_are_not_public_certs() {
        const TEST_KEY: &[u8] = include_bytes!("../tests/fixtures/tls/fixture-server-key.der");
        let n = network("192.168.77.10:8443", "192.168.77.11");
        let limits = OperatorRunLimits::new(30, 2).unwrap();
        for (ca, leaf) in [(TEST_KEY, LEAF), (CA, TEST_KEY), (CA, CA), (LEAF, CA)] {
            assert!(matches!(
                PrivateDeploymentPlan::prepare(n, "project-1", limits, ca, leaf),
                Err(PrivateDeploymentError::CertificateRejected)
            ));
        }
        let base = plan(
            "192.168.77.10:8443",
            "192.168.77.11",
            "project-1",
            60,
            8,
            LEAF,
        );
        let key_hex = encode_hex(TEST_KEY).unwrap();
        for field in ["ca_der_hex", "leaf_der_hex"] {
            let mut value: serde_json::Value =
                serde_json::from_slice(&base.encode().unwrap()).unwrap();
            value[field] = serde_json::json!(key_hex);
            let err = PrivateDeploymentPlan::parse(&serde_json::to_vec(&value).unwrap())
                .err()
                .unwrap();
            assert_eq!(err, PrivateDeploymentError::CertificateRejected);
            assert!(!format!("{err:?} {err}").contains(&key_hex));
        }
        let mut joined = CA.to_vec();
        joined.extend_from_slice(TEST_KEY);
        assert!(PrivateDeploymentPlan::prepare(n, "project-1", limits, &joined, LEAF).is_err());
        let mut joined = LEAF.to_vec();
        joined.extend_from_slice(TEST_KEY);
        assert!(PrivateDeploymentPlan::prepare(n, "project-1", limits, CA, &joined).is_err());
    }
    #[test]
    fn exact_leaf_validity_and_expired_confirm_fail_closed_without_socket() {
        // Fixture leaf validity: 2026-12-27 14:19:17 UTC through
        // 2046-12-27 14:19:17 UTC. Supplied CA expires one second earlier.
        let n = network("192.168.77.10:8443", "192.168.77.11");
        let at = |seconds| UnixTime::since_unix_epoch(std::time::Duration::from_secs(seconds));
        assert_eq!(
            validate_public_tls_at(n, CA, LEAF, at(1798381156)),
            Err(PrivateDeploymentError::CertificateRejected)
        );
        assert!(validate_public_tls_at(n, CA, LEAF, at(1893456000)).is_ok());
        assert_eq!(
            validate_public_tls_at(n, CA, LEAF, at(2429533158)),
            Err(PrivateDeploymentError::CertificateRejected)
        );
        // Standard WebPKI root trust-anchor semantics: CA expiry itself is
        // not a leaf/path validity check. The supplied CA is directly trusted.
        assert!(validate_public_tls_at(n, CA, LEAF, at(2429533157)).is_ok());
        let p = plan(
            "192.168.77.10:8443",
            "192.168.77.11",
            "project-1",
            60,
            8,
            LEAF,
        );
        let digest = p.digest().to_owned();
        assert!(matches!(
            p.confirm_at(&digest, at(2429533158)),
            Err(PrivateDeploymentError::CertificateRejected)
        ));
    }
    #[test]
    fn exact_ca_and_numeric_san_validated_without_binding() {
        let limits = OperatorRunLimits::new(30, 2).unwrap();
        let n = || network("192.168.77.10:8443", "192.168.77.11");
        assert!(
            PrivateDeploymentPlan::prepare(n(), "fixture-project", limits, WRONG_CA, LEAF).is_err()
        );
        assert!(
            PrivateDeploymentPlan::prepare(
                network("192.168.77.12:8443", "192.168.77.11"),
                "fixture-project",
                limits,
                CA,
                LEAF
            )
            .is_err()
        );
        assert!(
            PrivateDeploymentPlan::prepare(n(), "fixture-project", limits, CA, b"invalid").is_err()
        );
        assert!(PrivateDeploymentPlan::prepare(n(), "fixture-project", limits, CA, LEAF).is_ok());
        let mut trailing = LEAF.to_vec();
        trailing.extend_from_slice(b"synthetic-trailing");
        assert!(
            PrivateDeploymentPlan::prepare(n(), "fixture-project", limits, CA, &trailing).is_err()
        );
        let mut trailing = CA.to_vec();
        trailing.extend_from_slice(b"synthetic-trailing");
        assert!(
            PrivateDeploymentPlan::prepare(n(), "fixture-project", limits, &trailing, LEAF)
                .is_err()
        );
    }
}
