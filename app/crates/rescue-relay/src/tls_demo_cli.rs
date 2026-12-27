//! Explicit local synthetic DER material only; no runtime fixture embedding,
//! automatic credential discovery or provider calls.
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use std::{
    fs,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};
const MAX_DER_BYTES: u64 = 16 * 1024;
// Only the intentionally public synthetic fixture bytes are accepted by the
// CLI. The SHA-256 fingerprints do not embed the test private key itself.
// General explicit local TLS configuration stays in the library API.
const CA_SHA256: [u8; 32] = [
    0x42, 0x30, 0x44, 0xd8, 0x1f, 0x02, 0xf5, 0xb8, 0x7b, 0xeb, 0x24, 0x6d, 0xa6, 0x17, 0x7d, 0x8d,
    0x73, 0xea, 0x1f, 0xee, 0x9c, 0x94, 0x9e, 0xe8, 0x0d, 0x3a, 0xf1, 0x8d, 0xa3, 0x25, 0x51, 0x04,
];
const CERT_SHA256: [u8; 32] = [
    0x09, 0x23, 0x91, 0x30, 0xd2, 0x8d, 0x42, 0xc7, 0x16, 0x2d, 0xfb, 0xd1, 0x67, 0xb4, 0x57, 0xa3,
    0xe7, 0x27, 0xbc, 0x0b, 0xaa, 0x26, 0x38, 0xed, 0xd5, 0x88, 0x04, 0x89, 0x79, 0x82, 0x7f, 0x7d,
];
const KEY_SHA256: [u8; 32] = [
    0x4f, 0x10, 0xed, 0x0b, 0x78, 0xbf, 0xf1, 0x9e, 0x2b, 0xe4, 0xab, 0x7d, 0xf9, 0x3b, 0x4a, 0xfa,
    0xa7, 0x3a, 0x35, 0x5b, 0xdc, 0xfb, 0xe4, 0x34, 0x0b, 0x0e, 0x6c, 0xa2, 0x1b, 0xe7, 0x58, 0xd9,
];
fn require_fixture(bytes: &[u8], expected: &[u8; 32]) -> Result<(), &'static str> {
    let suite = rustls::crypto::aws_lc_rs::cipher_suite::TLS13_AES_128_GCM_SHA256
        .tls13()
        .ok_or("TLS mock fixture validation unavailable")?;
    if suite.common.hash_provider.hash(bytes).as_ref() != expected {
        return Err("TLS mock CLI requires exact synthetic DER fixtures");
    }
    Ok(())
}
fn read_der(path: &Path) -> Result<Vec<u8>, &'static str> {
    let metadata = fs::symlink_metadata(path).map_err(|_| "TLS mock DER fixture unavailable")?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_DER_BYTES {
        return Err("TLS mock DER fixture invalid");
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| "TLS mock DER fixture unavailable")?;
    let opened = file
        .metadata()
        .map_err(|_| "TLS mock DER fixture unavailable")?;
    if !opened.is_file()
        || opened.dev() != metadata.dev()
        || opened.ino() != metadata.ino()
        || opened.len() != metadata.len()
    {
        return Err("TLS mock DER fixture changed");
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_DER_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "TLS mock DER fixture read failed")?;
    if bytes.len() as u64 != metadata.len() || bytes.len() as u64 > MAX_DER_BYTES {
        return Err("TLS mock DER fixture changed");
    }
    Ok(bytes)
}
pub enum DemoKind {
    Mock,
    Pairing,
    Provisioning,
}
pub fn run(ca: &Path, cert: &Path, key: &Path, kind: DemoKind) -> Result<(), &'static str> {
    let ca = read_der(ca)?;
    require_fixture(&ca, &CA_SHA256)?;
    let cert = read_der(cert)?;
    require_fixture(&cert, &CERT_SHA256)?;
    let cert = CertificateDer::from(cert);
    let key_bytes = zeroize::Zeroizing::new(read_der(key)?);
    require_fixture(&key_bytes, &KEY_SHA256)?;
    let key = PrivatePkcs8KeyDer::from(key_bytes.to_vec()).into();
    drop(key_bytes);
    let root = tempfile::tempdir().map_err(|_| "TLS mock temporary fixture unavailable")?;
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700))
        .map_err(|_| "TLS mock private fixture unavailable")?;
    if matches!(kind, DemoKind::Provisioning) {
        let destination = root.path().join("invitation.json");
        let result = rescue_relay::exercise_operator_provisioning_fixture(
            root.path(),
            &destination,
            &ca,
            cert,
            key,
        );
        root.close()
            .map_err(|_| "TLS mock fixture cleanup failed")?;
        let summary = result?;
        println!("Reviewed HTTPS numeric-loopback synthetic provisioning demo");
        println!(
            "Exported metadata bytes: {}",
            summary.exported_metadata_bytes
        );
        println!("Pairing responses: {}", summary.pairing_responses);
        println!("Mock catalog responses: {}", summary.catalog_responses);
        println!("Native review denials: {}", summary.local_review_denials);
        println!(
            "Spent code replay denied: {}",
            summary.spent_code_replay_denied
        );
        println!("Local revocation audited: {}", summary.revocation_audited);
        println!("Temporary fixture removed");
        println!("No live provider request, actual usage, or production connection.");
        return Ok(());
    }
    if matches!(kind, DemoKind::Pairing) {
        let result = rescue_relay::exercise_operator_tls_fixture(root.path(), &ca, cert, key);
        root.close()
            .map_err(|_| "TLS mock fixture cleanup failed")?;
        let summary = result?;
        println!("Reviewed HTTPS numeric-loopback synthetic pairing demo");
        println!("Pairing responses: {}", summary.pairing_responses);
        println!("Mock catalog responses: {}", summary.catalog_responses);
        println!("Rejected requests: {}", summary.denied_requests);
        println!(
            "Observed local enrollment actions: {}",
            summary.observed_enrollment_actions
        );
        println!("Temporary fixture removed");
        println!("No live provider request, actual usage, or production connection.");
        return Ok(());
    }
    let result = rescue_relay::exercise_tls_mock_fixture(root.path(), &ca, cert, key);
    root.close()
        .map_err(|_| "TLS mock fixture cleanup failed")?;
    let summary = result?;
    println!("Reviewed HTTPS numeric-loopback mock-only demo");
    println!("Catalog responses: {}", summary.catalog_responses);
    println!("Exact text previews: {}", summary.previews);
    println!("Mock text completions: {}", summary.mock_completions);
    println!("Rejected requests: {}", summary.rejected_requests);
    println!(
        "Durable mock attempts verified: {}",
        summary.durable_mock_attempts
    );
    println!("Temporary fixture removed");
    println!("No live provider request, actual usage, or production connection.");
    Ok(())
}
