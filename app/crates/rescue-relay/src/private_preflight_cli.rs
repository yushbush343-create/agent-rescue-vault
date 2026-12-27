//! Offline private catalog-mock deployment review only.
//! This command never constructs a listener, reads a private key, creates a
//! session, transfers a code, or contacts a provider. Input is treated as
//! untrusted public metadata; diagnostics do not echo paths or file contents.
use rescue_relay::{MAX_PRIVATE_DEPLOYMENT_MANIFEST_BYTES, PrivateDeploymentPlan};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
use zeroize::Zeroizing;

const UNAVAILABLE: &str = "Private deployment review file unavailable";
const INVALID: &str = "Private deployment review file invalid";
const CHANGED: &str = "Private deployment review file changed";
const MANIFEST_INVALID: &str = "Private deployment metadata rejected";

fn same_regular_snapshot(before: &fs::Metadata, after: &fs::Metadata) -> bool {
    before.is_file()
        && after.is_file()
        && before.dev() == after.dev()
        && before.ino() == after.ino()
        && before.len() == after.len()
        && before.mtime() == after.mtime()
        && before.mtime_nsec() == after.mtime_nsec()
        && before.ctime() == after.ctime()
        && before.ctime_nsec() == after.ctime_nsec()
}

/// Reject a nonregular final path before open, then open with NOFOLLOW and
/// NONBLOCK so a replacement symlink/FIFO cannot be followed or block this
/// caller. Check the opened descriptor and name again after bounded read.
/// The path is caller-selected; ancestor symlinks are not a sandbox claim,
/// and hostile same-UID mutation cannot be made impossible by these checks.
fn read_plan(path: &Path) -> Result<Zeroizing<Vec<u8>>, &'static str> {
    let cap = MAX_PRIVATE_DEPLOYMENT_MANIFEST_BYTES as u64;
    let before = fs::symlink_metadata(path).map_err(|_| UNAVAILABLE)?;
    if !before.is_file() || before.len() == 0 || before.len() > cap {
        return Err(INVALID);
    }
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| UNAVAILABLE)?;
    let opened = file.metadata().map_err(|_| UNAVAILABLE)?;
    if !same_regular_snapshot(&before, &opened) {
        return Err(CHANGED);
    }
    let mut bytes = Zeroizing::new(Vec::with_capacity((cap + 1) as usize));
    (&mut file)
        .take(cap + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| UNAVAILABLE)?;
    let after = file.metadata().map_err(|_| UNAVAILABLE)?;
    let named = fs::symlink_metadata(path).map_err(|_| UNAVAILABLE)?;
    if bytes.len() as u64 != before.len()
        || bytes.len() as u64 > cap
        || !same_regular_snapshot(&opened, &after)
        || !same_regular_snapshot(&after, &named)
    {
        return Err(CHANGED);
    }
    Ok(bytes)
}

fn render_review(
    plan: &PrivateDeploymentPlan,
    output: &mut impl Write,
) -> Result<(), &'static str> {
    let network = plan.network();
    let limits = plan.limits();
    // Print only validated, bounded typed metadata. No raw JSON, certificate
    // bytes, private path, enrollment code, bearer, or private key.
    write!(
        output,
        "Offline private deployment review (catalog mock only)\n\
         Review digest: {}\n\
         Endpoint identity digest: {}\n\
         Local endpoint: {}\n\
         Exact permitted peer: {}\n\
         Project: {}\n\
         Request limit: {}\n\
         Deadline seconds: {}\n\
         Mode: mock_catalog_only\n\
         No listener started; no network connection, enrollment or provider request.\n",
        plan.digest(),
        plan.endpoint_digest(),
        network.local(),
        network.peer(),
        plan.project_id(),
        limits.requests(),
        limits.seconds(),
    )
    .map_err(|_| "Private deployment review output unavailable")
}

