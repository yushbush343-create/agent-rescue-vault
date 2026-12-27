//! Explicit operator-exported nonsecret enrollment metadata only. No pairing
//! code, bearer, private key, endpoint fingerprint, or authority in the file.
use crate::{ApprovedPrivateDeployment, OperatorRunReview};
use rescue_core::{
    relay_enrollment_journal::RelayEnrollmentJournal,
    relay_https_client::{MAX_ENROLLMENT_METADATA_BYTES, RelayEnrollmentMetadata},
};
use std::{
    fmt, fs,
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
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
impl<'a> ApprovedOperatorProvisioning<'a> {
    /// Caller deliberately selects a sink for only the bounded nonsecret
    /// metadata. The fingerprint/project review must remain separate.
    /// The caller owns sink lifetime, access policy and any partial writes.
    pub fn write_to_sink(
        self,
        sink: impl FnOnce(&[u8]) -> std::result::Result<(), ()>,
    ) -> Result<()> {
        sink(&self.0.bytes).map_err(|_| ProvisioningExportError::ExportFailed)
    }
    /// Select and bind an exact private destination without writing. The
    /// one-shot plan retains the reviewed directory descriptor and identity;
    /// a later path substitution cannot authorize the replacement.
    pub fn review_file_destination(
        self,
        private_root: &Path,
        path: &Path,
    ) -> Result<ReviewedInvitationDestination<'a>> {
        let OperatorProvisioningReview { reviewed, bytes } = self.0;
        Ok(ReviewedInvitationDestination {
            destination: OwnedInvitationDestination::review(bytes, private_root, path)?,
            _reviewed: reviewed,
        })
    }

    /// Immediate exact selection and no-clobber export. Use a destination
    /// review when UI separates file selection and execution.
    pub fn write_new_file(self, private_root: &Path, path: &Path) -> Result<()> {
        self.review_file_destination(private_root, path)?.write()
    }
}

/// One selected destination; no bytes written until consuming write.
/// The owner may inspect the selected path, but cannot alter the plan.
pub struct ReviewedInvitationDestination<'a> {
    destination: OwnedInvitationDestination,
    _reviewed: &'a OperatorRunReview,
}
impl ReviewedInvitationDestination<'_> {
    pub fn path(&self) -> &Path {
        &self.destination.path
    }
    pub fn write(self) -> Result<()> {
        self.destination.write()
    }
}

/// Shared owned byte plan: no live relay or pairing capability required.
/// Only reviewed client-schema bytes are admitted at either call site.
struct OwnedInvitationDestination {
    bytes: Vec<u8>,
    private_root: PathBuf,
    path: PathBuf,
    root: fs::Metadata,
    directory: fs::File,
}
impl OwnedInvitationDestination {
    fn review(bytes: Vec<u8>, private_root: &Path, path: &Path) -> Result<Self> {
        if bytes.is_empty() || bytes.len() > MAX_ENROLLMENT_METADATA_BYTES {
            return Err(ProvisioningExportError::InvalidMetadata);
        }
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
        Ok(Self {
            bytes,
            private_root: private_root.to_owned(),
            path: path.to_owned(),
            root,
            directory,
        })
    }

