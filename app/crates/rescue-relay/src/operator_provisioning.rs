//! Explicit operator-exported nonsecret enrollment metadata only. No pairing
//! code, bearer, private key, endpoint fingerprint, or authority in the file.
use crate::OperatorRunReview;
use rescue_core::{
    relay_enrollment_journal::RelayEnrollmentJournal,
    relay_https_client::MAX_ENROLLMENT_METADATA_BYTES,
};
use std::{
    fmt, fs,
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProvisioningExportError {
    ReviewMismatch,
    InvalidMetadata,
    UnsafeDestination,
    ExportFailed,
    CreatedDurabilityUnknown,
}
impl fmt::Display for ProvisioningExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ReviewMismatch => "operator provisioning review mismatch",
            Self::InvalidMetadata => "invalid bounded operator invitation metadata",
            Self::UnsafeDestination => "unsafe or existing private invitation destination",
            Self::ExportFailed => "invitation export failed",
            Self::CreatedDurabilityUnknown => {
                "invitation may have been created; durability unverified"
            }
        })
    }
}
impl std::error::Error for ProvisioningExportError {}
type Result<T> = std::result::Result<T, ProvisioningExportError>;

/// A prepared nonsecret artifact tied to a still-live reviewed local operator.
/// Fingerprint and project are presented separately for independent trust.
/// No code is issued by this review or export, and metadata is not authority.
pub struct OperatorProvisioningReview<'a> {
    reviewed: &'a OperatorRunReview,
    bytes: Vec<u8>,
}
impl<'a> OperatorProvisioningReview<'a> {
    pub fn prepare(reviewed: &'a OperatorRunReview) -> Result<Self> {
        let bytes = reviewed
            .invitation_metadata()
            .and_then(|metadata| {
                metadata
                    .encode()
                    .map_err(|_| crate::RelayTransportError::InvalidResponse)
            })
            .map_err(|_| ProvisioningExportError::InvalidMetadata)?;
        if bytes.is_empty() || bytes.len() > MAX_ENROLLMENT_METADATA_BYTES {
            return Err(ProvisioningExportError::InvalidMetadata);
        }
        Ok(Self { reviewed, bytes })
    }
    pub fn endpoint_digest(&self) -> &str {
        self.reviewed.endpoint_digest()
    }
    pub fn project_id(&self) -> &str {
        self.reviewed.project_id()
    }
    pub fn metadata_bytes(&self) -> usize {
        self.bytes.len()
    }
    /// Exact independent operator review of the current backend identity and
    /// project; this is not a pairing/session approval or a network action.
    pub fn confirm(
        self,
        approved_digest: &str,
        approved_project: &str,
    ) -> Result<ApprovedOperatorProvisioning<'a>> {
        if self.endpoint_digest() != approved_digest || self.project_id() != approved_project {
            return Err(ProvisioningExportError::ReviewMismatch);
        }
        Ok(ApprovedOperatorProvisioning(self))
    }
}
pub struct ApprovedOperatorProvisioning<'a>(OperatorProvisioningReview<'a>);