pub(super) fn run(path: &Path, output: &mut impl Write) -> Result<(), &'static str> {
    let bytes = read_plan(path)?;
    let plan = PrivateDeploymentPlan::parse(&bytes).map_err(|_| MANIFEST_INVALID)?;
    render_review(&plan, output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn rejects_missing_empty_oversize_and_nonregular_plan_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("not-echoed-plan.json");
        assert_eq!(read_plan(&path).unwrap_err(), UNAVAILABLE);
        fs::write(&path, []).unwrap();
        assert_eq!(read_plan(&path).unwrap_err(), INVALID);
        fs::write(&path, vec![b'x'; MAX_PRIVATE_DEPLOYMENT_MANIFEST_BYTES + 1]).unwrap();
        assert_eq!(read_plan(&path).unwrap_err(), INVALID);
        fs::write(&path, vec![b'x'; MAX_PRIVATE_DEPLOYMENT_MANIFEST_BYTES]).unwrap();
        assert_eq!(
            read_plan(&path).unwrap().len(),
            MAX_PRIVATE_DEPLOYMENT_MANIFEST_BYTES
        );
        let link = dir.path().join("link.json");
        symlink(&path, &link).unwrap();
        assert_eq!(read_plan(&link).unwrap_err(), INVALID);
        assert_eq!(read_plan(dir.path()).unwrap_err(), INVALID);
        let fifo = dir.path().join("fifo");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(read_plan(&fifo).unwrap_err(), INVALID);
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn fixture_manifest() -> String {
        let ca = hex(include_bytes!(
            "../tests/fixtures/private-deployment/ca.der"
        ));
        let leaf = hex(include_bytes!(
            "../tests/fixtures/private-deployment/leaf.der"
        ));
        format!(
            r#"{{"version":1,"mode":"mock_catalog_only","local_addr":"192.168.77.10:8443","peer_addr":"192.168.77.11","project_id":"fixture-project","seconds":60,"max_requests":8,"ca_der_hex":"{ca}","leaf_der_hex":"{leaf}"}}"#
        )
    }

    #[test]
    fn exact_review_of_private_numeric_endpoint_is_offline_and_metadata_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("not-echoed-plan.json");
        let manifest = fixture_manifest();
        let plan = PrivateDeploymentPlan::parse(manifest.as_bytes()).unwrap();
        fs::write(&path, &manifest).unwrap();
        let mut output = Vec::new();
        run(&path, &mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains(&format!("Review digest: {}", plan.digest())));
        assert!(output.contains(&format!(
            "Endpoint identity digest: {}",
            plan.endpoint_digest()
        )));
        for expected in [
            "Local endpoint: 192.168.77.10:8443",
            "Exact permitted peer: 192.168.77.11",
            "Project: fixture-project",
            "Request limit: 8",
            "Deadline seconds: 60",
            "Mode: mock_catalog_only",
            "No listener started",
        ] {
            assert!(output.contains(expected));
        }
        assert!(!output.contains("not-echoed-plan"));
        assert!(!output.contains("ca_der_hex"));
        assert!(!output.contains("leaf_der_hex"));
        assert!(!output.contains(&hex(plan.ca_der())));
        assert!(!output.contains(&hex(plan.leaf_der())));
        // The manifest is untouched by review, and the reviewed
        // private endpoint is never bound or contacted by this code path.
        assert_eq!(fs::read_to_string(&path).unwrap(), manifest);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn strict_review_denies_unknown_mode_peer_and_credential_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("review.json");
        let valid = fixture_manifest();
        for invalid in [
            valid.replace("mock_catalog_only", "provider_text"),
            valid.replace("192.168.77.11", "0.0.0.0"),
            valid.replace("fixture-project", &"e".repeat(32)),
            valid.replace("fixture-project", &"a".repeat(64)),
            valid.replace("\"version\":1", "\"version\":1,\"token\":\"not-accepted\""),
            valid.replace("\"version\":1", "\"version\":1,\"version\":1"),
        ] {
            fs::write(&path, invalid).unwrap();
            let mut output = Vec::new();
            assert_eq!(run(&path, &mut output), Err(MANIFEST_INVALID));
            assert!(output.is_empty());
        }
    }

    #[test]
    fn invalid_documents_never_emit_partial_or_input_specific_output() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("not-echoed-plan.json");
        for bytes in [
            b"{not json: example-private-input}".as_slice(),
            b"{\"version\":1,\"private_key\":\"unreviewed-sensitive-value\"}".as_slice(),
            &[0xff, 0xfe, 0x01],
            b"[]",
        ] {
            fs::write(&path, bytes).unwrap();
            let mut output = Vec::new();
            assert_eq!(run(&path, &mut output), Err(MANIFEST_INVALID));
            assert!(output.is_empty());
        }
    }
}
