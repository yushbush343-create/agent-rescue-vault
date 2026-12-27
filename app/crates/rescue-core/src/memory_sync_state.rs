//! Private, explicit provider-copy vault association and local sync-plan review
//! history. Association is the user's assertion, not proof of a linked GitSync
//! vault. A receipt records a plan review only, never transfer, merge, commit,
//! push, credentials, authorization to upload, or remote freshness.
use crate::{
    RescueError, Result,
    database::DatabaseStore,
    git_note_review::GitNoteOrigin,
    git_public_snapshot::VerifiedPublicGitSnapshot,
    git_receive_rehearsal::{
        LocalReceivePackRehearsal, LocalReceivePackStatus, verify_local_receive_pack_report,
    },
    git_remote::public_github_endpoint,
    git_write_plan::{
        ApprovedGitWriteIntent, GitCommitReview, GitNoteWritePlan, GitWriteLease,
        GitWriteObjectKind,
    },
    memory_library::{LibraryNote, MemoryLibrary},
    open_regular, validate_id,
};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashSet},
    fmt::Write as _,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
const STATE: &str = ".memory-sync-state.json";
const LOCK: &str = ".memory-sync-state.lock";
const KEY: &str = ".memory-sync-key";
const MAX_STATE_BYTES: usize = 256 * 1024;
pub const MAX_ASSOCIATIONS: usize = 128;
pub const MAX_SYNC_RECEIPTS: usize = 128;
pub const MAX_SYNC_PLAN_NOTES: usize = 8;
pub const MAX_SYNC_ATTEMPTS: usize = 64;
type Key = [u8; 32];

fn invalid(message: &'static str) -> RescueError {
    RescueError::Invalid(message)
}
fn hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn oid(s: &str) -> bool {
    hex(s, 40) && !s.bytes().all(|b| b == b'0')
}
fn mac(key: &Key, domain: &[u8], fields: &[&[u8]]) -> String {
    let mut h = blake3::Hasher::new_keyed(key);
    h.update(domain);
    for bytes in fields {
        h.update(&(bytes.len() as u64).to_le_bytes());
        h.update(bytes);
    }
    h.finalize().to_hex().to_string()
}

/// Exact, historical source identity of an immutable typed Git snapshot. The
/// boolean indicates receipt of the typed anonymous public shallow-fetch
/// source, not authentication, ownership, or authorization to write.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncRemoteIdentity {
    owner: String,
    repo: String,
    branch: String,
    commit_id: String,
    tree_id: String,
    public_fetch: bool,
}
impl SyncRemoteIdentity {
    pub fn owner(&self) -> &str {
        &self.owner
    }
    pub fn repo(&self) -> &str {
        &self.repo
    }
    pub fn branch(&self) -> &str {
        &self.branch
    }
    pub fn commit_id(&self) -> &str {
        &self.commit_id
    }
    pub fn tree_id(&self) -> &str {
        &self.tree_id
    }
    pub fn is_public_fetch(&self) -> bool {
        self.public_fetch
    }
    fn from_snapshot(s: &VerifiedPublicGitSnapshot) -> Result<Self> {
        let r = s.source();
        let remote = Self {
            owner: r.owner().into(),
            repo: r.repo().into(),
            branch: r.branch().into(),
            commit_id: r.commit_id().into(),
            tree_id: s.snapshot().root_tree_id().into(),
            public_fetch: r.origin() == GitNoteOrigin::PublicGitHubShallowFetch,
        };
        remote.validate()?;
        Ok(remote)
    }
    fn validate(&self) -> Result<()> {
        public_github_endpoint(&self.owner, &self.repo)
            .map_err(|_| invalid("invalid sync repository labels"))?;
        if self.branch.is_empty()
            || self.branch.len() > 245
            || !self.branch.is_ascii()
            || self.branch.chars().any(char::is_control)
            || gix_validate::reference::name(
                format!("refs/heads/{}", self.branch).as_bytes().into(),
            )
            .is_err()
            || !oid(&self.commit_id)
            || !oid(&self.tree_id)
        {
            return Err(invalid("invalid sync source identity"));
        }
        // Labels only. Refuse common credential-like token prefixes; no
        // credential parameter or URL/URI is accepted or retained.
        for label in [&self.owner, &self.repo, &self.branch] {
            let lower = label.to_ascii_lowercase();
            // Keep detection markers separated in packaged string data.
            // Adjacent bare literals can be concatenated by the linker into
            // a synthetic key-shaped sequence; no key is stored here.
            const PREFIXES: &str = "ghp_\0gho_\0ghu_\0ghs_\0ghr_\0github_pat_\0sk-\0xoxb-\0xoxp-";
            if PREFIXES.split('\0').any(|p| lower.contains(p)) {
                return Err(invalid("credential-like sync label refused"));
            }
        }
        Ok(())
    }
}

