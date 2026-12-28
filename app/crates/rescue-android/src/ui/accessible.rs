//! Rust-owned native presentation, independent of JNI for host workflow tests.
//! Java translates this flat view description to standard Android widgets.
use super::*;
use rescue_core::{
    dashboard,
    preferences::{PreferencesStore, ThemePreference, UiPreferences},
};
use std::path::PathBuf;

#[path = "collaboration_view.rs"]
mod collaboration_view;
use collaboration_view::{CollaborationCommand, LocalCollaboration};
#[path = "external_coordination_view.rs"]
mod external_coordination_view;
use external_coordination_view::{ExternalCoordinationCommand, ExternalCoordinationView};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Projects,
    AgentChat,
    TaskChannel,
    ChatCompose,
    TaskCompose,
    ExternalCoordination,
    BridgeImport,
    BridgeReview,
    Memory,
    SyncReadiness,
    AuthTarget,
    AuthReview,
    AuthEntry,
    AuthRefsResult,
    // Shared presentation/back-navigation matches still name these states;
    // only the opt-in authenticated transport may construct them.
    #[cfg_attr(not(feature = "authenticated-git"), allow(dead_code))]
    AuthTreeResult,
    #[cfg_attr(not(feature = "authenticated-git"), allow(dead_code))]
    AuthNoteReview,
    #[cfg_attr(not(feature = "authenticated-git"), allow(dead_code))]
    AuthNoteReviewed,
    AuthNoteKeepReview,
    // Only the opt-in credentialed consent command creates this result;
    // default builds can read existing restricted notes, never keep a new one.
    #[cfg_attr(not(feature = "authenticated-git"), allow(dead_code))]
    AuthNoteKept,
    Notes,
    GitSnapshot,
    RemoteRefs,
    RemoteTreeReview,
    RemoteTreeWaiting,
    RemoteTreeResult,
    HistoricalCheckoutReview,
    CheckoutConsent,
    CheckoutPending,
    CheckoutResult,
    CheckoutHistory,
    AssociationAnchor,
    AssociationReview,
    AssociationSaved,
    PlanSelect,
    PlanReview,
    PlanSaved,
    PlanHistory,
    ReplacementDetails,
    ReplacementReview,
    ReplacementPlanned,
    AttemptJournal,
    AttemptCancelReview,
    GitNoteRequest,
    GitNoteWaiting,
    GitNoteReview,
    GitNoteApproved,
    ImportPath,
    VaultSourcePath,
    VaultSourceWaiting,
    VaultSourceReview,
    Note,
    Relationships,
    ComparePicker,
    CompareResult,
    RemoveNote,
    ExportReview,
    PrivateNoteExport,
    ReconcileLabel,
    ReconcileSelect,
    ReconcileResult,
    ContextSelect,
    ContextReview,
    ContextApproved,
    ContextHistory,
    Recovery,
    Dependencies,
    Assignment,
    Handoff,
    CheckpointSummary,
    CheckpointNext,
    CheckpointHistory,
    Main,
    Settings,
    NewProject,
    NewTask,
    NewAgent,
    ProviderReadiness,
    BackendRelayReadiness,
    RelayScopeRehearsal,
    RelayConnectionReview,
    RelayPairingReview,
    #[cfg(feature = "relay-pairing-client")]
    RelayPairingMetadataSelection,
    #[cfg(feature = "relay-pairing-client")]
    RelayPairingFingerprint,
    #[cfg(feature = "relay-pairing-client")]
    RelayPairingCode,
    #[cfg(feature = "relay-pairing-client")]
    RelayPairingObservation,
    #[cfg(feature = "relay-pairing-client")]
    RelayPairedCatalogReview,
    #[cfg(feature = "relay-catalog-client")]
    RelayCatalogObservation,
    ProviderRegistration,
    ProviderProfileKind,
    ProviderProfileRegistration,
    ProviderProfileRemoval,
    RenameTask,
    Progress,
}

#[derive(Clone, Debug)]
enum Command {
    Collaboration(CollaborationCommand),
    ExternalCoordination(ExternalCoordinationCommand),
    OpenProject(String),
    SearchHistory,
    RefreshSyncReadiness,
    OpenAuthenticatedRefs,
    ReviewAuthenticatedTarget,
    BeginAuthenticatedRefs,
    CancelAuthenticatedRefs,
    #[cfg(feature = "authenticated-git")]
    AuthRefsPage(usize),
    #[cfg(feature = "authenticated-git")]
    SelectAuthenticatedBranch(usize),
    #[cfg(feature = "authenticated-git")]
    SelectAuthenticatedNote(usize),
    #[cfg(feature = "authenticated-git")]
    ConfirmAuthenticatedNote,
    #[cfg(feature = "authenticated-git")]
    PrepareAuthenticatedNoteKeep,
    #[cfg(feature = "authenticated-git")]
    ConfirmAuthenticatedNoteKeep,
    #[cfg(feature = "authenticated-git")]
    OpenKeptAuthenticatedNote,
    SearchNotes,
    ProjectNotes,
    AllNotes,
    SetProjectLink(u64, String, bool),
    ClearNotesSearch,
    NotesPage(usize),
    OpenNote(u64),
    NotePage(usize),
    OpenRelationships,
    OpenCompare,
    CompareWith(u64),
    CompareReadRight,
    RelationshipPage(usize),
    FollowTitle(String, u64),
    FollowBacklink(u64),
    ReturnFromLinkedNote,
    BeginImport,
    BeginImportPath,
    BeginVaultSource,
    CancelVaultSource,
    VaultReviewPage(usize),
    ApproveVaultSource,
    BeginGitIndex(rescue_core::git_index::ObjectFormat),
    GitPage(usize),
    CheckRemote,
    DiscardRead,
    RemotePage(usize),
    ReviewRemoteTree(String),
    BeginRemoteTree,
    CancelRemoteTree,
    RemoteTreePage(usize),
    OpenVaultAssociation,
    AssociationAnchorPage(usize),
    SelectAssociationAnchor(u64),
    AssociationReviewPage(usize),
    ConfirmAssociation,
    CancelAssociation,
    OpenSyncPlan,
    ToggleSyncPlanCopy(u64),
    SyncPlanCopyPage(usize),
    PrepareSyncPlan,
    SyncPlanReviewPage(usize),
    ConfirmSyncPlan,
    CancelSyncPlan,
    OpenSyncPlanHistory,
    SyncPlanHistoryPage(usize),
    OpenReplacement(u64),
    ReplacementField,
    ReplacementPage(usize),
    ConfirmReplacement,
    CancelReplacement,
    OpenAttemptJournal,
    AttemptPage(usize),
    ReviewCancelAttempt(u64, u64),
    ConfirmCancelAttempt,
    BackAttemptJournal,
    ReviewPublicNote(String),
    ReviewHistoricalCheckout(String, String),
    ToggleCheckoutSelection(String, String),
    ReviewCheckoutSelection,
    ClearCheckoutSelection,
    HistoricalCheckoutPage(usize),
    CancelHistoricalCheckout,
    PrepareCheckoutPublication,
    ConfirmCheckoutPublication,
    LeaveCheckoutPublication,
    OpenCheckoutHistory,
    CheckoutHistoryPage(usize),
    BeginPublicNote,
    CancelPublicNote,
    GitNotePage(usize),
    ApprovePublicNote,
    OpenImportedGitCopy,
    BrowseImportedNotes,
    ConfirmRemoveNote,
    RemoveSelectedNote,

    ClearHistorySearch,
    HistoryPage(usize),
    ReviewExport,
    ReviewPrivateNoteExport,
    PrivateNoteExportPage(usize),
    OpenReconciliation,
    ChooseReconciliationLabel,
    SelectReconciliationCopy(u64),
    ReconciliationPage(usize),
    ResetReconciliationCopies,
    ReviewReconciliation,
    RecheckReconciliation,
    OpenContext,
    SelectContextNote(u64),
    ContextSelectPage(usize),
    PrepareContext,
    ContextReviewPage(usize),
    ApproveContext,
    OpenContextHistory,
    ContextHistoryPage(usize),
    BeginExport,
    OpenRecoveryTask(String),
    RecoveryPage(usize),
    ReturnRecovery,
    ToggleDependency(String),
    DependencyPage(usize),
    SaveDependencies,
    AssignSelected(String),
    HandoffSelected(String),
    CheckpointContinue,
    CheckpointSave,
    ReviewCheckpoint,
    OpenCheckpoint(u64),
    RecoverStoppedLocal,
    AssignmentPage(usize),
    ReleaseAssigned,
    CreateProject,
    CreateTask,
    CreateAgent,
    OpenProviderReadiness,
    OpenBackendRelayReadiness,
    RefreshBackendRelayReadiness,
    CloseBackendRelayReadiness,
    OpenRelayScopeRehearsal(RelaySample),
    CloseRelayScopeRehearsal,
    OpenRelayConnectionReview,
    CloseRelayConnectionReview,
    OpenRelayPairingReview,
    CloseRelayPairingReview,
    #[cfg(feature = "relay-pairing-client")]
    BeginPairingMetadataSelection,
    #[cfg(feature = "relay-pairing-client")]
    CancelPairingProvisioning,
    #[cfg(feature = "relay-pairing-client")]
    ConfirmRelayPairing(String),
    #[cfg(feature = "relay-pairing-client")]
    RefreshRelayPairing,
    #[cfg(feature = "relay-pairing-client")]
    ReviewPairedCatalog,
    #[cfg(feature = "relay-pairing-client")]
    ConfirmPairedCatalog(String),
    #[cfg(feature = "relay-pairing-client")]
    DiscardPairingLease,
    #[cfg(feature = "relay-catalog-client")]
    ConfirmRelayCatalog(String),
    #[cfg(feature = "relay-catalog-client")]
    RefreshRelayCatalog,
    #[cfg(feature = "relay-catalog-client")]
    CloseRelayCatalog,
    ChooseProvider(ProviderChoice),
    SaveProviderAgent,
    CancelProviderRegistration,
    LeaveProviderReadiness,
    RefreshProviderProfiles,
    OpenProviderProfileKind,
    ChooseProfileProvider(rescue_core::provider_catalog::ProviderKind),
    SaveProviderProfile,
    ReviewProviderProfileRemoval(String),
    ConfirmProviderProfileRemoval,
    CancelProviderProfileDraft,
    ProviderProfilePage(usize),
    RenameTask,
    SaveProgress,
    Screen(Screen),
    Action(Action),
    Theme(ThemePreference),
    CatalogPage(usize),
    RefreshCatalog,
}
#[derive(Clone, Debug)]
enum Widget {
    Text(String, i32),
    Input {
        label: &'static str,
        value: String,
        numeric: bool,
    },
    Button(String, Command),
    Nav(String, Command, bool),
    Row(String, String, String, Command),
    Workload([usize; 6]),
    Event(String, String, String),
    Toolbar(String, Command),
    Step(String, String, bool, bool),
    InfoRow(String, String, String),
    Choice(String, Command, bool),
    Check(String, Command, bool),
    Progress(Option<u8>),
    ContextInput(String, String),
    #[cfg(feature = "authenticated-git")]
    CredentialFields {
        request_id: i64,
        owner: String,
        repo: String,
        branch: String,
        oid: String,
        purpose: i32,
        note: Option<(String, String)>,
    },
    #[cfg(feature = "relay-pairing-client")]
    PairingFingerprintField {
        request_id: i64,
    },
    #[cfg(feature = "relay-pairing-client")]
    PairingCodeField {
        request_id: i64,
    },
    SecondaryButton(String, Command),
    FocusRow(String, String, String),
}
#[derive(Clone, Debug)]
struct Presentation {
    title: &'static str,
    widgets: Vec<Widget>,
}
impl Presentation {
    fn new(title: &'static str) -> Self {
        Self {
            title,
            widgets: vec![],
        }
    }
    fn step(&mut self, title: &str, detail: &str, complete: bool, active: bool) {
        self.widgets
            .push(Widget::Step(title.into(), detail.into(), complete, active));
    }
    fn info(
        &mut self,
        title: impl Into<String>,
        detail: impl Into<String>,
        badge: impl Into<String>,
    ) {
        self.widgets
            .push(Widget::InfoRow(title.into(), detail.into(), badge.into()));
    }
    fn workload(&mut self, counts: [usize; 6]) {
        self.widgets.push(Widget::Workload(counts));
    }
    fn event(
        &mut self,
        title: impl Into<String>,
        detail: impl Into<String>,
        sequence: impl Into<String>,
    ) {
        self.widgets
            .push(Widget::Event(title.into(), detail.into(), sequence.into()));
    }
    fn toolbar(&mut self, label: impl Into<String>, cmd: Command) {
        self.widgets.push(Widget::Toolbar(label.into(), cmd));
    }
    fn text(&mut self, text: impl Into<String>) {
        self.widgets.push(Widget::Text(text.into(), 0));
    }
    fn error(&mut self, text: impl Into<String>) {
        self.widgets.push(Widget::Text(text.into(), 5));
    }
    fn secondary(&mut self, text: impl Into<String>) {
        self.widgets.push(Widget::Text(text.into(), 1));
    }
    fn heading(&mut self, text: impl Into<String>) {
        self.widgets.push(Widget::Text(text.into(), 2));
    }
    fn empty(&mut self, text: impl Into<String>) {
        self.widgets.push(Widget::Text(text.into(), 3));
    }
    fn nav(&mut self, label: impl Into<String>, cmd: Command, selected: bool) {
        self.widgets.push(Widget::Nav(label.into(), cmd, selected));
    }
    fn row(
        &mut self,
        title: impl Into<String>,
        detail: impl Into<String>,
        badge: impl Into<String>,
        cmd: Command,
    ) {
        self.widgets
            .push(Widget::Row(title.into(), detail.into(), badge.into(), cmd));
    }
    fn button(&mut self, text: impl Into<String>, cmd: Command) {
        self.widgets.push(Widget::Button(text.into(), cmd));
    }
    fn action(&mut self, text: impl Into<String>, action: Action) {
        self.button(text, Command::Action(action));
    }
    fn input(&mut self, label: &'static str, value: String, numeric: bool) {
        self.widgets.push(Widget::Input {
            label,
            value,
            numeric,
        });
    }
}

// Session-only selection and exact JSON review. No package survives approval.
// Worker bridge carries only bounded structural metadata. Neither downloaded
// pack data nor any blob/commit bodies cross into Java or the presentation.
const MAX_TREE_REPORT_JSON_BYTES: usize = 512 * 1024;
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicTreeRequest {
    owner: String,
    repo: String,
    branch: String,
    reviewed_oid: String,
}
#[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicTreeCandidate {
    path: String,
    object_id: String,
    byte_count: usize,
}
#[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PublicTreeReport {
    version: u8,
    request: PublicTreeRequest,
    commit_id: String,
    root_tree_id: String,
    entry_count: usize,
    expanded_bytes: usize,
    skipped_markdown_count: usize,
    markdown: Vec<PublicTreeCandidate>,
}
fn valid_tree_oid(id: &str) -> bool {
    id.len() == 40
        && !id.bytes().all(|b| b == b'0')
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
impl PublicTreeReport {
    fn matches_request(&self, expected: &PublicTreeRequest) -> bool {
        use rescue_core::git_tree::{
            MAX_TREE_ENTRIES, MAX_TREE_EXPANDED_BYTES, MAX_TREE_TOTAL_PATH_BYTES,
        };
        if self.version != 1
            || &self.request != expected
            || self.commit_id != expected.reviewed_oid
            || !valid_tree_oid(&self.commit_id)
            || !valid_tree_oid(&self.root_tree_id)
            || self.entry_count > MAX_TREE_ENTRIES
            || self.expanded_bytes > MAX_TREE_EXPANDED_BYTES
            || self.markdown.len() > MAX_TREE_ENTRIES
            || self
                .markdown
                .len()
                .checked_add(self.skipped_markdown_count)
                .is_none_or(|n| n > self.entry_count)
        {
            return false;
        }
        let mut names = std::collections::HashSet::new();
        let mut paths = 0usize;
        let mut bodies = 0usize;
        self.markdown.iter().all(|n| {
            paths = paths.saturating_add(n.path.len());
            bodies = bodies.saturating_add(n.byte_count);
            rescue_core::memory_library::validate_source_path(&n.path).is_ok()
                && names.insert(n.path.to_lowercase())
                && valid_tree_oid(&n.object_id)
                && n.byte_count > 0
                && n.byte_count <= rescue_core::memory_library::MAX_NOTE_BYTES
                && paths <= MAX_TREE_TOTAL_PATH_BYTES
                && bodies <= self.expanded_bytes
        })
    }
}
type TypedTreeSnapshot = rescue_core::git_public_snapshot::VerifiedPublicGitSnapshot;
fn snapshot_matches_request(snapshot: &TypedTreeSnapshot, request: &PublicTreeRequest) -> bool {
    let source = snapshot.source();
    source.owner() == request.owner
        && source.repo() == request.repo
        && source.branch() == request.branch
        && source.commit_id() == request.reviewed_oid
        && (cfg!(test)
            || source.origin()
                == rescue_core::git_note_review::GitNoteOrigin::PublicGitHubShallowFetch)
}
fn tree_report_from_snapshot(
    snapshot: &TypedTreeSnapshot,
    request: &PublicTreeRequest,
) -> Option<PublicTreeReport> {
    if !snapshot_matches_request(snapshot, request) {
        return None;
    }
    let tree = snapshot.snapshot();
    let report = PublicTreeReport {
        version: 1,
        request: request.clone(),
        commit_id: tree.commit_id().to_owned(),
        root_tree_id: tree.root_tree_id().to_owned(),
        entry_count: tree.entry_count(),
        expanded_bytes: tree.expanded_bytes(),
        skipped_markdown_count: tree.skipped_markdown_count(),
        markdown: tree
            .markdown()
            .iter()
            .map(|n| PublicTreeCandidate {
                path: n.path().to_owned(),
                object_id: n.object_id().to_owned(),
                byte_count: n.byte_count(),
            })
            .collect(),
    };
    report.matches_request(request).then_some(report)
}

// A typed candidate is scope-bound, never serialized into the Java worker
// result. The process owns at most one candidate and one active worker token.
#[derive(Clone, Debug, PartialEq, Eq)]
struct GitNotePick {
    request: PublicTreeRequest,
    root_tree_id: String,
    path: String,
    blob_id: String,
    byte_count: usize,
}
impl GitNotePick {
    fn matches_candidate(
        &self,
        candidate: &rescue_core::git_public_snapshot::PublicGitNoteCandidate,
    ) -> bool {
        let review = candidate.review();
        let source = review.source();
        self.request.owner == source.owner()
            && self.request.repo == source.repo()
            && self.request.branch == source.branch()
            && self.request.reviewed_oid == source.commit_id()
            && self.root_tree_id == source.root_tree_id()
            && self.path == source.path()
            && self.blob_id == source.blob_id()
            && self.byte_count == review.byte_count()
    }
    fn matches_fields(
        &self,
        owner: &str,
        repo: &str,
        branch: &str,
        tip: &str,
        path: &str,
        blob: &str,
    ) -> bool {
        self.request.owner == owner
            && self.request.repo == repo
            && self.request.branch == branch
            && self.request.reviewed_oid == tip
            && self.path == path
            && self.blob_id == blob
    }
}
type GitNoteCandidate = rescue_core::git_public_snapshot::PublicGitNoteCandidate;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NoteWorkerToken {
    session: i64,
    request: i64,
}
struct NoteWorkerSlot {
    token: NoteWorkerToken,
    pick: GitNotePick,
    started: bool,
    candidate: Option<GitNoteCandidate>,
}
#[derive(Default)]
struct NoteWorkerRegistry {
    active: Option<NoteWorkerSlot>,
}
impl NoteWorkerRegistry {
    fn register(&mut self, token: NoteWorkerToken, pick: GitNotePick) -> bool {
        if self.active.is_some() || token.request <= 0 || token.session <= 0 {
            return false;
        }
        self.active = Some(NoteWorkerSlot {
            token,
            pick,
            started: false,
            candidate: None,
        });
        true
    }
    fn start(
        &mut self,
        token: NoteWorkerToken,
        fields: (&str, &str, &str, &str, &str, &str),
    ) -> Option<GitNotePick> {
        let slot = self.active.as_mut()?;
        if slot.token != token
            || slot.started
            || !slot
                .pick
                .matches_fields(fields.0, fields.1, fields.2, fields.3, fields.4, fields.5)
        {
            return None;
        }
        slot.started = true;
        Some(slot.pick.clone())
    }
    fn publish(&mut self, token: NoteWorkerToken, candidate: GitNoteCandidate) -> bool {
        let Some(slot) = self
            .active
            .as_mut()
            .filter(|s| s.token == token && s.started && s.candidate.is_none())
        else {
            return false;
        };
        if !slot.pick.matches_candidate(&candidate) {
            return false;
        }
        slot.candidate = Some(candidate);
        true
    }
    fn take(&mut self, token: NoteWorkerToken) -> Option<GitNoteCandidate> {
        if self.active.as_ref().is_some_and(|s| s.token == token) {
            self.active.take().and_then(|s| s.candidate)
        } else {
            None
        }
    }
    fn discard_session(&mut self, session: i64) {
        if self
            .active
            .as_ref()
            .is_some_and(|s| s.token.session == session)
        {
            self.active = None;
        }
    }
}
#[cfg(target_os = "android")]
static NOTE_WORKER: std::sync::Mutex<NoteWorkerRegistry> =
    std::sync::Mutex::new(NoteWorkerRegistry { active: None });
static NEXT_PUBLIC_NOTE_REQUEST: std::sync::atomic::AtomicI64 =
    std::sync::atomic::AtomicI64::new(1);
fn next_public_note_request() -> rescue_core::Result<i64> {
    use std::sync::atomic::Ordering::Relaxed;
    let mut id = NEXT_PUBLIC_NOTE_REQUEST.load(Relaxed);
    loop {
        let next = id.checked_add(1).ok_or(rescue_core::RescueError::Invalid(
            "note request limit reached",
        ))?;
        match NEXT_PUBLIC_NOTE_REQUEST.compare_exchange_weak(id, next, Relaxed, Relaxed) {
            Ok(_) => return Ok(id),
            Err(current) => id = current,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GitNoteImportResult {
    Saved {
        id: u64,
        created: bool,
        origin: rescue_core::git_note_review::GitNoteOrigin,
    },
    Failed,
}
fn git_origin_label(origin: rescue_core::git_note_review::GitNoteOrigin) -> &'static str {
    use rescue_core::git_note_review::GitNoteOrigin;
    match origin {
        GitNoteOrigin::LocalSnapshot => "Local Git snapshot",
        GitNoteOrigin::PublicGitHubShallowFetch => "Historical public GitHub depth-one snapshot",
    }
}
struct TreeWorkerSlot {
    token: NoteWorkerToken,
    request: PublicTreeRequest,
    started: bool,
    snapshot: Option<TypedTreeSnapshot>,
}
#[derive(Default)]
struct TreeWorkerRegistry {
    active: Option<TreeWorkerSlot>,
}
impl TreeWorkerRegistry {
    fn register(&mut self, token: NoteWorkerToken, request: PublicTreeRequest) -> bool {
        if self.active.is_some() || token.session <= 0 || token.request <= 0 {
            return false;
        }
        self.active = Some(TreeWorkerSlot {
            token,
            request,
            started: false,
            snapshot: None,
        });
        true
    }
    fn start(&mut self, token: NoteWorkerToken, request: &PublicTreeRequest) -> bool {
        let Some(s) = self
            .active
            .as_mut()
            .filter(|s| s.token == token && !s.started && &s.request == request)
        else {
            return false;
        };
        s.started = true;
        true
    }
    fn publish(&mut self, token: NoteWorkerToken, snapshot: TypedTreeSnapshot) -> bool {
        let Some(s) = self
            .active
            .as_mut()
            .filter(|s| s.token == token && s.started && s.snapshot.is_none())
        else {
            return false;
        };
        if !snapshot_matches_request(&snapshot, &s.request) {
            return false;
        }
        s.snapshot = Some(snapshot);
        true
    }
    fn take(&mut self, token: NoteWorkerToken) -> Option<TypedTreeSnapshot> {
        if self.active.as_ref().is_some_and(|s| s.token == token) {
            self.active.take().and_then(|s| s.snapshot)
        } else {
            None
        }
    }
    fn discard_session(&mut self, session: i64) {
        if self
            .active
            .as_ref()
            .is_some_and(|s| s.token.session == session)
        {
            self.active = None;
        }
    }
}
#[cfg(target_os = "android")]
static TREE_WORKER: std::sync::Mutex<TreeWorkerRegistry> =
    std::sync::Mutex::new(TreeWorkerRegistry { active: None });

struct LocalAssociationReview {
    project_id: String,
    expected_revision: Option<u64>,
    anchors: Vec<rescue_core::memory_library::NoteSummary>,
    anchor_page: usize,
    review: Option<rescue_core::memory_sync_state::AssociationReview>,
    digest: String,
    ranges: Vec<std::ops::Range<usize>>,
    viewed: Vec<bool>,
    review_page: usize,
    saved: Option<rescue_core::memory_sync_state::VaultSyncAssociation>,
}
struct LocalSyncPlan {
    association: rescue_core::memory_sync_state::VaultSyncAssociation,
    candidates: Vec<rescue_core::memory_library::NoteSummary>,
    selected: Vec<u64>,
    page: usize,
    review: Option<rescue_core::memory_sync_state::SyncPlanReview>,
    digest: String,
    ranges: Vec<std::ops::Range<usize>>,
    viewed: Vec<bool>,
    review_page: usize,
    receipt: Option<rescue_core::memory_sync_state::SyncPlanReceipt>,
}
struct LocalReplacement {
    project: String,
    association_revision: u64,
    note_id: u64,
    fields: Vec<String>,
    review: Option<rescue_core::memory_sync_state::SyncReplacementDraft>,
    digest: String,
    document: String,
    ranges: Vec<std::ops::Range<usize>>,
    viewed: Vec<bool>,
    page: usize,
    planned_sequence: Option<u64>,
}
const REPLACEMENT_FIELDS: [&str; 5] = [
    "Author name",
    "Author email",
    "Commit Unix seconds",
    "Commit timezone (+HHMM or -HHMM)",
    "Commit message",
];
fn attempt_status_label(r: &rescue_core::memory_sync_state::SyncAttemptRecord) -> String {
    use rescue_core::memory_sync_state::{SyncAttemptEvidence as E, SyncAttemptStatus as S};
    let status = match (r.status(), r.evidence()) {
        (S::Planned, _) => "Planned locally; no dispatch",
        (S::NotSent, _) => "Not sent",
        (S::Rejected, E::AuthenticatedTransport) => "Authenticated transport reported rejection",
        (S::Uncertain, E::AuthenticatedTransport | E::AuthenticatedRefRead) => {
            "Remote outcome uncertain"
        }
        (S::ReportAccepted, E::AuthenticatedTransport) => {
            "Transport report accepted; ref unverified"
        }
        (S::VerifiedRef, E::AuthenticatedRefVerified) => {
            "Independent credentialed ref observation matched"
        }
        _ => "Local simulation/rehearsal evidence only",
    };
    format!("{status} · evidence {:?}", r.evidence())
}
fn sync_comparison_label(kind: rescue_core::memory_sync_state::SyncNoteChangeKind) -> &'static str {
    use rescue_core::memory_sync_state::SyncNoteChangeKind::*;
    match kind {
        Identical => "Exact blobs match",
        Different => "Different observed blobs",
        LocalCopyOnly => "Selected local copy only",
        RemoteSnapshotOnly => "Remote snapshot entry only",
        MissingFromObservations => "Missing from selected observations",
        UnknownRemoteIneligible => "Unknown: remote entry ineligible",
        UnknownLocalUnselected => "Unknown: local copy not selected",
    }
}
fn sync_receipt_counts(receipt: &rescue_core::memory_sync_state::SyncPlanReceipt) -> String {
    receipt.comparison_counts().map_or_else(||"Historical scope-only receipt; no comparison counts recorded".into(),|c|
        format!("{} identical · {} different · {} local-copy-only · {} remote-snapshot-only · {} missing observations · {} unknown remote · {} unknown local",c.identical,c.different,c.local_copy_only,c.remote_snapshot_only,c.missing_from_observations,c.unknown_remote_ineligible,c.unknown_local_unselected))
}
enum AssociationReadiness {
    Unknown,
    NoProject,
    NotRecorded,
    Recorded(Box<rescue_core::memory_sync_state::VaultSyncAssociation>),
}
struct CheckoutSelectionDraft {
    origin: rescue_core::git_note_review::GitNoteOrigin,
    picks: Vec<GitNotePick>,
    project: Option<(String, u64)>,
}
struct LocalCheckoutReview {
    picks: Vec<GitNotePick>,
    note_indices: Vec<usize>,
    project: Option<(String, u64)>,
    plan: rescue_core::git_checkout_rehearsal::PrivateCheckoutPlan,
    digest: String,
    ranges: Vec<std::ops::Range<usize>>,
    visited: Vec<bool>,
    page: usize,
}
#[derive(Clone, PartialEq, Eq)]
struct CheckoutExpected {
    leaf: String,
    digest: String,
    notes: usize,
    bytes: usize,
}
impl CheckoutExpected {
    fn from_plan(plan: &rescue_core::git_checkout_rehearsal::PrivateCheckoutPlan) -> Self {
        let m = plan.manifest();
        Self {
            leaf: m.destination_id().into(),
            digest: plan.digest().into(),
            notes: m.entries().len(),
            bytes: m.entries().iter().map(|e| e.byte_count()).sum(),
        }
    }
    fn matches(&self, r: &rescue_core::git_checkout_journal::CheckoutAttempt) -> bool {
        self.leaf == r.destination_id()
            && self.digest == r.digest()
            && self.notes == r.note_count()
            && self.bytes == r.byte_count()
    }
}
#[derive(PartialEq, Eq)]
struct CheckoutRootStamp {
    canonical: PathBuf,
    dev: u64,
    ino: u64,
}
impl CheckoutRootStamp {
    fn capture(root: &std::path::Path) -> Option<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let canonical = std::fs::canonicalize(root).ok()?;
            let m = std::fs::metadata(&canonical).ok()?;
            if !m.is_dir() {
                return None;
            }
            Some(Self {
                canonical,
                dev: m.dev(),
                ino: m.ino(),
            })
        }
        #[cfg(not(unix))]
        {
            let _ = root;
            None
        }
    }
}
struct CheckoutWork {
    root: PathBuf,
    stamp: CheckoutRootStamp,
    project: Option<(String, u64)>,
    plan: rescue_core::git_checkout_rehearsal::PrivateCheckoutPlan,
    digest: String,
}
enum CheckoutOutcome {
    NotStarted,
    Uncertain,
    Report(rescue_core::git_checkout_journal::CheckoutAttempt),
}
impl CheckoutWork {
    fn run(self) -> CheckoutOutcome {
        if CheckoutRootStamp::capture(&self.root).as_ref() != Some(&self.stamp)
            || self.project.as_ref().is_some_and(|(id, rev)| {
                !Store::new(self.root.join("state"))
                    .load(id)
                    .is_ok_and(|p| p.revision() == *rev)
            })
        {
            return CheckoutOutcome::NotStarted;
        }
        let Ok(root) = rescue_core::checkout_private_root::PrivateCheckoutRoot::prepare(&self.root)
        else {
            return CheckoutOutcome::Uncertain;
        };
        if CheckoutRootStamp::capture(&self.root).as_ref() != Some(&self.stamp) {
            return CheckoutOutcome::Uncertain;
        }
        match rescue_core::git_checkout_journal::execute_private_checkout(
            &root,
            self.plan,
            &self.digest,
        ) {
            Ok(r) => CheckoutOutcome::Report(r),
            Err(_) => CheckoutOutcome::Uncertain,
        }
    }
}
enum CheckoutPhase {
    Pending(Box<CheckoutWork>),
    Running { abandoned: bool },
    Ready(CheckoutOutcome),
}
#[derive(Default)]
struct CheckoutWorkerRegistry {
    slot: Option<(NoteWorkerToken, CheckoutPhase)>,
}
impl CheckoutWorkerRegistry {
    fn register(&mut self, token: NoteWorkerToken, work: CheckoutWork) -> bool {
        if self.slot.is_some() || token.session <= 0 || token.request <= 0 {
            return false;
        }
        self.slot = Some((token, CheckoutPhase::Pending(Box::new(work))));
        true
    }
    fn claim(&mut self, token: NoteWorkerToken) -> Option<Box<CheckoutWork>> {
        if !self
            .slot
            .as_ref()
            .is_some_and(|(id, p)| *id == token && matches!(p, CheckoutPhase::Pending(_)))
        {
            return None;
        }
        let (_, CheckoutPhase::Pending(work)) = self.slot.take()? else {
            return None;
        };
        self.slot = Some((token, CheckoutPhase::Running { abandoned: false }));
        Some(work)
    }
    fn finish(&mut self, token: NoteWorkerToken, outcome: CheckoutOutcome) {
        if let Some((id, CheckoutPhase::Running { abandoned })) = &self.slot
            && *id == token
        {
            if *abandoned {
                self.slot = None;
            } else {
                self.slot = Some((token, CheckoutPhase::Ready(outcome)));
            }
        }
    }
    fn take(&mut self, token: NoteWorkerToken) -> Option<CheckoutOutcome> {
        if !self
            .slot
            .as_ref()
            .is_some_and(|(id, p)| *id == token && matches!(p, CheckoutPhase::Ready(_)))
        {
            return None;
        }
        match self.slot.take() {
            Some((_, CheckoutPhase::Ready(outcome))) => Some(outcome),
            _ => None,
        }
    }
    fn cancel(&mut self, token: NoteWorkerToken) {
        if let Some((id, p)) = &mut self.slot
            && *id == token
        {
            if let CheckoutPhase::Running { abandoned } = p {
                *abandoned = true;
            } else {
                self.slot = None;
            }
        }
    }
    fn discard_session(&mut self, session: i64) {
        if let Some((id, _)) = &self.slot
            && id.session == session
        {
            self.cancel(*id);
        }
    }
}
#[cfg(target_os = "android")]
static CHECKOUT_WORKER: std::sync::LazyLock<std::sync::Mutex<CheckoutWorkerRegistry>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(CheckoutWorkerRegistry::default()));
struct LocalGitNoteReview {
    candidate: GitNoteCandidate,
    digest: String,
    ranges: Vec<std::ops::Range<usize>>,
    viewed: Vec<bool>,
    page: usize,
}

struct LocalReconciliation {
    project_id: String,
    path: String,
    vault_label: String,
    candidates: Vec<rescue_core::memory_library::NoteSummary>,
    selected: Vec<u64>,
    page: usize,
    review: Option<rescue_core::memory_reconciliation::PrivateReconciliationReview>,
    verified_again: bool,
}
struct LocalPrivateNoteExport {
    review: rescue_core::memory_note_export::PrivateNoteExportReview,
    digest: String,
    ranges: Vec<std::ops::Range<usize>>,
    viewed: Vec<bool>,
    page: usize,
}
struct LocalVaultReview {
    review: rescue_core::memory_library::ProviderImportReview,
    ranges: Vec<std::ops::Range<usize>>,
    viewed: Vec<bool>,
    page: usize,
}
struct LocalContextReview {
    project_id: String,
    project_name: String,
    task_id: String,
    recipient_id: String,
    task_name: String,
    recipient_name: String,
    candidates: Vec<rescue_core::memory_library::NoteSummary>,
    selected: Vec<u64>,
    selection_page: usize,
    preview: Option<rescue_core::memory_context::ContextPreview>,
    ranges: Vec<std::ops::Range<usize>>,
    viewed: Vec<bool>,
    review_page: usize,
}
fn context_page_ranges(document: &str) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    while start < document.len() {
        let mut end = (start + 600).min(document.len());
        while !document.is_char_boundary(end) {
            end -= 1;
        }
        ranges.push(start..end);
        start = end;
    }
    ranges
}
// Display potentially deceptive format characters via explicit, reversible
// notation. Literal marker brackets are themselves escaped, so no text can
// impersonate a marker. The underlying preview and digest stay unchanged.
fn context_char_requires_escape(ch: char) -> bool {
    let cp = ch as u32;
    (ch.is_control() && ch != '\n')
        || matches!(cp,
                0x00ad | 0x034f | 0x0600..=0x0605 | 0x061c | 0x06dd | 0x070f |
                0x0890..=0x0891 | 0x08e2 | 0x115f..=0x1160 | 0x17b4..=0x17b5 |
                0x180b..=0x180f | 0x200b..=0x200f | 0x2028..=0x202e |
                0x2060..=0x206f | 0x27e6..=0x27e7 | 0x3164 | 0xfe00..=0xfe0f |
                0xfeff | 0xffa0 | 0xfff9..=0xfffb | 0x110bd | 0x110cd |
                0x13430..=0x13455 | 0x1bca0..=0x1bca3 | 0x1d173..=0x1d17a |
                0xe0001 | 0xe0020..=0xe007f | 0xe0100..=0xe01ef)
}
fn safe_context_text(text: &str) -> String {
    let mut visible = String::new();
    for ch in text.chars() {
        let cp = ch as u32;
        if context_char_requires_escape(ch) {
            visible.push_str(&format!("⟦U+{cp:04X}⟧"));
        } else {
            visible.push(ch);
        }
    }
    visible
}
fn simulated_context_recipient<'a>(
    project: &'a Project,
    task: &rescue_core::Task,
) -> Option<&'a rescue_core::agents::Agent> {
    if !matches!(
        task.state(),
        TaskState::Pending | TaskState::Running | TaskState::Interrupted
    ) {
        return None;
    }
    project
        .agents()
        .assignee(task.id())
        .and_then(|id| project.agents().agent(id))
        .filter(|agent| matches!(agent.kind(), AgentKind::Simulated))
}

/// A point-in-time local library inventory, not synchronization status.
/// Historical source evidence is deliberately counted separately from app
/// connection/authorization and device-runtime verification.
#[derive(Debug, Default, PartialEq, Eq)]
struct SyncReadinessFacts {
    private_copies: usize,
    project_linked: Option<usize>,
    manual_copies: usize,
    provider_relative: usize,
    local_git: usize,
    public_git: usize,
    authenticated_git: usize,
}
impl SyncReadinessFacts {
    fn from_notes(
        notes: &[rescue_core::memory_library::NoteSummary],
        project_id: Option<&str>,
    ) -> Self {
        use rescue_core::git_note_review::GitNoteOrigin;
        let mut facts = Self {
            private_copies: notes.len(),
            project_linked: project_id.map(|id| {
                notes
                    .iter()
                    .filter(|n| n.project_ids.iter().any(|p| p == id))
                    .count()
            }),
            ..Self::default()
        };
        for note in notes {
            if note.provider_verified {
                facts.provider_relative += 1;
            } else if let Some(source) = note.git_source() {
                match source.origin() {
                    GitNoteOrigin::LocalSnapshot => facts.local_git += 1,
                    GitNoteOrigin::PublicGitHubShallowFetch => facts.public_git += 1,
                }
            } else if note.authenticated_git_source().is_some() {
                facts.authenticated_git += 1;
            } else {
                facts.manual_copies += 1;
            }
        }
        facts
    }
}

#[cfg(all(feature = "authenticated-git", target_os = "android"))]
static AUTH_WORKER: std::sync::LazyLock<
    std::sync::Mutex<crate::credential_read::CredentialReadRegistry>,
> = std::sync::LazyLock::new(|| {
    std::sync::Mutex::new(crate::credential_read::CredentialReadRegistry::default())
});
#[cfg(feature = "authenticated-git")]
fn auth_token(session: i64, request: i64) -> Option<crate::credential_read::ReadToken> {
    crate::credential_read::ReadToken::new(
        u64::try_from(session).ok()?,
        u64::try_from(request).ok()?,
    )
}
#[cfg(feature = "authenticated-git")]
fn safe_auth_ref_label(value: &str) -> String {
    let lower = value.to_ascii_lowercase();
    if ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"]
        .iter()
        .any(|prefix| lower.contains(prefix))
    {
        return "[Potential credential-like ref label omitted]".into();
    }
    safe_context_text(value)
}

#[cfg(feature = "authenticated-git")]
struct AuthNotePick {
    owner: String,
    repo: String,
    branch: String,
    commit: String,
    path: String,
    blob: String,
    root_tree: String,
    byte_count: usize,
}
#[cfg(feature = "authenticated-git")]
impl AuthNotePick {
    fn matches_target(
        &self,
        target: Option<&(String, String)>,
        branch: Option<&(String, String)>,
    ) -> bool {
        target.is_some_and(|(owner, repo)| owner == &self.owner && repo == &self.repo)
            && branch.is_some_and(|(name, tip)| name == &self.branch && tip == &self.commit)
    }
    fn matches_import(
        &self,
        review: &rescue_core::memory_library::AuthenticatedGitImportReview,
    ) -> bool {
        let source = review.source();
        source.owner() == self.owner
            && source.repo() == self.repo
            && source.branch() == self.branch
            && source.commit_id() == self.commit
            && source.path() == self.path
            && source.blob_id() == self.blob
            && source.root_tree_id() == self.root_tree
            && review.byte_count() == self.byte_count
    }
    fn matches_review(
        &self,
        review: &rescue_core::git_authenticated_transport::AuthenticatedGitNoteReview,
    ) -> bool {
        review.owner() == self.owner
            && review.repo() == self.repo
            && review.branch() == self.branch
            && review.commit_id() == self.commit
            && review.path() == self.path
            && review.blob_id() == self.blob
            && review.root_tree_id() == self.root_tree
            && review.byte_count() == self.byte_count
    }
}
// Bounded inert display ranges, also used for saved restricted copies
// in feature-off builds. No transformation of the source body.
fn bounded_inert_note_ranges(body: &str) -> Option<Vec<std::ops::Range<usize>>> {
    if body.is_empty() || body.len() > rescue_core::memory_library::MAX_NOTE_BYTES {
        return None;
    }
    let mut ranges = Vec::new();
    let mut start = 0;
    let mut emitted = 0;
    for (offset, ch) in body.char_indices() {
        let cp = ch as u32;
        let cost = if context_char_requires_escape(ch) {
            if cp <= 0xffff {
                12
            } else if cp <= 0xfffff {
                13
            } else {
                14
            }
        } else {
            ch.len_utf8()
        };
        if offset + ch.len_utf8() - start > 600 || emitted + cost > 1200 {
            ranges.push(start..offset);
            start = offset;
            emitted = 0;
        }
        emitted += cost;
    }
    ranges.push(start..body.len());
    Some(ranges)
}
#[cfg(feature = "authenticated-git")]
struct AuthNoteCoverage {
    ranges: Vec<std::ops::Range<usize>>,
    viewed: Vec<bool>,
}
#[cfg(feature = "authenticated-git")]
impl AuthNoteCoverage {
    // Cap both raw and escaped page lengths. Bounds are UTF-8 byte offsets
    // into the immutable source, not an alternate normalized document.
    fn new(body: &str) -> Option<Self> {
        let ranges = bounded_inert_note_ranges(body)?;
        let mut viewed = vec![false; ranges.len()];
        viewed[0] = true;
        Some(Self { ranges, viewed })
    }
    fn visit(&mut self, page: usize, current: usize) -> bool {
        if page.abs_diff(current) != 1
            || current >= self.ranges.len()
            || page >= self.ranges.len()
            || self.viewed.len() != self.ranges.len()
            || !self.viewed[current]
        {
            return false;
        }
        self.viewed[page] = true;
        true
    }
    fn complete(&self, body: &str, page: usize) -> bool {
        page.checked_add(1) == Some(self.ranges.len())
            && !self.ranges.is_empty()
            && self.viewed.len() == self.ranges.len()
            && self.viewed.iter().all(|v| *v)
            && Self::new(body).is_some_and(|fresh| fresh.ranges == self.ranges)
    }
}
#[cfg(feature = "authenticated-git")]
struct AuthNoteReview {
    review: rescue_core::git_authenticated_transport::AuthenticatedGitNoteReview,
    digest: String,
    coverage: AuthNoteCoverage,
}
#[cfg(feature = "authenticated-git")]
struct AuthNoteKeep {
    review: rescue_core::memory_library::AuthenticatedGitImportReview,
    digest: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProviderChoice {
    OpenAi,
    Anthropic,
    Gemini,
    OpenRouter,
    Local,
    Custom,
}
impl ProviderChoice {
    const ALL: [Self; 6] = [
        Self::OpenAi,
        Self::Anthropic,
        Self::Gemini,
        Self::OpenRouter,
        Self::Local,
        Self::Custom,
    ];
    fn label(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI",
            Self::Anthropic => "Anthropic",
            Self::Gemini => "Gemini",
            Self::OpenRouter => "OpenRouter",
            Self::Local => "Local",
            Self::Custom => "Custom",
        }
    }
}
struct ProviderRegistrationDraft {
    provider: ProviderChoice,
    project_id: String,
    revision: u64,
}
// Conservative shape guard shared by offline agent/profile forms and legacy
// label rendering. It cannot establish that arbitrary text contains no secret.
fn provider_label_credential_like(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    const PREFIXES: &[&str] = &[
        "sk-",
        "sk_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "xapp-",
        "xoxa-",
        "xoxr-",
        "xoxs-",
        "api_key",
        "apikey",
        "token_",
        "token-",
        "secret_",
        "secret-",
        "password_",
        "bearer",
        "api key",
        "aiza",
        "eyj",
    ];
    value.contains('@')
        || value.contains("://")
        || PREFIXES.iter().any(|prefix| {
            lower.match_indices(prefix).any(|(offset, _)| {
                offset == 0 || !lower.as_bytes()[offset - 1].is_ascii_alphanumeric()
            })
        })
        || value
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|part| part.len() > 24)
}
// Display-only address classification; it never grants network authority.
// The reviewed endpoint/client and operator enforce the actual TLS scope.
#[cfg(feature = "relay-catalog-client")]
fn relay_endpoint_reachability(address: std::net::SocketAddr) -> (&'static str, &'static str) {
    use std::net::IpAddr;
    match address.ip() {
        IpAddr::V4(ip) if ip.is_loopback() => (
            "Loopback stays on this device",
            "A loopback address refers to this phone. It cannot reach a separate host. Review only; this does not prove a local listener exists.",
        ),
        IpAddr::V4(ip) if ip.is_private() => (
            "Private IPv4 endpoint (RFC1918)",
            "May be reachable only when the phone is on the same trusted private network and the operator authorizes the exact phone peer. Reachability is not guaranteed; this is not public service access.",
        ),
        _ => (
            "Outside the private IPv4 acceptance path",
            "This address is not an RFC1918 private IPv4 or IPv4 loopback endpoint. This screen cannot establish approved reachability; no public service is authorized.",
        ),
    }
}
#[cfg(feature = "relay-catalog-client")]
fn describe_relay_endpoint_reachability(p: &mut Presentation, address: std::net::SocketAddr) {
    let (title, detail) = relay_endpoint_reachability(address);
    p.info(title, detail, "Not verified");
}

fn valid_provider_display_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.trim() == value
        && safe_context_text(value) == value
        && value
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '\u{0300}'..='\u{036f}'))
        && value.chars().any(char::is_alphabetic)
        && !provider_label_credential_like(value)
}
fn private_provider_label(value: &str) -> String {
    if provider_label_credential_like(value) {
        "[Credential-like legacy label hidden]".into()
    } else {
        safe_context_text(value)
    }
}
struct ProfileRegistrationDraft {
    provider: rescue_core::provider_catalog::ProviderKind,
    revision: u64,
    root: CheckoutRootStamp,
}
struct ProfileRemovalDraft {
    profile: rescue_core::provider_catalog::ProviderProfile,
    revision: u64,
    root: CheckoutRootStamp,
}
fn valid_profile_label(label: &str) -> bool {
    if label.is_empty()
        || label.len() > rescue_core::provider_catalog::MAX_PROVIDER_LABEL_BYTES
        || label.trim() != label
        || label.contains("  ")
        || !label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'-' | b'_'))
        || !label.bytes().any(|b| b.is_ascii_alphabetic())
    {
        return false;
    }
    !provider_label_credential_like(label)
}
struct RelayProjectPreview {
    id: String,
    revision: u64,
    title: String,
    providers: [usize; 6],
    historical: usize,
    legacy: usize,
    simulators: usize,
}
struct RelayReadinessPreview {
    root: CheckoutRootStamp,
    project: Option<RelayProjectPreview>,
    profile_counts: Option<[usize; 6]>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RelaySample {
    Catalog,
    TextPreview,
}
const RELAY_SAMPLE_PROJECT: &str = "synthetic-workspace";
const RELAY_SAMPLE_CATALOG_ID: &str = "11111111111111111111111111111111";
const RELAY_SAMPLE_TEXT_ID: &str = "22222222222222222222222222222222";
const RELAY_SAMPLE_MODEL: &str = "mock-text-example";
const RELAY_SAMPLE_PROMPT: &str = "Name one common color. This is synthetic sample text.";
const RELAY_SAMPLE_OUTPUT_CAP: u32 = 32;
struct RelayScopeRehearsal {
    request: rescue_core::relay_protocol::RelayRequest,
    encoded_bytes: usize,
}
impl RelayScopeRehearsal {
    fn prepare(
        sample: RelaySample,
    ) -> Result<Self, rescue_core::relay_protocol::RelayProtocolError> {
        use rescue_core::relay_protocol::{
            RelayCatalogRequest, RelayProtocolError, RelayRequest, RelayTextPreview,
        };
        let request = match sample {
            RelaySample::Catalog => RelayRequest::Catalog(RelayCatalogRequest::new(
                RELAY_SAMPLE_PROJECT,
                RELAY_SAMPLE_CATALOG_ID,
            )?),
            RelaySample::TextPreview => RelayRequest::TextPreview(RelayTextPreview::new(
                RELAY_SAMPLE_PROJECT,
                RELAY_SAMPLE_TEXT_ID,
                RELAY_SAMPLE_MODEL,
                RELAY_SAMPLE_PROMPT,
                RELAY_SAMPLE_OUTPUT_CAP,
            )?),
        };
        // Pure local round trip; no response is fabricated and no wire
        // bytes are passed to a transport or persistent receipt.
        let wire = request.encode()?;
        let parsed = RelayRequest::parse(&wire)?;
        if parsed.encode()? != wire {
            return Err(RelayProtocolError::InvalidWire);
        }
        Ok(Self {
            request: parsed,
            encoded_bytes: wire.len(),
        })
    }
}

// Production has no trusted endpoint provisioner. Only a validated typed
// review may display endpoint identity; no untyped display metadata bypass.
struct RelayConnectionReviewState {
    #[cfg(feature = "relay-catalog-client")]
    provisioned: Option<ProvisionedRelayCatalog>,
}
// Ephemeral review only. Production has no trusted enrollment provisioner;
// W2 will consume a validated typed pairing review, never a generic input.
struct RelayPairingReviewState {
    #[cfg(feature = "relay-pairing-client")]
    review: Option<rescue_core::relay_https_client::RelayPairingReview>,
}
#[cfg(feature = "relay-pairing-client")]
enum PairingProvisionState {
    Metadata {
        request: i64,
        deadline: std::time::Instant,
    },
    Fingerprint {
        request: i64,
        metadata: zeroize::Zeroizing<Vec<u8>>,
        deadline: std::time::Instant,
    },
    Code {
        request: i64,
        staging: Box<rescue_core::relay_https_client::NativePairingStaging>,
    },
}
#[cfg(feature = "relay-pairing-client")]
impl PairingProvisionState {
    fn request(&self) -> i64 {
        match self {
            Self::Metadata { request, .. }
            | Self::Fingerprint { request, .. }
            | Self::Code { request, .. } => *request,
        }
    }
}
#[cfg(feature = "relay-pairing-client")]
struct RelayPairingObservationState {
    cancellation: rescue_core::relay_https_client::RelayCatalogCancellation,
    receiver: std::sync::mpsc::Receiver<
        Result<
            rescue_core::relay_https_client::PairedCatalogSession,
            rescue_core::relay_https_client::RelayClientError,
        >,
    >,
    deadline: std::time::Instant,
    lease: Option<rescue_core::relay_https_client::PairedCatalogSession>,
    failed: bool,
}
#[cfg(feature = "relay-pairing-client")]
impl Drop for RelayPairingObservationState {
    fn drop(&mut self) {
        self.cancellation.cancel();
        if let Some(lease) = self.lease.take() {
            lease.disconnect();
        }
    }
}
#[cfg(feature = "relay-catalog-client")]
struct ProvisionedRelayCatalog {
    review: rescue_core::relay_https_client::RelayCatalogReview,
    bearer: rescue_core::relay_https_client::RelayClientBearer,
}
#[cfg(feature = "relay-catalog-client")]
impl ProvisionedRelayCatalog {
    // No trusted Android provisioner is installed. The host fixture uses
    // this same validation before storing a review; a future provisioner
    // must consume through this boundary, never through generic UI input.
    #[cfg(test)]
    fn from_trusted_provision(
        review: rescue_core::relay_https_client::RelayCatalogReview,
        bearer: rescue_core::relay_https_client::RelayClientBearer,
    ) -> Result<Self, rescue_core::relay_https_client::RelayClientError> {
        review.validate_bearer_for_review(&bearer)?;
        Ok(Self { review, bearer })
    }
    fn valid_for_display(&self) -> bool {
        self.review.validate_bearer_for_review(&self.bearer).is_ok()
    }
}
#[cfg(feature = "relay-catalog-client")]
struct RelayCatalogObservationState {
    cancellation: rescue_core::relay_https_client::RelayCatalogCancellation,
    receiver: std::sync::mpsc::Receiver<
        Result<
            rescue_core::relay_protocol::RelayResponse,
            rescue_core::relay_https_client::RelayClientError,
        >,
    >,
    result: Option<bool>,
    request_id: String,
    request_digest: String,
}
#[cfg(feature = "relay-catalog-client")]
impl Drop for RelayCatalogObservationState {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}
#[cfg(feature = "relay-catalog-client")]
static RELAY_CATALOG_WORKER_BUSY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
#[cfg(feature = "relay-catalog-client")]
struct RelayWorkerReservation;
#[cfg(feature = "relay-catalog-client")]
impl Drop for RelayWorkerReservation {
    fn drop(&mut self) {
        RELAY_CATALOG_WORKER_BUSY.store(false, std::sync::atomic::Ordering::Release);
    }
}

struct Controller {
    ui: Ui,
    collaboration_view: Option<LocalCollaboration>,
    collaboration_generation: u64,
    external_coordination_view: Option<ExternalCoordinationView>,
    external_generation: u64,
    screen: Screen,
    settings_return: Screen,
    root: PathBuf,
    theme: ThemePreference,
    system_dark: bool,
    error: String,
    draft: String,
    edit_revision: Option<u64>,
    provider_registration: Option<ProviderRegistrationDraft>,
    provider_return: Screen,
    provider_notice: String,
    relay_preview: Option<RelayReadinessPreview>,
    relay_rehearsal: Option<RelayScopeRehearsal>,
    relay_connection_review: Option<RelayConnectionReviewState>,
    relay_pairing_review: Option<RelayPairingReviewState>,
    #[cfg(feature = "relay-pairing-client")]
    pairing_provision: Option<PairingProvisionState>,

    #[cfg(feature = "relay-pairing-client")]
    relay_pairing_observation: Option<RelayPairingObservationState>,
    #[cfg(feature = "relay-pairing-client")]
    paired_catalog_review: Option<rescue_core::relay_https_client::PairedCatalogReview>,

    #[cfg(feature = "relay-catalog-client")]
    relay_catalog_observation: Option<RelayCatalogObservationState>,
    profile_snapshot: Option<rescue_core::provider_catalog::ProviderProfileSnapshot>,
    profile_snapshot_root: Option<CheckoutRootStamp>,
    profile_page: usize,
    profile_registration: Option<ProfileRegistrationDraft>,
    profile_removal: Option<ProfileRemovalDraft>,
    catalog: Option<rescue_core::database::ProjectCatalog>,
    catalog_error: Option<String>,
    catalog_page: usize,
    recovery_page: usize,
    detail_from_recovery: bool,
    confirmed_feedback: bool,
    dependency_draft: Vec<String>,
    editor_page: usize,
    checkpoint_summary: String,
    checkpoint_review: Option<rescue_core::recovery::RecoveryPackage>,
    checkpoint_revisions: Vec<u64>,
    history_query: String,
    sync_readiness: Option<SyncReadinessFacts>,
    auth_target: Option<(String, String)>,
    auth_branch: Option<(String, String)>,
    auth_pending: Option<i64>,
    auth_page: usize,
    auth_notice: String,
    #[cfg(feature = "authenticated-git")]
    auth_refs: Option<rescue_core::git_authenticated_transport::AuthenticatedGitRefs>,
    #[cfg(feature = "authenticated-git")]
    auth_tree: Option<rescue_core::git_authenticated_transport::AuthenticatedGitSnapshot>,
    #[cfg(feature = "authenticated-git")]
    auth_note_pick: Option<AuthNotePick>,
    #[cfg(feature = "authenticated-git")]
    auth_note_review: Option<AuthNoteReview>,
    #[cfg(feature = "authenticated-git")]
    auth_note_keep: Option<AuthNoteKeep>,
    #[cfg(feature = "authenticated-git")]
    auth_kept_id: Option<u64>,
    association_readiness: AssociationReadiness,
    association_review: Option<LocalAssociationReview>,
    sync_plan: Option<LocalSyncPlan>,
    sync_plan_history: Vec<rescue_core::memory_sync_state::SyncPlanReceipt>,
    sync_plan_history_page: usize,
    replacement: Option<LocalReplacement>,
    attempt_journal: Vec<rescue_core::memory_sync_state::SyncAttemptRecord>,
    attempt_page: usize,
    attempt_cancel: Option<(String, u64, u64)>,
    notes_query: String,
    project_notes_filter: Option<String>,
    notes_page: usize,
    note_page: usize,
    relationship_page: usize,
    compare_candidates: Vec<rescue_core::memory_library::NoteSummary>,
    compare_result: Option<(
        rescue_core::memory_library::NoteSummary,
        rescue_core::memory_library::NoteComparison,
    )>,
    relationship_report: Option<rescue_core::memory_library::LinkReport>,
    relationship_backlinks: Vec<rescue_core::memory_library::NoteSummary>,
    note_stack: Vec<(u64, usize, usize)>,
    notes: Vec<rescue_core::memory_library::NoteSummary>,
    selected_note: Option<rescue_core::memory_library::LibraryNote>,
    notes_error: bool,
    import_pending: bool,
    import_source_path: Option<String>,
    vault_pending: Option<String>,
    vault_review: Option<LocalVaultReview>,
    git_pending: Option<rescue_core::git_index::ObjectFormat>,
    // A discarded result still occupies its worker slot until completion.
    // This prevents retries from racing a late callback or multiplying reads.
    git_abandoned: bool,
    git_report: Option<rescue_core::git_index::ConflictReport>,
    git_notice: String,
    git_page: usize,
    remote_pending: Option<(String, String)>,
    remote_abandoned: bool,
    remote_target: Option<String>,
    remote_report: Option<rescue_core::git_remote::RemoteRefs>,
    tree_request: Option<PublicTreeRequest>,
    tree_pending: bool,
    tree_request_id: Option<i64>,
    tree_snapshot: Option<TypedTreeSnapshot>,
    historical_checkout: Option<LocalCheckoutReview>,
    checkout_stamp: Option<CheckoutRootStamp>,
    checkout_pending: Option<i64>,
    checkout_work: Option<CheckoutWork>,
    checkout_expected: Option<CheckoutExpected>,
    checkout_outcome: Option<CheckoutOutcome>,
    checkout_history: Option<Vec<rescue_core::git_checkout_journal::CheckoutAttempt>>,
    checkout_history_page: usize,
    checkout_selection: Option<CheckoutSelectionDraft>,
    tree_report: Option<PublicTreeReport>,
    tree_notice: String,
    tree_page: usize,
    note_pick: Option<GitNotePick>,
    public_note_pending: Option<i64>,
    git_note_review: Option<LocalGitNoteReview>,
    git_note_result: Option<GitNoteImportResult>,
    remote_notice: String,
    remote_page: usize,
    notes_notice: String,
    history_page: usize,
    export_preview: Option<rescue_core::memory_export::HistoryExportPreview>,
    private_note_export: Option<LocalPrivateNoteExport>,
    reconciliation: Option<LocalReconciliation>,
    private_export_notice: Option<(u64, String)>,
    context_review: Option<LocalContextReview>,
    context_approval_sequence: Option<u64>,
    context_receipts: Vec<rescue_core::memory_context_receipt::ContextPreparationReceipt>,
    context_history_page: usize,
    // 0 idle, 1 awaiting picker, 2 exact bytes issued to platform.
    export_stage: u8,
    export_notice: String,
}
impl Controller {
    fn new(root: &Path, system_dark: bool) -> Self {
        let pref = PreferencesStore::new(root).load();
        let (theme, error) = match pref {
            Ok(p) => (p.theme(), String::new()),
            Err(e) => (
                ThemePreference::System,
                format!("Preferences unreadable; not overwritten: {e}"),
            ),
        };
        let ui = Ui::new(Some(&root.join("state")));
        let screen = if ui.project.is_some() {
            Screen::Main
        } else {
            Screen::Projects
        };
        let mut controller = Self {
            ui,
            collaboration_view: None,
            collaboration_generation: 0,
            external_coordination_view: None,
            external_generation: 0,
            root: root.to_owned(),
            screen,
            settings_return: Screen::Projects,
            theme,
            system_dark,
            error,
            draft: String::new(),
            edit_revision: None,
            provider_registration: None,
            provider_return: Screen::Main,
            provider_notice: String::new(),
            relay_preview: None,
            relay_rehearsal: None,
            relay_connection_review: None,
            relay_pairing_review: None,
            #[cfg(feature = "relay-pairing-client")]
            pairing_provision: None,

            #[cfg(feature = "relay-pairing-client")]
            relay_pairing_observation: None,
            #[cfg(feature = "relay-pairing-client")]
            paired_catalog_review: None,

            #[cfg(feature = "relay-catalog-client")]
            relay_catalog_observation: None,
            profile_snapshot: None,
            profile_snapshot_root: None,
            profile_page: 0,
            profile_registration: None,
            profile_removal: None,
            catalog: None,
            catalog_error: None,
            catalog_page: 0,
            recovery_page: 0,
            detail_from_recovery: false,
            confirmed_feedback: false,
            dependency_draft: Vec::new(),
            editor_page: 0,
            checkpoint_summary: String::new(),
            checkpoint_review: None,
            checkpoint_revisions: Vec::new(),
            history_query: String::new(),
            sync_readiness: None,
            auth_target: None,
            auth_branch: None,
            auth_pending: None,
            auth_page: 0,
            auth_notice: String::new(),
            #[cfg(feature = "authenticated-git")]
            auth_refs: None,
            #[cfg(feature = "authenticated-git")]
            auth_tree: None,
            #[cfg(feature = "authenticated-git")]
            auth_note_pick: None,
            #[cfg(feature = "authenticated-git")]
            auth_note_review: None,
            #[cfg(feature = "authenticated-git")]
            auth_note_keep: None,
            #[cfg(feature = "authenticated-git")]
            auth_kept_id: None,
            association_readiness: AssociationReadiness::Unknown,
            association_review: None,
            sync_plan: None,
            sync_plan_history: vec![],
            sync_plan_history_page: 0,
            replacement: None,
            attempt_journal: vec![],
            attempt_page: 0,
            attempt_cancel: None,
            notes_query: String::new(),
            project_notes_filter: None,
            notes_page: 0,
            note_page: 0,
            relationship_page: 0,
            compare_candidates: vec![],
            compare_result: None,
            relationship_report: None,
            relationship_backlinks: vec![],
            note_stack: vec![],
            notes: vec![],
            selected_note: None,
            notes_error: false,
            import_pending: false,
            import_source_path: None,
            vault_pending: None,
            vault_review: None,
            git_pending: None,
            git_abandoned: false,
            git_report: None,
            git_notice: String::new(),
            git_page: 0,
            remote_pending: None,
            remote_abandoned: false,
            remote_target: None,
            remote_report: None,
            tree_request: None,
            tree_pending: false,
            tree_request_id: None,
            tree_snapshot: None,
            historical_checkout: None,
            checkout_stamp: None,
            checkout_pending: None,
            checkout_work: None,
            checkout_expected: None,
            checkout_outcome: None,
            checkout_history: None,
            checkout_history_page: 0,
            checkout_selection: None,
            tree_report: None,
            tree_notice: String::new(),
            tree_page: 0,
            note_pick: None,
            public_note_pending: None,
            git_note_review: None,
            git_note_result: None,
            remote_notice: String::new(),
            remote_page: 0,
            notes_notice: String::new(),
            history_page: 0,
            export_preview: None,
            private_note_export: None,
            reconciliation: None,
            private_export_notice: None,
            context_review: None,
            context_approval_sequence: None,
            context_receipts: vec![],
            context_history_page: 0,
            export_stage: 0,
            export_notice: String::new(),
        };
        if screen == Screen::Projects {
            controller.refresh_catalog();
        }
        controller
    }
    fn refresh_catalog(&mut self) {
        self.catalog_page = 0;
        match self.store().and_then(Store::list_projects) {
            Ok(catalog) => {
                self.catalog = Some(catalog);
                self.catalog_error = None;
            }
            Err(e) => {
                self.catalog = None;
                self.catalog_error = Some(e.to_string());
            }
        }
    }
    fn back(&mut self) -> bool {
        let cmd = match self.screen {
            Screen::Projects => return false,
            Screen::AgentChat | Screen::TaskChannel | Screen::ChatCompose | Screen::TaskCompose => {
                Command::Collaboration(CollaborationCommand::Back)
            }
            Screen::ExternalCoordination | Screen::BridgeImport | Screen::BridgeReview => {
                match self.external_coordination_view.as_ref() {
                    Some(view) => Command::ExternalCoordination(ExternalCoordinationCommand::Back(
                        view.generation(),
                    )),
                    None => {
                        self.discard_external_coordination();
                        return true;
                    }
                }
            }
            Screen::Memory => Command::Action(Action::Navigate(Route::Dashboard)),
            Screen::SyncReadiness => Command::Screen(Screen::Memory),
            Screen::AuthTarget
            | Screen::AuthReview
            | Screen::AuthEntry
            | Screen::AuthRefsResult
            | Screen::AuthTreeResult
            | Screen::AuthNoteReview
            | Screen::AuthNoteReviewed
            | Screen::AuthNoteKeepReview
            | Screen::AuthNoteKept => Command::CancelAuthenticatedRefs,
            Screen::ImportPath | Screen::VaultSourcePath => Command::Screen(Screen::Notes),
            Screen::VaultSourceWaiting | Screen::VaultSourceReview => Command::CancelVaultSource,
            Screen::RemoteRefs => {
                if self.remote_pending.is_some() {
                    Command::DiscardRead
                } else {
                    Command::Screen(Screen::Memory)
                }
            }
            Screen::CheckoutHistory => Command::Screen(Screen::SyncReadiness),
            Screen::HistoricalCheckoutReview => Command::CancelHistoricalCheckout,
            Screen::CheckoutConsent | Screen::CheckoutPending | Screen::CheckoutResult => {
                Command::LeaveCheckoutPublication
            }
            Screen::RemoteTreeReview | Screen::RemoteTreeWaiting | Screen::RemoteTreeResult => {
                Command::CancelRemoteTree
            }
            Screen::AssociationAnchor | Screen::AssociationReview | Screen::AssociationSaved => {
                Command::CancelAssociation
            }
            Screen::PlanSelect | Screen::PlanReview | Screen::PlanSaved => Command::CancelSyncPlan,
            Screen::PlanHistory => Command::Screen(Screen::SyncReadiness),
            Screen::ReplacementDetails | Screen::ReplacementReview | Screen::ReplacementPlanned => {
                Command::CancelReplacement
            }
            Screen::AttemptCancelReview => Command::BackAttemptJournal,
            Screen::AttemptJournal => Command::Screen(Screen::SyncReadiness),
            Screen::GitNoteRequest
            | Screen::GitNoteWaiting
            | Screen::GitNoteReview
            | Screen::GitNoteApproved => Command::CancelPublicNote,
            Screen::GitSnapshot => {
                if self.git_pending.is_some() {
                    Command::DiscardRead
                } else {
                    Command::Screen(Screen::Memory)
                }
            }
            Screen::Notes => {
                if self.import_pending {
                    return true;
                } else {
                    Command::Screen(Screen::Memory)
                }
            }
            Screen::Note => {
                if self.note_stack.is_empty() {
                    Command::Screen(Screen::Notes)
                } else {
                    Command::ReturnFromLinkedNote
                }
            }
            Screen::Relationships | Screen::ComparePicker => Command::Screen(Screen::Note),
            Screen::CompareResult => Command::OpenCompare,
            Screen::RemoveNote => Command::Screen(Screen::Note),
            Screen::ReconcileLabel | Screen::ReconcileSelect | Screen::ReconcileResult => {
                Command::Screen(Screen::Note)
            }
            Screen::PrivateNoteExport => {
                if self.export_stage != 0 {
                    return true;
                }
                Command::Screen(Screen::Note)
            }
            Screen::ExportReview => {
                if self.export_stage != 0 {
                    return true;
                }
                Command::Screen(Screen::Memory)
            }
            Screen::ContextSelect
            | Screen::ContextReview
            | Screen::ContextApproved
            | Screen::ContextHistory => Command::Screen(Screen::Main),
            Screen::Recovery => Command::Action(Action::Navigate(Route::Dashboard)),
            Screen::NewProject => Command::Screen(Screen::Projects),
            Screen::Dependencies | Screen::Assignment | Screen::Handoff => {
                Command::Screen(Screen::Main)
            }
            Screen::CheckpointSummary | Screen::CheckpointNext | Screen::CheckpointHistory => {
                Command::Screen(Screen::Main)
            }
            Screen::Settings => Command::Screen(self.settings_return),
            Screen::ProviderReadiness => Command::LeaveProviderReadiness,
            Screen::BackendRelayReadiness => Command::CloseBackendRelayReadiness,
            Screen::RelayScopeRehearsal => Command::CloseRelayScopeRehearsal,
            Screen::RelayConnectionReview => Command::CloseRelayConnectionReview,
            Screen::RelayPairingReview => Command::CloseRelayPairingReview,
            #[cfg(feature = "relay-pairing-client")]
            Screen::RelayPairingMetadataSelection
            | Screen::RelayPairingFingerprint
            | Screen::RelayPairingCode => Command::CancelPairingProvisioning,

            #[cfg(feature = "relay-pairing-client")]
            Screen::RelayPairingObservation | Screen::RelayPairedCatalogReview => {
                Command::DiscardPairingLease
            }
            #[cfg(feature = "relay-catalog-client")]
            Screen::RelayCatalogObservation => Command::CloseRelayCatalog,
            Screen::ProviderRegistration => Command::CancelProviderRegistration,
            Screen::ProviderProfileKind
            | Screen::ProviderProfileRegistration
            | Screen::ProviderProfileRemoval => Command::CancelProviderProfileDraft,
            Screen::NewTask | Screen::NewAgent | Screen::RenameTask | Screen::Progress => {
                Command::Screen(Screen::Main)
            }
            Screen::Main
                if self.detail_from_recovery
                    && matches!(self.ui.route, Route::Detail | Route::EditTitle) =>
            {
                Command::ReturnRecovery
            }
            Screen::Main if matches!(self.ui.route, Route::Detail | Route::EditTitle) => {
                Command::Action(Action::Navigate(Route::Tasks))
            }
            Screen::Main if self.ui.route != Route::Dashboard => {
                Command::Action(Action::Navigate(Route::Dashboard))
            }
            Screen::Main => Command::Screen(Screen::Projects),
        };
        self.execute(cmd, String::new());
        true
    }
    fn dark(&self) -> bool {
        match self.theme {
            ThemePreference::System => self.system_dark,
            ThemePreference::Dark => true,
            ThemePreference::Light => false,
        }
    }
    fn store(&self) -> rescue_core::Result<&Store> {
        self.ui
            .store
            .as_ref()
            .ok_or(rescue_core::RescueError::Invalid("storage unavailable"))
    }
    fn project(&self) -> rescue_core::Result<&Project> {
        self.ui
            .project
            .as_ref()
            .ok_or(rescue_core::RescueError::Invalid("no open project"))
    }
    fn choose_screen(&mut self, screen: Screen) {
        if !screen.collaboration() {
            self.collaboration_view = None;
        }
        if !screen.external_coordination() {
            self.external_coordination_view = None;
        }
        #[cfg(feature = "relay-catalog-client")]
        let catalog_screen = screen == Screen::RelayCatalogObservation;
        #[cfg(not(feature = "relay-catalog-client"))]
        let catalog_screen = false;
        #[cfg(feature = "relay-catalog-client")]
        if !catalog_screen {
            self.relay_catalog_observation = None;
        }
        #[cfg(feature = "relay-pairing-client")]
        let pairing_screen = matches!(
            screen,
            Screen::RelayPairingObservation
                | Screen::RelayPairedCatalogReview
                | Screen::RelayPairingMetadataSelection
                | Screen::RelayPairingFingerprint
                | Screen::RelayPairingCode
        );
        #[cfg(not(feature = "relay-pairing-client"))]
        let pairing_screen = false;
        #[cfg(feature = "relay-pairing-client")]
        {
            if !matches!(
                screen,
                Screen::RelayPairingMetadataSelection
                    | Screen::RelayPairingFingerprint
                    | Screen::RelayPairingCode
            ) {
                self.pairing_provision = None;
            }
            if screen != Screen::RelayPairingObservation {
                self.relay_pairing_observation = None;
            }
            if screen != Screen::RelayPairedCatalogReview {
                self.paired_catalog_review = None;
            }
        }
        if !catalog_screen
            && !pairing_screen
            && !matches!(
                screen,
                Screen::BackendRelayReadiness
                    | Screen::RelayScopeRehearsal
                    | Screen::RelayConnectionReview
                    | Screen::RelayPairingReview
            )
        {
            self.relay_preview = None;
        }
        if screen != Screen::RelayPairingReview {
            self.relay_pairing_review = None;
        }
        if screen != Screen::RelayConnectionReview {
            self.relay_connection_review = None;
        }
        if screen != Screen::RelayScopeRehearsal {
            self.relay_rehearsal = None;
        }
        if screen != Screen::ProviderProfileRegistration {
            self.profile_registration = None;
        }
        if screen != Screen::ProviderProfileRemoval {
            self.profile_removal = None;
        }
        if !matches!(
            screen,
            Screen::ProviderReadiness
                | Screen::ProviderRegistration
                | Screen::ProviderProfileKind
                | Screen::ProviderProfileRegistration
                | Screen::ProviderProfileRemoval
        ) {
            self.profile_snapshot = None;
            self.profile_snapshot_root = None;
            self.profile_page = 0;
        }
        if screen != Screen::ProviderRegistration {
            self.provider_registration = None;
        }
        if !matches!(
            screen,
            Screen::ProviderReadiness
                | Screen::ProviderRegistration
                | Screen::ProviderProfileKind
                | Screen::ProviderProfileRegistration
                | Screen::ProviderProfileRemoval
        ) {
            self.provider_notice.clear();
        }
        if !matches!(
            screen,
            Screen::AuthReview
                | Screen::AuthEntry
                | Screen::AuthRefsResult
                | Screen::AuthTreeResult
                | Screen::AuthNoteReview
                | Screen::AuthNoteReviewed
                | Screen::AuthNoteKeepReview
                | Screen::AuthNoteKept
        ) {
            self.auth_target = None;
            self.auth_branch = None;
        }
        if screen != Screen::AuthEntry {
            self.auth_pending = None;
        }
        if !matches!(
            screen,
            Screen::AuthRefsResult
                | Screen::AuthTreeResult
                | Screen::AuthNoteReview
                | Screen::AuthNoteReviewed
                | Screen::AuthNoteKeepReview
                | Screen::AuthNoteKept
        ) {
            self.auth_notice.clear();
            self.auth_page = 0;
        }
        if screen != Screen::AuthRefsResult {
            #[cfg(feature = "authenticated-git")]
            {
                self.auth_refs = None;
            }
        }
        #[cfg(feature = "authenticated-git")]
        if screen != Screen::AuthTreeResult {
            self.auth_tree = None;
        }
        #[cfg(feature = "authenticated-git")]
        {
            if !matches!(
                screen,
                Screen::AuthReview
                    | Screen::AuthEntry
                    | Screen::AuthNoteReview
                    | Screen::AuthNoteKeepReview
            ) {
                self.auth_note_pick = None;
            }
            if screen != Screen::AuthNoteReview {
                self.auth_note_review = None;
            }
            if screen != Screen::AuthNoteKeepReview {
                self.auth_note_keep = None;
            }
            if screen != Screen::AuthNoteKept {
                self.auth_kept_id = None;
            }
        }

        if screen == Screen::Settings && self.screen != Screen::Settings {
            self.settings_return = self.screen;
        }
        if screen == Screen::Recovery && self.screen != Screen::Recovery {
            self.recovery_page = 0;
            self.ui.refresh();
            self.detail_from_recovery = false;
        }
        if screen == Screen::CheckpointSummary {
            self.checkpoint_summary.clear();
        }
        if screen != Screen::RemoteTreeResult {
            self.checkout_selection = None;
        }
        if !matches!(
            screen,
            Screen::HistoricalCheckoutReview | Screen::CheckoutConsent
        ) {
            self.historical_checkout = None;
        }
        if screen != Screen::CheckoutConsent {
            self.checkout_stamp = None;
        }
        if screen != Screen::CheckoutPending {
            self.checkout_pending = None;
            self.checkout_work = None;
        }
        if !matches!(screen, Screen::CheckoutPending | Screen::CheckoutResult) {
            self.checkout_expected = None;
        }
        if screen != Screen::CheckoutResult {
            self.checkout_outcome = None;
        }
        if screen != Screen::CheckoutHistory {
            self.checkout_history = None;
            self.checkout_history_page = 0;
        }

        if screen != Screen::VaultSourceReview {
            self.vault_review = None;
        }
        if screen != Screen::VaultSourceWaiting {
            self.vault_pending = None;
        }
        if screen != Screen::ContextApproved {
            self.context_approval_sequence = None;
        }
        if screen != Screen::ContextHistory {
            self.context_receipts.clear();
            self.context_history_page = 0;
        }
        if !matches!(screen, Screen::ContextSelect | Screen::ContextReview) {
            self.context_review = None;
        }
        if screen != Screen::PrivateNoteExport {
            self.private_note_export = None;
        }
        if !matches!(
            screen,
            Screen::ReconcileLabel | Screen::ReconcileSelect | Screen::ReconcileResult
        ) {
            self.reconciliation = None;
        }
        if !matches!(screen, Screen::Note | Screen::PrivateNoteExport) {
            self.private_export_notice = None;
        }
        if self.screen == Screen::ExportReview && screen != Screen::ExportReview {
            self.export_preview = None;
        }
        if screen != Screen::GitSnapshot {
            self.git_report = None;
            self.git_notice.clear();
            self.git_page = 0;
        }
        if !matches!(
            screen,
            Screen::GitNoteRequest
                | Screen::GitNoteWaiting
                | Screen::GitNoteReview
                | Screen::GitNoteApproved
        ) {
            self.note_pick = None;
        }
        if screen != Screen::GitNoteWaiting {
            self.public_note_pending = None;
        }
        if screen != Screen::GitNoteReview {
            self.git_note_review = None;
        }
        if screen != Screen::GitNoteApproved {
            self.git_note_result = None;
        }
        if !matches!(
            screen,
            Screen::PlanSelect | Screen::PlanReview | Screen::PlanSaved
        ) {
            self.sync_plan = None;
        }
        if !matches!(
            screen,
            Screen::ReplacementDetails | Screen::ReplacementReview | Screen::ReplacementPlanned
        ) {
            self.replacement = None;
        }
        if !matches!(screen, Screen::AttemptJournal | Screen::AttemptCancelReview) {
            self.attempt_journal.clear();
            self.attempt_page = 0;
        }
        if screen != Screen::AttemptCancelReview {
            self.attempt_cancel = None;
        }
        if screen != Screen::PlanHistory {
            self.sync_plan_history.clear();
            self.sync_plan_history_page = 0;
        }
        if !matches!(
            screen,
            Screen::AssociationAnchor | Screen::AssociationReview | Screen::AssociationSaved
        ) {
            self.association_review = None;
        }
        if !matches!(
            screen,
            Screen::RemoteTreeResult
                | Screen::HistoricalCheckoutReview
                | Screen::CheckoutConsent
                | Screen::AssociationAnchor
                | Screen::AssociationReview
                | Screen::AssociationSaved
                | Screen::PlanSelect
                | Screen::PlanReview
                | Screen::PlanSaved
                | Screen::ReplacementDetails
                | Screen::ReplacementReview
                | Screen::ReplacementPlanned
        ) {
            self.tree_snapshot = None;
        }
        if !matches!(
            screen,
            Screen::RemoteTreeReview
                | Screen::RemoteTreeWaiting
                | Screen::RemoteTreeResult
                | Screen::HistoricalCheckoutReview
                | Screen::CheckoutConsent
                | Screen::AssociationAnchor
                | Screen::AssociationReview
                | Screen::AssociationSaved
                | Screen::PlanSelect
                | Screen::PlanReview
                | Screen::PlanSaved
                | Screen::ReplacementDetails
                | Screen::ReplacementReview
                | Screen::ReplacementPlanned
                | Screen::GitNoteRequest
                | Screen::GitNoteWaiting
                | Screen::GitNoteReview
                | Screen::GitNoteApproved
        ) {
            self.tree_request = None;
            self.tree_report = None;
            self.tree_notice.clear();
            self.tree_page = 0;
        }
        if screen != Screen::RemoteTreeWaiting {
            self.tree_pending = false;
            self.tree_request_id = None;
        }
        if !matches!(
            screen,
            Screen::RemoteRefs
                | Screen::RemoteTreeReview
                | Screen::RemoteTreeWaiting
                | Screen::RemoteTreeResult
                | Screen::HistoricalCheckoutReview
                | Screen::CheckoutConsent
                | Screen::AssociationAnchor
                | Screen::AssociationReview
                | Screen::AssociationSaved
                | Screen::PlanSelect
                | Screen::PlanReview
                | Screen::PlanSaved
                | Screen::ReplacementDetails
                | Screen::ReplacementReview
                | Screen::ReplacementPlanned
                | Screen::GitNoteRequest
                | Screen::GitNoteWaiting
                | Screen::GitNoteReview
                | Screen::GitNoteApproved
        ) {
            self.remote_report = None;
            self.remote_target = None;
            self.remote_notice.clear();
            self.remote_page = 0;
        }
        if screen == Screen::Memory {
            self.project_notes_filter = None;
            self.ui.refresh();
        }
        if screen == Screen::SyncReadiness {
            self.ui.refresh();
            self.refresh_sync_readiness();
        } else {
            self.sync_readiness = None;
            self.association_readiness = AssociationReadiness::Unknown;
        }
        if screen == Screen::Notes {
            self.refresh_notes();
        }
        if !matches!(
            screen,
            Screen::Note
                | Screen::PrivateNoteExport
                | Screen::ReconcileLabel
                | Screen::ReconcileSelect
                | Screen::ReconcileResult
                | Screen::RemoveNote
                | Screen::Relationships
                | Screen::ComparePicker
                | Screen::CompareResult
        ) {
            self.selected_note = None;
            self.note_stack.clear();
            self.relationship_report = None;
            self.relationship_backlinks.clear();
        }
        if !matches!(screen, Screen::ComparePicker | Screen::CompareResult) {
            self.compare_candidates.clear();
            self.compare_result = None;
        }
        self.screen = screen;
        self.dependency_draft.clear();
        self.editor_page = 0;
        if screen == Screen::Dependencies
            && let Some((project, task)) = self.ui.project.as_ref().zip(self.ui.current_task())
        {
            self.dependency_draft = project.workflow().dependencies(task.id()).to_vec();
        }
        if screen == Screen::Projects {
            self.refresh_catalog();
        }
        self.draft.clear();
        if screen == Screen::RemoteRefs {
            self.draft = self.remote_target.clone().unwrap_or_default();
        }
        self.edit_revision = self.ui.project.as_ref().map(Project::revision);
        if screen == Screen::RenameTask {
            self.ui
                .activate(Action::EditTitle, Layout::for_view(360, 640));
            self.draft = self
                .ui
                .title_draft
                .as_ref()
                .map(|(_, s)| s.clone())
                .unwrap_or_default();
        }
        if screen == Screen::Progress {
            self.draft = self
                .ui
                .current_task()
                .and_then(|t| t.reported_progress())
                .map(|v| v.to_string())
                .unwrap_or_default();
        }
    }
    fn execute(&mut self, cmd: Command, input: String) {
        if self.checkout_selection.as_ref().is_some_and(|draft| {
            self.checkout_project_identity().ok().as_ref() != Some(&draft.project)
                || self
                    .tree_snapshot
                    .as_ref()
                    .is_none_or(|s| s.source().origin() != draft.origin)
                || draft
                    .picks
                    .iter()
                    .any(|p| self.current_note_pick(&p.path).as_ref() != Some(p))
        }) {
            self.discard_checkout_review();
            self.error = "Checkout selection scope changed; discarded.".into();
            return;
        }

        if self.export_stage != 0
            || self.import_pending
            || (self.auth_pending.is_some() && !matches!(cmd, Command::CancelAuthenticatedRefs))
            || (self.public_note_pending.is_some() && !matches!(cmd, Command::CancelPublicNote))
            || (self.tree_pending && !matches!(cmd, Command::CancelRemoteTree))
            || (self.vault_pending.is_some() && !matches!(cmd, Command::CancelVaultSource))
            || (!matches!(cmd, Command::DiscardRead)
                && ((self.git_pending.is_some() && !self.git_abandoned)
                    || (self.remote_pending.is_some() && !self.remote_abandoned)))
        {
            return;
        }
        self.error.clear();
        self.confirmed_feedback = false;
        if let Command::Collaboration(command) = cmd {
            if let Err(error) = self.collaboration_action(command, input) {
                self.error = error.to_string();
            }
            return;
        }
        if self.screen.collaboration() {
            self.discard_collaboration();
        }
        if let Command::ExternalCoordination(command) = cmd {
            if let Err(error) = self.external_coordination_action(command, &input) {
                self.error = error.to_string();
            }
            return;
        }
        if self.screen.external_coordination() {
            self.discard_external_coordination();
        }
        if self.git_pending.is_some()
            && matches!(
                cmd,
                Command::BeginImport
                    | Command::BeginImportPath
                    | Command::BeginVaultSource
                    | Command::BeginExport
            )
        {
            self.error = "Previous document read still finishing; retry when it finishes.".into();
            return;
        }
        if self.screen == Screen::AuthTarget && matches!(cmd, Command::ReviewAuthenticatedTarget) {
            self.auth_target = None;
            self.draft.clear();
            #[cfg(feature = "authenticated-git")]
            {
                if input.len() <= 201
                    && let Some((owner, repo)) = input.trim().split_once('/')
                    && crate::credential_read::ReadScope::refs(owner, repo).is_some()
                {
                    self.auth_target = Some((owner.to_owned(), repo.to_owned()));
                }
            }
            if self.auth_target.is_none() {
                self.error="Enter only the GitHub owner/repository label. Credentials are accepted only in the separate masked entry.".into();
                return;
            }
        }
        if matches!(cmd, Command::SearchNotes) {
            if input.len() > 256 || input.chars().any(char::is_control) {
                self.error =
                    "Search must be 256 bytes or fewer, without control characters.".into();
                return;
            }
            self.notes_query = input.trim().to_owned();
        }
        if matches!(cmd, Command::SaveProviderProfile) {
            self.draft.clear();
            if self.screen != Screen::ProviderProfileRegistration || !valid_profile_label(&input) {
                self.error="Use a non-secret ASCII profile label (1–64 bytes), never credentials, URLs or tokens.".into();
                return;
            }
            self.draft = input.clone();
        }
        if matches!(cmd, Command::SaveProviderAgent) {
            self.draft.clear();
            if self.screen != Screen::ProviderRegistration || !valid_provider_display_name(&input) {
                self.error="Enter a short human-readable agent display name, never a token, password, email or URL.".into();
                return;
            }
            self.draft = input.clone();
        }
        if matches!(cmd, Command::SearchHistory) {
            if input.len() > 256 || input.chars().any(char::is_control) {
                self.error =
                    "Search must be 256 bytes or fewer, without control characters.".into();
                return;
            }
            self.history_query = input.trim().to_owned();
        }
        if matches!(
            self.screen,
            Screen::RemoteRefs
                | Screen::ImportPath
                | Screen::VaultSourcePath
                | Screen::ReconcileLabel
                | Screen::NewProject
                | Screen::NewTask
                | Screen::NewAgent
                | Screen::RenameTask
                | Screen::Progress
                | Screen::CheckpointSummary
                | Screen::CheckpointNext
                | Screen::ReplacementDetails
        ) {
            // Bound raw untrusted keyboard input before retaining it.
            if input.len() > 4096 {
                self.error = "Input is too long; nothing saved".into();
                return;
            }
            self.draft = input;
        }
        let before = self.ui.project.as_ref().map(Project::revision);
        let feedback_action = matches!(
            cmd,
            Command::Action(
                Action::Assign
                    | Action::Start
                    | Action::Interrupt
                    | Action::Handoff
                    | Action::Complete
                    | Action::ReportProgress
            ) | Command::SaveProgress
        );
        if let Err(e) = self.apply(cmd) {
            self.error = e.to_string();
        } else {
            self.confirmed_feedback = feedback_action
                && matches!(
                    self.ui.status,
                    "LOCAL CHECKPOINT SAVED" | "HANDOFF PACKAGE SAVED"
                )
                && before.is_some()
                && self.ui.project.as_ref().map(Project::revision) != before;
        }
    }
    fn memory_library(&self) -> rescue_core::memory_library::MemoryLibrary {
        rescue_core::memory_library::MemoryLibrary::new(&self.root)
    }
    #[cfg(feature = "authenticated-git")]
    fn auth_scope(&self) -> Option<crate::credential_read::ReadScope> {
        let (owner, repo) = self.auth_target.as_ref()?;
        match &self.auth_branch {
            Some((branch, oid)) => {
                if let Some(pick) = &self.auth_note_pick {
                    if !pick.matches_target(self.auth_target.as_ref(), self.auth_branch.as_ref()) {
                        return None;
                    }
                    crate::credential_read::ReadScope::note(
                        owner, repo, branch, oid, &pick.path, &pick.blob,
                    )
                } else {
                    crate::credential_read::ReadScope::tree(owner, repo, branch, oid)
                }
            }
            None if self.auth_note_pick.is_none() => {
                crate::credential_read::ReadScope::refs(owner, repo)
            }
            None => None,
        }
    }
    fn discard_auth_state(&mut self) -> bool {
        if matches!(
            self.screen,
            Screen::AuthTarget
                | Screen::AuthReview
                | Screen::AuthEntry
                | Screen::AuthRefsResult
                | Screen::AuthTreeResult
                | Screen::AuthNoteReview
                | Screen::AuthNoteReviewed
                | Screen::AuthNoteKeepReview
                | Screen::AuthNoteKept
        ) {
            self.choose_screen(Screen::SyncReadiness);
            true
        } else {
            false
        }
    }
    #[cfg(feature = "authenticated-git")]
    fn finish_authenticated_refs(
        &mut self,
        id: i64,
        status: i32,
        outcome: Option<crate::credential_read::ReadOutcome>,
    ) {
        use crate::credential_read::ReadObservation;
        use rescue_core::git_authenticated_transport::GitAuthError;
        if self.screen != Screen::AuthEntry || self.auth_pending != Some(id) {
            return;
        }
        self.auth_pending = None;
        self.auth_refs = None;
        self.auth_tree = None;
        self.auth_page = 0;
        self.auth_notice=match (status,outcome){
            (1,Some(Ok(ReadObservation::Refs(refs)))) if self.auth_note_pick.is_none() && self.auth_branch.is_none() && self.auth_target.as_ref().is_some_and(|(owner,repo)|refs.owner()==owner && refs.repo()==repo)=>{
                self.auth_refs=Some(refs);
                "Credentialed repository references observed. This is a historical read, not proof of account ownership or a connected account.".into()
            }
            (1,Some(Ok(ReadObservation::Tree(tree)))) if self.auth_note_pick.is_none() && self.auth_target.as_ref().is_some_and(|(owner,repo)|tree.owner()==owner && tree.repo()==repo) && self.auth_branch.as_ref().is_some_and(|(branch,oid)|tree.branch()==branch && tree.commit_id()==oid)=>{
                self.auth_tree=Some(tree);
                "Credentialed depth-one selected tree structurally validated at the reviewed commit. Historical observation only; no parent history, account connection, import or sync.".into()
            }
            (1,Some(Ok(ReadObservation::Note(review)))) if self.auth_note_pick.as_ref().is_some_and(|pick|pick.matches_target(self.auth_target.as_ref(),self.auth_branch.as_ref())&&pick.matches_review(&review))=>{
                if let Some(coverage)=AuthNoteCoverage::new(review.body()){
                    let digest=review.digest().to_owned();
                    self.auth_note_review=Some(AuthNoteReview{review,digest,coverage});
                    "Exact selected credentialed Markdown bytes retrieved for ephemeral review. No private copy has been saved.".into()
                }else{"Credentialed note review exceeds safe display bounds; content discarded.".into()}
            }
            (1,Some(Err(GitAuthError::Unauthorized)))=>"Credentials rejected or access forbidden. No retry made; enter a fresh reviewed request.".into(),
            (1,Some(Err(GitAuthError::InvalidCredential|GitAuthError::InvalidScope)))=>"Credential or reviewed target was invalid. No account connection established.".into(),
            (1,Some(Err(GitAuthError::RateLimited)))=>"Repository read rate limited. No retry made.".into(),
            (0,_)=>"One-time read cancelled; result and credentials discarded. A running request may already have contacted the reviewed host.".into(),
            _=>"Credentialed read not confirmed. No result retained; the target, connection or a response limit may be unavailable, or another request may still be finishing.".into(),
        };
        self.choose_screen(if self.auth_note_pick.is_some() {
            Screen::AuthNoteReview
        } else if self.auth_branch.is_some() {
            Screen::AuthTreeResult
        } else {
            Screen::AuthRefsResult
        });
    }
    fn sync_store(&self) -> rescue_core::memory_sync_state::SyncStateStore {
        rescue_core::memory_sync_state::SyncStateStore::new(&self.root)
    }
    fn refresh_sync_readiness(&mut self) {
        self.sync_readiness = self.memory_library().list().ok().map(|notes| {
            SyncReadinessFacts::from_notes(&notes, self.ui.project.as_ref().map(Project::id))
        });
        self.association_readiness = if let Some(project) = self.ui.project.as_ref() {
            match self
                .store()
                .and_then(|db| self.sync_store().association(db, project.id()))
            {
                Ok(Some(a)) => AssociationReadiness::Recorded(Box::new(a)),
                Ok(None) => AssociationReadiness::NotRecorded,
                Err(_) => AssociationReadiness::Unknown,
            }
        } else {
            AssociationReadiness::NoProject
        };
    }
    fn refresh_notes(&mut self) {
        let library = self.memory_library();
        let result = if self.notes_query.is_empty() {
            library.list()
        } else {
            library.search(&self.notes_query)
        };
        match result {
            Ok(mut notes) => {
                if let Some(project) = &self.project_notes_filter {
                    notes.retain(|note| note.project_ids.contains(project));
                }
                self.notes = notes;
                self.notes_error = false;
                self.notes_page = self.notes_page.min(self.notes.len().div_ceil(6).max(1) - 1);
            }
            Err(_) => {
                self.notes.clear();
                self.notes_error = true;
            }
        }
    }
    fn refresh_relationships(&mut self) -> rescue_core::Result<()> {
        let id = self
            .selected_note
            .as_ref()
            .ok_or(rescue_core::RescueError::Invalid("note unavailable"))?
            .id;
        let store = self.memory_library();
        let report = store
            .links(id)
            .map_err(|_| rescue_core::RescueError::Invalid("local links unavailable"))?;
        let backlinks = store
            .backlinks(id)
            .map_err(|_| rescue_core::RescueError::Invalid("local backlinks unavailable"))?;
        self.relationship_report = Some(report);
        self.relationship_backlinks = backlinks;
        Ok(())
    }
    fn follow_local(&mut self, id: u64) -> rescue_core::Result<()> {
        if self.note_stack.len() >= 16 {
            return Err(rescue_core::RescueError::Invalid(
                "linked note navigation limit; go back first",
            ));
        }
        let previous = self
            .selected_note
            .as_ref()
            .ok_or(rescue_core::RescueError::Invalid("note unavailable"))?
            .id;
        let note = self
            .memory_library()
            .get(id)
            .map_err(|_| rescue_core::RescueError::Invalid("linked note no longer available"))?;
        if previous == id {
            self.screen = Screen::Note;
            return Ok(());
        }
        self.note_stack
            .push((previous, self.note_page, self.relationship_page));
        self.selected_note = Some(note);
        self.note_page = 0;
        self.screen = Screen::Note;
        Ok(())
    }
    fn finish_remote(&mut self, bytes: &[u8]) {
        if self.remote_pending.take().is_none() {
            return;
        }
        if std::mem::take(&mut self.remote_abandoned) || self.screen != Screen::RemoteRefs {
            if self.screen == Screen::RemoteRefs {
                self.error.clear();
            }
            return;
        }
        self.remote_report = None;
        self.remote_page = 0;
        self.remote_notice = match rescue_core::git_remote::parse_advertisement(bytes) {
            Ok(report) => { self.remote_report=Some(report); "Remote refs observed. No repository changes.".into() }
            Err(_) => "Unable to verify anonymous remote refs. Check repository name, connectivity or TLS; no credentials sent.".into(),
        };
    }
    fn finish_remote_tree(&mut self, json: &str, status: i32) {
        if self.screen != Screen::RemoteTreeWaiting || !self.tree_pending {
            return;
        }
        self.tree_pending = false;
        self.tree_request_id = None;
        self.tree_snapshot = None;
        self.tree_report = None;
        self.tree_page = 0;
        let report = if status == 1 && !json.is_empty() && json.len() <= MAX_TREE_REPORT_JSON_BYTES
        {
            serde_json::from_str::<PublicTreeReport>(json)
                .ok()
                .filter(|r| {
                    self.tree_request
                        .as_ref()
                        .is_some_and(|req| r.matches_request(req))
                })
        } else {
            None
        };
        self.tree_notice = if report.is_some() {
            "Selected commit snapshot validated. Metadata only; no import.".into()
        } else if status == 0 {
            "Tree inspection cancelled; no result retained.".into()
        } else {
            "Unable to validate the selected snapshot. The branch may have changed, an earlier request may still be finishing, or a Git format/size limit may apply. Recheck refs before another attempt.".into()
        };
        self.tree_report = report;
        self.choose_screen(Screen::RemoteTreeResult);
    }

    fn finish_typed_remote_tree(
        &mut self,
        id: i64,
        json: &str,
        snapshot: Option<TypedTreeSnapshot>,
        status: i32,
    ) {
        if self.screen != Screen::RemoteTreeWaiting
            || self.tree_request_id != Some(id)
            || !self.tree_pending
        {
            return;
        }
        let exact = status == 1
            && json.len() <= MAX_TREE_REPORT_JSON_BYTES
            && self
                .tree_request
                .as_ref()
                .zip(snapshot.as_ref())
                .is_some_and(|(request, snapshot)| {
                    tree_report_from_snapshot(snapshot, request).as_ref()
                        == serde_json::from_str::<PublicTreeReport>(json).ok().as_ref()
                        && tree_report_from_snapshot(snapshot, request).is_some()
                });
        if exact {
            self.finish_remote_tree(json, 1);
            if self.tree_report.is_some() {
                self.tree_snapshot = snapshot;
            }
        } else {
            self.finish_remote_tree("", 2);
        }
    }

    fn current_note_pick(&self, path: &str) -> Option<GitNotePick> {
        let request = self.tree_request.as_ref()?;
        let report = self.tree_report.as_ref()?;
        if !report.matches_request(request) {
            return None;
        }
        let item = report.markdown.iter().find(|n| n.path == path)?;
        Some(GitNotePick {
            request: request.clone(),
            root_tree_id: report.root_tree_id.clone(),
            path: item.path.clone(),
            blob_id: item.object_id.clone(),
            byte_count: item.byte_count,
        })
    }

    fn checkout_project_identity(&self) -> rescue_core::Result<Option<(String, u64)>> {
        match self.ui.project.as_ref() {
            Some(project) => {
                let fresh = self.store()?.load(project.id())?;
                if fresh.revision() != project.revision() {
                    return Err(rescue_core::RescueError::Invalid(
                        "project changed; refresh first",
                    ));
                }
                Ok(Some((project.id().to_owned(), project.revision())))
            }
            None => Ok(None),
        }
    }
    fn checkout_current_page_pick(
        &self,
        path: &str,
        blob: &str,
    ) -> rescue_core::Result<GitNotePick> {
        if self.screen != Screen::RemoteTreeResult {
            return Err(rescue_core::RescueError::Invalid(
                "open retained historical tree first",
            ));
        }
        let pick = self
            .current_note_pick(path)
            .filter(|p| p.blob_id == blob)
            .ok_or(rescue_core::RescueError::Invalid(
                "selected path/blob changed",
            ))?;
        let report = self
            .tree_report
            .as_ref()
            .ok_or(rescue_core::RescueError::Invalid("tree report unavailable"))?;
        let snapshot = self
            .tree_snapshot
            .as_ref()
            .ok_or(rescue_core::RescueError::Invalid(
                "typed snapshot unavailable",
            ))?;
        if !report
            .markdown
            .iter()
            .skip(self.tree_page * 6)
            .take(6)
            .any(|n| n.path == path && n.object_id == blob)
            || tree_report_from_snapshot(snapshot, &pick.request).as_ref() != Some(report)
        {
            return Err(rescue_core::RescueError::Invalid(
                "select exact eligible item on current page",
            ));
        }
        Ok(pick)
    }
    fn prepare_checkout_review(
        &mut self,
        mut picks: Vec<GitNotePick>,
        project: Option<(String, u64)>,
    ) -> rescue_core::Result<()> {
        picks.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        let first = picks.first().ok_or(rescue_core::RescueError::Invalid(
            "select at least one Markdown path",
        ))?;
        let snapshot = self
            .tree_snapshot
            .as_ref()
            .ok_or(rescue_core::RescueError::Invalid(
                "typed snapshot unavailable",
            ))?;
        let destination = rescue_core::git_checkout_journal::generate_destination_id()?;
        let selections = picks
            .iter()
            .map(|p| rescue_core::git_checkout_rehearsal::CheckoutSelection {
                path: &p.path,
                blob_id: &p.blob_id,
            })
            .collect::<Vec<_>>();
        let plan = rescue_core::git_checkout_rehearsal::prepare_private_checkout(
            snapshot,
            &first.request.reviewed_oid,
            &destination,
            &selections,
        )
        .map_err(|_| {
            rescue_core::RescueError::Invalid(
                "selected Markdown subset not eligible for checkout planning",
            )
        })?;
        let mut ranges = vec![];
        let mut note_indices = vec![];
        for i in 0..picks.len() {
            let body = plan
                .review_note_body(i)
                .ok_or(rescue_core::RescueError::Invalid("exact note unavailable"))?;
            let pages = bounded_inert_note_ranges(body).ok_or(
                rescue_core::RescueError::Invalid("note exceeds safe review bounds"),
            )?;
            note_indices.extend(std::iter::repeat_n(i, pages.len()));
            ranges.extend(pages);
        }
        let mut visited = vec![false; ranges.len()];
        visited[0] = true;
        let digest = plan.digest().to_owned();
        let review = LocalCheckoutReview {
            picks,
            note_indices,
            project,
            plan,
            digest,
            ranges,
            visited,
            page: 0,
        };
        if !self.checkout_review_current(&review) {
            return Err(rescue_core::RescueError::Invalid(
                "checkout review source changed",
            ));
        }
        self.historical_checkout = Some(review);
        self.choose_screen(Screen::HistoricalCheckoutReview);
        Ok(())
    }

    fn checkout_review_current(&self, r: &LocalCheckoutReview) -> bool {
        let Some(snapshot) = self.tree_snapshot.as_ref() else {
            return false;
        };
        let m = r.plan.manifest();
        !r.picks.is_empty()
            && self
                .ui
                .project
                .as_ref()
                .map(|p| (p.id().to_owned(), p.revision()))
                == r.project
            && snapshot.source().owner() == m.owner()
            && snapshot.source().repo() == m.repo()
            && snapshot.source().branch() == m.branch()
            && snapshot.source().commit_id() == m.commit_id()
            && snapshot.snapshot().root_tree_id() == m.root_tree_id()
            && snapshot.source().origin() == m.origin()
            && m.entries().len() == r.picks.len()
            && r.plan.digest() == r.digest
            && r.picks
                .iter()
                .zip(m.entries())
                .enumerate()
                .all(|(i, (pick, entry))| {
                    self.current_note_pick(&pick.path).as_ref() == Some(pick)
                        && m.owner() == pick.request.owner
                        && m.repo() == pick.request.repo
                        && m.branch() == pick.request.branch
                        && m.commit_id() == pick.request.reviewed_oid
                        && m.root_tree_id() == pick.root_tree_id
                        && entry.path() == pick.path
                        && entry.blob_id() == pick.blob_id
                        && entry.byte_count() == pick.byte_count
                        && r.plan
                            .review_note_body(i)
                            .is_some_and(|body| body.len() == pick.byte_count)
                })
    }
    // Called before the first resume/configuration redraw. While paused Java
    // detaches/protects the old hierarchy; Rust drops the plan on resume/destroy.
    fn discard_checkout_review(&mut self) -> bool {
        if matches!(
            self.screen,
            Screen::HistoricalCheckoutReview
                | Screen::CheckoutConsent
                | Screen::CheckoutPending
                | Screen::CheckoutResult
        ) || self.historical_checkout.is_some()
            || self.checkout_selection.is_some()
        {
            self.choose_screen(Screen::SyncReadiness);
            true
        } else {
            false
        }
    }

    fn checkout_complete(&self, r: &LocalCheckoutReview) -> bool {
        if r.ranges.is_empty()
            || r.ranges.len() != r.visited.len()
            || r.note_indices.len() != r.ranges.len()
            || r.page + 1 != r.ranges.len()
            || !r.visited.iter().all(|v| *v)
            || !self.checkout_review_current(r)
        {
            return false;
        }
        let mut offset = 0;
        for i in 0..r.picks.len() {
            let Some(ranges) = r
                .plan
                .review_note_body(i)
                .and_then(bounded_inert_note_ranges)
            else {
                return false;
            };
            let end = offset + ranges.len();
            if r.ranges.get(offset..end) != Some(ranges.as_slice())
                || !r
                    .note_indices
                    .get(offset..end)
                    .is_some_and(|indices| indices.iter().all(|n| *n == i))
            {
                return false;
            }
            offset = end;
        }
        offset == r.ranges.len()
    }
    fn finish_checkout_publication(&mut self, id: i64, outcome: Option<CheckoutOutcome>) {
        if self.screen != Screen::CheckoutPending || self.checkout_pending != Some(id) {
            return;
        }
        let outcome = match outcome {
            Some(CheckoutOutcome::Report(r))
                if self
                    .checkout_expected
                    .as_ref()
                    .is_some_and(|expected| expected.matches(&r)) =>
            {
                CheckoutOutcome::Report(r)
            }
            Some(CheckoutOutcome::NotStarted) => CheckoutOutcome::NotStarted,
            _ => CheckoutOutcome::Uncertain,
        };
        self.checkout_outcome = Some(outcome);
        self.choose_screen(Screen::CheckoutResult);
    }

    fn finish_public_note(
        &mut self,
        request_id: i64,
        candidate: Option<GitNoteCandidate>,
        status: i32,
    ) {
        if self.screen != Screen::GitNoteWaiting || self.public_note_pending != Some(request_id) {
            return;
        }
        self.public_note_pending = None;
        if status == 1
            && let Some(candidate) = candidate
            && let Some(pick) = &self.note_pick
            && self.current_note_pick(&pick.path).as_ref() == Some(pick)
            && pick.matches_candidate(&candidate)
            && (cfg!(test)
                || candidate.review().source().origin()
                    == rescue_core::git_note_review::GitNoteOrigin::PublicGitHubShallowFetch)
        {
            let review = candidate.review();
            let ranges = context_page_ranges(review.body());
            let digest = review.digest().to_owned();
            if !ranges.is_empty() {
                let mut viewed = vec![false; ranges.len()];
                viewed[0] = true;
                self.git_note_review = Some(LocalGitNoteReview {
                    candidate,
                    digest,
                    ranges,
                    viewed,
                    page: 0,
                });
                self.choose_screen(Screen::GitNoteReview);
                return;
            }
        }
        self.choose_screen(Screen::RemoteTreeResult);
        self.error = "Unable to validate the exact selected Git note. The branch may have changed, a request may still be finishing, or a bound may apply. No copy imported.".into();
    }

    fn finish_git_index(&mut self, bytes: &[u8], status: i32) {
        let Some(format) = self.git_pending.take() else {
            return;
        };
        if std::mem::take(&mut self.git_abandoned) || self.screen != Screen::GitSnapshot {
            if self.screen == Screen::GitSnapshot {
                self.error.clear();
            }
            return;
        }
        self.git_report = None;
        self.git_page = 0;
        self.git_notice = match status {
            0 => "Selection cancelled.".into(),
            1 => match rescue_core::git_index::inspect_bytes(bytes, format) {
                Ok(report) => {
                    self.git_report = Some(report);
                    "Snapshot checked. No files changed.".into()
                }
                Err(_) => {
                    "Invalid or unsupported Git index. Check hash format, size, and index type."
                        .into()
                }
            },
            _ => "Could not read selected index. No snapshot retained.".into(),
        };
    }
    fn finish_import(&mut self, text: &str, status: i32) {
        if !self.import_pending || self.screen != Screen::Notes {
            return;
        }
        self.import_pending = false;
        let source_path = self.import_source_path.take();
        self.notes_notice=match status {
            0=>"Import cancelled.".into(),
            1=>match self.memory_library().import_at_path(text.as_bytes(), source_path.as_deref()){
                Ok((_,true))=>"Private copy saved on this device.".into(),
                Ok((_,false))=>"This exact note is already copied.".into(),
                Err(_)=>"Could not save note. Use non-empty UTF-8 text up to 64 KiB; limit 16 copies. Existing copies unchanged unless storage failed during save.".into(),
            },
            _=>"Unable to read selected document. No copy made.".into(),
        };
        if status == 1 {
            self.notes_query.clear();
            self.notes_page = 0;
        }
        self.refresh_notes();
    }
    // Only the trusted active SAF callback supplies provider identity. The
    // human-entered path is a requested lookup, never provider evidence.
    fn finish_vault_source(
        &mut self,
        authority: &str,
        root_id: &str,
        document_id: &str,
        path: &str,
        markdown: &str,
        status: i32,
    ) {
        if self.screen != Screen::VaultSourceWaiting {
            return;
        }
        let Some(requested_path) = self.vault_pending.take() else {
            return;
        };
        if status == 1
            && path == requested_path
            && let Ok(review) = self.memory_library().prepare_provider_import(
                authority,
                root_id,
                document_id,
                path,
                markdown.as_bytes(),
            )
        {
            let ranges = context_page_ranges(review.markdown());
            let mut viewed = vec![false; ranges.len()];
            viewed[0] = true;
            self.vault_review = Some(LocalVaultReview {
                review,
                ranges,
                viewed,
                page: 0,
            });
            self.choose_screen(Screen::VaultSourceReview);
            return;
        }
        self.choose_screen(Screen::Notes);
        self.notes_notice = if status == 0 {
            "Vault selection cancelled; no note imported.".into()
        } else {
            "Could not verify and read the selected vault-relative note; no note imported.".into()
        };
    }

    // Page by Unicode scalar values; never split encoded text or interpret Markdown.
    fn note_page_text(body: &str, page: usize) -> (String, usize) {
        let count = body.chars().count();
        let pages = count.div_ceil(4096).max(1);
        let page = page.min(pages - 1);
        (body.chars().skip(page * 4096).take(4096).collect(), pages)
    }
    fn current_export(
        &self,
    ) -> rescue_core::Result<&rescue_core::memory_export::HistoryExportPreview> {
        let preview = self
            .export_preview
            .as_ref()
            .ok_or(rescue_core::RescueError::Invalid("review the export first"))?;
        let current = self.store()?.load(self.project()?.id())?;
        preview.verify_current(&current)?;
        Ok(preview)
    }
    fn export_filename(&self) -> Option<String> {
        match self.screen {
            Screen::ExportReview => self
                .export_preview
                .as_ref()
                .map(|p| p.filename().to_owned()),
            Screen::PrivateNoteExport => self
                .private_note_export
                .as_ref()
                .map(|p| p.review.suggested_filename()),
            _ => None,
        }
    }
    fn approved_markdown(&mut self) -> Option<String> {
        if self.export_stage != 1 {
            return None;
        }
        let markdown = match self.screen {
            Screen::ExportReview => self.current_export().ok()?.markdown().to_owned(),
            Screen::PrivateNoteExport => {
                // Consume one-shot review only when actual selected-document
                // approval is requested by the platform. Never export label,
                // source metadata, digest, project history or other copies.
                let r = self.private_note_export.take()?;
                if !r.viewed.iter().all(|v| *v) || r.viewed.is_empty() {
                    return None;
                }
                let id = self.selected_note.as_ref()?.id;
                let approved = r
                    .review
                    .confirm(&self.memory_library(), id, &r.digest)
                    .ok()?;
                approved.body().to_owned()
            }
            _ => return None,
        };
        self.export_stage = 2;
        Some(markdown)
    }
    fn finish_export(&mut self, status: i32) {
        if self.export_stage == 0 {
            return;
        }
        let stage = self.export_stage;
        let succeeded = status == 1 && stage == 2;
        self.export_stage = 0;
        if self.screen == Screen::PrivateNoteExport {
            self.private_note_export = None;
            let notice: String = if succeeded {
                "Reviewed Markdown body saved to chosen document. Verify the destination; GitSync and Obsidian sync are separate.".into()
            } else {
                match status {
                    0 if stage == 1 => "Private note export cancelled. No Markdown written.".into(),
                    3 if stage == 1 => "Private note changed or unavailable; review again. An empty file may remain.".into(),
                    _ => "Private note export not confirmed. An empty or partial destination file may remain.".into(),
                }
            };
            if let Some(id) = self.selected_note.as_ref().map(|n| n.id)
                && let Ok(note) = self.memory_library().get(id)
            {
                self.selected_note = Some(note);
                self.choose_screen(Screen::Note);
                self.private_export_notice = Some((id, notice));
            } else {
                self.choose_screen(Screen::Notes);
                self.notes_notice = notice;
            }
            return;
        }
        self.export_preview = None;
        self.screen = Screen::Memory;
        self.ui.refresh();
        self.export_notice = if succeeded {
            "Markdown saved to selected location. GitSync is separate.".into()
        } else {
            match status {
                0 if stage == 1 => "Export cancelled. No Markdown written.".into(),
                3 => "History changed; review again. An empty file may remain.".into(),
                _ => "Export not confirmed. An empty or partial file may remain.".into(),
            }
        };
    }
    fn profiles(&self) -> rescue_core::provider_catalog::ProviderProfileStore {
        rescue_core::provider_catalog::ProviderProfileStore::new(&self.root)
    }
    fn refresh_provider_profiles(&mut self) {
        let stamp = CheckoutRootStamp::capture(&self.root);
        self.profile_snapshot = self
            .profiles()
            .load()
            .ok()
            .filter(|_| stamp.is_some() && CheckoutRootStamp::capture(&self.root) == stamp);
        self.profile_snapshot_root = if self.profile_snapshot.is_some() {
            stamp
        } else {
            None
        };
        self.profile_page = self.profile_page.min(
            self.profile_snapshot
                .as_ref()
                .map_or(0, |s| s.profiles().len().div_ceil(4).saturating_sub(1)),
        );
    }
    fn profile_edit_current(&self, revision: u64, stamp: &CheckoutRootStamp) -> bool {
        self.profile_snapshot_root.as_ref() == Some(stamp)
            && CheckoutRootStamp::capture(&self.root).as_ref() == Some(stamp)
            && self.profiles().load().is_ok_and(|s| {
                s.revision() == revision && self.profile_snapshot.as_ref() == Some(&s)
            })
            && CheckoutRootStamp::capture(&self.root).as_ref() == Some(stamp)
    }
    fn close_profile_edit(&mut self) {
        self.choose_screen(Screen::ProviderReadiness);
        self.refresh_provider_profiles();
    }

    fn build_relay_preview(&self) -> rescue_core::Result<RelayReadinessPreview> {
        let root = CheckoutRootStamp::capture(&self.root).ok_or(
            rescue_core::RescueError::Invalid("private read scope unavailable"),
        )?;
        let project = if let Some(p) = self.ui.project.as_ref() {
            let fresh = self.store()?.load(p.id())?;
            if fresh.revision() != p.revision() || fresh.id() != p.id() {
                return Err(rescue_core::RescueError::Invalid(
                    "workspace changed; reopen readiness",
                ));
            }
            let mut providers = [0; 6];
            let mut historical = 0;
            let mut legacy = 0;
            let mut simulators = 0;
            for a in fresh.agents().agents() {
                match a.kind() {
                    AgentKind::Simulated => simulators += 1,
                    AgentKind::Provider { name } => {
                        if let Some(index) =
                            ProviderChoice::ALL.iter().position(|p| p.label() == name)
                        {
                            providers[index] += 1;
                        } else {
                            legacy += 1;
                        }
                        if a.historical_provider_status().is_some() {
                            historical += 1;
                        }
                    }
                }
            }
            Some(RelayProjectPreview {
                id: fresh.id().into(),
                revision: fresh.revision(),
                title: private_provider_label(fresh.title()),
                providers,
                historical,
                legacy,
                simulators,
            })
        } else {
            None
        };
        let profile_counts = self.profiles().load().ok().map(|snapshot| {
            let mut counts = [0; 6];
            for profile in snapshot.profiles() {
                if let Some(index) = rescue_core::provider_catalog::SUPPORTED_PROVIDERS
                    .iter()
                    .position(|kind| *kind == profile.provider())
                {
                    counts[index] += 1;
                }
            }
            counts
        });
        if CheckoutRootStamp::capture(&self.root).as_ref() != Some(&root) {
            return Err(rescue_core::RescueError::Invalid(
                "private read scope changed",
            ));
        }
        Ok(RelayReadinessPreview {
            root,
            project,
            profile_counts,
        })
    }
    fn relay_preview_current(&self, review: &RelayReadinessPreview) -> bool {
        if CheckoutRootStamp::capture(&self.root).as_ref() != Some(&review.root) {
            return false;
        }
        match (&review.project, &self.ui.project) {
            (None, None) => true,
            (Some(r), Some(p)) => r.id == p.id() && r.revision == p.revision(),
            _ => false,
        }
    }
    #[cfg(feature = "relay-catalog-client")]
    fn start_catalog_worker(
        &mut self,
        grant: rescue_core::relay_https_client::AuthorizedRelayCatalog,
        request_id: String,
        request_digest: String,
    ) -> rescue_core::Result<()> {
        if RELAY_CATALOG_WORKER_BUSY
            .compare_exchange(
                false,
                true,
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
            )
            .is_err()
        {
            self.close_profile_edit();
            return Err(rescue_core::RescueError::Invalid(
                "previous catalog worker still finishing; reopen review",
            ));
        }
        let reservation = RelayWorkerReservation;
        let cancellation = grant.cancellation();
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        // The callback is a private typed channel, never a Java-supplied result.
        // A bounded worker owns the one-shot grant outside controller locks.
        std::thread::Builder::new()
            .name("relay-catalog-read".into())
            .spawn(move || {
                let result = grant.send();
                drop(reservation);
                let _ = sender.send(result);
            })
            .map_err(|_| {
                rescue_core::RescueError::Invalid("catalog worker did not start; reopen review")
            })?;
        self.relay_catalog_observation = Some(RelayCatalogObservationState {
            cancellation,
            receiver,
            result: None,
            request_id,
            request_digest,
        });
        self.choose_screen(Screen::RelayCatalogObservation);
        Ok(())
    }

    #[cfg(feature = "relay-pairing-client")]
    fn pairing_scope_current(&self) -> bool {
        self.relay_preview
            .as_ref()
            .is_some_and(|r| self.relay_preview_current(r))
            && self.build_relay_preview().is_ok()
            && self.ui.project.is_some()
    }
    #[cfg(feature = "relay-pairing-client")]
    fn pairing_metadata_request(&self) -> Option<i64> {
        match (&self.pairing_provision, self.screen) {
            (
                Some(PairingProvisionState::Metadata { request, .. }),
                Screen::RelayPairingMetadataSelection,
            ) => Some(*request),
            _ => None,
        }
    }
    #[cfg(feature = "relay-pairing-client")]
    fn pairing_fingerprint_request(&self) -> Option<i64> {
        match (&self.pairing_provision, self.screen) {
            (
                Some(PairingProvisionState::Fingerprint { request, .. }),
                Screen::RelayPairingFingerprint,
            ) => Some(*request),
            _ => None,
        }
    }
    #[cfg(feature = "relay-pairing-client")]
    fn pairing_code_request(&self) -> Option<i64> {
        match (&self.pairing_provision, self.screen) {
            (Some(PairingProvisionState::Code { request, .. }), Screen::RelayPairingCode) => {
                Some(*request)
            }
            _ => None,
        }
    }
    #[cfg(feature = "relay-pairing-client")]
    fn cancel_pairing_provisioning(&mut self) -> bool {
        if matches!(
            self.screen,
            Screen::RelayPairingMetadataSelection
                | Screen::RelayPairingFingerprint
                | Screen::RelayPairingCode
        ) {
            self.close_profile_edit();
            true
        } else {
            false
        }
    }
    #[cfg(feature = "relay-pairing-client")]
    fn pairing_provision_failed(&mut self, request: i64) {
        if self
            .pairing_provision
            .as_ref()
            .is_some_and(|s| s.request() == request)
        {
            self.cancel_pairing_provisioning();
            self.error = "Enrollment invalid, expired or unavailable. Begin a fresh review.".into();
        }
    }
    #[cfg(feature = "relay-pairing-client")]
    fn finish_pairing_metadata_selection(&mut self, request: i64, bytes: &[u8], status: i32) {
        use rescue_core::relay_https_client::NativePairingStaging;
        if self.pairing_metadata_request() != Some(request) {
            return;
        }
        if status == 0 {
            self.cancel_pairing_provisioning();
            return;
        }
        if status != 1
            || !self.pairing_scope_current()
            || !matches!(self.pairing_provision.as_ref(), Some(PairingProvisionState::Metadata {deadline,..}) if std::time::Instant::now() < *deadline)
            || NativePairingStaging::validate_metadata(bytes).is_err()
        {
            self.pairing_provision_failed(request);
            return;
        }
        let Ok(next) = next_public_note_request() else {
            self.pairing_provision_failed(request);
            return;
        };
        self.pairing_provision = Some(PairingProvisionState::Fingerprint {
            request: next,
            metadata: zeroize::Zeroizing::new(bytes.to_vec()),
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(120),
        });
        self.choose_screen(Screen::RelayPairingFingerprint);
        self.error.clear();
    }
    #[cfg(feature = "relay-pairing-client")]
    fn submit_pairing_fingerprint(&mut self, request: i64, digest: &str) {
        use rescue_core::relay_https_client::NativePairingStaging;
        if self.pairing_fingerprint_request() != Some(request) {
            return;
        }
        if !self.pairing_scope_current()
            || !matches!(self.pairing_provision.as_ref(), Some(PairingProvisionState::Fingerprint {deadline,..}) if std::time::Instant::now() < *deadline)
        {
            self.pairing_provision_failed(request);
            return;
        }
        let Some(PairingProvisionState::Fingerprint { metadata, .. }) =
            self.pairing_provision.take()
        else {
            return;
        };
        let staged = self.project().ok().and_then(|p| {
            NativePairingStaging::review(
                &metadata,
                digest,
                p.id(),
                std::time::Duration::from_secs(120),
            )
            .ok()
        });
        let (Some(staging), Ok(next)) = (staged, next_public_note_request()) else {
            self.cancel_pairing_provisioning();
            self.error = "Independent fingerprint or current project did not match. Begin a fresh enrollment.".into();
            return;
        };
        self.pairing_provision = Some(PairingProvisionState::Code {
            request: next,
            staging: Box::new(staging),
        });
        self.choose_screen(Screen::RelayPairingCode);
        self.error.clear();
    }
    #[cfg(feature = "relay-pairing-client")]
    fn submit_pairing_code(
        &mut self,
        request: i64,
        code: rescue_core::relay_pairing_protocol::PairingCode,
    ) {
        if self.pairing_code_request() != Some(request) {
            return;
        }
        if !self.pairing_scope_current() {
            self.pairing_provision_failed(request);
            return;
        }
        let Some(PairingProvisionState::Code { staging, .. }) = self.pairing_provision.take()
        else {
            return;
        };
        let digest = staging.digest().to_owned();
        let review = self
            .project()
            .ok()
            .and_then(|p| staging.prepare_pairing(&digest, p.id(), code).ok());
        let Some(review) = review else {
            self.cancel_pairing_provisioning();
            self.error =
                "Pairing code or enrollment review invalid or expired. Begin a fresh enrollment."
                    .into();
            return;
        };
        self.relay_pairing_review = Some(RelayPairingReviewState {
            review: Some(review),
        });
        self.choose_screen(Screen::RelayPairingReview);
        self.error.clear();
    }
    fn apply(&mut self, cmd: Command) -> rescue_core::Result<()> {
        match cmd {
            Command::Collaboration(_) | Command::ExternalCoordination(_) => {
                return Err(rescue_core::RescueError::Invalid(
                    "use the explicit collaboration workflow",
                ));
            }
            Command::OpenContext => {
                if self.screen != Screen::Main
                    || !matches!(self.ui.route, Route::Detail | Route::EditTitle)
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "open assigned task details first",
                    ));
                }
                let current = self.store()?.load(self.project()?.id())?;
                let task_id = self
                    .ui
                    .current_task()
                    .ok_or(rescue_core::RescueError::Invalid("task unavailable"))?
                    .id();
                let task = current
                    .tasks()
                    .iter()
                    .find(|t| t.id() == task_id)
                    .ok_or(rescue_core::RescueError::Invalid("task unavailable"))?;
                let recipient = simulated_context_recipient(&current, task).ok_or(
                    rescue_core::RescueError::Invalid("unfinished simulated assignment required"),
                )?;
                let candidates = self
                    .memory_library()
                    .list()?
                    .into_iter()
                    .filter(|n| n.project_ids.iter().any(|id| id == current.id()))
                    .collect();
                self.context_review = Some(LocalContextReview {
                    project_id: current.id().to_owned(),
                    project_name: current.title().to_owned(),
                    task_id: task.id().to_owned(),
                    recipient_id: recipient.id().to_owned(),
                    task_name: task.title().to_owned(),
                    recipient_name: recipient.name().to_owned(),
                    candidates,
                    selected: vec![],
                    selection_page: 0,
                    preview: None,
                    ranges: vec![],
                    viewed: vec![],
                    review_page: 0,
                });
                self.choose_screen(Screen::ContextSelect);
            }
            Command::SelectContextNote(id) => {
                if self.screen != Screen::ContextSelect {
                    return Err(rescue_core::RescueError::Invalid(
                        "context selection closed",
                    ));
                }
                let review =
                    self.context_review
                        .as_mut()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "context selection unavailable",
                        ))?;
                if let Some(index) = review.selected.iter().position(|&item| item == id) {
                    review.selected.remove(index);
                } else {
                    if !review.candidates.iter().any(|note| note.id == id)
                        || review.selected.len() >= rescue_core::memory_context::MAX_CONTEXT_NOTES
                    {
                        return Err(rescue_core::RescueError::Invalid(
                            "select at most eight project notes",
                        ));
                    }
                    review.selected.push(id);
                }
            }
            Command::ContextSelectPage(page) => {
                if self.screen == Screen::ContextSelect
                    && let Some(r) = self.context_review.as_mut()
                {
                    r.selection_page = page.min(r.candidates.len().div_ceil(6).max(1) - 1);
                }
            }
            Command::PrepareContext => {
                if self.screen != Screen::ContextSelect {
                    return Err(rescue_core::RescueError::Invalid(
                        "context selection closed",
                    ));
                }
                let review =
                    self.context_review
                        .as_ref()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "context selection unavailable",
                        ))?;
                let project = self.store()?.load(self.project()?.id())?;
                if review.project_id != project.id()
                    || self.ui.current_task().map(|t| t.id()) != Some(review.task_id.as_str())
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "selected task changed; cancel and reopen",
                    ));
                }
                let preview = rescue_core::memory_context::ContextPreview::prepare_with_database(
                    self.store()?,
                    &project,
                    &self.memory_library(),
                    &review.task_id,
                    &review.recipient_id,
                    &review.selected,
                )?;
                let task = project
                    .tasks()
                    .iter()
                    .find(|t| t.id() == review.task_id)
                    .ok_or(rescue_core::RescueError::Invalid("task unavailable"))?;
                let recipient = simulated_context_recipient(&project, task)
                    .ok_or(rescue_core::RescueError::Invalid("recipient unavailable"))?;
                let r = self.context_review.as_mut().unwrap();
                r.project_name = project.title().to_owned();
                r.task_name = task.title().to_owned();
                r.recipient_name = recipient.name().to_owned();
                r.ranges = context_page_ranges(preview.as_str());
                r.viewed = vec![false; r.ranges.len()];
                r.viewed[0] = true;
                r.review_page = 0;
                r.preview = Some(preview);
                self.choose_screen(Screen::ContextReview);
            }
            Command::ContextReviewPage(page) => {
                if self.screen == Screen::ContextReview
                    && let Some(r) = self.context_review.as_mut()
                    && page < r.ranges.len()
                    && page.abs_diff(r.review_page) == 1
                {
                    r.review_page = page;
                    r.viewed[page] = true;
                }
            }
            Command::ApproveContext => {
                if self.screen != Screen::ContextReview {
                    return Err(rescue_core::RescueError::Invalid("context review closed"));
                }
                let r = self
                    .context_review
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "context review unavailable",
                    ))?;
                if r.viewed.is_empty() || !r.viewed.iter().all(|viewed| *viewed) {
                    return Err(rescue_core::RescueError::Invalid(
                        "view every page before approval",
                    ));
                }
                // Consume the entire session review even on stale/failed confirmation.
                let review = self.context_review.take().unwrap();
                let result = (|| {
                    let project = self.store()?.load(self.project()?.id())?;
                    if self.ui.current_task().map(|t| t.id()) != Some(review.task_id.as_str()) {
                        return Err(rescue_core::RescueError::Invalid("task changed"));
                    }
                    let preview =
                        review
                            .preview
                            .as_ref()
                            .ok_or(rescue_core::RescueError::Invalid(
                                "context review unavailable",
                            ))?;
                    if project.id() != review.project_id {
                        return Err(rescue_core::RescueError::Invalid("project changed"));
                    }
                    // Persist metadata only, drop the body immediately. The receipt
                    // store loads the authoritative separate Android DB itself.
                    let (package, receipt) =
                        rescue_core::memory_context_receipt::ContextReceiptStore::new(&self.root)
                            .confirm_and_record_with_database(
                            preview,
                            preview.digest(),
                            self.store()?,
                        )?;
                    drop(package);
                    Ok(receipt.sequence())
                })();
                let sequence = match result {
                    Ok(sequence) => sequence,
                    Err(_) => {
                        self.ui.refresh();
                        self.choose_screen(Screen::Main);
                        return Err(rescue_core::RescueError::Invalid(
                            "context preparation not confirmed; check history and open a new review",
                        ));
                    }
                };
                self.context_approval_sequence = Some(sequence);
                self.choose_screen(Screen::ContextApproved);
            }
            Command::OpenContextHistory => {
                if self.screen != Screen::Main
                    || !matches!(self.ui.route, Route::Detail | Route::EditTitle)
                {
                    return Err(rescue_core::RescueError::Invalid("open task details first"));
                }
                let task = self
                    .ui
                    .current_task()
                    .ok_or(rescue_core::RescueError::Invalid("task unavailable"))?;
                self.context_receipts =
                    rescue_core::memory_context_receipt::ContextReceiptStore::new(&self.root)
                        .list_for_task(self.project()?.id(), task.id())?;
                self.context_history_page = 0;
                self.choose_screen(Screen::ContextHistory);
            }
            Command::ContextHistoryPage(page) => {
                if self.screen == Screen::ContextHistory {
                    self.context_history_page =
                        page.min(self.context_receipts.len().div_ceil(6).max(1) - 1);
                }
            }
            Command::SearchNotes => {
                if self.screen != Screen::Notes {
                    return Err(rescue_core::RescueError::Invalid("notes closed"));
                }
                self.notes_page = 0;
                self.refresh_notes();
            }
            Command::ClearNotesSearch => {
                self.notes_query.clear();
                self.notes_page = 0;
                self.refresh_notes();
            }
            Command::NotesPage(page) => {
                self.notes_page = page;
                self.refresh_notes();
            }
            Command::OpenCompare => {
                if !matches!(
                    self.screen,
                    Screen::Note | Screen::CompareResult | Screen::ComparePicker
                ) {
                    return Err(rescue_core::RescueError::Invalid("open a note first"));
                }
                let id = self
                    .selected_note
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("note unavailable"))?
                    .id;
                let lib = self.memory_library();
                if lib
                    .get(id)
                    .map_err(|_| {
                        rescue_core::RescueError::Invalid("source copy no longer available")
                    })?
                    .authenticated_git_source()
                    .is_some()
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "restricted credentialed copy is read/remove only",
                    ));
                }

                self.compare_candidates = lib
                    .list()
                    .map_err(|_| rescue_core::RescueError::Invalid("note library unavailable"))?
                    .into_iter()
                    .filter(|n| n.id != id && n.authenticated_git_source().is_none())
                    .collect();
                self.compare_result = None;
                self.screen = Screen::ComparePicker;
            }
            Command::CompareWith(id) => {
                if self.screen != Screen::ComparePicker
                    || !self.compare_candidates.iter().any(|n| n.id == id)
                {
                    return Err(rescue_core::RescueError::Invalid("choose another copy"));
                }
                let left = self
                    .selected_note
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("note unavailable"))?
                    .id;
                let lib = self.memory_library();
                let report = lib.compare(left, id).map_err(|_| {
                    rescue_core::RescueError::Invalid("comparison copy no longer available")
                })?;
                let right = lib
                    .get(id)
                    .map_err(|_| {
                        rescue_core::RescueError::Invalid("comparison copy no longer available")
                    })?
                    .summary();
                self.compare_result = Some((right, report));
                self.screen = Screen::CompareResult;
            }
            Command::CompareReadRight => {
                if self.screen != Screen::CompareResult {
                    return Err(rescue_core::RescueError::Invalid("comparison closed"));
                }
                let id = self
                    .compare_result
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("comparison unavailable"))?
                    .0
                    .id;
                // Explicitly return to library source rather than reusing the relationship stack.
                self.selected_note =
                    Some(self.memory_library().get(id).map_err(|_| {
                        rescue_core::RescueError::Invalid("copy no longer available")
                    })?);
                self.note_stack.clear();
                self.note_page = 0;
                self.choose_screen(Screen::Note);
            }
            Command::OpenRelationships => {
                if self.screen != Screen::Note {
                    return Err(rescue_core::RescueError::Invalid("open a note first"));
                }
                if self
                    .selected_note
                    .as_ref()
                    .is_some_and(|n| n.authenticated_git_source().is_some())
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "restricted credentialed copy is read/remove only",
                    ));
                }
                self.refresh_relationships()?;
                self.relationship_page = 0;
                self.screen = Screen::Relationships;
            }
            Command::RelationshipPage(page) => {
                if self.screen != Screen::Relationships {
                    return Err(rescue_core::RescueError::Invalid("relationships closed"));
                }
                self.refresh_relationships()?;
                self.relationship_page = page;
            }
            Command::FollowTitle(target, id) => {
                if self.screen != Screen::Relationships {
                    return Err(rescue_core::RescueError::Invalid("relationships closed"));
                }
                self.refresh_relationships()?;
                if !self.relationship_report.as_ref().is_some_and(|r| {
                    r.links.iter().any(|l| {
                        l.target == target
                            && l.resolution
                                == rescue_core::memory_library::TitleResolution::Resolved(id)
                    })
                }) {
                    return Err(rescue_core::RescueError::Invalid(
                        "link changed; review local relationships",
                    ));
                }
                self.follow_local(id)?;
            }
            Command::FollowBacklink(id) => {
                if self.screen != Screen::Relationships {
                    return Err(rescue_core::RescueError::Invalid("relationships closed"));
                }
                self.refresh_relationships()?;
                if !self.relationship_backlinks.iter().any(|n| n.id == id) {
                    return Err(rescue_core::RescueError::Invalid(
                        "backlink changed; review local relationships",
                    ));
                }
                self.follow_local(id)?;
            }
            Command::ReturnFromLinkedNote => {
                let (id, page, relationship_page) = *self
                    .note_stack
                    .last()
                    .ok_or(rescue_core::RescueError::Invalid("no prior note"))?;
                let note = self.memory_library().get(id).map_err(|_| {
                    rescue_core::RescueError::Invalid(
                        "prior note no longer available; return to library",
                    )
                })?;
                self.note_stack.pop();
                self.selected_note = Some(note);
                self.note_page = page;
                self.relationship_page = relationship_page;
                self.screen = Screen::Note;
                self.refresh_relationships()?;
                self.screen = Screen::Relationships;
            }
            Command::OpenAuthenticatedRefs => {
                if !cfg!(feature = "authenticated-git")
                    || !matches!(self.screen, Screen::SyncReadiness | Screen::RemoteRefs)
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "credentialed reads are not enabled here",
                    ));
                }
                self.choose_screen(Screen::AuthTarget);
            }
            Command::ReviewAuthenticatedTarget => {
                if !cfg!(feature = "authenticated-git")
                    || self.screen != Screen::AuthTarget
                    || self.auth_target.is_none()
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "review a valid repository target first",
                    ));
                }
                self.choose_screen(Screen::AuthReview);
            }
            Command::BeginAuthenticatedRefs => {
                if !cfg!(feature = "authenticated-git")
                    || self.screen != Screen::AuthReview
                    || self.auth_target.is_none()
                    || self.auth_pending.is_some()
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "review exact one-time read scope first",
                    ));
                }
                self.auth_pending = Some(next_public_note_request()?);
                self.choose_screen(Screen::AuthEntry);
            }
            Command::CancelAuthenticatedRefs => {
                if !self.discard_auth_state() {
                    return Err(rescue_core::RescueError::Invalid(
                        "credentialed read closed",
                    ));
                }
            }
            #[cfg(feature = "authenticated-git")]
            Command::SelectAuthenticatedBranch(index) => {
                if self.screen != Screen::AuthRefsResult
                    || self.auth_pending.is_some()
                    || index / 6 != self.auth_page
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "review credentialed refs first",
                    ));
                }
                let (branch, oid) = self
                    .auth_refs
                    .as_ref()
                    .and_then(|r| r.refs().branches.iter().nth(index))
                    .ok_or(rescue_core::RescueError::Invalid(
                        "branch observation unavailable",
                    ))?;
                let (owner, repo) = self
                    .auth_target
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("target unavailable"))?;
                if safe_auth_ref_label(branch) != *branch
                    || crate::credential_read::ReadScope::tree(owner, repo, branch, oid).is_none()
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "branch not eligible for credentialed tree review",
                    ));
                }
                self.auth_branch = Some((branch.clone(), oid.clone()));
                self.choose_screen(Screen::AuthReview);
            }
            #[cfg(feature = "authenticated-git")]
            Command::SelectAuthenticatedNote(index) => {
                if self.screen != Screen::AuthTreeResult
                    || self.auth_pending.is_some()
                    || index / 4 != self.auth_page
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "review credentialed tree first",
                    ));
                }
                let tree = self
                    .auth_tree
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "credentialed tree unavailable",
                    ))?;
                let row = tree.snapshot().markdown().get(index).ok_or(
                    rescue_core::RescueError::Invalid("selected note unavailable"),
                )?;
                if safe_auth_ref_label(row.path()) != row.path()
                    || crate::credential_read::ReadScope::note(
                        tree.owner(),
                        tree.repo(),
                        tree.branch(),
                        tree.commit_id(),
                        row.path(),
                        row.object_id(),
                    )
                    .is_none()
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "selected path not eligible for credentialed note review",
                    ));
                }
                self.auth_note_pick = Some(AuthNotePick {
                    owner: tree.owner().into(),
                    repo: tree.repo().into(),
                    branch: tree.branch().into(),
                    commit: tree.commit_id().into(),
                    path: row.path().into(),
                    blob: row.object_id().into(),
                    root_tree: tree.snapshot().root_tree_id().into(),
                    byte_count: row.byte_count(),
                });
                self.choose_screen(Screen::AuthReview);
            }
            #[cfg(feature = "authenticated-git")]
            Command::ConfirmAuthenticatedNote | Command::PrepareAuthenticatedNoteKeep => {
                if self.screen != Screen::AuthNoteReview {
                    return Err(rescue_core::RescueError::Invalid("note review closed"));
                }
                let r = self
                    .auth_note_review
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("note review unavailable"))?;
                if !self.auth_note_pick.as_ref().is_some_and(|pick| {
                    pick.matches_target(self.auth_target.as_ref(), self.auth_branch.as_ref())
                        && pick.matches_review(&r.review)
                }) || r.digest != r.review.digest()
                {
                    self.choose_screen(Screen::SyncReadiness);
                    return Err(rescue_core::RescueError::Invalid(
                        "credentialed note source changed; content discarded",
                    ));
                }
                if !r.coverage.complete(r.review.body(), self.auth_page) {
                    return Err(rescue_core::RescueError::Invalid(
                        "view every exact note page and finish on the last page",
                    ));
                }
                let r = self.auth_note_review.take().unwrap();
                let result = r.review.confirm(&r.digest);
                if matches!(cmd, Command::PrepareAuthenticatedNoteKeep) {
                    if let Ok(approved) = result {
                        match self
                            .memory_library()
                            .prepare_authenticated_git_import(approved)
                        {
                            Ok(review)
                                if self
                                    .auth_note_pick
                                    .as_ref()
                                    .is_some_and(|pick| pick.matches_import(&review)) =>
                            {
                                let digest = review.digest().to_owned();
                                self.auth_note_keep = Some(AuthNoteKeep { review, digest });
                                self.choose_screen(Screen::AuthNoteKeepReview);
                                return Ok(());
                            }
                            _ => {}
                        }
                    }
                    self.choose_screen(Screen::AuthNoteReviewed);
                    self.auth_notice="Private-copy preparation failed; exact reviewed bytes discarded. Nothing saved.".into();
                    return Ok(());
                }
                self.choose_screen(Screen::AuthNoteReviewed);
                match result {
                    Ok(approved) => {
                        drop(approved);
                        self.auth_notice="Exact credentialed note review acknowledged. The in-memory approved artifact was discarded; nothing imported, persisted, exported, transferred or written.".into();
                    }
                    Err(_) => {
                        self.auth_notice =
                            "Exact note approval not confirmed; content discarded.".into();
                    }
                }
            }
            #[cfg(feature = "authenticated-git")]
            Command::ConfirmAuthenticatedNoteKeep => {
                if self.screen != Screen::AuthNoteKeepReview {
                    return Err(rescue_core::RescueError::Invalid(
                        "private-copy consent closed",
                    ));
                }
                let r = self
                    .auth_note_keep
                    .take()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "keep-copy review unavailable",
                    ))?;
                if self.auth_pending.is_some()
                    || !self.auth_note_pick.as_ref().is_some_and(|pick| {
                        pick.matches_target(self.auth_target.as_ref(), self.auth_branch.as_ref())
                            && pick.matches_import(&r.review)
                    })
                    || r.digest != r.review.digest()
                {
                    self.choose_screen(Screen::SyncReadiness);
                    return Err(rescue_core::RescueError::Invalid(
                        "keep-copy scope changed; content discarded",
                    ));
                }
                match self
                    .memory_library()
                    .import_approved_authenticated_git_note(r.review, &r.digest)
                {
                    Ok((id, created)) => {
                        self.auth_kept_id = Some(id);
                        self.choose_screen(Screen::AuthNoteKept);
                        self.auth_notice = if created {
                            format!("Restricted private copy #{id} saved on this device.")
                        } else {
                            format!(
                                "Exact restricted private copy #{id} already exists. No duplicate created."
                            )
                        };
                    }
                    Err(_) => {
                        self.choose_screen(Screen::AuthNoteReviewed);
                        self.auth_notice="Private-copy save not confirmed; reviewed artifact discarded. No export, project association or transfer.".into();
                    }
                }
            }
            #[cfg(feature = "authenticated-git")]
            Command::OpenKeptAuthenticatedNote => {
                if self.screen != Screen::AuthNoteKept {
                    return Err(rescue_core::RescueError::Invalid(
                        "private-copy result closed",
                    ));
                }
                let id = self
                    .auth_kept_id
                    .ok_or(rescue_core::RescueError::Invalid("saved copy unavailable"))?;
                let note = self.memory_library().get(id)?;
                if note.authenticated_git_source().is_none() {
                    self.choose_screen(Screen::SyncReadiness);
                    return Err(rescue_core::RescueError::Invalid(
                        "saved restricted source unavailable",
                    ));
                }
                self.project_notes_filter = None;
                self.notes_query.clear();
                self.note_page = 0;
                self.note_stack.clear();
                self.selected_note = Some(note);
                self.choose_screen(Screen::Note);
            }
            #[cfg(feature = "authenticated-git")]
            Command::AuthRefsPage(page) => {
                if self.screen == Screen::AuthRefsResult {
                    self.auth_page = page.min(
                        self.auth_refs
                            .as_ref()
                            .map_or(0, |r| r.refs().branches.len().div_ceil(6).saturating_sub(1)),
                    );
                } else if self.screen == Screen::AuthNoteReview {
                    if let Some(r) = self.auth_note_review.as_mut()
                        && r.coverage.visit(page, self.auth_page)
                    {
                        self.auth_page = page;
                    }
                } else if self.screen == Screen::AuthTreeResult {
                    self.auth_page = page.min(self.auth_tree.as_ref().map_or(0, |r| {
                        r.snapshot().markdown().len().div_ceil(4).saturating_sub(1)
                    }));
                }
            }
            Command::RefreshSyncReadiness => {
                if self.screen != Screen::SyncReadiness {
                    return Err(rescue_core::RescueError::Invalid(
                        "open sync readiness first",
                    ));
                }
                self.ui.refresh();
                self.refresh_sync_readiness();
            }
            Command::ProjectNotes => {
                if !matches!(
                    self.screen,
                    Screen::Memory | Screen::SyncReadiness | Screen::Notes
                ) {
                    return Err(rescue_core::RescueError::Invalid("open Memory first"));
                }
                let id = self.project()?.id().to_owned();
                self.store()?.load(&id)?;
                self.project_notes_filter = Some(id);
                self.notes_query.clear();
                self.notes_page = 0;
                self.choose_screen(Screen::Notes);
            }
            Command::AllNotes => {
                if self.screen != Screen::Notes {
                    return Err(rescue_core::RescueError::Invalid("notes closed"));
                }
                self.project_notes_filter = None;
                self.notes_query.clear();
                self.notes_page = 0;
                self.refresh_notes();
            }
            Command::SetProjectLink(id, project, expected) => {
                if self.screen != Screen::Note
                    || self.project()?.id() != project
                    || !self.selected_note.as_ref().is_some_and(|n| n.id == id)
                {
                    return Err(rescue_core::RescueError::Invalid("note or project changed"));
                }
                self.store()?.load(&project)?;
                self.memory_library()
                    .set_project_link(id, &project, expected, !expected)?;
                self.selected_note = Some(self.memory_library().get(id)?);
                self.notes_notice = if expected {
                    "Project association removed.".into()
                } else {
                    "Note associated with current project.".into()
                };
            }
            Command::OpenNote(id) => {
                if self.screen != Screen::Notes {
                    return Err(rescue_core::RescueError::Invalid("notes closed"));
                }
                if self.project_notes_filter.is_some() && !self.notes.iter().any(|n| n.id == id) {
                    return Err(rescue_core::RescueError::Invalid(
                        "note not in project list",
                    ));
                }
                let note = self
                    .memory_library()
                    .get(id)
                    .map_err(|_| rescue_core::RescueError::Invalid("note unavailable"))?;
                if let Some(project) = &self.project_notes_filter
                    && !note.project_ids.contains(project)
                {
                    self.refresh_notes();
                    return Err(rescue_core::RescueError::Invalid(
                        "project association changed",
                    ));
                }
                self.selected_note = Some(note);
                self.note_page = 0;
                self.note_stack.clear();
                self.screen = Screen::Note;
            }
            Command::NotePage(page) => {
                self.note_page = page;
            }
            Command::DiscardRead => {
                match self.screen {
                    Screen::RemoteRefs if self.remote_pending.is_some() => {
                        self.remote_abandoned = true;
                    }
                    Screen::GitSnapshot if self.git_pending.is_some() => {
                        self.git_abandoned = true;
                    }
                    _ => return Err(rescue_core::RescueError::Invalid("no read to discard")),
                }
                self.choose_screen(Screen::Memory);
            }
            Command::CheckRemote => {
                if self.remote_pending.is_some() {
                    return Err(rescue_core::RescueError::Invalid(
                        "previous request still finishing",
                    ));
                }
                if self.screen != Screen::RemoteRefs {
                    return Err(rescue_core::RescueError::Invalid("remote check closed"));
                }
                let (owner, repo) = self
                    .draft
                    .trim()
                    .split_once('/')
                    .ok_or(rescue_core::RescueError::Invalid("enter owner/repository"))?;
                rescue_core::git_remote::public_github_endpoint(owner, repo).map_err(|_| {
                    rescue_core::RescueError::Invalid("enter public GitHub owner/repository only")
                })?;
                self.remote_pending = Some((owner.to_owned(), repo.to_owned()));
                self.remote_target = Some(format!("{owner}/{repo}"));
                self.remote_report = None;
                self.remote_notice.clear();
                self.remote_page = 0;
            }
            Command::ReviewRemoteTree(branch) => {
                if self.screen != Screen::RemoteRefs || self.remote_pending.is_some() {
                    return Err(rescue_core::RescueError::Invalid(
                        "review discovered public refs first",
                    ));
                }
                let report =
                    self.remote_report
                        .as_ref()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "no verified ref advertisement",
                        ))?;
                let target = self
                    .remote_target
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("missing remote target"))?;
                let (owner, repo) = target
                    .split_once('/')
                    .ok_or(rescue_core::RescueError::Invalid("invalid remote target"))?;
                rescue_core::git_remote::public_github_endpoint(owner, repo)
                    .map_err(|_| rescue_core::RescueError::Invalid("invalid remote target"))?;
                let prepared = rescue_core::git_fetch::prepare_branch_fetch(report, &branch)
                    .map_err(|_| {
                        rescue_core::RescueError::Invalid("select an advertised SHA-1 branch")
                    })?;
                self.tree_request = Some(PublicTreeRequest {
                    owner: owner.to_owned(),
                    repo: repo.to_owned(),
                    branch,
                    reviewed_oid: prepared.object_id().to_owned(),
                });
                self.tree_report = None;
                self.tree_notice.clear();
                self.tree_page = 0;
                self.choose_screen(Screen::RemoteTreeReview);
            }
            Command::BeginRemoteTree => {
                if self.screen != Screen::RemoteTreeReview || self.tree_pending {
                    return Err(rescue_core::RescueError::Invalid(
                        "tree inspection review closed",
                    ));
                }
                let req = self
                    .tree_request
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("missing reviewed branch"))?;
                if self
                    .remote_report
                    .as_ref()
                    .and_then(|report| report.branches.get(&req.branch))
                    != Some(&req.reviewed_oid)
                    || self.remote_target.as_deref()
                        != Some(format!("{}/{}", req.owner, req.repo).as_str())
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "remote refs changed; review again",
                    ));
                }
                self.tree_request_id = Some(next_public_note_request()?);
                self.tree_pending = true;
                self.choose_screen(Screen::RemoteTreeWaiting);
            }
            Command::CancelRemoteTree => {
                if !matches!(
                    self.screen,
                    Screen::RemoteTreeReview | Screen::RemoteTreeWaiting | Screen::RemoteTreeResult
                ) {
                    return Err(rescue_core::RescueError::Invalid("tree inspection closed"));
                }
                self.choose_screen(Screen::RemoteRefs);
            }
            Command::OpenVaultAssociation => {
                if self.screen != Screen::RemoteTreeResult {
                    return Err(rescue_core::RescueError::Invalid(
                        "open a verified typed tree snapshot",
                    ));
                }
                let snapshot =
                    self.tree_snapshot
                        .as_ref()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "re-inspect tree for typed snapshot review",
                        ))?;
                let request =
                    self.tree_request
                        .as_ref()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "tree request unavailable",
                        ))?;
                if tree_report_from_snapshot(snapshot, request).as_ref()
                    != self.tree_report.as_ref()
                    || self.tree_report.is_none()
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "verified snapshot changed",
                    ));
                }
                let db = self.store()?;
                let project = db.load(self.project()?.id())?;
                let expected = self
                    .sync_store()
                    .association(db, project.id())?
                    .map(|a| a.revision());
                let anchors = self
                    .memory_library()
                    .list()?
                    .into_iter()
                    .filter(|n| {
                        n.provider_verified && n.project_ids.iter().any(|id| id == project.id())
                    })
                    .collect();
                self.association_review = Some(LocalAssociationReview {
                    project_id: project.id().to_owned(),
                    expected_revision: expected,
                    anchors,
                    anchor_page: 0,
                    review: None,
                    digest: String::new(),
                    ranges: vec![],
                    viewed: vec![],
                    review_page: 0,
                    saved: None,
                });
                self.choose_screen(Screen::AssociationAnchor);
            }
            Command::AssociationAnchorPage(page) => {
                if self.screen == Screen::AssociationAnchor
                    && let Some(r) = self.association_review.as_mut()
                {
                    r.anchor_page = page.min(r.anchors.len().div_ceil(6).max(1) - 1);
                }
            }
            Command::SelectAssociationAnchor(id) => {
                if self.screen != Screen::AssociationAnchor {
                    return Err(rescue_core::RescueError::Invalid(
                        "association anchor selection closed",
                    ));
                }
                let r = self
                    .association_review
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("association unavailable"))?;
                if !r.anchors.iter().any(|n| n.id == id) || self.project()?.id() != r.project_id {
                    return Err(rescue_core::RescueError::Invalid(
                        "select a project-linked verified provider copy",
                    ));
                }
                let snapshot = self
                    .tree_snapshot
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("snapshot unavailable"))?;
                let review = self.sync_store().prepare_association(
                    self.store()?,
                    &r.project_id,
                    id,
                    snapshot,
                    r.expected_revision,
                )?;
                let ranges = context_page_ranges(review.as_str());
                let digest = review.digest().to_owned();
                let mut viewed = vec![false; ranges.len()];
                if let Some(first) = viewed.first_mut() {
                    *first = true;
                }
                let r = self.association_review.as_mut().unwrap();
                r.review = Some(review);
                r.digest = digest;
                r.ranges = ranges;
                r.viewed = viewed;
                r.review_page = 0;
                self.choose_screen(Screen::AssociationReview);
            }
            Command::AssociationReviewPage(page) => {
                if self.screen == Screen::AssociationReview
                    && let Some(r) = self.association_review.as_mut()
                    && page < r.ranges.len()
                    && page.abs_diff(r.review_page) == 1
                {
                    r.review_page = page;
                    r.viewed[page] = true;
                }
            }
            Command::ConfirmAssociation => {
                if self.screen != Screen::AssociationReview {
                    return Err(rescue_core::RescueError::Invalid(
                        "association review closed",
                    ));
                }
                let r =
                    self.association_review
                        .as_ref()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "association review unavailable",
                        ))?;
                if r.viewed.is_empty()
                    || !r.viewed.iter().all(|v| *v)
                    || self.project()?.id() != r.project_id
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "view the whole current-project association review",
                    ));
                }
                let r = self.association_review.as_mut().unwrap();
                let review = r.review.take().ok_or(rescue_core::RescueError::Invalid(
                    "association review unavailable",
                ))?;
                let digest = r.digest.clone();
                let snapshot = self
                    .tree_snapshot
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("snapshot unavailable"))?;
                match self.sync_store().confirm_association(
                    self.store()?,
                    review,
                    snapshot,
                    &digest,
                ) {
                    Ok(saved) => {
                        self.association_review.as_mut().unwrap().saved = Some(saved);
                        self.choose_screen(Screen::AssociationSaved);
                    }
                    Err(_) => {
                        self.choose_screen(Screen::RemoteTreeResult);
                        return Err(rescue_core::RescueError::Invalid(
                            "association changed or not confirmed; check readiness and review again",
                        ));
                    }
                }
            }
            Command::CancelAssociation => {
                if !matches!(
                    self.screen,
                    Screen::AssociationAnchor
                        | Screen::AssociationReview
                        | Screen::AssociationSaved
                ) {
                    return Err(rescue_core::RescueError::Invalid(
                        "association review closed",
                    ));
                }
                self.choose_screen(Screen::RemoteTreeResult);
            }
            Command::OpenSyncPlan => {
                if !matches!(
                    self.screen,
                    Screen::RemoteTreeResult | Screen::AssociationSaved
                ) {
                    return Err(rescue_core::RescueError::Invalid(
                        "open the reviewed associated Git snapshot first",
                    ));
                }
                let snapshot =
                    self.tree_snapshot
                        .as_ref()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "inspect typed snapshot first",
                        ))?;
                let request =
                    self.tree_request
                        .as_ref()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "snapshot scope unavailable",
                        ))?;
                if tree_report_from_snapshot(snapshot, request).as_ref()
                    != self.tree_report.as_ref()
                    || self.tree_report.is_none()
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "verified tree snapshot changed",
                    ));
                }
                let db = self.store()?;
                let project = db.load(self.project()?.id())?;
                let association = self.sync_store().association(db, project.id())?.ok_or(
                    rescue_core::RescueError::Invalid(
                        "record the explicit vault association first",
                    ),
                )?;
                let remote = association.remote();
                if remote.owner()!=request.owner || remote.repo()!=request.repo || remote.branch()!=request.branch
                    || remote.commit_id()!=request.reviewed_oid || remote.tree_id()!=snapshot.snapshot().root_tree_id()
                    || remote.is_public_fetch()!=(snapshot.source().origin()==rescue_core::git_note_review::GitNoteOrigin::PublicGitHubShallowFetch) {
                    return Err(rescue_core::RescueError::Invalid("association is for a different reviewed snapshot; review association first"));
                }
                let library = self.memory_library();
                let anchor = library.get(association.anchor_note_id())?;
                if !anchor.provider_verified()
                    || !anchor.project_ids.iter().any(|id| id == project.id())
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "anchor is no longer a verified project-linked provider copy",
                    ));
                }
                // UI candidate list is advisory; core prepare/confirm revalidate
                // exact anchor and every selected copy in a locked snapshot.
                let mut candidates = vec![];
                for summary in library.list()?.into_iter().filter(|n| {
                    n.provider_verified
                        && n.source_path.is_some()
                        && n.project_ids.iter().any(|id| id == project.id())
                }) {
                    let note = library.get(summary.id)?;
                    if note.same_provider_vault(&anchor)
                        && note.project_ids.iter().any(|id| id == project.id())
                    {
                        candidates.push(note.summary());
                    }
                }
                self.sync_plan = Some(LocalSyncPlan {
                    association,
                    candidates,
                    selected: vec![],
                    page: 0,
                    review: None,
                    digest: String::new(),
                    ranges: vec![],
                    viewed: vec![],
                    review_page: 0,
                    receipt: None,
                });
                self.choose_screen(Screen::PlanSelect);
            }
            Command::ToggleSyncPlanCopy(id) => {
                if self.screen != Screen::PlanSelect {
                    return Err(rescue_core::RescueError::Invalid("plan selection closed"));
                }
                let r = self
                    .sync_plan
                    .as_mut()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "plan selection unavailable",
                    ))?;
                if let Some(i) = r.selected.iter().position(|item| *item == id) {
                    r.selected.remove(i);
                } else {
                    let candidate = r.candidates.iter().find(|n| n.id == id).ok_or(
                        rescue_core::RescueError::Invalid("copy outside selected vault/project"),
                    )?;
                    if r.selected.len() >= rescue_core::memory_sync_state::MAX_SYNC_PLAN_NOTES {
                        return Err(rescue_core::RescueError::Invalid(
                            "select at most eight copies",
                        ));
                    }
                    if r.candidates.iter().any(|n| {
                        r.selected.contains(&n.id) && n.source_path == candidate.source_path
                    }) {
                        return Err(rescue_core::RescueError::Invalid(
                            "select only one exact copy per relative path",
                        ));
                    }
                    r.selected.push(id);
                }
            }
            Command::SyncPlanCopyPage(page) => {
                if self.screen == Screen::PlanSelect
                    && let Some(r) = self.sync_plan.as_mut()
                {
                    r.page = page.min(r.candidates.len().div_ceil(6).max(1) - 1);
                }
            }
            Command::PrepareSyncPlan => {
                if self.screen != Screen::PlanSelect {
                    return Err(rescue_core::RescueError::Invalid("plan selection closed"));
                }
                let r = self
                    .sync_plan
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "plan selection unavailable",
                    ))?;
                if r.association.project_id() != self.project()?.id() || r.selected.is_empty() {
                    return Err(rescue_core::RescueError::Invalid(
                        "select copies in the current project",
                    ));
                }
                let snapshot =
                    self.tree_snapshot
                        .as_ref()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "reviewed snapshot unavailable",
                        ))?;
                let review = self.sync_store().prepare_plan(
                    self.store()?,
                    r.association.project_id(),
                    r.association.revision(),
                    snapshot,
                    &r.selected,
                )?;
                let ranges = context_page_ranges(review.as_str());
                let digest = review.digest().to_owned();
                let mut viewed = vec![false; ranges.len()];
                if let Some(first) = viewed.first_mut() {
                    *first = true;
                }
                let r = self.sync_plan.as_mut().unwrap();
                r.review = Some(review);
                r.digest = digest;
                r.ranges = ranges;
                r.viewed = viewed;
                r.review_page = 0;
                self.choose_screen(Screen::PlanReview);
            }
            Command::SyncPlanReviewPage(page) => {
                if self.screen == Screen::PlanReview
                    && let Some(r) = self.sync_plan.as_mut()
                    && page < r.ranges.len()
                    && page.abs_diff(r.review_page) == 1
                {
                    r.review_page = page;
                    r.viewed[page] = true;
                }
            }
            Command::ConfirmSyncPlan => {
                if self.screen != Screen::PlanReview {
                    return Err(rescue_core::RescueError::Invalid("plan review closed"));
                }
                let r = self
                    .sync_plan
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("plan review unavailable"))?;
                if r.association.project_id() != self.project()?.id()
                    || r.viewed.is_empty()
                    || !r.viewed.iter().all(|v| *v)
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "view every page of the current-project plan",
                    ));
                }
                let r = self.sync_plan.as_mut().unwrap();
                let digest = r.digest.clone();
                let review = r
                    .review
                    .take()
                    .ok_or(rescue_core::RescueError::Invalid("plan review unavailable"))?;
                let snapshot = self
                    .tree_snapshot
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("snapshot unavailable"))?;
                match self
                    .sync_store()
                    .confirm_plan(self.store()?, review, snapshot, &digest)
                {
                    Ok(receipt) => {
                        self.sync_plan.as_mut().unwrap().receipt = Some(receipt);
                        self.choose_screen(Screen::PlanSaved);
                    }
                    Err(_) => {
                        self.choose_screen(Screen::RemoteTreeResult);
                        return Err(rescue_core::RescueError::Invalid(
                            "plan changed or receipt not confirmed; review again",
                        ));
                    }
                }
            }
            Command::CancelSyncPlan => {
                if !matches!(
                    self.screen,
                    Screen::PlanSelect | Screen::PlanReview | Screen::PlanSaved
                ) {
                    return Err(rescue_core::RescueError::Invalid("plan review closed"));
                }
                self.choose_screen(Screen::RemoteTreeResult);
            }
            Command::OpenSyncPlanHistory => {
                if self.screen != Screen::SyncReadiness {
                    return Err(rescue_core::RescueError::Invalid(
                        "open sync readiness first",
                    ));
                }
                self.sync_plan_history = self
                    .sync_store()
                    .receipts(self.store()?, self.project()?.id())?;
                self.sync_plan_history_page = 0;
                self.choose_screen(Screen::PlanHistory);
            }
            Command::SyncPlanHistoryPage(page) => {
                if self.screen == Screen::PlanHistory {
                    self.sync_plan_history_page =
                        page.min(self.sync_plan_history.len().div_ceil(6).max(1) - 1);
                }
            }
            Command::OpenReplacement(note_id) => {
                if self.screen != Screen::PlanReview {
                    return Err(rescue_core::RescueError::Invalid("review comparison first"));
                }
                let r = self
                    .sync_plan
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("comparison unavailable"))?;
                if r.association.project_id() != self.project()?.id()
                    || r.viewed.is_empty()
                    || !r.viewed.iter().all(|v| *v)
                    || !r.review.as_ref().is_some_and(|review| {
                        review.comparisons().iter().any(|row| {
                            row.kind()
                                == rescue_core::memory_sync_state::SyncNoteChangeKind::Different
                                && row.local_note_id() == Some(note_id)
                                && row.local_blob_id().is_some()
                                && row.remote_blob_id().is_some()
                        })
                    })
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "review all pages and select an exact different eligible copy",
                    ));
                }
                self.replacement = Some(LocalReplacement {
                    project: r.association.project_id().to_owned(),
                    association_revision: r.association.revision(),
                    note_id,
                    fields: vec![],
                    review: None,
                    digest: String::new(),
                    document: String::new(),
                    ranges: vec![],
                    viewed: vec![],
                    page: 0,
                    planned_sequence: None,
                });
                self.choose_screen(Screen::ReplacementDetails);
            }
            Command::ReplacementField => {
                if self.screen != Screen::ReplacementDetails {
                    return Err(rescue_core::RescueError::Invalid(
                        "commit detail entry closed",
                    ));
                }
                let input = std::mem::take(&mut self.draft);
                let r = self
                    .replacement
                    .as_mut()
                    .ok_or(rescue_core::RescueError::Invalid("replacement unavailable"))?;
                let i = r.fields.len();
                let cap = [128, 254, 12, 5, 512].get(i).copied().unwrap_or(0);
                if input.is_empty()
                    || input.len() > cap
                    || input.chars().any(char::is_control)
                    || safe_context_text(&input) != input
                    || ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"]
                        .iter()
                        .any(|prefix| input.to_ascii_lowercase().contains(prefix))
                    || input
                        .to_ascii_lowercase()
                        .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-' && ch != '_')
                        .any(|word| {
                            ["sk-", "xoxb-", "xoxp-"]
                                .iter()
                                .any(|prefix| word.starts_with(prefix))
                        })
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "invalid commit detail; never enter credentials",
                    ));
                }
                if i == 2
                    && !input
                        .parse::<i64>()
                        .is_ok_and(|v| (0..=253402300799).contains(&v))
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "enter explicit valid Unix seconds",
                    ));
                }
                r.fields.push(input);
                if r.fields.len() == 5 {
                    let r = self.replacement.as_ref().unwrap();
                    let f = &r.fields;
                    let metadata = rescue_core::git_write_plan::GitCommitReview {
                        author_name: &f[0],
                        author_email: &f[1],
                        unix_seconds: f[2].parse().unwrap(),
                        timezone: &f[3],
                        message: &f[4],
                    };
                    let result = self.sync_store().prepare_replacement_draft(
                        self.store()?,
                        &r.project,
                        r.association_revision,
                        self.tree_snapshot
                            .as_ref()
                            .ok_or(rescue_core::RescueError::Invalid("snapshot unavailable"))?,
                        r.note_id,
                        &metadata,
                    );
                    match result {
                        Ok(review) => {
                            let r = self.replacement.as_mut().unwrap();
                            r.fields.clear();
                            r.document = format!(
                                "Exact commit metadata (JSON)\n{}\n\nExact replacement Markdown bytes (inert display)\n{}",
                                review.as_str(),
                                review.write_plan().replacement_body()
                            );
                            r.digest = review.digest().to_owned();
                            r.ranges = context_page_ranges(&r.document);
                            r.viewed = vec![false; r.ranges.len()];
                            r.viewed[0] = true;
                            r.review = Some(review);
                            self.choose_screen(Screen::ReplacementReview);
                        }
                        Err(_) => {
                            self.choose_screen(Screen::RemoteTreeResult);
                            return Err(rescue_core::RescueError::Invalid(
                                "replacement metadata or local scope invalid; review again",
                            ));
                        }
                    }
                }
            }
            Command::ReplacementPage(page) => {
                if self.screen == Screen::ReplacementReview
                    && let Some(r) = self.replacement.as_mut()
                    && page < r.ranges.len()
                    && page.abs_diff(r.page) == 1
                {
                    r.page = page;
                    r.viewed[page] = true;
                }
            }
            Command::ConfirmReplacement => {
                if self.screen != Screen::ReplacementReview {
                    return Err(rescue_core::RescueError::Invalid(
                        "replacement review closed",
                    ));
                }
                let r = self
                    .replacement
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("replacement unavailable"))?;
                if r.project != self.project()?.id()
                    || r.viewed.is_empty()
                    || !r.viewed.iter().all(|v| *v)
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "view every replacement page first",
                    ));
                }
                let r = self.replacement.as_mut().unwrap();
                let review = r
                    .review
                    .take()
                    .ok_or(rescue_core::RescueError::Invalid("review unavailable"))?;
                let digest = std::mem::take(&mut r.digest);
                let result = self.sync_store().confirm_replacement_attempt(
                    self.store()?,
                    review,
                    self.tree_snapshot
                        .as_ref()
                        .ok_or(rescue_core::RescueError::Invalid("snapshot unavailable"))?,
                    &digest,
                );
                match result {
                    Ok(journaled) => {
                        let sequence = journaled.record().sequence();
                        drop(journaled); // No dispatch authority or body retained.
                        let r = self.replacement.as_mut().unwrap();
                        r.document = String::new();
                        r.ranges.clear();
                        r.viewed.clear();
                        r.planned_sequence = Some(sequence);
                        self.choose_screen(Screen::ReplacementPlanned);
                    }
                    Err(_) => {
                        self.choose_screen(Screen::RemoteTreeResult);
                        return Err(rescue_core::RescueError::Invalid(
                            "replacement changed or attempt not confirmed; review again",
                        ));
                    }
                }
            }
            Command::CancelReplacement => {
                if !matches!(
                    self.screen,
                    Screen::ReplacementDetails
                        | Screen::ReplacementReview
                        | Screen::ReplacementPlanned
                ) {
                    return Err(rescue_core::RescueError::Invalid(
                        "replacement review closed",
                    ));
                }
                self.choose_screen(Screen::RemoteTreeResult);
            }
            Command::OpenAttemptJournal | Command::BackAttemptJournal => {
                if !matches!(
                    self.screen,
                    Screen::SyncReadiness
                        | Screen::ReplacementPlanned
                        | Screen::AttemptCancelReview
                ) {
                    return Err(rescue_core::RescueError::Invalid(
                        "open sync readiness first",
                    ));
                }
                self.attempt_journal = self
                    .sync_store()
                    .attempts_read_only(self.store()?, self.project()?.id())?;
                self.attempt_page = 0;
                self.choose_screen(Screen::AttemptJournal);
            }
            Command::AttemptPage(page) => {
                if self.screen == Screen::AttemptJournal {
                    self.attempt_page = page.min(self.attempt_journal.len().div_ceil(4).max(1) - 1);
                }
            }
            Command::ReviewCancelAttempt(sequence, revision) => {
                if self.screen != Screen::AttemptJournal {
                    return Err(rescue_core::RescueError::Invalid("attempt journal closed"));
                }
                use rescue_core::memory_sync_state::SyncAttemptStatus;
                let project = self.project()?.id().to_owned();
                if !self.attempt_journal.iter().any(|r| {
                    r.project_id() == project
                        && r.sequence() == sequence
                        && r.revision() == revision
                        && r.status() == SyncAttemptStatus::Planned
                }) {
                    return Err(rescue_core::RescueError::Invalid(
                        "planned attempt unavailable",
                    ));
                }
                self.attempt_cancel = Some((project, sequence, revision));
                self.choose_screen(Screen::AttemptCancelReview);
            }
            Command::ConfirmCancelAttempt => {
                if self.screen != Screen::AttemptCancelReview {
                    return Err(rescue_core::RescueError::Invalid("cancel review closed"));
                }
                let (project, sequence, revision) =
                    self.attempt_cancel
                        .take()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "cancel review unavailable",
                        ))?;
                if project != self.project()?.id() {
                    return Err(rescue_core::RescueError::Invalid("project changed"));
                }
                let outcome = self.sync_store().cancel_planned_attempt(
                    self.store()?,
                    &project,
                    sequence,
                    revision,
                );
                self.attempt_journal = self
                    .sync_store()
                    .attempts_read_only(self.store()?, &project)?;
                self.attempt_page = 0;
                self.choose_screen(Screen::AttemptJournal);
                outcome?;
            }
            Command::ReviewHistoricalCheckout(path, blob) => {
                if self.checkout_selection.is_some() {
                    return Err(rescue_core::RescueError::Invalid(
                        "review or clear existing multi-note selection first",
                    ));
                }
                let pick = self.checkout_current_page_pick(&path, &blob)?;
                self.prepare_checkout_review(vec![pick], self.checkout_project_identity()?)?;
            }
            Command::ToggleCheckoutSelection(path, blob) => {
                let pick = self.checkout_current_page_pick(&path, &blob)?;
                let project = self.checkout_project_identity()?;
                if self.checkout_selection.as_ref().is_some_and(|s| {
                    s.project != project
                        || s.picks
                            .iter()
                            .any(|p| self.current_note_pick(&p.path).as_ref() != Some(p))
                }) {
                    self.discard_checkout_review();
                    return Err(rescue_core::RescueError::Invalid(
                        "selection source changed; discarded",
                    ));
                }
                let origin = self
                    .tree_snapshot
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "typed snapshot unavailable",
                    ))?
                    .source()
                    .origin();
                let draft = self
                    .checkout_selection
                    .get_or_insert_with(|| CheckoutSelectionDraft {
                        origin,
                        picks: vec![],
                        project,
                    });
                if let Some(index) = draft.picks.iter().position(|p| p == &pick) {
                    draft.picks.remove(index);
                } else {
                    if draft.picks.len() >= rescue_core::git_checkout_rehearsal::MAX_CHECKOUT_NOTES
                        || draft.picks.iter().map(|p| p.byte_count).sum::<usize>() + pick.byte_count
                            > rescue_core::git_checkout_rehearsal::MAX_CHECKOUT_BYTES
                        || draft
                            .picks
                            .iter()
                            .any(|p| p.path.to_lowercase() == pick.path.to_lowercase())
                    {
                        return Err(rescue_core::RescueError::Invalid(
                            "selection quota or conflicting path",
                        ));
                    }
                    draft.picks.push(pick);
                }
                if draft.picks.is_empty() {
                    self.checkout_selection = None;
                }
            }
            Command::ClearCheckoutSelection => {
                if self.screen != Screen::RemoteTreeResult {
                    return Err(rescue_core::RescueError::Invalid("selection closed"));
                }
                self.checkout_selection = None;
            }
            Command::ReviewCheckoutSelection => {
                if self.screen != Screen::RemoteTreeResult {
                    return Err(rescue_core::RescueError::Invalid("selection closed"));
                }
                let draft =
                    self.checkout_selection
                        .as_ref()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "select at least one Markdown path",
                        ))?;
                let project = self.checkout_project_identity()?;
                if project != draft.project
                    || draft
                        .picks
                        .iter()
                        .any(|p| self.current_note_pick(&p.path).as_ref() != Some(p))
                {
                    self.discard_checkout_review();
                    return Err(rescue_core::RescueError::Invalid(
                        "selection source changed; discarded",
                    ));
                }
                self.prepare_checkout_review(draft.picks.clone(), project)?;
            }
            Command::HistoricalCheckoutPage(page) => {
                if self.screen != Screen::HistoricalCheckoutReview {
                    return Err(rescue_core::RescueError::Invalid("checkout preview closed"));
                }
                if !self.historical_checkout.as_ref().is_some_and(|r| {
                    self.checkout_review_current(r)
                        && self
                            .checkout_project_identity()
                            .is_ok_and(|p| p == r.project)
                }) {
                    self.discard_checkout_review();
                    return Err(rescue_core::RescueError::Invalid(
                        "checkout scope changed; preview discarded",
                    ));
                }
                let r = self.historical_checkout.as_mut().unwrap();
                if page < r.ranges.len() && page.abs_diff(r.page) == 1 {
                    r.page = page;
                    r.visited[page] = true;
                }
            }
            Command::PrepareCheckoutPublication => {
                if self.screen != Screen::HistoricalCheckoutReview
                    || !self.historical_checkout.as_ref().is_some_and(|r| {
                        self.checkout_complete(r)
                            && self
                                .checkout_project_identity()
                                .is_ok_and(|p| p == r.project)
                    })
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "open every exact review page before separate publication consent",
                    ));
                }
                self.checkout_stamp = Some(CheckoutRootStamp::capture(&self.root).ok_or(
                    rescue_core::RescueError::Invalid("private root unavailable"),
                )?);
                self.choose_screen(Screen::CheckoutConsent);
            }
            Command::ConfirmCheckoutPublication => {
                if self.screen != Screen::CheckoutConsent {
                    return Err(rescue_core::RescueError::Invalid(
                        "separate publication consent required",
                    ));
                }
                if !self.historical_checkout.as_ref().is_some_and(|r| {
                    self.checkout_complete(r)
                        && self
                            .checkout_project_identity()
                            .is_ok_and(|p| p == r.project)
                }) || CheckoutRootStamp::capture(&self.root).as_ref()
                    != self.checkout_stamp.as_ref()
                {
                    self.discard_checkout_review();
                    return Err(rescue_core::RescueError::Invalid(
                        "publication scope changed; nothing dispatched",
                    ));
                }
                let stamp = self
                    .checkout_stamp
                    .take()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "private root consent unavailable",
                    ))?;
                let r = self.historical_checkout.take().unwrap();
                let id = next_public_note_request()?;
                self.checkout_expected = Some(CheckoutExpected::from_plan(&r.plan));
                self.checkout_work = Some(CheckoutWork {
                    root: self.root.clone(),
                    stamp,
                    project: r.project,
                    plan: r.plan,
                    digest: r.digest,
                });
                self.checkout_pending = Some(id);
                self.choose_screen(Screen::CheckoutPending);
            }
            Command::OpenCheckoutHistory => {
                if !matches!(
                    self.screen,
                    Screen::SyncReadiness | Screen::CheckoutResult | Screen::CheckoutHistory
                ) {
                    return Err(rescue_core::RescueError::Invalid(
                        "open checkout history from Sync readiness or publication result",
                    ));
                }
                self.checkout_history =
                    rescue_core::git_checkout_journal::read_private_checkout_attempts(&self.root)
                        .ok();
                self.checkout_history_page = 0;
                self.choose_screen(Screen::CheckoutHistory);
            }
            Command::CheckoutHistoryPage(page) => {
                if self.screen != Screen::CheckoutHistory {
                    return Err(rescue_core::RescueError::Invalid("checkout history closed"));
                }
                self.checkout_history_page = page.min(
                    self.checkout_history
                        .as_ref()
                        .map_or(0, |rows| rows.len().div_ceil(4).saturating_sub(1)),
                );
            }
            Command::LeaveCheckoutPublication => {
                if !matches!(
                    self.screen,
                    Screen::CheckoutConsent | Screen::CheckoutPending | Screen::CheckoutResult
                ) {
                    return Err(rescue_core::RescueError::Invalid(
                        "publication screen closed",
                    ));
                }
                self.choose_screen(Screen::SyncReadiness);
            }
            Command::CancelHistoricalCheckout => {
                if self.screen != Screen::HistoricalCheckoutReview {
                    return Err(rescue_core::RescueError::Invalid("checkout preview closed"));
                }
                if !self.historical_checkout.as_ref().is_some_and(|r| {
                    self.checkout_review_current(r)
                        && self
                            .checkout_project_identity()
                            .is_ok_and(|p| p == r.project)
                }) {
                    self.discard_checkout_review();
                } else {
                    self.choose_screen(Screen::RemoteTreeResult);
                }
            }
            Command::ReviewPublicNote(path) => {
                if self.screen != Screen::RemoteTreeResult {
                    return Err(rescue_core::RescueError::Invalid(
                        "open a validated tree first",
                    ));
                }
                self.note_pick = Some(self.current_note_pick(&path).ok_or(
                    rescue_core::RescueError::Invalid("note not in validated tree candidate list"),
                )?);
                self.choose_screen(Screen::GitNoteRequest);
            }
            Command::BeginPublicNote => {
                if self.screen != Screen::GitNoteRequest || self.public_note_pending.is_some() {
                    return Err(rescue_core::RescueError::Invalid(
                        "note retrieval review closed",
                    ));
                }
                let pick = self
                    .note_pick
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "missing reviewed note selection",
                    ))?;
                if self.current_note_pick(&pick.path).as_ref() != Some(pick) {
                    return Err(rescue_core::RescueError::Invalid(
                        "selected note changed; review again",
                    ));
                }
                let id = next_public_note_request()?;
                self.public_note_pending = Some(id);
                self.choose_screen(Screen::GitNoteWaiting);
            }
            Command::CancelPublicNote => {
                if !matches!(
                    self.screen,
                    Screen::GitNoteRequest
                        | Screen::GitNoteWaiting
                        | Screen::GitNoteReview
                        | Screen::GitNoteApproved
                ) {
                    return Err(rescue_core::RescueError::Invalid("note review closed"));
                }
                self.choose_screen(Screen::RemoteTreeResult);
            }
            Command::GitNotePage(page) => {
                if self.screen == Screen::GitNoteReview
                    && let Some(r) = self.git_note_review.as_mut()
                    && page < r.ranges.len()
                    && page.abs_diff(r.page) == 1
                {
                    r.page = page;
                    r.viewed[page] = true;
                }
            }
            Command::ApprovePublicNote => {
                if self.screen != Screen::GitNoteReview {
                    return Err(rescue_core::RescueError::Invalid(
                        "downloaded note review closed",
                    ));
                }
                let r = self
                    .git_note_review
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("review unavailable"))?;
                if r.viewed.is_empty() || !r.viewed.iter().all(|v| *v) {
                    return Err(rescue_core::RescueError::Invalid(
                        "view every page before approval",
                    ));
                }
                let review = self.git_note_review.take().unwrap();
                let valid = self.note_pick.as_ref().is_some_and(|pick| {
                    self.current_note_pick(&pick.path).as_ref() == Some(pick)
                        && pick.matches_candidate(&review.candidate)
                });
                let trusted_origin = cfg!(test)
                    || review.candidate.review().source().origin()
                        == rescue_core::git_note_review::GitNoteOrigin::PublicGitHubShallowFetch;
                if !valid || !trusted_origin {
                    self.choose_screen(Screen::RemoteTreeResult);
                    return Err(rescue_core::RescueError::Invalid(
                        "note review changed or unavailable; retrieve and review again",
                    ));
                }
                // Consuming confirm independently rechecks the immutable pack.
                // The resulting approved artifact is consumed by private import.
                let approved = match review.candidate.confirm(&review.digest) {
                    Ok(approved) => approved,
                    Err(_) => {
                        self.choose_screen(Screen::RemoteTreeResult);
                        return Err(rescue_core::RescueError::Invalid(
                            "note review changed or unavailable; retrieve and review again",
                        ));
                    }
                };
                let origin = approved.source().origin();
                self.git_note_result = Some(
                    match self.memory_library().import_approved_git_note(approved) {
                        Ok((id, created)) => GitNoteImportResult::Saved {
                            id,
                            created,
                            origin,
                        },
                        Err(_) => GitNoteImportResult::Failed,
                    },
                );
                self.choose_screen(Screen::GitNoteApproved);
            }
            Command::OpenImportedGitCopy => {
                if self.screen != Screen::GitNoteApproved {
                    return Err(rescue_core::RescueError::Invalid("import result closed"));
                }
                let Some(GitNoteImportResult::Saved { id, origin, .. }) = self.git_note_result
                else {
                    return Err(rescue_core::RescueError::Invalid("no confirmed saved copy"));
                };
                let n = self.memory_library().get(id).map_err(|_| {
                    rescue_core::RescueError::Invalid("saved copy no longer available")
                })?;
                let pick = self
                    .note_pick
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "selected Git source unavailable",
                    ))?;
                if !n.git_source().is_some_and(|source| {
                    source.origin() == origin
                        && source.owner() == pick.request.owner
                        && source.repo() == pick.request.repo
                        && source.branch() == pick.request.branch
                        && source.commit_id() == pick.request.reviewed_oid
                        && source.root_tree_id() == pick.root_tree_id
                        && source.path() == pick.path
                        && source.blob_id() == pick.blob_id
                        && n.body.len() == pick.byte_count
                }) {
                    return Err(rescue_core::RescueError::Invalid(
                        "saved Git copy no longer matches reviewed source",
                    ));
                }
                self.notes_query.clear();
                self.project_notes_filter = None;
                self.note_stack.clear();
                self.note_page = 0;
                self.selected_note = Some(n);
                self.choose_screen(Screen::Note);
            }
            Command::BrowseImportedNotes => {
                if self.screen != Screen::GitNoteApproved {
                    return Err(rescue_core::RescueError::Invalid("import result closed"));
                }
                self.notes_query.clear();
                self.notes_notice.clear();
                self.notes_page = 0;
                self.project_notes_filter = None;
                self.choose_screen(Screen::Notes);
            }
            Command::RemoteTreePage(page) => {
                if self.screen == Screen::RemoteTreeResult {
                    self.tree_page = page.min(
                        self.tree_report
                            .as_ref()
                            .map_or(0, |r| r.markdown.len().div_ceil(6).saturating_sub(1)),
                    );
                }
            }
            Command::RemotePage(page) => {
                if self.screen == Screen::RemoteRefs {
                    self.remote_page = page.min(
                        self.remote_report
                            .as_ref()
                            .map_or(0, |r| r.branches.len().div_ceil(6).saturating_sub(1)),
                    );
                }
            }
            Command::BeginGitIndex(format) => {
                if self.git_pending.is_some() {
                    return Err(rescue_core::RescueError::Invalid(
                        "previous document read still finishing",
                    ));
                }
                if self.screen != Screen::GitSnapshot {
                    return Err(rescue_core::RescueError::Invalid("Git inspection closed"));
                }
                self.git_pending = Some(format);
                self.git_report = None;
                self.git_notice.clear();
                self.git_page = 0;
            }
            Command::GitPage(page) => {
                if self.screen == Screen::GitSnapshot {
                    self.git_page = page.min(
                        self.git_report
                            .as_ref()
                            .map_or(0, |r| r.conflicts.len().div_ceil(6).saturating_sub(1)),
                    );
                }
            }
            Command::BeginVaultSource => {
                if self.screen != Screen::VaultSourcePath || self.vault_pending.is_some() {
                    return Err(rescue_core::RescueError::Invalid("vault selection closed"));
                }
                rescue_core::memory_library::validate_source_path(&self.draft)?;
                if self.draft.split('/').count() > 16 {
                    return Err(rescue_core::RescueError::Invalid(
                        "vault path has too many segments",
                    ));
                }
                self.vault_pending = Some(std::mem::take(&mut self.draft));
                self.choose_screen(Screen::VaultSourceWaiting);
                self.notes_notice.clear();
            }
            Command::CancelVaultSource => {
                if !matches!(
                    self.screen,
                    Screen::VaultSourceWaiting | Screen::VaultSourceReview
                ) {
                    return Err(rescue_core::RescueError::Invalid(
                        "no vault review to cancel",
                    ));
                }
                self.choose_screen(Screen::Notes);
                self.notes_notice = "Vault review discarded; no note imported.".into();
            }
            Command::VaultReviewPage(page) => {
                if self.screen == Screen::VaultSourceReview
                    && let Some(r) = self.vault_review.as_mut()
                    && page < r.ranges.len()
                    && page.abs_diff(r.page) == 1
                {
                    r.page = page;
                    r.viewed[page] = true;
                }
            }
            Command::ApproveVaultSource => {
                if self.screen != Screen::VaultSourceReview {
                    return Err(rescue_core::RescueError::Invalid("vault review closed"));
                }
                let read = self
                    .vault_review
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "vault review unavailable",
                    ))?;
                if read.viewed.is_empty() || !read.viewed.iter().all(|v| *v) {
                    return Err(rescue_core::RescueError::Invalid(
                        "view every page before importing",
                    ));
                }
                let review = self.vault_review.take().unwrap().review;
                let result = self.memory_library().commit_provider_import(review);
                self.notes_query.clear();
                self.notes_page = 0;
                self.choose_screen(Screen::Notes);
                self.notes_notice = match result {
                    Ok((_, true)) => {
                        "Reviewed provider-relative copy saved privately. No live vault sync."
                            .into()
                    }
                    Ok((_, false)) => {
                        "This reviewed provider-relative copy is already stored.".into()
                    }
                    Err(_) => "Import not confirmed; check copied notes before retrying.".into(),
                };
            }
            Command::BeginImportPath => {
                if self.screen != Screen::ImportPath {
                    return Err(rescue_core::RescueError::Invalid("path import closed"));
                }
                rescue_core::memory_library::validate_source_path(&self.draft)?;
                self.import_source_path = Some(std::mem::take(&mut self.draft));
                self.choose_screen(Screen::Notes);
                self.import_pending = true;
                self.notes_notice.clear();
            }
            Command::BeginImport => {
                if self.screen != Screen::Notes {
                    return Err(rescue_core::RescueError::Invalid("notes closed"));
                }
                self.import_source_path = None;
                self.import_pending = true;
                self.notes_notice.clear();
            }
            Command::ConfirmRemoveNote => {
                if self.screen != Screen::Note || self.selected_note.is_none() {
                    return Err(rescue_core::RescueError::Invalid("no selected note"));
                }
                self.screen = Screen::RemoveNote;
            }
            Command::RemoveSelectedNote => {
                if self.screen != Screen::RemoveNote {
                    return Err(rescue_core::RescueError::Invalid("confirm removal first"));
                }
                let id = self
                    .selected_note
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("note unavailable"))?
                    .id;
                self.memory_library().remove(id).map_err(|_| {
                    rescue_core::RescueError::Invalid("could not remove private copy")
                })?;
                self.notes_notice = "Private copy removed. Original document unchanged.".into();
                self.choose_screen(Screen::Notes);
            }
            Command::SearchHistory => {
                if self.screen != Screen::Memory {
                    return Err(rescue_core::RescueError::Invalid("memory closed"));
                }
                self.ui.refresh();
                self.history_page = 0;
            }
            Command::ClearHistorySearch => {
                self.history_query.clear();
                self.history_page = 0;
            }
            Command::HistoryPage(page) => {
                self.history_page = page;
            }
            Command::ReviewExport => {
                if self.screen != Screen::Memory {
                    return Err(rescue_core::RescueError::Invalid("memory closed"));
                }
                let latest = self.store()?.load(self.project()?.id())?;
                self.export_preview = Some(rescue_core::memory_export::HistoryExportPreview::new(
                    &latest,
                )?);
                self.ui.project = Some(latest);
                self.export_notice.clear();
                self.screen = Screen::ExportReview;
            }
            Command::OpenReconciliation => {
                if self.screen != Screen::Note {
                    return Err(rescue_core::RescueError::Invalid(
                        "open an associated note first",
                    ));
                }
                let project = self.store()?.load(self.project()?.id())?;
                let id = self
                    .selected_note
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("note unavailable"))?
                    .id;
                let source = self.memory_library().get(id)?;
                let path = source
                    .source_path
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "note requires a relative path label",
                    ))?;
                if !source.project_ids.iter().any(|p| p == project.id()) {
                    return Err(rescue_core::RescueError::Invalid(
                        "note must be associated with current project",
                    ));
                }
                let candidates = self
                    .memory_library()
                    .list()?
                    .into_iter()
                    .filter(|n| {
                        n.source_path.as_deref() == Some(path.as_str())
                            && n.project_ids.iter().any(|p| p == project.id())
                    })
                    .collect();
                self.reconciliation = Some(LocalReconciliation {
                    project_id: project.id().to_owned(),
                    path: path.clone(),
                    vault_label: String::new(),
                    candidates,
                    selected: vec![],
                    page: 0,
                    review: None,
                    verified_again: false,
                });
                self.choose_screen(Screen::ReconcileLabel);
            }
            Command::ChooseReconciliationLabel => {
                if self.screen != Screen::ReconcileLabel {
                    return Err(rescue_core::RescueError::Invalid(
                        "reconciliation label closed",
                    ));
                }
                let label = self.draft.as_str();
                if label.is_empty()
                    || label.len() > 64
                    || !label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "enter 1–64 letters, digits, hyphens or underscores",
                    ));
                }
                let r = self
                    .reconciliation
                    .as_mut()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "reconciliation unavailable",
                    ))?;
                r.vault_label = label.to_owned();
                self.choose_screen(Screen::ReconcileSelect);
            }
            Command::SelectReconciliationCopy(id) => {
                if self.screen != Screen::ReconcileSelect {
                    return Err(rescue_core::RescueError::Invalid("copy selection closed"));
                }
                let r = self
                    .reconciliation
                    .as_mut()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "reconciliation unavailable",
                    ))?;
                if r.selected.len() >= 3
                    || r.selected.contains(&id)
                    || !r.candidates.iter().any(|n| n.id == id)
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "select three distinct matching project copies",
                    ));
                }
                r.selected.push(id);
                r.page = 0;
            }
            Command::ReconciliationPage(page) => {
                if self.screen == Screen::ReconcileSelect
                    && let Some(r) = self.reconciliation.as_mut()
                {
                    r.page = page.min(r.candidates.len().div_ceil(6).max(1) - 1);
                }
            }
            Command::ResetReconciliationCopies => {
                if self.screen == Screen::ReconcileSelect
                    && let Some(r) = self.reconciliation.as_mut()
                {
                    r.selected.clear();
                    r.page = 0;
                }
            }
            Command::ReviewReconciliation => {
                if self.screen != Screen::ReconcileSelect {
                    return Err(rescue_core::RescueError::Invalid(
                        "reconciliation selection closed",
                    ));
                }
                let r = self
                    .reconciliation
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "reconciliation unavailable",
                    ))?;
                let [base, local, remote] = r.selected.as_slice() else {
                    return Err(rescue_core::RescueError::Invalid(
                        "select base, local and remote copies",
                    ));
                };
                let project = self.store()?.load(self.project()?.id())?;
                if project.id() != r.project_id {
                    return Err(rescue_core::RescueError::Invalid(
                        "project changed; restart review",
                    ));
                }
                use rescue_core::memory_reconciliation::{
                    PrivateObservation, PrivateReconciliationReview,
                };
                let review = PrivateReconciliationReview::prepare(
                    &self.memory_library(),
                    project.id(),
                    &r.vault_label,
                    &r.path,
                    [
                        PrivateObservation::Copy(*base),
                        PrivateObservation::Copy(*local),
                        PrivateObservation::Copy(*remote),
                    ],
                )?;
                let r = self.reconciliation.as_mut().unwrap();
                r.review = Some(review);
                r.verified_again = false;
                self.choose_screen(Screen::ReconcileResult);
            }
            Command::RecheckReconciliation => {
                if self.screen != Screen::ReconcileResult {
                    return Err(rescue_core::RescueError::Invalid(
                        "reconciliation review closed",
                    ));
                }
                let r = self
                    .reconciliation
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "reconciliation unavailable",
                    ))?;
                let valid = self.store()?.load(self.project()?.id())?.id() == r.project_id
                    && r.review.as_ref().is_some_and(|review| {
                        review.verify_current(&self.memory_library()).is_ok()
                    });
                if !valid {
                    self.choose_screen(Screen::Note);
                    return Err(rescue_core::RescueError::Invalid(
                        "selected observations changed; restart reconciliation",
                    ));
                }
                self.reconciliation.as_mut().unwrap().verified_again = true;
            }
            Command::ReviewPrivateNoteExport => {
                if self.screen != Screen::Note {
                    return Err(rescue_core::RescueError::Invalid(
                        "open a private note first",
                    ));
                }
                let id = self
                    .selected_note
                    .as_ref()
                    .ok_or(rescue_core::RescueError::Invalid("note unavailable"))?
                    .id;
                let review = rescue_core::memory_note_export::review_private_note_export(
                    &self.memory_library(),
                    id,
                )?;
                let ranges = context_page_ranges(review.body());
                if ranges.is_empty() {
                    return Err(rescue_core::RescueError::Invalid(
                        "empty export unavailable",
                    ));
                }
                let digest = review.digest().to_owned();
                let mut viewed = vec![false; ranges.len()];
                viewed[0] = true;
                self.private_note_export = Some(LocalPrivateNoteExport {
                    review,
                    digest,
                    ranges,
                    viewed,
                    page: 0,
                });
                self.private_export_notice = None;
                self.choose_screen(Screen::PrivateNoteExport);
            }
            Command::PrivateNoteExportPage(page) => {
                if self.screen == Screen::PrivateNoteExport
                    && let Some(r) = self.private_note_export.as_mut()
                    && page < r.ranges.len()
                    && page.abs_diff(r.page) == 1
                {
                    r.page = page;
                    r.viewed[page] = true;
                }
            }
            Command::BeginExport => {
                match self.screen {
                    Screen::ExportReview => {
                        self.current_export()?;
                    }
                    Screen::PrivateNoteExport => {
                        let r = self.private_note_export.as_ref().ok_or(
                            rescue_core::RescueError::Invalid("review private note first"),
                        )?;
                        if self.selected_note.as_ref().map(|n| n.id) != Some(r.review.note_id())
                            || r.viewed.is_empty()
                            || !r.viewed.iter().all(|v| *v)
                        {
                            return Err(rescue_core::RescueError::Invalid(
                                "view every page of the selected note before saving",
                            ));
                        }
                    }
                    _ => return Err(rescue_core::RescueError::Invalid("review the export first")),
                }
                self.export_stage = 1;
            }
            Command::OpenProject(id) => {
                self.history_query.clear();
                self.history_page = 0;
                self.export_notice.clear();
                self.detail_from_recovery = false;
                self.checkpoint_review = None;
                let project = self.store()?.load(&id)?;
                self.ui.project_id = id;
                self.ui.project = Some(project);
                self.ui.navigate(Route::Dashboard);
                self.screen = Screen::Main;
            }
            Command::OpenRecoveryTask(id) => {
                if self.screen != Screen::Recovery {
                    self.recovery_page = 0;
                }
                self.ui.refresh();
                let index = self
                    .project()?
                    .tasks()
                    .iter()
                    .position(|t| t.id() == id && t.state() == TaskState::Interrupted)
                    .ok_or(rescue_core::RescueError::Invalid(
                        "That interruption is no longer current; refresh the queue",
                    ))?;
                self.ui
                    .activate(Action::SelectTask(index), Layout::for_view(360, 640));
                self.detail_from_recovery = true;
                self.checkpoint_review = None;
                self.screen = Screen::Main;
            }
            Command::RecoveryPage(page) => {
                self.ui.refresh();
                self.recovery_page = page.min(self.recovery_pages().saturating_sub(1));
            }
            Command::ReturnRecovery => {
                self.ui.refresh();
                self.recovery_page = self
                    .recovery_page
                    .min(self.recovery_pages().saturating_sub(1));
                self.screen = Screen::Recovery;
                self.detail_from_recovery = false;
            }
            Command::ToggleDependency(id) => {
                if self.screen != Screen::Dependencies {
                    return Err(rescue_core::RescueError::Invalid(
                        "dependency editor closed",
                    ));
                }
                let task = self
                    .ui
                    .current_task()
                    .ok_or(rescue_core::RescueError::Invalid("no selected task"))?;
                if id == task.id() || !self.project()?.tasks().iter().any(|t| t.id() == id) {
                    return Err(rescue_core::RescueError::Invalid("invalid prerequisite"));
                }
                if let Some(i) = self.dependency_draft.iter().position(|x| x == &id) {
                    self.dependency_draft.remove(i);
                } else {
                    if self.dependency_draft.len() >= rescue_core::tasks::MAX_DEPENDENCIES {
                        return Err(rescue_core::RescueError::Invalid("dependency limit"));
                    }
                    self.dependency_draft.push(id);
                }
            }
            Command::DependencyPage(page) | Command::AssignmentPage(page) => {
                self.editor_page = page;
            }
            Command::SaveDependencies => {
                if self.screen != Screen::Dependencies {
                    return Err(rescue_core::RescueError::Invalid(
                        "dependency editor closed",
                    ));
                }
                let original = self.project()?;
                let revision = original.revision();
                if self.edit_revision != Some(revision) {
                    return Err(rescue_core::RescueError::Invalid(
                        "draft stale; reopen editor",
                    ));
                }
                let id = self
                    .ui
                    .current_task()
                    .ok_or(rescue_core::RescueError::Invalid("no selected task"))?
                    .id()
                    .to_owned();
                if self.store()?.load(original.id())?.revision() != revision {
                    return Err(rescue_core::RescueError::Invalid(
                        "draft stale; reopen editor",
                    ));
                }
                let mut candidate = original.clone();
                candidate.set_dependencies(&id, &self.dependency_draft)?;
                if candidate != *original {
                    self.ui.project = Some(self.store()?.save(&candidate, Some(revision))?);
                }
                self.ui.status = "LOCAL CHECKPOINT SAVED";
                self.choose_screen(Screen::Main);
            }
            Command::CheckpointContinue => {
                if self.screen != Screen::CheckpointSummary || self.draft.trim().is_empty() {
                    return Err(rescue_core::RescueError::Invalid(
                        "enter a checkpoint summary",
                    ));
                }
                self.checkpoint_summary = self.draft.clone();
                self.draft.clear();
                self.screen = Screen::CheckpointNext;
            }
            Command::CheckpointSave => {
                if self.screen != Screen::CheckpointNext {
                    return Err(rescue_core::RescueError::Invalid(
                        "checkpoint editor closed",
                    ));
                }
                let original = self.project()?;
                let revision = original.revision();
                if self.edit_revision != Some(revision) {
                    return Err(rescue_core::RescueError::Invalid(
                        "draft stale; reopen checkpoint",
                    ));
                }
                let task = self
                    .ui
                    .current_task()
                    .ok_or(rescue_core::RescueError::Invalid("no selected task"))?;
                let ctx = rescue_core::recovery::RecoveryContext {
                    summary: self.checkpoint_summary.clone(),
                    next_action: self.draft.clone(),
                    remaining_work: vec![],
                    attempted_solutions: vec![],
                    evidence: vec![],
                    artifacts: vec![],
                };
                let checkpoint = self.store()?.save_recovery_checkpoint(
                    original.id(),
                    task.id(),
                    revision,
                    ctx,
                )?;
                self.checkpoint_review = Some(checkpoint);
                self.ui.status = "RECOVERY CHECKPOINT SAVED";
                self.choose_screen(Screen::Main);
                self.checkpoint_summary.clear();
            }
            Command::RecoverStoppedLocal => {
                let p = self.project()?;
                let task = self
                    .ui
                    .current_task()
                    .ok_or(rescue_core::RescueError::Invalid("no selected task"))?;
                let saved = self
                    .store()?
                    .recover_local_task(p.id(), task.id(), p.revision())?;
                self.ui.project = Some(saved);
                self.ui.status = "LOCAL SIMULATION RECOVERED";
            }
            Command::OpenCheckpoint(revision) => {
                if self.screen != Screen::CheckpointHistory {
                    return Err(rescue_core::RescueError::Invalid(
                        "checkpoint history closed",
                    ));
                }
                let p = self.project()?;
                let t = self
                    .ui
                    .current_task()
                    .ok_or(rescue_core::RescueError::Invalid("no selected task"))?;
                self.checkpoint_review = Some(self.store()?.recovery_checkpoint(
                    p.id(),
                    t.id(),
                    revision,
                )?);
            }
            Command::ReviewCheckpoint => {
                let p = self.project()?;
                let task = self
                    .ui
                    .current_task()
                    .ok_or(rescue_core::RescueError::Invalid("no selected task"))?;
                self.checkpoint_revisions = self
                    .store()?
                    .recovery_checkpoint_revisions(p.id(), task.id())?;
                self.checkpoint_review = None;
                self.screen = Screen::CheckpointHistory;
                self.editor_page = 0;
            }
            Command::HandoffSelected(agent) => {
                if self.screen != Screen::Handoff {
                    return Err(rescue_core::RescueError::Invalid("handoff editor closed"));
                }
                let original = self.project()?;
                if self
                    .ui
                    .current_task()
                    .is_some_and(|task| provider_owned_task(original, task))
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "legacy provider ownership has no verified stopped execution",
                    ));
                }
                let revision = original.revision();
                if self.edit_revision != Some(revision) {
                    return Err(rescue_core::RescueError::Invalid(
                        "draft stale; reopen editor",
                    ));
                }
                if !available_agents(original).any(|a| a.id() == agent) {
                    return Err(rescue_core::RescueError::Invalid("simulator unavailable"));
                }
                let id = self
                    .ui
                    .current_task()
                    .ok_or(rescue_core::RescueError::Invalid("no selected task"))?
                    .id()
                    .to_owned();
                let from = original
                    .agents()
                    .assignee(&id)
                    .ok_or(rescue_core::RescueError::Invalid("no owner"))?
                    .to_owned();
                let checkpoint = self
                    .store()?
                    .latest_recovery_checkpoint(original.id(), &id)?;
                let package = match checkpoint {
                    Some(p) if p.validate_against(original).is_ok() => p,
                    _ => Ui::recovery_package(original, &id)?,
                };
                let (p, receipt) = self.store()?.handoff_simulated(
                    original.id(),
                    &id,
                    &from,
                    &agent,
                    revision,
                    package.context().clone(),
                )?;
                self.ui.project = Some(p);
                self.ui.last_handoff = Some(receipt);
                self.ui.status = "HANDOFF PACKAGE SAVED";
                self.choose_screen(Screen::Main);
            }
            Command::AssignSelected(agent) => {
                if self.screen != Screen::Assignment {
                    return Err(rescue_core::RescueError::Invalid(
                        "assignment editor closed",
                    ));
                }
                let original = self.project()?;
                if self
                    .ui
                    .current_task()
                    .is_some_and(|task| provider_owned_task(original, task))
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "legacy provider ownership has no verified stopped execution",
                    ));
                }
                let revision = original.revision();
                if self.edit_revision != Some(revision) {
                    return Err(rescue_core::RescueError::Invalid(
                        "draft stale; reopen editor",
                    ));
                }
                if !available_agents(original).any(|a| a.id() == agent) {
                    return Err(rescue_core::RescueError::Invalid(
                        "simulated agent unavailable",
                    ));
                }
                let id = self
                    .ui
                    .current_task()
                    .ok_or(rescue_core::RescueError::Invalid("no selected task"))?
                    .id()
                    .to_owned();
                let mut candidate = original.clone();
                if candidate
                    .agents()
                    .agent(&agent)
                    .is_some_and(|a| a.status() == AgentStatus::Completed)
                {
                    candidate.record_simulated_status(&agent, AgentStatus::Idle)?;
                }
                candidate.assign(&id, &agent)?;
                self.ui.project = Some(self.store()?.save(&candidate, Some(revision))?);
                self.ui.status = "LOCAL CHECKPOINT SAVED";
                self.choose_screen(Screen::Main);
            }
            Command::ReleaseAssigned => {
                let original = self.project()?;
                let task = self
                    .ui
                    .current_task()
                    .ok_or(rescue_core::RescueError::Invalid("no selected task"))?;
                if task.state() != TaskState::Pending {
                    return Err(rescue_core::RescueError::Invalid(
                        "only pending assignment can be released",
                    ));
                }
                let owner = original
                    .agents()
                    .assignee(task.id())
                    .ok_or(rescue_core::RescueError::Invalid("no assigned agent"))?;
                if !original
                    .agents()
                    .agent(owner)
                    .is_some_and(|a| matches!(a.kind(), AgentKind::Simulated))
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "local simulator required",
                    ));
                }
                let mut candidate = original.clone();
                candidate.release_stopped(task.id(), owner)?;
                self.ui.project = Some(self.store()?.save(&candidate, Some(original.revision()))?);
                self.ui.status = "LOCAL CHECKPOINT SAVED";
            }
            Command::Screen(Screen::Main) => {
                if matches!(
                    self.screen,
                    Screen::Dependencies
                        | Screen::Assignment
                        | Screen::Handoff
                        | Screen::CheckpointSummary
                        | Screen::CheckpointNext
                ) {
                    self.ui.refresh();
                }
                if self.ui.route == Route::EditTitle {
                    self.ui
                        .activate(Action::TitleCancel, Layout::for_view(360, 640));
                }
                self.choose_screen(Screen::Main);
            }
            Command::Screen(screen) => {
                #[cfg(feature = "relay-pairing-client")]
                if matches!(
                    screen,
                    Screen::RelayPairingObservation
                        | Screen::RelayPairedCatalogReview
                        | Screen::RelayPairingMetadataSelection
                        | Screen::RelayPairingFingerprint
                        | Screen::RelayPairingCode
                ) {
                    return Err(rescue_core::RescueError::Invalid(
                        "pairing lease requires exact reviewed enrollment",
                    ));
                }
                #[cfg(feature = "relay-catalog-client")]
                if screen == Screen::RelayCatalogObservation {
                    return Err(rescue_core::RescueError::Invalid(
                        "catalog observation requires explicit review",
                    ));
                }
                if matches!(
                    screen,
                    Screen::PrivateNoteExport
                        | Screen::AgentChat
                        | Screen::TaskChannel
                        | Screen::ChatCompose
                        | Screen::TaskCompose
                        | Screen::ExternalCoordination
                        | Screen::BridgeImport
                        | Screen::BridgeReview
                        | Screen::ProviderReadiness
                        | Screen::BackendRelayReadiness
                        | Screen::RelayScopeRehearsal
                        | Screen::RelayConnectionReview
                        | Screen::RelayPairingReview
                        | Screen::ProviderRegistration
                        | Screen::ProviderProfileKind
                        | Screen::ProviderProfileRegistration
                        | Screen::ProviderProfileRemoval
                        | Screen::AuthTarget
                        | Screen::AuthReview
                        | Screen::AuthEntry
                        | Screen::AuthRefsResult
                        | Screen::AuthTreeResult
                        | Screen::AuthNoteReview
                        | Screen::AuthNoteReviewed
                        | Screen::AuthNoteKeepReview
                        | Screen::AuthNoteKept
                        | Screen::ReconcileLabel
                        | Screen::ReconcileSelect
                        | Screen::ReconcileResult
                        | Screen::ContextSelect
                        | Screen::ContextReview
                        | Screen::ContextApproved
                        | Screen::ContextHistory
                        | Screen::VaultSourceWaiting
                        | Screen::VaultSourceReview
                        | Screen::RemoteTreeReview
                        | Screen::RemoteTreeWaiting
                        | Screen::RemoteTreeResult
                        | Screen::HistoricalCheckoutReview
                        | Screen::CheckoutConsent
                        | Screen::CheckoutPending
                        | Screen::CheckoutResult
                        | Screen::CheckoutHistory
                        | Screen::AssociationAnchor
                        | Screen::AssociationReview
                        | Screen::AssociationSaved
                        | Screen::PlanSelect
                        | Screen::PlanReview
                        | Screen::PlanSaved
                        | Screen::PlanHistory
                        | Screen::ReplacementDetails
                        | Screen::ReplacementReview
                        | Screen::ReplacementPlanned
                        | Screen::AttemptJournal
                        | Screen::AttemptCancelReview
                        | Screen::GitNoteRequest
                        | Screen::GitNoteWaiting
                        | Screen::GitNoteReview
                        | Screen::GitNoteApproved
                ) {
                    return Err(rescue_core::RescueError::Invalid(
                        "use the explicit context workflow",
                    ));
                }
                if screen == Screen::Dependencies
                    && !self
                        .ui
                        .current_task()
                        .is_some_and(|t| t.state() == TaskState::Pending)
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "only pending tasks can edit prerequisites",
                    ));
                }
                if screen == Screen::Assignment
                    && !self
                        .ui
                        .details_actions()
                        .iter()
                        .flatten()
                        .any(|(a, _)| *a == Action::Assign)
                {
                    return Err(rescue_core::RescueError::Invalid("assignment unavailable"));
                }
                if screen == Screen::CheckpointSummary
                    && !self
                        .ui
                        .current_task()
                        .is_some_and(|t| t.state() == TaskState::Interrupted)
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "interrupt task before recording recovery context",
                    ));
                }
                if screen == Screen::Handoff
                    && !self
                        .ui
                        .details_actions()
                        .iter()
                        .flatten()
                        .any(|(a, _)| *a == Action::Handoff)
                {
                    return Err(rescue_core::RescueError::Invalid("handoff unavailable"));
                }
                self.choose_screen(screen);
            }
            Command::Action(action) => {
                if matches!(action, Action::Navigate(_) | Action::SelectTask(_)) {
                    self.detail_from_recovery = false;
                    self.checkpoint_review = None;
                }
                self.ui.activate(action, Layout::for_view(360, 640));
                self.screen = Screen::Main;
            }
            Command::CatalogPage(page) => {
                self.catalog_page = page;
            }
            Command::RefreshCatalog => self.refresh_catalog(),
            Command::Theme(theme) => {
                PreferencesStore::new(&self.root).save(&UiPreferences::new(theme))?;
                self.theme = theme;
            }
            Command::CreateProject => {
                // Identifier generated independently of title; CAS catches a
                // concurrent creation instead of overwriting it.
                let catalog = self.store()?.list_projects()?;
                let id = (1..=10000)
                    .map(|n| format!("project-{n}"))
                    .find(|id| {
                        !catalog.projects.iter().any(|p| &p.id == id)
                            && !catalog.unreadable.contains(id)
                    })
                    .ok_or(rescue_core::RescueError::Invalid("project limit"))?;
                let p = Project::new(&id, &self.draft)?;
                let saved = self.store()?.save(&p, None)?;
                self.history_query.clear();
                self.history_page = 0;
                self.export_notice.clear();
                self.ui.project_id = id;
                self.ui.project = Some(saved);
                self.ui.navigate(Route::Dashboard);
                self.screen = Screen::Main;
            }
            Command::OpenProviderReadiness => {
                if !matches!(self.screen, Screen::Main | Screen::Settings) {
                    return Err(rescue_core::RescueError::Invalid(
                        "open provider readiness from Agents or Settings",
                    ));
                }
                if self.screen == Screen::Main && self.ui.route != Route::Agents {
                    return Err(rescue_core::RescueError::Invalid("open Agents first"));
                }
                self.provider_return = self.screen;
                self.provider_notice.clear();
                self.ui.refresh();
                self.profile_page = 0;
                self.refresh_provider_profiles();
                self.choose_screen(Screen::ProviderReadiness);
            }
            Command::OpenBackendRelayReadiness => {
                if self.screen != Screen::ProviderReadiness {
                    return Err(rescue_core::RescueError::Invalid(
                        "open provider readiness first",
                    ));
                }
                self.relay_preview = Some(self.build_relay_preview()?);
                self.choose_screen(Screen::BackendRelayReadiness);
            }
            Command::RefreshBackendRelayReadiness => {
                if self.screen != Screen::BackendRelayReadiness {
                    return Err(rescue_core::RescueError::Invalid("relay readiness closed"));
                }
                if !self
                    .relay_preview
                    .as_ref()
                    .is_some_and(|r| self.relay_preview_current(r))
                {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "read scope changed; preview discarded",
                    ));
                }
                match self.build_relay_preview() {
                    Ok(preview) => self.relay_preview = Some(preview),
                    Err(_) => {
                        self.ui.refresh();
                        self.close_profile_edit();
                        return Err(rescue_core::RescueError::Invalid(
                            "workspace or private read scope changed; preview discarded",
                        ));
                    }
                }
            }
            Command::OpenRelayScopeRehearsal(sample) => {
                if self.screen != Screen::BackendRelayReadiness {
                    return Err(rescue_core::RescueError::Invalid(
                        "open backend relay readiness first",
                    ));
                }
                if !self
                    .relay_preview
                    .as_ref()
                    .is_some_and(|preview| self.relay_preview_current(preview))
                {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "local preview scope changed",
                    ));
                }
                match self.build_relay_preview() {
                    Ok(preview) => self.relay_preview = Some(preview),
                    Err(_) => {
                        self.ui.refresh();
                        self.close_profile_edit();
                        return Err(rescue_core::RescueError::Invalid(
                            "workspace or local scope changed; preview discarded",
                        ));
                    }
                }
                self.relay_rehearsal =
                    Some(RelayScopeRehearsal::prepare(sample).map_err(|_| {
                        rescue_core::RescueError::Invalid(
                            "local synthetic protocol rehearsal unavailable",
                        )
                    })?);
                self.choose_screen(Screen::RelayScopeRehearsal);
            }
            Command::CloseRelayScopeRehearsal => {
                if self.screen != Screen::RelayScopeRehearsal {
                    return Err(rescue_core::RescueError::Invalid("relay rehearsal closed"));
                }
                if self
                    .relay_preview
                    .as_ref()
                    .is_some_and(|r| self.relay_preview_current(r))
                {
                    match self.build_relay_preview() {
                        Ok(preview) => {
                            self.relay_preview = Some(preview);
                            self.choose_screen(Screen::BackendRelayReadiness);
                        }
                        Err(_) => {
                            self.ui.refresh();
                            self.close_profile_edit();
                        }
                    }
                } else {
                    self.close_profile_edit();
                }
            }
            Command::OpenRelayPairingReview => {
                if self.screen != Screen::BackendRelayReadiness {
                    return Err(rescue_core::RescueError::Invalid(
                        "open backend relay readiness first",
                    ));
                }
                if !self
                    .relay_preview
                    .as_ref()
                    .is_some_and(|r| self.relay_preview_current(r))
                {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid("pairing scope changed"));
                }
                match self.build_relay_preview() {
                    Ok(preview) => self.relay_preview = Some(preview),
                    Err(_) => {
                        self.ui.refresh();
                        self.close_profile_edit();
                        return Err(rescue_core::RescueError::Invalid("pairing scope changed"));
                    }
                }
                self.relay_pairing_review = Some(RelayPairingReviewState {
                    #[cfg(feature = "relay-pairing-client")]
                    review: None,
                });
                self.choose_screen(Screen::RelayPairingReview);
            }
            #[cfg(feature = "relay-pairing-client")]
            Command::BeginPairingMetadataSelection => {
                if self.screen != Screen::RelayPairingReview || !self.pairing_scope_current() {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "open current workspace pairing review first",
                    ));
                }
                self.pairing_provision = Some(PairingProvisionState::Metadata {
                    request: next_public_note_request()?,
                    deadline: std::time::Instant::now() + std::time::Duration::from_secs(120),
                });
                self.choose_screen(Screen::RelayPairingMetadataSelection);
            }
            #[cfg(feature = "relay-pairing-client")]
            Command::CancelPairingProvisioning => {
                if !self.cancel_pairing_provisioning() {
                    return Err(rescue_core::RescueError::Invalid(
                        "enrollment review closed",
                    ));
                }
            }
            #[cfg(feature = "relay-pairing-client")]
            Command::ConfirmRelayPairing(digest) => {
                if self.screen != Screen::RelayPairingReview || !self.pairing_scope_current() {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "pairing review scope changed",
                    ));
                }
                let review = self
                    .relay_pairing_review
                    .take()
                    .and_then(|r| r.review)
                    .ok_or(rescue_core::RescueError::Invalid(
                        "no trusted pairing provision",
                    ))?;
                if review.project_id() != self.project()?.id() {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "pairing workspace changed",
                    ));
                }
                let deadline = std::time::Instant::now() + review.remaining();
                let grant = review.confirm(&digest).map_err(|_| {
                    rescue_core::RescueError::Invalid("pairing review invalid or expired")
                })?;
                if RELAY_CATALOG_WORKER_BUSY
                    .compare_exchange(
                        false,
                        true,
                        std::sync::atomic::Ordering::AcqRel,
                        std::sync::atomic::Ordering::Acquire,
                    )
                    .is_err()
                {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "previous relay worker still finishing; begin fresh review",
                    ));
                }
                let reservation = RelayWorkerReservation;
                let cancellation = grant.cancellation();
                let (sender, receiver) = std::sync::mpsc::sync_channel(1);
                std::thread::Builder::new()
                    .name("relay-pairing-read".into())
                    .spawn(move || {
                        let result = grant.send();
                        drop(reservation);
                        let _ = sender.send(result);
                    })
                    .map_err(|_| {
                        rescue_core::RescueError::Invalid("pairing worker did not start")
                    })?;
                self.relay_pairing_observation = Some(RelayPairingObservationState {
                    cancellation,
                    receiver,
                    deadline,
                    lease: None,
                    failed: false,
                });
                self.choose_screen(Screen::RelayPairingObservation);
            }
            #[cfg(feature = "relay-pairing-client")]
            Command::RefreshRelayPairing => {
                if self.screen != Screen::RelayPairingObservation || !self.pairing_scope_current() {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "pairing observation scope changed",
                    ));
                }
                let project = self.project()?.id().to_owned();
                let state = self
                    .relay_pairing_observation
                    .as_mut()
                    .ok_or(rescue_core::RescueError::Invalid("no pairing observation"))?;
                if state.lease.is_some() {
                    if state
                        .lease
                        .as_ref()
                        .is_some_and(|l| l.remaining().is_zero())
                    {
                        state.lease = None;
                        state.failed = true;
                    }
                } else if !state.failed {
                    use std::sync::mpsc::TryRecvError;
                    if std::time::Instant::now() >= state.deadline {
                        self.close_profile_edit();
                        return Err(rescue_core::RescueError::Invalid(
                            "pairing review expired; observation discarded",
                        ));
                    }
                    match state.receiver.try_recv() {
                        Ok(Ok(lease))
                            if lease.project_id() == project && !lease.remaining().is_zero() =>
                        {
                            state.lease = Some(lease)
                        }
                        Ok(_) | Err(TryRecvError::Disconnected) => state.failed = true,
                        Err(TryRecvError::Empty) => {}
                    }
                }
            }
            #[cfg(feature = "relay-pairing-client")]
            Command::ReviewPairedCatalog => {
                if self.screen != Screen::RelayPairingObservation || !self.pairing_scope_current() {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid("pairing scope changed"));
                }
                let lease = self
                    .relay_pairing_observation
                    .as_mut()
                    .and_then(|r| r.lease.take())
                    .ok_or(rescue_core::RescueError::Invalid("no paired catalog lease"))?;
                if lease.project_id() != self.project()?.id() || lease.remaining().is_zero() {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "paired lease expired or out of scope",
                    ));
                }
                self.paired_catalog_review = Some(
                    lease
                        .review_fresh_catalog(std::time::Duration::from_secs(60))
                        .map_err(|_| {
                            rescue_core::RescueError::Invalid("paired catalog review unavailable")
                        })?,
                );
                self.choose_screen(Screen::RelayPairedCatalogReview);
            }
            #[cfg(feature = "relay-pairing-client")]
            Command::ConfirmPairedCatalog(digest) => {
                if self.screen != Screen::RelayPairedCatalogReview || !self.pairing_scope_current()
                {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "paired catalog review scope changed",
                    ));
                }
                let review =
                    self.paired_catalog_review
                        .take()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "no paired catalog review",
                        ))?;
                let project = self.project()?.id();
                if review.project_id() != project {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "paired catalog scope changed",
                    ));
                }
                let request_id = review.request_id().to_owned();
                let request_digest =
                    rescue_core::relay_protocol::catalog_review_digest(project, &request_id)
                        .map_err(|_| {
                            rescue_core::RescueError::Invalid("catalog request binding invalid")
                        })?;
                let grant = review.confirm(&digest).map_err(|_| {
                    rescue_core::RescueError::Invalid("paired catalog consent invalid or expired")
                })?;
                self.start_catalog_worker(grant, request_id, request_digest)?;
            }
            #[cfg(feature = "relay-pairing-client")]
            Command::DiscardPairingLease => {
                if !matches!(
                    self.screen,
                    Screen::RelayPairingObservation | Screen::RelayPairedCatalogReview
                ) {
                    return Err(rescue_core::RescueError::Invalid("pairing lease closed"));
                }
                self.close_profile_edit();
            }
            Command::CloseRelayPairingReview => {
                if self.screen != Screen::RelayPairingReview {
                    return Err(rescue_core::RescueError::Invalid("pairing review closed"));
                }
                self.close_profile_edit();
            }
            Command::OpenRelayConnectionReview => {
                if self.screen != Screen::BackendRelayReadiness {
                    return Err(rescue_core::RescueError::Invalid(
                        "open backend relay readiness first",
                    ));
                }
                if !self
                    .relay_preview
                    .as_ref()
                    .is_some_and(|r| self.relay_preview_current(r))
                {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid("relay scope changed"));
                }
                match self.build_relay_preview() {
                    Ok(preview) => self.relay_preview = Some(preview),
                    Err(_) => {
                        self.ui.refresh();
                        self.close_profile_edit();
                        return Err(rescue_core::RescueError::Invalid("relay scope changed"));
                    }
                }
                self.relay_connection_review = Some(RelayConnectionReviewState {
                    #[cfg(feature = "relay-catalog-client")]
                    provisioned: None,
                });
                self.choose_screen(Screen::RelayConnectionReview);
            }
            #[cfg(feature = "relay-catalog-client")]
            Command::ConfirmRelayCatalog(digest) => {
                if self.screen != Screen::RelayConnectionReview {
                    return Err(rescue_core::RescueError::Invalid("catalog review closed"));
                }
                if !self
                    .relay_preview
                    .as_ref()
                    .is_some_and(|r| self.relay_preview_current(r))
                    || self.build_relay_preview().is_err()
                {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "catalog review scope changed",
                    ));
                }
                let provisioned = self
                    .relay_connection_review
                    .take()
                    .and_then(|r| r.provisioned)
                    .ok_or(rescue_core::RescueError::Invalid(
                        "no trusted catalog provisioning",
                    ))?;
                let project = self.project()?.id();
                if provisioned.review.project_id() != project || !provisioned.valid_for_display() {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "catalog provision outside workspace scope",
                    ));
                }
                let request_id = provisioned.review.request_id().to_owned();
                let request_digest =
                    rescue_core::relay_protocol::catalog_review_digest(project, &request_id)
                        .map_err(|_| {
                            rescue_core::RescueError::Invalid("catalog request binding invalid")
                        })?;
                let grant = provisioned
                    .review
                    .confirm(&digest, provisioned.bearer)
                    .map_err(|_| {
                        rescue_core::RescueError::Invalid("catalog approval invalid or expired")
                    })?;
                self.start_catalog_worker(grant, request_id, request_digest)?;
            }
            #[cfg(feature = "relay-catalog-client")]
            Command::RefreshRelayCatalog => {
                if self.screen != Screen::RelayCatalogObservation {
                    return Err(rescue_core::RescueError::Invalid(
                        "catalog observation closed",
                    ));
                }
                if !self
                    .relay_preview
                    .as_ref()
                    .is_some_and(|r| self.relay_preview_current(r))
                    || self.build_relay_preview().is_err()
                {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "catalog scope changed; observation discarded",
                    ));
                }
                let project_id = self.project()?.id().to_owned();
                let observation = self
                    .relay_catalog_observation
                    .as_mut()
                    .ok_or(rescue_core::RescueError::Invalid("no catalog observation"))?;
                if observation.result.is_none() {
                    use std::sync::mpsc::TryRecvError;
                    match observation.receiver.try_recv() {
                        Ok(Ok(response)) => {
                            observation.result = Some(
                                response.catalog_status() == Some(rescue_core::relay_protocol::RelayCatalogStatus::MockOnly)
                                    && response.catalog_completeness() == Some(rescue_core::relay_protocol::RelayCatalogCompleteness::Unknown)
                                    && response.project_id() == project_id
                                    && response.request_id() == observation.request_id
                                    && response.review_digest() == observation.request_digest,
                            )
                        }
                        Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                            observation.result = Some(false)
                        }
                        Err(TryRecvError::Empty) => {}
                    }
                }
            }
            #[cfg(feature = "relay-catalog-client")]
            Command::CloseRelayCatalog => {
                if self.screen != Screen::RelayCatalogObservation {
                    return Err(rescue_core::RescueError::Invalid(
                        "catalog observation closed",
                    ));
                }
                self.close_profile_edit();
            }
            Command::CloseRelayConnectionReview => {
                if self.screen != Screen::RelayConnectionReview {
                    return Err(rescue_core::RescueError::Invalid(
                        "connection review closed",
                    ));
                }
                // An exit always discards the review. A fresh open is needed
                // even when no connection attempt was possible.
                self.close_profile_edit();
            }
            Command::CloseBackendRelayReadiness => {
                if self.screen != Screen::BackendRelayReadiness {
                    return Err(rescue_core::RescueError::Invalid("relay readiness closed"));
                }
                self.close_profile_edit();
            }
            Command::RefreshProviderProfiles => {
                if self.screen != Screen::ProviderReadiness {
                    return Err(rescue_core::RescueError::Invalid(
                        "provider readiness closed",
                    ));
                }
                self.refresh_provider_profiles();
            }
            Command::ProviderProfilePage(page) => {
                if self.screen != Screen::ProviderReadiness {
                    return Err(rescue_core::RescueError::Invalid("profile list closed"));
                }
                self.profile_page = page.min(
                    self.profile_snapshot
                        .as_ref()
                        .map_or(0, |s| s.profiles().len().div_ceil(4).saturating_sub(1)),
                );
            }
            Command::OpenProviderProfileKind => {
                if self.screen != Screen::ProviderReadiness {
                    return Err(rescue_core::RescueError::Invalid(
                        "provider readiness closed",
                    ));
                }
                self.refresh_provider_profiles();
                if self.profile_snapshot.as_ref().is_none_or(|s| {
                    s.profiles().len() >= rescue_core::provider_catalog::MAX_PROVIDER_PROFILES
                }) {
                    return Err(rescue_core::RescueError::Invalid(
                        "profile store unavailable or full",
                    ));
                }
                self.choose_screen(Screen::ProviderProfileKind);
            }
            Command::ChooseProfileProvider(provider) => {
                if self.screen != Screen::ProviderProfileKind {
                    return Err(rescue_core::RescueError::Invalid(
                        "profile provider selection closed",
                    ));
                }
                let snapshot =
                    self.profile_snapshot
                        .as_ref()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "profile store unavailable",
                        ))?;
                let stamp = CheckoutRootStamp::capture(&self.root).ok_or(
                    rescue_core::RescueError::Invalid("private storage unavailable"),
                )?;
                if !self.profile_edit_current(snapshot.revision(), &stamp) {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "profiles changed; review again",
                    ));
                }
                self.profile_registration = Some(ProfileRegistrationDraft {
                    provider,
                    revision: snapshot.revision(),
                    root: stamp,
                });
                self.choose_screen(Screen::ProviderProfileRegistration);
            }
            Command::SaveProviderProfile => {
                let label = std::mem::take(&mut self.draft);
                if self.screen != Screen::ProviderProfileRegistration
                    || !valid_profile_label(&label)
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "profile registration closed or invalid label",
                    ));
                }
                let draft =
                    self.profile_registration
                        .take()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "profile selection unavailable",
                        ))?;
                if !self.profile_edit_current(draft.revision, &draft.root) {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "profiles changed; no metadata saved",
                    ));
                }
                let current =
                    self.profile_snapshot
                        .as_ref()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "profile store unavailable",
                        ))?;
                let id = (1..=256)
                    .map(|n| format!("profile-{n}"))
                    .find(|id| !current.profiles().iter().any(|p| p.id() == id))
                    .ok_or(rescue_core::RescueError::Invalid("profile ID limit"))?;
                let outcome = self
                    .profiles()
                    .register(draft.revision, &id, draft.provider, &label);
                self.close_profile_edit();
                match outcome {
                    Ok(snapshot) => {
                        if self.profile_snapshot_root.as_ref() != Some(&draft.root)
                            || self.profile_snapshot.as_ref() != Some(&snapshot)
                        {
                            return Err(rescue_core::RescueError::Invalid(
                                "profile save reported; current list changed or unavailable",
                            ));
                        }
                        self.provider_notice="Disconnected provider profile saved locally. No agent or connection created.".into();
                    }
                    Err(_) => {
                        return Err(rescue_core::RescueError::Invalid(
                            "profile save not confirmed; review current list",
                        ));
                    }
                }
            }
            Command::ReviewProviderProfileRemoval(id) => {
                if self.screen != Screen::ProviderReadiness {
                    return Err(rescue_core::RescueError::Invalid("profile list closed"));
                }
                let snapshot =
                    self.profile_snapshot
                        .as_ref()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "profile store unavailable",
                        ))?;
                let profile = snapshot
                    .profiles()
                    .iter()
                    .skip(self.profile_page * 4)
                    .take(4)
                    .find(|p| p.id() == id)
                    .cloned()
                    .ok_or(rescue_core::RescueError::Invalid(
                        "select a profile on current page",
                    ))?;
                let stamp = CheckoutRootStamp::capture(&self.root).ok_or(
                    rescue_core::RescueError::Invalid("private storage unavailable"),
                )?;
                if !self.profile_edit_current(snapshot.revision(), &stamp) {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "profiles changed; review again",
                    ));
                }
                self.profile_removal = Some(ProfileRemovalDraft {
                    profile,
                    revision: snapshot.revision(),
                    root: stamp,
                });
                self.choose_screen(Screen::ProviderProfileRemoval);
            }
            Command::ConfirmProviderProfileRemoval => {
                if self.screen != Screen::ProviderProfileRemoval {
                    return Err(rescue_core::RescueError::Invalid(
                        "separate removal review required",
                    ));
                }
                let draft =
                    self.profile_removal
                        .take()
                        .ok_or(rescue_core::RescueError::Invalid(
                            "removal review unavailable",
                        ))?;
                if !self.profile_edit_current(draft.revision, &draft.root) {
                    self.close_profile_edit();
                    return Err(rescue_core::RescueError::Invalid(
                        "profiles changed; removal not confirmed",
                    ));
                }
                let outcome = self.profiles().remove(draft.revision, draft.profile.id());
                self.close_profile_edit();
                match outcome {
                    Ok(snapshot) => {
                        if self.profile_snapshot_root.as_ref() != Some(&draft.root)
                            || self.profile_snapshot.as_ref() != Some(&snapshot)
                        {
                            return Err(rescue_core::RescueError::Invalid(
                                "profile removal reported; current list changed or unavailable",
                            ));
                        }
                        self.provider_notice =
                            "Local profile metadata removed. Project agents unchanged.".into();
                    }
                    Err(_) => {
                        return Err(rescue_core::RescueError::Invalid(
                            "profile removal not confirmed; review current list",
                        ));
                    }
                }
            }
            Command::CancelProviderProfileDraft => {
                if !matches!(
                    self.screen,
                    Screen::ProviderProfileKind
                        | Screen::ProviderProfileRegistration
                        | Screen::ProviderProfileRemoval
                ) {
                    return Err(rescue_core::RescueError::Invalid("profile draft closed"));
                }
                self.close_profile_edit();
            }
            Command::ChooseProvider(provider) => {
                if self.screen != Screen::ProviderReadiness {
                    return Err(rescue_core::RescueError::Invalid(
                        "provider readiness closed",
                    ));
                }
                let project = self.project()?;
                let fresh = self.store()?.load(project.id())?;
                if fresh.revision() != project.revision() {
                    return Err(rescue_core::RescueError::Invalid(
                        "project changed; reopen provider readiness",
                    ));
                }
                self.provider_registration = Some(ProviderRegistrationDraft {
                    provider,
                    project_id: project.id().into(),
                    revision: project.revision(),
                });
                self.provider_notice.clear();
                self.choose_screen(Screen::ProviderRegistration);
            }
            Command::SaveProviderAgent => {
                let name = std::mem::take(&mut self.draft);
                if self.screen != Screen::ProviderRegistration
                    || !valid_provider_display_name(&name)
                {
                    return Err(rescue_core::RescueError::Invalid(
                        "provider registration closed or invalid display name",
                    ));
                }
                let r = self.provider_registration.as_ref().ok_or(
                    rescue_core::RescueError::Invalid("provider selection unavailable"),
                )?;
                let project = self.project()?;
                if project.id() != r.project_id
                    || project.revision() != r.revision
                    || self.store()?.load(project.id())?.revision() != r.revision
                {
                    self.ui.refresh();
                    self.choose_screen(Screen::ProviderReadiness);
                    return Err(rescue_core::RescueError::Invalid(
                        "project changed; registration not saved",
                    ));
                }
                let mut candidate = project.clone();
                let revision = project.revision();
                let provider = r.provider.label();
                let id = (1..=256)
                    .map(|n| format!("provider-{n}"))
                    .find(|id| candidate.agents().agent(id).is_none())
                    .ok_or(rescue_core::RescueError::Invalid("agent limit"))?;
                candidate.register_agent(
                    &id,
                    &name,
                    AgentRole::Developer,
                    AgentKind::Provider {
                        name: provider.into(),
                    },
                )?;
                self.ui.project = Some(self.store()?.save(&candidate, Some(revision))?);
                self.choose_screen(Screen::ProviderReadiness);
                self.provider_notice = format!(
                    "Registered {provider} agent metadata locally. Disconnected; cannot run or receive assignments."
                );
            }
            Command::CancelProviderRegistration => {
                if self.screen != Screen::ProviderRegistration {
                    return Err(rescue_core::RescueError::Invalid(
                        "provider registration closed",
                    ));
                }
                self.choose_screen(Screen::ProviderReadiness);
            }
            Command::LeaveProviderReadiness => {
                if self.screen != Screen::ProviderReadiness {
                    return Err(rescue_core::RescueError::Invalid(
                        "provider readiness closed",
                    ));
                }
                let settings_return = self.settings_return;
                let destination = self.provider_return;
                self.choose_screen(destination);
                if destination == Screen::Settings {
                    self.settings_return = settings_return;
                }
            }
            Command::CreateTask
            | Command::CreateAgent
            | Command::RenameTask
            | Command::SaveProgress => {
                let original = self.project()?;
                if self.edit_revision != Some(original.revision()) {
                    return Err(rescue_core::RescueError::Invalid(
                        "draft stale; reopen editor",
                    ));
                }
                let revision = original.revision();
                let mut candidate = original.clone();
                match cmd {
                    Command::CreateTask => {
                        let id = (1..=4096)
                            .map(|n| format!("task-{n}"))
                            .find(|id| !candidate.tasks().iter().any(|t| t.id() == id))
                            .ok_or(rescue_core::RescueError::Invalid("task limit"))?;
                        candidate.add_task(&id, &self.draft)?;
                    }
                    Command::CreateAgent => {
                        let id = (1..=256)
                            .map(|n| format!("sim-{n}"))
                            .find(|id| candidate.agents().agent(id).is_none())
                            .ok_or(rescue_core::RescueError::Invalid("agent limit"))?;
                        candidate.register_agent(
                            &id,
                            &self.draft,
                            AgentRole::Developer,
                            AgentKind::Simulated,
                        )?;
                    }
                    Command::RenameTask => {
                        let task = self
                            .ui
                            .current_task()
                            .ok_or(rescue_core::RescueError::Invalid("task missing"))?;
                        candidate.rename_task(task.id(), &self.draft)?;
                    }
                    Command::SaveProgress => {
                        let task = self
                            .ui
                            .current_task()
                            .ok_or(rescue_core::RescueError::Invalid("task missing"))?;
                        // Never accept inferred or provider progress through this UI.
                        if !matches!(task.state(), TaskState::Running)
                            || !original
                                .agents()
                                .assignee(task.id())
                                .and_then(|id| original.agents().agent(id))
                                .is_some_and(|a| matches!(a.kind(), AgentKind::Simulated))
                        {
                            return Err(rescue_core::RescueError::Invalid(
                                "progress requires an active simulated task",
                            ));
                        }
                        let number = self
                            .draft
                            .trim()
                            .parse::<u8>()
                            .ok()
                            .filter(|x| *x <= 100)
                            .ok_or(rescue_core::RescueError::Invalid(
                                "enter a number from 0 to 100",
                            ))?;
                        candidate.record_task_progress(task.id(), number)?;
                    }
                    _ => unreachable!(),
                }
                if candidate != *original {
                    self.ui.project = Some(self.store()?.save(&candidate, Some(revision))?);
                }
                self.ui.title_draft = None;
                if self.ui.route == Route::EditTitle {
                    self.ui.route = Route::Detail;
                }
                self.ui.status = "LOCAL CHECKPOINT SAVED";
                self.screen = Screen::Main;
            }
        }
        Ok(())
    }
    fn destination_key(&self) -> String {
        let project = self.ui.project.as_ref().map(Project::id).unwrap_or("");
        if self.screen.collaboration()
            && let Some(view) = &self.collaboration_view
        {
            return format!("{:?}:{project}:{}", self.screen, view.destination());
        }
        if self.screen.external_coordination()
            && let Some(view) = &self.external_coordination_view
        {
            return format!("{:?}:{project}:{}", self.screen, view.destination());
        }
        let task = if self.screen == Screen::Main
            && matches!(self.ui.route, Route::Detail | Route::EditTitle)
        {
            self.ui.current_task().map(|t| t.id()).unwrap_or("")
        } else {
            ""
        };
        let route = if self.screen == Screen::Main {
            format!("{:?}", self.ui.route)
        } else {
            String::new()
        };
        let page = match self.screen {
            Screen::Recovery => self.recovery_page,
            Screen::Notes => self.notes_page,
            Screen::GitSnapshot => self.git_page,
            Screen::RemoteRefs => self.remote_page,
            Screen::AuthRefsResult | Screen::AuthTreeResult | Screen::AuthNoteReview => {
                self.auth_page
            }
            Screen::RemoteTreeResult => self.tree_page,
            Screen::HistoricalCheckoutReview => {
                self.historical_checkout.as_ref().map_or(0, |r| r.page)
            }
            Screen::PlanSelect => self.sync_plan.as_ref().map_or(0, |r| r.page),
            Screen::PlanReview => self.sync_plan.as_ref().map_or(0, |r| r.review_page),
            Screen::PlanHistory => self.sync_plan_history_page,
            Screen::ReplacementDetails => self.replacement.as_ref().map_or(0, |r| r.fields.len()),
            Screen::ReplacementReview => self.replacement.as_ref().map_or(0, |r| r.page),
            Screen::AttemptJournal => self.attempt_page,
            Screen::CheckoutHistory => self.checkout_history_page,
            Screen::ProviderReadiness => self.profile_page,
            Screen::AssociationAnchor => self
                .association_review
                .as_ref()
                .map_or(0, |r| r.anchor_page),
            Screen::AssociationReview => self
                .association_review
                .as_ref()
                .map_or(0, |r| r.review_page),
            Screen::GitNoteReview => self.git_note_review.as_ref().map_or(0, |r| r.page),
            Screen::ContextSelect => self.context_review.as_ref().map_or(0, |r| r.selection_page),
            Screen::ContextReview => self.context_review.as_ref().map_or(0, |r| r.review_page),
            Screen::VaultSourceReview => self.vault_review.as_ref().map_or(0, |r| r.page),
            Screen::ContextHistory => self.context_history_page,
            Screen::PrivateNoteExport => self.private_note_export.as_ref().map_or(0, |r| r.page),
            Screen::ReconcileSelect => self
                .reconciliation
                .as_ref()
                .map_or(0, |r| r.selected.len() * 100 + r.page),
            Screen::Note => self.note_page,
            Screen::Relationships => self.relationship_page,
            _ => 0,
        };
        let note = if matches!(self.screen, Screen::Note | Screen::Relationships) {
            self.selected_note.as_ref().map(|n| n.id).unwrap_or(0)
        } else {
            0
        };
        // Fresh local stage tokens distinguish a canceled/reopened enrollment
        // even when screen title and project are unchanged. No credential or
        // imported metadata is part of the native destination identity.
        #[cfg(feature = "relay-pairing-client")]
        if let Some(stage) = &self.pairing_provision {
            return format!(
                "{:?}:{project}:{route}:{task}:{page}:{note}:enrollment:{}",
                self.screen,
                stage.request()
            );
        }
        format!("{:?}:{project}:{route}:{task}:{page}:{note}", self.screen)
    }
    fn recovery_pages(&self) -> usize {
        self.ui.project.as_ref().map_or(1, |p| {
            p.tasks()
                .iter()
                .filter(|t| t.state() == TaskState::Interrupted)
                .count()
                .div_ceil(6)
                .max(1)
        })
    }
    fn presentation(&self) -> Presentation {
        let mut p = Presentation::new(match self.screen {
            Screen::Projects => "Projects",
            Screen::AgentChat => "Agent chat",
            Screen::TaskChannel => "Shared task channel",
            Screen::ChatCompose => "Record local chat entry",
            Screen::TaskCompose => "Record task message",
            Screen::ExternalCoordination => "External coordination",
            Screen::BridgeImport => "Import bridge observation",
            Screen::BridgeReview => "Review bridge observation",
            Screen::Memory => "Memory",
            Screen::SyncReadiness => "Sync readiness",
            Screen::AuthTarget => "Review credentialed Git target",
            Screen::AuthReview => "Review one-time Git read",
            Screen::AuthEntry => "One-time Git credential entry",
            Screen::AuthRefsResult => "Credentialed Git refs result",
            Screen::AuthTreeResult => "Credentialed Git tree result",
            Screen::AuthNoteReview => "Credentialed Git note review",
            Screen::AuthNoteReviewed => "Credentialed Git note reviewed",
            Screen::AuthNoteKeepReview => "Confirm keep private Git note",
            Screen::AuthNoteKept => "Credentialed Git note kept",
            Screen::Notes => "Imported notes",
            Screen::GitSnapshot => "Git conflict snapshot",
            Screen::RemoteRefs => "Public Git remote",
            Screen::RemoteTreeReview => "Review Git tree inspection",
            Screen::RemoteTreeWaiting => "Git tree inspection",
            Screen::RemoteTreeResult => "Git tree result",
            Screen::HistoricalCheckoutReview => "Review historical checkout plan",
            Screen::CheckoutConsent => "Confirm isolated checkout publication",
            Screen::CheckoutPending => "Private checkout publication pending",
            Screen::CheckoutResult => "Private checkout publication result",
            Screen::CheckoutHistory => "Private checkout attempt history",
            Screen::AssociationAnchor => "Choose vault association anchor",
            Screen::AssociationReview => "Review vault association",
            Screen::AssociationSaved => "Vault association saved",
            Screen::PlanSelect => "Choose sync comparison copies",
            Screen::PlanReview => "Review local sync plan",
            Screen::PlanSaved => "Sync plan receipt",
            Screen::PlanHistory => "Sync plan history",
            Screen::ReplacementDetails => "Replacement commit details",
            Screen::ReplacementReview => "Review offline replacement",
            Screen::ReplacementPlanned => "Local replacement planned",
            Screen::AttemptJournal => "Sync attempt journal",
            Screen::AttemptCancelReview => "Review cancel planned attempt",
            Screen::GitNoteRequest => "Review Git note request",
            Screen::GitNoteWaiting => "Public Git note retrieval",
            Screen::GitNoteReview => "Review downloaded Git note",
            Screen::GitNoteApproved => "Git note import result",
            Screen::ImportPath => "Import with path label",
            Screen::VaultSourcePath => "Vault source path",
            Screen::VaultSourceWaiting => "Vault source selection",
            Screen::VaultSourceReview => "Review vault source",
            Screen::Note => "Read note",
            Screen::Relationships => "Note relationships",
            Screen::ComparePicker => "Choose comparison",
            Screen::CompareResult => "Compare copies",
            Screen::RemoveNote => "Remove copy",
            Screen::ExportReview => "Review Markdown",
            Screen::PrivateNoteExport => "Review private note export",
            Screen::ReconcileLabel => "Reconciliation label",
            Screen::ReconcileSelect => "Choose reconciliation copies",
            Screen::ReconcileResult => "Local reconciliation result",
            Screen::ContextSelect => "Select context notes",
            Screen::ContextReview => "Review exact context",
            Screen::ContextApproved => "Local review approved",
            Screen::ContextHistory => "Context preparation history",
            Screen::Recovery => "Recovery queue",
            Screen::Dependencies => "Prerequisites",
            Screen::Assignment => "Choose agent",
            Screen::Handoff => "Choose handoff recipient",
            Screen::CheckpointSummary => "Recovery checkpoint",
            Screen::CheckpointNext => "Next action",
            Screen::CheckpointHistory => "Checkpoint history",
            Screen::Settings => "Settings",
            Screen::NewProject => "New project",
            Screen::NewTask => "New task",
            Screen::NewAgent => "Register agent",
            Screen::ProviderReadiness => "Provider readiness",
            Screen::BackendRelayReadiness => "Backend relay readiness",
            Screen::RelayScopeRehearsal => "Local relay scope rehearsal",
            Screen::RelayConnectionReview => "Review backend connection",
            Screen::RelayPairingReview => "Review backend pairing",
            #[cfg(feature = "relay-pairing-client")]
            Screen::RelayPairingMetadataSelection => "Choose backend enrollment metadata",
            #[cfg(feature = "relay-pairing-client")]
            Screen::RelayPairingFingerprint => "Verify backend fingerprint",
            #[cfg(feature = "relay-pairing-client")]
            Screen::RelayPairingCode => "Enter one-time pairing code",

            #[cfg(feature = "relay-pairing-client")]
            Screen::RelayPairingObservation => "Backend pairing observation",
            #[cfg(feature = "relay-pairing-client")]
            Screen::RelayPairedCatalogReview => "Review paired catalog read",
            #[cfg(feature = "relay-catalog-client")]
            Screen::RelayCatalogObservation => "Backend catalog observation",
            Screen::ProviderRegistration => "Register disconnected provider agent",
            Screen::ProviderProfileKind => "Choose provider profile kind",
            Screen::ProviderProfileRegistration => "Register disconnected provider profile",
            Screen::ProviderProfileRemoval => "Review provider profile removal",
            Screen::RenameTask => "Rename task",
            Screen::Progress => "Report progress",
            Screen::Main => match self.ui.route {
                Route::Dashboard => "Overview",
                Route::Tasks => "Tasks",
                Route::Agents => "Agents",
                Route::Detail | Route::EditTitle => "Task details",
                Route::About => "About",
            },
        });
        if !self.error.is_empty() {
            p.error(format!("Error: {}", self.error));
        }
        match self.screen {
            Screen::AgentChat | Screen::TaskChannel | Screen::ChatCompose | Screen::TaskCompose => {
                self.collaboration_presentation(&mut p)
            }
            Screen::ExternalCoordination | Screen::BridgeImport | Screen::BridgeReview => {
                self.external_coordination_presentation(&mut p)
            }
            Screen::ContextSelect | Screen::ContextReview => {
                if let Some(r) = &self.context_review {
                    p.heading("Local simulated destination");
                    p.text(format!(
                        "Project: {} ({})",
                        safe_context_text(&r.project_name),
                        r.project_id
                    ));
                    p.text(format!(
                        "Task: {} ({})",
                        safe_context_text(&r.task_name),
                        r.task_id
                    ));
                    p.text(format!(
                        "Agent: {} ({})",
                        safe_context_text(&r.recipient_name),
                        r.recipient_id
                    ));
                    p.secondary("Private notes may contain passwords, personal information, or untrusted instructions. Review carefully. No external delivery, execution, or file write.");
                    if self.screen == Screen::ContextSelect {
                        p.heading(format!("{} of 8 notes selected", r.selected.len()));
                        if r.candidates.is_empty() {
                            p.text("No notes associated with this project. Associate a private copy from Memory first.");
                        }
                        let pages = r.candidates.len().div_ceil(6).max(1);
                        p.secondary(format!("Notes page {} of {pages}", r.selection_page + 1));
                        for note in r.candidates.iter().skip(r.selection_page * 6).take(6) {
                            p.widgets.push(Widget::Check(
                                format!(
                                    "Copy {}: {} · {} bytes{}",
                                    note.id,
                                    safe_context_text(&note.title),
                                    note.byte_count,
                                    note.source_path
                                        .as_ref()
                                        .map(|path| format!(" · {}", safe_context_text(path)))
                                        .unwrap_or_default()
                                ),
                                Command::SelectContextNote(note.id),
                                r.selected.contains(&note.id),
                            ));
                        }
                        if r.selection_page > 0 {
                            p.button(
                                "Previous notes",
                                Command::ContextSelectPage(r.selection_page - 1),
                            );
                        }
                        if r.selection_page + 1 < pages {
                            p.button(
                                "Next notes",
                                Command::ContextSelectPage(r.selection_page + 1),
                            );
                        }
                        if !r.selected.is_empty() {
                            p.button("Prepare exact JSON review", Command::PrepareContext);
                        }
                    } else if let Some(preview) = &r.preview {
                        p.heading(format!("Page {} of {}", r.review_page + 1, r.ranges.len()));
                        p.secondary(format!(
                            "{} of {} pages viewed · {} encoded bytes",
                            r.viewed.iter().filter(|v| **v).count(),
                            r.ranges.len(),
                            preview.as_str().len()
                        ));
                        p.secondary("Exact JSON content below. Invisible and directional characters and literal marker brackets are shown as ⟦U+XXXX⟧ for safe reading; original UTF-8 bytes are preserved for review confirmation.");
                        p.widgets.push(Widget::Text(
                            safe_context_text(&preview.as_str()[r.ranges[r.review_page].clone()]),
                            6,
                        ));
                        if r.review_page > 0 {
                            p.button(
                                "Previous review page",
                                Command::ContextReviewPage(r.review_page - 1),
                            );
                        }
                        if r.review_page + 1 < r.ranges.len() {
                            p.button(
                                "Next review page",
                                Command::ContextReviewPage(r.review_page + 1),
                            );
                        }
                        if r.viewed.iter().all(|v| *v) {
                            p.button(
                                "Approve local review (no delivery)",
                                Command::ApproveContext,
                            );
                        } else {
                            p.secondary("View every page before approving.");
                        }
                    }
                } else {
                    p.text("Context selection unavailable.");
                }
                p.button("Cancel and discard context", Command::Screen(Screen::Main));
            }
            Screen::ContextApproved => {
                p.heading("Review confirmed locally");
                if let Some(sequence) = self.context_approval_sequence {
                    p.text(format!("Private preparation receipt #{sequence} recorded."));
                }
                p.text("The exact package was revalidated, then discarded. Only local preparation metadata is retained. No context sent to an agent or provider; receipt grants no future access.");
                p.button("Return to task", Command::Screen(Screen::Main));
            }
            Screen::ContextHistory => {
                p.heading("Historical local preparations");
                p.secondary("Private metadata only. These receipts are not delivery, shared memory, permission, or proof the notes remain available.");
                let pages = self.context_receipts.len().div_ceil(6).max(1);
                p.secondary(format!(
                    "Page {} of {}",
                    self.context_history_page + 1,
                    pages
                ));
                if self.context_receipts.is_empty() {
                    p.text("No local context preparation receipts for this task.");
                }
                for r in self
                    .context_receipts
                    .iter()
                    .skip(self.context_history_page * 6)
                    .take(6)
                {
                    p.heading(format!("Preparation #{}", r.sequence()));
                    p.text(format!(
                        "Recipient: {} · project revision {}",
                        r.recipient_id(),
                        r.project_revision()
                    ));
                    p.secondary(format!(
                        "{} selected copies · {} encoded bytes",
                        r.note_ids().len(),
                        r.byte_count()
                    ));
                }
                if self.context_history_page > 0 {
                    p.button(
                        "Previous receipts",
                        Command::ContextHistoryPage(self.context_history_page - 1),
                    );
                }
                if self.context_history_page + 1 < pages {
                    p.button(
                        "Next receipts",
                        Command::ContextHistoryPage(self.context_history_page + 1),
                    );
                }
                p.button("Return to task", Command::Screen(Screen::Main));
            }
            Screen::AuthTarget
            | Screen::AuthReview
            | Screen::AuthEntry
            | Screen::AuthRefsResult
            | Screen::AuthTreeResult
            | Screen::AuthNoteReview
            | Screen::AuthNoteReviewed
            | Screen::AuthNoteKeepReview
            | Screen::AuthNoteKept => {
                if !cfg!(feature = "authenticated-git") {
                    p.text("Credentialed Git reads are not enabled in this build.");
                    p.button("Back to Sync readiness", Command::CancelAuthenticatedRefs);
                    return p;
                }
                if self.screen == Screen::AuthTarget {
                    p.heading("Choose exact repository");
                    p.secondary("Opt-in one-time credentialed refs read. Enter only the GitHub owner/repository label, never a token, password or URL. No account connection or sync is created.");
                    p.input("GitHub owner/repository", String::new(), false);
                    p.button("Review exact target", Command::ReviewAuthenticatedTarget);
                    p.button("Cancel", Command::CancelAuthenticatedRefs);
                } else if let Some((owner, repo)) = &self.auth_target {
                    if self.screen != Screen::AuthNoteKeepReview {
                        p.heading(format!(
                            "{}/{}",
                            safe_context_text(owner),
                            safe_context_text(repo)
                        ));
                        if let Some((branch, oid)) = &self.auth_branch {
                            p.text(format!("Reviewed branch: {}", safe_context_text(branch)));
                            p.secondary(format!("Reviewed commit: {oid}"));
                        }
                        #[cfg(feature = "authenticated-git")]
                        if let Some(pick) = &self.auth_note_pick {
                            p.text(format!(
                                "Reviewed path: {:?}",
                                safe_auth_ref_label(&pick.path)
                            ));
                            p.secondary(format!("Blob: {} · {} bytes", pick.blob, pick.byte_count));
                            p.secondary(format!("Root tree: {}", pick.root_tree));
                        }
                    }
                    match self.screen {
                        Screen::AuthReview => {
                            #[cfg(feature = "authenticated-git")]
                            let note_read = self.auth_note_pick.is_some();
                            #[cfg(not(feature = "authenticated-git"))]
                            let note_read = false;
                            if note_read {
                                p.text("Purpose: retrieve only this selected Markdown note from the reviewed depth-one branch tip. Fresh one-time read credentials required. The tip, tree and blob must match. Private content may be sensitive. Exact review first; no copy saved unless you separately confirm keeping it.");
                            } else if self.auth_branch.is_some() {
                                p.text("Purpose: fetch only the reviewed branch tip as a depth-one Git tree over HTTPS. Fresh credentials required. If the tip changed, stop; no automatic retry.");
                            } else {
                                p.text("Purpose: discover Git references once from this exact GitHub repository over HTTPS.");
                            }
                            p.secondary("Use an appropriately read-scoped GitHub token. Agent Rescue cannot inspect its permissions. The next screen takes one-time masked credentials, never stores them, and only submits after your explicit action. No checkout, account connection, upload, commit, push or sync.");
                            p.button(
                                "Continue to one-time credential entry",
                                Command::BeginAuthenticatedRefs,
                            );
                            p.button("Cancel", Command::CancelAuthenticatedRefs);
                        }
                        Screen::AuthEntry => {
                            p.secondary("One-time masked entry. Leaving or rotating discards this request. No credential is retained in the native controller.");
                            #[cfg(feature = "authenticated-git")]
                            if let Some(request_id) = self.auth_pending {
                                p.widgets.push(Widget::CredentialFields {
                                    request_id,
                                    owner: owner.clone(),
                                    repo: repo.clone(),
                                    branch: self
                                        .auth_branch
                                        .as_ref()
                                        .map_or(String::new(), |(b, _)| b.clone()),
                                    oid: self
                                        .auth_branch
                                        .as_ref()
                                        .map_or(String::new(), |(_, o)| o.clone()),
                                    purpose: if self.auth_branch.is_some() { 2 } else { 1 },
                                    note: self
                                        .auth_note_pick
                                        .as_ref()
                                        .map(|pick| (pick.path.clone(), pick.blob.clone())),
                                });
                            }
                        }
                        Screen::AuthRefsResult => {
                            p.text(&self.auth_notice);
                            #[cfg(feature = "authenticated-git")]
                            if let Some(result) = &self.auth_refs {
                                let refs = result.refs();
                                p.secondary(format!(
                                    "Default branch: {}",
                                    refs.default_branch
                                        .as_deref()
                                        .map(safe_auth_ref_label)
                                        .unwrap_or_else(|| "not advertised".into())
                                ));
                                p.secondary(format!(
                                    "HEAD: {}",
                                    refs.head.as_deref().unwrap_or("not advertised")
                                ));
                                p.heading(format!("{} branches observed", refs.branches.len()));
                                let pages = refs.branches.len().div_ceil(6).max(1);
                                p.secondary(format!(
                                    "Branches page {} of {pages}",
                                    self.auth_page + 1
                                ));
                                for (index, (name, oid)) in refs
                                    .branches
                                    .iter()
                                    .enumerate()
                                    .skip(self.auth_page * 6)
                                    .take(6)
                                {
                                    p.text(format!("{:?}", safe_auth_ref_label(name)));
                                    p.secondary(oid);
                                    if safe_auth_ref_label(name) == *name
                                        && crate::credential_read::ReadScope::tree(
                                            owner, repo, name, oid,
                                        )
                                        .is_some()
                                    {
                                        p.button(
                                            "Review depth-one tree for this branch",
                                            Command::SelectAuthenticatedBranch(index),
                                        );
                                    }
                                }
                                if self.auth_page > 0 {
                                    p.button(
                                        "Previous branches",
                                        Command::AuthRefsPage(self.auth_page - 1),
                                    );
                                }
                                if self.auth_page + 1 < pages {
                                    p.button(
                                        "Next branches",
                                        Command::AuthRefsPage(self.auth_page + 1),
                                    );
                                }
                                p.secondary("Credential supplied for one request; public repository access may not prove account authorization. These historical refs are not public-origin snapshot evidence and do not authorize any write. Result is discarded when leaving this screen.");
                            }
                            p.button(
                                "Back to Sync readiness (discard result)",
                                Command::CancelAuthenticatedRefs,
                            );
                        }
                        Screen::AuthTreeResult => {
                            p.text(&self.auth_notice);
                            #[cfg(feature = "authenticated-git")]
                            if let Some(result) = &self.auth_tree {
                                let snapshot = result.snapshot();
                                p.secondary(format!("Root tree: {}", snapshot.root_tree_id()));
                                p.secondary(format!("{} tree entries; {} decoded objects; {} bounded Markdown paths; {} excluded Markdown paths",snapshot.entry_count(),result.object_count(),snapshot.markdown().len(),snapshot.skipped_markdown_count()));
                                let pages = snapshot.markdown().len().div_ceil(4).max(1);
                                p.heading(format!(
                                    "Markdown paths page {} of {pages}",
                                    self.auth_page + 1
                                ));
                                for (index, row) in snapshot
                                    .markdown()
                                    .iter()
                                    .enumerate()
                                    .skip(self.auth_page * 4)
                                    .take(4)
                                {
                                    p.text(format!("{:?}", safe_auth_ref_label(row.path())));
                                    p.secondary(format!(
                                        "Blob: {} • {} bytes",
                                        row.object_id(),
                                        row.byte_count()
                                    ));
                                    if safe_auth_ref_label(row.path()) == row.path()
                                        && crate::credential_read::ReadScope::note(
                                            result.owner(),
                                            result.repo(),
                                            result.branch(),
                                            result.commit_id(),
                                            row.path(),
                                            row.object_id(),
                                        )
                                        .is_some()
                                    {
                                        p.button(
                                            "Review read request for this note",
                                            Command::SelectAuthenticatedNote(index),
                                        );
                                    }
                                }
                                if self.auth_page > 0 {
                                    p.button(
                                        "Previous paths",
                                        Command::AuthRefsPage(self.auth_page - 1),
                                    );
                                }
                                if self.auth_page + 1 < pages {
                                    p.button(
                                        "Next paths",
                                        Command::AuthRefsPage(self.auth_page + 1),
                                    );
                                }
                                p.secondary("Private repository metadata is held only for this screen. No note bodies, import, association, write or sync. This is not public-origin evidence.");
                            }
                            p.button(
                                "Back to Sync readiness (discard result)",
                                Command::CancelAuthenticatedRefs,
                            );
                        }
                        Screen::AuthNoteReview => {
                            p.text(&self.auth_notice);
                            #[cfg(feature = "authenticated-git")]
                            if let Some(r) = &self.auth_note_review
                                && self.auth_note_pick.as_ref().is_some_and(|pick| {
                                    pick.matches_target(
                                        self.auth_target.as_ref(),
                                        self.auth_branch.as_ref(),
                                    ) && pick.matches_review(&r.review)
                                })
                            {
                                let pages = r.coverage.ranges.len();
                                p.heading(format!("Review page {} of {pages}", self.auth_page + 1));
                                p.secondary(format!(
                                    "{} of {pages} pages viewed · review every page",
                                    r.coverage.viewed.iter().filter(|v| **v).count()
                                ));
                                p.secondary("Credentialed historical snapshot only. This may contain sensitive content. Markdown is inert text; uncommon control/format characters are shown using explicit Unicode markers.");
                                if let Some(range) = r.coverage.ranges.get(self.auth_page)
                                    && let Some(body) = r.review.body().get(range.clone())
                                {
                                    p.secondary(format!(
                                        "Exact source bytes {}–{} of {}",
                                        range.start + 1,
                                        range.end,
                                        r.review.byte_count()
                                    ));
                                    p.widgets.push(Widget::Text(safe_context_text(body), 6));
                                }
                                if self.auth_page > 0 {
                                    p.button(
                                        "Previous review page",
                                        Command::AuthRefsPage(self.auth_page - 1),
                                    );
                                }
                                if self.auth_page + 1 < pages {
                                    p.button(
                                        "Next review page",
                                        Command::AuthRefsPage(self.auth_page + 1),
                                    );
                                }
                                if r.digest == r.review.digest()
                                    && r.coverage.complete(r.review.body(), self.auth_page)
                                {
                                    p.button(
                                        "Continue to separate private-copy consent",
                                        Command::PrepareAuthenticatedNoteKeep,
                                    );
                                    p.button(
                                        "Acknowledge exact review and discard",
                                        Command::ConfirmAuthenticatedNote,
                                    );
                                }
                            }
                            p.button(
                                "Discard and return to Sync readiness",
                                Command::CancelAuthenticatedRefs,
                            );
                        }
                        Screen::AuthNoteKeepReview => {
                            p.heading("Keep this exact reviewed note?");
                            #[cfg(feature = "authenticated-git")]
                            if let Some(r) = &self.auth_note_keep
                                && self.auth_note_pick.as_ref().is_some_and(|pick| {
                                    pick.matches_target(
                                        self.auth_target.as_ref(),
                                        self.auth_branch.as_ref(),
                                    ) && pick.matches_import(&r.review)
                                })
                                && r.digest == r.review.digest()
                            {
                                let source = r.review.source();
                                p.heading("Exact historical source to keep");
                                p.text(format!(
                                    "Repository: {}/{}",
                                    safe_auth_ref_label(source.owner()),
                                    safe_auth_ref_label(source.repo())
                                ));
                                p.text(format!(
                                    "Branch: {:?}",
                                    safe_auth_ref_label(source.branch())
                                ));
                                p.text(format!("Path: {:?}", safe_auth_ref_label(source.path())));
                                p.secondary(format!("Commit: {}", source.commit_id()));
                                p.secondary(format!("Root tree: {}", source.root_tree_id()));
                                p.secondary(format!("Blob: {}", source.blob_id()));
                                p.text(format!(
                                    "{} reviewed UTF-8 bytes • app-private library only",
                                    r.review.byte_count()
                                ));
                                p.secondary("Historical credentialed retrieval, not a public/local Git origin, connected account, live vault or sync. Exact note and source metadata will persist locally until removed. Device storage is not a promise of encrypted private storage.");
                                p.secondary("Restricted copy: no project association, export, agent sharing, remote write, or synchronization. Credentials are never retained with the note.");
                                p.secondary(format!("Local keep-review digest: {}", r.digest));
                                p.button(
                                    "Confirm keep exact restricted private copy",
                                    Command::ConfirmAuthenticatedNoteKeep,
                                );
                            } else {
                                p.text("Keep-copy consent unavailable; nothing saved.");
                            }
                            p.button("Discard without saving", Command::CancelAuthenticatedRefs);
                        }
                        Screen::AuthNoteKept => {
                            p.text(&self.auth_notice);
                            p.secondary("Historical credentialed copy only. No project association, export, sharing or sync. No source changed.");
                            #[cfg(feature = "authenticated-git")]
                            if self.auth_kept_id.is_some() {
                                p.button(
                                    "Open saved restricted copy",
                                    Command::OpenKeptAuthenticatedNote,
                                );
                            }
                            p.button("Back to Sync readiness", Command::CancelAuthenticatedRefs);
                        }
                        Screen::AuthNoteReviewed => {
                            p.text(&self.auth_notice);
                            p.button("Back to Sync readiness", Command::CancelAuthenticatedRefs);
                        }
                        _ => unreachable!(),
                    }
                }
            }
            Screen::RemoteRefs => {
                p.heading("Check a public GitHub repository");
                p.secondary("This anonymous read-only check requests Git refs only. Tree inspection requires a separate confirmation. No credentials, push or local repository changes. The remote can change after the check.");
                if self.remote_pending.is_some() {
                    if self.remote_abandoned {
                        p.text("Previous request is finishing. Its result will be discarded. Retry when it finishes.");
                    } else {
                        if let Some(target) = &self.remote_target {
                            p.heading(format!("Checking {target}"));
                        }
                        p.text("Awaiting remote refs (up to 15 seconds). You can leave without waiting.");
                    }
                    p.button("Back to Memory (discard result)", Command::DiscardRead);
                    return p;
                }
                p.input("GitHub owner/repository", self.draft.clone(), false);
                p.button("Check public remote", Command::CheckRemote);
                if let Some(target) = &self.remote_target {
                    p.heading(target);
                }
                if !self.remote_notice.is_empty() {
                    p.text(&self.remote_notice);
                }
                if let Some(report) = &self.remote_report {
                    p.text(format!(
                        "Default branch: {}",
                        report.default_branch.as_deref().unwrap_or("not advertised")
                    ));
                    p.text(format!(
                        "HEAD: {}",
                        report.head.as_deref().unwrap_or("not advertised")
                    ));
                    let pages = report.branches.len().div_ceil(6).max(1);
                    let page = self.remote_page.min(pages - 1);
                    p.heading(format!("{} advertised branches", report.branches.len()));
                    if report.branches.is_empty() {
                        p.text("No branches advertised by this repository.");
                    } else {
                        p.secondary(format!("Branches page {} of {}", page + 1, pages));
                    }
                    for (name, oid) in report.branches.iter().skip(page * 6).take(6) {
                        p.text(format!("{name:?}"));
                        p.secondary(oid);
                        if valid_tree_oid(oid) {
                            p.button(
                                format!("Review tree for {name:?}"),
                                Command::ReviewRemoteTree(name.clone()),
                            );
                        } else {
                            p.secondary(
                                "Tree inspection currently supports SHA-1 branch tips only.",
                            );
                        }
                    }
                    if page > 0 {
                        p.button("Previous branches", Command::RemotePage(page - 1));
                    }
                    if page + 1 < pages {
                        p.button("Next branches", Command::RemotePage(page + 1));
                    }
                }
                p.button("Back to Memory", Command::Screen(Screen::Memory));
            }
            Screen::RemoteTreeReview | Screen::RemoteTreeWaiting | Screen::RemoteTreeResult => {
                if let Some(req) = &self.tree_request {
                    p.heading("Selected public repository");
                    p.text(format!("Repository: {}/{}", req.owner, req.repo));
                    p.text(format!("Branch: {:?}", safe_context_text(&req.branch)));
                    p.secondary(format!("Reviewed tip: {}", req.reviewed_oid));
                }
                match self.screen {
                    Screen::RemoteTreeReview => {
                        p.text("Confirm an anonymous, read-only depth-one Git upload-pack request for this reviewed SHA-1 branch tip. We recheck the branch before fetching, then validate the selected commit's tree. No fallback to full history.");
                        p.secondary("Bounded 2 MiB pack, 8 MiB expanded data and 512 KiB result metadata limits. The protocol may transfer additional Git objects; only the selected tree's metadata is displayed. No checkout, file import, push, source changes, or history verification.");
                        p.button(
                            "Confirm read-only tree inspection",
                            Command::BeginRemoteTree,
                        );
                    }
                    Screen::RemoteTreeWaiting => {
                        p.text("Checking the reviewed branch again and validating its selected tree. Two bounded HTTPS requests may take up to 30 seconds, plus local validation. You may leave and discard the result.");
                    }
                    Screen::RemoteTreeResult => {
                        p.text(&self.tree_notice);
                        if self.tree_snapshot.is_some() && self.ui.project.is_some() {
                            p.button(
                                "Review project vault association",
                                Command::OpenVaultAssociation,
                            );
                            p.secondary("Record only your assertion that a project-linked provider copy belongs with this historical Git snapshot.");
                            p.button("Review local sync comparison plan", Command::OpenSyncPlan);
                        } else if self.tree_report.is_some() {
                            p.secondary(
                                "Re-inspect a typed snapshot before reviewing a vault association.",
                            );
                        }
                        if let Some(report) = &self.tree_report {
                            if self.tree_snapshot.is_some() {
                                let selected = self
                                    .checkout_selection
                                    .as_ref()
                                    .map_or(0, |s| s.picks.len());
                                let bytes = self.checkout_selection.as_ref().map_or(0, |s| {
                                    s.picks.iter().map(|p| p.byte_count).sum::<usize>()
                                });
                                p.heading(format!("Checkout selection: {selected} of 16 notes"));
                                p.secondary(format!("{bytes} of 1048576 bytes. Explicit selection only; no publication."));
                                if selected > 0 {
                                    p.button(
                                        "Review selected checkout subset",
                                        Command::ReviewCheckoutSelection,
                                    );
                                    p.button(
                                        "Clear selected paths",
                                        Command::ClearCheckoutSelection,
                                    );
                                }
                            }
                            p.secondary(format!("Root tree: {}", report.root_tree_id));
                            p.text(format!(
                                "{} tree entries · {} expanded bytes",
                                report.entry_count, report.expanded_bytes
                            ));
                            p.heading(format!("{} Markdown candidates", report.markdown.len()));
                            p.secondary(format!(
                                "{} Markdown paths excluded by local note constraints.",
                                report.skipped_markdown_count
                            ));
                            p.secondary("Candidate paths and blob IDs are inert metadata, not verified note provenance or import permission. This snapshot may no longer be current.");
                            if report.markdown.is_empty() {
                                p.text("No eligible Markdown candidates in this selected tree.");
                            } else {
                                let pages = report.markdown.len().div_ceil(6);
                                p.secondary(format!(
                                    "Candidates page {} of {pages}",
                                    self.tree_page + 1
                                ));
                                for item in report.markdown.iter().skip(self.tree_page * 6).take(6)
                                {
                                    p.text(format!("{:?}", safe_context_text(&item.path)));
                                    p.secondary(format!(
                                        "{} bytes · blob {}",
                                        item.byte_count, item.object_id
                                    ));
                                    p.button(
                                        format!(
                                            "Review retrieval of {:?}",
                                            safe_context_text(&item.path)
                                        ),
                                        Command::ReviewPublicNote(item.path.clone()),
                                    );
                                    if self.tree_snapshot.is_some() {
                                        let selected =
                                            self.checkout_selection.as_ref().is_some_and(|s| {
                                                s.picks.iter().any(|p| {
                                                    p.path == item.path
                                                        && p.blob_id == item.object_id
                                                })
                                            });
                                        p.button(
                                            format!(
                                                "{} checkout path {:?}",
                                                if selected { "Remove" } else { "Select" },
                                                safe_context_text(&item.path)
                                            ),
                                            Command::ToggleCheckoutSelection(
                                                item.path.clone(),
                                                item.object_id.clone(),
                                            ),
                                        );
                                        if self.checkout_selection.is_none() {
                                            p.button(
                                                format!(
                                                    "Preview checkout plan for {:?}",
                                                    safe_context_text(&item.path)
                                                ),
                                                Command::ReviewHistoricalCheckout(
                                                    item.path.clone(),
                                                    item.object_id.clone(),
                                                ),
                                            );
                                        }
                                    }
                                }
                                if self.tree_page > 0 {
                                    p.button(
                                        "Previous candidates",
                                        Command::RemoteTreePage(self.tree_page - 1),
                                    );
                                }
                                if self.tree_page + 1 < pages {
                                    p.button(
                                        "Next candidates",
                                        Command::RemoteTreePage(self.tree_page + 1),
                                    );
                                }
                            }
                        }
                    }
                    _ => unreachable!(),
                }
                p.button(
                    if self.screen == Screen::RemoteTreeWaiting {
                        "Back to refs (discard result)"
                    } else {
                        "Back to refs"
                    },
                    Command::CancelRemoteTree,
                );
            }
            Screen::HistoricalCheckoutReview => {
                p.heading("Exact selected historical Markdown subset");
                p.secondary("Read-only generated plan. Nothing is published from this screen. A separate explicit consent can publish this exact subset inside fixed app-private storage only.");
                if let Some(r) = &self.historical_checkout
                    && self.checkout_review_current(r)
                {
                    let m = r.plan.manifest();
                    let index = r.note_indices[r.page];
                    let pick = &r.picks[index];
                    p.heading(format!(
                        "Selected note {} of {} · {} total bytes",
                        index + 1,
                        r.picks.len(),
                        r.picks.iter().map(|p| p.byte_count).sum::<usize>()
                    ));
                    p.text(format!(
                        "Repository label: {}/{}",
                        safe_context_text(m.owner()),
                        safe_context_text(m.repo())
                    ));
                    p.text(format!("Branch: {:?}", safe_context_text(m.branch())));
                    p.secondary(format!("Commit: {}", m.commit_id()));
                    p.secondary(format!("Root tree: {}", m.root_tree_id()));
                    p.secondary(git_origin_label(m.origin()));
                    p.text(format!(
                        "Selected path: {:?}",
                        safe_context_text(&pick.path)
                    ));
                    p.secondary(format!(
                        "Blob: {} · {} exact bytes",
                        pick.blob_id, pick.byte_count
                    ));
                    p.text(format!(
                        "Generated private destination ID (preview only): {}",
                        m.destination_id()
                    ));
                    p.secondary("No folder created yet. Publication would use the fixed isolated app-private checkout parent, never a user path.");
                    p.secondary(format!("Plan digest: {}", r.digest));
                    p.heading(format!("Review page {} of {}", r.page + 1, r.ranges.len()));
                    p.secondary(format!(
                        "{} of {} pages opened · inert display of exact historical bytes",
                        r.visited.iter().filter(|v| **v).count(),
                        r.ranges.len()
                    ));
                    if let Some(range) = r.ranges.get(r.page)
                        && let Some(body) = r
                            .plan
                            .review_note_body(index)
                            .and_then(|body| body.get(range.clone()))
                    {
                        p.secondary(format!(
                            "Source bytes {}–{} of {}",
                            range.start + 1,
                            range.end,
                            pick.byte_count
                        ));
                        p.widgets.push(Widget::Text(safe_context_text(body), 6));
                    }
                    if r.page > 0 {
                        p.button(
                            "Previous review page",
                            Command::HistoricalCheckoutPage(r.page - 1),
                        );
                    }
                    if r.page + 1 < r.ranges.len() {
                        p.button(
                            "Next review page",
                            Command::HistoricalCheckoutPage(r.page + 1),
                        );
                    }
                    if r.visited.iter().all(|v| *v) {
                        p.secondary("Every preview page opened. Read-only preview complete; nothing saved or approved for publication.");
                        if self.checkout_complete(r) {
                            p.button(
                                "Continue to separate publication consent",
                                Command::PrepareCheckoutPublication,
                            );
                        }
                    }
                } else {
                    p.text(
                        "Historical checkout plan unavailable or changed; discard this preview.",
                    );
                }
                p.button(
                    "Discard preview and return to tree",
                    Command::CancelHistoricalCheckout,
                );
            }
            Screen::CheckoutConsent => {
                p.heading("Publish exact reviewed subset?");
                if let Some(r) = &self.historical_checkout
                    && self.checkout_complete(r)
                {
                    let m = r.plan.manifest();
                    p.text(format!(
                        "Historical source: {}/{} · {:?}",
                        safe_context_text(m.owner()),
                        safe_context_text(m.repo()),
                        safe_context_text(m.branch())
                    ));
                    p.secondary(format!("Commit: {}", m.commit_id()));
                    p.text(format!("Destination ID: {}", m.destination_id()));
                    p.secondary(format!(
                        "{} notes · {} exact UTF-8 bytes",
                        r.picks.len(),
                        r.picks.iter().map(|p| p.byte_count).sum::<usize>()
                    ));
                    p.secondary(format!("Plan digest: {}", r.digest));
                    p.secondary("Creates only this selected historical Markdown subset in fixed isolated app-private storage. No full worktree, overwrite, source change, export, remote operation or sync. The result may be uncertain if interrupted; no automatic retry.");
                    p.button(
                        "Confirm publish exact isolated subset",
                        Command::ConfirmCheckoutPublication,
                    );
                }
                p.button(
                    "Discard without publication",
                    Command::LeaveCheckoutPublication,
                );
            }
            Screen::CheckoutPending => {
                p.heading("One confirmed private publication pending");
                p.secondary("The worker may already be writing. Leaving suppresses this screen, not necessarily publication. No automatic retry; journal evidence may remain.");
                p.button(
                    "Leave (outcome may be uncertain)",
                    Command::LeaveCheckoutPublication,
                );
            }
            Screen::CheckoutResult => {
                use rescue_core::git_checkout_journal::{
                    CheckoutPublication, CheckoutReadbackStatus,
                };
                if let Some(expected) = &self.checkout_expected {
                    p.text(format!("Destination ID: {}", expected.leaf));
                    p.secondary(format!(
                        "{} notes · {} bytes",
                        expected.notes, expected.bytes
                    ));
                }
                match &self.checkout_outcome {
                    Some(CheckoutOutcome::Report(r)) => {
                        p.heading(match r.publication() {
                            CheckoutPublication::Uncertain => "Publication uncertain",
                            CheckoutPublication::ReportedPublishedDurabilityUnknown => {
                                "Publication reported; durability unknown"
                            }
                            CheckoutPublication::ReportedPublishedDurabilityConfirmed => {
                                "Publication reported; durability confirmed"
                            }
                        });
                        p.secondary(match r.readback() {
                            CheckoutReadbackStatus::NotObserved => "Readback not observed",
                            CheckoutReadbackStatus::ExactSubsetObserved => {
                                "Exact subset independently observed"
                            }
                            CheckoutReadbackStatus::VerificationFailed => {
                                "Readback verification failed"
                            }
                        });
                    }
                    Some(CheckoutOutcome::NotStarted) => {
                        p.text("Worker did not execute publication. Nothing dispatched.")
                    }
                    _ => p.text("Publication status unknown; check local checkout attempt history. Do not retry automatically."),
                }
                p.secondary("Historical private evidence only. Not a live Git worktree, remote update or sync.");
                p.button(
                    "Open private checkout attempt history",
                    Command::OpenCheckoutHistory,
                );
                p.button("Back to Sync readiness", Command::LeaveCheckoutPublication);
            }
            Screen::CheckoutHistory => {
                use rescue_core::git_checkout_journal::{
                    CheckoutPublication as P, CheckoutReadbackStatus as R,
                };
                p.heading("Historical private checkout evidence");
                p.secondary("Local journal snapshot, not a new verification or proof of a live folder. Another confirmed worker may still be running. No automatic retry or publication from this screen.");
                match &self.checkout_history{
                    Some(rows)=>{
                        let uncertain=rows.iter().filter(|r|r.publication()==P::Uncertain).count();
                        let observed=rows.iter().filter(|r|r.readback()==R::ExactSubsetObserved).count();
                        p.heading(format!("{} recorded attempts",rows.len()));
                        p.secondary(format!("{uncertain} uncertain publication · {observed} exact readback observed historically"));
                        if rows.is_empty(){p.text("No recorded attempts in this private history. This is not proof of current filesystem state.");}
                        let pages=rows.len().div_ceil(4).max(1);
                        p.heading(format!("Checkout attempts page {} of {pages}",self.checkout_history_page+1));
                        for row in rows.iter().rev().skip(self.checkout_history_page*4).take(4){
                            p.heading(format!("Destination ID: {}",row.destination_id()));
                            p.secondary(format!("{} notes · {} bytes",row.note_count(),row.byte_count()));
                            p.secondary(format!("Reviewed plan digest: {}",row.digest()));
                            p.text(match row.publication(){P::Uncertain=>"Publication uncertain",P::ReportedPublishedDurabilityUnknown=>"Publication reported; durability unknown",P::ReportedPublishedDurabilityConfirmed=>"Publication reported; durability confirmed"});
                            p.secondary(match row.readback(){R::NotObserved=>"Readback not observed",R::ExactSubsetObserved=>"Exact subset independently observed (historical)",R::VerificationFailed=>"Readback verification failed"});
                        }
                        if self.checkout_history_page>0{p.button("Previous attempts",Command::CheckoutHistoryPage(self.checkout_history_page-1));}
                        if self.checkout_history_page+1<pages{p.button("Next attempts",Command::CheckoutHistoryPage(self.checkout_history_page+1));}
                    }
                    None=>p.error("Checkout history unavailable or invalid. No counts or outcomes can be verified; existing files were not changed."),
                }
                p.button("Refresh historical journal", Command::OpenCheckoutHistory);
                p.button(
                    "Back to Sync readiness",
                    Command::Screen(Screen::SyncReadiness),
                );
            }
            Screen::AssociationAnchor | Screen::AssociationReview | Screen::AssociationSaved => {
                p.heading("Vault association assertion");
                p.secondary("Select a previously verified provider-relative private copy associated with this project, then review its association with the exact Git snapshot. This is your assertion, not proof of the actual vault identity, repository ownership, branch freshness, authentication or sync.");
                if let Some(r) = &self.association_review {
                    p.text(format!("Project: {}", r.project_id));
                    if let Some(rev) = r.expected_revision {
                        p.secondary(format!("Existing assertion revision {rev}; confirmation replaces it explicitly."));
                    }
                    if self.screen == Screen::AssociationAnchor {
                        p.heading("Choose provider-copy anchor");
                        if r.anchors.is_empty() {
                            p.text("No verified provider-relative copies linked to this project. Import one from a selected vault folder, then explicitly associate it with this project first.");
                        }
                        let pages = r.anchors.len().div_ceil(6).max(1);
                        p.secondary(format!("Anchors page {} of {pages}", r.anchor_page + 1));
                        for n in r.anchors.iter().skip(r.anchor_page * 6).take(6) {
                            p.button(
                                format!(
                                    "Copy {} · {} · {}",
                                    n.id,
                                    safe_context_text(&n.title),
                                    safe_context_text(n.source_path.as_deref().unwrap_or(""))
                                ),
                                Command::SelectAssociationAnchor(n.id),
                            );
                        }
                        if r.anchor_page > 0 {
                            p.button(
                                "Previous anchors",
                                Command::AssociationAnchorPage(r.anchor_page - 1),
                            );
                        }
                        if r.anchor_page + 1 < pages {
                            p.button(
                                "Next anchors",
                                Command::AssociationAnchorPage(r.anchor_page + 1),
                            );
                        }
                    } else if self.screen == Screen::AssociationReview {
                        if let Some(review) = &r.review {
                            p.heading(format!(
                                "Review page {} of {}",
                                r.review_page + 1,
                                r.ranges.len()
                            ));
                            p.secondary("Exact metadata only; no note body, provider IDs or credentials. Review every page.");
                            p.widgets.push(Widget::Text(
                                safe_context_text(
                                    &review.as_str()[r.ranges[r.review_page].clone()],
                                ),
                                6,
                            ));
                            if r.review_page > 0 {
                                p.button(
                                    "Previous review page",
                                    Command::AssociationReviewPage(r.review_page - 1),
                                );
                            }
                            if r.review_page + 1 < r.ranges.len() {
                                p.button(
                                    "Next review page",
                                    Command::AssociationReviewPage(r.review_page + 1),
                                );
                            }
                            if !r.viewed.is_empty() && r.viewed.iter().all(|v| *v) {
                                p.button(
                                    "Confirm local association assertion",
                                    Command::ConfirmAssociation,
                                );
                            }
                        }
                    } else if let Some(saved) = &r.saved {
                        p.heading("Local assertion recorded");
                        p.button("Compare selected private copies", Command::OpenSyncPlan);
                        p.text(format!(
                            "Association revision {} · anchor copy {}",
                            saved.revision(),
                            saved.anchor_note_id()
                        ));
                        p.secondary("Nothing connected, transferred or authorized. The anchor and historical Git snapshot must be rechecked for a future plan.");
                    }
                }
                p.button("Back to tree", Command::CancelAssociation);
            }
            Screen::PlanSelect | Screen::PlanReview | Screen::PlanSaved => {
                p.heading("Compare observed private copies");
                p.secondary("Read-only plan against one historical verified tree and a local association assertion. No live source status, ownership, deletion, merge, upload, commit, push, sync or future authorization.");
                if let Some(r) = &self.sync_plan {
                    p.text(format!(
                        "Association revision {} · project {}",
                        r.association.revision(),
                        r.association.project_id()
                    ));
                    p.secondary(format!("Commit: {}", r.association.remote().commit_id()));
                    match self.screen {
                        Screen::PlanSelect => {
                            p.heading(format!("{} of 8 copies selected", r.selected.len()));
                            p.secondary("Select one exact provider-relative copy per path, from the same asserted vault and current project as the anchor. Unselected paths are not compared.");
                            let pages = r.candidates.len().div_ceil(6).max(1);
                            p.secondary(format!("Copies page {} of {pages}", r.page + 1));
                            if r.candidates.is_empty() {
                                p.text("No matching project-linked provider copies. Import and associate notes manually first.");
                            }
                            for n in r.candidates.iter().skip(r.page * 6).take(6) {
                                p.widgets.push(Widget::Check(
                                    format!(
                                        "Copy {} · {} · {} bytes",
                                        n.id,
                                        safe_context_text(n.source_path.as_deref().unwrap_or("")),
                                        n.byte_count
                                    ),
                                    Command::ToggleSyncPlanCopy(n.id),
                                    r.selected.contains(&n.id),
                                ));
                            }
                            if r.page > 0 {
                                p.button("Previous copies", Command::SyncPlanCopyPage(r.page - 1));
                            }
                            if r.page + 1 < pages {
                                p.button("Next copies", Command::SyncPlanCopyPage(r.page + 1));
                            }
                            if !r.selected.is_empty() {
                                p.button(
                                    "Prepare exact metadata comparison",
                                    Command::PrepareSyncPlan,
                                );
                            }
                        }
                        Screen::PlanReview => {
                            if let Some(review) = &r.review {
                                if r.review_page == 0 {
                                    p.heading("Observed classifications");
                                    for row in review.comparisons() {
                                        p.info(
                                            safe_context_text(row.path()),
                                            sync_comparison_label(row.kind()),
                                            "Observation",
                                        );
                                    }
                                }
                                p.heading(format!(
                                    "Review page {} of {}",
                                    r.review_page + 1,
                                    r.ranges.len()
                                ));
                                p.secondary(format!(
                                    "{} of {} pages viewed · exact metadata only, no note bodies",
                                    r.viewed.iter().filter(|v| **v).count(),
                                    r.ranges.len()
                                ));
                                p.widgets.push(Widget::Text(
                                    safe_context_text(
                                        &review.as_str()[r.ranges[r.review_page].clone()],
                                    ),
                                    6,
                                ));
                                if r.review_page > 0 {
                                    p.button(
                                        "Previous review page",
                                        Command::SyncPlanReviewPage(r.review_page - 1),
                                    );
                                }
                                if r.review_page + 1 < r.ranges.len() {
                                    p.button(
                                        "Next review page",
                                        Command::SyncPlanReviewPage(r.review_page + 1),
                                    );
                                }
                                if !r.viewed.is_empty() && r.viewed.iter().all(|v| *v) {
                                    p.button(
                                        "Confirm local plan receipt (no execution)",
                                        Command::ConfirmSyncPlan,
                                    );
                                    for row in review.comparisons().iter().filter(|row|row.kind()==rescue_core::memory_sync_state::SyncNoteChangeKind::Different && row.remote_blob_id().is_some() && row.local_blob_id().is_some()){if let Some(id)=row.local_note_id(){p.button(format!("Review offline replacement: {}",safe_context_text(row.path())),Command::OpenReplacement(id));}}
                                }
                            }
                        }
                        Screen::PlanSaved => {
                            if let Some(receipt) = &r.receipt {
                                p.heading(format!(
                                    "Local plan receipt #{} recorded",
                                    receipt.sequence()
                                ));
                                p.text(sync_receipt_counts(receipt));
                                p.secondary("Comparison metadata retained privately. No content transferred, no changes applied, no sync or future write grant.");
                            }
                        }
                        _ => unreachable!(),
                    }
                }
                p.button("Back to tree", Command::CancelSyncPlan);
            }
            Screen::PlanHistory => {
                p.heading("Historical local plan receipts");
                p.secondary("Metadata only. These records are not transfers, commits, sync results, or authority to act.");
                let pages = self.sync_plan_history.len().div_ceil(6).max(1);
                p.secondary(format!(
                    "Receipts page {} of {pages}",
                    self.sync_plan_history_page + 1
                ));
                if self.sync_plan_history.is_empty() {
                    p.text("No confirmed local plan receipts for this project.");
                }
                for r in self
                    .sync_plan_history
                    .iter()
                    .skip(self.sync_plan_history_page * 6)
                    .take(6)
                {
                    p.heading(format!("Plan receipt #{}", r.sequence()));
                    p.secondary(format!(
                        "Association {} · project revision {} · {} selected local copies",
                        r.association_revision(),
                        r.project_revision(),
                        r.note_ids().len()
                    ));
                    p.secondary(format!("Historical commit {}", r.remote_commit()));
                    p.text(sync_receipt_counts(r));
                }
                if self.sync_plan_history_page > 0 {
                    p.button(
                        "Previous receipts",
                        Command::SyncPlanHistoryPage(self.sync_plan_history_page - 1),
                    );
                }
                if self.sync_plan_history_page + 1 < pages {
                    p.button(
                        "Next receipts",
                        Command::SyncPlanHistoryPage(self.sync_plan_history_page + 1),
                    );
                }
                p.button(
                    "Back to Sync readiness",
                    Command::Screen(Screen::SyncReadiness),
                );
            }
            Screen::ReplacementDetails | Screen::ReplacementReview | Screen::ReplacementPlanned => {
                p.secondary("Offline draft for ONE existing Markdown blob against historical snapshot; user-asserted vault association only. No source or GitHub changes, no authenticated authority, no dispatch or automatic retry.");
                if let Some(r) = &self.replacement {
                    p.heading(format!(
                        "Private copy #{} · association {}",
                        r.note_id, r.association_revision
                    ));
                    match self.screen {
                        Screen::ReplacementDetails => {
                            let i = r.fields.len();
                            if let Some(label) = REPLACEMENT_FIELDS.get(i) {
                                p.heading(format!("Commit detail {} of 5", i + 1));
                                p.secondary("Enter explicit author/committer metadata, not a verified GitHub identity. Never enter a token or password.");
                                if i == 2 {
                                    p.secondary(
                                        "Seconds since 1970-01-01 UTC; no timestamp is guessed.",
                                    );
                                }
                                if i == 3 {
                                    p.secondary(
                                        "Example: +0800. Enter the actual intended offset.",
                                    );
                                }
                                p.input(label, String::new(), i == 2);
                                p.button(
                                    if i == 4 {
                                        "Prepare exact offline review"
                                    } else {
                                        "Next commit detail"
                                    },
                                    Command::ReplacementField,
                                );
                            }
                        }
                        Screen::ReplacementReview => {
                            p.heading(format!("Review page {} of {}", r.page + 1, r.ranges.len()));
                            p.secondary(format!("{} of {} pages viewed. Inert escaped representation; private content may be sensitive.",r.viewed.iter().filter(|v|**v).count(),r.ranges.len()));
                            if let Some(range) = r.ranges.get(r.page) {
                                p.widgets.push(Widget::Text(
                                    safe_context_text(&r.document[range.clone()]),
                                    6,
                                ));
                            }
                            if r.page > 0 {
                                p.button(
                                    "Previous review page",
                                    Command::ReplacementPage(r.page - 1),
                                );
                            }
                            if r.page + 1 < r.ranges.len() {
                                p.button("Next review page", Command::ReplacementPage(r.page + 1));
                            }
                            if !r.viewed.is_empty() && r.viewed.iter().all(|v| *v) {
                                p.button(
                                    "Record Planned locally (no dispatch)",
                                    Command::ConfirmReplacement,
                                );
                            }
                        }
                        Screen::ReplacementPlanned => {
                            p.heading(format!(
                                "Local attempt #{}",
                                r.planned_sequence.unwrap_or(0)
                            ));
                            p.text("Planned only. No credentials, network request or Git update. Exact draft bytes and inert intent discarded; receipt metadata retained. Cancel the planned attempt in the journal if no longer needed.");
                            p.button("Open attempt journal", Command::OpenAttemptJournal);
                        }
                        _ => unreachable!(),
                    }
                }
                p.button("Back to tree (discard draft)", Command::CancelReplacement);
            }
            Screen::AttemptJournal => {
                p.heading("Historical local attempt journal");
                p.secondary("Status reflects recorded evidence only. Local rehearsal is not a remote update. No automatic retry or dispatch.");
                let pages = self.attempt_journal.len().div_ceil(4).max(1);
                p.secondary(format!(
                    "Attempts page {} of {pages}",
                    self.attempt_page + 1
                ));
                if self.attempt_journal.is_empty() {
                    p.text("No attempts recorded for this project.");
                }
                for r in self
                    .attempt_journal
                    .iter()
                    .skip(self.attempt_page * 4)
                    .take(4)
                {
                    p.heading(format!(
                        "Attempt #{} · revision {}",
                        r.sequence(),
                        r.revision()
                    ));
                    p.text(attempt_status_label(r));
                    p.secondary(format!(
                        "{} / {} · {}",
                        safe_context_text(r.owner()),
                        safe_context_text(r.repo()),
                        safe_context_text(r.branch())
                    ));
                    p.secondary(format!("Old {}\nNew {}", r.old_oid(), r.new_oid()));
                    if r.status() == rescue_core::memory_sync_state::SyncAttemptStatus::Planned {
                        p.button(
                            "Review cancellation of this planned attempt",
                            Command::ReviewCancelAttempt(r.sequence(), r.revision()),
                        );
                    }
                }
                if self.attempt_page > 0 {
                    p.button(
                        "Previous attempts",
                        Command::AttemptPage(self.attempt_page - 1),
                    );
                }
                if self.attempt_page + 1 < pages {
                    p.button("Next attempts", Command::AttemptPage(self.attempt_page + 1));
                }
                p.button(
                    "Back to Sync readiness",
                    Command::Screen(Screen::SyncReadiness),
                );
            }
            Screen::AttemptCancelReview => {
                if let Some((project, sequence, revision)) = &self.attempt_cancel {
                    p.heading(format!("Cancel local planned attempt #{sequence}"));
                    p.text(format!(
                        "Project {} · attempt revision {revision}",
                        safe_context_text(project)
                    ));
                    p.secondary("A still-Planned record is marked Not sent. No remote cancellation, retry or change. If status changed, confirmation fails closed.");
                    p.button("Confirm local cancellation", Command::ConfirmCancelAttempt);
                }
                p.button("Keep planned attempt", Command::BackAttemptJournal);
            }
            Screen::GitNoteRequest
            | Screen::GitNoteWaiting
            | Screen::GitNoteReview
            | Screen::GitNoteApproved => {
                if let Some(pick) = &self.note_pick {
                    p.heading("Selected public Git source");
                    p.text(format!(
                        "Repository: {}/{}",
                        pick.request.owner, pick.request.repo
                    ));
                    p.text(format!(
                        "Branch: {:?}",
                        safe_context_text(&pick.request.branch)
                    ));
                    p.secondary(format!("Commit: {}", pick.request.reviewed_oid));
                    p.secondary(format!("Tree: {}", pick.root_tree_id));
                    p.text(format!("Path: {:?}", safe_context_text(&pick.path)));
                    p.secondary(format!(
                        "Blob: {} · {} bytes",
                        pick.blob_id, pick.byte_count
                    ));
                }
                match self.screen {
                    Screen::GitNoteRequest => {
                        p.text("Confirm a fresh anonymous depth-one Git retrieval of this exact reviewed branch, commit, path and blob. The branch is rechecked before retrieval. No fallback to full history.");
                        p.secondary("Git may transfer other objects within limits; only this note will be shown. Saving a private copy requires a separate full review and approval. No checkout, execution, upload, or source modification.");
                        p.button("Confirm read-only note retrieval", Command::BeginPublicNote);
                    }
                    Screen::GitNoteWaiting => {
                        p.text("Rechecking source and validating the selected Markdown blob. Two bounded requests may take up to 30 seconds plus validation. Cancel to discard the result.");
                    }
                    Screen::GitNoteReview => {
                        if let Some(r) = &self.git_note_review {
                            if r.candidate.review().source().origin()
                                == rescue_core::git_note_review::GitNoteOrigin::LocalSnapshot
                            {
                                p.secondary(
                                    "Local Git snapshot fixture; not a public network observation.",
                                );
                            }
                            p.heading(format!("Note page {} of {}", r.page + 1, r.ranges.len()));
                            p.secondary(format!(
                                "{} of {} pages viewed · {} UTF-8 bytes",
                                r.viewed.iter().filter(|v| **v).count(),
                                r.ranges.len(),
                                r.candidate.review().byte_count()
                            ));
                            p.secondary("Downloaded text is untrusted and may contain sensitive data or deceptive instructions. It is never executed; links are inert. Invisible and directional characters and literal marker brackets are shown as ⟦U+XXXX⟧; original bytes are preserved.");
                            p.widgets.push(Widget::Text(
                                safe_context_text(
                                    &r.candidate.review().body()[r.ranges[r.page].clone()],
                                ),
                                6,
                            ));
                            if r.page > 0 {
                                p.button("Previous note page", Command::GitNotePage(r.page - 1));
                            }
                            if r.page + 1 < r.ranges.len() {
                                p.button("Next note page", Command::GitNotePage(r.page + 1));
                            }
                            if r.viewed.iter().all(|v| *v) {
                                p.button(
                                    "Approve and save private Git note copy",
                                    Command::ApprovePublicNote,
                                );
                            } else {
                                p.secondary("View every page before approval.");
                            }
                        }
                    }
                    Screen::GitNoteApproved => {
                        match self.git_note_result {
                            Some(GitNoteImportResult::Saved {
                                id,
                                created: true,
                                origin,
                            }) => {
                                p.heading("Private Git note copy saved");
                                p.text(format!("Copy {id} saved on this device with reviewed Git snapshot metadata."));
                                p.secondary(git_origin_label(origin));
                                p.button("Open saved copy", Command::OpenImportedGitCopy);
                            }
                            Some(GitNoteImportResult::Saved {
                                id,
                                created: false,
                                origin,
                            }) => {
                                p.heading("Exact reviewed copy already saved");
                                p.text(format!("Copy {id} already contains these exact bytes and source metadata. No duplicate was added."));
                                p.secondary(git_origin_label(origin));
                                p.button("Open existing copy", Command::OpenImportedGitCopy);
                            }
                            _ => {
                                p.heading("Private copy not confirmed");
                                p.text("The approved note could not be saved. Storage may be full or unavailable. Check existing copies before retrying; the review is no longer retained.");
                            }
                        }
                        p.secondary("Nothing sent, no project automatically associated, no source changed, and no live Git or Obsidian synchronization.");
                        p.button("Browse private note library", Command::BrowseImportedNotes);
                    }
                    _ => unreachable!(),
                }
                p.button(
                    if matches!(self.screen, Screen::GitNoteWaiting | Screen::GitNoteReview) {
                        "Back to tree (discard note)"
                    } else {
                        "Back to tree"
                    },
                    Command::CancelPublicNote,
                );
            }
            Screen::VaultSourcePath => {
                p.heading("Select a vault-relative note");
                p.secondary("Enter the relative Markdown path, then choose its vault folder in Android. We read that exact path through the selected folder, not a user-provided identity. No persistent folder permission, Git sync, or source changes.");
                p.input("Vault-relative Markdown path", self.draft.clone(), false);
                p.button("Choose vault folder", Command::BeginVaultSource);
                p.button("Cancel", Command::Screen(Screen::Notes));
            }
            Screen::VaultSourceWaiting => {
                p.heading("Waiting for selected vault");
                if let Some(path) = &self.vault_pending {
                    p.text(format!("Requested note: {}", safe_context_text(path)));
                }
                p.secondary("Choose the folder in Android. Resolving the exact note may take time. Cancel to discard the selection, with no note imported.");
                p.button("Cancel and discard", Command::CancelVaultSource);
            }
            Screen::VaultSourceReview => {
                if let Some(r) = &self.vault_review {
                    p.heading("Review the selected document copy");
                    p.text(format!(
                        "Path verified within selected provider folder: {}",
                        safe_context_text(r.review.path())
                    ));
                    p.secondary("This proves the provider-relative traversal at selection time, not the original vault identity or live freshness. Private content may include secrets or untrusted instructions; no execution, upload, sync, or source changes.");
                    p.heading(format!("Page {} of {}", r.page + 1, r.ranges.len()));
                    p.secondary(format!(
                        "{} of {} pages viewed · {} UTF-8 bytes",
                        r.viewed.iter().filter(|v| **v).count(),
                        r.ranges.len(),
                        r.review.markdown().len()
                    ));
                    p.secondary("Exact Markdown below. Invisible and directional characters and literal marker brackets are shown as ⟦U+XXXX⟧; original text is kept unchanged.");
                    p.widgets.push(Widget::Text(
                        safe_context_text(&r.review.markdown()[r.ranges[r.page].clone()]),
                        6,
                    ));
                    if r.page > 0 {
                        p.button("Previous review page", Command::VaultReviewPage(r.page - 1));
                    }
                    if r.page + 1 < r.ranges.len() {
                        p.button("Next review page", Command::VaultReviewPage(r.page + 1));
                    }
                    if r.viewed.iter().all(|v| *v) {
                        p.button("Import reviewed private copy", Command::ApproveVaultSource);
                    } else {
                        p.secondary("View every page before importing.");
                    }
                }
                p.button("Cancel and discard", Command::CancelVaultSource);
            }
            Screen::ImportPath => {
                p.heading("Label the source note");
                p.secondary("Enter the original vault-relative path, e.g. Plans/Guide.md, then select that document. The label is supplied by you, not verified against a vault. No source path is opened.");
                p.input("Vault-relative Markdown path", self.draft.clone(), false);
                p.button("Choose matching document", Command::BeginImportPath);
                p.button("Cancel", Command::Screen(Screen::Notes));
            }
            Screen::GitSnapshot => {
                use rescue_core::git_index::ObjectFormat;
                p.heading("Inspect a selected Git index");
                p.text("Select a copy of .git/index (up to 2 MiB). This is a snapshot, not live Git status or synchronization. No files are modified or stored.");
                if self.git_pending.is_some() {
                    p.text(if self.git_abandoned {
                        "Previous document read is finishing. Its result will be discarded. Retry when it finishes."
                    } else {
                        "Waiting for document selection or reading the selected copy."
                    });
                    p.button("Back to Memory (discard result)", Command::DiscardRead);
                    return p;
                }
                p.button(
                    "Select SHA-1 index (usual Git)",
                    Command::BeginGitIndex(ObjectFormat::Sha1),
                );
                p.button(
                    "Select SHA-256 index",
                    Command::BeginGitIndex(ObjectFormat::Sha256),
                );
                if !self.git_notice.is_empty() {
                    p.text(&self.git_notice);
                }
                if let Some(report) = &self.git_report {
                    p.heading(format!(
                        "{} unmerged paths · {} entries",
                        report.conflicts.len(),
                        report.entries
                    ));
                    if report.conflicts.is_empty() {
                        p.text("No unmerged entries in this snapshot. This does not verify the working tree.");
                    }
                    let pages = report.conflicts.len().div_ceil(6).max(1);
                    let page = self.git_page.min(pages - 1);
                    if !report.conflicts.is_empty() {
                        p.secondary(format!("Conflicts page {} of {}", page + 1, pages));
                        p.secondary("Base = common ancestor, Ours = current side, Theirs = incoming side. Missing stages can represent deletions.");
                    }
                    for path in report.conflicts.iter().skip(page * 6).take(6) {
                        p.text(format!("{:?}", path.path));
                        p.text(format!(
                            "Base: {} · Ours: {} · Theirs: {}",
                            if path.base { "present" } else { "missing" },
                            if path.ours { "present" } else { "missing" },
                            if path.theirs { "present" } else { "missing" }
                        ));
                    }
                    if page > 0 {
                        p.button("Previous conflicts", Command::GitPage(page - 1));
                    }
                    if page + 1 < pages {
                        p.button("Next conflicts", Command::GitPage(page + 1));
                    }
                }
                p.button("Back to Memory", Command::Screen(Screen::Memory));
            }
            Screen::Notes => {
                p.widgets.push(Widget::FocusRow(
                    if self.project_notes_filter.is_some() {
                        "Project notes".into()
                    } else {
                        "Private note library".into()
                    },
                    "Copies on this device · available across local projects".into(),
                    "Offline".into(),
                ));
                p.secondary("Select one UTF-8 text document (up to 64 KiB, 16 copies total). Copies stay on this device; the source is unchanged. No upload or Git operation.");
                if !self.notes_notice.is_empty() {
                    p.text(&self.notes_notice);
                }
                if self.import_pending {
                    p.secondary("Waiting for selected document. Cancel in the picker with Android Back; if the provider stalls, reopen the app and check copied notes.");
                    return p;
                }
                if self.project_notes_filter.is_some() {
                    p.secondary("Only private copies explicitly associated with this project. No agent or remote sharing.");
                    p.button("Show all imported notes", Command::AllNotes);
                } else {
                    p.button("Import Markdown note", Command::BeginImport);
                    p.button(
                        "Import from selected vault folder",
                        Command::Screen(Screen::VaultSourcePath),
                    );
                    p.button(
                        "Import with vault path label",
                        Command::Screen(Screen::ImportPath),
                    );
                    if self.ui.project.is_some() {
                        p.button("Show current project notes", Command::ProjectNotes);
                    }
                }
                if self.notes_error {
                    p.error("Private note storage unavailable; existing data was not reset.");
                    p.button("Retry", Command::Screen(Screen::Notes));
                } else {
                    p.input("Search copied notes", self.notes_query.clone(), false);
                    p.button("Search notes", Command::SearchNotes);
                    if !self.notes_query.is_empty() {
                        p.button("Clear search", Command::ClearNotesSearch);
                    }
                    let pages = self.notes.len().div_ceil(6).max(1);
                    let page = self.notes_page.min(pages - 1);
                    if self.notes.is_empty() {
                        p.empty(if self.notes_query.is_empty() {
                            if self.project_notes_filter.is_some() {
                                "No associated notes yet"
                            } else {
                                "No copied notes yet"
                            }
                        } else {
                            "No matching notes"
                        });
                    } else {
                        p.secondary(format!(
                            "{} {} found",
                            self.notes.len(),
                            if self.notes.len() == 1 {
                                "copy"
                            } else {
                                "copies"
                            }
                        ));
                    }
                    for n in self.notes.iter().skip(page * 6).take(6) {
                        let git_detail = n.git_source().map_or(String::new(), |source| {
                            format!(
                                " · {} · {}/{} · {:?} · commit {}",
                                git_origin_label(source.origin()),
                                source.owner(),
                                source.repo(),
                                safe_context_text(source.branch()),
                                &source.commit_id()[..12]
                            )
                        });
                        let auth_detail = n.authenticated_git_source().map_or(
                            String::new(),
                            |source| {
                                format!(
                                    " · Credentialed historical read · {}/{} · {:?} · commit {}",
                                    safe_context_text(source.owner()),
                                    safe_context_text(source.repo()),
                                    safe_context_text(source.branch()),
                                    &source.commit_id()[..12]
                                )
                            },
                        );
                        p.row(
                            safe_context_text(&n.title),
                            format!(
                                "Copy {} · {} bytes{}{}{}",
                                n.id,
                                n.byte_count,
                                n.source_path.as_ref().map_or(String::new(), |p| format!(
                                    " · {}",
                                    safe_context_text(p)
                                )),
                                git_detail,
                                auth_detail
                            ),
                            if n.authenticated_git_source().is_some() {
                                "Restricted credentialed copy"
                            } else if n.git_source().is_some() {
                                "Git snapshot"
                            } else if n.provider_verified {
                                "Provider-relative"
                            } else {
                                "Private"
                            },
                            Command::OpenNote(n.id),
                        );
                    }
                    if page > 0 {
                        p.button("Previous page", Command::NotesPage(page - 1));
                    }
                    if page + 1 < pages {
                        p.button("Next page", Command::NotesPage(page + 1));
                    }
                }
                p.button("Back to Memory", Command::Screen(Screen::Memory));
            }
            Screen::ComparePicker => {
                if let Some(n) = &self.selected_note {
                    p.info(
                        n.summary().title,
                        format!("Source A · copy {}", n.id),
                        "Private",
                    );
                }
                p.secondary("Select another private copy (B). Read-only comparison, not Git status or merge resolution.");
                if self.compare_candidates.is_empty() {
                    p.empty("No other copies");
                    p.text("Import another note before comparing.");
                }
                for n in &self.compare_candidates {
                    p.row(
                        &n.title,
                        format!("Copy {} · {} bytes", n.id, n.byte_count),
                        "Compare",
                        Command::CompareWith(n.id),
                    );
                }
                p.button("Cancel", Command::Screen(Screen::Note));
            }
            Screen::CompareResult => {
                if let Some((right, r)) = &self.compare_result {
                    p.empty(if r.exact_equal {
                        "Identical content"
                    } else {
                        "Different content"
                    });
                    if let Some(n) = &self.selected_note {
                        p.info(
                            n.summary().title,
                            format!("A · copy {} · {} lines", n.id, r.left_lines),
                            "Source",
                        );
                    }
                    p.info(
                        &right.title,
                        format!("B · copy {} · {} lines", right.id, r.right_lines),
                        "Comparison",
                    );
                    p.heading("Exact text comparison");
                    p.secondary("Matching requires identical line endings. The changed middle region is not a minimal line-by-line diff.");
                    p.info(
                        "Matching start",
                        format!("{} lines", r.common_prefix_lines),
                        "Prefix",
                    );
                    p.info(
                        "Matching end",
                        format!("{} lines", r.common_suffix_lines),
                        "Suffix",
                    );
                    p.info(
                        "Changed middle region",
                        format!(
                            "A: {} lines · B: {} lines",
                            r.left_changed_lines, r.right_changed_lines
                        ),
                        "Review",
                    );
                    p.heading("Possible conflict marker lines");
                    p.info(
                        "Marker-like syntax",
                        format!(
                            "A: {} · B: {}",
                            r.left_possible_markers, r.right_possible_markers
                        ),
                        if r.left_possible_markers + r.right_possible_markers > 0 {
                            "Review"
                        } else {
                            "None found"
                        },
                    );
                    p.secondary("These are text patterns, not verified Git conflicts. Ordinary Markdown can match. No files changed; GitSync is separate.");
                    p.button("Read comparison copy", Command::CompareReadRight);
                }
                p.button("Choose another", Command::OpenCompare);
                p.button("Back to source note", Command::Screen(Screen::Note));
            }
            Screen::Relationships => {
                use rescue_core::memory_library::TitleResolution;
                if let Some(n) = &self.selected_note {
                    p.info(
                        n.summary().title,
                        format!("Copy {} · local note links", n.id),
                        "Private",
                    );
                    p.secondary("Exact, case-sensitive headings, filenames and user-entered vault path labels of copied notes only. Aliases and fragments resolve to the note, not an anchor. No original vault or network access.");
                    if let Some(report) = &self.relationship_report {
                        let resolved = report
                            .links
                            .iter()
                            .filter(|l| matches!(l.resolution, TitleResolution::Resolved(_)))
                            .count();
                        p.heading(format!(
                            "{resolved} resolved · {} unresolved",
                            report.links.len() - resolved
                        ));
                        if report.truncated {
                            p.secondary(
                                "Showing the first 64 distinct recognized title references.",
                            );
                        }
                        let pages = report.links.len().div_ceil(6).max(1);
                        let page = self.relationship_page.min(pages - 1);
                        for l in report.links.iter().skip(page * 6).take(6) {
                            match &l.resolution {
                                TitleResolution::Resolved(id) => p.row(
                                    &l.target,
                                    format!("Copy {id}"),
                                    "Local copy",
                                    Command::FollowTitle(l.target.clone(), *id),
                                ),
                                TitleResolution::Missing => p.info(
                                    &l.target,
                                    "Import a copy with the exact heading or path label",
                                    "Missing",
                                ),
                                TitleResolution::Ambiguous(ids) => p.info(
                                    &l.target,
                                    format!("{} matching copies · choose from library", ids.len()),
                                    "Ambiguous",
                                ),
                            }
                        }
                        if report.links.is_empty() {
                            p.secondary("No supported outgoing note links.");
                        }
                        if page > 0 {
                            p.button("Previous links", Command::RelationshipPage(page - 1));
                        }
                        if page + 1 < pages {
                            p.button("Next links", Command::RelationshipPage(page + 1));
                        }
                        p.heading("Recognized backlinks");
                        p.secondary("Up to 64 supported title references checked per copied note.");
                        if self.relationship_backlinks.is_empty() {
                            p.secondary("No recognized unique backlinks.");
                        }
                        for n in &self.relationship_backlinks {
                            p.row(
                                &n.title,
                                format!("Copy {}", n.id),
                                "Local copy",
                                Command::FollowBacklink(n.id),
                            );
                        }
                    }
                }
                p.button("Back to note", Command::Screen(Screen::Note));
                p.button("Back to imported notes", Command::Screen(Screen::Notes));
            }
            Screen::Note => {
                if let Some(n) = &self.selected_note {
                    p.empty(safe_context_text(&n.summary().title));
                    p.secondary("Read-only local copy · Not synced. Raw markup remains inert.");
                    if let Some((id, notice)) = &self.private_export_notice
                        && *id == n.id
                    {
                        p.text(notice);
                    }
                    let restricted = n.authenticated_git_source().is_some();
                    if !restricted {
                        p.button(
                            "Review exact private note export",
                            Command::ReviewPrivateNoteExport,
                        );
                    }

                    if !restricted
                        && n.source_path.is_some()
                        && self.ui.project.as_ref().is_some_and(|project| {
                            n.project_ids.iter().any(|id| id == project.id())
                        })
                    {
                        p.button("Plan three-copy comparison", Command::OpenReconciliation);
                    }
                    if let Some(source) = n.authenticated_git_source() {
                        p.heading("Restricted credentialed Git copy");
                        p.text(format!(
                            "Repository: {}/{}",
                            safe_context_text(source.owner()),
                            safe_context_text(source.repo())
                        ));
                        p.text(format!(
                            "Branch: {:?} · Path: {:?}",
                            safe_context_text(source.branch()),
                            safe_context_text(source.path())
                        ));
                        p.secondary(format!("Commit: {}", source.commit_id()));
                        p.secondary(format!("Root tree: {}", source.root_tree_id()));
                        p.secondary(format!("Blob: {}", source.blob_id()));
                        p.secondary("Historical credentialed shallow-read evidence. Read/remove only; no export, project association, agent sharing, compare, sync or source update. Not proof of current remote tip or account ownership.");
                    } else if let Some(source) = n.git_source() {
                        p.heading("Reviewed Git snapshot source");
                        p.text(format!(
                            "Repository label: {}/{}",
                            source.owner(),
                            source.repo()
                        ));
                        p.text(format!("Branch: {:?}", safe_context_text(source.branch())));
                        p.text(format!("Path: {:?}", safe_context_text(source.path())));
                        p.secondary(format!("Commit: {}", source.commit_id()));
                        p.secondary(format!("Root tree: {}", source.root_tree_id()));
                        p.secondary(format!("Blob: {}", source.blob_id()));
                        p.secondary(git_origin_label(source.origin()));
                        p.secondary(match source.origin() {
                            rescue_core::git_note_review::GitNoteOrigin::PublicGitHubShallowFetch => "Public GitHub depth-one retrieval checked this snapshot at import. Historical only; not current branch tip, repository ownership, author verification or sync.",
                            rescue_core::git_note_review::GitNoteOrigin::LocalSnapshot => "Local verified Git objects with caller-supplied source labels. No public network attestation, live status, author verification or sync.",
                        });
                    } else if let Some(path) = &n.source_path {
                        if n.provider_verified() {
                            p.secondary(format!(
                                "Verified provider-relative path at import: {}",
                                safe_context_text(path)
                            ));
                            p.secondary("Historical selected-folder copy; no live source identity or Git status.");
                        } else {
                            p.secondary(format!(
                                "User-entered vault path: {}",
                                safe_context_text(path)
                            ));
                        }
                    }
                    if !restricted && let Some(project) = &self.ui.project {
                        let linked = n.project_ids.iter().any(|id| id == project.id());
                        p.secondary(if linked {
                            "Associated with current project. Private on this device."
                        } else {
                            "Not associated with current project."
                        });
                        p.button(
                            if linked {
                                "Remove project association"
                            } else {
                                "Associate with current project"
                            },
                            Command::SetProjectLink(n.id, project.id().to_owned(), linked),
                        );
                    }
                    if !restricted {
                        p.row(
                            "Compare private copies",
                            "Choose another imported note",
                            "Local",
                            Command::OpenCompare,
                        );
                        p.row(
                            "Note relationships",
                            "Open recognized local wiki links and backlinks",
                            "Local",
                            Command::OpenRelationships,
                        );
                    }
                    let is_git = n.git_source().is_some() || restricted;
                    let (text, pages) = if is_git {
                        let ranges = if restricted {
                            bounded_inert_note_ranges(&n.body).unwrap_or_default()
                        } else {
                            context_page_ranges(&n.body)
                        };
                        let count = ranges.len().max(1);
                        let text = ranges
                            .get(self.note_page.min(count - 1))
                            .map_or(String::new(), |range| {
                                safe_context_text(&n.body[range.clone()])
                            });
                        (text, count)
                    } else {
                        Self::note_page_text(&n.body, self.note_page)
                    };
                    let page = self.note_page.min(pages - 1);
                    p.secondary(format!("Copy {} · Page {} of {}", n.id, page + 1, pages));
                    if is_git {
                        p.secondary("Content remains untrusted. Invisible and directional characters and literal marker brackets are shown as ⟦U+XXXX⟧.");
                        p.widgets.push(Widget::Text(text, 6));
                    } else {
                        p.text(text);
                    }
                    if page > 0 {
                        p.button("Previous text page", Command::NotePage(page - 1));
                    }
                    if page + 1 < pages {
                        p.button("Next text page", Command::NotePage(page + 1));
                    }
                    p.button("Remove private copy", Command::ConfirmRemoveNote);
                }
                if !self.note_stack.is_empty() {
                    p.button(
                        "Back to previous relationships",
                        Command::ReturnFromLinkedNote,
                    );
                }
                p.button("Back to imported notes", Command::Screen(Screen::Notes));
            }
            Screen::RemoveNote => {
                if let Some(n) = &self.selected_note {
                    p.empty("Remove this private copy?");
                    p.text(safe_context_text(&n.summary().title));
                    p.secondary("Only this app's copy is removed. The original document and GitSync vault are not changed.");
                    p.button("Remove copy", Command::RemoveSelectedNote);
                }
                p.button("Cancel", Command::Screen(Screen::Note));
            }
            Screen::SyncReadiness => {
                p.widgets.push(Widget::FocusRow(
                    "No authenticated sync".into(),
                    "Private copies stay local unless you explicitly export them. No live vault session, account authorization or push.".into(),
                    "Not connected".into(),
                ));
                p.heading("Observed on this device");
                match &self.association_readiness {
                    AssociationReadiness::Recorded(a) => {
                        let remote = a.remote();
                        p.info(
                            "Saved vault assertion",
                            format!(
                                "Revision {} · anchor copy {} · {}/{} · {:?}",
                                a.revision(),
                                a.anchor_note_id(),
                                remote.owner(),
                                remote.repo(),
                                safe_context_text(remote.branch())
                            ),
                            "Local assertion",
                        );
                        p.secondary(format!(
                            "Historical commit {} · {}",
                            remote.commit_id(),
                            if remote.is_public_fetch() {
                                "Anonymous public shallow fetch"
                            } else {
                                "Caller-labelled local Git snapshot"
                            }
                        ));
                        p.secondary("Not a live connection or proof of vault identity. Recheck anchor and snapshot before planning.");
                    }
                    AssociationReadiness::NotRecorded => {
                        p.secondary("No project vault association assertion recorded.")
                    }
                    AssociationReadiness::NoProject => {
                        p.secondary("Open a project to review its vault association assertion.")
                    }
                    AssociationReadiness::Unknown => {
                        p.error("Association status unavailable. No connection assumed.")
                    }
                }
                if let Some(facts) = &self.sync_readiness {
                    p.info(
                        "Private note copies",
                        format!("{} stored locally", facts.private_copies),
                        "Local",
                    );
                    if let Some(linked) = facts.project_linked {
                        p.info(
                            "Current workspace",
                            format!("{linked} explicitly linked private copies"),
                            "Local",
                        );
                    } else {
                        p.secondary(
                            "No workspace is currently open; project-linked count unavailable.",
                        );
                    }
                    p.secondary(format!("{} manually imported · {} provider-relative · {} local Git snapshot · {} historical public GitHub snapshot · {} restricted credentialed Git copy",
                        facts.manual_copies, facts.provider_relative, facts.local_git, facts.public_git, facts.authenticated_git));
                    p.secondary("Source evidence describes earlier copy retrieval, not a verified live vault, current branch, device GitSync state or remote authorization.");
                } else {
                    p.error("Private library inventory unavailable. Counts cannot be verified; existing copies were not reset.");
                }
                p.button("Refresh local evidence", Command::RefreshSyncReadiness);
                p.row(
                    "Private checkout attempt history",
                    "Read historical count-only local publication and readback evidence",
                    "Local",
                    Command::OpenCheckoutHistory,
                );
                if self.ui.project.is_some() {
                    p.row(
                        "Local plan history",
                        "Read confirmed metadata-only comparison receipts",
                        "Local",
                        Command::OpenSyncPlanHistory,
                    );
                    p.row(
                        "Sync attempt journal",
                        "Review historical local or transport evidence; cancel planned attempts",
                        "Local",
                        Command::OpenAttemptJournal,
                    );
                }

                p.heading("Safe actions available now");
                p.row(
                    "Review private copies",
                    "Read existing notes and explicitly export a reviewed Markdown body",
                    "On device",
                    Command::Screen(Screen::Notes),
                );
                if self.ui.project.is_some() {
                    p.row(
                        "Open workspace notes",
                        "Explicit project links; no automatic sharing",
                        "Local",
                        Command::ProjectNotes,
                    );
                }
                p.row(
                    "Check a selected vault note",
                    "Select a folder, resolve one relative path, review and import a private copy",
                    "Manual",
                    Command::Screen(Screen::VaultSourcePath),
                );
                p.row(
                    "Inspect a public Git branch",
                    "Anonymous refs, bounded tree and reviewed selected note; not account access",
                    "Read only",
                    Command::Screen(Screen::RemoteRefs),
                );
                p.row(
                    "Inspect Git conflict snapshot",
                    "Read a selected index copy without editing it",
                    "Read only",
                    Command::Screen(Screen::GitSnapshot),
                );
                p.info("Context for simulated agents", "Task detail can prepare local reviewed context metadata; nothing is delivered to real agents.", "Simulation");

                if cfg!(feature = "authenticated-git") {
                    p.row("One-time credentialed Git refs read","Explicit target and masked read-scoped token; no saved account or write access","Opt-in",Command::OpenAuthenticatedRefs);
                }
                p.heading("Before actual vault synchronization");
                p.step("1 · Verify the intended vault", "A reviewed local assertion can be recorded from a selected typed snapshot and provider-relative project copy. Actual vault identity, physical picker and Obsidian parity remain unverified.", false, true);
                p.step("2 · Verify the intended repository", "Not authorized. Bind exact repository and branch to the vault, then verify authenticated access without storing credentials in notes.", false, false);
                p.step("3 · Review a proposed change set", "Not available yet. Establish live revision and local status, compare exact changes, resolve conflicts explicitly.", false, false);
                p.step("4 · Approve a write", "Not available yet. A future commit/push must be separately reviewed and confirmed. No automatic checkout, merge or push today.", false, false);
                p.secondary("Manual Obsidian/GitSync transfer is separate. Agent Rescue has no observation of that app's actual sync result; verify on the phone before relying on it.");
                p.button("Back to Memory", Command::Screen(Screen::Memory));
            }
            Screen::Memory => {
                let Some(project) = &self.ui.project else {
                    p.text("No project open");
                    p.button("Projects", Command::Screen(Screen::Projects));
                    return p;
                };
                p.info(
                    project.title(),
                    format!("Workspace · revision {}", project.revision()),
                    "Local",
                );
                p.toolbar("Settings", Command::Screen(Screen::Settings));
                p.widgets.push(Widget::FocusRow(
                    "Private memory".into(),
                    "On this device · No live vault session".into(),
                    "Local".into(),
                ));
                if !self.export_notice.is_empty() {
                    p.text(&self.export_notice);
                }
                p.row(
                    "Sync readiness",
                    "Review local evidence, manual actions and remaining connection gates",
                    "Not connected",
                    Command::Screen(Screen::SyncReadiness),
                );
                p.row(
                    "Imported notes",
                    "Read private copies of selected documents",
                    "Open",
                    Command::Screen(Screen::Notes),
                );
                p.row(
                    "Project notes",
                    "Read notes explicitly linked to this workspace",
                    "Open",
                    Command::ProjectNotes,
                );
                p.row(
                    "Public Git remote",
                    "Read live public GitHub branch references",
                    "Check",
                    Command::Screen(Screen::RemoteRefs),
                );
                p.row(
                    "Git conflict snapshot",
                    "Inspect a selected index without changing it",
                    "Open",
                    Command::Screen(Screen::GitSnapshot),
                );
                p.heading("Local activity");
                p.input(
                    "Search task titles or activity",
                    self.history_query.clone(),
                    false,
                );
                p.button("Search history", Command::SearchHistory);
                if !self.history_query.is_empty() {
                    p.button("Clear search", Command::ClearHistorySearch);
                }
                let query = self.history_query.to_lowercase();
                let task_lookup: std::collections::BTreeMap<_, _> =
                    project.tasks().iter().map(|t| (t.id(), t)).collect();
                let matches = project
                    .workflow()
                    .events()
                    .iter()
                    .rev()
                    .filter_map(|event| {
                        let task = *task_lookup.get(event.task_id.as_str())?;
                        let label = activity_label(&event.kind);
                        (query.is_empty()
                            || task.title().to_lowercase().contains(&query)
                            || label.to_lowercase().contains(&query))
                        .then_some((event, task, label))
                    })
                    .collect::<Vec<_>>();
                let pages = matches.len().div_ceil(6).max(1);
                let page = self.history_page.min(pages - 1);
                if !matches.is_empty() {
                    p.secondary(if pages > 1 {
                        format!(
                            "{} retained matches · Page {} of {}",
                            matches.len(),
                            page + 1,
                            pages
                        )
                    } else {
                        format!("{} retained matches", matches.len())
                    });
                }
                if matches.is_empty() {
                    p.empty(if query.is_empty() {
                        "No local activity yet"
                    } else {
                        "No matching activity"
                    });
                }
                for (event, task, label) in matches.iter().skip(page * 6).take(6) {
                    p.event(task.title(), label, format!("#{:03}", event.sequence));
                }
                if page > 0 {
                    p.button("Previous page", Command::HistoryPage(page - 1));
                }
                if page + 1 < pages {
                    p.button("Next page", Command::HistoryPage(page + 1));
                }
                p.heading("Transfer to Obsidian");
                p.secondary(
                    "Save a reviewed, identity-redacted note to your vault. GitSync is separate.",
                );
                p.button("Review Markdown export", Command::ReviewExport);
                for (label, route) in [
                    ("Overview", Route::Dashboard),
                    ("Tasks", Route::Tasks),
                    ("Agents", Route::Agents),
                ] {
                    p.nav(label, Command::Action(Action::Navigate(route)), false);
                }
                p.nav("Memory", Command::Screen(Screen::Memory), true);
                p.nav("Projects", Command::Screen(Screen::Projects), false);
            }
            Screen::ReconcileLabel | Screen::ReconcileSelect | Screen::ReconcileResult => {
                p.heading("Read-only local reconciliation");
                p.secondary("Three manually selected saved copies only. Base, local, remote and vault labels are your observations, not verified Git ancestry, actual vault identity or live remote state. No absence inferred, merge, overwrite or synchronization.");
                if let Some(r) = &self.reconciliation {
                    p.text(format!("Project: {}", r.project_id));
                    p.text(format!(
                        "Exact relative label: {}",
                        safe_context_text(&r.path)
                    ));
                    if self.screen == Screen::ReconcileLabel {
                        p.input("Caller-chosen vault label", self.draft.clone(), false);
                        p.secondary(
                            "Choose a label using 1–64 letters, digits, hyphens or underscores.",
                        );
                        p.button(
                            "Continue to three-copy selection",
                            Command::ChooseReconciliationLabel,
                        );
                    } else {
                        p.text(format!("Caller-chosen vault label: {}", r.vault_label));
                        let roles = ["Base", "Local", "Remote-labelled"];
                        for (i, id) in r.selected.iter().enumerate() {
                            p.text(format!("{}: copy {}", roles[i], id));
                        }
                        if self.screen == Screen::ReconcileSelect {
                            if r.candidates.len() < 3 {
                                p.text("At least three distinct copies associated with this project and exact path label are required.");
                            } else if r.selected.len() < 3 {
                                p.heading(format!("Choose {} copy", roles[r.selected.len()]));
                                let pages = r.candidates.len().div_ceil(6).max(1);
                                p.secondary(format!("Copies page {} of {pages}", r.page + 1));
                                for n in r.candidates.iter().skip(r.page * 6).take(6) {
                                    if !r.selected.contains(&n.id) {
                                        p.button(
                                            format!(
                                                "Copy {} · {} · {} bytes",
                                                n.id,
                                                safe_context_text(&n.title),
                                                n.byte_count
                                            ),
                                            Command::SelectReconciliationCopy(n.id),
                                        );
                                    }
                                }
                                if r.page > 0 {
                                    p.button(
                                        "Previous copies",
                                        Command::ReconciliationPage(r.page - 1),
                                    );
                                }
                                if r.page + 1 < pages {
                                    p.button(
                                        "Next copies",
                                        Command::ReconciliationPage(r.page + 1),
                                    );
                                }
                            } else {
                                p.button(
                                    "Review read-only classification",
                                    Command::ReviewReconciliation,
                                );
                            }
                            if !r.selected.is_empty() {
                                p.button("Clear selections", Command::ResetReconciliationCopies);
                            }
                        } else if let Some(review) = &r.review {
                            use rescue_core::note_reconciliation::ReconciliationKind;
                            p.heading("Point-in-time classification");
                            let label = match review.kind() {
                                ReconciliationKind::Unchanged => {
                                    "All three exact bodies agree".to_owned()
                                }
                                ReconciliationKind::LocalOnly(change) => {
                                    format!("Only local differs from base: {change:?}")
                                }
                                ReconciliationKind::RemoteOnly(change) => {
                                    format!("Only remote-labelled differs from base: {change:?}")
                                }
                                ReconciliationKind::Converged(change) => {
                                    format!("Both copies agree on the same change: {change:?}")
                                }
                                ReconciliationKind::Conflict { local, remote } => format!(
                                    "Conflict: local {local:?}, remote-labelled {remote:?}; no content chosen"
                                ),
                            };
                            p.text(label);
                            p.secondary(if r.verified_again {"Selected copy state was rechecked; later changes remain possible."}else{"Classification is from reviewed local copies; recheck if relying on it later."});
                            p.button("Recheck selected copies", Command::RecheckReconciliation);
                        }
                    }
                }
                p.button(
                    "Return to note (discard plan)",
                    Command::Screen(Screen::Note),
                );
            }
            Screen::PrivateNoteExport => {
                p.heading("Export original note body only");
                p.secondary("This private note may contain credentials or personal information. The selected destination could be shared or synced by another app. No source paths, provenance fields, project links or other metadata are added. Text inside the note is exported exactly as written.");
                if let Some(r) = &self.private_note_export {
                    p.text(format!(
                        "Private copy {} · {} bytes",
                        r.review.note_id(),
                        r.review.byte_count()
                    ));
                    p.secondary(format!(
                        "Suggested filename: {}",
                        r.review.suggested_filename()
                    ));
                    p.heading(format!("Review page {} of {}", r.page + 1, r.ranges.len()));
                    p.secondary(format!(
                        "{} of {} pages viewed",
                        r.viewed.iter().filter(|v| **v).count(),
                        r.ranges.len()
                    ));
                    p.secondary("Invisible and directional characters and literal marker brackets are shown as ⟦U+XXXX⟧. The exported Markdown retains the original bytes; it is never executed here.");
                    p.widgets.push(Widget::Text(
                        safe_context_text(&r.review.body()[r.ranges[r.page].clone()]),
                        6,
                    ));
                    if self.export_stage == 0 {
                        if r.page > 0 {
                            p.button(
                                "Previous export page",
                                Command::PrivateNoteExportPage(r.page - 1),
                            );
                        }
                        if r.page + 1 < r.ranges.len() {
                            p.button(
                                "Next export page",
                                Command::PrivateNoteExportPage(r.page + 1),
                            );
                        }
                        if r.viewed.iter().all(|v| *v) {
                            p.button(
                                "Approve reviewed body and choose a new document",
                                Command::BeginExport,
                            );
                        } else {
                            p.secondary("View every page before choosing a document.");
                        }
                        p.button("Cancel and return to note", Command::Screen(Screen::Note));
                    } else {
                        p.secondary("Waiting for Android document selection. Cancel using Android Back in the picker.");
                    }
                } else if self.export_stage == 2 {
                    p.text("Writing the revalidated reviewed Markdown body. Completion is not yet confirmed.");
                } else {
                    p.text("Waiting for export confirmation.");
                }
            }
            Screen::ExportReview => {
                p.empty("Share only what you review");
                p.step(
                    "Review metadata",
                    "Task states and recent activity only",
                    self.export_stage > 0,
                    self.export_stage == 0,
                );
                p.step(
                    "Choose location",
                    "Android file picker",
                    self.export_stage == 2,
                    self.export_stage == 1,
                );
                p.step(
                    "Saved to file",
                    "GitSync is separate",
                    false,
                    self.export_stage == 2,
                );
                p.secondary("Your GitSync vault may be public. Names, raw identifiers, recovery text, imported notes and logs are excluded. Review the full note before saving.");
                if let Some(preview) = &self.export_preview {
                    p.heading("Exact Markdown preview");
                    p.text(preview.markdown());
                    if self.export_stage == 0 {
                        p.button("Choose location and save", Command::BeginExport);
                        p.button("Cancel", Command::Screen(Screen::Memory));
                    } else {
                        p.secondary("Waiting for the Android document provider…");
                    }
                }
            }
            Screen::Projects => {
                p.secondary("Private, on this device");
                p.toolbar("Settings", Command::Screen(Screen::Settings));
                match &self.catalog {
                    Some(catalog) => {
                        let pages = catalog.projects.len().div_ceil(10).max(1);
                        let page = self.catalog_page.min(pages - 1);
                        if catalog.projects.is_empty() {
                            p.empty("Your first workspace");
                            p.text(
                                "Create a project to keep tasks and recovery checkpoints together.",
                            );
                        } else {
                            p.heading(format!("Workspaces / {}", catalog.projects.len()));
                            for project in catalog.projects.iter().skip(page * 10).take(10) {
                                p.row(
                                    &project.title,
                                    format!(
                                        "{} tasks · {} agents · revision {}",
                                        project.task_count, project.agent_count, project.revision
                                    ),
                                    match project.source {
                                        rescue_core::database::ProjectSource::Legacy => "Legacy",
                                        _ => "Local",
                                    },
                                    Command::OpenProject(project.id.clone()),
                                );
                            }
                        }
                        if catalog.projects.len() + catalog.unreadable.len()
                            < rescue_core::database::MAX_CATALOG_PROJECTS
                        {
                            p.button("Create project", Command::Screen(Screen::NewProject));
                            p.button(
                                "Run local rehearsal",
                                Command::Collaboration(CollaborationCommand::RunRehearsal),
                            );
                            p.secondary("Creates a new disposable workspace and runs a scripted five-agent recovery demonstration. No existing project changes; no live AI.");
                        } else {
                            p.text("Project capacity reached.");
                        }
                        if pages > 1 {
                            p.secondary(format!("Page {} of {}", page + 1, pages));
                            if page > 0 {
                                p.button("Previous page", Command::CatalogPage(page - 1));
                            }
                            if page + 1 < pages {
                                p.button("Next page", Command::CatalogPage(page + 1));
                            }
                        }
                        if !catalog.unreadable.is_empty() {
                            p.text(format!(
                                "Unreadable project records: {}",
                                catalog.unreadable.join(", ")
                            ));
                        }
                    }
                    None => p.text(format!(
                        "Project catalog unavailable: {}",
                        self.catalog_error.as_deref().unwrap_or("unknown")
                    )),
                }
                p.button("Refresh catalog", Command::RefreshCatalog);
                p.nav("Projects", Command::Screen(Screen::Projects), true);
                p.nav("Settings", Command::Screen(Screen::Settings), false);
            }
            Screen::Recovery => {
                if let Some(project) = &self.ui.project {
                    let count = project
                        .tasks()
                        .iter()
                        .filter(|t| t.state() == TaskState::Interrupted)
                        .count();
                    let page = self.recovery_page.min(self.recovery_pages() - 1);
                    p.info(
                        project.title(),
                        format!("Workspace · revision {}", project.revision()),
                        "Local",
                    );
                    p.empty(if count == 0 {
                        "You're caught up".to_owned()
                    } else {
                        format!(
                            "{count} interrupted task{}",
                            if count == 1 { "" } else { "s" }
                        )
                    });
                    p.secondary(
                        "Review saved context. Only local simulations can be resumed here.",
                    );
                    for t in project
                        .tasks()
                        .iter()
                        .filter(|t| t.state() == TaskState::Interrupted)
                        .skip(page * 6)
                        .take(6)
                    {
                        p.row(
                            t.title(),
                            task_detail(project, t),
                            "Interrupted",
                            Command::OpenRecoveryTask(t.id().to_owned()),
                        );
                    }
                    if self.recovery_pages() > 1 {
                        p.secondary(format!("Page {} of {}", page + 1, self.recovery_pages()));
                    }
                    if page > 0 {
                        p.button("Previous page", Command::RecoveryPage(page - 1));
                    }
                    if page + 1 < self.recovery_pages() {
                        p.button("Next page", Command::RecoveryPage(page + 1));
                    }
                } else {
                    p.error("Workspace unavailable");
                }
                p.button(
                    "Return to overview",
                    Command::Action(Action::Navigate(Route::Dashboard)),
                );
            }
            Screen::CheckpointHistory => {
                let Some(task) = self.ui.current_task() else {
                    p.error("Task unavailable");
                    return p;
                };
                p.secondary(task.title());
                p.text("Read-only saved recovery context. Historical checkpoints never roll back a project.");
                let pages = self.checkpoint_revisions.len().div_ceil(6).max(1);
                let page = self.editor_page.min(pages - 1);
                if self.checkpoint_revisions.is_empty() {
                    p.empty("No saved checkpoints");
                }
                for rev in self.checkpoint_revisions.iter().skip(page * 6).take(6) {
                    p.row(
                        format!("Revision {rev}"),
                        "Private checkpoint",
                        if self
                            .checkpoint_review
                            .as_ref()
                            .is_some_and(|r| r.project_revision() == *rev)
                        {
                            "Opened"
                        } else {
                            "Review"
                        },
                        Command::OpenCheckpoint(*rev),
                    );
                }
                if pages > 1 {
                    p.secondary(format!("Page {} of {}", page + 1, pages));
                }
                if page > 0 {
                    p.button("Previous page", Command::DependencyPage(page - 1));
                }
                if page + 1 < pages {
                    p.button("Next page", Command::DependencyPage(page + 1));
                }
                if let Some(r) = &self.checkpoint_review {
                    p.heading("Saved context");
                    p.info(
                        "Source revision",
                        r.project_revision().to_string(),
                        if self.project().is_ok_and(|p| r.validate_against(p).is_ok()) {
                            "Current"
                        } else {
                            "Historical"
                        },
                    );
                    p.text(r.context().summary.clone());
                    p.secondary(format!("Next: {}", r.context().next_action));
                }
                p.button("Return to task", Command::Screen(Screen::Main));
            }
            Screen::CheckpointSummary | Screen::CheckpointNext => {
                let Some(task) = self.ui.current_task() else {
                    p.error("Task unavailable");
                    return p;
                };
                p.secondary(task.title());
                p.step(
                    "Describe current work",
                    "Private recovery context",
                    self.screen == Screen::CheckpointNext,
                    self.screen == Screen::CheckpointSummary,
                );
                p.step(
                    "Record next action",
                    "A specific next step",
                    false,
                    self.screen == Screen::CheckpointNext,
                );
                p.text("Stored privately on this device. Do not include passwords, API keys or private reasoning.");
                if self.screen == Screen::CheckpointSummary {
                    p.widgets.push(Widget::ContextInput(
                        "What was completed or blocked?".into(),
                        self.draft.clone(),
                    ));
                    p.button("Continue", Command::CheckpointContinue);
                } else {
                    p.widgets.push(Widget::ContextInput(
                        "What should the next agent do?".into(),
                        self.draft.clone(),
                    ));
                    p.button("Save immutable checkpoint", Command::CheckpointSave);
                }
                p.button("Cancel", Command::Screen(Screen::Main));
            }
            Screen::Dependencies | Screen::Assignment | Screen::Handoff => {
                let Some(project) = self.ui.project.as_ref() else {
                    p.error("Workspace unavailable");
                    return p;
                };
                let Some(task) = self.ui.current_task() else {
                    p.error("Task unavailable");
                    return p;
                };
                p.secondary(task.title());
                if self.screen == Screen::Dependencies {
                    p.empty(format!("{} selected", self.dependency_draft.len()));
                    p.text("Select tasks that must finish before this task can start.");
                    let candidates = project
                        .tasks()
                        .iter()
                        .filter(|t| t.id() != task.id())
                        .collect::<Vec<_>>();
                    let pages = candidates.len().div_ceil(6).max(1);
                    let page = self.editor_page.min(pages - 1);
                    if candidates.is_empty() {
                        p.secondary("Create another task first to add a prerequisite.");
                    }
                    for t in candidates.iter().skip(page * 6).take(6) {
                        p.widgets.push(Widget::Check(
                            format!("{} · {:?} · {}", t.title(), t.state(), t.id()),
                            Command::ToggleDependency(t.id().to_owned()),
                            self.dependency_draft.contains(&t.id().to_owned()),
                        ));
                    }
                    if pages > 1 {
                        p.secondary(format!("Page {} of {}", page + 1, pages));
                    }
                    if page > 0 {
                        p.button("Previous page", Command::DependencyPage(page - 1));
                    }
                    if page + 1 < pages {
                        p.button("Next page", Command::DependencyPage(page + 1));
                    }
                    p.button("Save prerequisites", Command::SaveDependencies);
                } else if self
                    .ui
                    .current_task()
                    .is_some_and(|task| provider_owned_task(project, task))
                {
                    p.text("Historical provider ownership is retained. No verified stopped execution or authorized relay; local assignment or handoff is unavailable.");
                } else {
                    p.text(
                        if self.screen==Screen::Handoff {"Choose an available simulator. The task stays interrupted. A checkpoint that matches this exact revision will be included; otherwise a basic local simulation context is recorded."}else{"Select an available local simulator. Assignment does not start execution."},
                    );
                    let agents = available_agents(project).collect::<Vec<_>>();
                    let pages = agents.len().div_ceil(6).max(1);
                    let page = self.editor_page.min(pages - 1);
                    if agents.is_empty() {
                        p.secondary("No idle simulated agent available.");
                    }
                    for a in agents.iter().skip(page * 6).take(6) {
                        p.row(
                            a.name(),
                            format!("{:?} · {}", a.role(), a.id()),
                            if a.status() == AgentStatus::Completed {
                                "Completed · available"
                            } else {
                                "Idle simulator"
                            },
                            if self.screen == Screen::Handoff {
                                Command::HandoffSelected(a.id().to_owned())
                            } else {
                                Command::AssignSelected(a.id().to_owned())
                            },
                        );
                    }
                    if pages > 1 {
                        p.secondary(format!("Page {} of {}", page + 1, pages));
                    }
                    if page > 0 {
                        p.button("Previous page", Command::AssignmentPage(page - 1));
                    }
                    if page + 1 < pages {
                        p.button("Next page", Command::AssignmentPage(page + 1));
                    }
                }
                p.button("Cancel", Command::Screen(Screen::Main));
            }
            Screen::ProviderReadiness => {
                p.heading("Provider readiness · Not connected");
                p.info(
                    "1 · Device profiles",
                    "Descriptive local metadata only; no connection",
                    "Disconnected",
                );
                p.info(
                    "2 · Workspace agents",
                    "Named project records; only local simulators can run",
                    "Local records",
                );
                p.info("3 · Server execution capability","Host mock relay tested (not this device or live server). The text adapter and receipt foundation have host evidence only; no Android connection or live authentication is configured.","Unavailable");
                p.info("Provider usage","Unavailable in this app. Missing evidence is not zero tokens, a quota, pricing or an account estimate.","Not observed");
                p.secondary("A separately authorized server relay and verified execution capability are required before any provider agent can run. No API key entry, request, account connection, model selection, automatic fallback, account switching or limit bypass.");
                p.row(
                    "Backend relay readiness",
                    "Inspect local scope and setup requirements without connecting",
                    "Offline preview",
                    Command::OpenBackendRelayReadiness,
                );
                if !self.provider_notice.is_empty() {
                    p.text(&self.provider_notice);
                }
                p.heading("Device provider profiles · metadata only");
                p.secondary("Profiles are separate from workspace agent records. No profile is linked to an agent or authorized to connect.");
                match &self.profile_snapshot{
                    Some(snapshot)=>{
                        p.heading(format!("{} of {} disconnected profiles",snapshot.profiles().len(),rescue_core::provider_catalog::MAX_PROVIDER_PROFILES));
                        let pages=snapshot.profiles().len().div_ceil(4).max(1);
                        p.heading(format!("Profiles page {} of {pages}",self.profile_page+1));
                        if snapshot.profiles().is_empty(){p.text("No local provider profiles registered.");}
                        for profile in snapshot.profiles().iter().skip(self.profile_page*4).take(4){
                            p.info(safe_context_text(profile.label()),profile.provider().display_name(),"Disconnected");
                            p.button(format!("Review removal of {}",safe_context_text(profile.label())),Command::ReviewProviderProfileRemoval(profile.id().to_owned()));
                        }
                        if self.profile_page>0{p.button("Previous profiles",Command::ProviderProfilePage(self.profile_page-1));}
                        if self.profile_page+1<pages{p.button("Next profiles",Command::ProviderProfilePage(self.profile_page+1));}
                        if snapshot.profiles().len()<rescue_core::provider_catalog::MAX_PROVIDER_PROFILES{p.button("Add disconnected provider profile",Command::OpenProviderProfileKind);}
                    }
                    None=>p.error("Local profile metadata unavailable or invalid. Counts cannot be verified; nothing was reset."),
                }
                p.button("Refresh local profiles", Command::RefreshProviderProfiles);
                p.heading("Workspace provider agents · separate records");
                if let Some(project) = &self.ui.project {
                    p.text(format!(
                        "Current workspace: {}",
                        safe_context_text(project.title())
                    ));
                    let count = project
                        .agents()
                        .agents()
                        .iter()
                        .filter(|a| matches!(a.kind(), AgentKind::Provider { .. }))
                        .count();
                    p.heading(format!("{count} provider agent records"));
                    let historical = project
                        .agents()
                        .agents()
                        .iter()
                        .filter(|a| a.historical_provider_status().is_some())
                        .count();
                    let other=project.agents().agents().iter().filter(|a|matches!(a.kind(),AgentKind::Provider{name} if !ProviderChoice::ALL.iter().any(|p|p.label()==name))).count();
                    p.secondary(format!("{historical} with historical provider evidence · no verified live authority"));
                    if other > 0 {
                        p.secondary(format!("{other} additional legacy provider labels (not mapped to supported choices)."));
                    }
                    for provider in ProviderChoice::ALL {
                        let count=project.agents().agents().iter().filter(|a|matches!(a.kind(),AgentKind::Provider{name} if name==provider.label())).count();
                        p.row(
                            format!("Register {} agent", provider.label()),
                            format!("{count} locally registered · no verified execution authority"),
                            "Disconnected",
                            Command::ChooseProvider(provider),
                        );
                    }
                } else {
                    p.text("Open a workspace to register a disconnected provider agent.");
                    for provider in ProviderChoice::ALL {
                        p.info(provider.label(), "No verified connection", "Unavailable");
                    }
                }
                p.button("Back", Command::LeaveProviderReadiness);
            }
            Screen::BackendRelayReadiness => {
                p.heading("Backend relay · Not connected");
                p.secondary("Read-only status. Opening readiness does not contact a backend, grant a session, or send task context. No provider execution is available.");
                #[cfg(feature = "relay-pairing-client")]
                p.secondary("This opt-in build can review independently supplied private enrollment metadata and a one-time code.");
                #[cfg(not(feature = "relay-pairing-client"))]
                p.secondary("Native pairing is disabled in this build; no backend enrollment or code entry is available.");
                p.info("Software milestone","Host mock relay tested (not this device or live server). This is development evidence, not a result of opening this screen.","Host tests only");
                p.heading("Private catalog pairing prerequisites");
                p.info("1 · Choose an approved backend","Use a user-controlled, separately authorized private operator service with a verified TLS endpoint. No public service is provisioned here.","Not configured");
                p.info("Private network reachability","Phone loopback cannot reach a separate host. A reviewed RFC1918 address may be reachable only on the same trusted private network with the operator authorizing the exact phone peer. Reachability is not guaranteed.","Not verified");
                p.info("2 · Establish scoped authentication","A separately supplied endpoint fingerprint and one-time pairing code are required for a scoped, expiring relay session. Provider keys are never entered here.","Unavailable");
                p.info("3 · Verify capabilities","Catalog only. Pairing does not establish any provider or paid execution authority.","No session");
                p.info("4 · Confirm each paid execution","Explicit task, data, recipient, token budget and cost consent; no automatic context transfer or fallback.","Unavailable");
                p.info("5 · Review returned evidence","Provider-reported usage and sealed receipts require actual authorized execution. Missing evidence is not zero.","Not observed");
                p.info("6 · Independently verify live and device behavior","Private operator-side and physical Android QA remain required, including exact peer reachability, disconnect and expiry checks. No live provider is available.","Not verified");
                if let Some(r) = &self.relay_preview
                    && self.relay_preview_current(r)
                {
                    p.heading("Local scope snapshot");
                    if let Some(project) = &r.project {
                        p.text(format!(
                            "Workspace: {} · revision {}",
                            project.title, project.revision
                        ));
                        p.secondary(format!("{} provider agent records · {} historical observations · {} local simulators",project.providers.iter().sum::<usize>()+project.legacy,project.historical,project.simulators));
                        if project.legacy > 0 {
                            p.secondary(format!(
                                "{} legacy provider records are not mapped to known choices.",
                                project.legacy
                            ));
                        }
                    } else {
                        p.text("No workspace open. Project scope is unavailable.");
                    }
                    if let Some(counts) = r.profile_counts {
                        p.secondary(format!(
                            "{} disconnected device profiles · no profile-to-agent linkage",
                            counts.iter().sum::<usize>()
                        ));
                    } else {
                        p.error("Local profile metadata unavailable; profile counts cannot be verified.");
                    }
                    for (i, provider) in ProviderChoice::ALL.iter().enumerate() {
                        let profiles = r.profile_counts.map_or_else(
                            || "unknown profiles".into(),
                            |counts| format!("{} local profiles", counts[i]),
                        );
                        let agents = r.project.as_ref().map_or_else(
                            || "workspace unavailable".into(),
                            |project| format!("{} agent records", project.providers[i]),
                        );
                        p.info(
                            provider.label(),
                            format!("{profiles} · {agents}"),
                            "No relay authority",
                        );
                    }
                } else {
                    p.error("Local scope preview changed or unavailable; reopen readiness.");
                }
                p.heading("Separate relay scopes · not granted here");
                p.info("Catalog","Read-only capability discovery only. Local provider labels are not a server capability response.","Unavailable");
                p.info("Paid execution","Requires independently verified relay permission and explicit reviewed request. No execution or spending is authorized.","Unavailable");
                p.info("Usage receipts","Read-only historical provider-reported counters only after verified execution. No price, quota, balance or estimate is available.","Unavailable");
                p.button("Review backend pairing", Command::OpenRelayPairingReview);
                p.button(
                    "Review backend connection",
                    Command::OpenRelayConnectionReview,
                );
                p.heading("Rehearse a synthetic protocol scope locally");
                p.secondary("Choose a fixed non-sensitive example. This only constructs and validates protocol bytes on-device; no server, mock server, provider, account or task is contacted.");
                if self
                    .relay_preview
                    .as_ref()
                    .is_some_and(|r| self.relay_preview_current(r))
                {
                    p.button(
                        "Preview synthetic catalog scope",
                        Command::OpenRelayScopeRehearsal(RelaySample::Catalog),
                    );
                    p.button(
                        "Preview synthetic text scope",
                        Command::OpenRelayScopeRehearsal(RelaySample::TextPreview),
                    );
                }
                p.secondary("No local task content, memory or agent context is transferred by inspecting this screen.");
                p.button(
                    "Refresh local preview",
                    Command::RefreshBackendRelayReadiness,
                );
                p.button(
                    "Back to Provider readiness",
                    Command::CloseBackendRelayReadiness,
                );
            }
            Screen::RelayPairingReview => {
                p.heading("Pairing review · Not connected");
                p.secondary("Separate enrollment from provider execution. Pairing only requests a short-lived catalog session from the reviewed private operator, never a public provider.");
                if let Some(review) = &self.relay_pairing_review
                    && self
                        .relay_preview
                        .as_ref()
                        .is_some_and(|r| self.relay_preview_current(r))
                    && self.build_relay_preview().is_ok()
                {
                    if let Some(project) =
                        self.relay_preview.as_ref().and_then(|r| r.project.as_ref())
                    {
                        p.text(format!(
                            "Workspace: {} · revision {}",
                            project.title, project.revision
                        ));
                    } else {
                        p.text(
                            "No workspace selected. A project-scoped enrollment is unavailable.",
                        );
                    }
                    #[cfg(feature = "relay-pairing-client")]
                    let typed = review.review.as_ref().filter(|r| {
                        !r.remaining().is_zero()
                            && self
                                .ui
                                .project
                                .as_ref()
                                .is_some_and(|p| p.id() == r.project_id())
                    });
                    #[cfg(feature = "relay-pairing-client")]
                    if let Some(r) = typed {
                        let endpoint = r.endpoint();
                        p.heading("Step 4 of 4 · Review pairing request");
                        p.text(format!("Socket address: {}", endpoint.address()));
                        describe_relay_endpoint_reachability(&mut p, endpoint.address());
                        p.text(format!(
                            "Expected TLS server name: {}",
                            safe_context_text(endpoint.server_name())
                        ));
                        p.text(format!(
                            "CA fingerprint (BLAKE3 DER): {}",
                            endpoint.ca_digest()
                        ));
                        p.text(format!(
                            "Operator endpoint fingerprint: {}",
                            endpoint.digest()
                        ));
                        p.text(format!("Project ID: {}", safe_context_text(r.project_id())));
                        p.text(format!("Request ID: {}", r.request_id()));
                        p.text(format!("Pairing review digest: {}", r.digest()));
                        p.secondary(format!(
                            "Review expires in at most {} seconds.",
                            r.remaining().as_secs().saturating_add(1)
                        ));
                        p.secondary("One pairing request sends the opaque code and exact reviewed identifiers to this TLS endpoint. No automatic catalog read, paid request, or retry.");
                        p.button(
                            "Authorize one pairing request",
                            Command::ConfirmRelayPairing(r.digest().to_owned()),
                        );
                    } else {
                        p.info("Trusted operator enrollment", "No trusted enrollment metadata is available or current. Obtain the exact private operator invitation, independently verified endpoint fingerprint, and one-time code. Loopback is local to the phone; a separate host needs an authorized private peer.", "Unavailable");
                        if self.pairing_scope_current() {
                            if let Some(project) = &self.ui.project {
                                p.text(format!(
                                    "Current project ID: {}",
                                    safe_context_text(project.id())
                                ));
                                p.secondary("Give this exact ID privately to your trusted operator before they prepare the invitation. Do not send a pairing code or provider credential.");
                            }
                            p.button(
                                "Choose public enrollment metadata",
                                Command::BeginPairingMetadataSelection,
                            );
                        }
                    }
                    #[cfg(not(feature = "relay-pairing-client"))]
                    {
                        let _ = review;
                        p.info("Trusted operator enrollment", "No trusted enrollment metadata is available or current. Pairing is not enabled in this build.", "Unavailable");
                    }
                    #[cfg(feature = "relay-pairing-client")]
                    p.info("One-time pairing code", "Code entry is separate and masked, only after independent fingerprint verification. Never enter a provider key here.", "Not displayed");
                    #[cfg(not(feature = "relay-pairing-client"))]
                    p.info("One-time pairing code", "Dedicated masked pairing entry is disabled in this build. Never enter a provider key.", "Unavailable");
                    p.info("Catalog discovery only", "No task or note content, paid run, account connection, usage, or provider authority is granted.", "Not granted");
                    p.secondary("No network request or session. Discarding or backgrounding clears this review; a fresh operator enrollment is required.");
                } else {
                    p.error("Pairing review changed or unavailable; reopen readiness.");
                }
                p.button("Discard pairing review", Command::CloseRelayPairingReview);
            }
            #[cfg(feature = "relay-pairing-client")]
            Screen::RelayPairingMetadataSelection => {
                p.heading("Step 1 of 4 · Select public metadata");
                if self.pairing_scope_current()
                    && matches!(self.pairing_provision.as_ref(),Some(PairingProvisionState::Metadata{deadline,..}) if std::time::Instant::now() < *deadline)
                {
                    p.text("Choose the private operator's nonsecret enrollment JSON file. Do not choose a code or token file.");
                    p.secondary("Only literal 127.0.0.1 or RFC1918 private IPv4 (not .0/.255), with a matching numeric TLS identity, is accepted. Public, DNS and IPv6 endpoints are not supported by native pairing.");
                    p.secondary("Only bounded metadata is read. No URI, filename, or content is persisted. No network request is sent.");
                } else {
                    p.error(
                        "Enrollment picker expired or workspace changed. Cancel and begin fresh.",
                    );
                }
                p.button("Cancel enrollment", Command::CancelPairingProvisioning);
            }
            #[cfg(feature = "relay-pairing-client")]
            Screen::RelayPairingFingerprint => {
                p.heading("Step 2 of 4 · Verify operator fingerprint");
                p.text("Obtain the 64-character endpoint fingerprint directly from your trusted operator using a separate channel, not from the imported file or CA fingerprint.");
                p.secondary("Match the current workspace to the operator's intended project. No metadata contents are displayed or sent until independently verified.");
                if self.pairing_scope_current()
                    && let Some(PairingProvisionState::Fingerprint {
                        request, deadline, ..
                    }) = &self.pairing_provision
                    && std::time::Instant::now() < *deadline
                {
                    if let Some(project) = &self.ui.project {
                        p.text(format!(
                            "Current project ID: {}",
                            safe_context_text(project.id())
                        ));
                    }
                    p.widgets.push(Widget::PairingFingerprintField {
                        request_id: *request,
                    });
                } else {
                    p.error("Enrollment review expired or scope changed. Cancel and begin fresh.");
                }
                p.button("Cancel enrollment", Command::CancelPairingProvisioning);
            }
            #[cfg(feature = "relay-pairing-client")]
            Screen::RelayPairingCode => {
                p.heading("Step 3 of 4 · Enter one-time code");
                p.secondary("The independent endpoint fingerprint and current project matched. Enter the separately issued 32-character one-time code in the masked field. Review comes next; no network request is sent.");
                if self.pairing_scope_current()
                    && let Some(PairingProvisionState::Code { request, staging }) =
                        &self.pairing_provision
                    && !staging.remaining().is_zero()
                {
                    // Do not show imported endpoint strings before the code
                    // echo guard has validated every metadata field against it.
                    p.widgets.push(Widget::PairingCodeField {
                        request_id: *request,
                    });
                } else {
                    p.error("Enrollment review expired or scope changed. Cancel and begin fresh.");
                }
                p.button("Cancel enrollment", Command::CancelPairingProvisioning);
            }
            #[cfg(feature = "relay-pairing-client")]
            Screen::RelayPairingObservation => {
                p.heading("Pairing observation · catalog only");
                p.secondary("No provider account, model availability, paid execution or usage is verified. Discarding removes local authority; it does not revoke a server session.");
                if self.pairing_scope_current()
                    && let Some(state) = &self.relay_pairing_observation
                {
                    if let Some(lease) = &state.lease {
                        if !lease.remaining().is_zero() {
                            p.info("Short-lived paired catalog lease", format!("Local one-use lease expires in at most {} seconds. No catalog request has been sent.", lease.remaining().as_secs().saturating_add(1)), "Catalog only");
                            p.button("Review one catalog read", Command::ReviewPairedCatalog);
                        } else {
                            p.error("Paired lease expired; discard and begin fresh pairing.");
                        }
                    } else if state.failed || std::time::Instant::now() >= state.deadline {
                        p.error("Pairing unavailable, expired or outcome unknown. No retry.");
                    } else {
                        p.text(
                            "Pairing worker pending; may be in flight. No session observed yet.",
                        );
                        p.button("Check pairing result", Command::RefreshRelayPairing);
                    }
                } else {
                    p.error("Pairing scope changed; discard observation.");
                }
                p.button("Discard local lease", Command::DiscardPairingLease);
            }
            #[cfg(feature = "relay-pairing-client")]
            Screen::RelayPairedCatalogReview => {
                p.heading("Exact paired catalog read · review only");
                if self.pairing_scope_current()
                    && let Some(review) = &self.paired_catalog_review
                    && !review.remaining().is_zero()
                    && self
                        .ui
                        .project
                        .as_ref()
                        .is_some_and(|p| p.id() == review.project_id())
                {
                    let endpoint = review.endpoint();
                    p.text(format!("Socket address: {}", endpoint.address()));
                    describe_relay_endpoint_reachability(&mut p, endpoint.address());
                    p.text(format!(
                        "Expected TLS server name: {}",
                        safe_context_text(endpoint.server_name())
                    ));
                    p.text(format!(
                        "CA fingerprint (BLAKE3 DER): {}",
                        endpoint.ca_digest()
                    ));
                    p.text(format!(
                        "Operator endpoint fingerprint: {}",
                        endpoint.digest()
                    ));
                    p.text(format!(
                        "Project ID: {}",
                        safe_context_text(review.project_id())
                    ));
                    p.text(format!("Request ID: {}", review.request_id()));
                    p.text(format!("Catalog review digest: {}", review.digest()));
                    p.secondary(format!("One read only; expires in at most {} seconds. The local lease is consumed. No task/notes, provider credentials, paid execution or retry.", review.remaining().as_secs().saturating_add(1)));
                    p.button(
                        "Authorize one catalog read",
                        Command::ConfirmPairedCatalog(review.digest().to_owned()),
                    );
                } else {
                    p.error("Catalog review expired or scope changed; discard.");
                }
                p.button("Discard local lease", Command::DiscardPairingLease);
            }
            Screen::RelayConnectionReview => {
                p.heading("Connection review · Not connected");
                p.secondary("Review only. No network request, session, provider key, task context or paid execution is authorized.");
                if let Some(review) = &self.relay_connection_review
                    && self
                        .relay_preview
                        .as_ref()
                        .is_some_and(|r| self.relay_preview_current(r))
                {
                    if let Some(project) =
                        self.relay_preview.as_ref().and_then(|r| r.project.as_ref())
                    {
                        p.text(format!(
                            "Workspace: {} · revision {}",
                            project.title, project.revision
                        ));
                    } else {
                        p.text("No workspace selected; a scoped session cannot be requested.");
                    }
                    #[cfg(feature = "relay-catalog-client")]
                    let missing = review.provisioned.is_none();
                    #[cfg(not(feature = "relay-catalog-client"))]
                    let missing = {
                        let _ = review;
                        true
                    };
                    if missing {
                        p.info("Trusted endpoint", "No trusted endpoint provisioned in this build. A reviewed socket address, TLS server name and CA fingerprint are required.", "Unavailable");
                    }
                    p.info("Initial session scope", "Catalog discovery only. No text approval, provider execution, note or task content transfer, or usage access.", "Not granted");
                    p.info("Session lifetime", "Only short-lived, in-memory authority is allowed. Leaving, cancellation or backgrounding discards local approval; a fresh review is required.", "No session");
                    #[cfg(feature = "relay-catalog-client")]
                    if let Some(provisioned) = &review.provisioned
                        && provisioned.valid_for_display()
                        && self
                            .ui
                            .project
                            .as_ref()
                            .is_some_and(|p| p.id() == provisioned.review.project_id())
                    {
                        let endpoint = provisioned.review.endpoint();
                        p.heading("Exact typed catalog request review");
                        p.text(format!("Socket address: {}", endpoint.address()));
                        describe_relay_endpoint_reachability(&mut p, endpoint.address());
                        p.text(format!(
                            "TLS server name: {}",
                            safe_context_text(endpoint.server_name())
                        ));
                        p.text(format!(
                            "CA fingerprint (BLAKE3 DER): {}",
                            endpoint.ca_digest()
                        ));
                        p.text(format!("Endpoint review digest: {}", endpoint.digest()));
                        p.text(format!(
                            "Project ID sent: {}",
                            safe_context_text(provisioned.review.project_id())
                        ));
                        p.text(format!("Request ID: {}", provisioned.review.request_id()));
                        p.text(format!(
                            "Catalog review digest: {}",
                            provisioned.review.digest()
                        ));
                        p.secondary(format!("Review expires in at most {} seconds; a fresh trusted review is required after expiry.", provisioned.review.remaining().as_secs().saturating_add(1)));
                        p.secondary("One catalog-only read. A scoped ephemeral bearer and these identifiers are sent to the reviewed TLS endpoint. No task or note content, provider key, paid execution or retry.");
                        p.button(
                            "Authorize one catalog read",
                            Command::ConfirmRelayCatalog(provisioned.review.digest().to_owned()),
                        );
                    } else {
                        p.text("Connection is unavailable until valid trusted provisioning and device verification are complete. Invalid or expired reviews are not shown. No endpoint or token entry is offered.");
                    }
                    #[cfg(not(feature = "relay-catalog-client"))]
                    p.text("Connection is unavailable until trusted provisioning and device verification are complete. No endpoint or token entry is offered.");
                } else {
                    p.error("Connection review changed or unavailable; reopen readiness.");
                }
                p.button(
                    "Discard connection review",
                    Command::CloseRelayConnectionReview,
                );
            }
            #[cfg(feature = "relay-catalog-client")]
            Screen::RelayCatalogObservation => {
                p.heading("Catalog read · one-shot observation");
                p.secondary("One scoped read only. No provider execution or usage evidence; no reusable session or connected account is retained.");
                if let Some(observation) = &self.relay_catalog_observation
                    && self
                        .relay_preview
                        .as_ref()
                        .is_some_and(|r| self.relay_preview_current(r))
                {
                    match observation.result {
                        Some(true) => p.info("Historical mock catalog response", "Exact mock protocol response matched the reviewed request. Catalog completeness unknown; no live model or provider capability.", "Mock only"),
                        Some(false) => p.error("Catalog read unavailable or result invalid; no retry. Reopen with fresh trusted provisioning."),
                        None => {
                            p.text("Catalog worker pending; it may be in flight. No result observed yet. Leaving discards the local observation, but cannot undo a request already sent.");
                            p.button("Check result", Command::RefreshRelayCatalog);
                        }
                    }
                } else {
                    p.error("Catalog scope changed; discard observation.");
                }
                p.button("Discard observation", Command::CloseRelayCatalog);
            }
            Screen::RelayScopeRehearsal => {
                use rescue_core::relay_protocol::{RELAY_PROTOCOL_VERSION, RelayRequest};
                p.heading("Synthetic scope · preview only");
                p.secondary("Pure local protocol encode/decode rehearsal, separate from development host mock tests. No server contact, mock request dispatch, provider request, credentials, paid execution, response or usage receipt. Actual relay connection remains unavailable.");
                if let Some(r) = &self.relay_rehearsal
                    && self
                        .relay_preview
                        .as_ref()
                        .is_some_and(|preview| self.relay_preview_current(preview))
                {
                    p.secondary(format!(
                        "Protocol version {RELAY_PROTOCOL_VERSION} · {} encoded bytes (not sent)",
                        r.encoded_bytes
                    ));
                    match &r.request {
                        RelayRequest::Catalog(request) => {
                            p.heading("Catalog discovery scope");
                            p.text(format!(
                                "Fixed synthetic project label: {}",
                                request.project_id()
                            ));
                            p.secondary(format!(
                                "Fixed sample request ID: {}",
                                request.request_id()
                            ));
                            p.text(format!("Exact review digest: {}", request.digest()));
                            p.secondary("This sample would describe a catalog discovery request. It grants no server access, has no model catalog result and does not authorize paid execution.");
                        }
                        RelayRequest::TextPreview(preview) => {
                            p.heading("Text preview scope");
                            p.text(format!(
                                "Fixed synthetic project label: {}",
                                preview.project_id()
                            ));
                            p.secondary(format!(
                                "Fixed sample request ID: {}",
                                preview.request_id()
                            ));
                            p.text(format!(
                                "Illustrative model label: {} (not a real model selection)",
                                preview.model()
                            ));
                            p.text(format!("Fixed sample prompt: {}", preview.prompt()));
                            p.secondary(format!("{} exact synthetic prompt bytes · requested output cap {} (not observed usage, quota or price)",preview.prompt().len(),preview.max_output_tokens()));
                            p.text(format!("Exact review digest: {}", preview.digest()));
                            p.secondary("Only preview bytes were validated. No text confirmation or execution grant was constructed.");
                        }
                        RelayRequest::TextConfirm(_) => {
                            p.error("Unexpected scope; discard rehearsal.")
                        }
                    }
                    p.secondary("Sample project/request labels are fixed examples, not your workspace ID, identity, session, endpoint or authorization. Nothing is stored or transferred.");
                } else {
                    p.error("Local rehearsal scope changed; discard and reopen readiness.");
                }
                p.button("Back to relay readiness", Command::CloseRelayScopeRehearsal);
            }
            Screen::ProviderProfileKind => {
                p.heading("Choose a descriptive provider kind");
                p.secondary(
                    "This does not create a provider connection, endpoint, account or agent.",
                );
                for provider in rescue_core::provider_catalog::SUPPORTED_PROVIDERS {
                    p.row(
                        provider.display_name(),
                        "Create local metadata only",
                        "Disconnected",
                        Command::ChooseProfileProvider(provider),
                    );
                }
                p.button("Cancel", Command::CancelProviderProfileDraft);
            }
            Screen::ProviderProfileRegistration => {
                if let Some(draft) = &self.profile_registration {
                    p.heading(format!(
                        "{} · Disconnected profile",
                        draft.provider.display_name()
                    ));
                    p.secondary("A profile is only a descriptive record on this device; unrelated to workspace agents. No API key, endpoint, account, model, usage or network access.");
                    p.input("Profile label", String::new(), false);
                    p.secondary("Human-readable ASCII label, 1–64 bytes. Never enter secrets, tokens or passwords.");
                    p.button(
                        "Save local disconnected profile",
                        Command::SaveProviderProfile,
                    );
                }
                p.button("Cancel", Command::CancelProviderProfileDraft);
            }
            Screen::ProviderProfileRemoval => {
                if let Some(draft) = &self.profile_removal {
                    p.heading("Remove this local profile metadata?");
                    p.text(format!(
                        "{} · {}",
                        safe_context_text(draft.profile.label()),
                        draft.profile.provider().display_name()
                    ));
                    p.secondary("This only removes a disconnected descriptive record from this device. No account, credential, workspace agent, provider connection or remote data will be changed.");
                    p.button(
                        "Confirm remove local profile",
                        Command::ConfirmProviderProfileRemoval,
                    );
                }
                p.button("Cancel", Command::CancelProviderProfileDraft);
            }
            Screen::ProviderRegistration => {
                if let Some(r) = &self.provider_registration {
                    p.heading(format!("{} · Disconnected", r.provider.label()));
                    p.secondary("Register only a named local project record with Developer role. It cannot run, receive tasks, connect to an account or send data. Real execution requires a separately authorized server relay.");
                    p.input("Agent display name", String::new(), false);
                    p.secondary("Use a short human-readable label. Never enter credentials, tokens, email addresses or URLs.");
                    p.button("Save disconnected agent record", Command::SaveProviderAgent);
                }
                p.button("Cancel", Command::CancelProviderRegistration);
            }
            Screen::Settings => {
                p.secondary("App preferences");
                p.heading("Appearance");
                for (label, theme) in [
                    ("System theme", ThemePreference::System),
                    ("Light theme", ThemePreference::Light),
                    ("Dark theme", ThemePreference::Dark),
                ] {
                    p.widgets.push(Widget::Choice(
                        label.to_owned(),
                        Command::Theme(theme),
                        self.theme == theme,
                    ));
                }
                p.heading("Provider readiness");
                p.row(
                    "Provider readiness",
                    "Offline registration and connection requirements",
                    "Disconnected",
                    Command::OpenProviderReadiness,
                );
                p.heading("Data & privacy");
                p.text("Projects are stored privately on this device. No provider or background execution is connected.");
                p.nav("Projects", Command::Screen(Screen::Projects), false);
                p.nav("Settings", Command::Screen(Screen::Settings), true);
                if self.settings_return == Screen::Main {
                    p.button("Return to workspace", Command::Screen(Screen::Main));
                }
            }
            Screen::NewProject
            | Screen::NewTask
            | Screen::NewAgent
            | Screen::RenameTask
            | Screen::Progress => {
                let (label, cmd) = match self.screen {
                    Screen::NewProject => ("Project name", Command::CreateProject),
                    Screen::NewTask => ("Task title", Command::CreateTask),
                    Screen::NewAgent => ("Agent name", Command::CreateAgent),
                    Screen::RenameTask => ("Task title", Command::RenameTask),
                    Screen::Progress => ("User-reported percent (0–100)", Command::SaveProgress),
                    _ => unreachable!(),
                };
                p.secondary(match self.screen {
                    Screen::NewProject => "Create a private workspace on this device.",
                    Screen::NewTask => "Describe the work to be assigned.",
                    Screen::NewAgent => "Register a local simulator, not a live AI provider.",
                    Screen::RenameTask => "Only unstarted tasks can be renamed.",
                    Screen::Progress => "Record your estimate; this does not verify completion.",
                    _ => unreachable!(),
                });
                p.input(label, self.draft.clone(), self.screen == Screen::Progress);
                p.button(
                    match self.screen {
                        Screen::NewProject => "Create workspace",
                        Screen::NewTask => "Create task",
                        Screen::NewAgent => "Register agent",
                        Screen::RenameTask => "Save title",
                        Screen::Progress => "Save progress",
                        _ => "Save",
                    },
                    cmd,
                );
                p.button(
                    "Cancel",
                    Command::Screen(if self.screen == Screen::NewProject {
                        Screen::Projects
                    } else {
                        Screen::Main
                    }),
                );
            }
            Screen::Main => {
                let Some(project) = &self.ui.project else {
                    p.text("No project open");
                    p.button("Projects", Command::Screen(Screen::Projects));
                    return p;
                };
                p.info(
                    project.title(),
                    format!("Workspace · revision {}", project.revision()),
                    "Local",
                );
                p.toolbar("Settings", Command::Screen(Screen::Settings));
                if !matches!(
                    self.ui.status,
                    "LOCAL CHECKPOINT SAVED" | "LOCAL CHECKPOINT LOADED"
                ) {
                    p.secondary(self.ui.status);
                }
                match self.ui.route {
                    Route::Dashboard => {
                        let has_task = !project.tasks().is_empty();
                        let has_sim = project.agents().agents().iter().any(|a| matches!(a.kind(), AgentKind::Simulated));
                        let assigned = project.tasks().iter().any(|t| project.agents().assignee(t.id()).is_some());
                        let started_before=project.workflow().events().iter().any(|e|matches!(e.kind,rescue_core::tasks::ActivityKind::Transition{to:TaskState::Running,..}));
                        let onboarding= !has_task || !started_before && !assigned && project.tasks().iter().all(|t|t.state()==TaskState::Pending);
                        let interrupted = project.tasks().iter().filter(|t| t.state()==TaskState::Interrupted).count();
                        if interrupted > 0 {
                            p.empty(if interrupted==1 { "Pick up where you left off".to_owned() } else { format!("{interrupted} tasks interrupted") });
                            p.secondary("Review interrupted tasks before restarting. Only local simulations can resume here.");
                            for task in project.tasks().iter().filter(|t| t.state()==TaskState::Interrupted).take(2) {
                                p.row(task.title(),task_detail(project,task),"Interrupted",Command::OpenRecoveryTask(task.id().to_owned()));
                            }
                            p.button("Open recovery queue",Command::Screen(Screen::Recovery));
                        }
                        if onboarding {
                            p.empty("Set up recovery");
                            p.step("Create workspace", "Private, saved on this device", true, false);
                            p.step("Register simulated agent", "Practice locally without an AI provider", has_sim, !has_sim);
                            p.step("Create a task", "Define what you want to accomplish", has_task, has_sim && !has_task);
                            p.step("Assign your task", "Open task details to check readiness", assigned, has_task && has_sim && !assigned);
                            if !has_sim {
                                p.button("Register simulated agent",Command::Screen(Screen::NewAgent));
                            } else if !has_task {
                                p.button("Create your first task",Command::Screen(Screen::NewTask));
                            } else if let Some((i,_))=project.tasks().iter().enumerate().find(|(_,t)| t.state()==TaskState::Pending && project.agents().assignee(t.id()).is_none()) {
                                if Ui::idle_agent(project).is_some() {
                                    p.row("Choose a task","Open task details to check dependencies and assign","Next step",Command::Action(Action::SelectTask(i)));
                                } else {
                                    p.secondary("No idle simulated agent is available.");
                                    p.button("Register another simulated agent",Command::Screen(Screen::NewAgent));
                                }
                            }
                        } else {
                            p.heading("Current work");
                            if !project.tasks().iter().any(|t| matches!(t.state(),TaskState::Pending|TaskState::Running)) {
                                p.secondary("No pending or running tasks.");
                            }
                            for (index,task) in project.tasks().iter().enumerate().filter(|(_,t)| matches!(t.state(),TaskState::Pending|TaskState::Running)).take(3) {
                                p.row(task.title(), task_detail(project, task), format!("{:?}",task.state()),Command::Action(Action::SelectTask(index)));
                            }
                            if interrupted>0 {p.widgets.push(Widget::SecondaryButton("New task".to_owned(),Command::Screen(Screen::NewTask)));}else{p.button("New task",Command::Screen(Screen::NewTask));}
                        }
                        if has_task {
                            match dashboard::summarize(project) {
                                Ok(s) => {
                                    p.workload([s.tasks.pending,s.tasks.running,s.tasks.interrupted,s.tasks.completed,s.tasks.failed,s.tasks.cancelled]);
                                    p.secondary(format!("{} dependency-ready · {} assigned",s.ready_tasks,s.assigned_tasks));
                                    if let Some(r)=s.reported_progress {
                                        p.secondary(format!("Reported progress: {}% across {} task{}",r.mean_percent,r.sample_count,if r.sample_count==1{""}else{"s"}));
                                    }
                                }
                                Err(e)=>p.error(format!("Dashboard unavailable: {e}")),
                            }
                        }
                        p.info("Local environment","No live providers connected. Agent activity is simulated locally.","Offline");
                        if !project.workflow().events().is_empty() {
                            p.heading("Recent activity");
                            for event in project.workflow().events().iter().rev().take(6) {
                                let title=project.tasks().iter().find(|t|t.id()==event.task_id).map(|t|t.title()).unwrap_or(&event.task_id);
                                p.event(title,activity_label(&event.kind),format!("#{:03}",event.sequence));
                            }
                        }
                    }
                    Route::Tasks=>{
                        p.button("Create task",Command::Screen(Screen::NewTask));
                        let layout=Layout::for_view(360,640);
                        let page=self.ui.page.min(self.ui.pages(layout)-1);
                        let start=page*layout.rows;
                        if project.tasks().is_empty(){p.empty("No tasks yet");p.text("Add a task to begin working in this workspace.");}
                        for (index,task) in project.tasks().iter().enumerate().skip(start).take(layout.rows) {
                            p.row(task.title(),task_detail(project,task),format!("{:?}",task.state()),Command::Action(Action::SelectTask(index)));
                        }
                        if page>0 {p.action("Previous page",Action::PreviousPage);}
                        if page+1<self.ui.pages(layout){p.action("Next page",Action::NextPage);}
                    }
                    Route::Agents=>{
                        p.button("Register simulated agent",Command::Screen(Screen::NewAgent));
                        Self::create_team_button(project, &mut p);
                        Self::external_coordination_entry(project, &mut p);
                        p.row("Provider readiness","Register disconnected provider agents; no live execution","Offline",Command::OpenProviderReadiness);
                        let layout=Layout::for_view(360,640);
                        let page=self.ui.page.min(self.ui.pages(layout)-1);
                        if project.agents().agents().is_empty(){p.empty("No agents registered");p.text("Register a simulated agent to test assignment and recovery offline.");}
                        for agent in project.agents().agents().iter().skip(page*layout.rows).take(layout.rows) {
                            let owner = project.tasks().iter().find(|t| project.agents().assignee(t.id()) == Some(agent.id())).map(|t|t.title()).unwrap_or("No assigned task");
                            if matches!(agent.kind(),AgentKind::Provider{..}){
                                let (name,detail,status)=provider_agent_presentation(agent);
                                p.info(name,format!("{detail}\n{owner}"),status);
                            }else{
                                p.row(safe_context_text(agent.name()),format!("Simulated · {:?}\n{owner} · Open agent chat",agent.role()),format!("{:?}",agent.status()),Command::Collaboration(CollaborationCommand::OpenAgent(agent.id().to_owned())));
                            }

                        }
                        if page>0 {p.action("Previous page",Action::PreviousPage);}
                        if page+1<self.ui.pages(layout){p.action("Next page",Action::NextPage);}
                    }
                    Route::Detail|Route::EditTitle=>{
                        if let Some(task)=self.ui.current_task() {
                            p.empty(task.title());
                            p.widgets.push(Widget::FocusRow(format!("{:?}",task.state()),task.id().to_owned(),"Task state".to_owned()));
                            p.secondary(format!("Assignee: {}",project.agents().assignee(task.id()).and_then(|id|project.agents().agent(id)).map(display_agent_name).unwrap_or_else(||"Unassigned".into())));
                            if provider_owned_task(project,task){p.secondary("Historical provider ownership only. No verified connection or stopped execution; local run, assignment and handoff are unavailable.");}
                            let blocked=unfinished_count(project,task);
                            if matches!(task.state(),TaskState::Pending|TaskState::Interrupted) {
                                p.info("Prerequisites", if blocked==0 {"All prerequisites completed".to_owned()}else{format!("{blocked} unfinished prerequisite{}",if blocked==1{""}else{"s"})}, if blocked==0{"Ready"}else{"Waiting"});
                            }
                            p.widgets.push(Widget::Progress(task.reported_progress()));
                            p.button("Shared task channel", Command::Collaboration(CollaborationCommand::OpenTask));
                            if task.state()==TaskState::Interrupted{
                                p.heading("Recovery context");
                                p.button("Write recovery checkpoint",Command::Screen(Screen::CheckpointSummary));
                            }
                            p.button("Checkpoint history",Command::ReviewCheckpoint);
                            if simulated_context_recipient(project, task).is_some() {
                                p.button("Prepare local context from project notes", Command::OpenContext);
                            }
                            p.button("Context preparation history", Command::OpenContextHistory);
                            if task.state()==TaskState::Running && project.agents().assignee(task.id()).and_then(|id|project.agents().agent(id)).is_some_and(|a|matches!(a.kind(),AgentKind::Simulated)&&a.status()==AgentStatus::Working){
                                p.button("Mark stopped local simulation for recovery",Command::RecoverStoppedLocal);
                            }
                            if let Some(checkpoint)=self.checkpoint_review.as_ref().filter(|r|r.project_id()==project.id()&&r.task_id()==task.id()){
                                let current=checkpoint.validate_against(project).is_ok();
                                p.info("Private checkpoint",format!("Source revision {}",checkpoint.project_revision()),if current{"Current"}else{"Historical"});
                                p.text(checkpoint.context().summary.clone());
                                p.secondary(format!("Next: {}",checkpoint.context().next_action));
                            }
                            for (action,label) in self.ui.details_actions().into_iter().flatten(){
                                if action==Action::Assign {p.button("Choose simulated agent",Command::Screen(Screen::Assignment));continue;}
                                if action==Action::Handoff {p.button("Choose handoff recipient",Command::Screen(Screen::Handoff));continue;}
                                p.action(match label {
                                    "ASSIGN SIM AGENT" => "Assign simulated agent",
                                    "START SIMULATION" => "Start simulation",
                                    "RESUME SIMULATION" => "Resume simulation",
                                    "SIMULATE INTERRUPT" => "Simulate interruption",
                                    "HANDOFF TO IDLE SIM" => "Handoff to idle simulator",
                                    "MARK SIM COMPLETE" => "Mark simulation complete",
                                    other => other
                                },action);
                            }
                            if task.state()==TaskState::Running && project.agents().assignee(task.id()).and_then(|id|project.agents().agent(id)).is_some_and(|a|matches!(a.kind(),AgentKind::Simulated)) {
                                p.button("Report simulation progress",Command::Screen(Screen::Progress));
                            }
                            p.heading("Prerequisites");
                            let deps=project.workflow().dependencies(task.id());
                            if deps.is_empty(){p.secondary("None required");}
                            for id in deps.iter().take(12) {
                                if let Some(dep)=project.tasks().iter().find(|t|t.id()==id){p.info(dep.title(),dep.id(),format!("{:?}",dep.state()));}
                            }
                            if deps.len()>12{p.secondary(format!("{} prerequisites total",deps.len()));}
                            if task.state()==TaskState::Pending {
                                p.button("Edit prerequisites",Command::Screen(Screen::Dependencies));
                                p.button("Rename task",Command::Screen(Screen::RenameTask));
                                if project.agents().assignee(task.id()).and_then(|id|project.agents().agent(id)).is_some_and(|a|matches!(a.kind(),AgentKind::Simulated)){ p.button("Release assignment",Command::ReleaseAssigned); }
                            }
                            p.action("Save local checkpoint",Action::Checkpoint);
                            if let Some(r)=&self.ui.last_handoff {
                                p.heading("Saved recovery handoff");
                                p.info("Verified local receipt",format!("Revision {} → {} · from {} · to {}",r.package.project_revision(),r.result_revision,r.package.assignee().unwrap_or("Unassigned"),r.to_agent),"Saved");
                                p.text(r.package.context().summary.clone());
                                p.secondary(r.package.context().next_action.clone());
                            }
                            if self.detail_from_recovery {p.button("Back to recovery queue",Command::ReturnRecovery);}
                            p.heading("Task history");
                            if !project.workflow().events().iter().any(|e|e.task_id==task.id()) { p.secondary("No recorded events"); }
                            for event in project.workflow().events().iter().rev().filter(|event|event.task_id==task.id()).take(12) {
                                p.event(activity_label(&event.kind),"Saved local activity",format!("#{:03}",event.sequence));
                            }
                        }else{p.text("Task unavailable");}
                    }
                    Route::About=>p.text("Native Android controls with Rust state and SQLite. Physical device and TalkBack verification pending."),
                }
                for (label, route) in [
                    ("Overview", Route::Dashboard),
                    ("Tasks", Route::Tasks),
                    ("Agents", Route::Agents),
                ] {
                    let selected = self.ui.route == route
                        || (route == Route::Tasks
                            && matches!(self.ui.route, Route::Detail | Route::EditTitle));
                    p.nav(label, Command::Action(Action::Navigate(route)), selected);
                }
                p.nav("Memory", Command::Screen(Screen::Memory), false);
                p.nav("Projects", Command::Screen(Screen::Projects), false);
            }
        }
        p
    }
}

fn unfinished_count(project: &Project, task: &rescue_core::Task) -> usize {
    project
        .workflow()
        .dependencies(task.id())
        .iter()
        .filter(|id| {
            !project
                .tasks()
                .iter()
                .any(|t| t.id() == id.as_str() && t.state() == TaskState::Completed)
        })
        .count()
}
fn is_available_simulator(agent: &rescue_core::agents::Agent) -> bool {
    matches!(agent.kind(), AgentKind::Simulated)
        && matches!(agent.status(), AgentStatus::Idle | AgentStatus::Completed)
        && agent.evidence() == rescue_core::agents::EvidenceSource::LocalSimulation
}
fn display_agent_name(agent: &rescue_core::agents::Agent) -> String {
    if matches!(agent.kind(), AgentKind::Provider { .. }) {
        private_provider_label(agent.name())
    } else {
        safe_context_text(agent.name())
    }
}
fn provider_agent_presentation(agent: &rescue_core::agents::Agent) -> (String, String, String) {
    let name = display_agent_name(agent);
    let provider = match agent.kind() {
        AgentKind::Provider { name } => private_provider_label(name),
        _ => String::new(),
    };
    let detail = if let Some(status) = agent.historical_provider_status() {
        format!(
            "Historical provider observation: {status:?} · {provider} · {:?}",
            agent.role()
        )
    } else {
        format!(
            "Unverified provider record · {provider} · {:?}",
            agent.role()
        )
    };
    (name, detail, "Disconnected · no execution authority".into())
}
fn provider_owned_task(project: &Project, task: &rescue_core::Task) -> bool {
    project
        .agents()
        .assignee(task.id())
        .and_then(|id| project.agents().agent(id))
        .is_some_and(|agent| matches!(agent.kind(), AgentKind::Provider { .. }))
}
fn available_agents(project: &Project) -> impl Iterator<Item = &rescue_core::agents::Agent> {
    project.agents().agents().iter().filter(|a| {
        is_available_simulator(a)
            && !project
                .agents()
                .assignments()
                .iter()
                .any(|x| x.agent() == a.id())
    })
}
fn task_detail(project: &Project, task: &rescue_core::Task) -> String {
    let owner = project
        .agents()
        .assignee(task.id())
        .and_then(|id| project.agents().agent(id))
        .map(display_agent_name)
        .unwrap_or_else(|| "Unassigned".into());
    let progress = task
        .reported_progress()
        .map(|v| format!(" · {v}% reported"))
        .unwrap_or_default();
    let blocked = unfinished_count(project, task);
    let readiness =
        if blocked > 0 && matches!(task.state(), TaskState::Pending | TaskState::Interrupted) {
            format!(" · waiting on {blocked}")
        } else {
            String::new()
        };
    format!("{owner}{progress}{readiness}")
}

fn activity_label(kind: &rescue_core::tasks::ActivityKind) -> String {
    use rescue_core::tasks::ActivityKind::*;
    match kind {
        Assigned => "Assigned".into(),
        Released => "Assignment released".into(),
        HandedOff => "Recovery handoff".into(),
        Created => "Created".into(),
        Renamed => "Title updated".into(),
        Transition { from: _, to } => format!("Status: {to:?}"),
        DependenciesChanged => "Dependencies updated".into(),
        ProgressReported { percent } => format!("Reported {percent}%"),
        ProgressReset => "Progress reset for retry".into(),
    }
}
#[cfg(any(test, target_os = "android"))]
fn primary_action(cmd: &Command) -> bool {
    #[cfg(feature = "relay-pairing-client")]
    if matches!(
        cmd,
        Command::BeginPairingMetadataSelection
            | Command::ConfirmRelayPairing(_)
            | Command::ReviewPairedCatalog
            | Command::ConfirmPairedCatalog(_)
    ) {
        return true;
    }
    matches!(
        cmd,
        Command::CreateProject
            | Command::Collaboration(
                CollaborationCommand::CreateTeam { .. }
                    | CollaborationCommand::RunRehearsal
                    | CollaborationCommand::Save(_)
            )
            | Command::ExternalCoordination(
                ExternalCoordinationCommand::Review(_) | ExternalCoordinationCommand::Save(_)
            )
            | Command::CreateTask
            | Command::CreateAgent
            | Command::SaveProviderAgent
            | Command::SaveProviderProfile
            | Command::ConfirmProviderProfileRemoval
            | Command::RenameTask
            | Command::SaveProgress
            | Command::Screen(
                Screen::NewProject
                    | Screen::NewTask
                    | Screen::NewAgent
                    | Screen::Recovery
                    | Screen::Assignment
            )
            | Command::PrepareContext
            | Command::ApproveContext
            | Command::CheckRemote
            | Command::ReviewAuthenticatedTarget
            | Command::BeginAuthenticatedRefs
            | Command::BeginRemoteTree
            | Command::OpenVaultAssociation
            | Command::ConfirmAssociation
            | Command::PrepareSyncPlan
            | Command::ConfirmSyncPlan
            | Command::ReplacementField
            | Command::ConfirmReplacement
            | Command::ConfirmCancelAttempt
            | Command::BeginPublicNote
            | Command::ApprovePublicNote
            | Command::BeginGitIndex(_)
            | Command::BeginImportPath
            | Command::BeginVaultSource
            | Command::ApproveVaultSource
            | Command::BeginImport
            | Command::ReviewExport
            | Command::ReviewPrivateNoteExport
            | Command::BeginExport
            | Command::CheckpointContinue
            | Command::CheckpointSave
            | Command::SaveDependencies
            | Command::Action(Action::Start | Action::Assign | Action::Complete)
    )
}
#[cfg(target_os = "android")]
mod jni_bridge {
    use super::*;
    use jni::{
        Env, EnvUnowned, JValue, jni_sig, jni_str,
        objects::{JByteArray, JObject, JString},
        sys::{jboolean, jint, jlong},
    };
    use std::cell::RefCell;

    struct Session {
        id: jlong,
        #[cfg(feature = "relay-pairing-client")]
        activity_owner: jni::refs::Global<JObject<'static>>,
        controller: Controller,
        commands: Vec<Command>,
        first_action: jint,
    }
    // Activity callbacks run on Android UI thread; no mutable UI state shared
    // across threads. Monotone session IDs prevent stale callback use.
    thread_local! {
        static SESSION: RefCell<Option<Session>> = const {RefCell::new(None)};
        static NEXT_ID: std::cell::Cell<jlong> = const {std::cell::Cell::new(1)};
    }
    #[cfg(feature = "relay-pairing-client")]
    fn owns_activity(env: &Env, activity: &JObject, s: &Session) -> bool {
        env.is_same_object(activity, &s.activity_owner)
            .unwrap_or(false)
    }
    #[cfg(feature = "relay-pairing-client")]
    fn pairing_screen(screen: Screen) -> bool {
        matches!(
            screen,
            Screen::RelayPairingReview
                | Screen::RelayPairingMetadataSelection
                | Screen::RelayPairingFingerprint
                | Screen::RelayPairingCode
                | Screen::RelayPairingObservation
                | Screen::RelayPairedCatalogReview
                | Screen::RelayCatalogObservation
        )
    }
    #[cfg(feature = "relay-pairing-client")]
    fn pairing_action_without_value(screen: Screen, command: &Command) -> bool {
        pairing_screen(screen)
            || matches!(
                command,
                Command::OpenRelayPairingReview
                    | Command::CloseRelayPairingReview
                    | Command::BeginPairingMetadataSelection
                    | Command::CancelPairingProvisioning
                    | Command::ConfirmRelayPairing(_)
                    | Command::RefreshRelayPairing
                    | Command::ReviewPairedCatalog
                    | Command::ConfirmPairedCatalog(_)
                    | Command::DiscardPairingLease
            )
    }
    #[cfg(feature = "relay-pairing-client")]
    fn render_pairing(
        env: &mut Env,
        activity: &JObject,
        s: &mut Session,
    ) -> jni::errors::Result<()> {
        let result = render_inner(env, activity, s);
        if result.is_err() {
            // A partially mounted Java screen must not retain a usable
            // opaque review or Action IDs. Drop state before propagating.
            s.controller.close_profile_edit();
            s.first_action = s.first_action.saturating_add(s.commands.len() as jint);
            s.commands.clear();
        }
        result
    }
    fn render(env: &mut Env, activity: &JObject, s: &mut Session) -> jni::errors::Result<()> {
        #[cfg(feature = "relay-pairing-client")]
        if pairing_screen(s.controller.screen) {
            return render_pairing(env, activity, s);
        }
        render_inner(env, activity, s)
    }

    fn render_inner(env: &mut Env, activity: &JObject, s: &mut Session) -> jni::errors::Result<()> {
        let p = s.controller.presentation();
        s.first_action = s
            .first_action
            .checked_add(s.commands.len() as jint)
            .ok_or(jni::errors::Error::NullPtr("action counter overflow"))?;
        s.commands.clear();
        let title = env.new_string(p.title)?;
        let key = env.new_string(s.controller.destination_key())?;
        let revision = s
            .controller
            .ui
            .project
            .as_ref()
            .map(|p| p.revision() as jlong)
            .unwrap_or(-1);
        env.call_method(
            activity,
            jni_str!("beginScreen"),
            jni_sig!("(ZLjava/lang/String;Ljava/lang/String;JZ)V"),
            &[
                JValue::Bool(s.controller.dark()),
                JValue::Object(title.as_ref()),
                JValue::Object(key.as_ref()),
                JValue::Long(revision),
                JValue::Bool(s.controller.confirmed_feedback),
            ],
        )?
        .v()?;
        for widget in p.widgets {
            match widget {
                #[cfg(feature = "authenticated-git")]
                Widget::CredentialFields {
                    request_id,
                    owner,
                    repo,
                    branch,
                    oid,
                    purpose,
                    note,
                } => {
                    let owner = env.new_string(owner)?;
                    let repo = env.new_string(repo)?;
                    let branch = env.new_string(branch)?;
                    let oid = env.new_string(oid)?;
                    if let Some((path, blob)) = note {
                        let path = env.new_string(path)?;
                        let blob = env.new_string(blob)?;
                        env.call_method(activity,jni_str!("addNoteCredentialFields"),jni_sig!("(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),&[JValue::Long(request_id),JValue::Object(owner.as_ref()),JValue::Object(repo.as_ref()),JValue::Object(branch.as_ref()),JValue::Object(oid.as_ref()),JValue::Object(path.as_ref()),JValue::Object(blob.as_ref())])?.v()?;
                        env.delete_local_ref(path);
                        env.delete_local_ref(blob);
                    } else {
                        env.call_method(activity,jni_str!("addCredentialFields"),jni_sig!("(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;I)V"),
                        &[JValue::Long(request_id),JValue::Object(owner.as_ref()),JValue::Object(repo.as_ref()),JValue::Object(branch.as_ref()),JValue::Object(oid.as_ref()),JValue::Int(purpose)])?.v()?;
                    }
                    env.delete_local_ref(owner);
                    env.delete_local_ref(repo);
                    env.delete_local_ref(branch);
                    env.delete_local_ref(oid);
                }
                #[cfg(feature = "relay-pairing-client")]
                Widget::PairingFingerprintField { request_id } => {
                    env.call_method(
                        activity,
                        jni_str!("addPairingFingerprintField"),
                        jni_sig!("(J)V"),
                        &[JValue::Long(request_id)],
                    )?
                    .v()?;
                }
                #[cfg(feature = "relay-pairing-client")]
                Widget::PairingCodeField { request_id } => {
                    env.call_method(
                        activity,
                        jni_str!("addPairingCodeField"),
                        jni_sig!("(J)V"),
                        &[JValue::Long(request_id)],
                    )?
                    .v()?;
                }
                Widget::Choice(label, cmd, selected) => {
                    let index = s
                        .first_action
                        .checked_add(s.commands.len() as jint)
                        .ok_or(jni::errors::Error::NullPtr("action counter overflow"))?;
                    s.commands.push(cmd);
                    let label = env.new_string(label)?;
                    env.call_method(
                        activity,
                        jni_str!("addChoice"),
                        jni_sig!("(ILjava/lang/String;Z)V"),
                        &[
                            JValue::Int(index),
                            JValue::Object(label.as_ref()),
                            JValue::Bool(selected),
                        ],
                    )?
                    .v()?;
                    env.delete_local_ref(label);
                }
                Widget::Check(label, cmd, selected) => {
                    let index = s
                        .first_action
                        .checked_add(s.commands.len() as jint)
                        .ok_or(jni::errors::Error::NullPtr("action counter overflow"))?;
                    s.commands.push(cmd);
                    let label = env.new_string(label)?;
                    env.call_method(
                        activity,
                        jni_str!("addCheck"),
                        jni_sig!("(ILjava/lang/String;Z)V"),
                        &[
                            JValue::Int(index),
                            JValue::Object(label.as_ref()),
                            JValue::Bool(selected),
                        ],
                    )?
                    .v()?;
                    env.delete_local_ref(label);
                }
                Widget::ContextInput(label, value) => {
                    let label = env.new_string(label)?;
                    let value = env.new_string(value)?;
                    env.call_method(
                        activity,
                        jni_str!("addContextInput"),
                        jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
                        &[
                            JValue::Object(label.as_ref()),
                            JValue::Object(value.as_ref()),
                        ],
                    )?
                    .v()?;
                    env.delete_local_ref(label);
                    env.delete_local_ref(value);
                }
                Widget::Progress(value) => {
                    env.call_method(
                        activity,
                        jni_str!("addProgress"),
                        jni_sig!("(I)V"),
                        &[JValue::Int(value.map(i32::from).unwrap_or(-1))],
                    )?
                    .v()?;
                }
                Widget::FocusRow(title, detail, badge) => {
                    let title = env.new_string(title)?;
                    let detail = env.new_string(detail)?;
                    let badge = env.new_string(badge)?;
                    env.call_method(
                        activity,
                        jni_str!("addFocusRow"),
                        jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),
                        &[
                            JValue::Object(title.as_ref()),
                            JValue::Object(detail.as_ref()),
                            JValue::Object(badge.as_ref()),
                        ],
                    )?
                    .v()?;
                    env.delete_local_ref(title);
                    env.delete_local_ref(detail);
                    env.delete_local_ref(badge);
                }
                Widget::Step(title, detail, complete, active) => {
                    let title = env.new_string(title)?;
                    let detail = env.new_string(detail)?;
                    env.call_method(
                        activity,
                        jni_str!("addStep"),
                        jni_sig!("(Ljava/lang/String;Ljava/lang/String;ZZ)V"),
                        &[
                            JValue::Object(title.as_ref()),
                            JValue::Object(detail.as_ref()),
                            JValue::Bool(complete),
                            JValue::Bool(active),
                        ],
                    )?
                    .v()?;
                    env.delete_local_ref(title);
                    env.delete_local_ref(detail);
                }
                Widget::InfoRow(title, detail, badge) => {
                    let title = env.new_string(title)?;
                    let detail = env.new_string(detail)?;
                    let badge = env.new_string(badge)?;
                    env.call_method(
                        activity,
                        jni_str!("addInfoRow"),
                        jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),
                        &[
                            JValue::Object(title.as_ref()),
                            JValue::Object(detail.as_ref()),
                            JValue::Object(badge.as_ref()),
                        ],
                    )?
                    .v()?;
                    env.delete_local_ref(title);
                    env.delete_local_ref(detail);
                    env.delete_local_ref(badge);
                }
                Widget::Text(text, role) => {
                    let text = env.new_string(text)?;
                    env.call_method(
                        activity,
                        jni_str!("addText"),
                        jni_sig!("(Ljava/lang/String;I)V"),
                        &[JValue::Object(text.as_ref()), JValue::Int(role)],
                    )?
                    .v()?;
                    env.delete_local_ref(text);
                }
                Widget::Input {
                    label,
                    value,
                    numeric,
                } => {
                    let label = env.new_string(label)?;
                    let value = env.new_string(value)?;
                    env.call_method(
                        activity,
                        jni_str!("addInput"),
                        jni_sig!("(Ljava/lang/String;Ljava/lang/String;Z)V"),
                        &[
                            JValue::Object(label.as_ref()),
                            JValue::Object(value.as_ref()),
                            JValue::Bool(numeric),
                        ],
                    )?
                    .v()?;
                    env.delete_local_ref(label);
                    env.delete_local_ref(value);
                }
                Widget::SecondaryButton(label, cmd) => {
                    let index = s
                        .first_action
                        .checked_add(s.commands.len() as jint)
                        .ok_or(jni::errors::Error::NullPtr("action counter overflow"))?;
                    s.commands.push(cmd);
                    let label = env.new_string(label)?;
                    env.call_method(
                        activity,
                        jni_str!("addButton"),
                        jni_sig!("(ILjava/lang/String;Z)V"),
                        &[
                            JValue::Int(index),
                            JValue::Object(label.as_ref()),
                            JValue::Bool(false),
                        ],
                    )?
                    .v()?;
                    env.delete_local_ref(label);
                }
                Widget::Button(label, cmd) => {
                    let primary = primary_action(&cmd);
                    let index = s
                        .first_action
                        .checked_add(s.commands.len() as jint)
                        .ok_or(jni::errors::Error::NullPtr("action counter overflow"))?;
                    s.commands.push(cmd);
                    let label = env.new_string(label)?;
                    env.call_method(
                        activity,
                        jni_str!("addButton"),
                        jni_sig!("(ILjava/lang/String;Z)V"),
                        &[
                            JValue::Int(index),
                            JValue::Object(label.as_ref()),
                            JValue::Bool(primary),
                        ],
                    )?
                    .v()?;
                    env.delete_local_ref(label);
                }
                Widget::Nav(label, cmd, selected) => {
                    let index = s
                        .first_action
                        .checked_add(s.commands.len() as jint)
                        .ok_or(jni::errors::Error::NullPtr("action counter overflow"))?;
                    s.commands.push(cmd);
                    let label = env.new_string(label)?;
                    env.call_method(
                        activity,
                        jni_str!("addNav"),
                        jni_sig!("(ILjava/lang/String;Z)V"),
                        &[
                            JValue::Int(index),
                            JValue::Object(label.as_ref()),
                            JValue::Bool(selected),
                        ],
                    )?
                    .v()?;
                    env.delete_local_ref(label);
                }
                Widget::Workload(counts) => {
                    let formatted = counts
                        .iter()
                        .map(|count| count.to_string())
                        .collect::<Vec<_>>()
                        .join(",");
                    let value = env.new_string(formatted)?;
                    env.call_method(
                        activity,
                        jni_str!("addWorkload"),
                        jni_sig!("(Ljava/lang/String;)V"),
                        &[JValue::Object(value.as_ref())],
                    )?
                    .v()?;
                    env.delete_local_ref(value);
                }
                Widget::Event(title, detail, sequence) => {
                    let title = env.new_string(title)?;
                    let detail = env.new_string(detail)?;
                    let sequence = env.new_string(sequence)?;
                    env.call_method(
                        activity,
                        jni_str!("addEvent"),
                        jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),
                        &[
                            JValue::Object(title.as_ref()),
                            JValue::Object(detail.as_ref()),
                            JValue::Object(sequence.as_ref()),
                        ],
                    )?
                    .v()?;
                    env.delete_local_ref(title);
                    env.delete_local_ref(detail);
                    env.delete_local_ref(sequence);
                }
                Widget::Toolbar(label, cmd) => {
                    let index = s
                        .first_action
                        .checked_add(s.commands.len() as jint)
                        .ok_or(jni::errors::Error::NullPtr("action counter overflow"))?;
                    s.commands.push(cmd);
                    let label = env.new_string(label)?;
                    env.call_method(
                        activity,
                        jni_str!("addToolbarAction"),
                        jni_sig!("(ILjava/lang/String;)V"),
                        &[JValue::Int(index), JValue::Object(label.as_ref())],
                    )?
                    .v()?;
                    env.delete_local_ref(label);
                }
                Widget::Row(title, detail, badge, cmd) => {
                    let index = s
                        .first_action
                        .checked_add(s.commands.len() as jint)
                        .ok_or(jni::errors::Error::NullPtr("action counter overflow"))?;
                    s.commands.push(cmd);
                    let title = env.new_string(title)?;
                    let detail = env.new_string(detail)?;
                    let badge = env.new_string(badge)?;
                    env.call_method(
                        activity,
                        jni_str!("addRow"),
                        jni_sig!("(ILjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),
                        &[
                            JValue::Int(index),
                            JValue::Object(title.as_ref()),
                            JValue::Object(detail.as_ref()),
                            JValue::Object(badge.as_ref()),
                        ],
                    )?
                    .v()?;
                    env.delete_local_ref(title);
                    env.delete_local_ref(detail);
                    env.delete_local_ref(badge);
                }
            }
        }
        s.controller.confirmed_feedback = false;
        env.call_method(activity, jni_str!("finishScreen"), jni_sig!("()V"), &[])?
            .v()?;
        Ok(())
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeCreate<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        path: JString<'a>,
        dark: jboolean,
    ) -> jlong {
        owner
            .with_env(|env| -> jni::errors::Result<jlong> {
                android_logger::init_once(
                    android_logger::Config::default()
                        .with_tag("AgentRescue")
                        .with_max_level(log::LevelFilter::Info),
                );
                let path = PathBuf::from(path.try_to_string(env)?);
                let id = NEXT_ID.with(|counter| {
                    let id = counter.get();
                    let next = id
                        .checked_add(1)
                        .ok_or(jni::errors::Error::NullPtr("session counter exhausted"))?;
                    counter.set(next);
                    Ok::<jlong, jni::errors::Error>(id)
                })?;
                let mut s = Session {
                    id,
                    #[cfg(feature = "relay-pairing-client")]
                    activity_owner: env.new_global_ref(&activity)?,
                    controller: Controller::new(&path, dark),
                    commands: vec![],
                    first_action: 0,
                };
                render(env, &activity, &mut s)?;
                SESSION.with(|slot| {
                    let mut current = slot.borrow_mut();
                    if let Some(old) = current.as_ref()
                        && let Ok(mut registry) = CHECKOUT_WORKER.lock()
                    {
                        registry.discard_session(old.id);
                    }
                    if let Some(old) = current.as_ref()
                        && let Ok(mut registry) = TREE_WORKER.lock()
                    {
                        registry.discard_session(old.id);
                    }
                    if let Some(old) = current.as_ref()
                        && let Ok(mut registry) = NOTE_WORKER.lock()
                    {
                        registry.discard_session(old.id);
                    }
                    #[cfg(feature = "authenticated-git")]
                    if let Some(old) = current.as_ref()
                        && let Some(id) = old.controller.auth_pending
                        && let Some(token) = auth_token(old.id, id)
                        && let Ok(mut registry) = AUTH_WORKER.lock()
                    {
                        registry.cancel(token);
                    }
                    *current = Some(s);
                });
                Ok(id)
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeAction<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        index: jint,
        value: JString<'a>,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                SESSION.with(|slot| {
                    let Ok(mut current) = slot.try_borrow_mut() else{return Ok(())};
                    if let Some(s) = current.as_mut().filter(|s| s.id == session)
                        && let Some(command) = index
                            .checked_sub(s.first_action)
                            .and_then(|offset| usize::try_from(offset).ok())
                            .and_then(|i| s.commands.get(i))
                            .cloned()
                    {
                        #[cfg(feature="relay-pairing-client")]
                        if !owns_activity(env,&activity,s){ return Ok(()); }
                        let ignore_collaboration_value = (s.controller.screen.collaboration()
                            && !matches!(command, Command::Collaboration(CollaborationCommand::Save(_))))
                            || (s.controller.screen.external_coordination()
                                && !matches!(command, Command::ExternalCoordination(ExternalCoordinationCommand::Review(_))));
                        #[cfg(feature="relay-pairing-client")]
                        let value=if ignore_collaboration_value || pairing_action_without_value(s.controller.screen,&command){String::new()}else{value.try_to_string(env)?};
                        #[cfg(not(feature="relay-pairing-client"))]
                        let value=if ignore_collaboration_value {String::new()}else{value.try_to_string(env)?};
                        #[cfg(feature="relay-pairing-client")]
                        let pairing_import=matches!(command,Command::BeginPairingMetadataSelection) && s.controller.pairing_metadata_request().is_none();
                        #[cfg(feature="relay-pairing-client")]
                        let pairing_before=(s.controller.pairing_metadata_request(),s.controller.pairing_fingerprint_request(),s.controller.pairing_code_request());
                        let checkout_launch=matches!(command,Command::ConfirmCheckoutPublication)&&s.controller.checkout_pending.is_none();
                        let checkout_was_pending=s.controller.checkout_pending;
                        let launch = matches!(command, Command::BeginExport)
                            && s.controller.export_stage == 0;
                        let open =
                            matches!(command, Command::BeginImport | Command::BeginImportPath)
                                && !s.controller.import_pending;
                        let git = matches!(command, Command::BeginGitIndex(_))
                            && s.controller.git_pending.is_none();
                        let remote = matches!(command, Command::CheckRemote)
                            && s.controller.remote_pending.is_none();
                        let vault = matches!(command, Command::BeginVaultSource)
                            && s.controller.vault_pending.is_none();
                        let vault_was_pending = s.controller.vault_pending.is_some();
                        let tree = matches!(command, Command::BeginRemoteTree) && !s.controller.tree_pending;
                        let tree_was_pending = s.controller.tree_request_id;
                        let note_launch = matches!(command, Command::BeginPublicNote) && s.controller.public_note_pending.is_none();
                        let note_was_pending = s.controller.public_note_pending;
                        #[cfg(feature="authenticated-git")]
                        let auth_launch=matches!(command,Command::BeginAuthenticatedRefs)&&s.controller.auth_pending.is_none();
                        #[cfg(feature="authenticated-git")]
                        let auth_was_pending=s.controller.auth_pending;
                        s.controller.execute(command, value);
                        #[cfg(feature="relay-pairing-client")]
                        if pairing_before != (s.controller.pairing_metadata_request(),s.controller.pairing_fingerprint_request(),s.controller.pairing_code_request()) && (pairing_before.0.is_some()||pairing_before.1.is_some()||pairing_before.2.is_some()){
                            env.call_method(&activity,jni_str!("discardRelayEnrollment"),jni_sig!("()V"),&[])?.v()?;
                        }

                        if let Some(id)=checkout_was_pending&&s.controller.checkout_pending!=Some(id)&&let Ok(mut registry)=CHECKOUT_WORKER.lock(){registry.cancel(NoteWorkerToken{session,request:id});}
                        if checkout_launch&&let Some(id)=s.controller.checkout_pending{
                            let registered=s.controller.checkout_work.take().is_some_and(|work|CHECKOUT_WORKER.lock().is_ok_and(|mut r|r.register(NoteWorkerToken{session,request:id},work)));
                            if !registered{s.controller.finish_checkout_publication(id,Some(CheckoutOutcome::NotStarted));}
                        }
                        #[cfg(feature="authenticated-git")]
                        {
                            if let Some(id)=auth_was_pending && s.controller.auth_pending!=Some(id) && let Some(token)=auth_token(session,id) && let Ok(mut registry)=AUTH_WORKER.lock(){registry.cancel(token);}
                            if auth_launch && let Some(id)=s.controller.auth_pending{
                                let registered=auth_token(session,id).zip(s.controller.auth_scope()).is_some_and(|(token,scope)|AUTH_WORKER.lock().is_ok_and(|mut registry|registry.register(token,scope)));
                                if !registered{s.controller.finish_authenticated_refs(id,2,None);}
                            }
                            if auth_was_pending.is_some() && s.controller.auth_pending.is_none(){
                                env.call_method(&activity,jni_str!("discardAuthenticatedGit"),jni_sig!("()V"),&[])?.v()?;
                            }
                        }
                        // Invalidate worker storage before UI render or Java discard.
                        if let Some(id)=tree_was_pending && s.controller.tree_request_id!=Some(id) && let Ok(mut registry)=TREE_WORKER.lock(){registry.take(NoteWorkerToken{session,request:id});}
                        if tree && let Some(id)=s.controller.tree_request_id {
                            let registered=s.controller.tree_request.clone().is_some_and(|req|TREE_WORKER.lock().is_ok_and(|mut registry|registry.register(NoteWorkerToken{session,request:id},req)));
                            if !registered {s.controller.finish_typed_remote_tree(id,"",None,2);}
                        }

                        if let Some(id) = note_was_pending
                            && s.controller.public_note_pending != Some(id)
                            && let Ok(mut registry) = NOTE_WORKER.lock() {
                            registry.take(NoteWorkerToken {session, request: id});
                        }
                        if note_launch && let Some(id) = s.controller.public_note_pending {
                            let registered = s.controller.note_pick.clone().is_some_and(|pick|
                                NOTE_WORKER.lock().is_ok_and(|mut registry| registry.register(NoteWorkerToken {session,request:id}, pick)));
                            if !registered {
                                s.controller.finish_public_note(id, None, 2);
                            }
                        }
                        if let Err(error)=render(env,&activity,s){
                            if checkout_launch&&let Some(id)=s.controller.checkout_pending{if let Ok(mut registry)=CHECKOUT_WORKER.lock(){registry.cancel(NoteWorkerToken{session,request:id});}s.controller.finish_checkout_publication(id,Some(CheckoutOutcome::NotStarted));}
                            return Err(error);
                        }
                        if checkout_was_pending.is_some()&&s.controller.checkout_pending.is_none(){env.call_method(&activity,jni_str!("discardPrivateCheckout"),jni_sig!("()V"),&[])?.v()?;}
                        if checkout_launch&&let Some(id)=s.controller.checkout_pending&&let Err(error)=env.call_method(&activity,jni_str!("beginPrivateCheckout"),jni_sig!("(J)V"),&[JValue::Long(id)]).and_then(|v|v.v()){if let Ok(mut registry)=CHECKOUT_WORKER.lock(){registry.cancel(NoteWorkerToken{session,request:id});}s.controller.finish_checkout_publication(id,None);return Err(error);}
                        if note_was_pending.is_some() && s.controller.public_note_pending.is_none() {
                            env.call_method(&activity, jni_str!("discardPublicNoteFetch"), jni_sig!("()V"), &[])?.v()?;
                        }
                        if note_launch && let Some(id) = s.controller.public_note_pending && let Some(pick) = &s.controller.note_pick {
                            let repo_owner = env.new_string(&pick.request.owner)?;
                            let repo = env.new_string(&pick.request.repo)?;
                            let branch = env.new_string(&pick.request.branch)?;
                            let tip = env.new_string(&pick.request.reviewed_oid)?;
                            let path = env.new_string(&pick.path)?;
                            let blob = env.new_string(&pick.blob_id)?;
                            env.call_method(&activity, jni_str!("beginPublicNoteFetch"),
                                jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;J)V"),
                                &[JValue::Object(repo_owner.as_ref()), JValue::Object(repo.as_ref()),
                                JValue::Object(branch.as_ref()), JValue::Object(tip.as_ref()), JValue::Object(path.as_ref()), JValue::Object(blob.as_ref()), JValue::Long(id)])?.v()?;
                        }
                        if tree_was_pending.is_some() && !s.controller.tree_pending {
                            env.call_method(&activity, jni_str!("discardPublicTreeFetch"), jni_sig!("()V"), &[])?.v()?;
                        }
                        if tree && s.controller.tree_pending && let Some(id)=s.controller.tree_request_id && let Some(req) = &s.controller.tree_request {
                            let repo_owner = env.new_string(&req.owner)?;
                            let repo = env.new_string(&req.repo)?;
                            let branch = env.new_string(&req.branch)?;
                            let tip = env.new_string(&req.reviewed_oid)?;
                            env.call_method(&activity, jni_str!("beginPublicTreeFetch"), jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;J)V"),
                                &[JValue::Object(repo_owner.as_ref()), JValue::Object(repo.as_ref()), JValue::Object(branch.as_ref()), JValue::Object(tip.as_ref()),JValue::Long(id)])?.v()?;
                        }
                        if vault_was_pending && s.controller.vault_pending.is_none() {
                            env.call_method(
                                &activity,
                                jni_str!("cancelVaultSourceImport"),
                                jni_sig!("()V"),
                                &[],
                            )?
                            .v()?;
                        }
                        if vault && let Some(path) = &s.controller.vault_pending {
                            let path = env.new_string(path)?;
                            env.call_method(
                                &activity,
                                jni_str!("beginVaultSourceImport"),
                                jni_sig!("(Ljava/lang/String;)V"),
                                &[JValue::Object(path.as_ref())],
                            )?
                            .v()?;
                        }
                        if remote && let Some((owner, repo)) = &s.controller.remote_pending {
                            let owner = env.new_string(owner)?;
                            let repo = env.new_string(repo)?;
                            env.call_method(
                                &activity,
                                jni_str!("beginPublicRemoteCheck"),
                                jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
                                &[
                                    JValue::Object(owner.as_ref()),
                                    JValue::Object(repo.as_ref()),
                                ],
                            )?
                            .v()?;
                        }
                        #[cfg(feature="relay-pairing-client")]
                        if pairing_import && let Some(request)=s.controller.pairing_metadata_request(){
                            env.call_method(&activity,jni_str!("beginRelayEnrollmentImport"),jni_sig!("(J)V"),&[JValue::Long(request)])?.v()?;
                        }
                        if git && s.controller.git_pending.is_some() {
                            env.call_method(
                                &activity,
                                jni_str!("beginGitIndexImport"),
                                jni_sig!("()V"),
                                &[],
                            )?
                            .v()?;
                        }
                        if open && s.controller.import_pending {
                            env.call_method(
                                &activity,
                                jni_str!("beginMarkdownImport"),
                                jni_sig!("()V"),
                                &[],
                            )?
                            .v()?;
                        }
                        if launch && s.controller.export_stage == 1 {
                            let Some(filename) = s.controller.export_filename() else {
                                s.controller.finish_export(2);
                                render(env, &activity, s)?;
                                return Ok(());
                            };
                            let filename = env.new_string(filename)?;
                            env.call_method(
                                &activity,
                                jni_str!("beginMarkdownExport"),
                                jni_sig!("(Ljava/lang/String;)V"),
                                &[JValue::Object(filename.as_ref())],
                            )?
                            .v()?;
                        }
                    }
                    Ok(())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeFetchPublicRemote<
        'a,
    >(
        mut owner: EnvUnowned<'a>,
        _activity: JObject<'a>,
        repo_owner: JString<'a>,
        repo: JString<'a>,
    ) -> JByteArray<'a> {
        owner
            .with_env(|env| -> jni::errors::Result<JByteArray<'a>> {
                let repo_owner = repo_owner.try_to_string(env)?;
                let repo = repo.try_to_string(env)?;
                let bytes = rescue_core::git_remote::fetch_public_advertisement(&repo_owner, &repo)
                    .unwrap_or_default();
                env.byte_array_from_slice(&bytes)
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeFetchPublicNote<'a>(
        mut owner: EnvUnowned<'a>,
        _activity: JObject<'a>,
        session: jlong,
        request_id: jlong,
        repo_owner: JString<'a>,
        repo: JString<'a>,
        branch: JString<'a>,
        reviewed_oid: JString<'a>,
        path: JString<'a>,
        blob_id: JString<'a>,
    ) -> jboolean {
        owner
            .with_env(|env| -> jni::errors::Result<jboolean> {
                let owner = repo_owner.try_to_string(env)?;
                let repo = repo.try_to_string(env)?;
                let branch = branch.try_to_string(env)?;
                let tip = reviewed_oid.try_to_string(env)?;
                let path = path.try_to_string(env)?;
                let blob = blob_id.try_to_string(env)?;
                let token = NoteWorkerToken {
                    session,
                    request: request_id,
                };
                let Some(pick) = NOTE_WORKER.lock().ok().and_then(|mut registry| {
                    registry.start(token, (&owner, &repo, &branch, &tip, &path, &blob))
                }) else {
                    return Ok(false);
                };
                // Never hold the mutex during network, pack decoding or graph validation.
                let Ok(candidate) = rescue_core::git_public_snapshot::fetch_public_git_note(
                    &pick.request.owner,
                    &pick.request.repo,
                    &pick.request.branch,
                    &pick.request.reviewed_oid,
                    &pick.path,
                    &pick.blob_id,
                ) else {
                    return Ok(false);
                };
                if candidate.review().source().origin()
                    != rescue_core::git_note_review::GitNoteOrigin::PublicGitHubShallowFetch
                {
                    return Ok(false);
                }
                Ok(NOTE_WORKER
                    .lock()
                    .is_ok_and(|mut registry| registry.publish(token, candidate)))
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativePublicNoteResult<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        request_id: jlong,
        status: jint,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                let token = NoteWorkerToken {
                    session,
                    request: request_id,
                };
                let candidate = NOTE_WORKER
                    .lock()
                    .ok()
                    .and_then(|mut registry| registry.take(token));
                SESSION.with(|slot| {
                    if let Some(s) = slot.borrow_mut().as_mut().filter(|s| {
                        s.id == session
                            && s.controller.public_note_pending == Some(request_id)
                            && s.controller.screen == Screen::GitNoteWaiting
                    }) {
                        s.controller
                            .finish_public_note(request_id, candidate, status);
                        render(env, &activity, s)?;
                    }
                    Ok(())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
    #[cfg(feature = "authenticated-git")]
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeFetchAuthenticatedGit<
        'a,
    >(
        mut owner: EnvUnowned<'a>,
        _activity: JObject<'a>,
        session: jlong,
        request_id: jlong,
        repo_owner: JString<'a>,
        repo: JString<'a>,
        branch: JString<'a>,
        reviewed_oid: JString<'a>,
        purpose: jint,
        username: JByteArray<'a>,
        token_bytes: JByteArray<'a>,
    ) -> jboolean {
        use crate::credential_read::ReadScope;
        owner
            .with_env(|env| -> jni::errors::Result<jboolean> {
                // Validate exact nonsecret scope before copying credentials.
                let repo_owner = repo_owner.try_to_string(env)?;
                let repo = repo.try_to_string(env)?;
                let branch = branch.try_to_string(env)?;
                let oid = reviewed_oid.try_to_string(env)?;
                let scope = match purpose {
                    1 if branch.is_empty() && oid.is_empty() => ReadScope::refs(&repo_owner, &repo),
                    2 => ReadScope::tree(&repo_owner, &repo, &branch, &oid),
                    _ => None,
                };
                let Some(scope) = scope else {
                    return Ok(false);
                };
                run_auth_worker(env, session, request_id, scope, username, token_bytes)
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }
    #[cfg(feature = "authenticated-git")]
    fn run_auth_worker(
        env: &mut jni::Env,
        session: jlong,
        request_id: jlong,
        scope: crate::credential_read::ReadScope,
        username: JByteArray,
        token_bytes: JByteArray,
    ) -> jni::errors::Result<jboolean> {
        use crate::credential_read::credentials_from_bytes;
        use zeroize::Zeroizing;
        let Some(token) = auth_token(session, request_id) else {
            return Ok(false);
        };
        let Some(ticket) = AUTH_WORKER
            .lock()
            .ok()
            .and_then(|mut registry| registry.start(token, &scope))
        else {
            return Ok(false);
        };
        // Read both lengths before allocation or copy. Use mutable
        // zeroizing JNI-region buffers so a failed second copy also
        // clears the first. The Java task wipes its original arrays.
        let credentials = (|| {
            let u = username.len(env).ok()?;
            let t = token_bytes.len(env).ok()?;
            if u == 0 || u > 39 || t == 0 || t > 512 {
                return None;
            }
            let mut user = Zeroizing::new(vec![0i8; u]);
            let mut secret = Zeroizing::new(vec![0i8; t]);
            username.get_region(env, 0, user.as_mut_slice()).ok()?;
            token_bytes.get_region(env, 0, secret.as_mut_slice()).ok()?;
            credentials_from_bytes(
                user.iter().map(|b| *b as u8).collect(),
                secret.iter().map(|b| *b as u8).collect(),
            )
            .ok()
        })();
        // Ticket and credential own all state outside JNI/controller
        // and global registry locks. Completion carries no plaintext.
        let completion = match credentials {
            Some(credentials) => ticket.execute(credentials),
            None => ticket.reject_credentials(),
        };
        Ok(AUTH_WORKER
            .lock()
            .is_ok_and(|mut registry| registry.finish(completion)))
    }
    #[cfg(feature = "authenticated-git")]
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeFetchAuthenticatedGitNote<
        'a,
    >(
        mut owner: EnvUnowned<'a>,
        _activity: JObject<'a>,
        session: jlong,
        request_id: jlong,
        repo_owner: JString<'a>,
        repo: JString<'a>,
        branch: JString<'a>,
        reviewed_oid: JString<'a>,
        path: JString<'a>,
        blob: JString<'a>,
        username: JByteArray<'a>,
        token_bytes: JByteArray<'a>,
    ) -> jboolean {
        owner
            .with_env(|env| -> jni::errors::Result<jboolean> {
                let Some(scope) = crate::credential_read::ReadScope::note(
                    &repo_owner.try_to_string(env)?,
                    &repo.try_to_string(env)?,
                    &branch.try_to_string(env)?,
                    &reviewed_oid.try_to_string(env)?,
                    &path.try_to_string(env)?,
                    &blob.try_to_string(env)?,
                ) else {
                    return Ok(false);
                };
                run_auth_worker(env, session, request_id, scope, username, token_bytes)
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }
    #[cfg(feature = "authenticated-git")]
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeAuthenticatedGitResult<
        'a,
    >(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        request_id: jlong,
        status: jint,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                let Some(token) = auth_token(session, request_id) else {
                    return Ok(());
                };
                let outcome = AUTH_WORKER.lock().ok().and_then(|mut registry| {
                    if status == 1 {
                        let ready = registry.take(token);
                        if ready.is_none() {
                            registry.cancel(token);
                        }
                        ready
                    } else {
                        registry.cancel(token);
                        None
                    }
                });
                SESSION.with(|slot| {
                    if let Some(s) = slot.borrow_mut().as_mut().filter(|s| {
                        s.id == session
                            && s.controller.auth_pending == Some(request_id)
                            && s.controller.screen == Screen::AuthEntry
                    }) {
                        s.controller
                            .finish_authenticated_refs(request_id, status, outcome);
                        render(env, &activity, s)?;
                    }
                    Ok(())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }

    /// Java calls after clearing credential entry on Activity pause/config.
    /// Do not render while paused; the next resume renders the safe screen.
    #[cfg(feature = "authenticated-git")]
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeDiscardAuthenticatedGitState<
        'a,
    >(
        mut owner: EnvUnowned<'a>,
        _activity: JObject<'a>,
        session: jlong,
    ) {
        owner
            .with_env(|_| -> jni::errors::Result<()> {
                SESSION.with(|slot| {
                    if let Some(s) = slot.borrow_mut().as_mut().filter(|s| s.id == session) {
                        if let Some(id) = s.controller.auth_pending
                            && let Some(token) = auth_token(session, id)
                            && let Ok(mut registry) = AUTH_WORKER.lock()
                        {
                            registry.cancel(token);
                        }
                        s.controller.discard_auth_state();
                    }
                });
                Ok(())
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeFetchPublicTree<'a>(
        mut owner: EnvUnowned<'a>,
        _activity: JObject<'a>,
        session: jlong,
        request_id: jlong,
        repo_owner: JString<'a>,
        repo: JString<'a>,
        branch: JString<'a>,
        reviewed_oid: JString<'a>,
    ) -> JString<'a> {
        owner
            .with_env(|env| -> jni::errors::Result<JString<'a>> {
                let request = PublicTreeRequest {
                    owner: repo_owner.try_to_string(env)?,
                    repo: repo.try_to_string(env)?,
                    branch: branch.try_to_string(env)?,
                    reviewed_oid: reviewed_oid.try_to_string(env)?,
                };
                let token = NoteWorkerToken {
                    session,
                    request: request_id,
                };
                if !TREE_WORKER
                    .lock()
                    .is_ok_and(|mut registry| registry.start(token, &request))
                {
                    return env.new_string("");
                }
                let Ok(snapshot) = rescue_core::git_public_snapshot::fetch_public_git_snapshot(
                    &request.owner,
                    &request.repo,
                    &request.branch,
                    &request.reviewed_oid,
                ) else {
                    return env.new_string("");
                };
                let Some(report) = tree_report_from_snapshot(&snapshot, &request) else {
                    return env.new_string("");
                };
                let Ok(json) = serde_json::to_string(&report) else {
                    return env.new_string("");
                };
                if json.len() > MAX_TREE_REPORT_JSON_BYTES
                    || !TREE_WORKER
                        .lock()
                        .is_ok_and(|mut registry| registry.publish(token, snapshot))
                {
                    return env.new_string("");
                }
                env.new_string(json)
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativePublicTreeResult<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        request_id: jlong,
        json: JString<'a>,
        status: jint,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                let token = NoteWorkerToken {
                    session,
                    request: request_id,
                };
                let snapshot = TREE_WORKER
                    .lock()
                    .ok()
                    .and_then(|mut registry| registry.take(token));
                SESSION.with(|slot| {
                    if let Some(s) = slot.borrow_mut().as_mut().filter(|s| {
                        s.id == session
                            && s.controller.tree_request_id == Some(request_id)
                            && s.controller.tree_pending
                            && s.controller.screen == Screen::RemoteTreeWaiting
                    }) {
                        let json = if status == 1 {
                            json.try_to_string(env)?
                        } else {
                            String::new()
                        };
                        s.controller
                            .finish_typed_remote_tree(request_id, &json, snapshot, status);
                        render(env, &activity, s)?;
                    }
                    Ok(())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativePublicRemoteResult<
        'a,
    >(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        bytes: JByteArray<'a>,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                SESSION.with(|slot| {
                    if let Some(s) = slot
                        .borrow_mut()
                        .as_mut()
                        .filter(|s| s.id == session && s.controller.remote_pending.is_some())
                    {
                        let bytes = env.convert_byte_array(&bytes)?;
                        s.controller.finish_remote(&bytes);
                        if s.controller.screen == Screen::RemoteRefs {
                            render(env, &activity, s)?;
                        }
                    }
                    Ok(())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
    #[cfg(feature = "relay-pairing-client")]
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeImportedRelayEnrollment<
        'a,
    >(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        request: jlong,
        metadata: JByteArray<'a>,
        status: jint,
    ) {
        use rescue_core::relay_https_client::MAX_ENROLLMENT_METADATA_BYTES;
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                SESSION.with(|slot| {
                    let Ok(mut current) = slot.try_borrow_mut() else {
                        return Ok(());
                    };
                    let Some(s) = current.as_mut().filter(|s| {
                        s.id == session && s.controller.pairing_metadata_request() == Some(request)
                    }) else {
                        return Ok(());
                    };
                    if !owns_activity(env, &activity, s) {
                        return Ok(());
                    }
                    // The picker status and exact active token are checked before
                    // reading any Java array; even malformed metadata can contain secrets.
                    if status == 1 {
                        let bytes =
                            read_pairing_array(env, &metadata, 1, MAX_ENROLLMENT_METADATA_BYTES);
                        if let Some(bytes) = bytes {
                            s.controller
                                .finish_pairing_metadata_selection(request, &bytes, 1);
                        } else {
                            s.controller
                                .finish_pairing_metadata_selection(request, &[], 2);
                        }
                    } else {
                        s.controller.finish_pairing_metadata_selection(
                            request,
                            &[],
                            if status == 0 { 0 } else { 2 },
                        );
                    }
                    render_pairing(env, &activity, s)
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }

    /// Bounded region copy only; no Java String, generic action JSON, or
    /// retained raw array. Java independently wipes original buffers.
    #[cfg(feature = "relay-pairing-client")]
    fn read_pairing_array(
        env: &Env,
        array: &JByteArray,
        min: usize,
        max: usize,
    ) -> Option<zeroize::Zeroizing<Vec<u8>>> {
        use zeroize::Zeroizing;
        let len = array.len(env).ok()?;
        if !(min..=max).contains(&len) {
            return None;
        }
        let mut signed = Zeroizing::new(vec![0i8; len]);
        array.get_region(env, 0, signed.as_mut_slice()).ok()?;
        let mut unsigned = Zeroizing::new(vec![0u8; len]);
        for (destination, source) in unsigned.iter_mut().zip(signed.iter()) {
            *destination = *source as u8;
        }
        Some(unsigned)
    }

    #[cfg(feature = "relay-pairing-client")]
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeSubmitRelayFingerprint<
        'a,
    >(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        request: jlong,
        fingerprint: JByteArray<'a>,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                SESSION.with(|slot| {
                    let Ok(mut current) = slot.try_borrow_mut() else {
                        return Ok(());
                    };
                    let Some(s) = current.as_mut().filter(|s| {
                        s.id == session
                            && s.controller.pairing_fingerprint_request() == Some(request)
                    }) else {
                        return Ok(());
                    };
                    if !owns_activity(env, &activity, s) {
                        return Ok(());
                    }
                    let bytes = read_pairing_array(env, &fingerprint, 64, 64);
                    let verified = bytes.as_ref().and_then(|bytes| {
                        if bytes
                            .iter()
                            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
                            && bytes.iter().any(|b| *b != b'0')
                        {
                            std::str::from_utf8(bytes).ok()
                        } else {
                            None
                        }
                    });
                    if let Some(digest) = verified {
                        s.controller.submit_pairing_fingerprint(request, digest);
                    } else {
                        s.controller.pairing_provision_failed(request);
                    }
                    drop(bytes);
                    render_pairing(env, &activity, s)
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }

    #[cfg(feature = "relay-pairing-client")]
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeSubmitRelayCode<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        request: jlong,
        code: JByteArray<'a>,
    ) {
        use rescue_core::relay_pairing_protocol::PairingCode;
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                SESSION.with(|slot| {
                    let Ok(mut current) = slot.try_borrow_mut() else {
                        return Ok(());
                    };
                    let Some(s) = current.as_mut().filter(|s| {
                        s.id == session && s.controller.pairing_code_request() == Some(request)
                    }) else {
                        return Ok(());
                    };
                    if !owns_activity(env, &activity, s) {
                        return Ok(());
                    }
                    // Transfer the sole unsigned allocation into the core owner.
                    let typed = read_pairing_array(env, &code, 32, 32).and_then(|mut bytes| {
                        PairingCode::from_owned_bytes(std::mem::take(&mut *bytes)).ok()
                    });
                    if let Some(code) = typed {
                        s.controller.submit_pairing_code(request, code);
                    } else {
                        s.controller.pairing_provision_failed(request);
                    }
                    render_pairing(env, &activity, s)
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeImportedGitIndex<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        bytes: JByteArray<'a>,
        status: jint,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                SESSION.with(|slot| {
                    if let Some(s) = slot
                        .borrow_mut()
                        .as_mut()
                        .filter(|s| s.id == session && s.controller.git_pending.is_some())
                    {
                        let bytes = env.convert_byte_array(&bytes)?;
                        s.controller.finish_git_index(&bytes, status);
                        if s.controller.screen == Screen::GitSnapshot {
                            render(env, &activity, s)?;
                        }
                    }
                    Ok(())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeImportedVaultSource<
        'a,
    >(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        authority: JString<'a>,
        root_id: JString<'a>,
        document_id: JString<'a>,
        path: JString<'a>,
        markdown: JString<'a>,
        status: jint,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                SESSION.with(|slot| {
                    if let Some(s) = slot.borrow_mut().as_mut().filter(|s| {
                        s.id == session
                            && s.controller.screen == Screen::VaultSourceWaiting
                            && s.controller.vault_pending.is_some()
                    }) {
                        if status == 1 {
                            let authority = authority.try_to_string(env)?;
                            let root_id = root_id.try_to_string(env)?;
                            let document_id = document_id.try_to_string(env)?;
                            let path = path.try_to_string(env)?;
                            let markdown = markdown.try_to_string(env)?;
                            s.controller.finish_vault_source(
                                &authority,
                                &root_id,
                                &document_id,
                                &path,
                                &markdown,
                                status,
                            );
                        } else {
                            s.controller.finish_vault_source("", "", "", "", "", status);
                        }
                        render(env, &activity, s)?;
                    }
                    Ok(())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeImportedMarkdown<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        text: JString<'a>,
        status: jint,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                SESSION.with(|slot| {
                    if let Some(s) = slot
                        .borrow_mut()
                        .as_mut()
                        .filter(|s| s.id == session && s.controller.import_pending)
                    {
                        let text = text.try_to_string(env)?;
                        s.controller.finish_import(&text, status);
                        render(env, &activity, s)?;
                    }
                    Ok(())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeApprovedMarkdown<'a>(
        mut owner: EnvUnowned<'a>,
        _activity: JObject<'a>,
        session: jlong,
    ) -> JString<'a> {
        owner
            .with_env(|env| -> jni::errors::Result<JString<'a>> {
                SESSION.with(|slot| {
                    if let Some(s) = slot.borrow_mut().as_mut().filter(|s| s.id == session)
                        && let Some(markdown) = s.controller.approved_markdown()
                    {
                        return env.new_string(markdown);
                    }
                    Ok(JString::null())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeExportResult<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        status: jint,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                SESSION.with(|slot| {
                    if let Some(s) = slot.borrow_mut().as_mut().filter(|s| s.id == session) {
                        s.controller.finish_export(status);
                        render(env, &activity, s)?;
                    }
                    Ok(())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeRunPrivateCheckout<
        'a,
    >(
        _env: EnvUnowned<'a>,
        _activity: JObject<'a>,
        session: jlong,
        request: jlong,
    ) {
        let token = NoteWorkerToken { session, request };
        let work = CHECKOUT_WORKER.lock().ok().and_then(|mut r| r.claim(token));
        if let Some(work) = work {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work.run()))
                .unwrap_or(CheckoutOutcome::Uncertain);
            if let Ok(mut r) = CHECKOUT_WORKER.lock() {
                r.finish(token, outcome);
            }
        }
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativePrivateCheckoutResult<
        'a,
    >(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        request: jlong,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                let token = NoteWorkerToken { session, request };
                let outcome = CHECKOUT_WORKER.lock().ok().and_then(|mut r| {
                    let outcome = r.take(token);
                    if outcome.is_none() {
                        r.cancel(token);
                    }
                    outcome
                });
                SESSION.with(|slot| {
                    if let Some(s) = slot.borrow_mut().as_mut().filter(|s| {
                        s.id == session && s.controller.checkout_pending == Some(request)
                    }) {
                        s.controller.finish_checkout_publication(request, outcome);
                        render(env, &activity, s)?;
                    }
                    Ok(())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeConfiguration<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
        dark: jboolean,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                SESSION.with(|slot| {
                    let mut current = slot.borrow_mut();
                    if let Some(s) = current.as_mut().filter(|s| s.id == session) {
                        #[cfg(feature = "relay-pairing-client")]
                        {
                            if !owns_activity(env, &activity, s) {
                                return Ok(());
                            }
                            if s.controller.cancel_pairing_provisioning() {
                                env.call_method(
                                    &activity,
                                    jni_str!("discardRelayEnrollment"),
                                    jni_sig!("()V"),
                                    &[],
                                )?
                                .v()?;
                            }
                        }
                        s.controller.system_dark = dark;
                        // Configuration changes invalidate transient bridge
                        // metadata reviews and any prior save callbacks.
                        s.controller.discard_external_coordination();
                        #[cfg(feature = "relay-pairing-client")]
                        if matches!(
                            s.controller.screen,
                            Screen::RelayPairingObservation | Screen::RelayPairedCatalogReview
                        ) {
                            s.controller.close_profile_edit();
                        }
                        #[cfg(feature = "relay-catalog-client")]
                        if s.controller.screen == Screen::RelayCatalogObservation {
                            s.controller.close_profile_edit();
                        }
                        if matches!(
                            s.controller.screen,
                            Screen::ProviderRegistration
                                | Screen::BackendRelayReadiness
                                | Screen::RelayScopeRehearsal
                                | Screen::RelayConnectionReview
                                | Screen::RelayPairingReview
                                | Screen::ProviderProfileKind
                                | Screen::ProviderProfileRegistration
                                | Screen::ProviderProfileRemoval
                        ) {
                            s.controller.close_profile_edit();
                        }
                        if let Some(id) = s.controller.checkout_pending
                            && let Ok(mut registry) = CHECKOUT_WORKER.lock()
                        {
                            registry.cancel(NoteWorkerToken {
                                session,
                                request: id,
                            });
                        }
                        s.controller.discard_checkout_review();
                        #[cfg(feature = "authenticated-git")]
                        {
                            if let Some(id) = s.controller.auth_pending
                                && let Some(token) = auth_token(session, id)
                                && let Ok(mut registry) = AUTH_WORKER.lock()
                            {
                                registry.cancel(token);
                            }
                            s.controller.discard_auth_state();
                        }
                        // Do not rebuild a live input widget while rotating or
                        // changing font scale; Android handles its existing layout.
                        if !matches!(
                            s.controller.screen,
                            Screen::RemoteRefs
                                | Screen::ImportPath
                                | Screen::VaultSourcePath
                                | Screen::ReconcileLabel
                                | Screen::NewProject
                                | Screen::NewTask
                                | Screen::NewAgent
                                | Screen::RenameTask
                                | Screen::Progress
                                | Screen::CheckpointSummary
                                | Screen::CheckpointNext
                                | Screen::Memory
                                | Screen::Notes
                        ) {
                            render(env, &activity, s)?;
                        }
                    }
                    Ok(())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeBack<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
    ) -> jboolean {
        owner
            .with_env(|env| -> jni::errors::Result<jboolean> {
                SESSION.with(|slot| {
                    let mut current = slot.borrow_mut();
                    if let Some(s) = current.as_mut().filter(|s| s.id == session) {
                        #[cfg(feature = "relay-pairing-client")]
                        {
                            if !owns_activity(env, &activity, s) {
                                return Ok(false);
                            }
                            if s.controller.cancel_pairing_provisioning() {
                                env.call_method(
                                    &activity,
                                    jni_str!("discardRelayEnrollment"),
                                    jni_sig!("()V"),
                                    &[],
                                )?
                                .v()?;
                                render(env, &activity, s)?;
                                return Ok(true);
                            }
                        }
                        let checkout_was_pending = s.controller.checkout_pending;
                        let vault_was_pending = s.controller.vault_pending.is_some();
                        let tree_was_pending = s.controller.tree_request_id;
                        let note_was_pending = s.controller.public_note_pending;
                        #[cfg(feature = "authenticated-git")]
                        let auth_was_pending = s.controller.auth_pending;
                        if s.controller.back() {
                            if let Some(id) = checkout_was_pending
                                && s.controller.checkout_pending != Some(id)
                            {
                                if let Ok(mut registry) = CHECKOUT_WORKER.lock() {
                                    registry.cancel(NoteWorkerToken {
                                        session,
                                        request: id,
                                    });
                                }
                                env.call_method(
                                    &activity,
                                    jni_str!("discardPrivateCheckout"),
                                    jni_sig!("()V"),
                                    &[],
                                )?
                                .v()?;
                            }
                            #[cfg(feature = "authenticated-git")]
                            if let Some(id) = auth_was_pending
                                && s.controller.auth_pending != Some(id)
                            {
                                if let Some(token) = auth_token(session, id)
                                    && let Ok(mut registry) = AUTH_WORKER.lock()
                                {
                                    registry.cancel(token);
                                }
                                env.call_method(
                                    &activity,
                                    jni_str!("discardAuthenticatedGit"),
                                    jni_sig!("()V"),
                                    &[],
                                )?
                                .v()?;
                            }
                            if let Some(id) = tree_was_pending
                                && s.controller.tree_request_id != Some(id)
                                && let Ok(mut registry) = TREE_WORKER.lock()
                            {
                                registry.take(NoteWorkerToken {
                                    session,
                                    request: id,
                                });
                            }
                            if let Some(id) = note_was_pending
                                && s.controller.public_note_pending != Some(id)
                                && let Ok(mut registry) = NOTE_WORKER.lock()
                            {
                                registry.take(NoteWorkerToken {
                                    session,
                                    request: id,
                                });
                            }
                            render(env, &activity, s)?;
                            if note_was_pending.is_some()
                                && s.controller.public_note_pending.is_none()
                            {
                                env.call_method(
                                    &activity,
                                    jni_str!("discardPublicNoteFetch"),
                                    jni_sig!("()V"),
                                    &[],
                                )?
                                .v()?;
                            }
                            if tree_was_pending.is_some() && !s.controller.tree_pending {
                                env.call_method(
                                    &activity,
                                    jni_str!("discardPublicTreeFetch"),
                                    jni_sig!("()V"),
                                    &[],
                                )?
                                .v()?;
                            }
                            if vault_was_pending && s.controller.vault_pending.is_none() {
                                env.call_method(
                                    &activity,
                                    jni_str!("cancelVaultSourceImport"),
                                    jni_sig!("()V"),
                                    &[],
                                )?
                                .v()?;
                            }
                            return Ok(true);
                        }
                    }
                    Ok(false)
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeResume<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                SESSION.with(|slot| {
                    let mut current = slot.borrow_mut();
                    #[cfg(feature = "relay-pairing-client")]
                    {
                        let Some(s) = current.as_mut().filter(|s| s.id == session) else {
                            return Ok(());
                        };
                        if !owns_activity(env, &activity, s) {
                            return Ok(());
                        }
                        // SAF picker owns the exact pending request. Resume
                        // cannot invalidate the picker before its callback.
                        if let Some(request) = s.controller.pairing_metadata_request() {
                            let pending = env
                                .call_method(
                                    &activity,
                                    jni_str!("relayEnrollmentPending"),
                                    jni_sig!("(JJ)Z"),
                                    &[JValue::Long(session), JValue::Long(request)],
                                )
                                .and_then(|value| value.z());
                            match pending {
                                Ok(true) => return Ok(()),
                                Ok(false) => {}
                                Err(error) => {
                                    s.controller.cancel_pairing_provisioning();
                                    s.first_action =
                                        s.first_action.saturating_add(s.commands.len() as jint);
                                    s.commands.clear();
                                    return Err(error);
                                }
                            }
                        }
                        if s.controller.cancel_pairing_provisioning() {
                            env.call_method(
                                &activity,
                                jni_str!("discardRelayEnrollment"),
                                jni_sig!("()V"),
                                &[],
                            )?
                            .v()?;
                            render(env, &activity, s)?;
                            return Ok(());
                        }
                    }
                    if let Some(s) = current.as_mut().filter(|s| s.id == session)
                        && ({
                            if let Some(id) = s.controller.checkout_pending
                                && let Ok(mut registry) = CHECKOUT_WORKER.lock()
                            {
                                registry.cancel(NoteWorkerToken {
                                    session,
                                    request: id,
                                });
                            }
                            #[cfg(feature = "relay-pairing-client")]
                            if matches!(
                                s.controller.screen,
                                Screen::RelayPairingObservation | Screen::RelayPairedCatalogReview
                            ) {
                                s.controller.close_profile_edit();
                            }
                            #[cfg(feature = "relay-catalog-client")]
                            if s.controller.screen == Screen::RelayCatalogObservation {
                                s.controller.close_profile_edit();
                            }
                            if s.controller.discard_collaboration()
                                || s.controller.discard_external_coordination()
                            {
                                true
                            } else if matches!(
                                s.controller.screen,
                                Screen::ProviderRegistration
                                    | Screen::BackendRelayReadiness
                                    | Screen::RelayScopeRehearsal
                                    | Screen::RelayConnectionReview
                                    | Screen::RelayPairingReview
                                    | Screen::ProviderProfileKind
                                    | Screen::ProviderProfileRegistration
                                    | Screen::ProviderProfileRemoval
                            ) {
                                s.controller.close_profile_edit();
                                true
                            } else {
                                s.controller.discard_checkout_review()
                            }
                        } || matches!(
                            s.controller.screen,
                            Screen::Main
                                | Screen::Projects
                                | Screen::Recovery
                                | Screen::Memory
                                | Screen::SyncReadiness
                                | Screen::RemoteTreeResult
                                | Screen::ProviderReadiness
                                | Screen::Notes
                        ))
                        && !s.controller.import_pending
                    {
                        if s.controller.screen == Screen::Projects {
                            s.controller.refresh_catalog();
                        } else if s.controller.screen == Screen::ProviderReadiness {
                            s.controller.refresh_provider_profiles();
                        } else if s.controller.screen == Screen::Notes {
                            s.controller.refresh_notes();
                        } else if s.controller.screen == Screen::SyncReadiness {
                            s.controller.ui.refresh();
                            s.controller.refresh_sync_readiness();
                        } else {
                            s.controller.ui.refresh();
                            if s.controller.screen == Screen::Recovery {
                                s.controller.recovery_page = s
                                    .controller
                                    .recovery_page
                                    .min(s.controller.recovery_pages() - 1);
                            }
                        }
                        render(env, &activity, s)?;
                    }
                    Ok(())
                })
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_agentrescue_mobile_RescueActivity_nativeDestroy<'a>(
        mut owner: EnvUnowned<'a>,
        activity: JObject<'a>,
        session: jlong,
    ) {
        owner
            .with_env(|env| -> jni::errors::Result<()> {
                #[cfg(feature = "relay-pairing-client")]
                {
                    let valid = SESSION.with(|slot| {
                        slot.borrow()
                            .as_ref()
                            .is_some_and(|s| s.id == session && owns_activity(env, &activity, s))
                    });
                    if !valid {
                        return Ok(());
                    }
                }
                if let Ok(mut registry) = CHECKOUT_WORKER.lock() {
                    registry.discard_session(session);
                }
                if let Ok(mut registry) = TREE_WORKER.lock() {
                    registry.discard_session(session);
                }
                if let Ok(mut registry) = NOTE_WORKER.lock() {
                    registry.discard_session(session);
                }
                let had_note = SESSION.with(|slot| {
                    let mut current = slot.borrow_mut();
                    if let Some(s) = current.as_ref().filter(|s| s.id == session) {
                        #[cfg(feature = "authenticated-git")]
                        if let Some(id) = s.controller.auth_pending
                            && let Some(token) = auth_token(session, id)
                            && let Ok(mut registry) = AUTH_WORKER.lock()
                        {
                            registry.cancel(token);
                        }
                        let pending = s.controller.public_note_pending.is_some();
                        *current = None;
                        pending
                    } else {
                        false
                    }
                });
                // Drop Rust session ownership before Java cleanup; even a
                // Java exception cannot retain the opaque code/review.
                #[cfg(feature = "relay-pairing-client")]
                env.call_method(
                    &activity,
                    jni_str!("discardRelayEnrollment"),
                    jni_sig!("()V"),
                    &[],
                )?
                .v()?;
                if had_note {
                    env.call_method(
                        &activity,
                        jni_str!("discardPublicNoteFetch"),
                        jni_sig!("()V"),
                        &[],
                    )?
                    .v()?;
                }
                Ok(())
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn begin_vault_fixture(c: &mut Controller, path: &str) {
        command(c, Command::Screen(Screen::Notes), "");
        command(c, Command::Screen(Screen::VaultSourcePath), "");
        command(c, Command::BeginVaultSource, path);
    }

    #[test]
    fn selected_vault_copy_requires_matching_active_path_and_full_review() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        let path = "Plans/Note.md";
        let body = format!(
            "# Provider fixture\n{}\r\nMARKER \u{202e} ⟦",
            "漢字🙂".repeat(180)
        );
        begin_vault_fixture(&mut c, path);
        c.finish_vault_source(
            "com.example.documents",
            "private:root",
            "opaque:doc",
            "Plans/Other.md",
            &body,
            1,
        );
        assert_eq!(c.screen, Screen::Notes);
        assert!(c.vault_review.is_none());
        assert!(c.memory_library().list().unwrap().is_empty());
        begin_vault_fixture(&mut c, path);
        c.finish_vault_source(
            "com.example.documents",
            "private:root",
            "opaque:doc",
            path,
            &body,
            1,
        );
        assert_eq!(c.screen, Screen::VaultSourceReview);
        let review = c.vault_review.as_ref().unwrap();
        assert!(review.ranges.len() > 2);
        assert_eq!(review.review.markdown(), body);
        assert_eq!(
            review
                .ranges
                .iter()
                .map(|r| &body[r.clone()])
                .collect::<String>(),
            body
        );
        assert!(c.memory_library().list().unwrap().is_empty());
        c.execute(Command::ApproveVaultSource, String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::VaultSourceReview);
        let count = c.vault_review.as_ref().unwrap().ranges.len();
        command(&mut c, Command::VaultReviewPage(count - 1), "");
        assert_eq!(c.vault_review.as_ref().unwrap().page, 0);
        let mut rendered = String::new();
        for i in 0..count {
            if i > 0 {
                command(&mut c, Command::VaultReviewPage(i), "");
            }
            for w in c.presentation().widgets {
                if let Widget::Text(text, 6) = w {
                    rendered.push_str(&text);
                }
            }
        }
        assert_eq!(rendered, safe_context_text(&body));
        assert!(!rendered.contains('\u{202e}'));
        assert!(rendered.contains("⟦U+202E⟧"));
        assert!(rendered.contains("⟦U+000D⟧"));
        command(&mut c, Command::ApproveVaultSource, "");
        assert_eq!(c.screen, Screen::Notes);
        assert!(c.vault_review.is_none());
        let notes = c.memory_library().list().unwrap();
        assert_eq!(notes.len(), 1);
        assert!(notes[0].provider_verified);
        assert_eq!(c.memory_library().get(notes[0].id).unwrap().body, body);
        assert!(format!("{:?}", c.presentation().widgets).contains("Provider-relative"));
        command(&mut c, Command::OpenNote(notes[0].id), "");
        assert!(
            format!("{:?}", c.presentation().widgets)
                .contains("Verified provider-relative path at import")
        );
    }

    #[test]
    fn abandoned_and_invalid_vault_reads_never_import() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        let path = "Plans/Note.md";
        begin_vault_fixture(&mut c, path);
        assert!(c.back());
        assert_eq!(c.screen, Screen::Notes);
        assert!(c.vault_pending.is_none());
        c.finish_vault_source(
            "com.example.documents",
            "private:root",
            "opaque:doc",
            path,
            "OLD",
            1,
        );
        assert!(c.vault_review.is_none());
        assert!(c.memory_library().list().unwrap().is_empty());
        begin_vault_fixture(&mut c, path);
        c.finish_vault_source(
            "com.example.documents",
            "private:root",
            "opaque:doc",
            path,
            &"x".repeat(65537),
            1,
        );
        assert_eq!(c.screen, Screen::Notes);
        assert!(c.vault_review.is_none());
        begin_vault_fixture(&mut c, path);
        c.finish_vault_source(
            "com.example.documents",
            "private:root",
            "opaque:doc",
            path,
            "# Note",
            1,
        );
        assert_eq!(c.screen, Screen::VaultSourceReview);
        assert!(c.back());
        assert!(c.vault_review.is_none());
        c.execute(Command::ApproveVaultSource, String::new());
        assert!(!c.error.is_empty());
        assert!(c.memory_library().list().unwrap().is_empty());
        begin_vault_fixture(&mut c, path);
        c.finish_vault_source("", "", "", "", "", 0);
        assert_eq!(c.screen, Screen::Notes);
        assert!(c.notes_notice.contains("cancelled"));
        command(&mut c, Command::Screen(Screen::VaultSourcePath), "");
        c.execute(Command::BeginVaultSource, "../Secret.md".into());
        assert!(c.vault_pending.is_none());
        assert!(!c.error.is_empty());
    }

    fn context_task(root: &Path) -> Controller {
        let mut c = Controller::new(root, true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Context workspace");
        command(&mut c, Command::Screen(Screen::NewAgent), "");
        command(&mut c, Command::CreateAgent, "Simulator");
        command(&mut c, Command::Screen(Screen::NewTask), "");
        command(&mut c, Command::CreateTask, "Task review");
        command(&mut c, Command::Action(Action::SelectTask(0)), "");
        command(&mut c, Command::Screen(Screen::Assignment), "");
        command(&mut c, Command::AssignSelected("sim-1".into()), "");
        c
    }

    #[test]
    fn exact_context_reviews_every_page_and_discards_local_artifact() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = context_task(tmp.path());
        let project = c.project().unwrap().id().to_owned();
        let body = format!(
            "# Selected fixture\n{}\nCANARY \u{202e} ⟦",
            "漢字🙂".repeat(150)
        );
        let note = c.memory_library().import(body.as_bytes()).unwrap().0;
        c.memory_library()
            .set_project_link(note, &project, false, true)
            .unwrap();
        let unrelated = c.memory_library().import(b"# Unrelated note").unwrap().0;
        let before = c.project().unwrap().revision();
        command(&mut c, Command::OpenContext, "");
        assert!(
            !c.context_review
                .as_ref()
                .unwrap()
                .candidates
                .iter()
                .any(|n| n.id == unrelated)
        );
        c.execute(Command::SelectContextNote(unrelated), String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::SelectContextNote(note), "");
        command(&mut c, Command::PrepareContext, "");
        let review = c.context_review.as_ref().unwrap();
        assert!(review.ranges.len() > 2);
        let exact = review.preview.as_ref().unwrap().as_str().to_owned();
        let ranges = review.ranges.clone();
        let actual = ranges
            .iter()
            .map(|range| &exact[range.clone()])
            .collect::<String>();
        assert_eq!(actual, exact);
        c.execute(Command::ApproveContext, String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::ContextReview);
        command(&mut c, Command::ContextReviewPage(ranges.len() - 1), "");
        assert_eq!(c.context_review.as_ref().unwrap().review_page, 0);
        let mut rendered = String::new();
        for page in 0..ranges.len() {
            if page > 0 {
                command(&mut c, Command::ContextReviewPage(page), "");
            }
            for w in c.presentation().widgets {
                if let Widget::Text(text, 6) = w {
                    rendered.push_str(&text);
                }
            }
        }
        assert_eq!(rendered, safe_context_text(&exact));
        assert!(!rendered.contains('\u{202e}'));
        assert!(rendered.contains("⟦U+202E⟧"));
        assert!(rendered.contains("⟦U+27E6⟧"));
        assert!(
            c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::Button(_, Command::ApproveContext)))
        );
        command(&mut c, Command::ApproveContext, "");
        assert_eq!(c.screen, Screen::ContextApproved);
        assert!(c.context_review.is_none());
        assert!(!format!("{:?}", c.presentation().widgets).contains("CANARY"));
        assert_eq!(
            c.store().unwrap().load(&project).unwrap().revision(),
            before
        );
        let reopened = Controller::new(tmp.path(), true);
        assert!(reopened.context_review.is_none());
        let receipts = rescue_core::memory_context_receipt::ContextReceiptStore::new(tmp.path())
            .list_for_task(&project, "task-1")
            .unwrap();
        assert_eq!(receipts.len(), 1);
        assert_eq!(receipts[0].recipient_id(), "sim-1");
        assert_eq!(receipts[0].note_ids(), &[note]);
        assert_eq!(receipts[0].byte_count(), exact.len());
        assert!(c.back());
        command(&mut c, Command::OpenContextHistory, "");
        assert_eq!(c.screen, Screen::ContextHistory);
        let history = format!("{:?}", c.presentation().widgets);
        assert!(history.contains("Preparation #1"));
        assert!(!history.contains("CANARY"));
        assert!(c.back());
        assert!(c.context_receipts.is_empty());
    }

    #[test]
    fn context_approval_revalidates_project_and_note_association_and_cancel() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = context_task(tmp.path());
        let project = c.project().unwrap().id().to_owned();
        let note = c.memory_library().import(b"# Context note").unwrap().0;
        c.memory_library()
            .set_project_link(note, &project, false, true)
            .unwrap();
        for mode in 0..3 {
            command(&mut c, Command::OpenContext, "");
            command(&mut c, Command::SelectContextNote(note), "");
            command(&mut c, Command::PrepareContext, "");
            if mode == 0 {
                assert!(c.back());
                assert!(c.context_review.is_none());
                continue;
            }
            let page_count = c.context_review.as_ref().unwrap().ranges.len();
            for i in 1..page_count {
                command(&mut c, Command::ContextReviewPage(i), "");
            }
            if mode == 1 {
                c.memory_library()
                    .set_project_link(note, &project, true, false)
                    .unwrap();
            } else {
                let mut fresh = c.store().unwrap().load(&project).unwrap();
                let revision = fresh.revision();
                fresh.add_task("other", "Other writer").unwrap();
                c.store().unwrap().save(&fresh, Some(revision)).unwrap();
            }
            c.execute(Command::ApproveContext, String::new());
            assert!(!c.error.is_empty());
            assert_eq!(c.screen, Screen::Main);
            assert!(c.context_review.is_none());
            if mode == 1 {
                c.memory_library()
                    .set_project_link(note, &project, false, true)
                    .unwrap();
            }
        }
    }

    #[test]
    fn context_note_selection_is_explicit_and_bounded() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = context_task(tmp.path());
        let project = c.project().unwrap().id().to_owned();
        let notes = (0..9)
            .map(|i| {
                let id = c
                    .memory_library()
                    .import(format!("# Note {i}").as_bytes())
                    .unwrap()
                    .0;
                c.memory_library()
                    .set_project_link(id, &project, false, true)
                    .unwrap();
                id
            })
            .collect::<Vec<_>>();
        command(&mut c, Command::OpenContext, "");
        assert!(c.context_review.as_ref().unwrap().selected.is_empty());
        for note in notes.iter().take(8) {
            command(&mut c, Command::SelectContextNote(*note), "");
        }
        c.execute(Command::SelectContextNote(notes[8]), String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.context_review.as_ref().unwrap().selected.len(), 8);
        command(&mut c, Command::ContextSelectPage(usize::MAX), "");
        assert_eq!(c.context_review.as_ref().unwrap().selection_page, 1);
        command(&mut c, Command::SelectContextNote(notes[0]), "");
        command(&mut c, Command::SelectContextNote(notes[8]), "");
        assert_eq!(c.context_review.as_ref().unwrap().selected.len(), 8);
        assert!(c.back());
        assert!(c.context_review.is_none());
    }

    #[test]
    fn abandoned_remote_does_not_block_navigation_or_reuse_inflight_request() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::RemoteRefs), "");
        command(&mut c, Command::CheckRemote, "old/repo");
        assert!(c.back());
        assert_eq!(c.screen, Screen::Memory);
        command(&mut c, Command::Screen(Screen::RemoteRefs), "");
        c.execute(Command::CheckRemote, "new/repo".into());
        assert_ne!(c.remote_target.as_deref(), Some("new/repo"));
        c.finish_remote(b"invalid");
        assert!(c.remote_pending.is_none());
        assert!(c.remote_report.is_none());
        assert!(!c.remote_notice.contains("Unable to verify"));
        command(&mut c, Command::CheckRemote, "new/repo");
        assert_eq!(c.remote_target.as_deref(), Some("new/repo"));
    }

    #[test]
    fn abandoned_git_read_does_not_block_memory_or_accept_old_result() {
        use rescue_core::git_index::ObjectFormat;
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::GitSnapshot), "");
        command(&mut c, Command::BeginGitIndex(ObjectFormat::Sha1), "");
        assert!(c.back());
        assert_eq!(c.screen, Screen::Memory);
        command(&mut c, Command::Screen(Screen::GitSnapshot), "");
        c.execute(Command::BeginGitIndex(ObjectFormat::Sha256), String::new());
        assert_eq!(c.git_pending, Some(ObjectFormat::Sha1));
        c.finish_git_index(b"invalid", 1);
        assert!(c.git_pending.is_none());
        assert!(!c.git_notice.contains("Invalid"));
        command(&mut c, Command::BeginGitIndex(ObjectFormat::Sha256), "");
        assert_eq!(c.git_pending, Some(ObjectFormat::Sha256));
    }

    fn public_tree_fixture(c: &mut Controller) {
        command(c, Command::Screen(Screen::RemoteRefs), "");
        command(c, Command::CheckRemote, "owner/repo");
        let oid = "a".repeat(40);
        let line = format!("{oid} HEAD\0symref=HEAD:refs/heads/main object-format=sha1\n");
        let branch = format!("{oid} refs/heads/main\n");
        let advertisement = format!(
            "001e# service=git-upload-pack\n0000{:04x}{line}{:04x}{branch}0000",
            line.len() + 4,
            branch.len() + 4,
        );
        c.finish_remote(advertisement.as_bytes());
    }

    fn sample_tree_report(request: &PublicTreeRequest) -> PublicTreeReport {
        PublicTreeReport {
            version: 1,
            request: request.clone(),
            commit_id: request.reviewed_oid.clone(),
            root_tree_id: "b".repeat(40),
            entry_count: 9,
            expanded_bytes: 600,
            skipped_markdown_count: 1,
            markdown: (0..7)
                .map(|i| PublicTreeCandidate {
                    path: format!("Notes/note-{i}.md"),
                    object_id: "c".repeat(40),
                    byte_count: 32,
                })
                .collect(),
        }
    }

    fn fixture_note_pack(body: &str) -> (String, rescue_core::git_fetch::DecodedPack) {
        fixture_notes_pack(&[("Note.md", body)])
    }
    fn fixture_notes_pack(notes: &[(&str, &str)]) -> (String, rescue_core::git_fetch::DecodedPack) {
        use std::io::Write;
        use std::process::{Command as Git, Stdio};
        let dir = tempfile::tempdir().unwrap();
        let run = |args: &[&str]| {
            let output = Git::new("git")
                .current_dir(dir.path())
                .args(args)
                .env("GIT_AUTHOR_DATE", "2025-01-01T00:00:00Z")
                .env("GIT_COMMITTER_DATE", "2025-01-01T00:00:00Z")
                .output()
                .unwrap();
            assert!(output.status.success(), "git fixture command failed");
            String::from_utf8(output.stdout).unwrap()
        };
        run(&["init", "-q", "-b", "main"]);
        for (path, body) in notes {
            std::fs::write(dir.path().join(path), body).unwrap();
        }
        run(&["add", "."]);
        run(&[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-qm",
            "Fixture",
        ]);
        let oid = run(&["rev-parse", "HEAD"]).trim().to_owned();
        let refs = rescue_core::git_remote::RemoteRefs {
            head: Some(oid.clone()),
            default_branch: Some("main".into()),
            branches: std::collections::BTreeMap::from([("main".into(), oid.clone())]),
        };
        let request = rescue_core::git_fetch::prepare_branch_fetch(&refs, "main").unwrap();
        let mut upload = Git::new("git")
            .current_dir(dir.path())
            .args(["upload-pack", "--stateless-rpc", "."])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        upload
            .stdin
            .take()
            .unwrap()
            .write_all(request.as_bytes())
            .unwrap();
        let output = upload.wait_with_output().unwrap();
        assert!(output.status.success());
        let envelope =
            rescue_core::git_fetch::verify_fetch_envelope(&request, &output.stdout).unwrap();
        let pack = rescue_core::git_fetch::decode_fetch_pack(&request, &envelope).unwrap();
        (oid, pack)
    }
    fn public_note_fixture(body: &str) -> (GitNotePick, GitNoteCandidate) {
        let (oid, pack) = fixture_note_pack(body);
        let snapshot = rescue_core::git_tree::validate_wanted_tree(&pack).unwrap();
        let item = &snapshot.markdown()[0];
        let pick = GitNotePick {
            request: PublicTreeRequest {
                owner: "owner".into(),
                repo: "repo".into(),
                branch: "main".into(),
                reviewed_oid: oid,
            },
            root_tree_id: snapshot.root_tree_id().to_owned(),
            path: item.path().to_owned(),
            blob_id: item.object_id().to_owned(),
            byte_count: item.byte_count(),
        };
        let selection = rescue_core::git_note_review::GitNoteSelection {
            owner: &pick.request.owner,
            repo: &pick.request.repo,
            branch: &pick.request.branch,
            commit_id: &pick.request.reviewed_oid,
            path: &pick.path,
            blob_id: &pick.blob_id,
        };
        let candidate = GitNoteCandidate::from_local_snapshot(pack, selection).unwrap();
        assert!(pick.matches_candidate(&candidate));
        (pick, candidate)
    }

    fn show_note_fixture_tree(c: &mut Controller, pick: &GitNotePick) {
        c.tree_request = Some(pick.request.clone());
        c.tree_report = Some(PublicTreeReport {
            version: 1,
            request: pick.request.clone(),
            commit_id: pick.request.reviewed_oid.clone(),
            root_tree_id: pick.root_tree_id.clone(),
            entry_count: 1,
            expanded_bytes: pick.byte_count + 40,
            skipped_markdown_count: 0,
            markdown: vec![PublicTreeCandidate {
                path: pick.path.clone(),
                object_id: pick.blob_id.clone(),
                byte_count: pick.byte_count,
            }],
        });
        c.choose_screen(Screen::RemoteTreeResult);
    }

    #[test]
    fn note_worker_tokens_bind_scope_and_never_publish_after_cancel() {
        let (pick, candidate) = public_note_fixture("# Local test note");
        let mut registry = NoteWorkerRegistry::default();
        let old = NoteWorkerToken {
            session: 1,
            request: 1,
        };
        let next = NoteWorkerToken {
            session: 2,
            request: 2,
        };
        assert!(registry.register(old, pick.clone()));
        assert!(!registry.register(next, pick.clone()));
        assert!(
            registry
                .start(
                    old,
                    (
                        "owner",
                        "repo",
                        "main",
                        &pick.request.reviewed_oid,
                        "Different.md",
                        &pick.blob_id
                    )
                )
                .is_none()
        );
        assert!(
            registry
                .start(
                    old,
                    (
                        "owner",
                        "repo",
                        "main",
                        &pick.request.reviewed_oid,
                        &pick.path,
                        &pick.blob_id
                    )
                )
                .is_some()
        );
        assert!(
            registry
                .start(
                    old,
                    (
                        "owner",
                        "repo",
                        "main",
                        &pick.request.reviewed_oid,
                        &pick.path,
                        &pick.blob_id
                    )
                )
                .is_none()
        );
        registry.discard_session(1);
        assert!(registry.register(next, pick.clone()));
        assert!(!registry.publish(old, candidate));
        assert!(registry.take(old).is_none());
        let (second_pick, candidate) = public_note_fixture("# Local test note");
        assert_eq!(pick, second_pick);
        assert!(
            registry
                .start(
                    next,
                    (
                        "owner",
                        "repo",
                        "main",
                        &pick.request.reviewed_oid,
                        &pick.path,
                        &pick.blob_id
                    )
                )
                .is_some()
        );
        assert!(registry.publish(next, candidate));
        registry.discard_session(1);
        assert!(registry.take(old).is_none());
        assert!(registry.take(next).is_some());
        assert!(registry.take(next).is_none());
    }

    #[test]
    fn reconciliation_explicit_matching_copies_classifies_and_rejects_changed_state() {
        let root = tempfile::tempdir().unwrap();
        let mut c = Controller::new(root.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Comparison workspace");
        let project = c.project().unwrap().id().to_owned();
        let mut ids = vec![];
        for body in ["# Base", "# Local", "# Remote"] {
            let id = c
                .memory_library()
                .import_at_path(body.as_bytes(), Some("Plans/Note.md"))
                .unwrap()
                .0;
            c.memory_library()
                .set_project_link(id, &project, false, true)
                .unwrap();
            ids.push(id);
        }
        let excluded = c
            .memory_library()
            .import_at_path(b"# Other", Some("Plans/Other.md"))
            .unwrap()
            .0;
        c.memory_library()
            .set_project_link(excluded, &project, false, true)
            .unwrap();
        command(&mut c, Command::Screen(Screen::Notes), "");
        command(&mut c, Command::OpenNote(ids[0]), "");
        command(&mut c, Command::OpenReconciliation, "");
        command(&mut c, Command::ChooseReconciliationLabel, "caller-vault");
        c.execute(Command::SelectReconciliationCopy(excluded), String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::SelectReconciliationCopy(ids[0]), "");
        c.execute(Command::SelectReconciliationCopy(ids[0]), String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::SelectReconciliationCopy(ids[1]), "");
        command(&mut c, Command::SelectReconciliationCopy(ids[2]), "");
        command(&mut c, Command::ReviewReconciliation, "");
        assert_eq!(c.screen, Screen::ReconcileResult);
        assert!(format!("{:?}", c.presentation().widgets).contains("Conflict:"));
        command(&mut c, Command::RecheckReconciliation, "");
        c.memory_library()
            .set_project_link(ids[2], &project, true, false)
            .unwrap();
        c.execute(Command::RecheckReconciliation, String::new());
        assert_eq!(c.screen, Screen::Note);
        assert!(c.reconciliation.is_none());
        assert!(!c.error.is_empty());
        assert_eq!(c.memory_library().get(ids[1]).unwrap().body, "# Local");
    }

    fn open_private_export(c: &mut Controller, id: u64) {
        command(c, Command::Screen(Screen::Notes), "");
        command(c, Command::OpenNote(id), "");
        command(c, Command::ReviewPrivateNoteExport, "");
    }

    fn view_all_private_export_pages(c: &mut Controller) {
        let count = c.private_note_export.as_ref().unwrap().ranges.len();
        for page in 1..count {
            command(c, Command::PrivateNoteExportPage(page), "");
        }
    }

    #[test]
    fn private_note_export_reviews_all_exact_bytes_and_one_shot_destination() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        let body = format!(
            "# Private title\r\n{}\nCANARY \u{202e} ⟦\t\n",
            "漢字🙂".repeat(180)
        );
        let id = c
            .memory_library()
            .import_at_path(body.as_bytes(), Some("Sensitive/Private.md"))
            .unwrap()
            .0;
        open_private_export(&mut c, id);
        assert_eq!(c.screen, Screen::PrivateNoteExport);
        assert_eq!(c.export_filename(), Some(format!("note-{id}.md")));
        assert!(c.approved_markdown().is_none());
        let count = c.private_note_export.as_ref().unwrap().ranges.len();
        assert!(count > 2);
        c.execute(Command::BeginExport, String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.export_stage, 0);
        command(&mut c, Command::PrivateNoteExportPage(count - 1), "");
        assert_eq!(c.private_note_export.as_ref().unwrap().page, 0);
        let mut rendered = String::new();
        for page in 0..count {
            if page > 0 {
                command(&mut c, Command::PrivateNoteExportPage(page), "");
            }
            for w in c.presentation().widgets {
                if let Widget::Text(text, 6) = w {
                    rendered.push_str(&text);
                }
            }
        }
        assert_eq!(rendered, safe_context_text(&body));
        assert!(!rendered.contains('\u{202e}'));
        assert!(rendered.contains("⟦U+202E⟧"));
        assert!(rendered.contains("⟦U+000D⟧"));
        command(&mut c, Command::BeginExport, "");
        assert_eq!(c.export_stage, 1);
        let bytes = c.approved_markdown().unwrap();
        assert_eq!(bytes.as_bytes(), body.as_bytes());
        assert!(!bytes.contains("Sensitive/Private.md"));
        assert_eq!(c.export_stage, 2);
        assert!(c.approved_markdown().is_none());
        assert!(c.private_note_export.is_none());
        c.finish_export(1);
        assert_eq!(c.screen, Screen::Note);
        assert_eq!(c.export_stage, 0);
        assert!(
            c.private_export_notice
                .as_ref()
                .unwrap()
                .1
                .contains("saved to chosen")
        );
        assert_eq!(c.memory_library().get(id).unwrap().body, body);
    }

    #[test]
    fn private_note_export_cancel_and_stale_selection_never_authorize_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Existing workspace");
        let project = c.project().unwrap().id().to_owned();
        let id = c.memory_library().import(b"# Private note").unwrap().0;
        open_private_export(&mut c, id);
        assert!(c.back());
        assert_eq!(c.screen, Screen::Note);
        assert!(c.private_note_export.is_none());
        assert!(c.approved_markdown().is_none());

        command(&mut c, Command::ReviewPrivateNoteExport, "");
        view_all_private_export_pages(&mut c);
        command(&mut c, Command::BeginExport, "");
        c.finish_export(0);
        assert!(c.approved_markdown().is_none());
        assert!(
            c.private_export_notice
                .as_ref()
                .unwrap()
                .1
                .contains("cancelled")
        );

        command(&mut c, Command::ReviewPrivateNoteExport, "");
        view_all_private_export_pages(&mut c);
        command(&mut c, Command::BeginExport, "");
        c.memory_library()
            .set_project_link(id, &project, false, true)
            .unwrap();
        assert!(c.approved_markdown().is_none());
        assert!(c.private_note_export.is_none());
        c.finish_export(3);
        assert_eq!(c.screen, Screen::Note);
        assert!(
            c.private_export_notice
                .as_ref()
                .unwrap()
                .1
                .contains("changed")
        );
        assert!(
            c.selected_note
                .as_ref()
                .unwrap()
                .project_ids
                .contains(&project)
        );

        command(&mut c, Command::ReviewPrivateNoteExport, "");
        view_all_private_export_pages(&mut c);
        command(&mut c, Command::BeginExport, "");
        c.memory_library().remove(id).unwrap();
        assert!(c.approved_markdown().is_none());
        c.finish_export(3);
        assert_eq!(c.screen, Screen::Notes);
        assert!(c.notes_notice.contains("unavailable"));
        assert!(c.private_note_export.is_none());
    }

    #[test]
    fn private_note_export_bogus_success_never_claims_saved() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        let id = c.memory_library().import(b"# Note").unwrap().0;
        open_private_export(&mut c, id);
        view_all_private_export_pages(&mut c);
        command(&mut c, Command::BeginExport, "");
        c.finish_export(1);
        assert_eq!(c.screen, Screen::Note);
        assert!(
            c.private_export_notice
                .as_ref()
                .unwrap()
                .1
                .contains("not confirmed")
        );
        assert!(c.approved_markdown().is_none());
    }

    #[test]
    fn git_note_requires_exact_request_all_pages_and_saves_exact_private_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Existing workspace");
        let body = format!(
            "# Selected fixture\n{}\r\nPRIVATE_CANARY \u{202e} ⟦",
            "漢字🙂".repeat(160)
        );
        let (pick, candidate) = public_note_fixture(&body);
        show_note_fixture_tree(&mut c, &pick);
        c.execute(Command::BeginPublicNote, String::new());
        assert!(!c.error.is_empty());
        c.execute(Command::ReviewPublicNote("absent.md".into()), String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::ReviewPublicNote(pick.path.clone()), "");
        assert_eq!(c.screen, Screen::GitNoteRequest);
        assert!(c.public_note_pending.is_none());
        let before = format!("{:?}", c.presentation().widgets);
        assert!(
            before.contains(&pick.blob_id)
                && before.contains("owner/repo")
                && !before.contains("PRIVATE_CANARY")
        );
        command(&mut c, Command::BeginPublicNote, "");
        let id = c.public_note_pending.unwrap();
        c.finish_public_note(id + 1, None, 2);
        assert_eq!(c.public_note_pending, Some(id));
        c.finish_public_note(id, Some(candidate), 1);
        assert_eq!(c.screen, Screen::GitNoteReview);
        let count = c.git_note_review.as_ref().unwrap().ranges.len();
        assert!(count > 2);
        c.execute(Command::ApprovePublicNote, String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::GitNotePage(count - 1), "");
        assert_eq!(c.git_note_review.as_ref().unwrap().page, 0);
        let mut rendered = String::new();
        for page in 0..count {
            if page > 0 {
                command(&mut c, Command::GitNotePage(page), "");
            }
            for widget in c.presentation().widgets {
                if let Widget::Text(text, 6) = widget {
                    rendered.push_str(&text);
                }
            }
        }
        assert_eq!(rendered, safe_context_text(&body));
        assert!(!rendered.contains('\u{202e}'));
        assert!(rendered.contains("⟦U+202E⟧"));
        assert!(rendered.contains("⟦U+000D⟧"));
        command(&mut c, Command::ApprovePublicNote, "");
        assert_eq!(c.screen, Screen::GitNoteApproved);
        assert!(c.git_note_review.is_none());
        let Some(GitNoteImportResult::Saved {
            id: copy_id,
            created: true,
            origin: rescue_core::git_note_review::GitNoteOrigin::LocalSnapshot,
        }) = c.git_note_result
        else {
            panic!("expected successful private copy");
        };
        let saved = c.memory_library().get(copy_id).unwrap();
        assert_eq!(saved.body.as_bytes(), body.as_bytes());
        assert!(saved.project_ids.is_empty());
        assert!(!saved.provider_verified());
        let source = saved.git_source().unwrap();
        assert_eq!(
            source.origin(),
            rescue_core::git_note_review::GitNoteOrigin::LocalSnapshot
        );
        assert_eq!(source.blob_id(), pick.blob_id);
        assert_eq!(source.commit_id(), pick.request.reviewed_oid);
        assert_eq!(source.root_tree_id(), pick.root_tree_id);
        assert_eq!(source.path(), pick.path);
        assert!(!format!("{:?}", c.presentation().widgets).contains("PRIVATE_CANARY"));
        let reopened = Controller::new(tmp.path(), true);
        assert_eq!(reopened.memory_library().get(copy_id).unwrap().body, body);
        assert!(reopened.git_note_result.is_none());
        assert!(c.back());
        assert_eq!(c.screen, Screen::RemoteTreeResult);
        assert!(c.note_pick.is_none());

        // A new explicit retrieval and full review of the identical snapshot
        // deduplicates rather than adding another private copy.
        let (same_pick, candidate) = public_note_fixture(&body);
        assert_eq!(same_pick, pick);
        command(&mut c, Command::ReviewPublicNote(pick.path.clone()), "");
        command(&mut c, Command::BeginPublicNote, "");
        let id = c.public_note_pending.unwrap();
        c.finish_public_note(id, Some(candidate), 1);
        for page in 1..count {
            command(&mut c, Command::GitNotePage(page), "");
        }
        command(&mut c, Command::ApprovePublicNote, "");
        assert_eq!(
            c.git_note_result,
            Some(GitNoteImportResult::Saved {
                id: copy_id,
                created: false,
                origin: rescue_core::git_note_review::GitNoteOrigin::LocalSnapshot,
            })
        );
        assert_eq!(c.memory_library().list().unwrap().len(), 1);
        assert!(format!("{:?}", c.presentation().widgets).contains("already saved"));
        command(&mut c, Command::OpenImportedGitCopy, "");
        assert_eq!(c.screen, Screen::Note);
        assert!(c.git_note_result.is_none());
        assert_eq!(c.selected_note.as_ref().unwrap().id, copy_id);
        let view = format!("{:?}", c.presentation().widgets);
        assert!(view.contains("Reviewed Git snapshot source"));
        assert!(view.contains("Local Git snapshot"));
        assert!(!view.contains("Historical public GitHub depth-one snapshot"));
        assert!(view.contains(&pick.blob_id));
        assert!(!view.contains("User-entered vault path"));
        assert!(c.back());
        let notes = format!("{:?}", c.presentation().widgets);
        assert!(notes.contains("Git snapshot"));
        assert!(notes.contains("owner/repo"));
    }

    #[test]
    fn git_note_failed_import_and_stale_approval_preserve_existing_copies() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        let (pick, candidate) = public_note_fixture("# New copy");
        show_note_fixture_tree(&mut c, &pick);
        command(&mut c, Command::ReviewPublicNote(pick.path.clone()), "");
        command(&mut c, Command::BeginPublicNote, "");
        let id = c.public_note_pending.unwrap();
        c.finish_public_note(id, Some(candidate), 1);
        assert_eq!(c.screen, Screen::GitNoteReview);
        c.tree_report.as_mut().unwrap().markdown[0].byte_count += 1;
        c.execute(Command::ApprovePublicNote, String::new());
        assert!(!c.error.is_empty());
        assert!(c.git_note_review.is_none());
        assert!(c.memory_library().list().unwrap().is_empty());

        let (pick, candidate) = public_note_fixture("# New copy");
        for i in 0..rescue_core::memory_library::MAX_NOTES {
            c.memory_library()
                .import(format!("# Existing {i}").as_bytes())
                .unwrap();
        }
        show_note_fixture_tree(&mut c, &pick);
        command(&mut c, Command::ReviewPublicNote(pick.path.clone()), "");
        command(&mut c, Command::BeginPublicNote, "");
        let id = c.public_note_pending.unwrap();
        c.finish_public_note(id, Some(candidate), 1);
        command(&mut c, Command::ApprovePublicNote, "");
        assert_eq!(c.screen, Screen::GitNoteApproved);
        assert_eq!(c.git_note_result, Some(GitNoteImportResult::Failed));
        assert!(c.git_note_review.is_none());
        let view = format!("{:?}", c.presentation().widgets);
        assert!(view.contains("Private copy not confirmed"));
        assert!(!view.contains("Open saved copy"));
        let notes = c.memory_library().list().unwrap();
        assert_eq!(notes.len(), rescue_core::memory_library::MAX_NOTES);
        assert!(notes.iter().all(|n| n.git_source().is_none()));
        command(&mut c, Command::BrowseImportedNotes, "");
        assert_eq!(c.screen, Screen::Notes);
        assert!(c.git_note_result.is_none());
    }

    #[test]
    fn git_note_cancellation_and_mismatch_discard_typed_candidate() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        let (pick, candidate) = public_note_fixture("# Local copy");
        show_note_fixture_tree(&mut c, &pick);
        command(&mut c, Command::ReviewPublicNote(pick.path.clone()), "");
        command(&mut c, Command::BeginPublicNote, "");
        let id = c.public_note_pending.unwrap();
        assert!(c.back());
        c.finish_public_note(id, Some(candidate), 1);
        assert_eq!(c.screen, Screen::RemoteTreeResult);
        assert!(c.git_note_review.is_none());
        assert!(c.public_note_pending.is_none());
        let (other, candidate) = public_note_fixture("# Different local copy");
        assert_ne!(pick, other);
        command(&mut c, Command::ReviewPublicNote(pick.path.clone()), "");
        command(&mut c, Command::BeginPublicNote, "");
        let id = c.public_note_pending.unwrap();
        c.finish_public_note(id, Some(candidate), 1);
        assert_eq!(c.screen, Screen::RemoteTreeResult);
        assert!(c.git_note_review.is_none());
        assert!(!c.error.is_empty());
        assert!(c.memory_library().list().unwrap().is_empty());
    }

    #[test]
    fn tree_inspection_requires_explicit_review_and_displays_bounded_candidates() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        public_tree_fixture(&mut c);
        c.execute(Command::BeginRemoteTree, String::new());
        assert!(!c.error.is_empty());
        assert!(!c.tree_pending);
        c.execute(Command::ReviewRemoteTree("unknown".into()), String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::ReviewRemoteTree("main".into()), "");
        assert_eq!(c.screen, Screen::RemoteTreeReview);
        assert!(!c.tree_pending);
        let request = c.tree_request.as_ref().unwrap().clone();
        assert_eq!(request.reviewed_oid, "a".repeat(40));
        let review = format!("{:?}", c.presentation().widgets);
        assert!(review.contains("owner/repo"));
        assert!(review.contains("Reviewed tip:"));
        assert!(review.contains("Confirm read-only tree inspection"));
        command(&mut c, Command::BeginRemoteTree, "");
        assert!(c.tree_pending);
        let json = serde_json::to_string(&sample_tree_report(&request)).unwrap();
        c.finish_remote_tree(&json, 1);
        assert_eq!(c.screen, Screen::RemoteTreeResult);
        assert!(!c.tree_pending);
        let first = format!("{:?}", c.presentation().widgets);
        assert!(first.contains("Candidates page 1 of 2"));
        assert!(first.contains("Notes/note-0.md"));
        assert!(!first.contains("Notes/note-6.md"));
        command(&mut c, Command::RemoteTreePage(usize::MAX), "");
        let last = format!("{:?}", c.presentation().widgets);
        assert!(last.contains("Candidates page 2 of 2"));
        assert!(last.contains("Notes/note-6.md"));
        assert!(!last.contains("Next candidates"));
        assert!(c.back());
        assert_eq!(c.screen, Screen::RemoteRefs);
        assert!(c.tree_report.is_none());
        assert!(c.tree_request.is_none());
        assert!(c.remote_report.is_some());
        assert_eq!(c.draft, "owner/repo");
    }

    #[test]
    fn tree_result_rejects_stale_unknown_oversize_and_cancelled_metadata() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        public_tree_fixture(&mut c);
        for scenario in 0..6 {
            command(&mut c, Command::ReviewRemoteTree("main".into()), "");
            command(&mut c, Command::BeginRemoteTree, "");
            let mut report = sample_tree_report(c.tree_request.as_ref().unwrap());
            let mut status = 1;
            match scenario {
                0 => report.request.repo = "different".into(),
                1 => report.commit_id = "d".repeat(40),
                2 => report.markdown[0].path = "../private.md".into(),
                3 => report.markdown[1].path = report.markdown[0].path.to_owned(),
                4 => status = 2,
                _ => {}
            }
            let mut json = serde_json::to_string(&report).unwrap();
            if scenario == 5 {
                json = " ".repeat(MAX_TREE_REPORT_JSON_BYTES + 1);
            }
            c.finish_remote_tree(&json, status);
            assert_eq!(c.screen, Screen::RemoteTreeResult);
            assert!(c.tree_report.is_none());
            assert!(!c.tree_pending);
            assert!(c.back());
        }
        command(&mut c, Command::ReviewRemoteTree("main".into()), "");
        command(&mut c, Command::BeginRemoteTree, "");
        let json =
            serde_json::to_string(&sample_tree_report(c.tree_request.as_ref().unwrap())).unwrap();
        assert!(c.back());
        assert_eq!(c.screen, Screen::RemoteRefs);
        c.finish_remote_tree(&json, 1);
        assert!(c.tree_report.is_none());
        assert!(c.tree_request.is_none());
        assert_eq!(c.screen, Screen::RemoteRefs);
        command(&mut c, Command::ReviewRemoteTree("main".into()), "");
        // Simulate a changed discovery before launch.
        c.remote_report
            .as_mut()
            .unwrap()
            .branches
            .insert("main".into(), "d".repeat(40));
        c.execute(Command::BeginRemoteTree, String::new());
        assert!(!c.error.is_empty());
        assert!(!c.tree_pending);
    }

    #[test]
    fn tree_metadata_schema_rejects_body_and_bounds_candidate_counts() {
        let request = PublicTreeRequest {
            owner: "owner".into(),
            repo: "repo".into(),
            branch: "main".into(),
            reviewed_oid: "a".repeat(40),
        };
        let mut report = sample_tree_report(&request);
        report.markdown[0].path = "Notes/zero\u{200b}width.md".into();
        assert!(safe_context_text(&report.markdown[0].path).contains("⟦U+200B⟧"));
        assert!(report.matches_request(&request));
        let mut json = serde_json::to_value(&report).unwrap();
        json["markdown"][0]["body"] = serde_json::json!("unexpected blob contents");
        assert!(serde_json::from_value::<PublicTreeReport>(json).is_err());
        report.entry_count = 1;
        assert!(!report.matches_request(&request));
    }

    #[test]
    fn remote_pages_are_bounded_and_report_position() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::RemoteRefs), "");
        command(&mut c, Command::CheckRemote, "owner/repo");
        let oid = "a".repeat(40);
        let mut bytes = String::from("001e# service=git-upload-pack\n0000");
        let line = format!("{oid} HEAD\0symref=HEAD:refs/heads/branch-0 object-format=sha1\n");
        bytes.push_str(&format!("{:04x}{line}", line.len() + 4));
        for i in 0..7 {
            let line = format!("{oid} refs/heads/branch-{i}\n");
            bytes.push_str(&format!("{:04x}{line}", line.len() + 4));
        }
        bytes.push_str("0000");
        c.finish_remote(bytes.as_bytes());
        let first = format!("{:?}", c.presentation().widgets);
        assert!(first.contains("Branches page 1 of 2"));
        assert!(!first.contains("branch-6"));
        command(&mut c, Command::RemotePage(usize::MAX), "owner/repo");
        let last = format!("{:?}", c.presentation().widgets);
        assert!(last.contains("Branches page 2 of 2"));
        assert!(last.contains("branch-6"));
        assert!(!last.contains("Next branches"));
    }

    #[test]
    fn remote_ref_check_requires_explicit_public_repo_and_keeps_ephemeral_report() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::RemoteRefs), "");
        c.execute(Command::CheckRemote, "https://bad.test/x".into());
        assert!(c.remote_pending.is_none());
        command(&mut c, Command::CheckRemote, "owner/repo");
        assert_eq!(
            c.remote_pending
                .as_ref()
                .map(|(a, b)| (a.as_str(), b.as_str())),
            Some(("owner", "repo"))
        );
        let a = "a".repeat(40);
        let line = format!("{a} HEAD\0symref=HEAD:refs/heads/main object-format=sha1\n");
        let main = format!("{a} refs/heads/main\n");
        let bytes = format!(
            "001e# service=git-upload-pack\n0000{:04x}{line}{:04x}{main}0000",
            line.len() + 4,
            main.len() + 4
        );
        c.finish_remote(bytes.as_bytes());
        assert_eq!(
            c.remote_report.as_ref().unwrap().head.as_deref(),
            Some(a.as_str())
        );
        assert!(format!("{:?}", c.presentation().widgets).contains("owner/repo"));
        command(&mut c, Command::Screen(Screen::Memory), "");
        assert!(c.remote_report.is_none());
        assert!(c.remote_target.is_none());
        c.finish_remote(bytes.as_bytes());
        assert!(c.remote_report.is_none());
    }
    #[test]
    fn project_notes_are_explicitly_linked_and_filtered() {
        let root = tempfile::tempdir().unwrap();
        let mut c = Controller::new(root.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Workshop");
        let project = c.project().unwrap().id().to_owned();
        let a = c.memory_library().import(b"# First").unwrap().0;
        let b = c.memory_library().import(b"# Second").unwrap().0;
        command(&mut c, Command::Screen(Screen::Memory), "");
        command(&mut c, Command::Screen(Screen::Notes), "");
        command(&mut c, Command::OpenNote(a), "");
        command(
            &mut c,
            Command::SetProjectLink(a, project.clone(), false),
            "",
        );
        assert!(
            c.selected_note
                .as_ref()
                .unwrap()
                .project_ids
                .contains(&project)
        );
        command(&mut c, Command::Screen(Screen::Memory), "");
        command(&mut c, Command::ProjectNotes, "");
        assert_eq!(c.notes.iter().map(|n| n.id).collect::<Vec<_>>(), vec![a]);
        c.execute(Command::OpenNote(b), "".into());
        assert!(!c.error.is_empty());
        command(&mut c, Command::OpenNote(a), "");
        command(&mut c, Command::SetProjectLink(a, project, true), "");
        command(&mut c, Command::Screen(Screen::Notes), "");
        assert!(c.notes.is_empty());
        command(&mut c, Command::AllNotes, "");
        assert_eq!(c.notes.len(), 2);
        let project = c.project().unwrap().id().to_owned();
        c.memory_library()
            .set_project_link(a, &project, false, true)
            .unwrap();
        command(&mut c, Command::ProjectNotes, "");
        assert!(format!("{:?}", c.presentation().widgets).contains("Show all imported notes"));
        c.memory_library()
            .set_project_link(a, &project, true, false)
            .unwrap();
        c.execute(Command::OpenNote(a), "".into());
        assert!(c.error.contains("association changed"));
        assert!(c.notes.is_empty());
    }
    #[test]
    fn path_import_requires_valid_manual_label_and_clears_cancelled_selection() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::Notes), "");
        command(&mut c, Command::Screen(Screen::ImportPath), "");
        c.execute(Command::BeginImportPath, "../Secret.md".into());
        assert!(!c.error.is_empty());
        assert!(!c.import_pending);
        command(&mut c, Command::BeginImportPath, "Plans/Guide.md");
        assert!(c.import_pending);
        c.finish_import("", 0);
        assert!(c.import_source_path.is_none());
        command(&mut c, Command::Screen(Screen::ImportPath), "");
        command(&mut c, Command::BeginImportPath, "Plans/Guide.md");
        c.finish_import("# Guide", 1);
        let copied = c.memory_library().list().unwrap();
        assert_eq!(copied[0].source_path.as_deref(), Some("Plans/Guide.md"));
        command(&mut c, Command::OpenNote(copied[0].id), "");
        assert!(format!("{:?}", c.presentation().widgets).contains("Plans/Guide.md"));
        assert!(c.import_source_path.is_none());
    }
    #[test]
    fn git_snapshot_paginates_real_unmerged_paths_and_retains_no_index() {
        use rescue_core::git_index::ObjectFormat;
        use std::{
            io::Write,
            process::{Command as Git, Stdio},
        };
        let repo = tempfile::tempdir().unwrap();
        let run = |args: &[&str]| {
            let output = Git::new("git")
                .args(args)
                .current_dir(repo.path())
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            output.stdout
        };
        run(&["init", "-q", "--object-format=sha1"]);
        std::fs::write(repo.path().join("sample"), "content").unwrap();
        let object = String::from_utf8(run(&["hash-object", "-w", "sample"])).unwrap();
        let mut git = Git::new("git")
            .args(["update-index", "--index-info"])
            .current_dir(repo.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        for n in 0..7 {
            writeln!(
                git.stdin.as_mut().unwrap(),
                "100644 {} 2\tnote-{n}.md",
                object.trim()
            )
            .unwrap();
            writeln!(
                git.stdin.as_mut().unwrap(),
                "100644 {} 3\tnote-{n}.md",
                object.trim()
            )
            .unwrap();
        }
        drop(git.stdin.take());
        assert!(git.wait().unwrap().success());
        let index = std::fs::read(repo.path().join(".git/index")).unwrap();
        let root = tempfile::tempdir().unwrap();
        let mut c = Controller::new(root.path(), true);
        command(&mut c, Command::Screen(Screen::GitSnapshot), "");
        command(&mut c, Command::BeginGitIndex(ObjectFormat::Sha1), "");
        c.finish_git_index(&index, 1);
        assert_eq!(c.git_report.as_ref().unwrap().conflicts.len(), 7);
        let visible = format!("{:?}", c.presentation().widgets);
        assert!(visible.contains("Conflicts page 1 of 2"));
        assert!(visible.contains("note-0.md"));
        assert!(!visible.contains("note-6.md"));
        command(&mut c, Command::GitPage(1), "");
        let visible = format!("{:?}", c.presentation().widgets);
        assert!(visible.contains("Conflicts page 2 of 2"));
        assert!(visible.contains("note-6.md"));
        assert!(!visible.contains("note-0.md"));
        assert_eq!(
            std::fs::read(repo.path().join(".git/index")).unwrap(),
            index
        );
        assert!(c.back());
        assert!(c.git_report.is_none());
        let reopened = Controller::new(root.path(), true);
        assert!(reopened.git_report.is_none());
    }
    #[test]
    fn git_snapshot_is_ephemeral_and_cancel_clears_results() {
        use rescue_core::git_index::ObjectFormat;
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::GitSnapshot), "");
        command(&mut c, Command::BeginGitIndex(ObjectFormat::Sha1), "");
        assert_eq!(c.git_pending, Some(ObjectFormat::Sha1));
        command(&mut c, Command::Screen(Screen::Memory), "");
        assert_eq!(c.screen, Screen::GitSnapshot);
        c.finish_git_index(b"invalid", 1);
        assert!(c.git_report.is_none());
        assert!(c.git_notice.contains("Invalid"));
        command(&mut c, Command::BeginGitIndex(ObjectFormat::Sha256), "");
        c.finish_git_index(b"", 0);
        assert!(c.git_pending.is_none());
        assert!(c.git_notice.contains("cancelled"));
        command(&mut c, Command::Screen(Screen::Memory), "");
        assert!(c.git_report.is_none());
        assert!(c.git_notice.is_empty());
    }
    fn command(c: &mut Controller, cmd: Command, value: &str) {
        c.execute(cmd, value.into());
        assert!(c.error.is_empty(), "{}", c.error);
    }
    fn typed_tree_fixture() -> (PublicTreeRequest, TypedTreeSnapshot) {
        use rescue_core::git_fetch::{
            decode_fetch_pack, prepare_branch_fetch, verify_fetch_envelope,
        };
        let refs = rescue_core::git_remote::parse_advertisement(include_bytes!(
            "../../../rescue-core/tests/fixtures/upload-pack/advertisement.bin"
        ))
        .unwrap();
        let req = prepare_branch_fetch(&refs, "main").unwrap();
        let envelope = verify_fetch_envelope(
            &req,
            include_bytes!("../../../rescue-core/tests/fixtures/upload-pack/response.bin"),
        )
        .unwrap();
        let pack = decode_fetch_pack(&req, &envelope).unwrap();
        let request = PublicTreeRequest {
            owner: "fixture-owner".into(),
            repo: "fixture-repo".into(),
            branch: "main".into(),
            reviewed_oid: pack.wanted_commit().to_owned(),
        };
        let snapshot = TypedTreeSnapshot::from_local_snapshot(
            pack,
            &request.owner,
            &request.repo,
            &request.branch,
            &request.reviewed_oid,
        )
        .unwrap();
        (request, snapshot)
    }
    fn set_typed_tree(c: &mut Controller, request: PublicTreeRequest, snapshot: TypedTreeSnapshot) {
        c.remote_target = Some(format!("{}/{}", request.owner, request.repo));
        c.remote_report = Some(rescue_core::git_remote::RemoteRefs {
            head: Some(request.reviewed_oid.clone()),
            default_branch: Some(request.branch.clone()),
            branches: std::collections::BTreeMap::from([(
                request.branch.clone(),
                request.reviewed_oid.clone(),
            )]),
        });
        c.choose_screen(Screen::RemoteRefs);
        command(c, Command::ReviewRemoteTree(request.branch.clone()), "");
        command(c, Command::BeginRemoteTree, "");
        let id = c.tree_request_id.unwrap();
        let json = serde_json::to_string(&tree_report_from_snapshot(&snapshot, &request).unwrap())
            .unwrap();
        c.finish_typed_remote_tree(id, &json, Some(snapshot), 1);
        assert!(c.tree_snapshot.is_some());
    }

    #[cfg(all(feature = "relay-catalog-client", not(target_os = "android")))]
    static RELAY_FIXTURE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    #[cfg(all(feature = "relay-catalog-client", not(target_os = "android")))]
    #[test]
    fn typed_catalog_consent_dispatches_one_tls_fixture_and_discards_on_lifecycle() {
        let _fixture_lock = RELAY_FIXTURE_LOCK.lock().unwrap();
        use rescue_core::{
            relay_https_client::{RelayCatalogReview, RelayClientBearer, RelayEndpointReview},
            relay_protocol::{RelayRequest, RelayResponse},
        };
        use rustls::{
            ServerConfig, ServerConnection, StreamOwned,
            pki_types::{CertificateDer, PrivatePkcs8KeyDer},
        };
        use std::{
            io::{Read, Write},
            net::TcpListener,
            sync::Arc,
            time::Duration,
        };
        const CA: &[u8] = include_bytes!("../../../rescue-relay/tests/fixtures/tls/fixture-ca.der");
        const CERT: &[u8] =
            include_bytes!("../../../rescue-relay/tests/fixtures/tls/fixture-server.der");
        const KEY: &[u8] =
            include_bytes!("../../../rescue-relay/tests/fixtures/tls/fixture-server-key.der");
        const REQUEST: &str = "1234567890abcdef1234567890abcdef";
        for lifecycle in [0, 1, 2, 3] {
            let tmp = tempfile::tempdir().unwrap();
            let mut c = Controller::new(tmp.path(), true);
            command(&mut c, Command::Screen(Screen::NewProject), "");
            command(&mut c, Command::CreateProject, "Catalog fixture");
            let project = c.project().unwrap().id().to_owned();
            let baseline = c.store().unwrap().load(&project).unwrap();
            command(&mut c, Command::Screen(Screen::Settings), "");
            command(&mut c, Command::OpenProviderReadiness, "");
            command(&mut c, Command::OpenBackendRelayReadiness, "");
            command(&mut c, Command::OpenRelayConnectionReview, "");
            let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
            let address = listener.local_addr().unwrap();
            let synthetic_header = format!("Bearer {}", "a".repeat(64));
            let endpoint = RelayEndpointReview::prepare(address, "127.0.0.1", CA).unwrap();
            let echoed_bearer = endpoint.ca_digest().to_owned();
            let bad_review =
                RelayCatalogReview::prepare(endpoint, &project, REQUEST, Duration::from_secs(30))
                    .unwrap();
            assert!(
                ProvisionedRelayCatalog::from_trusted_provision(
                    bad_review,
                    RelayClientBearer::new(format!("Bearer {echoed_bearer}")).unwrap()
                )
                .is_err()
            );
            assert!(
                c.relay_connection_review
                    .as_ref()
                    .unwrap()
                    .provisioned
                    .is_none()
            );
            // Even an internally corrupted value cannot leak into widget labels,
            // accessibility strings, or an approval command (defense in depth).
            let bad_review = RelayCatalogReview::prepare(
                RelayEndpointReview::prepare(address, "127.0.0.1", CA).unwrap(),
                &project,
                REQUEST,
                Duration::from_secs(30),
            )
            .unwrap();
            c.relay_connection_review.as_mut().unwrap().provisioned =
                Some(ProvisionedRelayCatalog {
                    review: bad_review,
                    bearer: RelayClientBearer::new(format!("Bearer {echoed_bearer}")).unwrap(),
                });
            let invalid = format!("{:?}", c.presentation().widgets);
            assert!(
                !invalid.contains(&echoed_bearer)
                    && !invalid.contains("Authorize one catalog read")
            );
            c.relay_connection_review.as_mut().unwrap().provisioned = None;
            let endpoint = RelayEndpointReview::prepare(address, "127.0.0.1", CA).unwrap();
            let review =
                RelayCatalogReview::prepare(endpoint, &project, REQUEST, Duration::from_secs(30))
                    .unwrap();
            let digest = review.digest().to_owned();
            let exact_endpoint_digest = review.endpoint().digest().to_owned();
            c.relay_connection_review.as_mut().unwrap().provisioned = Some(
                ProvisionedRelayCatalog::from_trusted_provision(
                    review,
                    RelayClientBearer::new(synthetic_header.clone()).unwrap(),
                )
                .unwrap(),
            );
            let preview = c.presentation();
            let rendered = format!("{:?}", preview.widgets);
            assert!(
                rendered.contains("Authorize one catalog read")
                    && rendered.contains(&digest)
                    && rendered.contains(&project)
                    && rendered.contains(&address.to_string())
                    && rendered.contains("TLS server name: 127.0.0.1")
                    && rendered.contains(&echoed_bearer)
                    && rendered.contains(&exact_endpoint_digest)
            );
            assert!(
                !rendered.contains(&synthetic_header)
                    && !rendered.contains(&"a".repeat(64))
                    && !rendered.contains("No trusted endpoint provisioned")
            );
            // Old or altered consent digest fails closed and consumes the draft.
            c.execute(
                Command::ConfirmRelayCatalog("not-the-reviewed-digest".into()),
                String::new(),
            );
            assert!(!c.error.is_empty() && c.relay_catalog_observation.is_none());
            c.close_profile_edit();
            command(&mut c, Command::OpenBackendRelayReadiness, "");
            command(&mut c, Command::OpenRelayConnectionReview, "");
            let review = RelayCatalogReview::prepare(
                RelayEndpointReview::prepare(address, "127.0.0.1", CA).unwrap(),
                &project,
                REQUEST,
                Duration::from_secs(30),
            )
            .unwrap();
            assert_ne!(review.digest(), digest);
            let digest = review.digest().to_owned();
            c.relay_connection_review.as_mut().unwrap().provisioned = Some(
                ProvisionedRelayCatalog::from_trusted_provision(
                    review,
                    RelayClientBearer::new(synthetic_header.clone()).unwrap(),
                )
                .unwrap(),
            );
            // Nothing connects before explicit authorization.
            listener.set_nonblocking(true).unwrap();
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
            let expected_project = project.clone();
            let (received, received_rx) = std::sync::mpsc::sync_channel(1);
            let (reply, reply_rx) = std::sync::mpsc::sync_channel(1);
            let worker = std::thread::spawn(move || {
                let cfg = ServerConfig::builder_with_provider(Arc::new(
                    rustls::crypto::aws_lc_rs::default_provider(),
                ))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![CertificateDer::from(CERT.to_vec())],
                    PrivatePkcs8KeyDer::from(KEY.to_vec()).into(),
                )
                .unwrap();
                let deadline = std::time::Instant::now() + Duration::from_secs(5);
                let (socket, _) = loop {
                    match listener.accept() {
                        Ok(connection) => break connection,
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                && std::time::Instant::now() < deadline =>
                        {
                            std::thread::sleep(Duration::from_millis(10))
                        }
                        Err(e) => panic!("fixture listener did not receive reviewed request: {e}"),
                    }
                };
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                socket
                    .set_write_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut tls =
                    StreamOwned::new(ServerConnection::new(Arc::new(cfg)).unwrap(), socket);
                let mut header = Vec::new();
                while !header.ends_with(b"\r\n\r\n") && header.len() < 8192 {
                    let mut b = [0];
                    tls.read_exact(&mut b).unwrap();
                    header.push(b[0]);
                }
                let header = String::from_utf8(header).unwrap();
                assert!(header.contains(&synthetic_header));
                let len: usize = header
                    .lines()
                    .find_map(|l| l.strip_prefix("Content-Length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                assert!(len <= rescue_core::relay_protocol::MAX_RELAY_WIRE_BYTES);
                let mut body = vec![0; len];
                tls.read_exact(&mut body).unwrap();
                let RelayRequest::Catalog(request) = RelayRequest::parse(&body).unwrap() else {
                    panic!("unexpected fixture request")
                };
                assert_eq!(request.project_id(), expected_project);
                assert_eq!(request.request_id(), REQUEST);
                let body = RelayResponse::mock_catalog(&request).encode().unwrap();
                received.send(()).unwrap();
                reply_rx.recv_timeout(Duration::from_secs(3)).unwrap();
                write!(tls, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n", body.len()).unwrap();
                tls.write_all(&body).unwrap();
                tls.conn.send_close_notify();
                tls.flush().unwrap();
            });
            command(&mut c, Command::ConfirmRelayCatalog(digest.clone()), "");
            assert_eq!(c.screen, Screen::RelayCatalogObservation);
            received_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(
                c.relay_catalog_observation
                    .as_ref()
                    .unwrap()
                    .result
                    .is_none()
            );
            // The fixture has actually received the request; these lifecycle
            // paths suppress later observation, never claim remote cancellation.
            if lifecycle == 1 {
                assert!(c.back());
            } else if lifecycle == 2 {
                c.close_profile_edit(); // same helper as native resume/configuration
            } else if lifecycle == 3 {
                // An independent workspace revision change while TLS is
                // in flight invalidates the observation before result polling.
                c.store()
                    .unwrap()
                    .save(&baseline, Some(baseline.revision()))
                    .unwrap();
                c.execute(Command::RefreshRelayCatalog, String::new());
                assert!(!c.error.is_empty());
            }
            reply.send(()).unwrap();
            worker.join().unwrap();
            if lifecycle == 0 {
                for _ in 0..100 {
                    command(&mut c, Command::RefreshRelayCatalog, "");
                    if c.relay_catalog_observation
                        .as_ref()
                        .unwrap()
                        .result
                        .is_some()
                    {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                assert_eq!(
                    c.relay_catalog_observation.as_ref().unwrap().result,
                    Some(true)
                );
                assert!(
                    format!("{:?}", c.presentation().widgets)
                        .contains("Historical mock catalog response")
                );
            } else {
                assert_eq!(c.screen, Screen::ProviderReadiness);
                assert!(c.relay_catalog_observation.is_none());
                assert!(
                    !format!("{:?}", c.presentation().widgets)
                        .contains("Historical mock catalog response")
                );
            }
            // Wait for the actual worker reservation to settle before the next
            // fixture; no canceled read can transfer its response to a new one.
            for _ in 0..100 {
                if !RELAY_CATALOG_WORKER_BUSY.load(std::sync::atomic::Ordering::Acquire) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(!RELAY_CATALOG_WORKER_BUSY.load(std::sync::atomic::Ordering::Acquire));
            if lifecycle == 3 {
                assert_eq!(
                    c.store().unwrap().load(&project).unwrap().revision(),
                    baseline.revision() + 1
                );
                c.ui.refresh();
            } else {
                assert_eq!(c.store().unwrap().load(&project).unwrap(), baseline);
            }
            c.close_profile_edit();
            assert!(c.relay_catalog_observation.is_none() && c.relay_connection_review.is_none());
            c.execute(Command::RefreshRelayCatalog, String::new());
            assert!(!c.error.is_empty());
            command(&mut c, Command::OpenBackendRelayReadiness, "");
            command(&mut c, Command::OpenRelayConnectionReview, "");
            c.execute(Command::ConfirmRelayCatalog(digest), String::new());
            assert!(!c.error.is_empty() && c.relay_catalog_observation.is_none());
        }
    }

    #[cfg(feature = "relay-pairing-client")]
    fn pairing_action_snapshot(c: &Controller) -> String {
        let view = c.presentation();
        // Serialize the controller-visible destination, labels and commands
        // only. The real renderer passes dedicated widgets by request token;
        // no opaque stage or secret value is serializable here.
        serde_json::json!({
            "title": view.title,
            "destination": c.destination_key(),
            "widgets": format!("{:?}", view.widgets),
        })
        .to_string()
    }

    #[cfg(feature = "relay-catalog-client")]
    #[test]
    fn relay_reachability_labels_distinguish_loopback_rfc1918_and_other_addresses() {
        for address in ["127.0.0.1:9443", "127.12.34.56:9443"] {
            let (title, detail) = relay_endpoint_reachability(address.parse().unwrap());
            assert!(
                title.contains("Loopback")
                    && detail.contains("this phone")
                    && detail.contains("cannot reach a separate host")
            );
        }
        for address in [
            "10.0.0.1:9443",
            "10.255.255.254:9443",
            "172.16.0.1:9443",
            "172.31.255.254:9443",
            "192.168.0.1:9443",
            "192.168.255.254:9443",
        ] {
            let (title, detail) = relay_endpoint_reachability(address.parse().unwrap());
            assert!(
                title.contains("RFC1918")
                    && detail.contains("same trusted private network")
                    && detail.contains("exact phone peer")
                    && detail.contains("Reachability is not guaranteed")
            );
        }
        for address in [
            "172.15.0.1:9443",
            "172.32.0.1:9443",
            "100.64.0.1:9443",
            "169.254.1.1:9443",
            "192.0.2.1:9443",
            "[::1]:9443",
            "[fd00::1]:9443",
        ] {
            let (title, detail) = relay_endpoint_reachability(address.parse().unwrap());
            assert!(
                title.contains("Outside") && detail.contains("no public service is authorized")
            );
        }
    }

    #[cfg(feature = "relay-pairing-client")]
    #[test]
    fn pairing_stage_identity_and_expiry_are_fail_closed() {
        use rescue_core::{
            relay_https_client::{
                NativePairingStaging, RelayEndpointReview, RelayEnrollmentMetadata,
            },
            relay_pairing_protocol::PairingCode,
        };
        use std::time::{Duration, Instant};
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Pairing guards fixture");
        let project = c.project().unwrap().id().to_owned();
        let baseline = c.store().unwrap().load(&project).unwrap();
        command(&mut c, Command::Screen(Screen::Settings), "");
        command(&mut c, Command::OpenProviderReadiness, "");
        let ca = include_bytes!("../../../rescue-relay/tests/fixtures/tls/fixture-ca.der");
        let address = "127.0.0.1:9443".parse().unwrap();
        let metadata = RelayEnrollmentMetadata::new(address, "127.0.0.1", ca, &project)
            .unwrap()
            .encode()
            .unwrap();
        let fingerprint = RelayEndpointReview::prepare(address, "127.0.0.1", ca)
            .unwrap()
            .digest()
            .to_owned();
        let code = || PairingCode::from_transfer("f".repeat(32)).unwrap();
        fn open(c: &mut Controller) -> i64 {
            command(c, Command::OpenBackendRelayReadiness, "");
            command(c, Command::OpenRelayPairingReview, "");
            command(c, Command::BeginPairingMetadataSelection, "");
            c.pairing_metadata_request().unwrap()
        }
        let pick = open(&mut c);
        let old_destination = c.destination_key();
        c.submit_pairing_fingerprint(pick, &fingerprint);
        c.submit_pairing_code(pick, code());
        assert_eq!(c.pairing_metadata_request(), Some(pick));
        assert!(c.back());
        let pick = open(&mut c);
        assert_ne!(
            c.destination_key(),
            old_destination,
            "fresh same-screen picker must have distinct mount identity"
        );
        if let Some(PairingProvisionState::Metadata { deadline, .. }) = c.pairing_provision.as_mut()
        {
            *deadline = Instant::now();
        }
        assert!(format!("{:?}", c.presentation().widgets).contains("expired"));
        c.finish_pairing_metadata_selection(pick, &metadata, 1);
        assert!(c.pairing_provision.is_none() && !c.error.is_empty());
        let pick = open(&mut c);
        c.finish_pairing_metadata_selection(pick, &metadata, 1);
        let finger = c.pairing_fingerprint_request().unwrap();
        c.finish_pairing_metadata_selection(pick, &metadata, 2);
        c.submit_pairing_code(finger, code()); // same token, wrong stage
        assert_eq!(c.pairing_fingerprint_request(), Some(finger));
        if let Some(PairingProvisionState::Fingerprint { deadline, .. }) =
            c.pairing_provision.as_mut()
        {
            *deadline = Instant::now();
        }
        assert!(
            !c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::PairingFingerprintField { .. }))
        );
        c.submit_pairing_fingerprint(finger, &fingerprint);
        assert!(c.pairing_provision.is_none() && !c.error.is_empty());
        let pick = open(&mut c);
        c.finish_pairing_metadata_selection(pick, &metadata, 1);
        let finger = c.pairing_fingerprint_request().unwrap();
        c.submit_pairing_fingerprint(finger, &fingerprint);
        let code_token = c.pairing_code_request().unwrap();
        c.submit_pairing_fingerprint(code_token, &fingerprint);
        assert_eq!(c.pairing_code_request(), Some(code_token));
        let short = NativePairingStaging::review(
            &metadata,
            &fingerprint,
            &project,
            Duration::from_millis(250),
        )
        .unwrap();
        c.pairing_provision = Some(PairingProvisionState::Code {
            request: code_token,
            staging: Box::new(short),
        });
        std::thread::sleep(Duration::from_millis(300));
        assert!(
            !c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::PairingCodeField { .. }))
        );
        c.submit_pairing_code(code_token, code());
        assert!(c.pairing_provision.is_none() && c.relay_pairing_observation.is_none());
        let pick = open(&mut c);
        c.finish_pairing_metadata_selection(pick, &metadata, 1);
        let finger = c.pairing_fingerprint_request().unwrap();
        c.submit_pairing_fingerprint(finger, &fingerprint);
        let token = c.pairing_code_request().unwrap();
        let replacement = tempfile::tempdir().unwrap();
        let old_root = c.root.clone();
        c.root = replacement.path().to_owned();
        c.submit_pairing_code(token, code());
        assert!(
            c.pairing_provision.is_none()
                && c.relay_pairing_review.is_none()
                && !c.error.is_empty()
        );
        c.root = old_root;
        assert_eq!(c.store().unwrap().load(&project).unwrap(), baseline);
    }

    #[cfg(feature = "relay-pairing-client")]
    #[test]
    fn production_pairing_provisioning_requires_independent_fingerprint_and_opaque_code() {
        use rescue_core::{
            relay_https_client::{RelayEndpointReview, RelayEnrollmentMetadata},
            relay_pairing_protocol::PairingCode,
        };
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Provision fixture");
        let project = c.project().unwrap().id().to_owned();
        let baseline = c.store().unwrap().load(&project).unwrap();
        command(&mut c, Command::Screen(Screen::Settings), "");
        command(&mut c, Command::OpenProviderReadiness, "");
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        command(&mut c, Command::OpenRelayPairingReview, "");
        let ca = include_bytes!("../../../rescue-relay/tests/fixtures/tls/fixture-ca.der");
        let addr = "127.0.0.1:9443".parse().unwrap();
        let metadata = RelayEnrollmentMetadata::new(addr, "127.0.0.1", ca, &project)
            .unwrap()
            .encode()
            .unwrap();
        let fingerprint = RelayEndpointReview::prepare(addr, "127.0.0.1", ca)
            .unwrap()
            .digest()
            .to_owned();
        command(&mut c, Command::BeginPairingMetadataSelection, "");
        let pick = c.pairing_metadata_request().unwrap();
        let mut snapshots = vec![pairing_action_snapshot(&c)];
        c.finish_pairing_metadata_selection(pick + 1, &metadata, 1);
        assert_eq!(c.pairing_metadata_request(), Some(pick));
        c.finish_pairing_metadata_selection(pick, &metadata, 1);
        let finger = c.pairing_fingerprint_request().unwrap();
        snapshots.push(pairing_action_snapshot(&c));
        assert_ne!(pick, finger);
        assert!(c.presentation().widgets.iter().any(
            |w| matches!(w,Widget::PairingFingerprintField{request_id} if *request_id==finger)
        ));
        c.submit_pairing_fingerprint(finger + 1, &fingerprint);
        assert_eq!(c.pairing_fingerprint_request(), Some(finger));
        c.submit_pairing_fingerprint(finger, &fingerprint);
        let code = c.pairing_code_request().unwrap();
        snapshots.push(pairing_action_snapshot(&c));
        assert!(snapshots.iter().all(|s| !s.contains(&fingerprint)
            && !s.contains(&"f".repeat(32))
            && !s.contains("ca_der_hex")));
        assert_ne!(finger, code);
        assert!(
            c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w,Widget::PairingCodeField{request_id} if *request_id==code))
        );
        c.submit_pairing_code(code, PairingCode::from_transfer("f".repeat(32)).unwrap());
        assert_eq!(c.screen, Screen::RelayPairingReview);
        let rendered = pairing_action_snapshot(&c);
        assert!(
            rendered.contains("Authorize one pairing request")
                && rendered.contains(&fingerprint)
                && !rendered.contains(&"f".repeat(32))
                && !rendered.contains("ca_der_hex")
        );
        assert!(c.relay_pairing_observation.is_none());
        assert!(c.pairing_code_request().is_none());
        assert!(c.back());
        assert_eq!(c.store().unwrap().load(&project).unwrap(), baseline);
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        command(&mut c, Command::OpenRelayPairingReview, "");
        command(&mut c, Command::BeginPairingMetadataSelection, "");
        let new_pick = c.pairing_metadata_request().unwrap();
        assert_ne!(new_pick, pick);
        c.finish_pairing_metadata_selection(pick, &metadata, 1); // stale callback
        assert_eq!(c.pairing_metadata_request(), Some(new_pick));
        c.finish_pairing_metadata_selection(new_pick, &metadata, 1);
        let fresh_fingerprint = c.pairing_fingerprint_request().unwrap();
        c.submit_pairing_fingerprint(fresh_fingerprint, &fingerprint);
        let fresh_code = c.pairing_code_request().unwrap();
        assert!(c.cancel_pairing_provisioning()); // native lifecycle helper
        c.submit_pairing_code(
            fresh_code,
            PairingCode::from_transfer("f".repeat(32)).unwrap(),
        );
        assert!(
            c.pairing_provision.is_none()
                && c.relay_pairing_review.is_none()
                && c.relay_pairing_observation.is_none()
        );
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        command(&mut c, Command::OpenRelayPairingReview, "");
        command(&mut c, Command::BeginPairingMetadataSelection, "");
        let pick = c.pairing_metadata_request().unwrap();
        c.store()
            .unwrap()
            .save(&baseline, Some(baseline.revision()))
            .unwrap();
        c.finish_pairing_metadata_selection(pick, &metadata, 1);
        assert!(c.pairing_provision.is_none() && !c.error.is_empty());
    }

    #[cfg(feature = "relay-pairing-client")]
    #[test]
    fn native_picker_denies_outside_scope_before_fingerprint_or_code_entry() {
        use rescue_core::relay_https_client::{RelayEndpointReview, RelayEnrollmentMetadata};
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Private scope fixture");
        let project = c.project().unwrap().id().to_owned();
        let baseline = c.store().unwrap().load(&project).unwrap();
        command(&mut c, Command::Screen(Screen::Settings), "");
        command(&mut c, Command::OpenProviderReadiness, "");
        let ca = include_bytes!("../../../rescue-relay/tests/fixtures/tls/fixture-ca.der");
        for (address, name) in [
            ("192.0.2.22:9", "192.0.2.22"),
            ("100.64.1.22:9", "100.64.1.22"),
            ("169.254.169.254:9", "169.254.169.254"),
            ("127.0.0.2:9", "127.0.0.2"),
            ("192.168.1.0:9", "192.168.1.0"),
            ("192.168.1.255:9", "192.168.1.255"),
            ("127.0.0.1:9", "localhost"),
            ("192.168.1.22:9", "192.168.1.23"),
            ("[::1]:9", "::1"),
        ] {
            let address = address.parse().unwrap();
            // Generic metadata remains valid but the native picker path
            // must discard it before mounting a credential field.
            let endpoint = RelayEndpointReview::prepare(address, name, ca).unwrap();
            let metadata = RelayEnrollmentMetadata::new(address, name, ca, &project)
                .unwrap()
                .encode()
                .unwrap();
            command(&mut c, Command::OpenBackendRelayReadiness, "");
            command(&mut c, Command::OpenRelayPairingReview, "");
            let initial = pairing_action_snapshot(&c);
            assert!(
                initial.contains(&format!("Current project ID: {project}"))
                    && initial.contains("before they prepare the invitation")
                    && !initial.contains(endpoint.digest())
                    && !initial.contains("ca_der_hex")
            );
            assert!(!c.presentation().widgets.iter().any(|w| matches!(
                w,
                Widget::PairingFingerprintField { .. } | Widget::PairingCodeField { .. }
            )));
            assert!(c.relay_pairing_observation.is_none());
            command(&mut c, Command::BeginPairingMetadataSelection, "");
            let token = c.pairing_metadata_request().unwrap();
            c.finish_pairing_metadata_selection(token, &metadata, 1);
            assert!(
                c.pairing_provision.is_none()
                    && c.relay_pairing_review.is_none()
                    && c.relay_pairing_observation.is_none()
            );
            assert!(!c.error.is_empty());
            let snapshot = pairing_action_snapshot(&c);
            assert!(
                !snapshot.contains(endpoint.digest()) && !snapshot.contains(&address.to_string())
            );
            assert!(!c.presentation().widgets.iter().any(|w| matches!(
                w,
                Widget::PairingFingerprintField { .. } | Widget::PairingCodeField { .. }
            )));
        }
        assert_eq!(c.store().unwrap().load(&project).unwrap(), baseline);
    }

    #[cfg(feature = "relay-pairing-client")]
    #[test]
    fn enrollment_code_echo_in_certificate_never_reaches_final_review() {
        use rescue_core::{
            relay_https_client::{RelayEndpointReview, RelayEnrollmentMetadata},
            relay_pairing_protocol::PairingCode,
        };
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Echo fixture");
        let project = c.project().unwrap().id().to_owned();
        command(&mut c, Command::Screen(Screen::Settings), "");
        command(&mut c, Command::OpenProviderReadiness, "");
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        command(&mut c, Command::OpenRelayPairingReview, "");
        let ca = include_bytes!("../../../rescue-relay/tests/fixtures/tls/fixture-ca.der");
        let address = "127.0.0.1:9443".parse().unwrap();
        let metadata = RelayEnrollmentMetadata::new(address, "127.0.0.1", ca, &project)
            .unwrap()
            .encode()
            .unwrap();
        let fingerprint = RelayEndpointReview::prepare(address, "127.0.0.1", ca)
            .unwrap()
            .digest()
            .to_owned();
        let wire: serde_json::Value = serde_json::from_slice(&metadata).unwrap();
        let code = &wire["ca_der_hex"].as_str().unwrap()[1..33]; // unaligned encoded echo
        command(&mut c, Command::BeginPairingMetadataSelection, "");
        let request = c.pairing_metadata_request().unwrap();
        c.finish_pairing_metadata_selection(request, &metadata, 1);
        assert!(!pairing_action_snapshot(&c).contains(code));
        let request = c.pairing_fingerprint_request().unwrap();
        c.submit_pairing_fingerprint(request, &fingerprint);
        assert!(!pairing_action_snapshot(&c).contains(code));
        let request = c.pairing_code_request().unwrap();
        c.submit_pairing_code(
            request,
            PairingCode::from_transfer(code.to_owned()).unwrap(),
        );
        assert!(
            c.relay_pairing_review.is_none()
                && c.relay_pairing_observation.is_none()
                && !c.error.is_empty()
        );
        assert!(!pairing_action_snapshot(&c).contains(code));
    }

    #[cfg(all(
        feature = "relay-pairing-client",
        any(target_os = "linux", target_os = "macos")
    ))]
    #[test]
    fn actual_operator_route_pairs_and_reads_only_after_separate_controller_consent() {
        let _fixture_lock = RELAY_FIXTURE_LOCK.lock().unwrap();
        use rescue_core::{
            relay_enrollment_journal::{EnrollmentAction, EnrollmentObservation},
            relay_https_client::RelayEnrollmentMetadata,
            relay_pairing_protocol::PairingCode,
        };
        use rescue_relay::{OperatorTlsRelay, ServeOutcome};
        use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
        use std::{os::unix::fs::PermissionsExt, time::Duration};
        const CA: &[u8] = include_bytes!("../../../rescue-relay/tests/fixtures/tls/fixture-ca.der");
        const CERT: &[u8] =
            include_bytes!("../../../rescue-relay/tests/fixtures/tls/fixture-server.der");
        const KEY: &[u8] =
            include_bytes!("../../../rescue-relay/tests/fixtures/tls/fixture-server-key.der");
        let operator_root = tempfile::tempdir().unwrap();
        std::fs::set_permissions(operator_root.path(), std::fs::Permissions::from_mode(0o700))
            .unwrap();
        let operator = OperatorTlsRelay::bind(
            operator_root.path(),
            CA,
            vec![CertificateDer::from(CERT.to_vec())],
            PrivatePkcs8KeyDer::from(KEY.to_vec()).into(),
        )
        .unwrap();
        let client_root = tempfile::tempdir().unwrap();
        let mut c = Controller::new(client_root.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Operator pairing fixture");
        let project = c.project().unwrap().id().to_owned();
        let baseline = c.store().unwrap().load(&project).unwrap();
        command(&mut c, Command::Screen(Screen::Settings), "");
        command(&mut c, Command::OpenProviderReadiness, "");
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        command(&mut c, Command::OpenRelayPairingReview, "");
        let metadata =
            RelayEnrollmentMetadata::new(operator.local_addr().unwrap(), "127.0.0.1", CA, &project)
                .unwrap()
                .encode()
                .unwrap();
        // Trusted operator supplied fingerprint separately from untrusted metadata.
        let digest = operator.endpoint_digest().to_owned();
        command(&mut c, Command::BeginPairingMetadataSelection, "");
        let pick = c.pairing_metadata_request().unwrap();
        c.finish_pairing_metadata_selection(pick, &metadata, 1);
        let fingerprint_request = c.pairing_fingerprint_request().unwrap();
        c.submit_pairing_fingerprint(fingerprint_request, "wrong");
        assert!(!c.error.is_empty() && c.pairing_provision.is_none());
        assert!(operator.enrollment_history().unwrap().is_empty());
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        command(&mut c, Command::OpenRelayPairingReview, "");
        command(&mut c, Command::BeginPairingMetadataSelection, "");
        let pick = c.pairing_metadata_request().unwrap();
        c.finish_pairing_metadata_selection(pick, &metadata, 1);
        let fingerprint_request = c.pairing_fingerprint_request().unwrap();
        c.submit_pairing_fingerprint(fingerprint_request, &digest);
        let code_request = c.pairing_code_request().unwrap();
        let issued = operator
            .issue_pairing(&project, &digest, Duration::from_secs(60))
            .unwrap();
        let (code, _cancel) = issued.into_parts();
        // Test-only operator code transfer to prove no UI/file echo, then
        // production controller consumes opaque code ownership.
        let transfer = code.into_transfer();
        let secret = transfer.as_str();
        c.submit_pairing_code(
            code_request,
            PairingCode::from_transfer(secret.to_owned()).unwrap(),
        );
        assert_eq!(c.screen, Screen::RelayPairingReview);
        let approval = c
            .relay_pairing_review
            .as_ref()
            .unwrap()
            .review
            .as_ref()
            .unwrap()
            .digest()
            .to_owned();
        let preview = format!("{:?}", c.presentation().widgets);
        assert!(preview.contains("Authorize one pairing request") && !preview.contains(secret));
        assert_eq!(operator.enrollment_history().unwrap().len(), 1);
        let revocation = std::thread::scope(|scope| {
            let server = scope.spawn(|| operator.serve_once().unwrap());
            command(&mut c, Command::ConfirmRelayPairing(approval), "");
            let observation = server.join().unwrap();
            assert_eq!(observation.outcome(), ServeOutcome::Handled);
            observation.into_revocation().unwrap()
        });
        for _ in 0..100 {
            command(&mut c, Command::RefreshRelayPairing, "");
            if c.relay_pairing_observation
                .as_ref()
                .unwrap()
                .lease
                .is_some()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let paired = format!("{:?}", c.presentation().widgets);
        assert!(paired.contains("No catalog request has been sent") && !paired.contains(secret));
        let history = operator.enrollment_history().unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[1].action(), EnrollmentAction::Redeem);
        assert_eq!(
            history[1].observation(),
            EnrollmentObservation::LocalActionObserved
        );
        command(&mut c, Command::ReviewPairedCatalog, "");
        let catalog_digest = c
            .paired_catalog_review
            .as_ref()
            .unwrap()
            .digest()
            .to_owned();
        assert!(format!("{:?}", c.presentation().widgets).contains("Authorize one catalog read"));
        std::thread::scope(|scope| {
            let server = scope.spawn(|| operator.serve_once().unwrap());
            command(&mut c, Command::ConfirmPairedCatalog(catalog_digest), "");
            let response = server.join().unwrap();
            assert_eq!(response.outcome(), ServeOutcome::Handled);
            assert!(response.into_revocation().is_none());
        });
        for _ in 0..100 {
            command(&mut c, Command::RefreshRelayCatalog, "");
            if c.relay_catalog_observation
                .as_ref()
                .unwrap()
                .result
                .is_some()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            c.relay_catalog_observation.as_ref().unwrap().result,
            Some(true)
        );
        assert!(
            format!("{:?}", c.presentation().widgets).contains("Historical mock catalog response")
        );
        assert!(c.back());
        assert!(
            c.relay_pairing_observation.is_none()
                && c.paired_catalog_review.is_none()
                && c.relay_catalog_observation.is_none()
        );
        assert_eq!(operator.enrollment_history().unwrap().len(), 2); // local discard is not remote revoke
        operator.revoke_session(revocation).unwrap();
        let revoked = operator.enrollment_history().unwrap();
        assert_eq!(revoked.last().unwrap().action(), EnrollmentAction::Revoke);
        assert_eq!(
            revoked.last().unwrap().observation(),
            EnrollmentObservation::LocalActionObserved
        );
        assert_eq!(c.store().unwrap().load(&project).unwrap(), baseline);
        // Neither the client workspace nor private operator journal stores the code.
        for root in [client_root.path(), operator_root.path()] {
            fn assert_no_secret(root: &std::path::Path, secret: &str) {
                for entry in std::fs::read_dir(root).unwrap() {
                    let entry = entry.unwrap();
                    if entry.file_type().unwrap().is_dir() {
                        assert_no_secret(&entry.path(), secret);
                    } else if entry.file_type().unwrap().is_file() {
                        let bytes = std::fs::read(entry.path()).unwrap();
                        assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()));
                    }
                }
            }
            assert_no_secret(root, secret);
        }
    }

    #[cfg(all(feature = "relay-pairing-client", not(target_os = "android")))]
    #[test]
    fn actual_tls_pairing_requires_separate_catalog_consent_and_discards_local_lease() {
        let _fixture_lock = RELAY_FIXTURE_LOCK.lock().unwrap();
        use rescue_core::{
            relay_https_client::{RelayEndpointReview, RelayEnrollmentConfig},
            relay_pairing_protocol::{PairingCode, PairingRequest, PairingResponse},
            relay_protocol::{RelayRequest, RelayResponse},
        };
        use rustls::{
            ServerConfig, ServerConnection, StreamOwned,
            pki_types::{CertificateDer, PrivatePkcs8KeyDer},
        };
        use std::{
            io::{Read, Write},
            net::{TcpListener, TcpStream},
            sync::Arc,
            time::{Duration, Instant},
        };
        const CA: &[u8] = include_bytes!("../../../rescue-relay/tests/fixtures/tls/fixture-ca.der");
        const CERT: &[u8] =
            include_bytes!("../../../rescue-relay/tests/fixtures/tls/fixture-server.der");
        const KEY: &[u8] =
            include_bytes!("../../../rescue-relay/tests/fixtures/tls/fixture-server-key.der");
        fn accept(listener: &TcpListener) -> TcpStream {
            let end = Instant::now() + Duration::from_secs(5);
            loop {
                match listener.accept() {
                    Ok((socket, _)) => {
                        socket.set_nonblocking(false).unwrap();
                        socket
                            .set_read_timeout(Some(Duration::from_secs(3)))
                            .unwrap();
                        socket
                            .set_write_timeout(Some(Duration::from_secs(3)))
                            .unwrap();
                        return socket;
                    }
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < end =>
                    {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    Err(_) => panic!("fixture did not receive reviewed request"),
                }
            }
        }
        fn read_request(tls: &mut StreamOwned<ServerConnection, TcpStream>) -> (String, Vec<u8>) {
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") && head.len() < 8192 {
                let mut byte = [0];
                tls.read_exact(&mut byte).unwrap();
                head.push(byte[0]);
            }
            let head = String::from_utf8(head).unwrap();
            let len: usize = head
                .lines()
                .find_map(|l| l.strip_prefix("Content-Length: "))
                .unwrap()
                .parse()
                .unwrap();
            assert!(len <= rescue_core::relay_protocol::MAX_RELAY_WIRE_BYTES);
            let mut body = vec![0; len];
            tls.read_exact(&mut body).unwrap();
            (head, body)
        }
        fn reply(tls: &mut StreamOwned<ServerConnection, TcpStream>, body: &[u8]) {
            write!(tls, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n", body.len()).unwrap();
            tls.write_all(body).unwrap();
            tls.conn.send_close_notify();
            tls.flush().unwrap();
        }
        for mode in [0, 1, 2, 3, 4, 5] {
            let tmp = tempfile::tempdir().unwrap();
            let mut c = Controller::new(tmp.path(), true);
            command(&mut c, Command::Screen(Screen::NewProject), "");
            command(&mut c, Command::CreateProject, "Pairing transport fixture");
            let project = c.project().unwrap().id().to_owned();
            let baseline = c.store().unwrap().load(&project).unwrap();
            command(&mut c, Command::Screen(Screen::Settings), "");
            command(&mut c, Command::OpenProviderReadiness, "");
            command(&mut c, Command::OpenBackendRelayReadiness, "");
            command(&mut c, Command::OpenRelayPairingReview, "");
            let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
            listener.set_nonblocking(true).unwrap();
            let addr = listener.local_addr().unwrap();
            // Test-only independent trusted expected digest and workspace.
            let digest = RelayEndpointReview::prepare(addr, "127.0.0.1", CA)
                .unwrap()
                .digest()
                .to_owned();
            assert!(
                RelayEnrollmentConfig::prepare(addr, "127.0.0.1", CA, &project)
                    .unwrap()
                    .review("wrong", &project)
                    .is_err()
            );
            let trusted = RelayEnrollmentConfig::prepare(addr, "127.0.0.1", CA, &project)
                .unwrap()
                .review(&digest, &project)
                .unwrap();
            let code = "f".repeat(32);
            let request = "1234567890abcdef1234567890abcdef";
            let review = trusted
                .prepare_pairing(
                    request,
                    PairingCode::from_transfer(code.clone()).unwrap(),
                    Duration::from_secs(30),
                )
                .unwrap();
            let approval = review.digest().to_owned();
            c.relay_pairing_review.as_mut().unwrap().review = Some(review);
            let rendered = format!("{:?}", c.presentation().widgets);
            assert!(
                rendered.contains("Authorize one pairing request") && !rendered.contains(&code)
            );
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
            let probe = listener.try_clone().unwrap();
            let expected_project = project.clone();
            let expected_code = code.clone();
            let bearer = format!("Bearer {}", "a".repeat(64));
            let expected_bearer = bearer.clone();
            let (received, received_rx) = std::sync::mpsc::sync_channel(1);
            let (send_pair, send_pair_rx) = std::sync::mpsc::sync_channel(1);
            let (catalog, catalog_rx) = std::sync::mpsc::sync_channel(1);
            let server = std::thread::spawn(move || {
                let cfg = Arc::new(
                    ServerConfig::builder_with_provider(Arc::new(
                        rustls::crypto::aws_lc_rs::default_provider(),
                    ))
                    .with_safe_default_protocol_versions()
                    .unwrap()
                    .with_no_client_auth()
                    .with_single_cert(
                        vec![CertificateDer::from(CERT.to_vec())],
                        PrivatePkcs8KeyDer::from(KEY.to_vec()).into(),
                    )
                    .unwrap(),
                );
                {
                    let mut tls = StreamOwned::new(
                        ServerConnection::new(cfg.clone()).unwrap(),
                        accept(&listener),
                    );
                    let (head, body) = read_request(&mut tls);
                    assert!(head.starts_with("POST /v1/pair ") && !head.contains("Authorization:"));
                    let pair = PairingRequest::parse(&body).unwrap();
                    assert_eq!(pair.project_id(), expected_project);
                    assert_eq!(pair.request_id(), request);
                    assert_eq!(pair.backend_digest(), digest);
                    let response = PairingResponse::new(
                        pair.project_id(),
                        pair.request_id(),
                        pair.backend_digest(),
                        expected_bearer.clone(),
                        if mode == 5 { 1 } else { 60 },
                    )
                    .unwrap();
                    assert!(pair.into_code().into_transfer().as_str() == expected_code);
                    received.send(()).unwrap();
                    send_pair_rx.recv_timeout(Duration::from_secs(3)).unwrap();
                    reply(&mut tls, &response.encode().unwrap());
                }
                if catalog_rx.recv_timeout(Duration::from_secs(3)).unwrap() {
                    let mut tls =
                        StreamOwned::new(ServerConnection::new(cfg).unwrap(), accept(&listener));
                    let (head, body) = read_request(&mut tls);
                    assert!(head.starts_with("POST /v1/relay ") && head.contains(&expected_bearer));
                    let RelayRequest::Catalog(catalog) = RelayRequest::parse(&body).unwrap() else {
                        panic!("wrong fixture scope")
                    };
                    assert_eq!(catalog.project_id(), expected_project);
                    assert_ne!(catalog.request_id(), request);
                    reply(
                        &mut tls,
                        &RelayResponse::mock_catalog(&catalog).encode().unwrap(),
                    );
                }
            });
            command(&mut c, Command::ConfirmRelayPairing(approval.clone()), "");
            received_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(c.screen, Screen::RelayPairingObservation);
            if mode == 1 {
                assert!(c.back());
            }
            if mode == 2 {
                c.close_profile_edit();
            }
            if mode == 3 {
                c.store()
                    .unwrap()
                    .save(&baseline, Some(baseline.revision()))
                    .unwrap();
                c.execute(Command::RefreshRelayPairing, String::new());
                assert!(!c.error.is_empty());
            }
            send_pair.send(()).unwrap();
            if mode == 0 || mode >= 4 {
                for _ in 0..100 {
                    command(&mut c, Command::RefreshRelayPairing, "");
                    if c.relay_pairing_observation
                        .as_ref()
                        .unwrap()
                        .lease
                        .is_some()
                    {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                let rendered = format!("{:?}", c.presentation().widgets);
                assert!(
                    rendered.contains("Short-lived paired catalog lease")
                        && rendered.contains("No catalog request has been sent")
                        && !rendered.contains(&code)
                        && !rendered.contains(&bearer)
                        && !rendered.contains(&"a".repeat(64))
                );
                assert_eq!(
                    probe.accept().unwrap_err().kind(),
                    std::io::ErrorKind::WouldBlock
                );
                if mode >= 4 {
                    if mode == 5 {
                        std::thread::sleep(Duration::from_millis(1050));
                        command(&mut c, Command::RefreshRelayPairing, "");
                        assert!(
                            c.relay_pairing_observation
                                .as_ref()
                                .unwrap()
                                .lease
                                .is_none()
                        );
                        c.execute(Command::ReviewPairedCatalog, String::new());
                        assert!(!c.error.is_empty());
                    }
                    assert!(c.back());
                    catalog.send(false).unwrap();
                    server.join().unwrap();
                    assert!(
                        c.relay_pairing_observation.is_none() && c.paired_catalog_review.is_none()
                    );
                    assert_eq!(
                        probe.accept().unwrap_err().kind(),
                        std::io::ErrorKind::WouldBlock
                    );
                    assert_eq!(c.store().unwrap().load(&project).unwrap(), baseline);
                    continue;
                }
                command(&mut c, Command::ReviewPairedCatalog, "");
                let catalog_approval = c
                    .paired_catalog_review
                    .as_ref()
                    .unwrap()
                    .digest()
                    .to_owned();
                assert_eq!(
                    probe.accept().unwrap_err().kind(),
                    std::io::ErrorKind::WouldBlock
                );
                assert!(
                    format!("{:?}", c.presentation().widgets)
                        .contains("Authorize one catalog read")
                );
                for _ in 0..100 {
                    if !RELAY_CATALOG_WORKER_BUSY.load(std::sync::atomic::Ordering::Acquire) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                command(&mut c, Command::ConfirmPairedCatalog(catalog_approval), "");
                catalog.send(true).unwrap();
                server.join().unwrap();
                for _ in 0..100 {
                    command(&mut c, Command::RefreshRelayCatalog, "");
                    if c.relay_catalog_observation
                        .as_ref()
                        .unwrap()
                        .result
                        .is_some()
                    {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                assert_eq!(
                    c.relay_catalog_observation.as_ref().unwrap().result,
                    Some(true)
                );
                assert!(c.paired_catalog_review.is_none() && c.relay_pairing_observation.is_none());
                assert!(c.back());
            } else {
                catalog.send(false).unwrap();
                server.join().unwrap();
                assert_eq!(c.screen, Screen::ProviderReadiness);
                assert!(c.relay_pairing_observation.is_none() && c.paired_catalog_review.is_none());
                assert!(
                    !format!("{:?}", c.presentation().widgets)
                        .contains("Short-lived paired catalog lease")
                );
            }
            for _ in 0..100 {
                if !RELAY_CATALOG_WORKER_BUSY.load(std::sync::atomic::Ordering::Acquire) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!RELAY_CATALOG_WORKER_BUSY.load(std::sync::atomic::Ordering::Acquire));
            if mode != 3 {
                assert_eq!(c.store().unwrap().load(&project).unwrap(), baseline);
            }
            c.close_profile_edit();
            c.execute(Command::RefreshRelayPairing, String::new());
            assert!(!c.error.is_empty());
        }
    }

    #[cfg(all(feature = "relay-pairing-client", not(target_os = "android")))]
    #[test]
    fn typed_pairing_review_displays_only_exact_endpoint_metadata_and_drops_expired_scope() {
        use rescue_core::{
            relay_https_client::{RelayEndpointReview, RelayEnrollmentConfig},
            relay_pairing_protocol::PairingCode,
        };
        use std::time::Duration;
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Typed pairing fixture");
        let project = c.project().unwrap().id().to_owned();
        let baseline = c.store().unwrap().load(&project).unwrap();
        command(&mut c, Command::Screen(Screen::Settings), "");
        command(&mut c, Command::OpenProviderReadiness, "");
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        command(&mut c, Command::OpenRelayPairingReview, "");
        let code_value = "f".repeat(32);
        let make_review = |address: &str, scope: &str, ttl| {
            let endpoint = RelayEndpointReview::prepare(
                address.parse().unwrap(),
                address.split_once(':').unwrap().0,
                include_bytes!("../../../rescue-relay/tests/fixtures/tls/fixture-ca.der"),
            )
            .unwrap();
            RelayEnrollmentConfig::prepare(
                endpoint.address(),
                endpoint.server_name(),
                include_bytes!("../../../rescue-relay/tests/fixtures/tls/fixture-ca.der"),
                scope,
            )
            .unwrap()
            .review(endpoint.digest(), scope)
            .unwrap()
            .prepare_pairing(
                "1234567890abcdef1234567890abcdef",
                PairingCode::from_transfer(code_value.clone()).unwrap(),
                ttl,
            )
            .unwrap()
        };
        let review = make_review("127.0.0.1:9443", &project, Duration::from_secs(30));
        let digest = review.digest().to_owned();
        let ca = review.endpoint().ca_digest().to_owned();
        c.relay_pairing_review.as_mut().unwrap().review = Some(review);
        let view = c.presentation();
        let rendered = format!("{:?}", view.widgets);
        assert!(
            rendered.contains("127.0.0.1:9443")
                && rendered.contains(&ca)
                && rendered.contains(&digest)
                && rendered.contains(&project)
                && rendered.contains("Review expires")
                && rendered.contains("Authorize one pairing request")
                && rendered.contains("Loopback stays on this device")
                && rendered.contains("cannot reach a separate host")
        );
        assert!(
            !rendered.contains(&code_value) && !rendered.contains("No trusted enrollment metadata")
        );
        assert!(view.widgets.iter().all(|w| matches!(
            w,
            Widget::Text(..)
                | Widget::InfoRow(..)
                | Widget::Button(
                    _,
                    Command::CloseRelayPairingReview | Command::ConfirmRelayPairing(_)
                )
        )));
        // Pure typed private address fixture. No connection, network
        // discovery or TLS handshake is started by displaying this review.
        c.relay_pairing_review.as_mut().unwrap().review = Some(make_review(
            "192.168.1.22:9443",
            &project,
            Duration::from_secs(30),
        ));
        let private = format!("{:?}", c.presentation().widgets);
        assert!(
            private.contains("192.168.1.22:9443")
                && private.contains("RFC1918")
                && private.contains("same trusted private network")
                && private.contains("exact phone peer")
                && private.contains("Reachability is not guaranteed")
                && !private.contains("Loopback stays on this device")
                && !private.contains(&code_value)
        );
        assert!(c.relay_pairing_observation.is_none());
        c.relay_pairing_review.as_mut().unwrap().review = Some(make_review(
            "127.0.0.1:9443",
            "different-workspace",
            Duration::from_secs(30),
        ));
        let wrong_scope = format!("{:?}", c.presentation().widgets);
        assert!(
            wrong_scope.contains("No trusted enrollment metadata") && !wrong_scope.contains(&ca)
        );
        c.relay_pairing_review.as_mut().unwrap().review = Some(make_review(
            "127.0.0.1:9443",
            &project,
            Duration::from_nanos(1),
        ));
        std::thread::sleep(Duration::from_millis(2));
        let expired = format!("{:?}", c.presentation().widgets);
        assert!(
            expired.contains("No trusted enrollment metadata")
                && !expired.contains(&ca)
                && !expired.contains(&code_value)
        );
        assert!(c.back() && c.relay_pairing_review.is_none());
        assert_eq!(c.store().unwrap().load(&project).unwrap(), baseline);
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        command(&mut c, Command::OpenRelayPairingReview, "");
        assert!(c.relay_pairing_review.as_ref().unwrap().review.is_none());
    }

    #[test]
    fn backend_pairing_review_without_trusted_provision_never_accepts_code_or_claims_connection() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Pairing fixture");
        let project = c.project().unwrap().id().to_owned();
        let baseline = c.store().unwrap().load(&project).unwrap();
        command(&mut c, Command::Screen(Screen::Settings), "");
        command(&mut c, Command::OpenProviderReadiness, "");
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        c.execute(Command::Screen(Screen::RelayPairingReview), String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::OpenRelayPairingReview, "");
        let view = c.presentation();
        assert_eq!(view.title, "Review backend pairing");
        let rendered = format!("{:?}", view.widgets);
        assert!(
            rendered.contains("No trusted enrollment metadata")
                && rendered.contains("Not connected")
                && rendered.contains("masked")
                && rendered.contains("Catalog discovery only")
        );
        assert!(view.widgets.iter().all(|w| {
            #[cfg(feature = "relay-pairing-client")]
            if matches!(w, Widget::Button(_, Command::BeginPairingMetadataSelection)) {
                return true;
            }
            matches!(
                w,
                Widget::Text(..)
                    | Widget::InfoRow(..)
                    | Widget::Button(_, Command::CloseRelayPairingReview)
            )
        }));
        c.execute(
            Command::CloseRelayPairingReview,
            "synthetic-secret-canary".into(),
        );
        assert!(c.relay_pairing_review.is_none());
        assert!(!format!("{:?}", c.presentation().widgets).contains("synthetic-secret-canary"));
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        command(&mut c, Command::OpenRelayPairingReview, "");
        c.close_profile_edit();
        assert!(c.relay_pairing_review.is_none() && c.relay_preview.is_none());
        assert_eq!(c.store().unwrap().load(&project).unwrap(), baseline);
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        c.store()
            .unwrap()
            .save(&baseline, Some(baseline.revision()))
            .unwrap();
        c.execute(Command::OpenRelayPairingReview, String::new());
        assert!(!c.error.is_empty() && c.relay_pairing_review.is_none());
        assert_eq!(c.screen, Screen::ProviderReadiness);
    }

    #[test]
    fn backend_connection_review_requires_fresh_scope_and_never_claims_session() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Connection fixture");
        let project = c.project().unwrap().id().to_owned();
        let baseline = c.store().unwrap().load(&project).unwrap();
        command(&mut c, Command::Screen(Screen::Settings), "");
        command(&mut c, Command::OpenProviderReadiness, "");
        c.execute(
            Command::Screen(Screen::RelayConnectionReview),
            String::new(),
        );
        assert!(!c.error.is_empty());
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        command(&mut c, Command::OpenRelayConnectionReview, "");
        let view = c.presentation();
        let text = format!("{:?}", view.widgets);
        assert_eq!(view.title, "Review backend connection");
        assert!(
            text.contains("Not connected")
                && text.contains("No trusted endpoint provisioned")
                && text.contains("Catalog discovery only")
                && text.contains("No session")
        );
        assert!(view.widgets.iter().all(|w| matches!(
            w,
            Widget::Text(..)
                | Widget::InfoRow(..)
                | Widget::Button(_, Command::CloseRelayConnectionReview)
        )));
        assert!(c.back());
        assert!(c.relay_connection_review.is_none() && c.relay_preview.is_none());
        c.execute(Command::CloseRelayConnectionReview, String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        command(&mut c, Command::OpenRelayConnectionReview, "");
        c.close_profile_edit();
        assert!(c.relay_connection_review.is_none() && c.relay_preview.is_none());
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        assert_eq!(c.store().unwrap().load(&project).unwrap(), baseline);
        let current = c.store().unwrap().load(&project).unwrap();
        c.store()
            .unwrap()
            .save(&current, Some(current.revision()))
            .unwrap();
        c.execute(Command::OpenRelayConnectionReview, String::new());
        assert!(!c.error.is_empty() && c.relay_connection_review.is_none());
        assert_eq!(c.screen, Screen::ProviderReadiness);
    }

    #[test]
    fn relay_scope_rehearsal_is_synthetic_exact_and_never_dispatches() {
        use rescue_core::relay_protocol::{RelayCatalogRequest, RelayRequest, RelayTextPreview};
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Actual private workspace");
        command(&mut c, Command::Screen(Screen::NewTask), "");
        command(&mut c, Command::CreateTask, "PRIVATE_TASK_CANARY");
        command(&mut c, Command::Action(Action::Navigate(Route::Agents)), "");
        command(&mut c, Command::OpenProviderReadiness, "");
        command(&mut c, Command::ChooseProvider(ProviderChoice::OpenAi), "");
        command(&mut c, Command::SaveProviderAgent, "Private provider agent");
        let project = c.project().unwrap().id().to_owned();
        let before = c.store().unwrap().load(&project).unwrap();
        let library_before = c.memory_library().list().unwrap();
        fn local_entries(path: &std::path::Path) -> Vec<std::ffi::OsString> {
            let mut entries: Vec<_> = std::fs::read_dir(path)
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect();
            entries.sort();
            entries
        }
        let entries_before = local_entries(tmp.path());
        c.execute(
            Command::OpenRelayScopeRehearsal(RelaySample::Catalog),
            String::new(),
        );
        assert!(!c.error.is_empty());
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        c.execute(Command::Screen(Screen::RelayScopeRehearsal), String::new());
        assert!(!c.error.is_empty());
        for sample in [RelaySample::Catalog, RelaySample::TextPreview] {
            command(&mut c, Command::OpenRelayScopeRehearsal(sample), "");
            let r = c.relay_rehearsal.as_ref().unwrap();
            let wire = r.request.encode().unwrap();
            assert_eq!(wire.len(), r.encoded_bytes);
            match (&r.request, sample) {
                (RelayRequest::Catalog(request), RelaySample::Catalog) => {
                    let expected =
                        RelayCatalogRequest::new(RELAY_SAMPLE_PROJECT, RELAY_SAMPLE_CATALOG_ID)
                            .unwrap();
                    assert_eq!(request.digest(), expected.digest());
                    assert_ne!(request.project_id(), project);
                }
                (RelayRequest::TextPreview(preview), RelaySample::TextPreview) => {
                    let expected = RelayTextPreview::new(
                        RELAY_SAMPLE_PROJECT,
                        RELAY_SAMPLE_TEXT_ID,
                        RELAY_SAMPLE_MODEL,
                        RELAY_SAMPLE_PROMPT,
                        RELAY_SAMPLE_OUTPUT_CAP,
                    )
                    .unwrap();
                    assert_eq!(preview.digest(), expected.digest());
                    assert_eq!(preview.prompt(), RELAY_SAMPLE_PROMPT);
                    assert_ne!(preview.project_id(), project);
                }
                _ => panic!("unexpected sample request"),
            }
            let widgets = c.presentation().widgets;
            let rendered = format!("{widgets:?}");
            assert!(
                rendered.contains("preview only")
                    && rendered.contains("not sent")
                    && rendered.contains("Exact review digest")
                    && rendered.contains("separate from development host mock tests")
                    && rendered.contains("No server contact, mock request dispatch")
            );
            assert!(
                !rendered.contains("PRIVATE_TASK_CANARY")
                    && !rendered.contains("Private provider agent")
                    && !rendered.contains("Actual private workspace")
            );
            assert!(widgets.iter().all(|w| matches!(
                w,
                Widget::Text(..) | Widget::Button(_, Command::CloseRelayScopeRehearsal)
            )));
            assert!(c.back());
            assert_eq!(c.screen, Screen::BackendRelayReadiness);
            assert!(c.relay_rehearsal.is_none());
        }
        assert_eq!(c.store().unwrap().load(&project).unwrap(), before);
        assert!(c.profiles().load().unwrap().profiles().is_empty());
        assert!(c.memory_library().list().unwrap() == library_before);
        assert_eq!(available_agents(c.project().unwrap()).count(), 0);
        assert_eq!(local_entries(tmp.path()), entries_before);
        command(
            &mut c,
            Command::OpenRelayScopeRehearsal(RelaySample::TextPreview),
            "",
        );
        c.close_profile_edit();
        assert!(c.relay_rehearsal.is_none() && c.relay_preview.is_none());
        c.execute(Command::CloseRelayScopeRehearsal, String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        let old = c.store().unwrap().load(&project).unwrap();
        c.store().unwrap().save(&old, Some(old.revision())).unwrap();
        c.execute(
            Command::OpenRelayScopeRehearsal(RelaySample::Catalog),
            String::new(),
        );
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::ProviderReadiness);
        assert!(c.relay_rehearsal.is_none() && c.relay_preview.is_none());
    }

    #[test]
    fn backend_relay_readiness_is_offline_scoped_and_stale_safe() {
        use rescue_core::provider_catalog::ProviderKind;
        let tmp = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::Settings), "");
        command(&mut c, Command::OpenProviderReadiness, "");
        c.execute(
            Command::Screen(Screen::BackendRelayReadiness),
            String::new(),
        );
        assert!(!c.error.is_empty());
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        let r = c.relay_preview.as_ref().unwrap();
        assert!(r.project.is_none() && r.profile_counts == Some([0; 6]));
        assert!(
            !tmp.path().join(".provider-profiles.json").exists()
                && !tmp.path().join(".provider-profiles.lock").exists()
        );
        let widgets = c.presentation().widgets;
        let display = format!("{widgets:?}");
        assert!(
            display.contains("Not connected")
                && display.contains("No session")
                && display.contains("Paid execution")
                && display.contains("Usage receipts")
                && display.contains("No workspace open")
                && display.contains("Host mock relay tested (not this device or live server)")
                && display.contains("user-controlled")
                && display.contains("TLS endpoint")
                && display.contains("scoped, expiring relay session")
                && display
                    .contains("Explicit task, data, recipient, token budget and cost consent")
                && display.contains("physical Android QA remain required")
                && display.contains("No price, quota, balance or estimate is available")
                && display.contains("loopback cannot reach a separate host")
                && display.contains("same trusted private network")
                && display.contains("exact phone peer")
                && display.contains("Reachability is not guaranteed")
        );
        assert!(widgets.iter().all(|w| matches!(
            w,
            Widget::Text(..)
                | Widget::InfoRow(..)
                | Widget::Button(
                    _,
                    Command::OpenRelayScopeRehearsal(_)
                        | Command::OpenRelayPairingReview
                        | Command::OpenRelayConnectionReview
                        | Command::RefreshBackendRelayReadiness
                        | Command::CloseBackendRelayReadiness
                )
        )));
        assert!(c.back());
        assert!(c.relay_preview.is_none());
        command(&mut c, Command::LeaveProviderReadiness, "");
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Relay fixture");
        let project_id = c.project().unwrap().id().to_owned();
        command(&mut c, Command::Screen(Screen::NewAgent), "");
        command(&mut c, Command::CreateAgent, "Simulator");
        command(&mut c, Command::Action(Action::Navigate(Route::Agents)), "");
        command(&mut c, Command::OpenProviderReadiness, "");
        command(&mut c, Command::ChooseProvider(ProviderChoice::OpenAi), "");
        command(&mut c, Command::SaveProviderAgent, "Private review agent");
        c.profiles()
            .register(
                0,
                "profile-fixture",
                ProviderKind::Gemini,
                "Private profile label",
            )
            .unwrap();
        let before = c.store().unwrap().load(&project_id).unwrap();
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        let r = c.relay_preview.as_ref().unwrap();
        let project = r.project.as_ref().unwrap();
        assert_eq!(project.id, project_id);
        assert_eq!(project.providers, [1, 0, 0, 0, 0, 0]);
        assert_eq!(project.simulators, 1);
        assert_eq!(r.profile_counts, Some([0, 0, 1, 0, 0, 0]));
        let display = format!("{:?}", c.presentation().widgets);
        assert!(
            display.contains("no profile-to-agent linkage")
                && display.contains("No relay authority")
        );
        assert!(
            !display.contains("Private review agent") && !display.contains("Private profile label")
        );
        command(&mut c, Command::RefreshBackendRelayReadiness, "");
        assert_eq!(c.store().unwrap().load(&project_id).unwrap(), before);
        assert_eq!(c.profiles().load().unwrap().revision(), 1);
        assert_eq!(available_agents(c.project().unwrap()).count(), 1);
        let current = c.store().unwrap().load(&project_id).unwrap();
        c.store()
            .unwrap()
            .save(&current, Some(current.revision()))
            .unwrap();
        c.execute(Command::RefreshBackendRelayReadiness, String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::ProviderReadiness);
        assert!(c.relay_preview.is_none());
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        // Same lifecycle close routine used by native resume/configuration.
        c.close_profile_edit();
        assert!(c.relay_preview.is_none());
        c.execute(Command::RefreshBackendRelayReadiness, String::new());
        assert!(!c.error.is_empty());
        std::fs::write(
            tmp.path().join(".provider-profiles.json"),
            b"corrupt fixture",
        )
        .unwrap();
        command(&mut c, Command::OpenBackendRelayReadiness, "");
        assert!(c.relay_preview.as_ref().unwrap().profile_counts.is_none());
        assert!(format!("{:?}", c.presentation().widgets).contains("metadata unavailable"));
        assert_eq!(
            std::fs::read(tmp.path().join(".provider-profiles.json")).unwrap(),
            b"corrupt fixture"
        );
    }

    #[test]
    fn provider_readiness_paginated_counts_and_historical_evidence_never_authorize_execution() {
        use rescue_core::{
            agents::{AgentRegistry, EvidenceSource},
            provider_catalog::ProviderKind,
        };
        let tmp = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let mut c = Controller::new(tmp.path(), true);
        let mut revision = 0;
        for i in 0..9 {
            revision = c
                .profiles()
                .register(
                    revision,
                    &format!("profile-{i:02}"),
                    ProviderKind::OpenAi,
                    &format!("Profile {i}"),
                )
                .unwrap()
                .revision();
        }
        command(&mut c, Command::Screen(Screen::Settings), "");
        command(&mut c, Command::OpenProviderReadiness, "");
        let first = format!("{:?}", c.presentation().widgets);
        assert!(
            first.contains("9 of 32 disconnected profiles")
                && first.contains("Profiles page 1 of 3")
        );
        assert!(
            first.contains("Host mock relay tested (not this device or live server)")
                && first.contains("Unavailable in this app")
                && first.contains("not zero tokens")
        );
        assert!(!first.contains("Profile 8"));
        c.execute(
            Command::ReviewProviderProfileRemoval("profile-08".into()),
            String::new(),
        );
        assert!(!c.error.is_empty());
        command(&mut c, Command::ProviderProfilePage(usize::MAX), "");
        let last = format!("{:?}", c.presentation().widgets);
        assert!(last.contains("Profiles page 3 of 3") && last.contains("Profile 8"));
        assert!(!last.contains("Profile 0"));
        command(
            &mut c,
            Command::ReviewProviderProfileRemoval("profile-08".into()),
            "",
        );
        assert!(c.back());
        assert_eq!(c.profiles().load().unwrap().profiles().len(), 9);
        // Synthetic historical registry is deserialized by the same core agent
        // getters used by the native rows; no provider contact or observation
        // may be invented by runtime status mutation.
        let mut registry:AgentRegistry=serde_json::from_value(serde_json::json!({
            "agents":[{"id":"legacy","name":"Legacy fixture","role":"developer","kind":{"kind":"provider","name":"OpenAI"},"status":"idle","evidence":"provider_observation"},{"id":"sim","name":"Simulator","role":"developer","kind":{"kind":"simulated"},"status":"recovering","evidence":"local_simulation"}],
            "assignments":[{"task":"task","agent":"sim"}]
        })).unwrap();
        let legacy = registry.agent("legacy").unwrap();
        assert_eq!(legacy.status(), AgentStatus::Disconnected);
        assert_eq!(legacy.historical_provider_status(), Some(AgentStatus::Idle));
        assert!(!is_available_simulator(legacy));
        let (_, detail, badge) = provider_agent_presentation(legacy);
        assert!(
            detail.contains("Historical provider observation: Idle")
                && badge.contains("no execution authority")
        );
        assert!(
            registry
                .record_status(
                    "legacy",
                    AgentStatus::Idle,
                    EvidenceSource::ProviderObservation
                )
                .is_err()
        );
        let mut project = Project::new("fixture", "Fixture").unwrap();
        project.add_task("task", "Task").unwrap();
        project.add_task("other", "Other").unwrap();
        assert!(registry.assign(&project.tasks()[1], "legacy").is_err());
        project
            .register_agent(
                "sim",
                "Simulator",
                AgentRole::Developer,
                AgentKind::Simulated,
            )
            .unwrap();
        project.assign("task", "sim").unwrap();
        project.transition("task", TaskState::Running).unwrap();
        project.transition("task", TaskState::Interrupted).unwrap();
        assert!(
            registry
                .handoff(&project.tasks()[0], "sim", "legacy")
                .is_err()
        );
        assert_eq!(registry.assignee("task"), Some("sim"));
        // Profile and agent label guards refuse newly supported secret shapes.
        for label in [
            "token_fixture",
            "xapp-fixture",
            "xoxa-fixture",
            "eyJfixture",
            "APIKEY fixture",
            "name AAAAAAAAAAAAAAAAAAAAAAAAA",
        ] {
            assert!(!valid_profile_label(label) && !valid_provider_display_name(label));
        }
        assert!(valid_provider_display_name("José Review") && valid_profile_label("Local review"));
        assert_eq!(
            private_provider_label("sk_fixture"),
            "[Credential-like legacy label hidden]"
        );
    }

    #[test]
    fn provider_profiles_are_workspace_independent_revision_safe_and_never_initialize_on_read() {
        use rescue_core::provider_catalog::{ProviderKind, ProviderProfileStatus};
        let tmp = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::Settings), "");
        command(&mut c, Command::OpenProviderReadiness, "");
        assert!(c.ui.project.is_none());
        assert!(c.profile_snapshot.as_ref().unwrap().profiles().is_empty());
        for name in [".provider-profiles.json", ".provider-profiles.lock"] {
            assert!(!tmp.path().join(name).exists());
        }
        c.execute(
            Command::Screen(Screen::ProviderProfileRegistration),
            String::new(),
        );
        assert!(!c.error.is_empty());
        command(&mut c, Command::OpenProviderProfileKind, "");
        command(
            &mut c,
            Command::ChooseProfileProvider(ProviderKind::OpenAi),
            "",
        );
        c.execute(Command::SaveProviderProfile, "sk-fixture".into());
        assert!(!c.error.is_empty() && c.draft.is_empty());
        assert!(c.back());
        for name in [".provider-profiles.json", ".provider-profiles.lock"] {
            assert!(!tmp.path().join(name).exists());
        }
        command(&mut c, Command::OpenProviderProfileKind, "");
        command(
            &mut c,
            Command::ChooseProfileProvider(ProviderKind::Anthropic),
            "",
        );
        c.profiles()
            .register(0, "external", ProviderKind::Gemini, "Other writer")
            .unwrap();
        c.execute(Command::SaveProviderProfile, "Stale local profile".into());
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::ProviderReadiness);
        assert_eq!(c.profiles().load().unwrap().profiles().len(), 1);
        command(&mut c, Command::OpenProviderProfileKind, "");
        command(
            &mut c,
            Command::ChooseProfileProvider(ProviderKind::Anthropic),
            "",
        );
        command(&mut c, Command::SaveProviderProfile, "Review profile");
        let snapshot = c.profiles().load().unwrap();
        assert_eq!(snapshot.profiles().len(), 2);
        let profile = snapshot
            .profiles()
            .iter()
            .find(|p| p.label() == "Review profile")
            .unwrap();
        assert_eq!(profile.status(), ProviderProfileStatus::Disconnected);
        assert_eq!(profile.provider(), ProviderKind::Anthropic);
        let id = profile.id().to_owned();
        let mut reopened = Controller::new(tmp.path(), true);
        command(&mut reopened, Command::Screen(Screen::Settings), "");
        command(&mut reopened, Command::OpenProviderReadiness, "");
        let rendered = format!("{:?}", reopened.presentation().widgets);
        assert!(
            rendered.contains("2 of 32 disconnected profiles")
                && rendered.contains("Review profile")
        );
        assert!(reopened.ui.project.is_none());
        reopened.execute(Command::ConfirmProviderProfileRemoval, String::new());
        assert!(!reopened.error.is_empty());
        command(
            &mut reopened,
            Command::ReviewProviderProfileRemoval(id.clone()),
            "",
        );
        assert!(reopened.back());
        assert_eq!(reopened.profiles().load().unwrap().profiles().len(), 2);
        command(
            &mut reopened,
            Command::ReviewProviderProfileRemoval(id.clone()),
            "",
        );
        reopened
            .profiles()
            .register(
                snapshot.revision(),
                "external2",
                ProviderKind::Local,
                "Another writer",
            )
            .unwrap();
        reopened.execute(Command::ConfirmProviderProfileRemoval, String::new());
        assert!(!reopened.error.is_empty());
        assert_eq!(reopened.profiles().load().unwrap().profiles().len(), 3);
        command(&mut reopened, Command::ReviewProviderProfileRemoval(id), "");
        command(&mut reopened, Command::ConfirmProviderProfileRemoval, "");
        assert_eq!(reopened.profiles().load().unwrap().profiles().len(), 2);
        assert!(reopened.ui.project.is_none());
        command(&mut reopened, Command::OpenProviderProfileKind, "");
        command(
            &mut reopened,
            Command::ChooseProfileProvider(ProviderKind::Custom),
            "",
        );
        let other = tempfile::tempdir().unwrap();
        reopened.root = other.path().to_owned();
        reopened.execute(Command::SaveProviderProfile, "Wrong root profile".into());
        assert!(!reopened.error.is_empty());
        assert!(!other.path().join(".provider-profiles.json").exists());
        reopened.root = tmp.path().to_owned();
        command(&mut reopened, Command::RefreshProviderProfiles, "");
        std::fs::write(
            tmp.path().join(".provider-profiles.json"),
            b"corrupt fixture",
        )
        .unwrap();
        command(&mut reopened, Command::RefreshProviderProfiles, "");
        assert!(reopened.profile_snapshot.is_none());
        assert!(
            format!("{:?}", reopened.presentation().widgets).contains("unavailable or invalid")
        );
        reopened.execute(Command::OpenProviderProfileKind, String::new());
        assert!(!reopened.error.is_empty());
        assert_eq!(
            std::fs::read(tmp.path().join(".provider-profiles.json")).unwrap(),
            b"corrupt fixture"
        );
        assert!(reopened.back());
        assert!(reopened.profile_snapshot.is_none());
    }

    #[test]
    fn provider_readiness_registers_disconnected_metadata_only_and_rejects_stale_project() {
        use rescue_core::agents::EvidenceSource;
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Provider fixture");
        let project_id = c.project().unwrap().id().to_owned();
        command(&mut c, Command::Action(Action::Navigate(Route::Agents)), "");
        c.execute(Command::Screen(Screen::ProviderRegistration), String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::OpenProviderReadiness, "");
        let widgets = format!("{:?}", c.presentation().widgets);
        for provider in ProviderChoice::ALL {
            assert!(widgets.contains(provider.label()));
        }
        assert!(widgets.contains("server relay") && widgets.contains("Not connected"));
        let before = c.project().unwrap().revision();
        command(&mut c, Command::ChooseProvider(ProviderChoice::OpenAi), "");
        assert_eq!(c.project().unwrap().revision(), before);
        c.execute(Command::SaveProviderAgent, "sk-fixture".into());
        assert!(!c.error.is_empty() && c.draft.is_empty());
        assert!(!format!("{:?}", c.presentation().widgets).contains("sk-fixture"));
        assert!(c.back());
        assert!(c.provider_registration.is_none());
        assert!(
            c.store()
                .unwrap()
                .load(&project_id)
                .unwrap()
                .agents()
                .agents()
                .is_empty()
        );
        command(&mut c, Command::ChooseProvider(ProviderChoice::Gemini), "");
        let old = c.store().unwrap().load(&project_id).unwrap();
        c.store().unwrap().save(&old, Some(old.revision())).unwrap();
        c.execute(Command::SaveProviderAgent, "Stale record".into());
        assert!(!c.error.is_empty());
        assert!(
            c.store()
                .unwrap()
                .load(&project_id)
                .unwrap()
                .agents()
                .agents()
                .is_empty()
        );
        assert_eq!(c.screen, Screen::ProviderReadiness);
        command(
            &mut c,
            Command::ChooseProvider(ProviderChoice::Anthropic),
            "",
        );
        command(&mut c, Command::SaveProviderAgent, "Review José");
        assert_eq!(c.screen, Screen::ProviderReadiness);
        assert!(c.provider_registration.is_none() && c.draft.is_empty());
        let stored = c.store().unwrap().load(&project_id).unwrap();
        let agent = &stored.agents().agents()[0];
        assert_eq!(agent.name(), "Review José");
        assert_eq!(
            agent.kind(),
            &AgentKind::Provider {
                name: "Anthropic".into()
            }
        );
        assert_eq!(agent.status(), AgentStatus::Disconnected);
        assert_eq!(agent.evidence(), EvidenceSource::Unverified);
        assert_eq!(available_agents(&stored).count(), 0);
        let mut candidate = stored.clone();
        candidate.add_task("fixture-task", "Fixture task").unwrap();
        assert!(candidate.assign("fixture-task", agent.id()).is_err());
        let reopened = Controller::new(tmp.path(), true);
        let persisted = reopened.store().unwrap().load(&project_id).unwrap();
        assert_eq!(
            persisted.agents().agents()[0].status(),
            AgentStatus::Disconnected
        );
        assert_eq!(persisted.agents().agents()[0].kind(), agent.kind());
        command(&mut c, Command::LeaveProviderReadiness, "");
        command(&mut c, Command::Screen(Screen::NewAgent), "");
        command(&mut c, Command::CreateAgent, "Local simulator");
        assert_eq!(available_agents(c.project().unwrap()).count(), 1);
    }

    #[test]
    fn checkout_attempt_history_reopens_verified_uncertain_and_fails_closed_without_mutation() {
        use rescue_core::{
            checkout_private_root::{PRIVATE_CHECKOUT_DIRECTORY, PrivateCheckoutRoot},
            git_checkout_journal::{
                self, CheckoutJournal, CheckoutPublication as P, CheckoutReadbackStatus as R,
            },
        };
        let tmp = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::SyncReadiness), "");
        c.execute(Command::Screen(Screen::CheckoutHistory), String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::OpenCheckoutHistory, "");
        assert!(c.checkout_history.as_ref().unwrap().is_empty());
        assert!(!tmp.path().join(PRIVATE_CHECKOUT_DIRECTORY).exists());
        assert!(
            format!("{:?}", c.presentation().widgets)
                .contains("No recorded attempts in this private history")
        );
        assert!(c.back());
        assert!(c.checkout_history.is_none());
        let root = PrivateCheckoutRoot::prepare(tmp.path()).unwrap();
        let parent = root.verified_path().unwrap();
        let journal = CheckoutJournal::new(&parent);
        let (request, snapshot) = typed_tree_fixture();
        let item = &snapshot.snapshot().markdown()[0];
        let plan = || {
            rescue_core::git_checkout_rehearsal::prepare_private_checkout(
                &snapshot,
                &request.reviewed_oid,
                &git_checkout_journal::generate_destination_id().unwrap(),
                &[rescue_core::git_checkout_rehearsal::CheckoutSelection {
                    path: item.path(),
                    blob_id: item.object_id(),
                }],
            )
            .unwrap()
        };
        let p = plan();
        let d = p.digest().to_owned();
        let result = git_checkout_journal::execute_private_checkout(&root, p, &d).unwrap();
        assert_eq!(result.readback(), R::ExactSubsetObserved);
        for _ in 0..5 {
            let p = plan();
            let d = p.digest().to_owned();
            let review = journal.prepare(p).unwrap();
            drop(journal.begin(review, &d).unwrap());
        }
        // Controller/process restart; no in-memory worker outcomes.
        let mut reopened = Controller::new(tmp.path(), true);
        command(&mut reopened, Command::Screen(Screen::SyncReadiness), "");
        command(&mut reopened, Command::OpenCheckoutHistory, "");
        let rows = reopened.checkout_history.as_ref().unwrap();
        assert_eq!(rows.len(), 6);
        assert_eq!(
            rows.iter()
                .filter(|r| r.publication() == P::Uncertain)
                .count(),
            5
        );
        let first = format!("{:?}", reopened.presentation().widgets);
        assert!(first.contains("6 recorded attempts") && first.contains("5 uncertain publication"));
        assert!(!first.contains("fixture note") && !first.contains(parent.to_str().unwrap()));
        command(&mut reopened, Command::CheckoutHistoryPage(usize::MAX), "");
        assert_eq!(reopened.checkout_history_page, 1);
        let second = format!("{:?}", reopened.presentation().widgets);
        assert!(
            second.contains(result.destination_id())
                && second.contains(result.digest())
                && second.contains("historical")
        );
        // Deleting synthetic published body does not retroactively turn historical
        // readback into fresh evidence. Tampering journal fails closed.
        std::fs::remove_file(parent.join(result.destination_id()).join("Note.md")).unwrap();
        command(&mut reopened, Command::OpenCheckoutHistory, "");
        assert_eq!(
            reopened.checkout_history.as_ref().unwrap()[0].readback(),
            R::ExactSubsetObserved
        );
        std::fs::write(parent.join(".checkout-attempts.json"), b"invalid fixture").unwrap();
        command(&mut reopened, Command::OpenCheckoutHistory, "");
        assert!(reopened.checkout_history.is_none());
        assert!(
            format!("{:?}", reopened.presentation().widgets).contains("unavailable or invalid")
        );
        assert_eq!(
            std::fs::read(parent.join(".checkout-attempts.json")).unwrap(),
            b"invalid fixture"
        );
        assert!(reopened.back());
        reopened.execute(Command::CheckoutHistoryPage(1), String::new());
        assert!(!reopened.error.is_empty());
    }

    #[test]
    fn isolated_checkout_publication_requires_consent_and_exact_worker_token() {
        use rescue_core::git_checkout_journal::{CheckoutPublication, CheckoutReadbackStatus};
        let tmp = tempfile::tempdir().unwrap();
        // A caller-owned fixture root only, never a real user filesystem.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Publication fixture");
        let (request, snapshot) = typed_tree_fixture();
        set_typed_tree(&mut c, request, snapshot);
        let pick = c.current_note_pick("Note.md").unwrap();
        command(
            &mut c,
            Command::ReviewHistoricalCheckout(pick.path, pick.blob_id),
            "",
        );
        c.execute(Command::ConfirmCheckoutPublication, String::new());
        assert!(!c.error.is_empty());
        assert!(
            !tmp.path()
                .join(rescue_core::checkout_private_root::PRIVATE_CHECKOUT_DIRECTORY)
                .exists()
        );
        let pages = c.historical_checkout.as_ref().unwrap().ranges.len();
        for i in 1..pages {
            command(&mut c, Command::HistoricalCheckoutPage(i), "");
        }
        command(&mut c, Command::PrepareCheckoutPublication, "");
        assert_eq!(c.screen, Screen::CheckoutConsent);
        assert!(
            !tmp.path()
                .join(rescue_core::checkout_private_root::PRIVATE_CHECKOUT_DIRECTORY)
                .exists()
        );
        command(&mut c, Command::ConfirmCheckoutPublication, "");
        let id = c.checkout_pending.unwrap();
        let token = NoteWorkerToken {
            session: 1,
            request: id,
        };
        let wrong = NoteWorkerToken {
            session: 2,
            request: id,
        };
        let mut registry = CheckoutWorkerRegistry::default();
        assert!(registry.register(token, c.checkout_work.take().unwrap()));
        assert!(registry.claim(wrong).is_none());
        let work = registry.claim(token).unwrap();
        assert!(registry.claim(token).is_none());
        let outcome = work.run();
        registry.finish(token, outcome);
        assert!(registry.take(wrong).is_none());
        c.finish_checkout_publication(id + 1, None);
        assert_eq!(c.screen, Screen::CheckoutPending);
        c.finish_checkout_publication(id, registry.take(token));
        assert_eq!(c.screen, Screen::CheckoutResult);
        let Some(CheckoutOutcome::Report(r)) = &c.checkout_outcome else {
            panic!("expected typed report");
        };
        assert_eq!(
            r.publication(),
            CheckoutPublication::ReportedPublishedDurabilityConfirmed
        );
        assert_eq!(r.readback(), CheckoutReadbackStatus::ExactSubsetObserved);
        assert_eq!(
            std::fs::read(
                tmp.path()
                    .join(rescue_core::checkout_private_root::PRIVATE_CHECKOUT_DIRECTORY)
                    .join(r.destination_id())
                    .join("Note.md")
            )
            .unwrap(),
            b"fixture note\n"
        );
        assert!(c.memory_library().list().unwrap().is_empty());
        assert!(registry.claim(token).is_none());
        command(&mut c, Command::OpenCheckoutHistory, "");
        assert_eq!(c.screen, Screen::CheckoutHistory);
        assert_eq!(c.checkout_history.as_ref().unwrap().len(), 1);
        assert!(c.checkout_outcome.is_none() && c.checkout_expected.is_none());
        assert!(c.back());
        let (request, snapshot) = typed_tree_fixture();
        set_typed_tree(&mut c, request, snapshot);
        let pick = c.current_note_pick("Note.md").unwrap();
        command(
            &mut c,
            Command::ReviewHistoricalCheckout(pick.path, pick.blob_id),
            "",
        );
        command(&mut c, Command::PrepareCheckoutPublication, "");
        command(&mut c, Command::ConfirmCheckoutPublication, "");
        let id = c.checkout_pending.unwrap();
        let token = NoteWorkerToken {
            session: 1,
            request: id,
        };
        let leaf = c.checkout_expected.as_ref().unwrap().leaf.clone();
        assert!(registry.register(token, c.checkout_work.take().unwrap()));
        registry.discard_session(2);
        registry.discard_session(1);
        assert!(registry.claim(token).is_none());
        command(&mut c, Command::LeaveCheckoutPublication, "");
        assert!(
            !tmp.path()
                .join(rescue_core::checkout_private_root::PRIVATE_CHECKOUT_DIRECTORY)
                .join(leaf)
                .exists()
        );
    }

    #[test]
    fn multi_checkout_selection_is_reversible_bounded_ordered_and_inert() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        let a = format!("é\r\n{}", "🧪".repeat(180));
        let b = format!("\u{feff}Ｂ\r\n{}", "\u{202e}".repeat(120));
        let names = (0..17)
            .map(|i| format!("Note{i:02}.md"))
            .collect::<Vec<_>>();
        let notes = names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                (
                    n.as_str(),
                    if i == 0 {
                        a.as_str()
                    } else if i == 1 {
                        b.as_str()
                    } else {
                        "fixture\r\n"
                    },
                )
            })
            .collect::<Vec<_>>();
        let (oid, pack) = fixture_notes_pack(&notes);
        let req = PublicTreeRequest {
            owner: "fixture".into(),
            repo: "notes".into(),
            branch: "main".into(),
            reviewed_oid: oid,
        };
        let snap = TypedTreeSnapshot::from_local_snapshot(
            pack,
            &req.owner,
            &req.repo,
            &req.branch,
            &req.reviewed_oid,
        )
        .unwrap();
        set_typed_tree(&mut c, req, snap);
        assert!(c.checkout_selection.is_none());
        c.execute(Command::ReviewCheckoutSelection, String::new());
        assert!(!c.error.is_empty());
        for (i, name) in names.iter().enumerate() {
            command(&mut c, Command::RemoteTreePage(i / 6), "");
            let pick = c.current_note_pick(name).unwrap();
            if i == 16 {
                c.execute(
                    Command::ToggleCheckoutSelection(pick.path, pick.blob_id),
                    String::new(),
                );
                assert!(!c.error.is_empty());
            } else {
                command(
                    &mut c,
                    Command::ToggleCheckoutSelection(pick.path, pick.blob_id),
                    "",
                );
            }
        }
        assert_eq!(c.checkout_selection.as_ref().unwrap().picks.len(), 16);
        for (i, name) in names.iter().enumerate().take(16).skip(2) {
            command(&mut c, Command::RemoteTreePage(i / 6), "");
            let pick = c.current_note_pick(name).unwrap();
            command(
                &mut c,
                Command::ToggleCheckoutSelection(pick.path, pick.blob_id),
                "",
            );
        }
        assert_eq!(c.checkout_selection.as_ref().unwrap().picks.len(), 2);
        command(&mut c, Command::ReviewCheckoutSelection, "");
        let r = c.historical_checkout.as_ref().unwrap();
        assert_eq!(r.plan.review_note_body(0), Some(a.as_str()));
        assert_eq!(r.plan.review_note_body(1), Some(b.as_str()));
        let label = r.plan.manifest().destination_id().to_owned();
        let pages = r.ranges.len();
        for i in 0..2 {
            let body = r.plan.review_note_body(i).unwrap();
            assert_eq!(
                r.ranges
                    .iter()
                    .zip(&r.note_indices)
                    .filter(|(_, n)| **n == i)
                    .map(|(p, _)| &body[p.clone()])
                    .collect::<String>(),
                body
            );
        }
        for i in 1..pages {
            command(&mut c, Command::HistoricalCheckoutPage(i), "");
        }
        assert!(
            c.historical_checkout
                .as_ref()
                .unwrap()
                .visited
                .iter()
                .all(|v| *v)
        );
        assert!(!tmp.path().join(label).exists());
        assert!(c.memory_library().list().unwrap().is_empty());
        assert!(c.back());
        assert!(c.checkout_selection.is_none() && c.historical_checkout.is_none());
        command(&mut c, Command::RemoteTreePage(0), "");
        let pick = c.current_note_pick(&names[0]).unwrap();
        command(
            &mut c,
            Command::ToggleCheckoutSelection(pick.path, pick.blob_id),
            "",
        );
        assert!(c.discard_checkout_review());
        assert_eq!(c.screen, Screen::SyncReadiness);
        assert!(c.checkout_selection.is_none() && c.tree_snapshot.is_none());
    }

    #[test]
    fn historical_checkout_preview_exact_selected_bytes_and_lifecycle_no_publication() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Checkout fixture");
        let project = c.project().unwrap().id().to_owned();
        let body = format!(
            "# Fixture\n{}{}\nend",
            "🧪".repeat(200),
            "\u{202e}".repeat(210)
        );
        let setup = |c: &mut Controller| {
            let (oid, pack) = fixture_note_pack(&body);
            let req = PublicTreeRequest {
                owner: "fixture".into(),
                repo: "notes".into(),
                branch: "main".into(),
                reviewed_oid: oid,
            };
            let snapshot = TypedTreeSnapshot::from_local_snapshot(
                pack,
                &req.owner,
                &req.repo,
                &req.branch,
                &req.reviewed_oid,
            )
            .unwrap();
            set_typed_tree(c, req, snapshot);
            let pick = c.current_note_pick("Note.md").unwrap();
            (pick.path, pick.blob_id)
        };
        let (path, blob) = setup(&mut c);
        assert!(c.historical_checkout.is_none());
        c.execute(
            Command::Screen(Screen::HistoricalCheckoutReview),
            String::new(),
        );
        assert!(!c.error.is_empty());
        c.execute(
            Command::ReviewHistoricalCheckout(path.clone(), "a".repeat(40)),
            String::new(),
        );
        assert!(!c.error.is_empty());
        assert!(c.historical_checkout.is_none());
        command(
            &mut c,
            Command::ReviewHistoricalCheckout(path.clone(), blob.clone()),
            "",
        );
        assert_eq!(c.screen, Screen::HistoricalCheckoutReview);
        let r = c.historical_checkout.as_ref().unwrap();
        let m = r.plan.manifest();
        let destination = m.destination_id().to_owned();
        assert!(destination.starts_with("subset-"));
        assert_eq!(m.entries().len(), 1);
        assert_eq!(m.entries()[0].path(), path);
        assert_eq!(m.entries()[0].blob_id(), blob);
        assert_eq!(r.plan.review_note_body(0), Some(body.as_str()));
        assert_eq!(
            m.origin(),
            rescue_core::git_note_review::GitNoteOrigin::LocalSnapshot
        );
        assert_eq!(
            r.ranges
                .iter()
                .map(|p| &body[p.clone()])
                .collect::<String>(),
            body
        );
        let pages = r.ranges.len();
        assert!(pages > 2);
        assert!(format!("{:?}", c.presentation().widgets).contains("preview only"));
        command(&mut c, Command::HistoricalCheckoutPage(pages - 1), "");
        assert_eq!(c.historical_checkout.as_ref().unwrap().page, 0);
        for page in 1..pages {
            command(&mut c, Command::HistoricalCheckoutPage(page), "");
        }
        assert!(
            format!("{:?}", c.presentation().widgets)
                .contains("nothing saved or approved for publication")
        );
        assert!(!tmp.path().join(&destination).exists());
        assert!(c.memory_library().list().unwrap().is_empty());
        assert!(c.back());
        assert_eq!(c.screen, Screen::RemoteTreeResult);
        assert!(c.historical_checkout.is_none());
        command(
            &mut c,
            Command::ReviewHistoricalCheckout(path.clone(), blob.clone()),
            "",
        );
        assert!(c.discard_checkout_review());
        assert_eq!(c.screen, Screen::SyncReadiness);
        assert!(c.tree_snapshot.is_none() && c.historical_checkout.is_none());
        c.execute(Command::HistoricalCheckoutPage(1), String::new());
        assert!(!c.error.is_empty());
        let (path, blob) = setup(&mut c);
        command(&mut c, Command::ReviewHistoricalCheckout(path, blob), "");
        c.tree_request.as_mut().unwrap().branch = "changed".into();
        c.execute(Command::HistoricalCheckoutPage(1), String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::SyncReadiness);
        assert!(c.historical_checkout.is_none());
        let (path, blob) = setup(&mut c);
        command(&mut c, Command::ReviewHistoricalCheckout(path, blob), "");
        let fresh = c.store().unwrap().load(&project).unwrap();
        c.store()
            .unwrap()
            .save(&fresh, Some(fresh.revision()))
            .unwrap();
        c.execute(Command::HistoricalCheckoutPage(1), String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::SyncReadiness);
        assert!(c.historical_checkout.is_none() && c.tree_snapshot.is_none());
        assert!(c.memory_library().list().unwrap().is_empty());
    }

    #[test]
    fn typed_tree_worker_registry_and_callback_reject_discarded_or_mismatched_results() {
        let (req, snapshot) = typed_tree_fixture();
        let mut registry = TreeWorkerRegistry::default();
        let old = NoteWorkerToken {
            session: 1,
            request: 1,
        };
        let next = NoteWorkerToken {
            session: 2,
            request: 2,
        };
        assert!(registry.register(old, req.clone()));
        assert!(!registry.register(next, req.clone()));
        assert!(registry.start(old, &req));
        assert!(!registry.start(old, &req));
        registry.discard_session(1);
        assert!(registry.register(next, req.clone()));
        assert!(!registry.publish(old, snapshot));
        assert!(registry.take(old).is_none());
        let (_, snapshot) = typed_tree_fixture();
        assert!(registry.start(next, &req));
        assert!(registry.publish(next, snapshot));
        assert!(registry.take(next).is_some());
        assert!(registry.take(next).is_none());
    }

    #[test]
    fn association_requires_typed_tree_project_anchor_full_review_and_fresh_confirmation() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Workspace");
        let project = c.project().unwrap().id().to_owned();
        let lib = c.memory_library();
        let unlinked = lib
            .commit_provider_import(
                lib.prepare_provider_import(
                    "com.example.documents",
                    "root",
                    "doc1",
                    "Unlinked.md",
                    b"# Unlinked",
                )
                .unwrap(),
            )
            .unwrap()
            .0;
        let anchor = lib
            .commit_provider_import(
                lib.prepare_provider_import(
                    "com.example.documents",
                    "root",
                    "doc2",
                    "Anchor.md",
                    b"# Private fixture",
                )
                .unwrap(),
            )
            .unwrap()
            .0;
        lib.set_project_link(anchor, &project, false, true).unwrap();
        let (request, snapshot) = typed_tree_fixture();
        set_typed_tree(&mut c, request, snapshot);
        command(&mut c, Command::OpenVaultAssociation, "");
        assert_eq!(c.association_review.as_ref().unwrap().anchors.len(), 1);
        c.execute(Command::SelectAssociationAnchor(unlinked), String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::SelectAssociationAnchor(anchor), "");
        let pages = c.association_review.as_ref().unwrap().ranges.len();
        for page in 1..pages {
            command(&mut c, Command::AssociationReviewPage(page), "");
        }
        command(&mut c, Command::ConfirmAssociation, "");
        assert_eq!(c.screen, Screen::AssociationSaved);
        let saved = c
            .sync_store()
            .association(c.store().unwrap(), &project)
            .unwrap()
            .unwrap();
        assert_eq!(saved.anchor_note_id(), anchor);
        assert!(!saved.remote().is_public_fetch());
        assert!(!format!("{:?}", c.presentation().widgets).contains("Private fixture"));
        assert!(c.back());
        command(&mut c, Command::OpenVaultAssociation, "");
        command(&mut c, Command::SelectAssociationAnchor(anchor), "");
        let pages = c.association_review.as_ref().unwrap().ranges.len();
        for page in 1..pages {
            command(&mut c, Command::AssociationReviewPage(page), "");
        }
        lib.set_project_link(anchor, &project, true, false).unwrap();
        c.execute(Command::ConfirmAssociation, String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::RemoteTreeResult);
        assert_eq!(
            c.sync_store()
                .association(c.store().unwrap(), &project)
                .unwrap()
                .unwrap()
                .revision(),
            saved.revision()
        );
        command(&mut c, Command::Screen(Screen::SyncReadiness), "");
        assert!(c.tree_snapshot.is_none());
        let ready = format!("{:?}", c.presentation().widgets);
        assert!(ready.contains("Saved vault assertion"));
        assert!(ready.contains("No authenticated sync"));
        assert!(ready.contains("Caller-labelled local Git snapshot"));
    }

    #[test]
    fn sync_plan_selects_exact_same_vault_copies_reviews_and_records_only_metadata() {
        use rescue_core::memory_sync_state::SyncNoteChangeKind;
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Workspace");
        let project = c.project().unwrap().id().to_owned();
        let library = c.memory_library();
        let add = |root: &str, doc: &str, path: &str, body: &str| {
            let id = library
                .commit_provider_import(
                    library
                        .prepare_provider_import(
                            "com.example.documents",
                            root,
                            doc,
                            path,
                            body.as_bytes(),
                        )
                        .unwrap(),
                )
                .unwrap()
                .0;
            library.set_project_link(id, &project, false, true).unwrap();
            id
        };
        let anchor = add("root", "note", "Note.md", "fixture note\n");
        let alternate = add("root", "note", "Note.md", "# alternate private body");
        let only = add("root", "only", "Only.md", "# local-only private body");
        let outside = add("other-vault", "outside", "Outside.md", "# outside");
        let extras = (0..8)
            .map(|i| {
                add(
                    "root",
                    &format!("doc-{i}"),
                    &format!("Extra-{i}.md"),
                    &format!("# Extra {i}"),
                )
            })
            .collect::<Vec<_>>();
        let (request, snapshot) = typed_tree_fixture();
        set_typed_tree(&mut c, request, snapshot);
        c.execute(Command::OpenSyncPlan, String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::OpenVaultAssociation, "");
        command(&mut c, Command::SelectAssociationAnchor(anchor), "");
        let pages = c.association_review.as_ref().unwrap().ranges.len();
        for i in 1..pages {
            command(&mut c, Command::AssociationReviewPage(i), "");
        }
        command(&mut c, Command::ConfirmAssociation, "");
        command(&mut c, Command::OpenSyncPlan, "");
        assert_eq!(c.screen, Screen::PlanSelect);
        assert!(c.sync_plan.as_ref().unwrap().selected.is_empty());
        c.execute(Command::ToggleSyncPlanCopy(outside), String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::ToggleSyncPlanCopy(anchor), "");
        c.execute(Command::ToggleSyncPlanCopy(alternate), String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::ToggleSyncPlanCopy(only), "");
        for id in extras.iter().take(6) {
            command(&mut c, Command::ToggleSyncPlanCopy(*id), "");
        }
        c.execute(Command::ToggleSyncPlanCopy(extras[6]), String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.sync_plan.as_ref().unwrap().selected.len(), 8);
        for id in extras.iter().take(6) {
            command(&mut c, Command::ToggleSyncPlanCopy(*id), "");
        }
        command(&mut c, Command::PrepareSyncPlan, "");
        let review = c.sync_plan.as_ref().unwrap().review.as_ref().unwrap();
        assert_eq!(review.comparisons().len(), 2);
        assert_eq!(
            review.comparisons()[0].kind(),
            SyncNoteChangeKind::Identical
        );
        assert_eq!(
            review.comparisons()[1].kind(),
            SyncNoteChangeKind::LocalCopyOnly
        );
        assert!(!review.as_str().contains("local-only private body"));
        let pages = c.sync_plan.as_ref().unwrap().ranges.len();
        assert!(pages > 1);
        c.execute(Command::ConfirmSyncPlan, String::new());
        assert!(!c.error.is_empty());
        assert!(
            c.sync_store()
                .receipts(c.store().unwrap(), &project)
                .unwrap()
                .is_empty()
        );
        if pages > 2 {
            command(&mut c, Command::SyncPlanReviewPage(pages - 1), "");
            assert_eq!(c.sync_plan.as_ref().unwrap().review_page, 0);
        }
        for i in 1..pages {
            command(&mut c, Command::SyncPlanReviewPage(i), "");
        }
        command(&mut c, Command::ConfirmSyncPlan, "");
        assert_eq!(c.screen, Screen::PlanSaved);
        let receipts = c
            .sync_store()
            .receipts(c.store().unwrap(), &project)
            .unwrap();
        assert_eq!(receipts.len(), 1);
        assert_eq!(receipts[0].comparison_counts().unwrap().identical, 1);
        assert_eq!(receipts[0].comparison_counts().unwrap().local_copy_only, 1);
        assert!(format!("{:?}", c.presentation().widgets).contains("No content transferred"));
        assert_eq!(library.get(only).unwrap().body, "# local-only private body");
        assert!(c.back());
        command(&mut c, Command::OpenSyncPlan, "");
        command(&mut c, Command::ToggleSyncPlanCopy(only), "");
        command(&mut c, Command::PrepareSyncPlan, "");
        let pages = c.sync_plan.as_ref().unwrap().ranges.len();
        for i in 1..pages {
            command(&mut c, Command::SyncPlanReviewPage(i), "");
        }
        library
            .set_project_link(only, &project, true, false)
            .unwrap();
        c.execute(Command::ConfirmSyncPlan, String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::RemoteTreeResult);
        assert!(c.sync_plan.is_none());
        assert_eq!(
            c.sync_store()
                .receipts(c.store().unwrap(), &project)
                .unwrap()
                .len(),
            1
        );
        command(&mut c, Command::Screen(Screen::SyncReadiness), "");
        assert!(c.tree_snapshot.is_none());
        command(&mut c, Command::OpenSyncPlanHistory, "");
        let history = format!("{:?}", c.presentation().widgets);
        assert!(history.contains("Plan receipt #1"));
        assert!(history.contains("not transfers"));
        assert!(!history.contains("local-only private body"));
        assert!(c.back());
        assert_eq!(c.screen, Screen::SyncReadiness);
    }

    #[test]
    fn replacement_review_requires_all_pages_and_journals_only_metadata_then_cancels() {
        use rescue_core::memory_sync_state::{SyncAttemptEvidence, SyncAttemptStatus};
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Workspace");
        let project = c.project().unwrap().id().to_owned();
        let lib = c.memory_library();
        let body = format!(
            "# private exact replacement\n{}\u{202e}\n",
            "x".repeat(1300)
        );
        let id = lib
            .commit_provider_import(
                lib.prepare_provider_import(
                    "com.example.documents",
                    "root",
                    "note",
                    "Note.md",
                    body.as_bytes(),
                )
                .unwrap(),
            )
            .unwrap()
            .0;
        lib.set_project_link(id, &project, false, true).unwrap();
        let (request, snapshot) = typed_tree_fixture();
        set_typed_tree(&mut c, request, snapshot);
        command(&mut c, Command::OpenVaultAssociation, "");
        command(&mut c, Command::SelectAssociationAnchor(id), "");
        for i in 1..c.association_review.as_ref().unwrap().ranges.len() {
            command(&mut c, Command::AssociationReviewPage(i), "");
        }
        command(&mut c, Command::ConfirmAssociation, "");
        command(&mut c, Command::OpenSyncPlan, "");
        command(&mut c, Command::ToggleSyncPlanCopy(id), "");
        command(&mut c, Command::PrepareSyncPlan, "");
        c.execute(Command::OpenReplacement(id), String::new());
        assert!(!c.error.is_empty());
        for i in 1..c.sync_plan.as_ref().unwrap().ranges.len() {
            command(&mut c, Command::SyncPlanReviewPage(i), "");
        }
        command(&mut c, Command::OpenReplacement(id), "");
        c.execute(Command::ReplacementField, "ghp_fixture".into());
        assert!(!c.error.is_empty());
        assert!(c.replacement.as_ref().unwrap().fields.is_empty() && c.draft.is_empty());
        for input in [
            "Fixture author",
            "fixture@example.invalid",
            "1700000000",
            "+0800",
            "Reviewed fixture replacement",
        ] {
            command(&mut c, Command::ReplacementField, input);
        }
        assert_eq!(c.screen, Screen::ReplacementReview);
        let r = c.replacement.as_ref().unwrap();
        assert!(r.document.ends_with(&body));
        assert!(r.fields.is_empty());
        let pages = r.ranges.len();
        c.execute(Command::ConfirmReplacement, String::new());
        assert!(!c.error.is_empty());
        assert!(
            c.sync_store()
                .attempts_read_only(c.store().unwrap(), &project)
                .unwrap()
                .is_empty()
        );
        command(&mut c, Command::ReplacementPage(pages - 1), "");
        assert_eq!(c.replacement.as_ref().unwrap().page, 0);
        for i in 1..pages {
            command(&mut c, Command::ReplacementPage(i), "");
        }
        lib.set_project_link(id, &project, true, false).unwrap();
        c.execute(Command::ConfirmReplacement, String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::RemoteTreeResult);
        assert!(c.replacement.is_none());
        assert!(
            c.sync_store()
                .attempts_read_only(c.store().unwrap(), &project)
                .unwrap()
                .is_empty()
        );
        lib.set_project_link(id, &project, false, true).unwrap();
        command(&mut c, Command::OpenSyncPlan, "");
        command(&mut c, Command::ToggleSyncPlanCopy(id), "");
        command(&mut c, Command::PrepareSyncPlan, "");
        for i in 1..c.sync_plan.as_ref().unwrap().ranges.len() {
            command(&mut c, Command::SyncPlanReviewPage(i), "");
        }
        command(&mut c, Command::OpenReplacement(id), "");
        for input in [
            "Fixture author",
            "fixture@example.invalid",
            "1700000000",
            "+0800",
            "Reviewed fixture replacement",
        ] {
            command(&mut c, Command::ReplacementField, input);
        }
        for i in 1..c.replacement.as_ref().unwrap().ranges.len() {
            command(&mut c, Command::ReplacementPage(i), "");
        }
        command(&mut c, Command::ConfirmReplacement, "");
        assert_eq!(c.screen, Screen::ReplacementPlanned);
        assert!(c.replacement.as_ref().unwrap().document.is_empty());
        let journal = c
            .sync_store()
            .attempts_read_only(c.store().unwrap(), &project)
            .unwrap();
        assert_eq!(journal.len(), 1);
        assert_eq!(journal[0].status(), SyncAttemptStatus::Planned);
        assert_eq!(journal[0].evidence(), SyncAttemptEvidence::LocalPlan);
        assert_eq!(lib.get(id).unwrap().body, body);
        command(&mut c, Command::OpenAttemptJournal, "");
        assert!(c.replacement.is_none() && c.tree_snapshot.is_none());
        assert!(!format!("{:?}", c.presentation().widgets).contains("private exact replacement"));
        c.execute(Command::ConfirmCancelAttempt, String::new());
        assert!(!c.error.is_empty());
        command(
            &mut c,
            Command::ReviewCancelAttempt(journal[0].sequence(), journal[0].revision()),
            "",
        );
        assert_eq!(c.screen, Screen::AttemptCancelReview);
        command(&mut c, Command::ConfirmCancelAttempt, "");
        assert_eq!(c.screen, Screen::AttemptJournal);
        assert_eq!(c.attempt_journal[0].status(), SyncAttemptStatus::NotSent);
        assert_eq!(lib.get(id).unwrap().body, body);
    }

    #[cfg(not(feature = "authenticated-git"))]
    #[test]
    fn disabled_build_never_exposes_credential_read_entry() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::SyncReadiness), "");
        assert!(
            !format!("{:?}", c.presentation().widgets)
                .contains("One-time credentialed Git refs read")
        );
        c.execute(Command::OpenAuthenticatedRefs, String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::SyncReadiness);
        c.execute(Command::Screen(Screen::AuthNoteKeepReview), String::new());
        c.execute(Command::Screen(Screen::AuthNoteKept), String::new());
        c.execute(Command::Screen(Screen::AuthNoteReview), String::new());
        c.execute(Command::Screen(Screen::AuthNoteReviewed), String::new());
        c.execute(Command::Screen(Screen::AuthTreeResult), String::new());
        assert_eq!(c.screen, Screen::SyncReadiness);
        c.execute(Command::Screen(Screen::AuthEntry), String::new());
        assert!(!c.error.is_empty());
        assert!(c.auth_target.is_none() && c.auth_pending.is_none());
    }

    #[cfg(feature = "authenticated-git")]
    #[test]
    fn credentialed_ref_ui_requires_review_dedicated_entry_and_exact_mock_ticket() {
        use crate::credential_read::{CredentialReadRegistry, ReadScope};
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::SyncReadiness), "");
        command(&mut c, Command::OpenAuthenticatedRefs, "");
        assert_eq!(c.screen, Screen::AuthTarget);
        c.execute(
            Command::ReviewAuthenticatedTarget,
            "GHp_fixture/notes".into(),
        );
        assert!(!c.error.is_empty());
        assert!(c.auth_target.is_none());
        assert!(!format!("{:?}", c.presentation().widgets).contains("GHp_fixture"));
        c.execute(Command::BeginAuthenticatedRefs, String::new());
        assert!(!c.error.is_empty());
        command(&mut c, Command::ReviewAuthenticatedTarget, "example/notes");
        assert_eq!(c.screen, Screen::AuthReview);
        assert!(
            !c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::CredentialFields { .. }))
        );
        command(&mut c, Command::BeginAuthenticatedRefs, "");
        assert_eq!(c.screen, Screen::AuthEntry);
        let id = c.auth_pending.unwrap();
        assert!(c.presentation().widgets.iter().any(|w|matches!(w,Widget::CredentialFields{request_id,owner,repo,purpose:1,..} if *request_id==id&&owner=="example"&&repo=="notes")));
        assert!(
            !c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::Input { .. } | Widget::ContextInput(..)))
        );
        let mut registry = CredentialReadRegistry::default();
        let token = auth_token(1, id).unwrap();
        let scope = c.auth_scope().unwrap();
        assert!(registry.register(token, scope.clone()));
        assert!(
            registry
                .start(token, &ReadScope::refs("example", "other").unwrap())
                .is_none()
        );
        let ticket = registry.start(token, &scope).unwrap();
        assert!(registry.finish(ticket.reject_credentials()));
        c.finish_authenticated_refs(id + 1, 1, None);
        assert_eq!(c.auth_pending, Some(id));
        let result = registry.take(token);
        c.finish_authenticated_refs(id, 1, result);
        assert_eq!(c.screen, Screen::AuthRefsResult);
        assert!(c.auth_refs.is_none());
        assert!(c.remote_report.is_none());
        assert!(c.auth_pending.is_none());
        assert!(c.auth_notice.contains("invalid"));
        assert!(
            !format!("{:?}", c.presentation().widgets)
                .contains("Credentialed repository references observed")
        );
        assert!(c.back());
        assert!(c.auth_target.is_none() && c.auth_refs.is_none());
    }

    #[cfg(feature = "authenticated-git")]
    #[test]
    fn credentialed_tree_review_uses_fresh_exact_scope_and_drops_stale_result() {
        use crate::credential_read::{CredentialReadRegistry, ReadScope};
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::SyncReadiness), "");
        command(&mut c, Command::OpenAuthenticatedRefs, "");
        command(&mut c, Command::ReviewAuthenticatedTarget, "example/notes");
        command(&mut c, Command::BeginAuthenticatedRefs, "");
        let first = c.auth_pending.unwrap();
        c.finish_authenticated_refs(first, 2, None);
        c.execute(Command::SelectAuthenticatedBranch(0), String::new());
        assert!(!c.error.is_empty());
        assert!(c.auth_branch.is_none());
        // Seed only local fixture scope (not a forged typed credentialed result).
        // Core transport independently exercises actual typed fixture responses.
        let oid = "a".repeat(40);
        c.auth_branch = Some(("topic/review".into(), oid.clone()));
        c.choose_screen(Screen::AuthReview);
        assert!(format!("{:?}", c.presentation().widgets).contains("depth-one"));
        assert!(
            !c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::CredentialFields { .. }))
        );
        command(&mut c, Command::BeginAuthenticatedRefs, "");
        let second = c.auth_pending.unwrap();
        assert!(second > first);
        assert!(c.presentation().widgets.iter().any(|w|matches!(w,Widget::CredentialFields{request_id,owner,repo,branch,oid:tip,purpose:2,..} if *request_id==second && owner=="example" && repo=="notes" && branch=="topic/review" && tip==&oid)));
        let scope = c.auth_scope().unwrap();
        let mut registry = CredentialReadRegistry::default();
        let token = auth_token(1, second).unwrap();
        assert!(registry.register(token, scope.clone()));
        assert!(
            registry
                .start(token, &ReadScope::refs("example", "notes").unwrap())
                .is_none()
        );
        assert!(
            registry
                .start(
                    token,
                    &ReadScope::tree("example", "notes", "topic/review", &"b".repeat(40)).unwrap()
                )
                .is_none()
        );
        let ticket = registry.start(token, &scope).unwrap();
        c.finish_authenticated_refs(first, 1, None);
        assert_eq!(c.auth_pending, Some(second));
        assert!(registry.finish(ticket.reject_credentials()));
        c.finish_authenticated_refs(second, 1, registry.take(token));
        assert_eq!(c.screen, Screen::AuthTreeResult);
        assert!(c.auth_tree.is_none() && c.auth_refs.is_none() && c.remote_report.is_none());
        command(&mut c, Command::AuthRefsPage(usize::MAX), "");
        assert_eq!(c.auth_page, 0);
        assert!(c.discard_auth_state());
        assert!(c.auth_target.is_none() && c.auth_branch.is_none() && c.auth_tree.is_none());
        c.finish_authenticated_refs(second, 1, None);
        assert_eq!(c.screen, Screen::SyncReadiness);
    }

    #[cfg(feature = "authenticated-git")]
    #[test]
    fn credentialed_note_review_coverage_bounds_escaped_pages_and_rejects_skips() {
        let body = format!(
            "first\n{}{}\nlast",
            "🧪".repeat(151),
            "\u{202e}\u{034f}".repeat(200)
        );
        assert!(AuthNoteCoverage::new("").is_none());
        assert!(
            AuthNoteCoverage::new(&"x".repeat(rescue_core::memory_library::MAX_NOTE_BYTES + 1))
                .is_none()
        );
        let mut coverage = AuthNoteCoverage::new(&body).unwrap();
        assert!(coverage.ranges.len() > 2);
        assert_eq!(
            coverage
                .ranges
                .iter()
                .map(|r| &body[r.clone()])
                .collect::<String>(),
            body
        );
        assert!(
            coverage
                .ranges
                .iter()
                .all(|r| r.len() <= 600 && safe_context_text(&body[r.clone()]).len() <= 1200)
        );
        assert!(!coverage.complete(&body, 0));
        assert!(!coverage.visit(coverage.ranges.len() - 1, 0));
        let mut page = 0;
        for next in 1..coverage.ranges.len() {
            assert!(coverage.visit(next, page));
            page = next;
        }
        assert!(coverage.complete(&body, page));
        assert!(!coverage.complete(&body, usize::MAX));
        coverage.ranges[0].end = 0;
        assert!(!coverage.complete(&body, page));
    }

    #[cfg(feature = "authenticated-git")]
    #[test]
    fn credentialed_note_requires_fresh_exact_scope_and_discards_stale_results() {
        use crate::credential_read::{CredentialReadRegistry, ReadScope};
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::SyncReadiness), "");
        command(&mut c, Command::OpenAuthenticatedRefs, "");
        command(&mut c, Command::ReviewAuthenticatedTarget, "example/notes");
        command(&mut c, Command::BeginAuthenticatedRefs, "");
        let first = c.auth_pending.unwrap();
        c.finish_authenticated_refs(first, 2, None);
        c.execute(Command::SelectAuthenticatedNote(0), String::new());
        assert!(!c.error.is_empty());
        assert!(c.auth_note_pick.is_none());
        // Local test scope only; no forged authenticated result or live request.
        // Core transport tests exercise real typed note retrieval fixtures.
        let tip = "a".repeat(40);
        let blob = "b".repeat(40);
        c.auth_branch = Some(("main".into(), tip.clone()));
        c.auth_note_pick = Some(AuthNotePick {
            owner: "example".into(),
            repo: "notes".into(),
            branch: "main".into(),
            commit: tip.clone(),
            path: "Notes/A.md".into(),
            blob: blob.clone(),
            root_tree: "c".repeat(40),
            byte_count: 123,
        });
        c.choose_screen(Screen::AuthReview);
        c.auth_branch = Some(("other".into(), tip.clone()));
        assert!(c.auth_scope().is_none());
        c.auth_branch = Some(("main".into(), tip.clone()));
        assert!(c.auth_scope().is_some());
        assert!(format!("{:?}", c.presentation().widgets).contains("Reviewed path"));
        assert!(
            !c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::CredentialFields { .. }))
        );
        command(&mut c, Command::BeginAuthenticatedRefs, "");
        let second = c.auth_pending.unwrap();
        assert!(second > first);
        assert!(c.presentation().widgets.iter().any(|w|matches!(w,Widget::CredentialFields{request_id,note:Some((path,b)),..} if *request_id==second&&path=="Notes/A.md"&&b==&blob)));
        let scope = c.auth_scope().unwrap();
        let token = auth_token(1, second).unwrap();
        let mut registry = CredentialReadRegistry::default();
        assert!(registry.register(token, scope.clone()));
        assert!(
            registry
                .start(
                    token,
                    &ReadScope::tree("example", "notes", "main", &tip).unwrap()
                )
                .is_none()
        );
        assert!(
            registry
                .start(
                    token,
                    &ReadScope::note("example", "notes", "main", &tip, "Notes/B.md", &blob)
                        .unwrap()
                )
                .is_none()
        );
        let ticket = registry.start(token, &scope).unwrap();
        c.finish_authenticated_refs(first, 1, None);
        assert_eq!(c.auth_pending, Some(second));
        assert!(registry.finish(ticket.reject_credentials()));
        c.finish_authenticated_refs(second, 1, registry.take(token));
        assert_eq!(c.screen, Screen::AuthNoteReview);
        assert!(
            c.auth_note_review.is_none()
                && c.auth_refs.is_none()
                && c.auth_tree.is_none()
                && c.remote_report.is_none()
        );
        c.execute(Command::ConfirmAuthenticatedNote, String::new());
        assert!(!c.error.is_empty());
        c.execute(Command::PrepareAuthenticatedNoteKeep, String::new());
        assert!(!c.error.is_empty());
        c.execute(Command::ConfirmAuthenticatedNoteKeep, String::new());
        assert!(!c.error.is_empty());
        assert!(c.auth_note_keep.is_none() && c.auth_kept_id.is_none());
        assert!(c.discard_auth_state());
        assert!(
            c.auth_note_pick.is_none() && c.auth_note_review.is_none() && c.auth_target.is_none()
        );
        c.finish_authenticated_refs(second, 1, None);
        assert_eq!(c.screen, Screen::SyncReadiness);
        assert!(c.memory_library().list().unwrap().is_empty());
    }

    #[cfg(feature = "authenticated-git")]
    #[test]
    fn credentialed_keep_consent_route_is_not_generic_and_cancel_invalidates_actions() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::SyncReadiness), "");
        c.execute(Command::Screen(Screen::AuthNoteKeepReview), String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::SyncReadiness);
        c.execute(Command::ConfirmAuthenticatedNoteKeep, String::new());
        assert!(!c.error.is_empty());
        // Exercise empty lifecycle state; successful sealed import/reopen is
        // independently tested by rescue-core using the actual mock fetch.
        c.auth_target = Some(("fixture".into(), "repo".into()));
        c.auth_branch = Some(("main".into(), "a".repeat(40)));
        c.choose_screen(Screen::AuthNoteKeepReview);
        assert!(
            !format!("{:?}", c.presentation().widgets)
                .contains("Confirm keep exact restricted private copy")
        );
        c.execute(Command::ConfirmAuthenticatedNoteKeep, String::new());
        assert!(!c.error.is_empty());
        assert!(c.back());
        assert_eq!(c.screen, Screen::SyncReadiness);
        assert!(
            c.auth_note_keep.is_none() && c.auth_note_pick.is_none() && c.auth_kept_id.is_none()
        );
        c.execute(Command::ConfirmAuthenticatedNoteKeep, String::new());
        assert!(!c.error.is_empty());
        let reopened = Controller::new(tmp.path(), true);
        assert!(reopened.memory_library().list().unwrap().is_empty());
        assert!(reopened.auth_note_keep.is_none() && reopened.auth_kept_id.is_none());
        let body = format!("A{}Z", "\u{202e}".repeat(300));
        let ranges = bounded_inert_note_ranges(&body).unwrap();
        assert_eq!(
            ranges.iter().map(|r| &body[r.clone()]).collect::<String>(),
            body
        );
        assert!(
            ranges
                .iter()
                .all(|r| safe_context_text(&body[r.clone()]).len() <= 1200)
        );
    }

    #[cfg(feature = "authenticated-git")]
    #[test]
    fn credentialed_ref_ui_lifecycle_discard_requires_fresh_review_and_never_accepts_late_result() {
        use crate::credential_read::CredentialReadRegistry;
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::SyncReadiness), "");
        command(&mut c, Command::OpenAuthenticatedRefs, "");
        command(&mut c, Command::ReviewAuthenticatedTarget, "example/notes");
        command(&mut c, Command::BeginAuthenticatedRefs, "");
        let id = c.auth_pending.unwrap();
        let token = auth_token(1, id).unwrap();
        let mut registry = CredentialReadRegistry::default();
        let scope = c.auth_scope().unwrap();
        assert!(registry.register(token, scope.clone()));
        let ticket = registry.start(token, &scope).unwrap();
        assert!(registry.cancel(token));
        assert!(c.discard_auth_state());
        assert_eq!(c.screen, Screen::SyncReadiness);
        assert!(c.auth_pending.is_none() && c.auth_target.is_none());
        assert!(!registry.finish(ticket.reject_credentials()));
        c.finish_authenticated_refs(id, 1, None);
        assert_eq!(c.screen, Screen::SyncReadiness);
        command(&mut c, Command::OpenAuthenticatedRefs, "");
        command(&mut c, Command::ReviewAuthenticatedTarget, "example/notes");
        command(&mut c, Command::BeginAuthenticatedRefs, "");
        assert!(c.auth_pending.unwrap() > id);
        c.finish_authenticated_refs(c.auth_pending.unwrap(), 1, None);
        assert_eq!(c.screen, Screen::AuthRefsResult);
        assert!(c.auth_refs.is_none());
        assert!(c.auth_notice.contains("not confirmed"));
        assert_eq!(
            safe_auth_ref_label("refs/heads/ghp_fixture"),
            "[Potential credential-like ref label omitted]"
        );
    }

    #[test]
    fn memory_exposes_sync_readiness_without_claiming_connection() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Workspace");
        command(&mut c, Command::Screen(Screen::Memory), "");
        assert!(
            c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w,Widget::Row(title,_,_,_) if title=="Sync readiness"))
        );
    }

    #[test]
    fn sync_readiness_counts_local_evidence_without_assuming_a_connection() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Workspace");
        let project = c.project().unwrap().id().to_owned();
        let lib = c.memory_library();
        let manual = lib
            .import_at_path(b"# Manual", Some("Notes/Manual.md"))
            .unwrap()
            .0;
        lib.set_project_link(manual, &project, false, true).unwrap();
        let provider = lib
            .prepare_provider_import(
                "com.example.documents",
                "root",
                "doc",
                "Notes/Provider.md",
                b"# Provider",
            )
            .unwrap();
        lib.commit_provider_import(provider).unwrap();
        let (_, candidate) = public_note_fixture("# Historical local Git note");
        let digest = candidate.review().digest().to_owned();
        let approved = candidate.confirm(&digest);
        // The candidate is consuming; capture digest independently before confirmation.
        // This local fixture can never count as a public network observation.
        lib.import_approved_git_note(approved.unwrap()).unwrap();
        command(&mut c, Command::Screen(Screen::Memory), "");
        command(&mut c, Command::Screen(Screen::SyncReadiness), "");
        assert_eq!(
            c.sync_readiness,
            Some(SyncReadinessFacts {
                private_copies: 3,
                project_linked: Some(1),
                manual_copies: 1,
                provider_relative: 1,
                local_git: 1,
                public_git: 0,
                authenticated_git: 0
            })
        );
        let widgets = format!("{:?}", c.presentation().widgets);
        assert!(widgets.contains("No authenticated sync"));
        assert!(widgets.contains("Simulation"));
        assert!(widgets.contains("historical public GitHub snapshot"));
        assert!(!widgets.contains("Historical local Git note"));
        assert!(!widgets.contains("Notes/Manual.md"));
        assert!(
            !c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::Input { .. } | Widget::ContextInput(..)))
        );
        lib.import(b"# Another local note").unwrap();
        command(&mut c, Command::RefreshSyncReadiness, "");
        assert_eq!(c.sync_readiness.as_ref().unwrap().private_copies, 4);
        assert!(c.back());
        assert_eq!(c.screen, Screen::Memory);
        assert!(c.sync_readiness.is_none());
    }

    #[test]
    fn sync_readiness_unknown_storage_is_not_a_zero_count() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        c.memory_library().import(b"# Existing").unwrap();
        let path = tmp.path().join(".memory-library.json");
        std::fs::write(&path, b"invalid snapshot").unwrap();
        command(&mut c, Command::Screen(Screen::SyncReadiness), "");
        assert!(c.sync_readiness.is_none());
        let widgets = format!("{:?}", c.presentation().widgets);
        assert!(widgets.contains("Counts cannot be verified"));
        assert!(!widgets.contains("0 stored locally"));
        assert_eq!(std::fs::read(path).unwrap(), b"invalid snapshot");
    }

    #[test]
    fn export_host_presentation_fixtures() {
        fn escape(s: &str) -> String {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
        }
        fn dump(p: Presentation, name: &str, out: &mut String) {
            use std::fmt::Write;
            writeln!(out, "<section class=fixture><h2>{}</h2><article class=phone><header>╱ Agent Rescue</header><main>", escape(name)).unwrap();
            if !matches!(p.title, "Overview" | "Task details" | "Recovery queue") {
                writeln!(out, "<h1>{}</h1>", escape(p.title)).unwrap();
            }
            let mut nav = String::new();
            for w in p.widgets {
                match w {
                    Widget::Text(t, role) => writeln!(out,"<div class='text role{}{}'>{}</div>",role,if t.starts_with("# Agent Rescue task history\n"){" markdown"}else{""},escape(&t)),
                    Widget::Input{label,value,numeric:_} => writeln!(out,"<label>{}<input value=\"{}\" readonly></label>",escape(label),escape(&value)),
                    Widget::Button(t, cmd) => writeln!(out,"<div class='button {}'>{}<span>→</span></div>",if primary_action(&cmd){"primary"}else{""},escape(&t)),
                    Widget::SecondaryButton(t,cmd)=>{assert!(matches!(cmd,Command::Screen(Screen::NewTask)));writeln!(out,"<div class=button>{}</div>",escape(&t))},
                    Widget::Nav(t,_,selected) => writeln!(nav,"<span class='{}'>{}</span>",if selected{"selected"}else{""},escape(&t)),
                    Widget::Row(t,d,b,_) => writeln!(out,"<div class=row><strong>{}</strong><small>{}</small><em>{}</em></div>",escape(&t),escape(&d),escape(&b)),
                    Widget::InfoRow(t,d,b) | Widget::FocusRow(t,d,b) => writeln!(out,"<div class='{}'><strong>{}</strong><small>{}</small><em>{}</em></div>",if d.starts_with("Workspace · revision "){"workspace"}else{"row"},escape(&t),escape(&d),escape(&b)),
                    Widget::Workload(counts) => {
                        let labels=["Pending","Running","Interrupted","Completed","Failed","Cancelled"];
                        let visible=labels.iter().zip(counts).filter(|(_,n)|*n>0).map(|(l,n)|format!("{l} {n}")).collect::<Vec<_>>().join(" · ");
                        writeln!(out,"<div class=row><strong>{} recorded tasks</strong><small>{}</small></div>",counts.iter().sum::<usize>(),escape(&visible))
                    }
                    Widget::Event(t,d,seq) => writeln!(out,"<div class=event><strong>{}</strong><small>{}</small><em>{}</em></div>",escape(&t),escape(&d),escape(&seq)),
                    Widget::Choice(t,_,selected) => writeln!(out,"<div class='row'><strong>{}</strong><small>{}</small></div>",escape(&t),if selected{"Selected"}else{"Not selected"}),
                    Widget::Check(t,cmd,selected)=>{assert!(matches!(cmd,Command::ToggleDependency(_) | Command::SelectContextNote(_) | Command::ToggleSyncPlanCopy(_)));writeln!(out,"<div class=row><strong>{}</strong><small>{}</small></div>",escape(&t),if selected{"Checked"}else{"Unchecked"})},
                    #[cfg(feature="authenticated-git")]
                    Widget::CredentialFields{..}=>writeln!(out,"<div class=row>Dedicated masked credential fields (not populated)</div>"),
                    #[cfg(feature="relay-pairing-client")]
                    Widget::PairingFingerprintField{..}|Widget::PairingCodeField{..}=>writeln!(out,"<div class=row>Dedicated masked pairing field (not populated)</div>"),
                    Widget::ContextInput(label,value)=>writeln!(out,"<label>{}<textarea readonly>{}</textarea></label>",escape(&label),escape(&value)),
                    Widget::Progress(v)=>writeln!(out,"<div class=row><strong>Reported progress</strong><small>{}</small></div>",v.map(|n|format!("{n}%")).unwrap_or("Not reported".into())),
                    Widget::Toolbar(t,_) => { assert_eq!(t,"Settings"); Ok(()) },
                    Widget::Step(t,d,done,active) => writeln!(out,"<div class='step {}'><strong>{}</strong><small>{}</small></div>",if done{"done"}else if active{"active"}else{""},escape(&t),escape(&d)),
                }.unwrap();
            }
            writeln!(out, "</main><nav>{nav}</nav></article></section>").unwrap();
        }
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        let mut out = String::new();
        dump(c.presentation(), "Projects / first launch", &mut out);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        dump(c.presentation(), "Project creation", &mut out);
        command(&mut c, Command::CreateProject, "Workshop");
        dump(c.presentation(), "Overview / empty", &mut out);
        command(&mut c, Command::Screen(Screen::Memory), "");
        dump(c.presentation(), "Memory / empty", &mut out);
        command(&mut c, Command::Screen(Screen::SyncReadiness), "");
        dump(c.presentation(), "Memory / sync readiness", &mut out);
        #[cfg(feature = "authenticated-git")]
        {
            command(&mut c, Command::OpenAuthenticatedRefs, "");
            dump(
                c.presentation(),
                "Credentialed refs / target label",
                &mut out,
            );
            command(&mut c, Command::ReviewAuthenticatedTarget, "example/notes");
            dump(
                c.presentation(),
                "Credentialed refs / explicit scope review",
                &mut out,
            );
            command(&mut c, Command::BeginAuthenticatedRefs, "");
            dump(
                c.presentation(),
                "Credentialed refs / masked entry placeholder",
                &mut out,
            );
            assert!(c.discard_auth_state());
        }
        assert!(c.back());
        command(&mut c, Command::Screen(Screen::RemoteRefs), "");
        dump(c.presentation(), "Public Git / ready", &mut out);
        command(&mut c, Command::CheckRemote, "owner/repo");
        dump(c.presentation(), "Public Git / waiting", &mut out);
        command(&mut c, Command::DiscardRead, "");
        command(&mut c, Command::Screen(Screen::RemoteRefs), "");
        dump(c.presentation(), "Public Git / discarded", &mut out);
        c.finish_remote(b"");
        command(&mut c, Command::CheckRemote, "owner/repo");
        let oid = "a".repeat(40);
        let line = format!("{oid} HEAD\0symref=HEAD:refs/heads/main object-format=sha1\n");
        let branch = format!("{oid} refs/heads/main\n");
        let advertisement = format!(
            "001e# service=git-upload-pack\n0000{:04x}{line}{:04x}{branch}0000",
            line.len() + 4,
            branch.len() + 4
        );
        c.finish_remote(advertisement.as_bytes());
        dump(c.presentation(), "Public Git / observed", &mut out);
        command(&mut c, Command::ReviewRemoteTree("main".into()), "");
        dump(c.presentation(), "Public Git / tree review", &mut out);
        command(&mut c, Command::BeginRemoteTree, "");
        dump(c.presentation(), "Public Git / tree waiting", &mut out);
        let json =
            serde_json::to_string(&sample_tree_report(c.tree_request.as_ref().unwrap())).unwrap();
        c.finish_remote_tree(&json, 1);
        dump(c.presentation(), "Public Git / tree candidates", &mut out);
        command(&mut c, Command::RemoteTreePage(1), "");
        dump(
            c.presentation(),
            "Public Git / tree candidates page 2",
            &mut out,
        );
        assert!(c.back());
        let git_tmp = tempfile::tempdir().unwrap();
        let mut git_fixture = Controller::new(git_tmp.path(), true);
        let (pick, candidate) = public_note_fixture(
            "# Selected fixture note\nLocal test snapshot reviewed before private copy",
        );
        show_note_fixture_tree(&mut git_fixture, &pick);
        command(
            &mut git_fixture,
            Command::ReviewPublicNote(pick.path.clone()),
            "",
        );
        dump(
            git_fixture.presentation(),
            "Local Git fixture / note request",
            &mut out,
        );
        command(&mut git_fixture, Command::BeginPublicNote, "");
        dump(
            git_fixture.presentation(),
            "Local Git fixture / note waiting",
            &mut out,
        );
        let id = git_fixture.public_note_pending.unwrap();
        git_fixture.finish_public_note(id, Some(candidate), 1);
        dump(
            git_fixture.presentation(),
            "Local Git fixture / exact note review",
            &mut out,
        );
        command(&mut git_fixture, Command::ApprovePublicNote, "");
        dump(
            git_fixture.presentation(),
            "Local Git fixture / private note saved",
            &mut out,
        );
        command(&mut git_fixture, Command::OpenImportedGitCopy, "");
        dump(
            git_fixture.presentation(),
            "Local Git fixture / saved provenance",
            &mut out,
        );
        command(&mut git_fixture, Command::ReviewPrivateNoteExport, "");
        dump(
            git_fixture.presentation(),
            "Private export / exact review",
            &mut out,
        );
        view_all_private_export_pages(&mut git_fixture);
        command(&mut git_fixture, Command::BeginExport, "");
        dump(
            git_fixture.presentation(),
            "Private export / waiting picker",
            &mut out,
        );
        assert!(git_fixture.approved_markdown().is_some());
        git_fixture.finish_export(1);
        dump(
            git_fixture.presentation(),
            "Private export / confirmed host result",
            &mut out,
        );
        assert!(git_fixture.back());
        dump(
            git_fixture.presentation(),
            "Local Git fixture / library",
            &mut out,
        );

        command(&mut c, Command::Screen(Screen::GitSnapshot), "");
        dump(c.presentation(), "Git snapshot / ready", &mut out);
        command(
            &mut c,
            Command::BeginGitIndex(rescue_core::git_index::ObjectFormat::Sha1),
            "",
        );
        dump(c.presentation(), "Git snapshot / waiting", &mut out);
        command(&mut c, Command::DiscardRead, "");
        command(&mut c, Command::Screen(Screen::GitSnapshot), "");
        dump(c.presentation(), "Git snapshot / discarded", &mut out);
        c.finish_git_index(b"", 0);
        command(
            &mut c,
            Command::BeginGitIndex(rescue_core::git_index::ObjectFormat::Sha256),
            "",
        );
        c.finish_git_index(b"", 1);
        dump(c.presentation(), "Git snapshot / invalid", &mut out);
        command(&mut c, Command::Screen(Screen::Notes), "");
        dump(c.presentation(), "Notes / empty", &mut out);
        command(&mut c, Command::Screen(Screen::VaultSourcePath), "");
        dump(c.presentation(), "Vault source / path", &mut out);
        command(&mut c, Command::BeginVaultSource, "Plans/Note.md");
        dump(c.presentation(), "Vault source / waiting", &mut out);
        c.finish_vault_source(
            "com.example.documents",
            "private:root",
            "private:note",
            "Plans/Note.md",
            "# Selected note\nReview only",
            1,
        );
        dump(c.presentation(), "Vault source / review", &mut out);
        command(&mut c, Command::CancelVaultSource, "");
        dump(c.presentation(), "Vault source / discarded", &mut out);
        command(&mut c, Command::BeginImport, "");
        c.finish_import(
            "# Character pipeline\n\nReview topology before rigging.\n[[Animation notes]] [[Material checklist]] [[Rig draft]]",
            1,
        );
        dump(c.presentation(), "Notes / imported", &mut out);
        command(&mut c, Command::SearchNotes, "character");
        dump(c.presentation(), "Notes / search", &mut out);
        command(&mut c, Command::OpenNote(1), "");
        dump(c.presentation(), "Note / read", &mut out);
        c.memory_library()
            .import(b"# Animation notes\n[[Character pipeline]]")
            .unwrap();
        c.memory_library()
            .import(b"# Rig draft\n<<<<<<< HEAD\nFirst draft\n=======\nAlternate draft\n>>>>>>> branch\n")
            .unwrap();
        c.memory_library()
            .import(b"# Rig draft\nSecond draft")
            .unwrap();
        command(&mut c, Command::OpenRelationships, "");
        dump(c.presentation(), "Note / relationships", &mut out);
        command(
            &mut c,
            Command::FollowTitle("Animation notes".into(), 2),
            "",
        );
        dump(c.presentation(), "Linked note / read", &mut out);
        assert!(c.back());
        dump(c.presentation(), "Note / relationships return", &mut out);
        command(&mut c, Command::Screen(Screen::Note), "");
        command(&mut c, Command::OpenCompare, "");
        dump(c.presentation(), "Compare / choose", &mut out);
        command(&mut c, Command::CompareWith(3), "");
        dump(c.presentation(), "Compare / result", &mut out);
        command(&mut c, Command::Screen(Screen::Note), "");
        command(&mut c, Command::ConfirmRemoveNote, "");
        dump(c.presentation(), "Note / remove confirmation", &mut out);
        command(&mut c, Command::Screen(Screen::Notes), "");
        command(&mut c, Command::Screen(Screen::Memory), "");
        command(
            &mut c,
            Command::Action(Action::Navigate(Route::Dashboard)),
            "",
        );
        command(&mut c, Command::Screen(Screen::NewAgent), "");
        dump(c.presentation(), "Register agent", &mut out);
        command(&mut c, Command::CreateAgent, "Alpha simulator");
        command(&mut c, Command::Screen(Screen::NewAgent), "");
        command(&mut c, Command::CreateAgent, "Beta simulator");
        command(&mut c, Command::Action(Action::Navigate(Route::Agents)), "");
        dump(c.presentation(), "Agents / populated", &mut out);
        command(&mut c, Command::Action(Action::Navigate(Route::Tasks)), "");
        dump(c.presentation(), "Tasks / empty", &mut out);
        command(&mut c, Command::Screen(Screen::NewTask), "");
        dump(c.presentation(), "New task", &mut out);
        command(&mut c, Command::CreateTask, "Refine mesh importer");
        command(&mut c, Command::Screen(Screen::NewTask), "");
        command(&mut c, Command::CreateTask, "Validate export");
        command(&mut c, Command::Screen(Screen::Memory), "");
        dump(c.presentation(), "Memory / local history", &mut out);
        command(&mut c, Command::SearchHistory, "mesh");
        dump(c.presentation(), "Memory / search", &mut out);
        command(&mut c, Command::ReviewExport, "");
        dump(c.presentation(), "Export / review", &mut out);
        command(&mut c, Command::Screen(Screen::Memory), "");
        command(&mut c, Command::Action(Action::Navigate(Route::Tasks)), "");
        command(&mut c, Command::Action(Action::SelectTask(0)), "");
        command(&mut c, Command::Screen(Screen::RenameTask), "");
        dump(c.presentation(), "Rename task", &mut out);
        command(&mut c, Command::Screen(Screen::Main), "");
        command(&mut c, Command::Screen(Screen::Dependencies), "");
        dump(c.presentation(), "Dependency editor", &mut out);
        command(&mut c, Command::ToggleDependency("task-2".into()), "");
        dump(c.presentation(), "Prerequisite selected", &mut out);
        assert!(c.back());
        command(&mut c, Command::Screen(Screen::Assignment), "");
        dump(c.presentation(), "Agent picker", &mut out);
        command(&mut c, Command::AssignSelected("sim-1".into()), "");
        let project = c.project().unwrap().id().to_owned();
        c.memory_library()
            .set_project_link(1, &project, false, true)
            .unwrap();
        command(&mut c, Command::OpenContext, "");
        dump(c.presentation(), "Context / select", &mut out);
        command(&mut c, Command::SelectContextNote(1), "");
        dump(c.presentation(), "Context / selected", &mut out);
        command(&mut c, Command::PrepareContext, "");
        dump(c.presentation(), "Context / exact preview", &mut out);
        let pages = c.context_review.as_ref().unwrap().ranges.len();
        for page in 1..pages {
            command(&mut c, Command::ContextReviewPage(page), "");
        }
        dump(c.presentation(), "Context / ready for approval", &mut out);
        command(&mut c, Command::ApproveContext, "");
        dump(c.presentation(), "Context / local approval", &mut out);
        assert!(c.back());
        command(&mut c, Command::OpenContextHistory, "");
        dump(c.presentation(), "Context / preparation history", &mut out);
        assert!(c.back());

        command(&mut c, Command::Action(Action::Start), "");
        command(&mut c, Command::Screen(Screen::Progress), "");
        dump(c.presentation(), "Report progress", &mut out);
        command(&mut c, Command::SaveProgress, "40");
        command(&mut c, Command::Action(Action::Interrupt), "");
        dump(c.presentation(), "Interrupted task", &mut out);
        command(&mut c, Command::Screen(Screen::CheckpointSummary), "");
        dump(c.presentation(), "Checkpoint summary", &mut out);
        command(
            &mut c,
            Command::CheckpointContinue,
            "Geometry validated; export test pending",
        );
        dump(c.presentation(), "Next action", &mut out);
        command(&mut c, Command::CheckpointSave, "Run the export fixture");
        dump(c.presentation(), "Saved checkpoint", &mut out);
        command(&mut c, Command::Screen(Screen::Handoff), "");
        dump(c.presentation(), "Handoff recipient", &mut out);
        assert!(c.back());
        command(
            &mut c,
            Command::Action(Action::Navigate(Route::Dashboard)),
            "",
        );
        dump(c.presentation(), "Overview / recovery", &mut out);
        command(&mut c, Command::Screen(Screen::Recovery), "");
        dump(c.presentation(), "Recovery queue", &mut out);
        command(&mut c, Command::Action(Action::Navigate(Route::Tasks)), "");
        dump(c.presentation(), "Tasks / populated", &mut out);
        command(&mut c, Command::Screen(Screen::Settings), "");
        dump(c.presentation(), "Settings", &mut out);
        assert!(out.contains("Refine mesh importer"));
        assert!(out.contains("Recovery"));
        if let Some(path) = std::env::var_os("AGENT_RESCUE_HOST_FIXTURES") {
            std::fs::write(path, out).unwrap();
        }
    }
    #[test]
    fn comparison_explicit_stale_and_non_mutating() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::Notes), "");
        let a = c.memory_library().import(b"# A\nold\n").unwrap().0;
        let b = c
            .memory_library()
            .import(b"# A\nnew\n<<<<<<< HEAD\n")
            .unwrap()
            .0;
        command(&mut c, Command::Screen(Screen::Notes), "");
        command(&mut c, Command::OpenNote(a), "");
        command(&mut c, Command::OpenCompare, "");
        assert_eq!(c.compare_candidates.len(), 1);
        command(&mut c, Command::CompareWith(b), "");
        let (_, r) = c.compare_result.as_ref().unwrap();
        assert_eq!(r.common_prefix_lines, 1);
        assert_eq!(r.right_possible_markers, 1);
        assert_eq!(c.memory_library().get(a).unwrap().body, "# A\nold\n");
        assert_eq!(
            c.memory_library().get(b).unwrap().body,
            "# A\nnew\n<<<<<<< HEAD\n"
        );
        command(&mut c, Command::OpenCompare, "");
        c.memory_library().remove(b).unwrap();
        c.execute(Command::CompareWith(b), String::new());
        assert!(!c.error.is_empty());
        assert!(c.compare_result.is_none());
    }
    #[test]
    fn note_relationship_navigation_and_stale_target() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Workspace");
        command(&mut c, Command::Screen(Screen::Notes), "");
        let a = c
            .memory_library()
            .import(b"# A\n[[Guide]] [[Missing]]")
            .unwrap()
            .0;
        let guide = c.memory_library().import(b"# Guide\n[[A]]").unwrap().0;
        command(&mut c, Command::Screen(Screen::Notes), "");
        command(&mut c, Command::OpenNote(a), "");
        command(&mut c, Command::OpenRelationships, "");
        assert!(
            c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w,Widget::Row(_,_,_,Command::FollowTitle(_,id)) if *id==guide))
        );
        command(&mut c, Command::FollowTitle("Guide".into(), guide), "");
        assert_eq!(c.selected_note.as_ref().unwrap().id, guide);
        assert!(c.back());
        assert_eq!(c.screen, Screen::Relationships);
        assert_eq!(c.selected_note.as_ref().unwrap().id, a);
        c.memory_library()
            .import(b"# Guide\nDuplicate title")
            .unwrap();
        c.execute(Command::FollowTitle("Guide".into(), guide), String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.selected_note.as_ref().unwrap().id, a);
        c.memory_library().remove(guide).unwrap();
        c.execute(Command::FollowTitle("Guide".into(), guide), String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.selected_note.as_ref().unwrap().id, a);
    }
    #[test]
    fn imported_note_lifecycle_is_private_and_persists() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Workspace");
        command(&mut c, Command::Screen(Screen::Memory), "");
        command(&mut c, Command::ReviewExport, "");
        let before = c.export_preview.as_ref().unwrap().markdown().to_owned();
        command(&mut c, Command::Screen(Screen::Memory), "");
        command(&mut c, Command::Screen(Screen::Notes), "");
        command(&mut c, Command::BeginImport, "");
        c.finish_import("private ignored", 0);
        assert!(c.notes.is_empty());
        c.finish_import("late callback", 1);
        assert!(c.notes.is_empty());
        command(&mut c, Command::BeginImport, "");
        c.finish_import("# Café\nPRIVATE_CANARY\n[link](https://example.com)", 1);
        assert_eq!(c.notes.len(), 1);
        let id = c.notes[0].id;
        command(&mut c, Command::SearchNotes, "CAFÉ");
        assert_eq!(c.notes.len(), 1);
        command(&mut c, Command::OpenNote(id), "");
        assert!(
            c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w,Widget::Text(t,_) if t.contains("PRIVATE_CANARY")))
        );
        command(&mut c, Command::ConfirmRemoveNote, "");
        assert!(c.back());
        assert!(c.memory_library().get(id).is_ok());
        command(&mut c, Command::Screen(Screen::Memory), "");
        command(&mut c, Command::ReviewExport, "");
        assert_eq!(c.export_preview.as_ref().unwrap().markdown(), before);
        let mut reopened = Controller::new(tmp.path(), false);
        command(
            &mut reopened,
            Command::OpenProject(c.project().unwrap().id().to_owned()),
            "",
        );
        command(&mut reopened, Command::Screen(Screen::Notes), "");
        assert_eq!(reopened.notes.len(), 1);
        command(&mut reopened, Command::OpenNote(id), "");
        command(&mut reopened, Command::ConfirmRemoveNote, "");
        command(&mut reopened, Command::RemoveSelectedNote, "");
        assert!(reopened.notes.is_empty());
    }
    #[test]
    fn note_read_pagination_preserves_unicode() {
        let body = "a日本語🌿".repeat(2000);
        let (_, pages) = Controller::note_page_text(&body, 0);
        let rebuilt = (0..pages)
            .map(|p| Controller::note_page_text(&body, p).0)
            .collect::<String>();
        assert_eq!(body, rebuilt);
    }

    #[test]
    fn local_memory_search_and_reviewed_export_lifecycle() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "PRIVATE workspace");
        for name in ["Café model", "Private task"] {
            command(&mut c, Command::Screen(Screen::NewTask), "");
            command(&mut c, Command::CreateTask, name);
        }
        command(&mut c, Command::Screen(Screen::Memory), "");
        command(&mut c, Command::SearchHistory, "CAFÉ");
        assert_eq!(
            c.presentation()
                .widgets
                .iter()
                .filter(|w| matches!(w, Widget::Event(_, _, _)))
                .count(),
            1
        );
        assert!(
            c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w,Widget::Event(title,_,_) if title=="Café model"))
        );
        command(&mut c, Command::ClearHistorySearch, "");
        assert_eq!(
            c.presentation()
                .widgets
                .iter()
                .filter(|w| matches!(w, Widget::Event(_, _, _)))
                .count(),
            2
        );
        command(&mut c, Command::ReviewExport, "");
        let preview = c.export_preview.as_ref().unwrap().markdown().to_owned();
        assert!(!preview.contains("PRIVATE"));
        assert!(!preview.contains("Café"));
        assert!(!preview.contains("Private task"));
        assert!(
            c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w,Widget::Text(t,_) if t==&preview))
        );
        assert!(c.approved_markdown().is_none());
        command(&mut c, Command::BeginExport, "");
        c.finish_export(0);
        assert!(c.export_notice.contains("cancelled"));
        assert!(c.approved_markdown().is_none());
        command(&mut c, Command::ReviewExport, "");
        command(&mut c, Command::BeginExport, "");
        assert_eq!(c.approved_markdown().as_deref(), Some(preview.as_str()));
        assert!(c.approved_markdown().is_none());
        c.finish_export(1);
        assert!(c.export_notice.contains("GitSync is separate"));
        c.finish_export(2);
        assert!(c.export_notice.contains("saved"));
    }
    #[test]
    fn export_refuses_stale_picker_and_bogus_success() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Workspace");
        command(&mut c, Command::Screen(Screen::Memory), "");
        command(&mut c, Command::ReviewExport, "");
        command(&mut c, Command::BeginExport, "");
        let p = c.project().unwrap().clone();
        let mut changed = p.clone();
        changed.add_task("added", "Other writer").unwrap();
        c.store()
            .unwrap()
            .save(&changed, Some(p.revision()))
            .unwrap();
        assert!(c.approved_markdown().is_none());
        c.finish_export(3);
        assert!(c.export_notice.contains("History changed"));
        command(&mut c, Command::ReviewExport, "");
        command(&mut c, Command::BeginExport, "");
        c.finish_export(1);
        assert!(c.export_notice.contains("not confirmed"));
        command(&mut c, Command::ReviewExport, "");
        assert!(c.back());
        assert!(c.export_preview.is_none());
        assert!(c.approved_markdown().is_none());
    }

    #[test]
    fn custom_checkpoint_survives_reopen_and_is_used_by_selected_handoff() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Checkpoint");
        for name in ["Alpha", "Beta"] {
            command(&mut c, Command::Screen(Screen::NewAgent), "");
            command(&mut c, Command::CreateAgent, name);
        }
        command(&mut c, Command::Screen(Screen::NewTask), "");
        command(&mut c, Command::CreateTask, "Work");
        command(&mut c, Command::Action(Action::SelectTask(0)), "");
        command(&mut c, Command::Screen(Screen::Assignment), "");
        command(&mut c, Command::AssignSelected("sim-1".into()), "");
        command(&mut c, Command::Action(Action::Start), "");
        command(&mut c, Command::Action(Action::Interrupt), "");
        let revision = c.project().unwrap().revision();
        command(&mut c, Command::Screen(Screen::CheckpointSummary), "");
        command(
            &mut c,
            Command::CheckpointContinue,
            "Reviewed geometry\nOne failure remains",
        );
        c.execute(Command::CheckpointSave, String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::CheckpointNext);
        command(&mut c, Command::CheckpointSave, "Rerun the fixture");
        assert_eq!(c.project().unwrap().revision(), revision);
        let project_id = c.project().unwrap().id().to_owned();
        let mut reopened = Controller::new(tmp.path(), true);
        command(&mut reopened, Command::OpenProject(project_id), "");
        command(
            &mut reopened,
            Command::OpenRecoveryTask("task-1".into()),
            "",
        );
        command(&mut reopened, Command::ReviewCheckpoint, "");
        command(&mut reopened, Command::OpenCheckpoint(revision), "");
        assert_eq!(
            reopened
                .checkpoint_review
                .as_ref()
                .unwrap()
                .context()
                .summary,
            "Reviewed geometry\nOne failure remains"
        );
        assert!(reopened.back());
        command(&mut reopened, Command::Screen(Screen::Handoff), "");
        command(&mut reopened, Command::HandoffSelected("sim-2".into()), "");
        let receipt = reopened.ui.last_handoff.as_ref().unwrap();
        assert_eq!(receipt.package.context().next_action, "Rerun the fixture");
        assert_eq!(
            reopened.ui.current_task().unwrap().state(),
            TaskState::Interrupted
        );
    }

    #[test]
    fn explicit_handoff_receipt_and_ownership_history_persist() {
        use rescue_core::tasks::ActivityKind;
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Handoff");
        for name in ["Alpha", "Beta", "Gamma"] {
            command(&mut c, Command::Screen(Screen::NewAgent), "");
            command(&mut c, Command::CreateAgent, name);
        }
        command(&mut c, Command::Screen(Screen::NewTask), "");
        command(&mut c, Command::CreateTask, "Work");
        command(&mut c, Command::Action(Action::SelectTask(0)), "");
        command(&mut c, Command::Screen(Screen::Assignment), "");
        command(&mut c, Command::AssignSelected("sim-1".into()), "");
        command(&mut c, Command::Action(Action::Start), "");
        command(&mut c, Command::Action(Action::Interrupt), "");
        command(&mut c, Command::Screen(Screen::Handoff), "");
        assert!(
            c.presentation().widgets.iter().any(
                |w| matches!(w,Widget::Row(_,_,_,Command::HandoffSelected(id)) if id=="sim-3")
            )
        );
        assert!(c.back());
        assert_eq!(
            c.project().unwrap().agents().assignee("task-1"),
            Some("sim-1")
        );
        command(&mut c, Command::Screen(Screen::Handoff), "");
        command(&mut c, Command::HandoffSelected("sim-3".into()), "");
        assert_eq!(c.ui.current_task().unwrap().state(), TaskState::Interrupted);
        assert_eq!(c.ui.last_handoff.as_ref().unwrap().to_agent, "sim-3");
        command(&mut c, Command::Action(Action::Start), "");
        command(&mut c, Command::Action(Action::Complete), "");
        let saved = c.store().unwrap().load(c.project().unwrap().id()).unwrap();
        for kind in [
            ActivityKind::Assigned,
            ActivityKind::HandedOff,
            ActivityKind::Released,
        ] {
            assert!(saved.workflow().events().iter().any(|e| e.kind == kind));
        }
        command(&mut c, Command::Screen(Screen::NewTask), "");
        command(&mut c, Command::CreateTask, "Reuse");
        command(&mut c, Command::Action(Action::SelectTask(1)), "");
        command(&mut c, Command::Screen(Screen::Assignment), "");
        command(&mut c, Command::AssignSelected("sim-3".into()), "");
        assert_eq!(
            c.project().unwrap().agents().assignee("task-2"),
            Some("sim-3")
        );
    }

    #[test]
    fn dependency_draft_stale_save_keeps_other_writer() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Tasks");
        for name in ["Prerequisite", "Dependent"] {
            command(&mut c, Command::Screen(Screen::NewTask), "");
            command(&mut c, Command::CreateTask, name);
        }
        command(&mut c, Command::Action(Action::SelectTask(1)), "");
        command(&mut c, Command::Screen(Screen::Dependencies), "");
        command(&mut c, Command::ToggleDependency("task-1".into()), "");
        let mut external = c.project().unwrap().clone();
        let rev = external.revision();
        external.rename_task("task-1", "External edit").unwrap();
        c.store().unwrap().save(&external, Some(rev)).unwrap();
        c.execute(Command::SaveDependencies, String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::Dependencies);
        let persisted = c.store().unwrap().load(external.id()).unwrap();
        assert_eq!(persisted.tasks()[0].title(), "External edit");
        assert!(persisted.workflow().dependencies("task-2").is_empty());
        assert!(c.back());
    }
    #[test]
    fn dependency_editor_assignment_and_readiness() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Tasks");
        for name in ["First", "Second"] {
            command(&mut c, Command::Screen(Screen::NewAgent), "");
            command(&mut c, Command::CreateAgent, name);
        }
        for name in ["Prepare assets", "Export model"] {
            command(&mut c, Command::Screen(Screen::NewTask), "");
            command(&mut c, Command::CreateTask, name);
        }
        command(&mut c, Command::Action(Action::SelectTask(1)), "");
        command(&mut c, Command::Screen(Screen::Dependencies), "");
        assert!(c.presentation().widgets.iter().any(
            |w| matches!(w,Widget::Check(_,Command::ToggleDependency(id),false) if id=="task-1")
        ));
        command(&mut c, Command::ToggleDependency("task-1".into()), "");
        command(&mut c, Command::SaveDependencies, "");
        assert_eq!(
            c.project().unwrap().workflow().dependencies("task-2"),
            ["task-1"]
        );
        let rev = c.project().unwrap().revision();
        command(&mut c, Command::Screen(Screen::Dependencies), "");
        command(&mut c, Command::SaveDependencies, "");
        assert_eq!(c.project().unwrap().revision(), rev);
        command(&mut c, Command::Screen(Screen::Assignment), "");
        command(&mut c, Command::AssignSelected("sim-2".into()), "");
        assert_eq!(
            c.project().unwrap().agents().assignee("task-2"),
            Some("sim-2")
        );
        assert!(
            !c.ui
                .details_actions()
                .iter()
                .flatten()
                .any(|(a, _)| *a == Action::Start)
        );
        command(&mut c, Command::ReleaseAssigned, "");
        assert!(c.project().unwrap().agents().assignee("task-2").is_none());
        command(&mut c, Command::Action(Action::SelectTask(0)), "");
        command(&mut c, Command::Screen(Screen::Dependencies), "");
        command(&mut c, Command::ToggleDependency("task-2".into()), "");
        let before = c.project().unwrap().revision();
        c.execute(Command::SaveDependencies, String::new());
        assert!(!c.error.is_empty());
        assert_eq!(c.project().unwrap().revision(), before);
        assert!(c.back());
        command(&mut c, Command::Screen(Screen::Assignment), "");
        command(&mut c, Command::AssignSelected("sim-1".into()), "");
        command(&mut c, Command::Action(Action::Start), "");
        command(&mut c, Command::Action(Action::Complete), "");
        command(&mut c, Command::Action(Action::SelectTask(1)), "");
        command(&mut c, Command::Screen(Screen::Assignment), "");
        command(&mut c, Command::AssignSelected("sim-2".into()), "");
        assert!(
            c.ui.details_actions()
                .iter()
                .flatten()
                .any(|(a, _)| *a == Action::Start)
        );
        let saved = c.store().unwrap().load(c.project().unwrap().id()).unwrap();
        assert_eq!(saved.workflow().dependencies("task-2"), ["task-1"]);
    }
    #[test]
    fn recovery_queue_filters_paginates_and_returns_by_stable_id() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Queue fixture");
        for i in 0..8 {
            command(&mut c, Command::Screen(Screen::NewAgent), "");
            command(&mut c, Command::CreateAgent, &format!("Simulator {i}"));
        }
        for i in 0..10 {
            command(&mut c, Command::Screen(Screen::NewTask), "");
            command(&mut c, Command::CreateTask, &format!("Task {i}"));
            if i >= 2 {
                command(&mut c, Command::Action(Action::SelectTask(i)), "");
                command(&mut c, Command::Action(Action::Assign), "");
                assert!(c.confirmed_feedback);
                command(&mut c, Command::Action(Action::Start), "");
                command(&mut c, Command::Action(Action::Interrupt), "");
                assert!(c.confirmed_feedback);
            }
        }
        command(
            &mut c,
            Command::Action(Action::Navigate(Route::Dashboard)),
            "",
        );
        assert!(
            c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::Button(_, Command::Screen(Screen::Recovery))))
        );
        command(&mut c, Command::Screen(Screen::Recovery), "");
        assert_eq!(c.recovery_pages(), 2);
        let rows = |c: &Controller| {
            c.presentation()
                .widgets
                .iter()
                .filter_map(|w| match w {
                    Widget::Row(_, _, _, Command::OpenRecoveryTask(id)) => Some(id.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            rows(&c),
            (3..=8).map(|n| format!("task-{n}")).collect::<Vec<_>>()
        );
        command(&mut c, Command::RecoveryPage(1), "");
        assert_eq!(rows(&c), vec!["task-9", "task-10"]);
        command(&mut c, Command::OpenRecoveryTask("task-10".into()), "");
        assert_eq!(c.ui.current_task().unwrap().id(), "task-10");
        command(&mut c, Command::Action(Action::Start), "");
        assert!(c.confirmed_feedback);
        assert!(c.back());
        assert_eq!(c.screen, Screen::Recovery);
        assert_eq!(rows(&c), vec!["task-9"]);
        command(&mut c, Command::OpenRecoveryTask("task-9".into()), "");
        command(&mut c, Command::Action(Action::Start), "");
        assert!(c.back());
        assert_eq!(c.recovery_page, 0);
        assert_eq!(rows(&c).len(), 6);
        c.execute(Command::OpenRecoveryTask("task-9".into()), String::new());
        assert!(!c.error.is_empty());
        assert!(!c.confirmed_feedback);
        assert_eq!(c.screen, Screen::Recovery);
    }

    #[test]
    fn established_dashboard_does_not_restart_onboarding_and_theme_choice_is_unique() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Fixture");
        command(&mut c, Command::Screen(Screen::NewAgent), "");
        command(&mut c, Command::CreateAgent, "Local");
        command(&mut c, Command::Screen(Screen::NewTask), "");
        command(&mut c, Command::CreateTask, "First");
        command(&mut c, Command::Action(Action::SelectTask(0)), "");
        command(&mut c, Command::Action(Action::Assign), "");
        command(&mut c, Command::Action(Action::Start), "");
        command(&mut c, Command::Action(Action::Complete), "");
        assert!(c.confirmed_feedback);
        command(&mut c, Command::Action(Action::Complete), "");
        assert!(!c.confirmed_feedback);
        command(&mut c, Command::Screen(Screen::NewTask), "");
        command(&mut c, Command::CreateTask, "Next");
        command(
            &mut c,
            Command::Action(Action::Navigate(Route::Dashboard)),
            "",
        );
        assert!(
            !c.presentation()
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::Step(..)))
        );
        command(&mut c, Command::Screen(Screen::Settings), "");
        command(&mut c, Command::Theme(ThemePreference::Light), "");
        let p = c.presentation();
        assert_eq!(
            p.widgets
                .iter()
                .filter(|w| matches!(w, Widget::Choice(_, _, true)))
                .count(),
            1
        );
        assert!(p.widgets.iter().any(|w| matches!(
            w,
            Widget::Choice(_, Command::Theme(ThemePreference::Light), true)
        )));
    }

    #[test]
    fn destination_identity_distinguishes_details_and_projects() {
        let tmp = tempfile::tempdir().unwrap();
        let mut c = Controller::new(tmp.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Fixture");
        for title in ["First", "Second"] {
            command(&mut c, Command::Screen(Screen::NewTask), "");
            command(&mut c, Command::CreateTask, title);
        }
        command(&mut c, Command::Action(Action::SelectTask(0)), "");
        let first = c.destination_key();
        command(&mut c, Command::Action(Action::SelectTask(1)), "");
        assert_ne!(first, c.destination_key());
        let detail = c.destination_key();
        command(&mut c, Command::Screen(Screen::Settings), "");
        assert_ne!(detail, c.destination_key());
        assert!(c.back());
        assert_eq!(detail, c.destination_key());
    }

    #[test]
    fn settings_back_restores_workspace_and_route() {
        let root = tempfile::tempdir().unwrap();
        let mut c = Controller::new(root.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Workshop");
        command(&mut c, Command::Action(Action::Navigate(Route::Tasks)), "");
        command(&mut c, Command::Screen(Screen::Settings), "");
        command(&mut c, Command::Theme(ThemePreference::Light), "");
        assert!(c.back());
        assert_eq!(c.screen, Screen::Main);
        assert_eq!(c.ui.route, Route::Tasks);
        assert_eq!(c.project().unwrap().title(), "Workshop");
    }
    #[test]
    fn rescue_overview_uses_actual_counters_and_prioritizes_interrupted_tasks() {
        let root = tempfile::tempdir().unwrap();
        let mut c = Controller::new(root.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Workbench");
        let p = c.presentation();
        assert!(p.widgets.iter().any(
            |w| matches!(w,Widget::Step(title,_,false,true) if title=="Register simulated agent")
        ));
        assert!(!p.widgets.iter().any(|w| matches!(w, Widget::Workload(_))));
        assert_eq!(
            p.widgets
                .iter()
                .filter(|w| matches!(w, Widget::Step(_, _, _, true)))
                .count(),
            1
        );
        assert!(
            p.widgets
                .iter()
                .any(|w| matches!(w, Widget::Button(_, Command::Screen(Screen::NewAgent))))
        );
        command(&mut c, Command::Screen(Screen::NewAgent), "");
        command(&mut c, Command::CreateAgent, "Debugger");
        let next = c.presentation();
        assert!(
            next.widgets
                .iter()
                .any(|w| matches!(w, Widget::Step(title,_,false,true) if title=="Create a task"))
        );
        assert!(
            next.widgets
                .iter()
                .any(|w| matches!(w, Widget::Button(_, Command::Screen(Screen::NewTask))))
        );
        command(&mut c, Command::Action(Action::Navigate(Route::Tasks)), "");
        command(&mut c, Command::Screen(Screen::NewTask), "");
        command(&mut c, Command::CreateTask, "Recover a build");
        command(&mut c, Command::Action(Action::SelectTask(0)), "");
        command(&mut c, Command::Action(Action::Assign), "");
        command(&mut c, Command::Action(Action::Start), "");
        command(&mut c, Command::Action(Action::Interrupt), "");
        command(
            &mut c,
            Command::Action(Action::Navigate(Route::Dashboard)),
            "",
        );
        let p = c.presentation();
        assert!(
            p.widgets
                .iter()
                .any(|w| matches!(w,Widget::Workload(counts) if counts==&[0,0,1,0,0,0]))
        );
        assert!(p.widgets.iter().any(|w|matches!(w,Widget::Row(t,detail,_,Command::OpenRecoveryTask(id)) if t=="Recover a build" && id=="task-1" && !detail.is_empty())));
        assert!(p.widgets.iter().any(|w|matches!(w,Widget::Event(title,detail,seq) if title=="Recover a build" && detail.contains("Interrupted") && seq.starts_with("#"))));
        assert!(p.widgets.iter().any(|w|matches!(w,Widget::Toolbar(label,Command::Screen(Screen::Settings)) if label=="Settings")));
    }
    #[test]
    fn command_center_has_real_empty_state_navigation_and_metrics() {
        let root = tempfile::tempdir().unwrap();
        let mut c = Controller::new(root.path(), true);
        let empty = c.presentation();
        assert!(
            empty
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::Text(t, 3) if t.contains("Your first workspace")))
        );
        assert!(
            empty
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::Nav(label, Command::Screen(Screen::Projects), true) if label=="Projects"))
        );
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Workshop");
        let dashboard = c.presentation();
        assert_eq!(
            dashboard
                .widgets
                .iter()
                .filter(|w| matches!(w, Widget::Nav(_, _, _)))
                .count(),
            5
        );
        assert!(
            dashboard
                .widgets
                .iter()
                .any(|w| matches!(w,Widget::Step(title,_,true,false) if title=="Create workspace"))
        );
        assert!(
            dashboard
                .widgets
                .iter()
                .any(|w| matches!(w,Widget::InfoRow(_,t,_) if t.contains("No live providers")))
        );
        command(&mut c, Command::Action(Action::Navigate(Route::Tasks)), "");
        command(&mut c, Command::Screen(Screen::NewTask), "");
        command(&mut c, Command::CreateTask, "Inspect build");
        assert!(c.presentation().widgets.iter().any(|w|matches!(w,Widget::Row(title,detail,badge,Command::Action(Action::SelectTask(0))) if title=="Inspect build" && detail.contains("Unassigned") && badge=="Pending")));
    }
    #[cfg(unix)]
    #[test]
    fn native_first_launch_through_android_style_private_path() {
        use std::{fs, os::unix::fs::symlink};
        let root = tempfile::tempdir().unwrap();
        let physical = root.path().join("data");
        fs::create_dir_all(physical.join("application/files")).unwrap();
        let user = root.path().join("user");
        fs::create_dir(&user).unwrap();
        symlink(&physical, user.join("0")).unwrap();
        let files = user.join("0/application/files");
        let mut controller = Controller::new(&files, false);
        assert!(
            controller
                .presentation()
                .widgets
                .iter()
                .any(|w| matches!(w, Widget::Button(_, Command::Screen(Screen::NewProject))))
        );
        command(&mut controller, Command::Screen(Screen::NewProject), "");
        command(&mut controller, Command::CreateProject, "Phone workspace");
        let id = controller.project().unwrap().id().to_owned();
        let mut reopened = Controller::new(&files, false);
        command(&mut reopened, Command::OpenProject(id), "");
        assert_eq!(reopened.project().unwrap().title(), "Phone workspace");
    }
    #[test]
    fn native_workflow_custom_names_progress_handoff() {
        let root = tempfile::tempdir().unwrap();
        let mut c = Controller::new(root.path(), true);
        command(&mut c, Command::Screen(Screen::NewProject), "");
        command(&mut c, Command::CreateProject, "Proyekto 🌿");
        command(&mut c, Command::Screen(Screen::NewAgent), "");
        command(&mut c, Command::CreateAgent, "Alpha");
        command(&mut c, Command::Screen(Screen::NewAgent), "");
        command(&mut c, Command::CreateAgent, "Beta");
        command(&mut c, Command::Action(Action::Navigate(Route::Tasks)), "");
        command(&mut c, Command::Screen(Screen::NewTask), "");
        command(&mut c, Command::CreateTask, "Review draft");
        command(&mut c, Command::Action(Action::SelectTask(0)), "");
        command(&mut c, Command::Screen(Screen::RenameTask), "");
        command(&mut c, Command::RenameTask, "Inspect — 日本語");
        command(&mut c, Command::Action(Action::Assign), "");
        command(&mut c, Command::Action(Action::Start), "");
        command(&mut c, Command::Screen(Screen::Progress), "");
        command(&mut c, Command::SaveProgress, "37");
        command(&mut c, Command::Action(Action::Checkpoint), "");
        command(&mut c, Command::Action(Action::Interrupt), "");
        command(&mut c, Command::Action(Action::Handoff), "");
        assert_eq!(c.ui.current_task().unwrap().reported_progress(), Some(37));
        assert_eq!(c.ui.current_task().unwrap().title(), "Inspect — 日本語");
        assert!(c.ui.last_handoff.is_some());
        let id = c.project().unwrap().id().to_owned();
        let mut c = Controller::new(root.path(), false);
        command(&mut c, Command::OpenProject(id), "");
        command(&mut c, Command::Action(Action::Navigate(Route::Tasks)), "");
        command(&mut c, Command::Action(Action::SelectTask(0)), "");
        assert!(c.ui.last_handoff.is_some());
        command(&mut c, Command::Action(Action::Start), "");
        command(&mut c, Command::Action(Action::Complete), "");
        assert_eq!(c.ui.current_task().unwrap().state(), TaskState::Completed);
    }
    #[test]
    fn native_theme_and_invalid_keyboard_inputs() {
        let root = tempfile::tempdir().unwrap();
        let mut c = Controller::new(root.path(), false);
        assert!(!c.dark());
        command(&mut c, Command::Theme(ThemePreference::Dark), "");
        assert!(Controller::new(root.path(), false).dark());
        command(&mut c, Command::Screen(Screen::NewProject), "");
        c.execute(Command::CreateProject, " ".into());
        assert!(!c.error.is_empty());
        assert_eq!(c.screen, Screen::NewProject);
        command(&mut c, Command::CreateProject, "Project");
        command(&mut c, Command::Screen(Screen::NewTask), "");
        let p = c.presentation();
        assert_eq!(p.title, "New task");
        assert!(p.widgets.iter().any(|w| matches!(
            w,
            Widget::Input {
                label: "Task title",
                numeric: false,
                ..
            }
        )));
        for widget in p.widgets {
            match widget {
                Widget::Text(value, role) => {
                    assert!(!value.is_empty());
                    assert!((0..=2).contains(&role));
                }
                Widget::Input { value, label, .. } => {
                    assert_eq!(value, "");
                    assert!(!label.is_empty());
                }
                Widget::Nav(..)
                | Widget::Row(..)
                | Widget::Workload(..)
                | Widget::Event(..)
                | Widget::Toolbar(..)
                | Widget::Step(..)
                | Widget::InfoRow(..)
                | Widget::FocusRow(..)
                | Widget::Choice(..)
                | Widget::Check(..)
                | Widget::Progress(..)
                | Widget::ContextInput(..)
                | Widget::SecondaryButton(..) => {
                    panic!("unexpected form widget")
                }
                #[cfg(feature = "authenticated-git")]
                Widget::CredentialFields { .. } => panic!("unexpected credential fields"),
                #[cfg(feature = "relay-pairing-client")]
                Widget::PairingFingerprintField { .. } | Widget::PairingCodeField { .. } => {
                    panic!("unexpected pairing field")
                }
                Widget::Button(label, cmd) => {
                    assert!(!label.is_empty());
                    assert!(matches!(
                        cmd,
                        Command::CreateTask | Command::Screen(Screen::Main)
                    ));
                    assert_eq!(primary_action(&cmd), matches!(cmd, Command::CreateTask));
                }
            }
        }
        assert!(c.back());
        assert_eq!(c.screen, Screen::Main);
        assert!(c.back());
        assert_eq!(c.screen, Screen::Projects);
        assert!(!c.back());
    }
}

#[cfg(test)]
#[path = "collaboration_tests.rs"]
mod collaboration_tests;

#[cfg(test)]
#[path = "external_coordination_tests.rs"]
mod external_coordination_tests;
