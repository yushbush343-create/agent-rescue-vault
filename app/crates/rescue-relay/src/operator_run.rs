//! Consuming trusted local operator run. No CLI secret display, default
//! discovery, public listener, provider dispatch, or remote mint/approval.
//! The caller supplies a deliberate private transfer sink; its security and
//! execution time are outside the runner's trust boundary.
use crate::{OperatorTlsRelay, RelayTransportError, ServeOutcome};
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
    net::SocketAddr,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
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
        let mut key = private_der(root, key, true)?;
        let suite = rustls::crypto::aws_lc_rs::cipher_suite::TLS13_AES_128_GCM_SHA256
            .tls13()
            .ok_or_else(denied)?;
        if suite.common.hash_provider.hash(&key).as_ref() == FIXTURE_KEY_HASH {
            return Err(denied());
        }
        Self::prepare_material(
            root,
            &ca,
            CertificateDer::from(leaf.to_vec()),
            PrivatePkcs8KeyDer::from(std::mem::take(&mut *key)).into(),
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
        RelayCatalogRequest::new(project, "11111111111111111111111111111111")
            .map_err(|_| denied())?;
        let server = OperatorTlsRelay::bind(root, ca, vec![leaf], key)?;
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
        let server = &self.review.server;
        let mut summary = OperatorRunSummary {
            handled: 0,
            rejected: 0,
            paired: 0,
            stop: OperatorRunStop::Budget,
            cleanup_audited: true,
        };
        if self.cancel.is_cancelled() {
            summary.stop = OperatorRunStop::Cancelled;
            return Ok(summary);
        }
        let deadline = Instant::now() + Duration::from_secs(self.review.limits.seconds);
        let (code, handle) = server
            .issue_pairing(
                &self.review.project,
                server.endpoint_digest(),
                Duration::from_secs(self.review.limits.seconds),
            )?
            .into_parts();
        let mut guard = Cleanup {
            server,
            pending: Some(handle),
            delivered: None,
        };
        if self.cancel.is_cancelled() {
            summary.stop = OperatorRunStop::Cancelled;
        } else if Instant::now() >= deadline {
            summary.stop = OperatorRunStop::Deadline;
        } else if transfer(code.into_transfer()).is_err() {
            summary.stop = OperatorRunStop::TransferFailed;
        } else {
            for _ in 0..self.review.limits.requests {
                if self.cancel.is_cancelled() {
                    summary.stop = OperatorRunStop::Cancelled;
                    break;
                }
                if Instant::now() >= deadline {
                    summary.stop = OperatorRunStop::Deadline;
                    break;
                }
                match server.serve_once_until(Some((deadline, self.cancel.0.clone()))) {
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
                        summary.stop = if self.cancel.is_cancelled() {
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