/// Current user-asserted association. Private scope and anchor binding are
/// persisted only to reject stale/cross-database use, never as provider IDs.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaultSyncAssociation {
    project_id: String,
    revision: u64,
    anchor_note_id: u64,
    remote: SyncRemoteIdentity,
    database_scope: String,
    anchor_binding: String,
}
impl VaultSyncAssociation {
    pub fn project_id(&self) -> &str {
        &self.project_id
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn anchor_note_id(&self) -> u64 {
        self.anchor_note_id
    }
    pub fn remote(&self) -> &SyncRemoteIdentity {
        &self.remote
    }
    fn validate(&self) -> Result<()> {
        validate_id(&self.project_id)?;
        self.remote.validate()?;
        if self.revision == 0
            || self.anchor_note_id == 0
            || !hex(&self.database_scope, 64)
            || !hex(&self.anchor_binding, 64)
        {
            return Err(invalid("invalid sync association"));
        }
        Ok(())
    }
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PlanKind {
    LocalPlanOnly,
}

/// Explicit selection: either one exact local private copy, or a path to
/// observe in the immutable remote snapshot and private copy catalog. A path
/// selection never silently chooses a local note or reads the source provider.
#[derive(Clone, PartialEq, Eq)]
pub enum SyncPlanSelection {
    LocalCopy(u64),
    RemotePath(String),
}

/// Read-only classification of observed snapshots, never an instruction to
/// update/delete a source. Missing/only categories refer to these observations
/// (not live source state, history, or an inferred intentional deletion).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncNoteChangeKind {
    Identical,
    Different,
    LocalCopyOnly,
    RemoteSnapshotOnly,
    MissingFromObservations,
    UnknownRemoteIneligible,
    UnknownLocalUnselected,
}

#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct SyncNoteComparison {
    path: String,
    kind: SyncNoteChangeKind,
    local_note_id: Option<u64>,
    local_blob_id: Option<String>,
    local_byte_count: Option<usize>,
    remote_blob_id: Option<String>,
    remote_byte_count: Option<usize>,
}
impl SyncNoteComparison {
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn kind(&self) -> SyncNoteChangeKind {
        self.kind
    }
    pub fn local_note_id(&self) -> Option<u64> {
        self.local_note_id
    }
    pub fn local_blob_id(&self) -> Option<&str> {
        self.local_blob_id.as_deref()
    }
    pub fn local_byte_count(&self) -> Option<usize> {
        self.local_byte_count
    }
    pub fn remote_blob_id(&self) -> Option<&str> {
        self.remote_blob_id.as_deref()
    }
    pub fn remote_byte_count(&self) -> Option<usize> {
        self.remote_byte_count
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncComparisonCounts {
    pub identical: usize,
    pub different: usize,
    pub local_copy_only: usize,
    pub remote_snapshot_only: usize,
    pub missing_from_observations: usize,
    pub unknown_remote_ineligible: usize,
    pub unknown_local_unselected: usize,
}
impl SyncComparisonCounts {
    fn from_rows(rows: &[SyncNoteComparison]) -> Self {
        let mut counts = Self::default();
        for row in rows {
            let count = match row.kind {
                SyncNoteChangeKind::Identical => &mut counts.identical,
                SyncNoteChangeKind::Different => &mut counts.different,
                SyncNoteChangeKind::LocalCopyOnly => &mut counts.local_copy_only,
                SyncNoteChangeKind::RemoteSnapshotOnly => &mut counts.remote_snapshot_only,
                SyncNoteChangeKind::MissingFromObservations => {
                    &mut counts.missing_from_observations
                }
                SyncNoteChangeKind::UnknownRemoteIneligible => {
                    &mut counts.unknown_remote_ineligible
                }
                SyncNoteChangeKind::UnknownLocalUnselected => &mut counts.unknown_local_unselected,
            };
            *count += 1;
        }
        counts
    }
    fn validate(&self, local_count: usize) -> Result<()> {
        let parts = [
            self.identical,
            self.different,
            self.local_copy_only,
            self.remote_snapshot_only,
            self.missing_from_observations,
            self.unknown_remote_ineligible,
            self.unknown_local_unselected,
        ];
        if parts.iter().any(|n| *n > MAX_SYNC_PLAN_NOTES) {
            return Err(invalid("invalid sync comparison receipt counts"));
        }
        let total = parts.iter().sum::<usize>();
        let definite_local = self.identical + self.different + self.local_copy_only;
        if total == 0
            || total > MAX_SYNC_PLAN_NOTES
            || local_count < definite_local
            || local_count > definite_local + self.unknown_remote_ineligible
        {
            return Err(invalid("invalid sync comparison receipt counts"));
        }
        Ok(())
    }
}

/// Historical scope review receipt, not a grant or evidence of any sync work.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncPlanReceipt {
    sequence: u64,
    kind: PlanKind,
    project_id: String,
    database_scope: String,
    association_revision: u64,
    project_revision: u64,
    remote_commit: String,
    public_fetch: bool,
    note_ids: Vec<u64>,
    digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    comparison_counts: Option<SyncComparisonCounts>,
}
impl SyncPlanReceipt {
    pub fn sequence(&self) -> u64 {
        self.sequence
    }
    pub fn project_id(&self) -> &str {
        &self.project_id
    }
    pub fn association_revision(&self) -> u64 {
        self.association_revision
    }
    pub fn project_revision(&self) -> u64 {
        self.project_revision
    }
    pub fn note_ids(&self) -> &[u64] {
        &self.note_ids
    }
    pub fn remote_commit(&self) -> &str {
        &self.remote_commit
    }
    pub fn is_public_fetch(&self) -> bool {
        self.public_fetch
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn comparison_counts(&self) -> Option<SyncComparisonCounts> {
        self.comparison_counts
    }
    fn validate(&self) -> Result<()> {
        validate_id(&self.project_id)?;
        if let Some(counts) = self.comparison_counts {
            counts.validate(self.note_ids.len())?;
        } else if self.note_ids.is_empty() {
            return Err(invalid("legacy sync receipt requires selected copies"));
        }
        if self.sequence == 0
            || self.association_revision == 0
            || self.project_revision == 0
            || !hex(&self.database_scope, 64)
            || !hex(&self.digest, 64)
            || !oid(&self.remote_commit)
            || self.note_ids.len() > MAX_SYNC_PLAN_NOTES
            || self.note_ids.first() == Some(&0)
            || self.note_ids.windows(2).any(|w| w[0] >= w[1])
        {
            return Err(invalid("invalid sync plan receipt"));
        }
        Ok(())
    }
}
/// Durable attempt lifecycle. In this offline foundation only local evidence
/// transitions exist. No local report or fixture can claim a remote ref is
/// verified. ReportAccepted and Uncertain are blocking, not retry permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncAttemptStatus {
    Planned,
    NotSent,
    Rejected,
    Uncertain,
    ReportAccepted,
    VerifiedRef,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncAttemptEvidence {
    LocalPlan,
    LocalSimulation,
    LocalRehearsalReport,
    LocalSnapshotReconciled,
    /// Potential dispatch or sealed authenticated transport report, never an
    /// independently verified ref by itself.
    AuthenticatedTransport,
    /// A separately requested sealed ref read that did not observe the reviewed new tip.
    AuthenticatedRefRead,
    /// Sealed independent observation of the reviewed new ref (not causal proof).
    AuthenticatedRefVerified,
}

/// Independent read result reported by the sealed transport. No arbitrary
/// caller-supplied tip is stored or interpreted as verified ref evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncRefObservation {
    NotAttempted,
    MatchesReviewedNew,
    MatchesReviewedOld,
    DifferentTip,
    MissingBranch,
    Unavailable,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AttemptRecordData {
    sequence: u64,
    revision: u64,
    project_id: String,
    database_scope: String,
    association_revision: u64,
    owner: String,
    repo: String,
    branch: String,
    old_oid: String,
    new_oid: String,
    draft_digest: String,
    plan_digest: String,
    status: SyncAttemptStatus,
    evidence: SyncAttemptEvidence,
    observed_tip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path_binding: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ref_observation: Option<SyncRefObservation>,
}
/// A validated historical journal record. No public deserialization or
/// constructor can forge a remote-verified status; only the MAC'd store
/// returns records after validating its private state and scope.
///
/// ```compile_fail
/// let _: rescue_core::memory_sync_state::SyncAttemptRecord =
///     serde_json::from_str("{}").unwrap();
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct SyncAttemptRecord(AttemptRecordData);
impl SyncAttemptRecord {
    pub fn sequence(&self) -> u64 {
        self.0.sequence
    }
    pub fn revision(&self) -> u64 {
        self.0.revision
    }
    pub fn project_id(&self) -> &str {
        &self.0.project_id
    }
    pub fn association_revision(&self) -> u64 {
        self.0.association_revision
    }
    pub fn owner(&self) -> &str {
        &self.0.owner
    }
    pub fn repo(&self) -> &str {
        &self.0.repo
    }
    pub fn branch(&self) -> &str {
        &self.0.branch
    }
    pub fn old_oid(&self) -> &str {
        &self.0.old_oid
    }
    pub fn new_oid(&self) -> &str {
        &self.0.new_oid
    }
    pub fn draft_digest(&self) -> &str {
        &self.0.draft_digest
    }
    pub fn plan_digest(&self) -> &str {
        &self.0.plan_digest
    }
    pub fn status(&self) -> SyncAttemptStatus {
        self.0.status
    }
    pub fn evidence(&self) -> SyncAttemptEvidence {
        self.0.evidence
    }
    pub fn observed_tip(&self) -> Option<&str> {
        self.0.observed_tip.as_deref()
    }
    pub fn ref_observation(&self) -> Option<SyncRefObservation> {
        self.0.ref_observation
    }
}

impl AttemptRecordData {
    fn blocking(&self) -> bool {
        matches!(
            self.status,
            SyncAttemptStatus::Planned
                | SyncAttemptStatus::Uncertain
                | SyncAttemptStatus::ReportAccepted
        )
    }
    fn matches_branch(&self, remote: &SyncRemoteIdentity) -> bool {
        self.owner.eq_ignore_ascii_case(remote.owner())
            && self.repo.eq_ignore_ascii_case(remote.repo())
            && self.branch == remote.branch()
    }
    fn validate(&self) -> Result<()> {
        use SyncAttemptEvidence as E;
        use SyncAttemptStatus as S;
        validate_id(&self.project_id)?;
        public_github_endpoint(&self.owner, &self.repo)
            .map_err(|_| invalid("invalid sync attempt scope"))?;
        if self.sequence == 0
            || self.revision == 0
            || self.association_revision == 0
            || !hex(&self.database_scope, 64)
            || !hex(&self.draft_digest, 64)
            || !hex(&self.plan_digest, 64)
            || !oid(&self.old_oid)
            || !oid(&self.new_oid)
            || self.old_oid == self.new_oid
            || self.branch.is_empty()
            || self.branch.len() > 245
            || !self.branch.is_ascii()
            || self.branch.chars().any(char::is_control)
            || gix_validate::reference::name(
                format!("refs/heads/{}", self.branch).as_bytes().into(),
            )
            .is_err()
            || [&self.owner, &self.repo, &self.branch]
                .iter()
                .any(|s| crate::git_remote::is_credential_shaped_git_label(s))
            || self.observed_tip.as_ref().is_some_and(|s| !oid(s))
            || self.path_binding.as_ref().is_some_and(|s| !hex(s, 64))
        {
            return Err(invalid("invalid sync attempt metadata"));
        }
        use SyncRefObservation as O;
        let valid = match (self.status, self.evidence) {
            (S::Planned, E::LocalPlan) => {
                self.revision == 1 && self.observed_tip.is_none() && self.ref_observation.is_none()
            }
            (S::NotSent, E::LocalPlan) => {
                self.revision > 1 && self.observed_tip.is_none() && self.ref_observation.is_none()
            }
            (S::Uncertain, E::LocalSimulation | E::LocalRehearsalReport)
            | (S::ReportAccepted | S::Rejected, E::LocalRehearsalReport) => {
                self.revision > 1 && self.observed_tip.is_none() && self.ref_observation.is_none()
            }
            (S::NotSent, E::LocalSnapshotReconciled) => {
                self.revision > 2
                    && self.ref_observation.is_none()
                    && self
                        .observed_tip
                        .as_deref()
                        .is_some_and(|tip| tip == self.old_oid || tip == self.new_oid)
            }
            // Write-ahead uncertainty survives a lost process/ticket. Actual
            // result evidence can only be applied by the sealed transport API.
            (S::Uncertain, E::AuthenticatedTransport) => {
                self.revision > 1
                    && self.path_binding.is_some()
                    && (match self.ref_observation {
                        None
                        | Some(
                            O::NotAttempted | O::DifferentTip | O::MissingBranch | O::Unavailable,
                        ) => self.observed_tip.is_none(),
                        Some(O::MatchesReviewedOld) => {
                            self.observed_tip.as_deref() == Some(self.old_oid.as_str())
                        }
                        Some(O::MatchesReviewedNew) => false,
                    })
            }
            (S::Rejected, E::AuthenticatedTransport) => {
                self.revision > 2
                    && self.path_binding.is_some()
                    && self.ref_observation == Some(O::NotAttempted)
                    && self.observed_tip.is_none()
            }
            (S::ReportAccepted, E::AuthenticatedTransport) => {
                self.revision > 2
                    && self.path_binding.is_some()
                    && (match self.ref_observation {
                        Some(O::MatchesReviewedOld) => {
                            self.observed_tip.as_deref() == Some(self.old_oid.as_str())
                        }
                        Some(
                            O::DifferentTip | O::MissingBranch | O::Unavailable | O::NotAttempted,
                        ) => self.observed_tip.is_none(),
                        _ => false,
                    })
            }
            (S::Uncertain | S::ReportAccepted, E::AuthenticatedRefRead) => {
                self.revision > 2
                    && self.path_binding.is_some()
                    && match self.ref_observation {
                        Some(O::MatchesReviewedOld) => {
                            self.observed_tip.as_deref() == Some(self.old_oid.as_str())
                        }
                        Some(O::DifferentTip | O::MissingBranch | O::Unavailable) => {
                            self.observed_tip.is_none()
                        }
                        _ => false,
                    }
            }
            (S::VerifiedRef, E::AuthenticatedRefVerified) => {
                self.revision > 2
                    && self.path_binding.is_some()
                    && self.ref_observation == Some(O::MatchesReviewedNew)
                    && self.observed_tip.as_deref() == Some(self.new_oid.as_str())
            }
            _ => false,
        };
        if !valid {
            return Err(invalid("invalid sync attempt status/evidence"));
        }
        Ok(())
    }
}

/// Planned journal record and in-memory inert intent. No credentials, wire
/// request, upload permission or automatic retry. Dropping this leaves a
/// truthful Planned record until explicitly cancelled or reconciled.
pub struct JournaledSyncIntent {
    record: SyncAttemptRecord,
    intent: ApprovedGitWriteIntent,
    #[cfg(feature = "authenticated-git")]
    dispatch_scope: SyncPlanReview,
}
impl JournaledSyncIntent {
    pub fn record(&self) -> &SyncAttemptRecord {
        &self.record
    }
    /// Borrow exact inert plan metadata for the dispatch facade's separately
    /// reviewed scope check. Does not release or execute the approved intent.
    #[cfg(feature = "authenticated-git")]
    pub(crate) fn reviewed_write_scope(
        &self,
    ) -> crate::git_authenticated_write_transport::GitWriteScope<'_> {
        let update = self.intent.intent();
        crate::git_authenticated_write_transport::GitWriteScope {
            owner: update.owner(),
            repo: update.repo(),
            branch: update.branch(),
            path: self.intent.path(),
            reviewed_old_oid: update.old_oid(),
            reviewed_new_oid: update.new_oid(),
            approved_digest: self.intent.digest(),
        }
    }
    /// Detach an inert artifact for LOCAL diagnostics only. This is not a
    /// journaled authenticated dispatch; cancelling the record cannot revoke
    /// already detached bytes. A real adapter must consume the original
    /// JournaledSyncIntent via begin_authenticated_attempt instead.
    pub fn into_parts(self) -> (SyncAttemptRecord, ApprovedGitWriteIntent) {
        (self.record, self.intent)
    }
}

/// One-shot write-ahead ticket of an exact scoped plan. Not a permission or
/// credential. No public constructor, Clone/Debug/Serialize/Deserialize.
#[cfg(feature = "authenticated-git")]
pub struct SyncDispatchTicket {
    record: SyncAttemptRecord,
    path: String,
    binding: String,
}
/// Durable uncertainty has already been recorded. No network call is made by
/// arming. Dropping this leaves a blocking uncertainty for read reconciliation;
/// a future execution wrapper must consume it with separately authorized scope.
#[cfg(feature = "authenticated-git")]
pub struct ArmedAuthenticatedSyncAttempt {
    ticket: SyncDispatchTicket,
    intent: ApprovedGitWriteIntent,
}
#[cfg(feature = "authenticated-git")]
impl ArmedAuthenticatedSyncAttempt {
    pub fn record(&self) -> &SyncAttemptRecord {
        &self.ticket.record
    }
    pub fn into_parts(self) -> (SyncDispatchTicket, ApprovedGitWriteIntent) {
        (self.ticket, self.intent)
    }
}
/// Separate one-shot read-only reconciliation ticket for an unresolved
/// authenticated attempt. The selected path is ephemeral and checked against
/// its keyed binding; neither pathname nor credentials are persisted.
#[cfg(feature = "authenticated-git")]
pub struct SyncReconciliationTicket {
    record: SyncAttemptRecord,
    path: String,
    binding: String,
}
#[cfg(feature = "authenticated-git")]
impl SyncReconciliationTicket {
    pub fn record(&self) -> &SyncAttemptRecord {
        &self.record
    }
    /// Scope for a separately authorized one-shot read grant only.
    pub fn read_scope(&self) -> crate::git_authenticated_write_transport::GitWriteScope<'_> {
        crate::git_authenticated_write_transport::GitWriteScope {
            owner: self.record.owner(),
            repo: self.record.repo(),
            branch: self.record.branch(),
            path: &self.path,
            reviewed_old_oid: self.record.old_oid(),
            reviewed_new_oid: self.record.new_oid(),
            approved_digest: self.record.plan_digest(),
        }
    }
}
fn first_attempt_sequence() -> u64 {
    1
}
fn is_first_attempt_sequence(value: &u64) -> bool {
    *value == 1
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u32,
    next_association: u64,
    next_receipt: u64,
    associations: Vec<VaultSyncAssociation>,
    receipts: Vec<SyncPlanReceipt>,
    #[serde(
        default = "first_attempt_sequence",
        skip_serializing_if = "is_first_attempt_sequence"
    )]
    next_attempt: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attempts: Vec<AttemptRecordData>,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            version: 1,
            next_association: 1,
            next_receipt: 1,
            associations: vec![],
            receipts: vec![],
            next_attempt: 1,
            attempts: vec![],
        }
    }
}
impl Snapshot {
    fn validate(&self) -> Result<()> {
        if self.version != 1
            || self.next_association == 0
            || self.next_receipt == 0
            || self.associations.len() > MAX_ASSOCIATIONS
            || self.receipts.len() > MAX_SYNC_RECEIPTS
            || self.receipts.is_empty() && self.next_receipt != 1
            || self
                .receipts
                .last()
                .is_some_and(|r| r.sequence.checked_add(1) != Some(self.next_receipt))
            || self
                .receipts
                .windows(2)
                .any(|p| p[0].sequence.checked_add(1) != Some(p[1].sequence))
        {
            return Err(invalid("invalid sync state bounds"));
        }
        let mut projects = HashSet::new();
        let mut revisions = HashSet::new();
        for a in &self.associations {
            a.validate()?;
            if a.revision >= self.next_association
                || !projects.insert(&a.project_id)
                || !revisions.insert(a.revision)
            {
                return Err(invalid("duplicate sync association"));
            }
        }
        let mut digests = HashSet::new();
        for r in &self.receipts {
            r.validate()?;
            if r.association_revision >= self.next_association || !digests.insert(&r.digest) {
                return Err(invalid("invalid sync receipt identity"));
            }
        }
        if self.next_attempt == 0
            || self.attempts.len() > MAX_SYNC_ATTEMPTS
            || self.attempts.is_empty() && self.next_attempt != 1
            || self.attempts.first().is_some_and(|a| a.sequence != 1)
            || self
                .attempts
                .last()
                .is_some_and(|a| a.sequence.checked_add(1) != Some(self.next_attempt))
            || self
                .attempts
                .windows(2)
                .any(|a| a[0].sequence.checked_add(1) != Some(a[1].sequence))
        {
            return Err(invalid("invalid sync attempt history bounds"));
        }
        let mut plans = HashSet::new();
        let mut blocked = HashSet::new();
        for a in &self.attempts {
            a.validate()?;
            if a.association_revision >= self.next_association
                || !plans.insert(&a.plan_digest)
                || (a.blocking()
                    && !blocked.insert((
                        a.owner.to_ascii_lowercase(),
                        a.repo.to_ascii_lowercase(),
                        &a.branch,
                    )))
            {
                return Err(invalid("duplicate sync attempt or pending branch"));
            }
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    mac: String,
    snapshot: Snapshot,
}

/// Explicit association preview; consume only after showing the full metadata
/// and confirming the association is an assertion, not live source identity.
pub struct AssociationReview {
    association: VaultSyncAssociation,
    expected: Option<u64>,
    project_binding: String,
    preview: String,
    digest: String,
}
impl AssociationReview {
    pub fn as_str(&self) -> &str {
        &self.preview
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
}
/// Review only the exact selected plan scope. No note bodies or upload
/// payloads are included. Scope must never authorize execution.
#[cfg_attr(feature = "authenticated-git", derive(Clone))]
pub struct SyncPlanReview {
    association: VaultSyncAssociation,
    project_revision: u64,
    project_binding: String,
    note_ids: Vec<u64>,
    selections: Vec<SyncPlanSelection>,
    comparisons: Vec<SyncNoteComparison>,
    note_bindings: Vec<String>,
    preview: String,
    digest: String,
}
impl SyncPlanReview {
    /// Stable exact path order. Blob IDs are private review metadata only.
    pub fn comparisons(&self) -> &[SyncNoteComparison] {
        &self.comparisons
    }
    pub fn as_str(&self) -> &str {
        &self.preview
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
}

/// One-shot, in-memory replacement draft tied to an explicit historical
/// association, exact selected private copy and eligible existing remote blob.
/// Display the complete metadata and escaped body before explicit approval.
/// There is no execution, persistence, transport or credential access.
pub struct SyncReplacementDraft {
    scope: SyncPlanReview,
    plan: GitNoteWritePlan,
    preview: String,
    digest: String,
}
impl SyncReplacementDraft {
    pub fn as_str(&self) -> &str {
        &self.preview
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn write_plan(&self) -> &GitNoteWritePlan {
        &self.plan
    }
    pub fn display_body(&self) -> String {
        escaped_review(self.plan.replacement_body())
    }
}

pub struct SyncStateStore {
    root: PathBuf,
}
impl SyncStateStore {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().into(),
        }
    }
    fn root(&self) -> Result<PathBuf> {
        if !fs::symlink_metadata(&self.root)?.is_dir() {
            return Err(invalid("sync state root must be private directory"));
        }
        Ok(fs::canonicalize(&self.root)?)
    }
    fn lock(root: &Path) -> Result<File> {
        let file = open_regular(
            OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false),
            &root.join(LOCK),
        )?;
        check_links(&file, false)?;
        FileExt::lock_exclusive(&file)?;
        Ok(file)
    }
    fn load(root: &Path) -> Result<(Snapshot, Key)> {
        match Self::load_existing(root)? {
            Some(state) => Ok(state),
            None => Ok((Snapshot::default(), create_or_read_key(root)?)),
        }
    }

    /// Missing state never initializes a key through this path.
    fn load_existing(root: &Path) -> Result<Option<(Snapshot, Key)>> {
        let file = match open_regular(OpenOptions::new().read(true), &root.join(STATE)) {
            Ok(file) => file,
            Err(RescueError::Io(e)) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(None);
            }
            Err(e) => return Err(e),
        };
        check_links(&file, true)?;
        let key = read_key(root)?;
        let mut bytes = vec![];
        file.take(MAX_STATE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_STATE_BYTES {
            return Err(invalid("sync state file exceeds limit"));
        }
        let e: Envelope = serde_json::from_slice(&bytes)?;
        e.snapshot.validate()?;
        if binding(root, &key, &e.snapshot)? != e.mac {
            return Err(RescueError::Integrity);
        }
        Ok(Some((e.snapshot, key)))
    }
    fn save(root: &Path, key: &Key, snapshot: Snapshot) -> Result<()> {
        snapshot.validate()?;
        let mac = binding(root, key, &snapshot)?;
        let bytes = serde_json::to_vec(&Envelope { mac, snapshot })?;
        if bytes.len() > MAX_STATE_BYTES {
            return Err(invalid("sync state file exceeds limit"));
        }
        let mut file = tempfile::NamedTempFile::new_in(root)?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(root.join(STATE)).map_err(|e| e.error)?;
        #[cfg(unix)]
        File::open(root)?.sync_all()?;
        Ok(())
    }
    pub fn prepare_association(
        &self,
        db: &DatabaseStore,
        project_id: &str,
        anchor: u64,
        remote: &VerifiedPublicGitSnapshot,
        expected: Option<u64>,
    ) -> Result<AssociationReview> {
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let (s, key) = Self::load(&root)?;
        association_review(&root, &s, &key, db, project_id, anchor, remote, expected)
    }
    /// Consume explicit approval after fresh database and private note validation.
    pub fn confirm_association(
        &self,
        db: &DatabaseStore,
        review: AssociationReview,
        remote: &VerifiedPublicGitSnapshot,
        approved_digest: &str,
    ) -> Result<VaultSyncAssociation> {
        if approved_digest != review.digest {
            return Err(invalid("association digest mismatch"));
        }
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let (mut s, key) = Self::load(&root)?;
        let fresh = association_review(
            &root,
            &s,
            &key,
            db,
            &review.association.project_id,
            review.association.anchor_note_id,
            remote,
            review.expected,
        )?;
        if fresh.digest != review.digest
            || fresh.association != review.association
            || fresh.project_binding != review.project_binding
        {
            return Err(invalid("association review stale"));
        }
        if let Some(existing) = s
            .associations
            .iter_mut()
            .find(|a| a.project_id == fresh.association.project_id)
        {
            *existing = fresh.association.clone();
        } else {
            if s.associations.len() >= MAX_ASSOCIATIONS {
                return Err(invalid("sync association quota"));
            }
            s.associations.push(fresh.association.clone());
        }
        s.next_association = s
            .next_association
            .checked_add(1)
            .ok_or(invalid("association revision exhausted"))?;
        Self::save(&root, &key, s)?;
        Ok(fresh.association)
    }
    /// Return historical current association metadata; a plan still rechecks
    /// anchor and remote commit against current private observations.
    pub fn association(
        &self,
        db: &DatabaseStore,
        project_id: &str,
    ) -> Result<Option<VaultSyncAssociation>> {
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let (s, key) = Self::load(&root)?;
        let (scope, _, _) = project_state(db, &key, project_id)?;
        let result = s.associations.iter().find(|a| a.project_id == project_id);
        if result.is_some_and(|a| a.database_scope != scope) {
            return Err(invalid("sync database scope mismatch"));
        }
        Ok(result.cloned())
    }
    pub fn prepare_plan(
        &self,
        db: &DatabaseStore,
        project_id: &str,
        association_revision: u64,
        remote: &VerifiedPublicGitSnapshot,
        note_ids: &[u64],
    ) -> Result<SyncPlanReview> {
        if note_ids.is_empty() || note_ids.len() > MAX_SYNC_PLAN_NOTES {
            return Err(invalid("select one to eight plan copies"));
        }
        let selections = note_ids
            .iter()
            .copied()
            .map(SyncPlanSelection::LocalCopy)
            .collect::<Vec<_>>();
        self.prepare_comparison_plan(db, project_id, association_revision, remote, &selections)
    }

    /// Select exact copies and/or explicit path probes. A remote-only or
    /// missing observation is not a grant to import, write, or delete.
    pub fn prepare_comparison_plan(
        &self,
        db: &DatabaseStore,
        project_id: &str,
        association_revision: u64,
        remote: &VerifiedPublicGitSnapshot,
        selections: &[SyncPlanSelection],
    ) -> Result<SyncPlanReview> {
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let (s, key) = Self::load(&root)?;
        plan_review(
            &root,
            &s,
            &key,
            db,
            project_id,
            association_revision,
            remote,
            selections,
        )
    }
    /// Review exactly one replacement of an existing, eligible same-path
    /// remote snapshot note with a selected different private provider copy.
    /// The immutable Git object intent stays in memory and is not a write grant.
    pub fn prepare_replacement_draft(
        &self,
        db: &DatabaseStore,
        project_id: &str,
        association_revision: u64,
        remote: &VerifiedPublicGitSnapshot,
        note_id: u64,
        commit_review: &GitCommitReview<'_>,
    ) -> Result<SyncReplacementDraft> {
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let (state, key) = Self::load(&root)?;
        let scope = plan_review(
            &root,
            &state,
            &key,
            db,
            project_id,
            association_revision,
            remote,
            &[SyncPlanSelection::LocalCopy(note_id)],
        )?;
        ensure_branch_available(&state, &scope.association.remote)?;
        let row = replacement_row(&scope)?;
        let copy = replacement_copy(&root, &key, db, &scope)?;
        let plan = remote.prepare_replacement(
            row.path(),
            row.remote_blob_id()
                .ok_or(invalid("old eligible blob missing"))?,
            &copy.body,
            commit_review,
        )?;
        if Some(plan.new_blob_id()) != row.local_blob_id()
            || plan.root_before() != scope.association.remote.tree_id()
            || plan.replacement_body() != copy.body
        {
            return Err(RescueError::Integrity);
        }
        let commit = plan
            .objects()
            .iter()
            .find(|o| o.kind() == GitWriteObjectKind::Commit)
            .ok_or(invalid("replacement commit object missing"))?;
        let commit_text = std::str::from_utf8(commit.as_bytes())
            .map_err(|_| invalid("invalid commit review bytes"))?;
        let preview = serde_json::to_string_pretty(&serde_json::json!({
            "kind":"inert_single_note_replacement_draft_only",
            "project_id":project_id,"association_revision":association_revision,
            "project_revision":scope.project_revision,"selected_copy_id":note_id,
            "historical_source":scope.association.remote,
            "path_display":escaped_review(plan.path()),"old_blob":plan.old_blob_id(),
            "new_blob":plan.new_blob_id(),"old_tree":plan.root_before(),"new_tree":plan.root_after(),
            "old_commit":plan.intent().old_oid(),"new_commit":plan.intent().new_oid(),
            "commit_object_display":escaped_review(commit_text),
            "replacement_bytes":copy.body.len(),
            "warning":"Review every page of exact replacement bytes and commit metadata. Historical tree and user-asserted vault linkage are not live server freshness or authenticated write authority. No deletion, addition, force update, or transport."
        }))?;
        let digest = draft_binding(&root, &key, &scope, &plan, &preview)?;
        Ok(SyncReplacementDraft {
            scope,
            plan,
            preview,
            digest,
        })
    }

    /// Consume explicit approval only after a fresh scoped local read and
    /// exact historical snapshot match. The returned Git intent is inert:
    /// no live ref lease is claimed and a future execution decision is separate.
    pub fn confirm_replacement_draft(
        &self,
        db: &DatabaseStore,
        draft: SyncReplacementDraft,
        remote: &VerifiedPublicGitSnapshot,
        approved_digest: &str,
    ) -> Result<ApprovedGitWriteIntent> {
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let (state, key) = Self::load(&root)?;
        confirm_draft(&root, &state, &key, db, draft, remote, approved_digest)
    }

    /// Persist Planned before returning an inert scoped intent. A repeated
    /// exact plan cannot create a second attempt, even after terminal status.
    /// Future transport must separately transition write-ahead before posting.
    pub fn confirm_replacement_attempt(
        &self,
        db: &DatabaseStore,
        draft: SyncReplacementDraft,
        remote: &VerifiedPublicGitSnapshot,
        approved_digest: &str,
    ) -> Result<JournaledSyncIntent> {
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let (mut state, key) = Self::load(&root)?;
        if state.attempts.len() >= MAX_SYNC_ATTEMPTS {
            return Err(invalid("sync attempt history quota; no automatic eviction"));
        }
        #[cfg(feature = "authenticated-git")]
        let dispatch_scope = draft.scope.clone();
        let record = AttemptRecordData {
            sequence: state.next_attempt,
            revision: 1,
            project_id: draft.scope.association.project_id.clone(),
            database_scope: draft.scope.association.database_scope.clone(),
            association_revision: draft.scope.association.revision,
            owner: draft.plan.intent().owner().into(),
            repo: draft.plan.intent().repo().into(),
            branch: draft.plan.intent().branch().into(),
            old_oid: draft.plan.intent().old_oid().into(),
            new_oid: draft.plan.intent().new_oid().into(),
            draft_digest: draft.digest.clone(),
            plan_digest: draft.plan.digest().into(),
            status: SyncAttemptStatus::Planned,
            evidence: SyncAttemptEvidence::LocalPlan,
            observed_tip: None,
            path_binding: Some(attempt_path_binding(
                &key,
                draft.plan.digest(),
                draft.plan.path(),
            )),
            ref_observation: None,
        };
        if state
            .attempts
            .iter()
            .any(|a| a.plan_digest == record.plan_digest || a.draft_digest == record.draft_digest)
        {
            return Err(invalid(
                "exact sync attempt already recorded; no replay or automatic retry",
            ));
        }
        let intent = confirm_draft(&root, &state, &key, db, draft, remote, approved_digest)?;
        record.validate()?;
        state.next_attempt = state
            .next_attempt
            .checked_add(1)
            .ok_or(invalid("sync attempt sequence exhausted"))?;
        state.attempts.push(record.clone());
        Self::save(&root, &key, state)?;
        Ok(JournaledSyncIntent {
            record: SyncAttemptRecord(record),
            intent,
            #[cfg(feature = "authenticated-git")]
            dispatch_scope,
        })
    }

    /// Freshly revalidate exact local association/anchor/copy against its
    /// historical Git snapshot, consume the journal-owned inert intent, and
    /// durably mark potential dispatch before it can leave this boundary.
    /// This is not authorization to send or proof of a live remote lease.
    #[cfg(feature = "authenticated-git")]
    pub(crate) fn begin_authenticated_attempt(
        &self,
        db: &DatabaseStore,
        start: JournaledSyncIntent,
        remote: &VerifiedPublicGitSnapshot,
    ) -> Result<ArmedAuthenticatedSyncAttempt> {
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let (mut state, key) = Self::load(&root)?;
        let index = state
            .attempts
            .iter()
            .position(|a| a == &start.record.0)
            .ok_or(invalid(
                "planned authenticated attempt changed or unavailable",
            ))?;
        require_planned(&state.attempts[index])?;
        let original = &start.dispatch_scope;
        let fresh = plan_review(
            &root,
            &state,
            &key,
            db,
            &original.association.project_id,
            original.association.revision,
            remote,
            &original.selections,
        )?;
        if fresh.digest != original.digest
            || fresh.association != original.association
            || fresh.project_binding != original.project_binding
            || fresh.note_bindings != original.note_bindings
            || fresh.comparisons != original.comparisons
            || fresh.association.database_scope != start.record.0.database_scope
        {
            return Err(invalid("authenticated attempt local review became stale"));
        }
        let row = replacement_row(&fresh)?;
        let copy = replacement_copy(&root, &key, db, &fresh)?;
        let intent = &start.intent;
        let update = intent.intent();
        let blob = intent
            .objects()
            .iter()
            .find(|o| o.kind() == GitWriteObjectKind::Blob)
            .ok_or(invalid("authenticated attempt replacement blob missing"))?;
        let record = &mut state.attempts[index];
        if record.project_id != fresh.association.project_id
            || record.association_revision != fresh.association.revision
            || record.owner != update.owner()
            || record.repo != update.repo()
            || record.branch != update.branch()
            || record.old_oid != update.old_oid()
            || record.new_oid != update.new_oid()
            || record.plan_digest != intent.digest()
            || intent.path() != row.path()
            || row.local_blob_id() != Some(intent.new_blob_id())
            || row.remote_blob_id() != Some(intent.old_blob_id())
            || copy.body.as_bytes() != blob.as_bytes()
            || update.force()
            || update.create()
            || update.delete()
            || record.path_binding.as_deref()
                != Some(attempt_path_binding(&key, intent.digest(), intent.path()).as_str())
        {
            return Err(invalid(
                "authenticated attempt does not match exact reviewed intent",
            ));
        }
        record.status = SyncAttemptStatus::Uncertain;
        record.evidence = SyncAttemptEvidence::AuthenticatedTransport;
        record.revision = record
            .revision
            .checked_add(1)
            .ok_or(invalid("sync attempt revision exhausted"))?;
        record.validate()?;
        let record = SyncAttemptRecord(record.clone());
        let path = intent.path().to_owned();
        let binding = dispatch_ticket_binding(&root, &key, &record, &path)?;
        Self::save(&root, &key, state)?;
        Ok(ArmedAuthenticatedSyncAttempt {
            ticket: SyncDispatchTicket {
                record,
                path,
                binding,
            },
            intent: start.intent,
        })
    }

    /// Consume one sealed write outcome and its exact write-ahead ticket.
    /// Unknown/old/missing/different/unavailable observations never authorize
    /// retry; even report acceptance remains blocking until exact new ref is
    /// independently observed. No causal attribution to this write is claimed.
    #[cfg(feature = "authenticated-git")]
    pub(crate) fn record_authenticated_write_outcome(
        &self,
        db: &DatabaseStore,
        ticket: SyncDispatchTicket,
        outcome: crate::git_authenticated_write_transport::AuthenticatedGitWriteOutcome,
    ) -> Result<SyncAttemptRecord> {
        use crate::git_authenticated_write_transport::{
            GitWriteRefObservation as O, GitWriteReport as R,
        };
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let (mut state, key) = Self::load(&root)?;
        let (scope, _, _) = project_state(db, &key, ticket.record.project_id())?;
        if scope != ticket.record.0.database_scope
            || dispatch_ticket_binding(&root, &key, &ticket.record, &ticket.path)? != ticket.binding
        {
            return Err(invalid("authenticated attempt ticket scope mismatch"));
        }
        let attempt = state
            .attempts
            .iter_mut()
            .find(|a| *a == &ticket.record.0)
            .ok_or(invalid("authenticated attempt ticket stale or replayed"))?;
        if attempt.status != SyncAttemptStatus::Uncertain
            || attempt.evidence != SyncAttemptEvidence::AuthenticatedTransport
            || attempt.ref_observation.is_some()
            || attempt.owner != outcome.owner()
            || attempt.repo != outcome.repo()
            || attempt.branch != outcome.branch()
            || attempt.old_oid != outcome.old_oid()
            || attempt.new_oid != outcome.new_oid()
            || attempt.plan_digest != outcome.approved_digest()
            || ticket.path != outcome.path()
            || attempt.path_binding.as_deref()
                != Some(
                    attempt_path_binding(&key, outcome.approved_digest(), outcome.path()).as_str(),
                )
        {
            return Err(invalid("sealed authenticated outcome scope mismatch"));
        }
        let observation = map_ref_observation(outcome.observation());
        match (outcome.report(), outcome.observation()) {
            (R::Unknown, O::NotAttempted) => attempt.status = SyncAttemptStatus::Uncertain,
            (R::ReportedRejected, O::NotAttempted) => attempt.status = SyncAttemptStatus::Rejected,
            (R::ReportedAccepted, O::MatchesReviewedNew) => {
                attempt.status = SyncAttemptStatus::VerifiedRef;
                attempt.evidence = SyncAttemptEvidence::AuthenticatedRefVerified;
                attempt.observed_tip = Some(attempt.new_oid.clone());
            }
            (R::ReportedAccepted, other) => {
                attempt.status = SyncAttemptStatus::ReportAccepted;
                if other == O::MatchesReviewedOld {
                    attempt.observed_tip = Some(attempt.old_oid.clone());
                }
            }
            _ => {
                return Err(invalid(
                    "unsupported authenticated outcome report combination",
                ));
            }
        }
        attempt.ref_observation = Some(observation);
        attempt.revision = attempt
            .revision
            .checked_add(1)
            .ok_or(invalid("sync attempt revision exhausted"))?;
        attempt.validate()?;
        let record = SyncAttemptRecord(attempt.clone());
        Self::save(&root, &key, state)?;
        Ok(record)
    }

    /// Prepare an explicitly requested separate read-only reconciliation.
    /// Caller must authorize and perform a fresh sealed read after receiving
    /// this ticket, never use it for remote write approval or automatic retry.
    /// No network request or journal mutation occurs in this method.
    #[cfg(feature = "authenticated-git")]
    pub(crate) fn begin_authenticated_reconciliation(
        &self,
        db: &DatabaseStore,
        project_id: &str,
        sequence: u64,
        expected_revision: u64,
        path: &str,
    ) -> Result<SyncReconciliationTicket> {
        crate::memory_library::validate_source_path(path)?;
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let (state, key) = Self::load(&root)?;
        let (scope, _, _) = project_state(db, &key, project_id)?;
        let attempt = state
            .attempts
            .iter()
            .find(|a| {
                a.sequence == sequence
                    && a.project_id == project_id
                    && a.database_scope == scope
                    && a.revision == expected_revision
            })
            .ok_or(invalid("reconciliation attempt scope or revision changed"))?;
        if !matches!(
            attempt.status,
            SyncAttemptStatus::Uncertain | SyncAttemptStatus::ReportAccepted
        ) || !matches!(
            attempt.evidence,
            SyncAttemptEvidence::AuthenticatedTransport | SyncAttemptEvidence::AuthenticatedRefRead
        ) || attempt.path_binding.as_deref()
            != Some(attempt_path_binding(&key, &attempt.plan_digest, path).as_str())
        {
            return Err(invalid(
                "reconciliation requires unresolved authenticated attempt and exact path",
            ));
        }
        let record = SyncAttemptRecord(attempt.clone());
        let binding = reconciliation_ticket_binding(&root, &key, &record, path)?;
        Ok(SyncReconciliationTicket {
            record,
            path: path.to_owned(),
            binding,
        })
    }

    /// Consume exact sealed read-only ref observation. Old/different/missing
    /// or unavailable remains blocked. Only the reviewed new tip clears the
    /// uncertainty as VerifiedRef; even that is observation, not causality.
    #[cfg(feature = "authenticated-git")]
    pub(crate) fn record_authenticated_reconciliation(
        &self,
        db: &DatabaseStore,
        ticket: SyncReconciliationTicket,
        outcome: crate::git_authenticated_transport::AuthenticatedGitReconciliation,
    ) -> Result<SyncAttemptRecord> {
        use crate::git_authenticated_write_transport::GitWriteRefObservation as O;
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let (mut state, key) = Self::load(&root)?;
        let (scope, _, _) = project_state(db, &key, ticket.record.project_id())?;
        if scope != ticket.record.0.database_scope
            || reconciliation_ticket_binding(&root, &key, &ticket.record, &ticket.path)?
                != ticket.binding
        {
            return Err(invalid(
                "authenticated reconciliation ticket scope mismatch",
            ));
        }
        let attempt = state
            .attempts
            .iter_mut()
            .find(|a| *a == &ticket.record.0)
            .ok_or(invalid("authenticated reconciliation stale or replayed"))?;
        if !matches!(
            attempt.status,
            SyncAttemptStatus::Uncertain | SyncAttemptStatus::ReportAccepted
        ) || !matches!(
            attempt.evidence,
            SyncAttemptEvidence::AuthenticatedTransport | SyncAttemptEvidence::AuthenticatedRefRead
        ) || attempt.owner != outcome.owner()
            || attempt.repo != outcome.repo()
            || attempt.branch != outcome.branch()
            || attempt.old_oid != outcome.old_oid()
            || attempt.new_oid != outcome.new_oid()
            || attempt.plan_digest != outcome.approved_digest()
            || ticket.path != outcome.path()
            || attempt.path_binding.as_deref()
                != Some(
                    attempt_path_binding(&key, outcome.approved_digest(), outcome.path()).as_str(),
                )
        {
            return Err(invalid("sealed reconciliation observation scope mismatch"));
        }
        match outcome.observation() {
            O::MatchesReviewedNew => {
                attempt.status = SyncAttemptStatus::VerifiedRef;
                attempt.evidence = SyncAttemptEvidence::AuthenticatedRefVerified;
                attempt.observed_tip = Some(attempt.new_oid.clone());
            }
            O::MatchesReviewedOld => {
                attempt.evidence = SyncAttemptEvidence::AuthenticatedRefRead;
                attempt.observed_tip = Some(attempt.old_oid.clone());
            }
            O::DifferentTip | O::MissingBranch | O::Unavailable => {
                attempt.evidence = SyncAttemptEvidence::AuthenticatedRefRead;
                attempt.observed_tip = None;
            }
            O::NotAttempted => return Err(invalid("no independent reconciliation observation")),
        }
        attempt.ref_observation = Some(map_ref_observation(outcome.observation()));
        attempt.revision = attempt
            .revision
            .checked_add(1)
            .ok_or(invalid("sync attempt revision exhausted"))?;
        attempt.validate()?;
        let record = SyncAttemptRecord(attempt.clone());
        Self::save(&root, &key, state)?;
        Ok(record)
    }

    pub fn attempts(&self, db: &DatabaseStore, project_id: &str) -> Result<Vec<SyncAttemptRecord>> {
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let (state, key) = Self::load(&root)?;
        let (scope, _, _) = project_state(db, &key, project_id)?;
        if state
            .attempts
            .iter()
            .any(|a| a.project_id == project_id && a.database_scope != scope)
        {
            return Err(invalid("sync attempt database scope mismatch"));
        }
        Ok(state
            .attempts
            .into_iter()
            .rev()
            .filter(|a| a.project_id == project_id && a.database_scope == scope)
            .map(SyncAttemptRecord)
            .collect())
    }

    /// Metadata-only existing journal read for CLI inspection. It uses the
    /// same private lock and authenticated snapshot as `attempts`, but never
    /// initializes a sync key or invokes database creation/import/migration.
    /// A read lock file may be created in the explicitly selected private root.
    pub fn attempts_read_only(
        &self,
        db: &DatabaseStore,
        project_id: &str,
    ) -> Result<Vec<SyncAttemptRecord>> {
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let identity = db.existing_project_identity(project_id)?;
        let Some((state, key)) = Self::load_existing(&root)? else {
            return Ok(vec![]);
        };
        let scope = identity.scope_fingerprint(&key);
        if state
            .attempts
            .iter()
            .any(|a| a.project_id == project_id && a.database_scope != scope)
        {
            return Err(invalid("sync attempt database scope mismatch"));
        }
        if db.context_identity()? != identity {
            return Err(invalid("sync database identity changed"));
        }
        Ok(state
            .attempts
            .into_iter()
            .rev()
            .filter(|a| a.project_id == project_id && a.database_scope == scope)
            .map(SyncAttemptRecord)
            .collect())
    }

    /// Explicit cancellation of a purely local Planned record. Real transport
    /// must never allow cancellation as NotSent after possible dispatch.
    pub fn cancel_planned_attempt(
        &self,
        db: &DatabaseStore,
        project_id: &str,
        sequence: u64,
        expected: u64,
    ) -> Result<SyncAttemptRecord> {
        self.transition_attempt(db, project_id, sequence, expected, |a| {
            require_planned(a)?;
            a.status = SyncAttemptStatus::NotSent;
            Ok(())
        })
    }

    /// Explicit synthetic uncertainty. No real provider request was made and
    /// this evidence cannot be promoted to actual remote verification.
    pub fn mark_simulated_uncertainty(
        &self,
        db: &DatabaseStore,
        project_id: &str,
        sequence: u64,
        expected: u64,
    ) -> Result<SyncAttemptRecord> {
        self.transition_attempt(db, project_id, sequence, expected, |a| {
            require_planned(a)?;
            a.status = SyncAttemptStatus::Uncertain;
            a.evidence = SyncAttemptEvidence::LocalSimulation;
            Ok(())
        })
    }

    /// Parse a bounded LOCAL fixture report against the exact prepared
    /// rehearsal. Invalid/missing status remains uncertain; no raw report,
    /// rejection message, pack or credential is retained. Not remote evidence.
    #[allow(clippy::too_many_arguments)]
    pub fn record_local_rehearsal_report(
        &self,
        db: &DatabaseStore,
        project_id: &str,
        sequence: u64,
        expected: u64,
        rehearsal: &LocalReceivePackRehearsal,
        response: &[u8],
    ) -> Result<SyncAttemptRecord> {
        self.transition_attempt(db, project_id, sequence, expected, |a| {
            require_planned(a)?;
            if rehearsal.reference() != format!("refs/heads/{}", a.branch)
                || rehearsal.old_oid() != a.old_oid
                || rehearsal.new_oid() != a.new_oid
                || rehearsal.approval_digest() != a.plan_digest
            {
                return Err(invalid("local rehearsal attempt scope mismatch"));
            }
            a.status = match verify_local_receive_pack_report(rehearsal, response) {
                Ok(LocalReceivePackStatus::ReportedAccepted) => SyncAttemptStatus::ReportAccepted,
                Ok(LocalReceivePackStatus::ReportedRejected) => SyncAttemptStatus::Rejected,
                Err(_) => SyncAttemptStatus::Uncertain,
            };
            a.evidence = SyncAttemptEvidence::LocalRehearsalReport;
            Ok(())
        })
    }

    /// Explicit independent local snapshot re-observation resolves ONLY
    /// local simulated/rehearsed uncertainty; does not claim VerifiedRef.
    /// A third tip or actual public/authenticated observation cannot be
    /// interpreted as NotSent. Future real uncertainty needs sealed evidence.
    pub fn reconcile_local_attempt(
        &self,
        db: &DatabaseStore,
        project_id: &str,
        sequence: u64,
        expected: u64,
        snapshot: &VerifiedPublicGitSnapshot,
    ) -> Result<SyncAttemptRecord> {
        self.transition_attempt(db, project_id, sequence, expected, |a| {
            if !matches!(
                a.status,
                SyncAttemptStatus::Uncertain | SyncAttemptStatus::ReportAccepted
            ) || !matches!(
                a.evidence,
                SyncAttemptEvidence::LocalSimulation | SyncAttemptEvidence::LocalRehearsalReport
            ) {
                return Err(invalid("attempt is not a local unresolved rehearsal"));
            }
            let remote = SyncRemoteIdentity::from_snapshot(snapshot)?;
            if remote.is_public_fetch()
                || a.owner != remote.owner()
                || a.repo != remote.repo()
                || a.branch != remote.branch()
                || (remote.commit_id() != a.old_oid && remote.commit_id() != a.new_oid)
            {
                return Err(invalid(
                    "local reconciliation snapshot does not match exact attempted branch tips",
                ));
            }
            a.observed_tip = Some(remote.commit_id().to_owned());
            a.status = SyncAttemptStatus::NotSent; // no real network send was made
            a.evidence = SyncAttemptEvidence::LocalSnapshotReconciled;
            Ok(())
        })
    }
    fn transition_attempt(
        &self,
        db: &DatabaseStore,
        project_id: &str,
        sequence: u64,
        expected: u64,
        update: impl FnOnce(&mut AttemptRecordData) -> Result<()>,
    ) -> Result<SyncAttemptRecord> {
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let (mut state, key) = Self::load(&root)?;
        let (scope, _, _) = project_state(db, &key, project_id)?;
        let attempt = state
            .attempts
            .iter_mut()
            .find(|a| {
                a.sequence == sequence
                    && a.project_id == project_id
                    && a.database_scope == scope
                    && a.revision == expected
            })
            .ok_or(invalid("sync attempt scope or revision changed"))?;
        update(attempt)?;
        attempt.revision = attempt
            .revision
            .checked_add(1)
            .ok_or(invalid("sync attempt revision exhausted"))?;
        attempt.validate()?;
        let result = attempt.clone();
        Self::save(&root, &key, state)?;
        Ok(SyncAttemptRecord(result))
    }

    /// Records only the reviewed plan scope after all validated observations
    /// match; does not run it. No active permission survives the receipt.
    pub fn confirm_plan(
        &self,
        db: &DatabaseStore,
        review: SyncPlanReview,
        remote: &VerifiedPublicGitSnapshot,
        approved_digest: &str,
    ) -> Result<SyncPlanReceipt> {
        if approved_digest != review.digest {
            return Err(invalid("plan approval digest mismatch"));
        }
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let (mut s, key) = Self::load(&root)?;
        let fresh = plan_review(
            &root,
            &s,
            &key,
            db,
            &review.association.project_id,
            review.association.revision,
            remote,
            &review.selections,
        )?;
        if fresh.digest != review.digest
            || fresh.association != review.association
            || fresh.project_binding != review.project_binding
            || fresh.note_bindings != review.note_bindings
            || fresh.comparisons != review.comparisons
        {
            return Err(invalid("sync plan review stale"));
        }
        let receipt = SyncPlanReceipt {
            sequence: s.next_receipt,
            kind: PlanKind::LocalPlanOnly,
            project_id: fresh.association.project_id,
            database_scope: fresh.association.database_scope,
            association_revision: fresh.association.revision,
            project_revision: fresh.project_revision,
            remote_commit: fresh.association.remote.commit_id,
            public_fetch: fresh.association.remote.public_fetch,
            note_ids: fresh.note_ids,
            digest: fresh.digest,
            comparison_counts: Some(SyncComparisonCounts::from_rows(&fresh.comparisons)),
        };
        if let Some(old) = s.receipts.iter().find(|r| r.digest == receipt.digest) {
            let mut expected = receipt.clone();
            expected.sequence = old.sequence;
            if *old != expected {
                return Err(RescueError::Integrity);
            }
            return Ok(old.clone());
        }
        s.next_receipt = s
            .next_receipt
            .checked_add(1)
            .ok_or(invalid("sync receipt sequence exhausted"))?;
        if s.receipts.len() == MAX_SYNC_RECEIPTS {
            s.receipts.remove(0);
        }
        s.receipts.push(receipt.clone());
        Self::save(&root, &key, s)?;
        Ok(receipt)
    }
    pub fn receipts(&self, db: &DatabaseStore, project_id: &str) -> Result<Vec<SyncPlanReceipt>> {
        let root = self.root()?;
        let _lock = Self::lock(&root)?;
        let (s, key) = Self::load(&root)?;
        let (scope, _, _) = project_state(db, &key, project_id)?;
        if s.associations
            .iter()
            .any(|a| a.project_id == project_id && a.database_scope != scope)
        {
            return Err(invalid("sync database scope mismatch"));
        }
        Ok(s.receipts
            .into_iter()
            .rev()
            .filter(|r| r.project_id == project_id && r.database_scope == scope)
            .collect())
    }
}
fn project_state(db: &DatabaseStore, key: &Key, id: &str) -> Result<(String, u64, String)> {
    validate_id(id)?;
    let identity = db.context_identity()?;
    let project = db.load(id)?;
    if db.context_identity()? != identity {
        return Err(invalid("sync database identity changed"));
    }
    Ok((
        identity.scope_fingerprint(key),
        project.revision(),
        mac(
            key,
            b"agent-rescue/sync-project/v1\0",
            &[&crate::encode_project(&project)?],
        ),
    ))
}
fn note_binding(key: &Key, note: &LibraryNote) -> Result<String> {
    Ok(mac(
        key,
        b"agent-rescue/sync-selected-copy/v1\0",
        &[&serde_json::to_vec(note)?],
    ))
}
#[allow(clippy::too_many_arguments)]
fn association_review(
    root: &Path,
    s: &Snapshot,
    key: &Key,
    db: &DatabaseStore,
    id: &str,
    anchor: u64,
    remote: &VerifiedPublicGitSnapshot,
    expected: Option<u64>,
) -> Result<AssociationReview> {
    let (scope, rev, project_binding) = project_state(db, key, id)?;
    let existing = s.associations.iter().find(|a| a.project_id == id);
    if existing.map(|a| a.revision) != expected
        || existing.is_some_and(|a| a.database_scope != scope)
    {
        return Err(invalid("association revision or database scope changed"));
    }
    let (_, notes) = MemoryLibrary::new(root).context_notes(id, &[anchor])?;
    let note = &notes[0];
    if !note.provider_verified() {
        return Err(invalid("anchor must be verified local provider copy"));
    }
    if project_state(db, key, id)? != (scope.clone(), rev, project_binding.clone()) {
        return Err(invalid("project changed during association review"));
    }
    let association = VaultSyncAssociation {
        project_id: id.into(),
        revision: s.next_association,
        anchor_note_id: anchor,
        remote: SyncRemoteIdentity::from_snapshot(remote)?,
        database_scope: scope,
        anchor_binding: note_binding(key, note)?,
    };
    let preview = serde_json::to_string_pretty(&serde_json::json!({
        "kind":"user_asserted_local_vault_association_only", "project_id":id,
        "association_revision":association.revision, "anchor_note_id":anchor,
        "remote":association.remote, "warning":"Not proof of vault linkage, remote freshness, or upload authority."
    }))?;
    let digest = mac(
        key,
        b"agent-rescue/sync-association-review/v1\0",
        &[
            root_scope(root, key)?.as_bytes(),
            &serde_json::to_vec(&association)?,
            project_binding.as_bytes(),
            preview.as_bytes(),
        ],
    );
    Ok(AssociationReview {
        association,
        expected,
        project_binding,
        preview,
        digest,
    })
}
#[allow(clippy::too_many_arguments)]
fn plan_review(
    root: &Path,
    s: &Snapshot,
    key: &Key,
    db: &DatabaseStore,
    id: &str,
    revision: u64,
    remote: &VerifiedPublicGitSnapshot,
    selections: &[SyncPlanSelection],
) -> Result<SyncPlanReview> {
    if selections.is_empty() || selections.len() > MAX_SYNC_PLAN_NOTES {
        return Err(invalid("select one to eight sync comparison observations"));
    }
    let association = s
        .associations
        .iter()
        .find(|a| a.project_id == id && a.revision == revision)
        .ok_or(invalid("sync association revision changed"))?
        .clone();
    let (scope, project_revision, project_binding) = project_state(db, key, id)?;
    if association.database_scope != scope
        || association.remote != SyncRemoteIdentity::from_snapshot(remote)?
    {
        return Err(invalid("sync source scope or reviewed snapshot changed"));
    }
    // One atomic bounded local catalog read. The absence of a copy here is
    // never proof of absence in the original device vault.
    let (_, notes) = MemoryLibrary::new(root).project_notes_snapshot(id)?;
    let anchor = notes
        .iter()
        .find(|n| n.id == association.anchor_note_id)
        .ok_or(invalid("sync anchor unavailable"))?;
    if !anchor.provider_verified() || note_binding(key, anchor)? != association.anchor_binding {
        return Err(invalid("sync anchor changed; re-associate"));
    }
    let mut paths = BTreeSet::new();
    let mut note_ids = Vec::new();
    let mut note_bindings = Vec::new();
    let mut comparisons = Vec::new();
    let snapshot = remote.snapshot();
    for selection in selections {
        let (path, local) = match selection {
            SyncPlanSelection::LocalCopy(note_id) => {
                let note = notes
                    .iter()
                    .find(|n| n.id == *note_id)
                    .ok_or(invalid("sync copy unavailable"))?;
                let path = note
                    .source_path
                    .as_deref()
                    .ok_or(invalid("sync copy missing path"))?;
                if !note.same_provider_vault(anchor) {
                    return Err(invalid("sync copies must share anchor vault"));
                }
                note_ids.push(note.id);
                note_bindings.push(note_binding(key, note)?);
                (path, Some(note))
            }
            SyncPlanSelection::RemotePath(path) => {
                crate::memory_library::validate_source_path(path)?;
                (path.as_str(), None)
            }
        };
        if !paths.insert(path) {
            return Err(invalid("duplicate exact sync comparison path"));
        }
        let remote_note = snapshot
            .markdown()
            .binary_search_by(|entry| entry.path().cmp(path))
            .ok()
            .map(|index| &snapshot.markdown()[index]);
        let remote_blob_id = remote_note.map(|entry| entry.object_id().to_owned());
        let remote_byte_count = remote_note.map(|entry| entry.byte_count());
        let excluded = snapshot.is_excluded_markdown_path(path);
        let (kind, local_note_id, local_blob_id, local_byte_count) = if let Some(note) = local {
            let body = note.body.as_bytes();
            let mut hash = gix_hash::hasher(gix_hash::Kind::Sha1);
            hash.update(format!("blob {}\0", body.len()).as_bytes());
            hash.update(body);
            let local_id = hash
                .try_finalize()
                .map_err(|_| invalid("sync copy object hash failed"))?
                .to_string();
            let kind = if let Some(remote_id) = &remote_blob_id {
                if *remote_id == local_id {
                    SyncNoteChangeKind::Identical
                } else {
                    SyncNoteChangeKind::Different
                }
            } else if excluded {
                SyncNoteChangeKind::UnknownRemoteIneligible
            } else {
                SyncNoteChangeKind::LocalCopyOnly
            };
            (kind, Some(note.id), Some(local_id), Some(body.len()))
        } else {
            // Detect known copies in the asserted vault at this exact path.
            // Do not implicitly choose among them; bind presence/metadata so
            // a newly linked, removed or changed copy invalidates the review.
            let mut has_unselected = false;
            for note in &notes {
                if note.source_path.as_deref() == Some(path) && note.same_provider_vault(anchor) {
                    has_unselected = true;
                    note_bindings.push(note_binding(key, note)?);
                }
            }
            let kind = if has_unselected {
                SyncNoteChangeKind::UnknownLocalUnselected
            } else if excluded {
                SyncNoteChangeKind::UnknownRemoteIneligible
            } else if remote_note.is_some() {
                SyncNoteChangeKind::RemoteSnapshotOnly
            } else {
                SyncNoteChangeKind::MissingFromObservations
            };
            (kind, None, None, None)
        };
        comparisons.push(SyncNoteComparison {
            path: path.to_owned(),
            kind,
            local_note_id,
            local_blob_id,
            local_byte_count,
            remote_blob_id,
            remote_byte_count,
        });
    }
    comparisons.sort_by(|a, b| a.path.cmp(&b.path));
    note_ids.sort_unstable();
    note_bindings.sort_unstable();
    if project_state(db, key, id)? != (scope, project_revision, project_binding.clone()) {
        return Err(invalid("project changed during sync plan review"));
    }
    let preview = serde_json::to_string_pretty(&serde_json::json!({
        "kind":"local_plan_only","project_id":id,"association_revision":revision,
        "project_revision":project_revision,"remote":association.remote,
        "comparisons":comparisons,"warning":"Historical verified Git tree versus explicitly selected private project copies. Only/missing describes these observations, never live source absence, deletion, ancestry, or permission to write. Unselected local copies and ineligible remote paths are unknown. No source changes, synchronization, or upload."
    }))?;
    let digest = mac(
        key,
        b"agent-rescue/sync-plan-review/v2\0",
        &[
            root_scope(root, key)?.as_bytes(),
            &serde_json::to_vec(&association)?,
            project_binding.as_bytes(),
            &serde_json::to_vec(&note_bindings)?,
            preview.as_bytes(),
        ],
    );
    Ok(SyncPlanReview {
        association,
        project_revision,
        project_binding,
        note_ids,
        selections: selections.to_vec(),
        comparisons,
        note_bindings,
        preview,
        digest,
    })
}
fn attempt_path_binding(key: &Key, plan_digest: &str, path: &str) -> String {
    mac(
        key,
        b"agent-rescue/sync-attempt-path/v1\0",
        &[plan_digest.as_bytes(), path.as_bytes()],
    )
}
#[cfg(feature = "authenticated-git")]
fn dispatch_ticket_binding(
    root: &Path,
    key: &Key,
    record: &SyncAttemptRecord,
    path: &str,
) -> Result<String> {
    Ok(mac(
        key,
        b"agent-rescue/sync-dispatch-ticket/v1\0",
        &[
            root_scope(root, key)?.as_bytes(),
            &serde_json::to_vec(&record.0)?,
            path.as_bytes(),
        ],
    ))
}
#[cfg(feature = "authenticated-git")]
fn reconciliation_ticket_binding(
    root: &Path,
    key: &Key,
    record: &SyncAttemptRecord,
    path: &str,
) -> Result<String> {
    Ok(mac(
        key,
        b"agent-rescue/sync-reconciliation-ticket/v1\0",
        &[
            root_scope(root, key)?.as_bytes(),
            &serde_json::to_vec(&record.0)?,
            path.as_bytes(),
        ],
    ))
}
#[cfg(feature = "authenticated-git")]
fn map_ref_observation(
    value: crate::git_authenticated_write_transport::GitWriteRefObservation,
) -> SyncRefObservation {
    use crate::git_authenticated_write_transport::GitWriteRefObservation as O;
    match value {
        O::NotAttempted => SyncRefObservation::NotAttempted,
        O::MatchesReviewedNew => SyncRefObservation::MatchesReviewedNew,
        O::MatchesReviewedOld => SyncRefObservation::MatchesReviewedOld,
        O::DifferentTip => SyncRefObservation::DifferentTip,
        O::MissingBranch => SyncRefObservation::MissingBranch,
        O::Unavailable => SyncRefObservation::Unavailable,
    }
}
fn require_planned(attempt: &AttemptRecordData) -> Result<()> {
    if attempt.status != SyncAttemptStatus::Planned
        || attempt.evidence != SyncAttemptEvidence::LocalPlan
    {
        return Err(invalid("sync attempt is not a local unstarted plan"));
    }
    Ok(())
}
fn ensure_branch_available(state: &Snapshot, remote: &SyncRemoteIdentity) -> Result<()> {
    if state.attempts.iter().any(|a| {
        a.matches_branch(remote)
            && (a.blocking()
                || a.status == SyncAttemptStatus::VerifiedRef && a.old_oid == remote.commit_id())
    }) {
        return Err(invalid(
            "remote branch has unresolved sync attempt; reconcile before another mutation intent",
        ));
    }
    Ok(())
}

fn confirm_draft(
    root: &Path,
    state: &Snapshot,
    key: &Key,
    db: &DatabaseStore,
    draft: SyncReplacementDraft,
    remote: &VerifiedPublicGitSnapshot,
    approved_digest: &str,
) -> Result<ApprovedGitWriteIntent> {
    if approved_digest != draft.digest {
        return Err(invalid("replacement draft approval digest mismatch"));
    }
    let scope = plan_review(
        root,
        state,
        key,
        db,
        &draft.scope.association.project_id,
        draft.scope.association.revision,
        remote,
        &draft.scope.selections,
    )?;
    if scope.digest != draft.scope.digest
        || scope.association != draft.scope.association
        || scope.project_binding != draft.scope.project_binding
        || scope.note_bindings != draft.scope.note_bindings
        || scope.comparisons != draft.scope.comparisons
        || draft_binding(root, key, &scope, &draft.plan, &draft.preview)? != draft.digest
    {
        return Err(invalid("replacement draft stale"));
    }
    ensure_branch_available(state, &scope.association.remote)?;
    let row = replacement_row(&scope)?;
    let copy = replacement_copy(root, key, db, &scope)?;
    if copy.body != draft.plan.replacement_body()
        || row.path() != draft.plan.path()
        || row.remote_blob_id() != Some(draft.plan.old_blob_id())
        || row.local_blob_id() != Some(draft.plan.new_blob_id())
        || scope.association.remote.tree_id() != draft.plan.root_before()
    {
        return Err(invalid("replacement draft copy changed"));
    }
    // This lease denotes the same immutable historical snapshot only.
    let source = remote.source();
    let plan_digest = draft.plan.digest().to_owned();
    Ok(draft.plan.confirm(
        &plan_digest,
        GitWriteLease {
            owner: source.owner(),
            repo: source.repo(),
            branch: source.branch(),
            observed_tip: source.commit_id(),
        },
    )?)
}

fn replacement_row(scope: &SyncPlanReview) -> Result<&SyncNoteComparison> {
    match scope.comparisons.as_slice() {
        [row]
            if row.kind() == SyncNoteChangeKind::Different
                && row.local_note_id().is_some()
                && row.remote_blob_id().is_some()
                && row.local_blob_id().is_some() =>
        {
            Ok(row)
        }
        _ => Err(invalid(
            "replacement requires one different existing eligible same-path note",
        )),
    }
}

fn replacement_copy(
    root: &Path,
    key: &Key,
    db: &DatabaseStore,
    scope: &SyncPlanReview,
) -> Result<LibraryNote> {
    let row = replacement_row(scope)?;
    let id = row
        .local_note_id()
        .ok_or(invalid("selected replacement note missing"))?;
    let (_, notes) =
        MemoryLibrary::new(root).project_notes_snapshot(&scope.association.project_id)?;
    let anchor = notes
        .iter()
        .find(|n| n.id == scope.association.anchor_note_id)
        .ok_or(invalid("replacement anchor unavailable"))?;
    let copy = notes
        .iter()
        .find(|n| n.id == id)
        .ok_or(invalid("replacement copy unavailable"))?;
    if !anchor.provider_verified()
        || note_binding(key, anchor)? != scope.association.anchor_binding
        || !copy.same_provider_vault(anchor)
        || copy.source_path.as_deref() != Some(row.path())
        || scope.note_bindings.as_slice() != [note_binding(key, copy)?]
    {
        return Err(invalid("replacement selected copy or anchor changed"));
    }
    // A different label folding to the selected path is an ambiguous local
    // observation. Scope-only comparisons may show both, but don't draft a
    // replacement from an ambiguous observation. Never infer a case rename.
    let folded = row.path().to_lowercase();
    if notes.iter().any(|n| {
        n.same_provider_vault(anchor)
            && n.source_path
                .as_deref()
                .is_some_and(|p| p != row.path() && p.to_lowercase() == folded)
    }) {
        return Err(invalid("ambiguous case-folded replacement copy path"));
    }
    if project_state(db, key, &scope.association.project_id)?
        != (
            scope.association.database_scope.clone(),
            scope.project_revision,
            scope.project_binding.clone(),
        )
    {
        return Err(invalid("project changed during replacement review"));
    }
    Ok(copy.clone())
}

fn draft_binding(
    root: &Path,
    key: &Key,
    scope: &SyncPlanReview,
    plan: &GitNoteWritePlan,
    preview: &str,
) -> Result<String> {
    Ok(mac(
        key,
        b"agent-rescue/sync-replacement-review/v1\0",
        &[
            root_scope(root, key)?.as_bytes(),
            scope.digest.as_bytes(),
            plan.digest().as_bytes(),
            preview.as_bytes(),
        ],
    ))
}

/// Reversible plain-text display for private note and commit review. The
/// original body/metadata are held only in the inert Git objects.
fn escaped_review(body: &str) -> String {
    let mut display = String::with_capacity(body.len());
    for c in body.chars() {
        if c == '\\' {
            display.push_str("\\\\");
        } else if c != '\n'
            && (c.is_control()
                || matches!(c,
            '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' |
            '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' |
            '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}'))
        {
            write!(&mut display, "\\u{{{:x}}}", c as u32).expect("writing to String cannot fail");
        } else {
            display.push(c);
        }
    }
    display
}

fn check_links(file: &File, private: bool) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = file.metadata()?;
        if meta.nlink() != 1 || private && meta.mode() & 0o077 != 0 {
            return Err(invalid("unsafe private sync state file"));
        }
    }
    #[cfg(not(unix))]
    let _ = (file, private);
    Ok(())
}
fn root_scope(root: &Path, key: &Key) -> Result<String> {
    let metadata = fs::metadata(root)?;
    let path = root.as_os_str().as_encoded_bytes();
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(mac(
            key,
            b"agent-rescue/sync-library-scope/v1\0",
            &[
                path,
                &metadata.dev().to_le_bytes(),
                &metadata.ino().to_le_bytes(),
            ],
        ))
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        Ok(mac(key, b"agent-rescue/sync-library-scope/v1\0", &[path]))
    }
}
fn binding(root: &Path, key: &Key, snapshot: &Snapshot) -> Result<String> {
    Ok(mac(
        key,
        b"agent-rescue/sync-state-store/v1\0",
        &[
            root_scope(root, key)?.as_bytes(),
            &serde_json::to_vec(snapshot)?,
        ],
    ))
}
fn read_key(root: &Path) -> Result<Key> {
    let file = open_regular(OpenOptions::new().read(true), &root.join(KEY))?;
    check_links(&file, true)?;
    if file.metadata()?.len() != 32 {
        return Err(invalid("invalid sync state key"));
    }
    let mut bytes = vec![];
    file.take(33).read_to_end(&mut bytes)?;
    bytes
        .try_into()
        .map_err(|_| invalid("invalid sync state key"))
}
fn create_or_read_key(root: &Path) -> Result<Key> {
    match read_key(root) {
        Ok(k) => Ok(k),
        Err(RescueError::Io(e)) if e.kind() == io::ErrorKind::NotFound => {
            let mut key = [0; 32];
            getrandom::fill(&mut key).map_err(|_| invalid("sync key generation failed"))?;
            let mut f = tempfile::NamedTempFile::new_in(root)?;
            f.write_all(&key)?;
            f.as_file().sync_all()?;
            f.persist_noclobber(root.join(KEY)).map_err(|e| e.error)?;
            #[cfg(unix)]
            File::open(root)?.sync_all()?;
            Ok(key)
        }
        Err(e) => Err(e),
    }
}