fn root_identity(root: &Path) -> Result<fs::Metadata> {
    // Existing journal open validates effective-owner private 0700 root
    // without creating enrollment state, locks or files.
    RelayEnrollmentJournal::open(root).map_err(|_| ProvisioningExportError::UnsafeDestination)?;
    fs::symlink_metadata(root).map_err(|_| ProvisioningExportError::UnsafeDestination)
}
fn same_root(expected: &fs::Metadata, current: &fs::Metadata) -> bool {
    current.is_dir()
        && expected.dev() == current.dev()
        && expected.ino() == current.ino()
        && expected.uid() == current.uid()
        && current.mode() & 0o7777 == 0o700
}
fn check_root(root: &Path, expected: &fs::Metadata) -> Result<()> {
    if !same_root(expected, &root_identity(root)?) {
        return Err(ProvisioningExportError::UnsafeDestination);
    }
    Ok(())
}
impl ApprovedOperatorProvisioning<'_> {
    /// Caller deliberately selects a sink for only the bounded nonsecret
    /// metadata. The fingerprint/project review must remain separate.
    /// The caller owns sink lifetime, access policy and any partial writes.
    pub fn write_to_sink(
        self,
        sink: impl FnOnce(&[u8]) -> std::result::Result<(), ()>,
    ) -> Result<()> {
        sink(&self.0.bytes).map_err(|_| ProvisioningExportError::ExportFailed)
    }
    /// Create exactly one direct child of an effective-owner0700 directory.
    /// Build and sync 0600 data privately, atomically persist without replacing
    /// any existing path, and sync the directory. No ambient path/discovery.
    /// Same-owner concurrent replacement of ancestors is outside the local
    /// trusted-root boundary; recheck root identity and no-follow descriptors.
    pub fn write_new_file(self, private_root: &Path, path: &Path) -> Result<()> {
        if !private_root.is_absolute()
            || !path.is_absolute()
            || path.parent() != Some(private_root)
            || !path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                !n.starts_with('.')
                    && n.len() <= 128
                    && n.ends_with(".json")
                    && !n.chars().any(char::is_control)
            })
            || path.components().any(|c| matches!(c, Component::ParentDir))
        {
            return Err(ProvisioningExportError::UnsafeDestination);
        }
        let root = root_identity(private_root)?;
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err(ProvisioningExportError::UnsafeDestination),
        }
        let directory = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(private_root)
            .map_err(|_| ProvisioningExportError::UnsafeDestination)?;
        if !same_root(
            &root,
            &directory
                .metadata()
                .map_err(|_| ProvisioningExportError::UnsafeDestination)?,
        ) {
            return Err(ProvisioningExportError::UnsafeDestination);
        }
        check_root(private_root, &root)?;
        let mut temp = tempfile::NamedTempFile::new_in(private_root)
            .map_err(|_| ProvisioningExportError::ExportFailed)?;
        let meta = temp
            .as_file()
            .metadata()
            .map_err(|_| ProvisioningExportError::ExportFailed)?;
        if !meta.is_file()
            || meta.uid() != root.uid()
            || meta.mode() & 0o7777 != 0o600
            || meta.nlink() != 1
        {
            return Err(ProvisioningExportError::UnsafeDestination);
        }
        temp.write_all(&self.0.bytes)
            .map_err(|_| ProvisioningExportError::ExportFailed)?;
        temp.as_file()
            .sync_all()
            .map_err(|_| ProvisioningExportError::ExportFailed)?;
        check_root(private_root, &root)?;
        let persisted = temp.persist_noclobber(path).map_err(|e| {
            if e.error.kind() == std::io::ErrorKind::AlreadyExists {
                ProvisioningExportError::UnsafeDestination
            } else {
                ProvisioningExportError::ExportFailed
            }
        })?;
        let current = fs::symlink_metadata(path)
            .map_err(|_| ProvisioningExportError::CreatedDurabilityUnknown)?;
        let descriptor = persisted
            .metadata()
            .map_err(|_| ProvisioningExportError::CreatedDurabilityUnknown)?;
        if !current.is_file()
            || current.dev() != descriptor.dev()
            || current.ino() != descriptor.ino()
            || current.uid() != root.uid()
            || current.mode() & 0o7777 != 0o600
            || current.nlink() != 1
            || current.len() != self.0.bytes.len() as u64
            || check_root(private_root, &root).is_err()
        {
            return Err(ProvisioningExportError::CreatedDurabilityUnknown);
        }
        directory
            .sync_all()
            .map_err(|_| ProvisioningExportError::CreatedDurabilityUnknown)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OperatorProvisioningSummary {
    pub exported_metadata_bytes: usize,
    pub pairing_responses: usize,
    pub catalog_responses: usize,
    pub revocation_audited: bool,
}

