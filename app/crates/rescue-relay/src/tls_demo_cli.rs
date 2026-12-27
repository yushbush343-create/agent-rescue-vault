//! Explicit local synthetic DER material only; no runtime fixture embedding,
//! automatic credential discovery or provider calls.
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use std::{
    fs,
    io::Read,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};
const MAX_DER_BYTES: u64 = 16 * 1024;
fn read_der(path: &Path) -> Result<Vec<u8>, &'static str> {
    let metadata = fs::symlink_metadata(path).map_err(|_| "TLS mock DER fixture unavailable")?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_DER_BYTES {
        return Err("TLS mock DER fixture invalid");
    }
    let file = fs::File::open(path).map_err(|_| "TLS mock DER fixture unavailable")?;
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
pub fn run(ca: &Path, cert: &Path, key: &Path) -> Result<(), &'static str> {
    let ca = read_der(ca)?;
    let cert = CertificateDer::from(read_der(cert)?);
    let key = PrivatePkcs8KeyDer::from(read_der(key)?).into();
    let root = tempfile::tempdir().map_err(|_| "TLS mock temporary fixture unavailable")?;
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700))
        .map_err(|_| "TLS mock private fixture unavailable")?;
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