#[cfg(all(test, feature = "authenticated-git"))]
mod authenticated_journal_tests {
    use super::*;
    use crate::{
        Project,
        git_authenticated_write_transport::{
            GitWriteRefObservation as O, GitWriteReport as R, journal_fixture_outcome,
        },
        git_fetch::{decode_fetch_pack, prepare_branch_fetch, verify_fetch_envelope},
        git_remote::parse_advertisement,
    };
    fn fixture_remote() -> VerifiedPublicGitSnapshot {
        let refs = parse_advertisement(include_bytes!(
            "../tests/fixtures/upload-pack/advertisement.bin"
        ))
        .unwrap();
        let request = prepare_branch_fetch(&refs, "main").unwrap();
        let pack = decode_fetch_pack(
            &request,
            &verify_fetch_envelope(
                &request,
                include_bytes!("../tests/fixtures/upload-pack/response.bin"),
            )
            .unwrap(),
        )
        .unwrap();
        VerifiedPublicGitSnapshot::from_local_snapshot(
            pack,
            "owner",
            "repo",
            "main",
            request.object_id(),
        )
        .unwrap()
    }
    fn fixture() -> (tempfile::TempDir, u64, u64) {
        let dir = tempfile::tempdir().unwrap();
        let db = DatabaseStore::new(dir.path());
        db.save(&Project::new("proj", "Project").unwrap(), None)
            .unwrap();
        let lib = MemoryLibrary::new(dir.path());
        let review = lib
            .prepare_provider_import(
                "com.example.docs",
                "opaque-root",
                "note-doc",
                "Note.md",
                b"private test replacement",
            )
            .unwrap();
        let id = lib.commit_provider_import(review).unwrap().0;
        lib.set_project_link(id, "proj", false, true).unwrap();
        let remote = fixture_remote();
        let store = SyncStateStore::new(dir.path());
        let review = store
            .prepare_association(&db, "proj", id, &remote, None)
            .unwrap();
        let digest = review.digest().to_owned();
        let assoc = store
            .confirm_association(&db, review, &remote, &digest)
            .unwrap();
        (dir, id, assoc.revision())
    }
    fn start(
        store: &SyncStateStore,
        db: &DatabaseStore,
        id: u64,
        revision: u64,
        remote: &VerifiedPublicGitSnapshot,
    ) -> JournaledSyncIntent {
        let commit_review = GitCommitReview {
            author_name: "Fixture",
            author_email: "fixture@example.invalid",
            unix_seconds: 1234,
            timezone: "+0000",
            message: "fixture",
        };
        let draft = store
            .prepare_replacement_draft(db, "proj", revision, remote, id, &commit_review)
            .unwrap();
        let digest = draft.digest().to_owned();
        store
            .confirm_replacement_attempt(db, draft, remote, &digest)
            .unwrap()
    }
    #[test]
    fn authenticated_outcomes_are_sealed_scope_checked_and_conservative() {
        for (report, observation, expected) in [
            (R::Unknown, O::NotAttempted, SyncAttemptStatus::Uncertain),
            (
                R::ReportedRejected,
                O::NotAttempted,
                SyncAttemptStatus::Rejected,
            ),
            (
                R::ReportedAccepted,
                O::MatchesReviewedNew,
                SyncAttemptStatus::VerifiedRef,
            ),
            (
                R::ReportedAccepted,
                O::MatchesReviewedOld,
                SyncAttemptStatus::ReportAccepted,
            ),
            (
                R::ReportedAccepted,
                O::DifferentTip,
                SyncAttemptStatus::ReportAccepted,
            ),
            (
                R::ReportedAccepted,
                O::MissingBranch,
                SyncAttemptStatus::ReportAccepted,
            ),
            (
                R::ReportedAccepted,
                O::Unavailable,
                SyncAttemptStatus::ReportAccepted,
            ),
        ] {
            let (dir, id, revision) = fixture();
            let db = DatabaseStore::new(dir.path());
            let store = SyncStateStore::new(dir.path());
            let remote = fixture_remote();
            let start = start(&store, &db, id, revision, &remote);
            let armed = store
                .begin_authenticated_attempt(&db, start, &remote)
                .unwrap();
            let seq = armed.record().sequence();
            let rev = armed.record().revision();
            assert_eq!(armed.record().status(), SyncAttemptStatus::Uncertain);
            assert!(store.cancel_planned_attempt(&db, "proj", seq, rev).is_err());
            let (ticket, intent) = armed.into_parts();
            let outcome = journal_fixture_outcome(&intent, report, observation);
            let result = store
                .record_authenticated_write_outcome(&db, ticket, outcome)
                .unwrap();
            assert_eq!(result.status(), expected);
            let reopened = SyncStateStore::new(dir.path());
            let historical = reopened.attempts_read_only(&db, "proj").unwrap().remove(0);
            assert_eq!(historical.status(), expected);
            assert_eq!(
                historical.ref_observation(),
                Some(map_ref_observation(observation))
            );
            assert_eq!(historical.evidence(), result.evidence());
            assert_eq!(historical.observed_tip(), result.observed_tip());
            assert_eq!(historical.revision(), result.revision());
            if expected == SyncAttemptStatus::Uncertain
                || expected == SyncAttemptStatus::ReportAccepted
                || expected == SyncAttemptStatus::VerifiedRef
            {
                let commit = GitCommitReview {
                    author_name: "Fixture",
                    author_email: "fixture@example.invalid",
                    unix_seconds: 1235,
                    timezone: "+0000",
                    message: "another fixture",
                };
                assert!(
                    reopened
                        .prepare_replacement_draft(&db, "proj", revision, &remote, id, &commit)
                        .is_err()
                );
            }
            let raw = std::fs::read_to_string(dir.path().join(STATE)).unwrap();
            for secret in [
                "private test replacement",
                "Note.md",
                "fixture@example.invalid",
                "opaque-root",
            ] {
                assert!(!raw.contains(secret));
            }
        }
    }
    #[test]
    fn armed_ticket_cannot_cross_store_or_use_stale_cancelled_plan() {
        let (dir, id, revision) = fixture();
        let db = DatabaseStore::new(dir.path());
        let store = SyncStateStore::new(dir.path());
        let remote = fixture_remote();
        let initial = start(&store, &db, id, revision, &remote);
        let seq = initial.record().sequence();
        let rev = initial.record().revision();
        store.cancel_planned_attempt(&db, "proj", seq, rev).unwrap();
        assert!(
            store
                .begin_authenticated_attempt(&db, initial, &remote)
                .is_err()
        );
        let (dir, id, revision) = fixture();
        let db = DatabaseStore::new(dir.path());
        let store = SyncStateStore::new(dir.path());
        let remote = fixture_remote();
        let armed = store
            .begin_authenticated_attempt(&db, start(&store, &db, id, revision, &remote), &remote)
            .unwrap();
        let (ticket, intent) = armed.into_parts();
        let outcome = journal_fixture_outcome(&intent, R::ReportedAccepted, O::MatchesReviewedNew);
        let (other, _, _) = fixture();
        let other = SyncStateStore::new(other.path());
        assert!(
            other
                .record_authenticated_write_outcome(&db, ticket, outcome)
                .is_err()
        );
        assert_eq!(
            store.attempts(&db, "proj").unwrap()[0].status(),
            SyncAttemptStatus::Uncertain
        );
    }
    #[test]
    fn separate_authenticated_reconciliation_new_tip_only_unblocks() {
        use crate::git_authenticated_transport::journal_fixture_reconciliation;
        let (dir, id, revision) = fixture();
        let db = DatabaseStore::new(dir.path());
        let store = SyncStateStore::new(dir.path());
        let remote = fixture_remote();
        let armed = store
            .begin_authenticated_attempt(&db, start(&store, &db, id, revision, &remote), &remote)
            .unwrap();
        let (ticket, intent) = armed.into_parts();
        let unknown = journal_fixture_outcome(&intent, R::Unknown, O::NotAttempted);
        let uncertain = store
            .record_authenticated_write_outcome(&db, ticket, unknown)
            .unwrap();
        let seq = uncertain.sequence();
        let rev = uncertain.revision();
        assert!(
            store
                .begin_authenticated_reconciliation(&db, "proj", seq, rev, "Wrong.md")
                .is_err()
        );
        let stale = store
            .begin_authenticated_reconciliation(&db, "proj", seq, rev, "Note.md")
            .unwrap();
        let ticket = store
            .begin_authenticated_reconciliation(&db, "proj", seq, rev, "Note.md")
            .unwrap();
        assert_eq!(
            ticket.read_scope().reviewed_new_oid,
            intent.intent().new_oid()
        );
        let old = journal_fixture_reconciliation(&intent, O::MatchesReviewedOld);
        let record = store
            .record_authenticated_reconciliation(&db, ticket, old)
            .unwrap();
        assert_eq!(record.status(), SyncAttemptStatus::Uncertain);
        assert_eq!(record.evidence(), SyncAttemptEvidence::AuthenticatedRefRead);
        assert_eq!(record.observed_tip(), Some(intent.intent().old_oid()));
        let new = journal_fixture_reconciliation(&intent, O::MatchesReviewedNew);
        assert!(
            store
                .record_authenticated_reconciliation(&db, stale, new)
                .is_err()
        );
        let ticket = store
            .begin_authenticated_reconciliation(&db, "proj", seq, record.revision(), "Note.md")
            .unwrap();
        let new = journal_fixture_reconciliation(&intent, O::MatchesReviewedNew);
        let verified = store
            .record_authenticated_reconciliation(&db, ticket, new)
            .unwrap();
        assert_eq!(verified.status(), SyncAttemptStatus::VerifiedRef);
        assert_eq!(verified.observed_tip(), Some(intent.intent().new_oid()));
        assert!(
            store
                .begin_authenticated_reconciliation(
                    &db,
                    "proj",
                    seq,
                    verified.revision(),
                    "Note.md"
                )
                .is_err()
        );
    }
    #[test]
    fn write_ahead_rechecks_local_copy_before_arming() {
        let (dir, id, revision) = fixture();
        let db = DatabaseStore::new(dir.path());
        let store = SyncStateStore::new(dir.path());
        let remote = fixture_remote();
        let start = start(&store, &db, id, revision, &remote);
        MemoryLibrary::new(dir.path())
            .set_project_link(id, "proj", true, false)
            .unwrap();
        assert!(
            store
                .begin_authenticated_attempt(&db, start, &remote)
                .is_err()
        );
        assert_eq!(
            store.attempts(&db, "proj").unwrap()[0].status(),
            SyncAttemptStatus::Planned
        );
    }
    #[test]
    fn mismatched_sealed_outcome_cannot_resolve_an_armed_attempt() {
        let (dir, id, revision) = fixture();
        let db = DatabaseStore::new(dir.path());
        let store = SyncStateStore::new(dir.path());
        let remote = fixture_remote();
        let armed = store
            .begin_authenticated_attempt(&db, start(&store, &db, id, revision, &remote), &remote)
            .unwrap();
        let (ticket, _intent) = armed.into_parts();
        let (other, id, revision) = fixture();
        let other_db = DatabaseStore::new(other.path());
        let other_store = SyncStateStore::new(other.path());
        let commit = GitCommitReview {
            author_name: "Fixture",
            author_email: "fixture@example.invalid",
            unix_seconds: 1235,
            timezone: "+0000",
            message: "different fixture",
        };
        let draft = other_store
            .prepare_replacement_draft(&other_db, "proj", revision, &remote, id, &commit)
            .unwrap();
        let digest = draft.digest().to_owned();
        let different = other_store
            .confirm_replacement_draft(&other_db, draft, &remote, &digest)
            .unwrap();
        let outcome =
            journal_fixture_outcome(&different, R::ReportedAccepted, O::MatchesReviewedNew);
        assert!(
            store
                .record_authenticated_write_outcome(&db, ticket, outcome)
                .is_err()
        );
        assert_eq!(
            store.attempts(&db, "proj").unwrap()[0].status(),
            SyncAttemptStatus::Uncertain
        );
    }
    #[test]
    fn lost_dispatch_ticket_remains_blocked_and_separate_read_can_observe_new() {
        use crate::git_authenticated_transport::journal_fixture_reconciliation;
        let (dir, id, revision) = fixture();
        let db = DatabaseStore::new(dir.path());
        let store = SyncStateStore::new(dir.path());
        let remote = fixture_remote();
        let armed = store
            .begin_authenticated_attempt(&db, start(&store, &db, id, revision, &remote), &remote)
            .unwrap();
        let seq = armed.record().sequence();
        let rev = armed.record().revision();
        let (ticket, intent) = armed.into_parts();
        drop(ticket);
        let reopened = SyncStateStore::new(dir.path());
        assert_eq!(
            reopened.attempts(&db, "proj").unwrap()[0].status(),
            SyncAttemptStatus::Uncertain
        );
        let read = reopened
            .begin_authenticated_reconciliation(&db, "proj", seq, rev, "Note.md")
            .unwrap();
        let unavailable = journal_fixture_reconciliation(&intent, O::Unavailable);
        let still = reopened
            .record_authenticated_reconciliation(&db, read, unavailable)
            .unwrap();
        assert_eq!(still.status(), SyncAttemptStatus::Uncertain);
        let read = reopened
            .begin_authenticated_reconciliation(&db, "proj", seq, still.revision(), "Note.md")
            .unwrap();
        let new = journal_fixture_reconciliation(&intent, O::MatchesReviewedNew);
        assert_eq!(
            reopened
                .record_authenticated_reconciliation(&db, read, new)
                .unwrap()
                .status(),
            SyncAttemptStatus::VerifiedRef
        );
    }
}
