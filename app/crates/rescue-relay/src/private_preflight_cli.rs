//! Offline private catalog-mock deployment review and public metadata export only.
//! This command never constructs a listener, reads a private key, creates a
//! session, transfers a code, or contacts a provider. Input is treated as
//! untrusted public metadata; diagnostics do not echo paths or file contents.
use rescue_relay::{
    MAX_PRIVATE_DEPLOYMENT_MANIFEST_BYTES, PrivateDeploymentPlan, ProvisioningExportError,
    write_private_invitation,
};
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

// Preserve the writer's exact distinction between not-created and a possibly
// created artifact whose directory durability could not be verified.
fn export_error(error: ProvisioningExportError) -> &'static str {
    match error {
        ProvisioningExportError::ReviewMismatch => "operator provisioning review mismatch",
        ProvisioningExportError::InvalidMetadata => "invalid bounded operator invitation metadata",
        ProvisioningExportError::UnsafeDestination => {
            "unsafe or existing private invitation destination"
        }
        ProvisioningExportError::ExportFailed => "invitation export failed",
        ProvisioningExportError::CreatedDurabilityUnknown => {
            "invitation may have been created; durability unverified"
        }
    }
}

pub(super) fn export(
    path: &Path,
    approval: &str,
    private_root: &Path,
    destination: &Path,
    output: &mut impl Write,
) -> Result<(), &'static str> {
    // Re-read the bounded plan and require the prior exact scope review.
    // Endpoint identity is separate and never substitutes for deployment approval.
    let bytes = read_plan(path)?;
    let plan = PrivateDeploymentPlan::parse(&bytes).map_err(|_| MANIFEST_INVALID)?;
    let approved = plan
        .confirm(approval)
        .map_err(|_| "Private deployment scope review mismatch")?;
    let endpoint_digest = approved.plan().endpoint_digest().to_owned();
    write_private_invitation(approved, private_root, destination).map_err(export_error)?;
    // Writer has returned durable success. If stdout fails, avoid suggesting
    // that the destination was not created or is safe to overwrite/retry.
    write!(
        output,
        "Public enrollment metadata exported (no overwrite).\n\
         Endpoint identity digest: {}\n\
         Verify the fingerprint independently on the receiving client.\n\
         No listener started; no pairing code, session or provider request.\n",
        endpoint_digest,
    )
    .and_then(|_| output.flush())
    .map_err(|_| "Public enrollment metadata created; confirmation output unavailable")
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

    fn private_output_root() -> tempfile::TempDir {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        dir
    }

    #[test]
    fn exact_approved_export_is_importable_public_metadata_and_never_overwrites() {
        use rescue_core::relay_https_client::RelayEnrollmentMetadata;
        use std::os::unix::fs::PermissionsExt;
        let dir = private_output_root();
        let root = dir.path().canonicalize().unwrap();
        let path = root.join("review-plan.json");
        let destination = root.join("not-echoed-invitation.json");
        let manifest = fixture_manifest();
        let plan = PrivateDeploymentPlan::parse(manifest.as_bytes()).unwrap();
        fs::write(&path, &manifest).unwrap();
        let mut output = Vec::new();
        export(&path, plan.digest(), &root, &destination, &mut output).unwrap();
        let stdout = String::from_utf8(output).unwrap();
        assert!(stdout.contains("Public enrollment metadata exported"));
        assert!(stdout.contains(&format!(
            "Endpoint identity digest: {}",
            plan.endpoint_digest()
        )));
        assert!(!stdout.contains("not-echoed-invitation"));
        assert!(!stdout.contains("review-plan"));
        assert!(!stdout.contains("ca_der_hex"));
        assert!(!stdout.contains(plan.digest()));
        let artifact = fs::read(&destination).unwrap();
        let wire: serde_json::Value = serde_json::from_slice(&artifact).unwrap();
        let object = wire.as_object().unwrap();
        assert_eq!(object.len(), 5);
        for field in [
            "version",
            "address",
            "server_name",
            "ca_der_hex",
            "project_id",
        ] {
            assert!(object.contains_key(field));
        }
        assert_eq!(wire["address"], "192.168.77.10:8443");
        assert_eq!(wire["project_id"], "fixture-project");
        assert_eq!(wire["ca_der_hex"], hex(plan.ca_der()));
        let typed = RelayEnrollmentMetadata::parse(&artifact)
            .unwrap()
            .into_config()
            .unwrap();
        assert!(
            typed
                .review(plan.endpoint_digest(), plan.project_id())
                .is_ok()
        );
        assert_eq!(
            fs::metadata(&destination).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), manifest);
        let mut repeat_output = Vec::new();
        assert!(
            export(
                &path,
                plan.digest(),
                &root,
                &destination,
                &mut repeat_output
            )
            .is_err()
        );
        assert!(repeat_output.is_empty());
        assert_eq!(fs::read(&destination).unwrap(), artifact);
    }

    #[test]
    fn export_rejects_wrong_or_endpoint_digest_and_unsafe_destinations_without_output() {
        let dir = private_output_root();
        let root = dir.path().canonicalize().unwrap();
        let path = root.join("review.json");
        let destination = root.join("invitation.json");
        let manifest = fixture_manifest();
        let plan = PrivateDeploymentPlan::parse(manifest.as_bytes()).unwrap();
        fs::write(&path, &manifest).unwrap();
        let mut output = Vec::new();
        for approval in [&"0".repeat(64), plan.endpoint_digest()] {
            assert!(export(&path, approval, &root, &destination, &mut output).is_err());
            assert!(!destination.exists());
        }
        // Changing even a scope-only field after review must not be
        // approved by the old deployment digest (endpoint unchanged).
        fs::write(
            &path,
            manifest.replace("\"max_requests\":8", "\"max_requests\":9"),
        )
        .unwrap();
        assert!(export(&path, plan.digest(), &root, &destination, &mut output).is_err());
        assert!(!destination.exists());
        fs::write(&path, &manifest).unwrap();
        let nested = root.join("sub");
        fs::create_dir(&nested).unwrap();
        let nested_destination = nested.join("invitation.json");
        assert!(
            export(
                &path,
                plan.digest(),
                &root,
                &nested_destination,
                &mut output
            )
            .is_err()
        );
        assert!(!nested_destination.exists());
        let foreign = private_output_root();
        use std::os::unix::fs::PermissionsExt;
        let foreign_root = foreign.path().canonicalize().unwrap();
        fs::set_permissions(&foreign_root, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            export(
                &path,
                plan.digest(),
                &foreign_root,
                &foreign_root.join("unprivate.json"),
                &mut output
            )
            .is_err()
        );
        assert!(!foreign_root.join("unprivate.json").exists());
        fs::set_permissions(&foreign_root, fs::Permissions::from_mode(0o700)).unwrap();
        let other_destination = foreign
            .path()
            .canonicalize()
            .unwrap()
            .join("invitation.json");
        assert!(export(&path, plan.digest(), &root, &other_destination, &mut output).is_err());
        assert!(!other_destination.exists());
        let real = root.join("untouched.txt");
        fs::write(&real, b"unchanged").unwrap();
        symlink(&real, &destination).unwrap();
        assert!(export(&path, plan.digest(), &root, &destination, &mut output).is_err());
        assert_eq!(fs::read(&real).unwrap(), b"unchanged");
        assert!(
            fs::symlink_metadata(&destination)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        let linked_root = foreign.path().join("linked-root");
        symlink(&root, &linked_root).unwrap();
        assert!(
            export(
                &path,
                plan.digest(),
                &linked_root,
                &linked_root.join("new.json"),
                &mut output
            )
            .is_err()
        );
        assert!(!root.join("new.json").exists());
        assert!(output.is_empty());
    }

    #[test]
    fn output_failure_after_created_file_does_not_report_export_failure() {
        struct BrokenOutput;
        impl Write for BrokenOutput {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("untrusted output error"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let dir = private_output_root();
        let root = dir.path().canonicalize().unwrap();
        let path = root.join("review.json");
        let destination = root.join("invitation.json");
        let manifest = fixture_manifest();
        let plan = PrivateDeploymentPlan::parse(manifest.as_bytes()).unwrap();
        fs::write(&path, &manifest).unwrap();
        assert_eq!(
            export(&path, plan.digest(), &root, &destination, &mut BrokenOutput),
            Err("Public enrollment metadata created; confirmation output unavailable")
        );
        assert!(destination.is_file());
        struct FlushFails;
        impl Write for FlushFails {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::Error::other("output flush failure"))
            }
        }
        let second = root.join("second.json");
        assert_eq!(
            export(&path, plan.digest(), &root, &second, &mut FlushFails),
            Err("Public enrollment metadata created; confirmation output unavailable")
        );
        assert!(second.is_file());
        assert_eq!(
            export_error(rescue_relay::ProvisioningExportError::CreatedDurabilityUnknown),
            "invitation may have been created; durability unverified"
        );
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