/// Actual local TLS fixture: one private metadata export, a fresh parse and
/// independent fingerprint/project review, separate volatile code transfer,
/// mock catalog and scoped session revocation. The selected file remains
/// caller-owned; the test CLI creates and removes its own temporary root.
pub fn exercise_operator_provisioning_fixture(
    root: &Path,
    destination: &Path,
    ca: &[u8],
    cert: rustls::pki_types::CertificateDer<'static>,
    key: rustls::pki_types::PrivateKeyDer<'static>,
) -> std::result::Result<OperatorProvisioningSummary, &'static str> {
    use crate::{OperatorRunLimits, OperatorRunStop};
    use rescue_core::{
        relay_https_client::RelayEnrollmentMetadata, relay_pairing_protocol::PairingCode,
        relay_protocol::RelayCatalogStatus,
    };
    use std::{io::Read, sync::mpsc, thread, time::Duration};
    const FAILED: &str = "Local TLS provisioning fixture failed";
    const PROJECT: &str = "fixture-project";
    let limits = OperatorRunLimits::new(8, 2).map_err(|_| FAILED)?;
    let review = OperatorRunReview::prepare_material(root, ca, cert, key, PROJECT, limits)
        .map_err(|_| FAILED)?;
    let expected = review.endpoint_digest().to_owned(); // separate local trust channel in fixture
    let export = OperatorProvisioningReview::prepare(&review).map_err(|_| FAILED)?;
    let count = export.metadata_bytes();
    export
        .confirm(&expected, PROJECT)
        .map_err(|_| FAILED)?
        .write_new_file(root, destination)
        .map_err(|_| FAILED)?;
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(destination)
        .map_err(|_| FAILED)?;
    let info = file.metadata().map_err(|_| FAILED)?;
    if !info.is_file()
        || info.len() != count as u64
        || info.mode() & 0o7777 != 0o600
        || info.nlink() != 1
    {
        return Err(FAILED);
    }
    let mut bytes = Vec::new();
    file.take(MAX_ENROLLMENT_METADATA_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| FAILED)?;
    if bytes.len() != count {
        return Err(FAILED);
    }
    let imported = RelayEnrollmentMetadata::parse(&bytes)
        .map_err(|_| FAILED)?
        .into_config()
        .map_err(|_| FAILED)?
        .review(&expected, PROJECT)
        .map_err(|_| FAILED)?;
    drop(bytes);
    let authorized = review
        .confirm(&expected, PROJECT, limits)
        .map_err(|_| FAILED)?;
    let cancellation = authorized.cancellation();
    let (tx, rx) = mpsc::sync_channel(1);
    let (observed, summary) = thread::scope(|scope| {
        let peer = scope.spawn(move || authorized.run(|code| tx.send(code).map_err(|_| ())));
        let client = (|| {
            let transfer = rx
                .recv_timeout(Duration::from_secs(2))
                .map_err(|_| FAILED)?;
            let pairing = imported
                .prepare_pairing(
                    "11111111111111111111111111111111",
                    PairingCode::from_transfer(transfer.as_str().to_owned()).map_err(|_| FAILED)?,
                    Duration::from_secs(3),
                )
                .map_err(|_| FAILED)?;
            drop(transfer);
            let pair_digest = pairing.digest().to_owned();
            let session = pairing
                .confirm(&pair_digest)
                .map_err(|_| FAILED)?
                .send()
                .map_err(|_| FAILED)?;
            let catalog = session
                .review_fresh_catalog(Duration::from_secs(3))
                .map_err(|_| FAILED)?;
            let catalog_digest = catalog.digest().to_owned();
            catalog
                .confirm(&catalog_digest)
                .map_err(|_| FAILED)?
                .send()
                .map_err(|_| FAILED)
        })();
        if client.is_err() {
            cancellation.cancel();
        }
        let summary = peer.join().map_err(|_| FAILED)?.map_err(|_| FAILED)?;
        Ok::<_, &'static str>((client?, summary))
    })?;
    if observed.catalog_status() != Some(RelayCatalogStatus::MockOnly)
        || summary.handled != 2
        || summary.paired != 1
        || summary.stop != OperatorRunStop::Budget
        || !summary.cleanup_audited
    {
        return Err(FAILED);
    }
    Ok(OperatorProvisioningSummary {
        exported_metadata_bytes: count,
        pairing_responses: 1,
        catalog_responses: 1,
        revocation_audited: true,
    })
}
// Host operator provisioning; tests pin reviewed metadata and exact private export.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OperatorRunLimits, OperatorRunReview};
    use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
    use std::{
        fs,
        os::unix::fs::{MetadataExt, PermissionsExt},
        path::Path,
    };
    const CA: &[u8] = include_bytes!("../tests/fixtures/tls/fixture-ca.der");
    const CERT: &[u8] = include_bytes!("../tests/fixtures/tls/fixture-server.der");
    const KEY: &[u8] = include_bytes!("../tests/fixtures/tls/fixture-server-key.der");
    fn root() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        dir
    }
    fn review(root: &Path) -> OperatorRunReview {
        OperatorRunReview::prepare_material(
            root,
            CA,
            CertificateDer::from(CERT.to_vec()),
            PrivatePkcs8KeyDer::from(KEY.to_vec()).into(),
            "fixture-project",
            OperatorRunLimits::new(10, 2).unwrap(),
        )
        .unwrap()
    }
    #[test]
    fn exact_review_private_no_clobber_and_separate_trust() {
        let r = root();
        let reviewed = review(r.path());
        let export = || OperatorProvisioningReview::prepare(&reviewed).unwrap();
        assert!(
            export()
                .confirm(&"a".repeat(64), "fixture-project")
                .is_err()
        );
        assert!(
            export()
                .confirm(reviewed.endpoint_digest(), "wrong")
                .is_err()
        );
        assert_eq!(fs::read_dir(r.path()).unwrap().count(), 0);
        let path = r.path().join("invitation.json");
        export()
            .confirm(reviewed.endpoint_digest(), "fixture-project")
            .unwrap()
            .write_new_file(r.path(), &path)
            .unwrap();
        let m = fs::symlink_metadata(&path).unwrap();
        assert!(m.is_file());
        assert_eq!(m.mode() & 0o7777, 0o600);
        assert_eq!(m.nlink(), 1);
        let bytes = fs::read(&path).unwrap();
        assert!(
            !bytes
                .windows(reviewed.endpoint_digest().len())
                .any(|v| v == reviewed.endpoint_digest().as_bytes())
        );
        let text = std::str::from_utf8(&bytes).unwrap();
        for forbidden in [
            "pairing_code",
            "bearer",
            "private_key",
            "expected_fingerprint",
            "endpoint_digest",
        ] {
            assert!(!text.contains(forbidden));
        }
        let parsed =
            rescue_core::relay_https_client::RelayEnrollmentMetadata::parse(&bytes).unwrap();
        assert!(
            parsed
                .into_config()
                .unwrap()
                .review(reviewed.endpoint_digest(), "fixture-project")
                .is_ok()
        );
        assert!(
            export()
                .confirm(reviewed.endpoint_digest(), "fixture-project")
                .unwrap()
                .write_new_file(r.path(), &path)
                .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert!(
            rescue_core::relay_enrollment_journal::RelayEnrollmentJournal::open(r.path())
                .unwrap()
                .list()
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn unsafe_destinations_and_sink_are_explicit() {
        let r = root();
        let other = root();
        let reviewed = review(r.path());
        let approved = || {
            OperatorProvisioningReview::prepare(&reviewed)
                .unwrap()
                .confirm(reviewed.endpoint_digest(), "fixture-project")
                .unwrap()
        };
        let outside = other.path().join("outside.json");
        assert!(approved().write_new_file(r.path(), &outside).is_err());
        assert!(!outside.exists());
        let existing = other.path().join("existing");
        fs::write(&existing, b"unchanged").unwrap();
        let link = r.path().join("link.json");
        std::os::unix::fs::symlink(&existing, &link).unwrap();
        assert!(approved().write_new_file(r.path(), &link).is_err());
        assert_eq!(fs::read(&existing).unwrap(), b"unchanged");
        let unsafe_root = root();
        fs::set_permissions(unsafe_root.path(), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            approved()
                .write_new_file(
                    unsafe_root.path(),
                    &unsafe_root.path().join("invitation.json")
                )
                .is_err()
        );
        let mut sink = Vec::new();
        approved()
            .write_to_sink(|bytes| {
                sink.extend_from_slice(bytes);
                Ok(())
            })
            .unwrap();
        assert_eq!(
            sink,
            reviewed.invitation_metadata().unwrap().encode().unwrap()
        );
        assert!(approved().write_to_sink(|_| Err(())).is_err());
    }
    #[test]
    fn racing_exports_create_exactly_one_private_artifact() {
        let r = root();
        let reviewed = review(r.path());
        let target = r.path().join("invite.json");
        let successes = std::thread::scope(|scope| {
            let start = std::sync::Barrier::new(8);
            // Keep the barrier outside scoped thread captures via a shared Arc.
            let start = std::sync::Arc::new(start);
            let workers = (0..8)
                .map(|_| {
                    let start = start.clone();
                    let approved = OperatorProvisioningReview::prepare(&reviewed)
                        .unwrap()
                        .confirm(reviewed.endpoint_digest(), "fixture-project")
                        .unwrap();
                    let root = r.path();
                    let target = &target;
                    scope.spawn(move || {
                        start.wait();
                        approved.write_new_file(root, target).is_ok()
                    })
                })
                .collect::<Vec<_>>();
            workers
                .into_iter()
                .map(|job| job.join().unwrap())
                .filter(|ok| *ok)
                .count()
        });
        assert_eq!(successes, 1);
        assert_eq!(
            fs::read(&target).unwrap(),
            reviewed.invitation_metadata().unwrap().encode().unwrap()
        );
        assert_eq!(fs::read_dir(r.path()).unwrap().count(), 1);
    }

    #[test]
    fn exported_metadata_reimport_and_actual_tls_pair_catalog_revoke() {
        let r = root();
        let dest = r.path().join("invitation.json");
        let summary = exercise_operator_provisioning_fixture(
            r.path(),
            &dest,
            CA,
            CertificateDer::from(CERT.to_vec()),
            PrivatePkcs8KeyDer::from(KEY.to_vec()).into(),
        )
        .unwrap();
        assert_eq!(summary.pairing_responses, 1);
        assert_eq!(summary.catalog_responses, 1);
        assert!(summary.revocation_audited);
        let raw = fs::read(&dest).unwrap();
        assert_eq!(raw.len(), summary.exported_metadata_bytes);
        let rows = rescue_core::relay_enrollment_journal::RelayEnrollmentJournal::open(r.path())
            .unwrap()
            .list()
            .unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows.last().unwrap().action(),
            rescue_core::relay_enrollment_journal::EnrollmentAction::Revoke
        );
        assert!(rescue_core::relay_https_client::RelayEnrollmentMetadata::parse(&raw).is_ok());
    }
}
