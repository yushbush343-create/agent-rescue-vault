//! Consuming trusted local operator run. No CLI secret display, default
//! discovery, public listener, provider dispatch, or remote mint/approval.
//! The caller supplies a deliberate private transfer sink; its security and
//! execution time are outside the runner's trust boundary.
use crate::{
    ApprovedPrivateDeployment, OperatorTlsRelay, PrivateDeploymentPlan, PrivateRelayNetwork,
    RelayTransportError, ServeOutcome, tls::take_guarded_private_key,
};
use rescue_core::{
    relay_https_client::RelayEnrollmentMetadata,
    relay_pairing::{PairingCancellation, PairingSessionRevocation},
    relay_pairing_protocol::PairingCodeTransfer,
    relay_protocol::RelayCatalogRequest,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use std::{
    fs,
    io::Read,
    net::{Ipv4Addr, SocketAddr},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const MAX_DER: u64 = 16 * 1024;
const MAX_SECONDS: u64 = 120;
const MAX_REQUESTS: usize = 16;
const FIXTURE_KEY_HASH: [u8; 32] = [
    0x4f, 0x10, 0xed, 0x0b, 0x78, 0xbf, 0xf1, 0x9e, 0x2b, 0xe4, 0xab, 0x7d, 0xf9, 0x3b, 0x4a, 0xfa,
    0xa7, 0x3a, 0x35, 0x5b, 0xdc, 0xfb, 0xe4, 0x34, 0x0b, 0x0e, 0x6c, 0xa2, 0x1b, 0xe7, 0x58, 0xd9,
];
// Canonical SPKI SHA-256 of the deliberately public loopback fixture key.
// Reject equivalent accepted encodings, not just the original DER bytes.
const FIXTURE_SPKI_HASH: [u8; 32] = [
    0xa6, 0x3e, 0x22, 0xf0, 0xaa, 0xe7, 0x05, 0x56, 0x13, 0x5c, 0x48, 0x86, 0xde, 0xd0, 0x5d, 0x55,
    0xba, 0x75, 0x3e, 0x91, 0x8d, 0x03, 0x71, 0xd7, 0x0a, 0x51, 0x81, 0xbd, 0x1e, 0xce, 0x63, 0xf1,
];
type Result<T> = std::result::Result<T, RelayTransportError>;
fn denied() -> RelayTransportError {
    RelayTransportError::Transport
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OperatorRunLimits {
    seconds: u64,
    requests: usize,
}
impl OperatorRunLimits {
    pub fn new(seconds: u64, requests: usize) -> Result<Self> {
        if !(1..=MAX_SECONDS).contains(&seconds) || !(1..=MAX_REQUESTS).contains(&requests) {
            return Err(denied());
        }
        Ok(Self { seconds, requests })
    }
    pub fn seconds(&self) -> u64 {
        self.seconds
    }
    pub fn requests(&self) -> usize {
        self.requests
    }
}
#[derive(Clone)]
pub struct OperatorRunCancellation(Arc<AtomicBool>);
impl OperatorRunCancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperatorRunStop {
    Budget,
    Deadline,
    Cancelled,
    TransferFailed,
    TransportFailed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OperatorRunSummary {
    pub handled: usize,
    pub rejected: usize,
    pub paired: usize,
    pub stop: OperatorRunStop,
    pub cleanup_audited: bool,
}

fn private_der(root: &Path, path: &Path, private: bool) -> Result<Zeroizing<Vec<u8>>> {
    let root_meta = fs::symlink_metadata(root).map_err(|_| denied())?;
    if !root_meta.is_dir() || root_meta.mode() & 0o7777 != 0o700 {
        return Err(denied());
    }
    // Only direct regular files in the trusted owner-only directory. No
    // ambient path, parent traversal, link, or device/FIFO opening.
    if path.parent() != Some(root) || path.file_name().is_none() {
        return Err(denied());
    }
    let meta = fs::symlink_metadata(path).map_err(|_| denied())?;
    if !meta.is_file()
        || meta.nlink() != 1
        || meta.uid() != root_meta.uid()
        || meta.len() == 0
        || meta.len() > MAX_DER
        || (private && !matches!(meta.mode() & 0o7777, 0o400 | 0o600))
    {
        return Err(denied());
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| denied())?;
    let opened = file.metadata().map_err(|_| denied())?;
    if !opened.is_file()
        || opened.dev() != meta.dev()
        || opened.ino() != meta.ino()
        || opened.uid() != meta.uid()
        || opened.mode() != meta.mode()
        || opened.nlink() != 1
        || opened.len() != meta.len()
    {
        return Err(denied());
    }
    let mut data = Zeroizing::new(Vec::new());
    file.take(MAX_DER + 1)
        .read_to_end(&mut data)
        .map_err(|_| denied())?;
    let root_after = fs::symlink_metadata(root).map_err(|_| denied())?;
    let path_after = fs::symlink_metadata(path).map_err(|_| denied())?;
    if !root_after.is_dir()
        || root_after.dev() != root_meta.dev()
        || root_after.ino() != root_meta.ino()
        || root_after.uid() != root_meta.uid()
        || root_after.mode() != root_meta.mode()
        || !path_after.is_file()
        || path_after.dev() != opened.dev()
        || path_after.ino() != opened.ino()
        || path_after.mode() != opened.mode()
        || path_after.uid() != opened.uid()
        || path_after.nlink() != 1
        || path_after.len() != opened.len()
        || data.len() as u64 != meta.len()
    {
        return Err(denied());
    }
    Ok(data)
}
fn read_private_key(root: &Path, path: &Path) -> Result<PrivateKeyDer<'static>> {
    let mut key = private_der(root, path, true)?;
    let suite = rustls::crypto::aws_lc_rs::cipher_suite::TLS13_AES_128_GCM_SHA256
        .tls13()
        .ok_or_else(denied)?;
    if suite.common.hash_provider.hash(&key).as_ref() == FIXTURE_KEY_HASH {
        return Err(denied());
    }
    // Keep the original DER inside Zeroizing until all rejection paths
    // finish. PrivateKeyDer does not zeroize automatically on Drop. The
    // borrowed parser avoids a second owned DER allocation and no ownership
    // leaves this buffer on invalid key or fixture-identity denial.
    let parsed = rustls::crypto::aws_lc_rs::sign::any_supported_type(&PrivateKeyDer::Pkcs8(
        PrivatePkcs8KeyDer::from(key.as_slice()),
    ))
    .map_err(|_| denied())?;
    // The provider derives canonical public SPKI from the accepted key.
    // A key whose public identity cannot be determined is not usable for
    // this operator path. No certificate or socket is needed for this check.
    let public = parsed.public_key().ok_or_else(denied)?;
    if suite.common.hash_provider.hash(public.as_ref()).as_ref() == FIXTURE_SPKI_HASH {
        return Err(denied());
    }
    Ok(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
        std::mem::take(&mut *key),
    )))
}
/// Unapproved exact endpoint and project, with explicit bounded service
/// policy. Bind validates the supplied CA/SAN and private root but creates no
/// session, and does not read from the listener until confirmation.
pub struct OperatorRunReview {
    server: OperatorTlsRelay,
    ca: Vec<u8>,
    project: String,
    limits: OperatorRunLimits,
}
impl OperatorRunReview {
    /// All explicit DER files reside directly under the owner-only root.
    /// Private key must be PKCS8, non-linked, mode 0400/0600; the public
    /// QA fixture key is rejected. No key or code is emitted by this API.
    pub fn prepare_from_files(
        root: &Path,
        ca: &Path,
        leaf: &Path,
        key: &Path,
        project: &str,
        limits: OperatorRunLimits,
    ) -> Result<Self> {
        // Bind's journal validates effective owner; check first before file reads.
        rescue_core::relay_enrollment_journal::RelayEnrollmentJournal::open(root)
            .map_err(|_| denied())?;
        let ca = private_der(root, ca, false)?;
        let leaf = private_der(root, leaf, false)?;
        let mut key = Zeroizing::new(read_private_key(root, key)?);
        Self::prepare_material(
            root,
            &ca,
            CertificateDer::from(leaf.to_vec()),
            take_guarded_private_key(&mut key),
            project,
            limits,
        )
    }
    pub(crate) fn prepare_material(
        root: &Path,
        ca: &[u8],
        leaf: CertificateDer<'static>,
        key: PrivateKeyDer<'static>,
        project: &str,
        limits: OperatorRunLimits,
    ) -> Result<Self> {
        let mut key = Zeroizing::new(key);
        RelayCatalogRequest::new(project, "11111111111111111111111111111111")
            .map_err(|_| denied())?;
        let server =
            OperatorTlsRelay::bind(root, ca, vec![leaf], take_guarded_private_key(&mut key))?;
        Ok(Self {
            server,
            ca: ca.to_vec(),
            project: project.into(),
            limits,
        })
    }
    pub fn address(&self) -> Result<SocketAddr> {
        self.server.local_addr()
    }
    pub fn endpoint_digest(&self) -> &str {
        self.server.endpoint_digest()
    }
    pub fn project_id(&self) -> &str {
        &self.project
    }
    pub fn limits(&self) -> OperatorRunLimits {
        self.limits
    }
    pub fn invitation_metadata(&self) -> Result<RelayEnrollmentMetadata> {
        RelayEnrollmentMetadata::new(self.address()?, "127.0.0.1", &self.ca, &self.project)
            .map_err(|_| denied())
    }
    /// An independently trusted operator explicitly matches all reviewed
    /// values. This is not authority supplied by a wire client.
    pub fn confirm(
        self,
        digest: &str,
        project: &str,
        limits: OperatorRunLimits,
    ) -> Result<AuthorizedOperatorRun> {
        if self.endpoint_digest() != digest || self.project != project || self.limits != limits {
            return Err(denied());
        }
        Ok(AuthorizedOperatorRun {
            review: self,
            cancel: OperatorRunCancellation(Arc::new(AtomicBool::new(false))),
        })
    }
}
pub struct AuthorizedOperatorRun {
    review: OperatorRunReview,
    cancel: OperatorRunCancellation,
}
// Drop guard covers callback panic and every early exit. If journal audit
// fails, dropping the uniquely owned server still destroys session authority.
struct Cleanup<'a> {
    server: &'a OperatorTlsRelay,
    pending: Option<PairingCancellation>,
    delivered: Option<PairingSessionRevocation>,
}
impl Cleanup<'_> {
    fn finish(&mut self) -> bool {
        let mut ok = true;
        if let Some(handle) = self.pending.take() {
            ok &= self.server.cancel_pairing(handle).is_ok();
        }
        if let Some(handle) = self.delivered.take() {
            ok &= self.server.revoke_session(handle).is_ok();
        }
        ok
    }
}
impl Drop for Cleanup<'_> {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}
impl AuthorizedOperatorRun {
    pub fn cancellation(&self) -> OperatorRunCancellation {
        self.cancel.clone()
    }
    /// Consumes one local run and one pairing code. The trusted caller must
    /// implement a private sink (not stdout, args, files or logging).
    /// The socket deadline and connection budget do not bound arbitrary sink
    /// or OS disk I/O; the deadline is checked before/after these operations.
    pub fn run(
        self,
        transfer: impl FnOnce(PairingCodeTransfer) -> std::result::Result<(), ()>,
    ) -> Result<OperatorRunSummary> {
        run_bound(
            &self.review.server,
            &self.review.project,
            self.review.limits,
            &self.cancel,
            transfer,
        )
    }
}