    /// Build and sync 0600 data privately, persist without overwriting,
    /// and sync the retained directory. Same-owner concurrent ancestry
    /// replacement outside the trusted-root boundary remains unsupported.
    fn write(self) -> Result<()> {
        let Self {
            bytes,
            private_root,
            path,
            root,
            directory,
        } = self;
        let private_root = private_root.as_path();
        let path = path.as_path();
        check_root(private_root, &root)?;
        if !same_root(
            &root,
            &directory
                .metadata()
                .map_err(|_| ProvisioningExportError::UnsafeDestination)?,
        ) {
            return Err(ProvisioningExportError::UnsafeDestination);
        }
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err(ProvisioningExportError::UnsafeDestination),
        }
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
        temp.write_all(&bytes)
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
            || current.len() != bytes.len() as u64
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

/// Consume exact independent private deployment approval and export only
/// the client enrollment schema. No private key, peer, leaf certificate,
/// operator scope digest, listener, or enrollment state is accessed/written.
pub fn write_private_invitation(
    approved: ApprovedPrivateDeployment,
    private_root: &Path,
    path: &Path,
) -> Result<()> {
    let plan = approved.plan();
    let address = plan.network().local();
    let bytes = RelayEnrollmentMetadata::new(
        address.into(),
        &address.ip().to_string(),
        plan.ca_der(),
        plan.project_id(),
    )
    .and_then(|metadata| metadata.encode())
    .map_err(|_| ProvisioningExportError::InvalidMetadata)?;
    OwnedInvitationDestination::review(bytes, private_root, path)?.write()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OperatorProvisioningSummary {
    pub exported_metadata_bytes: usize,
    pub pairing_responses: usize,
    pub catalog_responses: usize,
    pub local_review_denials: usize,
    pub spent_code_replay_denied: bool,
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
        relay_https_client::{NativePairingStaging, RelayClientError},
        relay_protocol::RelayCatalogStatus,
    };
    use std::{io::Read, sync::mpsc, thread, time::Duration};
    const FAILED: &str = "Local TLS provisioning fixture failed";
    const PROJECT: &str = "fixture-project";
    let limits = OperatorRunLimits::new(8, 3).map_err(|_| FAILED)?;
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
    // Fresh client import: the native stage requires independently supplied
    // trust. The file itself cannot supply the expected fingerprint.
    let make_stage =
        |ttl| NativePairingStaging::review(&bytes, &expected, PROJECT, ttl).map_err(|_| FAILED);
    if !matches!(
        NativePairingStaging::review(&bytes, &"0".repeat(64), PROJECT, Duration::from_secs(3)),
        Err(RelayClientError::ReviewMismatch)
    ) || !matches!(
        NativePairingStaging::review(&bytes, &expected, "other-project", Duration::from_secs(3)),
        Err(RelayClientError::ReviewMismatch)
    ) {
        return Err(FAILED);
    }
    let imported = make_stage(Duration::from_secs(8))?;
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
            // Adversarial synthetic checks only: each copied code allocation
            // is consumed/zeroized by the native stage. They cannot dispatch.
            let code = || transfer.as_str().as_bytes().to_vec();
            let imported_token = imported.digest().to_owned();
            let changed = make_stage(Duration::from_secs(3))?;
            if !matches!(
                changed.prepare_code(&imported_token, PROJECT, code()),
                Err(RelayClientError::ReviewMismatch)
            ) {
                return Err(FAILED);
            }
            let wrong_project = make_stage(Duration::from_secs(3))?;
            let token = wrong_project.digest().to_owned();
            if !matches!(
                wrong_project.prepare_code(&token, "other-project", code()),
                Err(RelayClientError::ReviewMismatch)
            ) {
                return Err(FAILED);
            }
            let expired = make_stage(Duration::from_millis(200))?;
            let token = expired.digest().to_owned();
            thread::sleep(Duration::from_millis(230));
            if !matches!(
                expired.prepare_code(&token, PROJECT, code()),
                Err(RelayClientError::Expired)
            ) {
                return Err(FAILED);
            }
            let second = make_stage(Duration::from_millis(200))?;
            let token = second.digest().to_owned();
            let second = second
                .prepare_code(&token, PROJECT, code())
                .map_err(|_| FAILED)?;
            let pair_digest = second.digest().to_owned();
            thread::sleep(Duration::from_millis(230));
            if !matches!(second.confirm(&pair_digest), Err(RelayClientError::Expired)) {
                return Err(FAILED);
            }
            let stale = make_stage(Duration::from_secs(3))?;
            let token = stale.digest().to_owned();
            let stale = stale
                .prepare_code(&token, PROJECT, code())
                .map_err(|_| FAILED)?;
            if !matches!(
                stale.confirm("wrong"),
                Err(RelayClientError::ReviewMismatch)
            ) {
                return Err(FAILED);
            }
            let cancelled = make_stage(Duration::from_secs(3))?;
            let token = cancelled.digest().to_owned();
            let cancelled = cancelled
                .prepare_code(&token, PROJECT, code())
                .map_err(|_| FAILED)?;
            let pair_digest = cancelled.digest().to_owned();
            let cancelled = cancelled.confirm(&pair_digest).map_err(|_| FAILED)?;
            if !cancelled.cancellation().cancel()
                || !matches!(cancelled.send(), Err(RelayClientError::Cancelled))
            {
                return Err(FAILED);
            }
            // Positive path uses the originally independently reviewed stage.
            let pairing = imported
                .prepare_code(&imported_token, PROJECT, code())
                .map_err(|_| FAILED)?;
            let pair_digest = pairing.digest().to_owned();
            let session = pairing
                .confirm(&pair_digest)
                .map_err(|_| FAILED)?
                .send()
                .map_err(|_| FAILED)?;
            // Deliberate synthetic replay with a fresh stage must be denied by
            // the actual server. Never retry a production operation.
            let replay = make_stage(Duration::from_secs(3))?;
            let token = replay.digest().to_owned();
            let replay = replay
                .prepare_code(&token, PROJECT, code())
                .map_err(|_| FAILED)?;
            drop(transfer);
            let pair_digest = replay.digest().to_owned();
            if replay
                .confirm(&pair_digest)
                .map_err(|_| FAILED)?
                .send()
                .is_ok()
            {
                return Err(FAILED);
            }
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
        || summary.rejected != 1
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
        local_review_denials: 8,
        spent_code_replay_denied: true,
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
    fn offline_private_invitation_exports_only_exact_client_metadata_no_clobber() {
        use crate::{PrivateDeploymentPlan, PrivateRelayNetwork};
        use rescue_core::relay_https_client::RelayEnrollmentMetadata;
        const CA: &[u8] = include_bytes!("../tests/fixtures/private-deployment/ca.der");
        const LEAF: &[u8] = include_bytes!("../tests/fixtures/private-deployment/leaf.der");
        let network = PrivateRelayNetwork::review(
            "192.168.77.10:44321".parse().unwrap(),
            "192.168.77.11".parse().unwrap(),
        )
        .unwrap();
        let plan = || {
            PrivateDeploymentPlan::prepare(
                network,
                "fixture-project",
                OperatorRunLimits::new(10, 2).unwrap(),
                CA,
                LEAF,
            )
            .unwrap()
        };
        let approve = || {
            let p = plan();
            let digest = p.digest().to_owned();
            p.confirm(&digest).unwrap()
        };
        let reviewed = plan();
        let expected = RelayEnrollmentMetadata::new(
            network.local().into(),
            "192.168.77.10",
            CA,
            "fixture-project",
        )
        .unwrap()
        .encode()
        .unwrap();
        let r = root();
        let path = r.path().join("private-invitation.json");
        write_private_invitation(approve(), r.path(), &path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), expected);
        assert_eq!(fs::symlink_metadata(&path).unwrap().mode() & 0o7777, 0o600);
        let parsed: serde_json::Value = serde_json::from_slice(&expected).unwrap();
        let keys = parsed
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>();
        assert_eq!(
            keys,
            [
                "address",
                "ca_der_hex",
                "project_id",
                "server_name",
                "version"
            ]
        );
        let raw = std::str::from_utf8(&expected).unwrap();
        assert!(!raw.contains("192.168.77.11"));
        assert!(!raw.contains(reviewed.digest()));
        assert!(!raw.contains(reviewed.endpoint_digest()));
        assert!(
            RelayEnrollmentMetadata::parse(&expected)
                .unwrap()
                .into_config()
                .unwrap()
                .review(reviewed.endpoint_digest(), reviewed.project_id())
                .is_ok()
        );
        assert!(write_private_invitation(approve(), r.path(), &path).is_err());
        assert_eq!(fs::read(&path).unwrap(), expected);
        let link = r.path().join("link.json");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(write_private_invitation(approve(), r.path(), &link).is_err());
        let other = root();
        assert!(
            write_private_invitation(approve(), r.path(), &other.path().join("outside.json"))
                .is_err()
        );
        fs::set_permissions(other.path(), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            write_private_invitation(approve(), other.path(), &other.path().join("unsafe.json"))
                .is_err()
        );
        assert!(
            RelayEnrollmentJournal::open(r.path())
                .unwrap()
                .list()
                .unwrap()
                .is_empty()
        );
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
    fn reviewed_destination_rejects_root_swap_and_late_existing_file() {
        let r = root();
        let reviewed = review(r.path());
        let approved = || {
            OperatorProvisioningReview::prepare(&reviewed)
                .unwrap()
                .confirm(reviewed.endpoint_digest(), "fixture-project")
                .unwrap()
        };
        let parent = root();
        let selected = parent.path().join("destination");
        fs::create_dir(&selected).unwrap();
        fs::set_permissions(&selected, fs::Permissions::from_mode(0o700)).unwrap();
        let target = selected.join("invitation.json");
        let plan = approved()
            .review_file_destination(&selected, &target)
            .unwrap();
        let original = parent.path().join("original");
        fs::rename(&selected, &original).unwrap();
        fs::create_dir(&selected).unwrap();
        fs::set_permissions(&selected, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(
            plan.write().err(),
            Some(ProvisioningExportError::UnsafeDestination)
        );
        assert_eq!(fs::read_dir(&selected).unwrap().count(), 0);
        assert_eq!(fs::read_dir(&original).unwrap().count(), 0);
        let plan = approved()
            .review_file_destination(&selected, &target)
            .unwrap();
        fs::write(&target, b"existing").unwrap();
        assert_eq!(
            plan.write().err(),
            Some(ProvisioningExportError::UnsafeDestination)
        );
        assert_eq!(fs::read(&target).unwrap(), b"existing");
        assert_eq!(fs::read_dir(&selected).unwrap().count(), 1);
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
    fn native_paired_catalog_cancel_then_operator_revokes_without_dispatch() {
        use rescue_core::relay_enrollment_journal::{EnrollmentAction, EnrollmentObservation};
        use rescue_core::relay_https_client::{NativePairingStaging, RelayClientError};
        use std::{sync::mpsc, thread, time::Duration};
        let r = root();
        let reviewed = review(r.path());
        let limits = reviewed.limits();
        let expected = reviewed.endpoint_digest().to_owned();
        let destination = r.path().join("cancel.json");
        let plan = OperatorProvisioningReview::prepare(&reviewed)
            .unwrap()
            .confirm(&expected, "fixture-project")
            .unwrap()
            .review_file_destination(r.path(), &destination)
            .unwrap();
        assert_eq!(plan.path(), destination);
        plan.write().unwrap();
        let metadata = fs::read(&destination).unwrap();
        // An independently prepared live operator necessarily uses a different
        // ephemeral port; old exported metadata cannot self-certify for it.
        let other = root();
        let new_review = review(other.path());
        assert_ne!(new_review.endpoint_digest(), expected);
        assert!(matches!(
            NativePairingStaging::review(
                &metadata,
                new_review.endpoint_digest(),
                "fixture-project",
                Duration::from_secs(5)
            ),
            Err(RelayClientError::ReviewMismatch)
        ));
        let staging = NativePairingStaging::review(
            &metadata,
            &expected,
            "fixture-project",
            Duration::from_secs(5),
        )
        .unwrap();
        let authorized = reviewed
            .confirm(&expected, "fixture-project", limits)
            .unwrap();
        let cancellation = authorized.cancellation();
        let (tx, rx) = mpsc::sync_channel(1);
        thread::scope(|scope| {
            let worker = scope.spawn(move || {
                authorized
                    .run(|code| tx.send(code).map_err(|_| ()))
                    .unwrap()
            });
            let transferred = rx.recv_timeout(Duration::from_secs(2)).unwrap();
            let stage_token = staging.digest().to_owned();
            let pairing = staging
                .prepare_code(
                    &stage_token,
                    "fixture-project",
                    transferred.as_str().as_bytes().to_vec(),
                )
                .unwrap();
            drop(transferred);
            let digest = pairing.digest().to_owned();
            let session = pairing.confirm(&digest).unwrap().send().unwrap();
            let catalog = session
                .review_fresh_catalog(Duration::from_secs(3))
                .unwrap();
            let digest = catalog.digest().to_owned();
            let grant = catalog.confirm(&digest).unwrap();
            assert!(grant.cancellation().cancel());
            assert!(matches!(grant.send(), Err(RelayClientError::Cancelled)));
            cancellation.cancel();
            let summary = worker.join().unwrap();
            assert_eq!(summary.stop, crate::OperatorRunStop::Cancelled);
            assert_eq!(summary.handled, 1);
            assert_eq!(summary.paired, 1);
            assert_eq!(summary.rejected, 0);
            assert!(summary.cleanup_audited);
        });
        let rows = RelayEnrollmentJournal::open(r.path())
            .unwrap()
            .list()
            .unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows.last().unwrap().action(), EnrollmentAction::Revoke);
        assert_eq!(
            rows.last().unwrap().observation(),
            EnrollmentObservation::LocalActionObserved
        );
        assert!(
            rescue_core::relay_attempt_journal::RelayAttemptJournal::new(r.path())
                .list()
                .unwrap()
                .is_empty()
        );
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
        assert_eq!(summary.local_review_denials, 8);
        assert!(summary.spent_code_replay_denied);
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