fn run_bound(
    server: &OperatorTlsRelay,
    project: &str,
    limits: OperatorRunLimits,
    cancel: &OperatorRunCancellation,
    transfer: impl FnOnce(PairingCodeTransfer) -> std::result::Result<(), ()>,
) -> Result<OperatorRunSummary> {
    let mut summary = OperatorRunSummary {
        handled: 0,
        rejected: 0,
        paired: 0,
        stop: OperatorRunStop::Budget,
        cleanup_audited: true,
    };
    if cancel.is_cancelled() {
        summary.stop = OperatorRunStop::Cancelled;
        return Ok(summary);
    }
    let deadline = Instant::now() + Duration::from_secs(limits.seconds);
    let (code, handle) = server
        .issue_pairing(
            project,
            server.endpoint_digest(),
            Duration::from_secs(limits.seconds),
        )?
        .into_parts();
    let mut guard = Cleanup {
        server,
        pending: Some(handle),
        delivered: None,
    };
    if cancel.is_cancelled() {
        summary.stop = OperatorRunStop::Cancelled;
    } else if Instant::now() >= deadline {
        summary.stop = OperatorRunStop::Deadline;
    } else if transfer(code.into_transfer()).is_err() {
        summary.stop = OperatorRunStop::TransferFailed;
    } else {
        for _ in 0..limits.requests {
            if cancel.is_cancelled() {
                summary.stop = OperatorRunStop::Cancelled;
                break;
            }
            if Instant::now() >= deadline {
                summary.stop = OperatorRunStop::Deadline;
                break;
            }
            match server.serve_once_until(Some((deadline, cancel.0.clone()))) {
                Ok(outcome) => {
                    match outcome.outcome() {
                        ServeOutcome::Handled => summary.handled += 1,
                        ServeOutcome::Rejected => summary.rejected += 1,
                    }
                    if let Some(handle) = outcome.into_revocation() {
                        guard.pending.take();
                        guard.delivered = Some(handle);
                        summary.paired += 1;
                    }
                }
                Err(RelayTransportError::Deadline) => {
                    summary.stop = if cancel.is_cancelled() {
                        OperatorRunStop::Cancelled
                    } else {
                        OperatorRunStop::Deadline
                    };
                    break;
                }
                Err(_) => {
                    summary.stop = OperatorRunStop::TransportFailed;
                    break;
                }
            }
        }
    }
    summary.cleanup_audited = guard.finish();
    Ok(summary)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PrivateRootStamp {
    dev: u64,
    ino: u64,
    uid: u32,
    mode: u32,
}
fn private_root_stamp(root: &Path) -> Result<PrivateRootStamp> {
    rescue_core::relay_enrollment_journal::RelayEnrollmentJournal::open(root)
        .map_err(|_| denied())?
        .list()
        .map_err(|_| denied())?;
    let meta = fs::symlink_metadata(root).map_err(|_| denied())?;
    if !meta.is_dir() || meta.mode() & 0o7777 != 0o700 {
        return Err(denied());
    }
    Ok(PrivateRootStamp {
        dev: meta.dev(),
        ino: meta.ino(),
        uid: meta.uid(),
        mode: meta.mode(),
    })
}

/// Offline exact private deployment review. The canonical plan contains
/// public DER, numeric local/peer, project, and bounded run policy; no socket,
/// secret, key read, or pairing issuance occurs before authorization.
pub struct PrivateOperatorRunReview {
    plan: PrivateDeploymentPlan,
    root: PathBuf,
    root_stamp: PrivateRootStamp,
    key: PathBuf,
}
impl PrivateOperatorRunReview {
    pub fn prepare_from_files(
        root: &Path,
        ca: &Path,
        leaf: &Path,
        key: &Path,
        project: &str,
        network: PrivateRelayNetwork,
        limits: OperatorRunLimits,
    ) -> Result<Self> {
        let stamp = private_root_stamp(root)?;
        let ca = private_der(root, ca, false)?;
        let leaf = private_der(root, leaf, false)?;
        let plan = PrivateDeploymentPlan::prepare(network, project, limits, &ca, &leaf)
            .map_err(|_| denied())?;
        let review = Self::from_plan(root, key, plan)?;
        if review.root_stamp != stamp {
            return Err(denied());
        }
        Ok(review)
    }
    pub fn from_plan(root: &Path, key: &Path, plan: PrivateDeploymentPlan) -> Result<Self> {
        let stamp = private_root_stamp(root)?;
        if key.parent() != Some(root) || key.file_name().is_none() {
            return Err(denied());
        }
        // Key is merely an explicit path selection. It is NOT read, opened,
        // or inspected until an authorized consuming run starts.
        Ok(Self {
            plan,
            root: root.into(),
            root_stamp: stamp,
            key: key.into(),
        })
    }
    pub fn address(&self) -> SocketAddr {
        SocketAddr::V4(self.plan.network().local())
    }
    pub fn peer(&self) -> Ipv4Addr {
        self.plan.network().peer()
    }
    pub fn endpoint_digest(&self) -> &str {
        self.plan.endpoint_digest()
    }
    pub fn scope_digest(&self) -> &str {
        self.plan.digest()
    }
    pub fn project_id(&self) -> &str {
        self.plan.project_id()
    }
    pub fn limits(&self) -> OperatorRunLimits {
        self.plan.limits()
    }
    pub fn invitation_metadata(&self) -> Result<RelayEnrollmentMetadata> {
        RelayEnrollmentMetadata::new(
            self.address(),
            &self.address().ip().to_string(),
            self.plan.ca_der(),
            self.project_id(),
        )
        .map_err(|_| denied())
    }
    pub fn confirm(
        self,
        independently_reviewed_scope_digest: &str,
    ) -> Result<AuthorizedPrivateOperatorRun> {
        let approved = self
            .plan
            .confirm(independently_reviewed_scope_digest)
            .map_err(|_| denied())?;
        Ok(AuthorizedPrivateOperatorRun {
            approved,
            root: self.root,
            root_stamp: self.root_stamp,
            key: self.key,
            cancel: OperatorRunCancellation(Arc::new(AtomicBool::new(false))),
        })
    }
}

/// One consuming private run. Cancellation before dispatch performs no bind
/// or key read. Once a run begins, cancellation bounds subsequent service;
/// a late cancellation is not proof that no pairing/session was issued.
pub struct AuthorizedPrivateOperatorRun {
    approved: ApprovedPrivateDeployment,
    root: PathBuf,
    root_stamp: PrivateRootStamp,
    key: PathBuf,
    cancel: OperatorRunCancellation,
}
impl AuthorizedPrivateOperatorRun {
    pub fn cancellation(&self) -> OperatorRunCancellation {
        self.cancel.clone()
    }
    pub fn run(
        self,
        transfer: impl FnOnce(PairingCodeTransfer) -> std::result::Result<(), ()>,
    ) -> Result<OperatorRunSummary> {
        let cancelled = || OperatorRunSummary {
            handled: 0,
            rejected: 0,
            paired: 0,
            stop: OperatorRunStop::Cancelled,
            cleanup_audited: true,
        };
        if self.cancel.is_cancelled() {
            return Ok(cancelled());
        }
        if private_root_stamp(&self.root)? != self.root_stamp {
            return Err(denied());
        }
        let mut key = Zeroizing::new(read_private_key(&self.root, &self.key)?);
        if self.cancel.is_cancelled() {
            return Ok(cancelled());
        }
        if private_root_stamp(&self.root)? != self.root_stamp {
            return Err(denied());
        }
        let plan = self.approved.plan();
        let server = OperatorTlsRelay::bind_private(
            &self.root,
            *plan.network(),
            plan.ca_der(),
            vec![CertificateDer::from(plan.leaf_der().to_vec())],
            take_guarded_private_key(&mut key),
        )?;
        if server.endpoint_digest() != plan.endpoint_digest()
            || server.local_addr()? != SocketAddr::V4(plan.network().local())
            || private_root_stamp(&self.root)? != self.root_stamp
        {
            return Err(denied());
        }
        run_bound(
            &server,
            plan.project_id(),
            plan.limits(),
            &self.cancel,
            transfer,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rescue_core::{
        relay_enrollment_journal::{
            EnrollmentAction, EnrollmentObservation, RelayEnrollmentJournal,
        },
        relay_pairing_protocol::PairingCode,
        relay_protocol::RelayCatalogStatus,
    };
    use std::{os::unix::fs::PermissionsExt, sync::mpsc, thread};
    const CA: &[u8] = include_bytes!("../tests/fixtures/tls/fixture-ca.der");
    const LEAF: &[u8] = include_bytes!("../tests/fixtures/tls/fixture-server.der");
    const KEY: &[u8] = include_bytes!("../tests/fixtures/tls/fixture-server-key.der");
    const PROJECT: &str = "fixture-project";
    fn root() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
        root
    }
    fn review(root: &Path, seconds: u64, requests: usize) -> OperatorRunReview {
        OperatorRunReview::prepare_material(
            root,
            CA,
            CertificateDer::from(LEAF.to_vec()),
            PrivatePkcs8KeyDer::from(KEY.to_vec()).into(),
            PROJECT,
            OperatorRunLimits::new(seconds, requests).unwrap(),
        )
        .unwrap()
    }
    fn approve(review: OperatorRunReview) -> AuthorizedOperatorRun {
        let digest = review.endpoint_digest().to_owned();
        let limits = review.limits();
        review.confirm(&digest, PROJECT, limits).unwrap()
    }
    #[test]
    fn private_preflight_requires_exact_scope_and_no_key_read_or_bind() {
        const PRIVATE_CA: &[u8] = include_bytes!("../tests/fixtures/private-deployment/ca.der");
        const PRIVATE_LEAF: &[u8] = include_bytes!("../tests/fixtures/private-deployment/leaf.der");
        let r = root();
        let ca = r.path().join("ca.der");
        let leaf = r.path().join("leaf.der");
        let key = r.path().join("missing.key.der");
        fs::write(&ca, PRIVATE_CA).unwrap();
        fs::write(&leaf, PRIVATE_LEAF).unwrap();
        let network = PrivateRelayNetwork::review(
            "192.168.77.10:44321".parse().unwrap(),
            "192.168.77.11".parse().unwrap(),
        )
        .unwrap();
        let limits = OperatorRunLimits::new(4, 2).unwrap();
        let review = || {
            PrivateOperatorRunReview::prepare_from_files(
                r.path(),
                &ca,
                &leaf,
                &key,
                PROJECT,
                network,
                limits,
            )
            .unwrap()
        };
        let first = review();
        assert_eq!(first.address(), SocketAddr::V4(network.local()));
        assert_eq!(first.peer(), network.peer());
        let invitation = first.invitation_metadata().unwrap().encode().unwrap();
        let imported = RelayEnrollmentMetadata::parse(&invitation)
            .unwrap()
            .into_config()
            .unwrap();
        assert!(imported.review(first.endpoint_digest(), PROJECT).is_ok());
        assert_ne!(first.scope_digest(), first.endpoint_digest());
        assert!(first.confirm(&"0".repeat(64)).is_err());
        // Exact scope review succeeds despite the deliberately absent key;
        // cancellation must not open it, bind the unassigned address or emit.
        let reviewed = review();
        let digest = reviewed.scope_digest().to_owned();
        let run = reviewed.confirm(&digest).unwrap();
        run.cancellation().cancel();
        assert_eq!(
            run.run(|_| panic!("pre-cancel must not emit"))
                .unwrap()
                .stop,
            OperatorRunStop::Cancelled
        );
        // Authorized but missing key: fail before any listener can bind.
        let reviewed = review();
        let digest = reviewed.scope_digest().to_owned();
        assert!(
            reviewed
                .confirm(&digest)
                .unwrap()
                .run(|_| panic!("missing key must not emit"))
                .is_err()
        );
        // Malformed non-fixture key is rejected by TLS key validation before
        // bind; no valid private-SAN key exists in this fixture.
        fs::write(&key, b"invalid synthetic DER").unwrap();
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
        let reviewed = review();
        let digest = reviewed.scope_digest().to_owned();
        assert!(
            reviewed
                .confirm(&digest)
                .unwrap()
                .run(|_| panic!("invalid key must not emit"))
                .is_err()
        );
        // Known public fixture key is rejected before bind, even after consent.
        fs::write(&key, KEY).unwrap();
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
        let reviewed = review();
        let digest = reviewed.scope_digest().to_owned();
        assert!(
            reviewed
                .confirm(&digest)
                .unwrap()
                .run(|_| panic!("fixture key must not emit"))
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
    fn reencoded_public_fixture_private_key_is_denied_before_bind() {
        let r = root();
        // This deliberately public PKCS8 P-256 fixture has an optional SEC1
        // embedded public point. Remove it and fix the short DER lengths,
        // preserving the scalar and curve; no new key or private bind.
        assert_eq!(KEY.len(), 138);
        assert_eq!(&KEY[..3], &[0x30, 0x81, 135]);
        assert_eq!(&KEY[27..31], &[0x04, 109, 0x30, 107]);
        assert_eq!(&KEY[68..70], &[0xa1, 68]);
        let mut alternative = Zeroizing::new(vec![0x30, 65]);
        alternative.extend_from_slice(&KEY[3..27]);
        alternative.extend_from_slice(&[0x04, 39, 0x30, 37]);
        alternative.extend_from_slice(&KEY[31..68]);
        assert_eq!(alternative.len(), 67);
        let provider = rustls::crypto::aws_lc_rs::default_provider();
        let parse = |bytes: &[u8]| {
            provider
                .key_provider
                .load_private_key(PrivatePkcs8KeyDer::from(bytes.to_vec()).into())
                .unwrap()
        };
        assert_eq!(
            parse(KEY).public_key().unwrap(),
            parse(&alternative).public_key().unwrap()
        );
        let path = r.path().join("reencoded-fixture.der");
        fs::write(&path, &*alternative).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(read_private_key(r.path(), &path).is_err());
        // Distinct, deliberately synthetic scalar derived only in this test:
        // prove the public-identity guard is not a blanket PKCS8 rejection.
        *alternative.last_mut().unwrap() ^= 1;
        assert_ne!(
            parse(KEY).public_key().unwrap(),
            parse(&alternative).public_key().unwrap()
        );
        fs::write(&path, &*alternative).unwrap();
        assert!(read_private_key(r.path(), &path).is_ok());
        fs::write(&path, [0x30, 0]).unwrap();
        assert!(read_private_key(r.path(), &path).is_err());
        assert!(
            RelayEnrollmentJournal::open(r.path())
                .unwrap()
                .list()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn explicit_review_required_and_synthetic_public_key_not_operator_material() {
        let r = root();
        let ca = r.path().join("ca.der");
        let cert = r.path().join("leaf.der");
        let key = r.path().join("key.der");
        fs::write(&ca, CA).unwrap();
        fs::write(&cert, LEAF).unwrap();
        fs::write(&key, KEY).unwrap();
        fs::set_permissions(&key, fs::Permissions::from_mode(0o644)).unwrap();
        let limits = OperatorRunLimits::new(4, 4).unwrap();
        assert!(private_der(r.path(), &key, true).is_err());
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(private_der(r.path(), &key, true).is_ok());
        // Known public synthetic key is specifically rejected by the private operator constructor.
        assert!(
            OperatorRunReview::prepare_from_files(r.path(), &ca, &cert, &key, PROJECT, limits)
                .is_err()
        );
        let symlink = r.path().join("linked.der");
        std::os::unix::fs::symlink(&key, &symlink).unwrap();
        assert!(private_der(r.path(), &symlink, true).is_err());
        let raw = review(r.path(), 4, 4);
        assert!(raw.confirm(&"0".repeat(64), PROJECT, limits).is_err());
        assert!(
            RelayEnrollmentJournal::open(r.path())
                .unwrap()
                .list()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn actual_run_delivers_catalog_then_revokes_on_budget_and_cancel() {
        for cancel_after_pair in [false, true] {
            let r = root();
            let reviewed = review(r.path(), 8, 2);
            let invitation = reviewed.invitation_metadata().unwrap();
            let digest = reviewed.endpoint_digest().to_owned();
            let run = approve(reviewed);
            let cancel = run.cancellation();
            let (tx, rx) = mpsc::sync_channel(1);
            let worker =
                thread::spawn(move || run.run(|code| tx.send(code).map_err(|_| ())).unwrap());
            let transfer = rx.recv_timeout(Duration::from_secs(2)).unwrap();
            let pairing = invitation
                .into_config()
                .unwrap()
                .review(&digest, PROJECT)
                .unwrap()
                .prepare_pairing(
                    "11111111111111111111111111111111",
                    PairingCode::from_transfer(transfer.as_str().to_owned()).unwrap(),
                    Duration::from_secs(3),
                )
                .unwrap();
            let pair_digest = pairing.digest().to_owned();
            let session = pairing.confirm(&pair_digest).unwrap().send().unwrap();
            let catalog = session
                .review_catalog("22222222222222222222222222222222", Duration::from_secs(3))
                .unwrap();
            let cat_digest = catalog.digest().to_owned();
            let request = catalog.confirm(&cat_digest).unwrap();
            if cancel_after_pair {
                cancel.cancel();
            } else {
                assert_eq!(
                    request.send().unwrap().catalog_status(),
                    Some(RelayCatalogStatus::MockOnly)
                );
            }
            let summary = worker.join().unwrap();
            assert_eq!(summary.paired, 1);
            assert_eq!(summary.handled, if cancel_after_pair { 1 } else { 2 });
            assert_eq!(
                summary.stop,
                if cancel_after_pair {
                    OperatorRunStop::Cancelled
                } else {
                    OperatorRunStop::Budget
                }
            );
            assert!(summary.cleanup_audited);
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
        }
    }

    #[test]
    #[ignore = "explicit host OpenSSL smoke: fresh isolated synthetic certificate, no persistent key"]
    fn fresh_der_files_enable_explicit_operator_review() {
        // The external tool is optional for CI; this explicit smoke generates
        // fresh disposable synthetic TLS material, never a committed key.
        let r = root();
        let openssl = |args: &[&str]| {
            assert!(
                std::process::Command::new("openssl")
                    .args(args)
                    .current_dir(r.path())
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
        };
        openssl(&[
            "req",
            "-x509",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-nodes",
            "-subj",
            "/CN=QA34 synthetic CA",
            "-keyout",
            "ca.pem.key",
            "-out",
            "ca.pem",
            "-days",
            "1",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=critical,keyCertSign",
        ]);
        openssl(&[
            "req",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-nodes",
            "-subj",
            "/CN=QA34 synthetic leaf",
            "-keyout",
            "leaf.pem.key",
            "-out",
            "leaf.csr",
        ]);
        fs::write(r.path().join("leaf.ext"),"basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=serverAuth\nsubjectAltName=IP:127.0.0.1\n").unwrap();
        openssl(&[
            "x509",
            "-req",
            "-in",
            "leaf.csr",
            "-CA",
            "ca.pem",
            "-CAkey",
            "ca.pem.key",
            "-CAcreateserial",
            "-days",
            "1",
            "-extfile",
            "leaf.ext",
            "-out",
            "leaf.pem",
        ]);
        openssl(&["x509", "-in", "ca.pem", "-outform", "DER", "-out", "ca.der"]);
        openssl(&[
            "x509", "-in", "leaf.pem", "-outform", "DER", "-out", "leaf.der",
        ]);
        openssl(&[
            "pkcs8",
            "-topk8",
            "-nocrypt",
            "-in",
            "leaf.pem.key",
            "-outform",
            "DER",
            "-out",
            "leaf.key.der",
        ]);
        let ca = r.path().join("ca.der");
        let leaf = r.path().join("leaf.der");
        let key = r.path().join("leaf.key.der");
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
        let reviewed = OperatorRunReview::prepare_from_files(
            r.path(),
            &ca,
            &leaf,
            &key,
            PROJECT,
            OperatorRunLimits::new(4, 2).unwrap(),
        )
        .unwrap();
        let run = approve(reviewed);
        let summary = run.run(|_| Err(())).unwrap();
        assert_eq!(summary.stop, OperatorRunStop::TransferFailed);
        assert!(summary.cleanup_audited);
        r.close().unwrap();
    }

    #[test]
    fn transfer_failure_precancel_and_deadline_are_bounded() {
        let r = root();
        let run = approve(review(r.path(), 4, 3));
        run.cancellation().cancel();
        assert_eq!(
            run.run(|_| panic!("cancelled run must not deliver"))
                .unwrap()
                .stop,
            OperatorRunStop::Cancelled
        );
        assert!(
            RelayEnrollmentJournal::open(r.path())
                .unwrap()
                .list()
                .unwrap()
                .is_empty()
        );
        let run = approve(review(r.path(), 4, 3));
        let summary = run.run(|_| Err(())).unwrap();
        assert_eq!(summary.stop, OperatorRunStop::TransferFailed);
        assert!(summary.cleanup_audited);
        let run = approve(review(r.path(), 1, 3));
        let started = Instant::now();
        let summary = run.run(|_| Ok(())).unwrap();
        assert_eq!(summary.stop, OperatorRunStop::Deadline);
        assert!(started.elapsed() < Duration::from_secs(3));
        // At natural expiry cancellation may be already spent/expired, so
        // no fabricated observed cancellation is claimed.
        assert_eq!(summary.paired, 0);
    }
}
