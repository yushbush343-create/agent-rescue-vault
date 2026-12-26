//! Explicit authenticated single-note dispatch and separate read-only ref
//! reconciliation. No automatic execution, retry, credential persistence or
//! provider authority from a local plan. Caller must obtain separate explicit
//! approval of the exact scope and ephemeral credentials before using this
//! facade. Tests inject private closures; no real remote requests in tests.
use crate::{
    database::DatabaseStore,
    git_authenticated_transport::{
        AuthenticatedGitReconciliation, AuthorizedGitWriteReconciliation, GitReadCredentials,
        authorize_github_write_reconciliation, reconcile_authenticated_git_write,
    },
    git_authenticated_write_transport::{
        AuthenticatedGitWriteOutcome, AuthorizedGitNoteWrite, GitWriteCredentials, GitWriteError,
        GitWriteScope, authorize_github_single_note_write, execute_authenticated_git_note_write,
    },
    git_public_snapshot::VerifiedPublicGitSnapshot,
    git_write_plan::ApprovedGitWriteIntent,
    memory_sync_state::{JournaledSyncIntent, SyncAttemptRecord, SyncStateStore},
};
use std::{
    collections::HashSet,
    sync::{Mutex, OnceLock},
};
use thiserror::Error;

/// Sanitized local categories. After arming, absence of a sealed recorded
/// outcome is unresolved; inspect journal and explicitly reconcile, never retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SyncDispatchError {
    #[error("separately reviewed Git scope does not match the journaled intent")]
    ScopeMismatch,
    #[error("Git scope or ephemeral credential grant rejected before arming")]
    AuthorizationDenied,
    #[error("local journal or selected copy changed or is unavailable; no dispatch")]
    LocalStateChanged,
    #[error("another operation for this repository branch is in flight")]
    InFlight,
    #[error(
        "no sealed result recorded for armed attempt {sequence} revision {revision}; reconcile before another intent"
    )]
    UnresolvedAfterArm { sequence: u64, revision: u64 },
    #[error("read-only reconciliation result could not be recorded; inspect current attempt")]
    ReconciliationNotRecorded,
}

/// Explicit current attempt and separately reviewed original write scope for
/// the read-only operation. This does not authorize another write.
#[derive(Clone, Copy)]
pub struct ReconciliationRequest<'a> {
    pub project_id: &'a str,
    pub sequence: u64,
    pub expected_revision: u64,
    pub scope: GitWriteScope<'a>,
}

type BranchKey = (String, String, String);
static IN_FLIGHT: OnceLock<Mutex<HashSet<BranchKey>>> = OnceLock::new();
struct BranchReservation(BranchKey);
impl BranchReservation {
    fn acquire(scope: GitWriteScope<'_>) -> Result<Self, SyncDispatchError> {
        let key = (
            scope.owner.to_ascii_lowercase(),
            scope.repo.to_ascii_lowercase(),
            scope.branch.to_owned(),
        );
        let mut active = IN_FLIGHT
            .get_or_init(|| Mutex::new(HashSet::new()))
            .lock()
            .map_err(|_| SyncDispatchError::InFlight)?;
        if !active.insert(key.clone()) {
            return Err(SyncDispatchError::InFlight);
        }
        Ok(Self(key))
    }
}
impl Drop for BranchReservation {
    fn drop(&mut self) {
        // Mutex protects only reservation acquisition/release, never network.
        if let Some(active) = IN_FLIGHT.get()
            && let Ok(mut active) = active.lock()
        {
            active.remove(&self.0);
        }
    }
}

fn same_scope(a: GitWriteScope<'_>, b: GitWriteScope<'_>) -> bool {
    a.owner == b.owner
        && a.repo == b.repo
        && a.branch == b.branch
        && a.path == b.path
        && a.reviewed_old_oid == b.reviewed_old_oid
        && a.reviewed_new_oid == b.reviewed_new_oid
        && a.approved_digest == b.approved_digest
}

/// Consume a journal-owned intent, separate explicit scope and ephemeral
/// credentials. After exact local fresh validation, persist uncertainty before
/// any possible dispatch. Only the sealed transport outcome is recorded; the
/// in-process branch reservation prevents overlapping facade operations.
/// This is the authenticated path; never feed it a detached local rehearsal.
pub fn dispatch_authenticated_note_write(
    store: &SyncStateStore,
    db: &DatabaseStore,
    journaled: JournaledSyncIntent,
    snapshot: &VerifiedPublicGitSnapshot,
    scope: GitWriteScope<'_>,
    credentials: GitWriteCredentials,
) -> Result<SyncAttemptRecord, SyncDispatchError> {
    dispatch_with(
        store,
        db,
        journaled,
        snapshot,
        scope,
        credentials,
        execute_authenticated_git_note_write,
    )
}
fn dispatch_with(
    store: &SyncStateStore,
    db: &DatabaseStore,
    journaled: JournaledSyncIntent,
    snapshot: &VerifiedPublicGitSnapshot,
    scope: GitWriteScope<'_>,
    credentials: GitWriteCredentials,
    run: impl FnOnce(
        AuthorizedGitNoteWrite,
        ApprovedGitWriteIntent,
    ) -> Result<AuthenticatedGitWriteOutcome, GitWriteError>,
) -> Result<SyncAttemptRecord, SyncDispatchError> {
    if !same_scope(scope, journaled.reviewed_write_scope()) {
        return Err(SyncDispatchError::ScopeMismatch);
    }
    // Offline grant construction can reject before any journal arming or send.
    let grant = authorize_github_single_note_write(scope, credentials)
        .map_err(|_| SyncDispatchError::AuthorizationDenied)?;
    let _reservation = BranchReservation::acquire(scope)?;
    let armed = store
        .begin_authenticated_attempt(db, journaled, snapshot)
        .map_err(|_| SyncDispatchError::LocalStateChanged)?;
    let unresolved = SyncDispatchError::UnresolvedAfterArm {
        sequence: armed.record().sequence(),
        revision: armed.record().revision(),
    };
    let (ticket, intent) = armed.into_parts();
    // No store/file/mutex lock is held here; uncertainty is durable already.
    let outcome = run(grant, intent).map_err(|_| unresolved)?;
    store
        .record_authenticated_write_outcome(db, ticket, outcome)
        .map_err(|_| unresolved)
}

/// Separate read-only reconciliation. The fresh sealed adapter GET is
/// invoked only after explicit scope validation and branch reservation,
/// and cannot authorize retry or another write.
pub fn reconcile_authenticated_note_write(
    store: &SyncStateStore,
    db: &DatabaseStore,
    request: ReconciliationRequest<'_>,
    credentials: GitReadCredentials,
) -> Result<SyncAttemptRecord, SyncDispatchError> {
    reconcile_with(
        store,
        db,
        request,
        credentials,
        reconcile_authenticated_git_write,
    )
}
fn reconcile_with(
    store: &SyncStateStore,
    db: &DatabaseStore,
    request: ReconciliationRequest<'_>,
    credentials: GitReadCredentials,
    run: impl FnOnce(AuthorizedGitWriteReconciliation) -> AuthenticatedGitReconciliation,
) -> Result<SyncAttemptRecord, SyncDispatchError> {
    let ticket = store
        .begin_authenticated_reconciliation(
            db,
            request.project_id,
            request.sequence,
            request.expected_revision,
            request.scope.path,
        )
        .map_err(|_| SyncDispatchError::LocalStateChanged)?;
    if !same_scope(request.scope, ticket.read_scope()) {
        return Err(SyncDispatchError::ScopeMismatch);
    }
    let grant = authorize_github_write_reconciliation(request.scope, credentials)
        .map_err(|_| SyncDispatchError::AuthorizationDenied)?;
    let _reservation = BranchReservation::acquire(request.scope)?;
    let observation = run(grant);
    store
        .record_authenticated_reconciliation(db, ticket, observation)
        .map_err(|_| SyncDispatchError::ReconciliationNotRecorded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Project,
        git_authenticated_transport::journal_fixture_reconciliation,
        git_authenticated_write_transport::{
            GitWriteRefObservation as O, GitWriteReport as R, journal_fixture_outcome,
        },
        git_fetch::{decode_fetch_pack, prepare_branch_fetch, verify_fetch_envelope},
        git_public_snapshot::VerifiedPublicGitSnapshot,
        git_remote::parse_advertisement,
        git_write_plan::GitCommitReview,
        memory_library::MemoryLibrary,
        memory_sync_state::{SyncAttemptEvidence, SyncAttemptStatus},
    };
    fn snapshot(repo: &str) -> VerifiedPublicGitSnapshot {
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
            repo,
            "main",
            request.object_id(),
        )
        .unwrap()
    }
    fn fixture() -> (
        tempfile::TempDir,
        DatabaseStore,
        SyncStateStore,
        VerifiedPublicGitSnapshot,
        JournaledSyncIntent,
    ) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        fixture_with_repo(&format!(
            "fixture-repo-{}",
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
    }
    fn fixture_with_repo(
        repo: &str,
    ) -> (
        tempfile::TempDir,
        DatabaseStore,
        SyncStateStore,
        VerifiedPublicGitSnapshot,
        JournaledSyncIntent,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let db = DatabaseStore::new(dir.path());
        db.save(&Project::new("proj", "Project").unwrap(), None)
            .unwrap();
        let library = MemoryLibrary::new(dir.path());
        let review = library
            .prepare_provider_import(
                "com.example.docs",
                "opaque-root",
                "note-doc",
                "Note.md",
                b"# private replacement",
            )
            .unwrap();
        let id = library.commit_provider_import(review).unwrap().0;
        library.set_project_link(id, "proj", false, true).unwrap();
        let remote = snapshot(repo);
        let store = SyncStateStore::new(dir.path());
        let review = store
            .prepare_association(&db, "proj", id, &remote, None)
            .unwrap();
        let digest = review.digest().to_owned();
        let assoc = store
            .confirm_association(&db, review, &remote, &digest)
            .unwrap();
        let commit = GitCommitReview {
            author_name: "Fixture",
            author_email: "fixture@example.invalid",
            unix_seconds: 1234,
            timezone: "+0000",
            message: "fixture",
        };
        let draft = store
            .prepare_replacement_draft(&db, "proj", assoc.revision(), &remote, id, &commit)
            .unwrap();
        let digest = draft.digest().to_owned();
        let start = store
            .confirm_replacement_attempt(&db, draft, &remote, &digest)
            .unwrap();
        (dir, db, store, remote, start)
    }
    struct OwnedScope {
        owner: String,
        repo: String,
        branch: String,
        path: String,
        old: String,
        new: String,
        digest: String,
    }
    impl OwnedScope {
        fn from_start(start: &JournaledSyncIntent) -> Self {
            let s = start.reviewed_write_scope();
            Self {
                owner: s.owner.into(),
                repo: s.repo.into(),
                branch: s.branch.into(),
                path: s.path.into(),
                old: s.reviewed_old_oid.into(),
                new: s.reviewed_new_oid.into(),
                digest: s.approved_digest.into(),
            }
        }
        fn view(&self) -> GitWriteScope<'_> {
            GitWriteScope {
                owner: &self.owner,
                repo: &self.repo,
                branch: &self.branch,
                path: &self.path,
                reviewed_old_oid: &self.old,
                reviewed_new_oid: &self.new,
                approved_digest: &self.digest,
            }
        }
    }
    fn credentials() -> GitWriteCredentials {
        GitWriteCredentials::new("fixture-user", "fixture-token-not-real".into()).unwrap()
    }
    fn read_credentials() -> GitReadCredentials {
        GitReadCredentials::new("fixture-user", "fixture-read-token-not-real".into()).unwrap()
    }

    #[test]
    fn stale_cancelled_or_wrong_scope_never_dispatches() {
        let (_dir, db, store, remote, start) = fixture();
        let scope = OwnedScope::from_start(&start);
        let record = start.record();
        store
            .cancel_planned_attempt(&db, "proj", record.sequence(), record.revision())
            .unwrap();
        let result = dispatch_with(
            &store,
            &db,
            start,
            &remote,
            scope.view(),
            credentials(),
            |_, _| panic!("cancelled intent dispatched"),
        );
        assert!(result.is_err());
        let (_dir, db, store, remote, start) = fixture();
        let mut scope = OwnedScope::from_start(&start);
        scope.path = "Wrong.md".into();
        let result = dispatch_with(
            &store,
            &db,
            start,
            &remote,
            scope.view(),
            credentials(),
            |_, _| panic!("mismatched scope dispatched"),
        );
        assert!(matches!(result, Err(SyncDispatchError::ScopeMismatch)));
        assert_eq!(
            store.attempts(&db, "proj").unwrap()[0].status(),
            SyncAttemptStatus::Planned
        );
    }

    #[test]
    fn transport_invoked_once_after_durable_write_ahead_and_unknown_remains_blocked() {
        let (dir, db, store, remote, start) = fixture();
        let scope = OwnedScope::from_start(&start);
        let mut calls = 0;
        let mut read_fixture = None;
        let result = dispatch_with(
            &store,
            &db,
            start,
            &remote,
            scope.view(),
            credentials(),
            |_, intent| {
                calls += 1;
                let reopened = SyncStateStore::new(dir.path());
                let state = reopened.attempts(&db, "proj").unwrap();
                assert_eq!(state[0].status(), SyncAttemptStatus::Uncertain);
                assert_eq!(
                    state[0].evidence(),
                    SyncAttemptEvidence::AuthenticatedTransport
                );
                read_fixture = Some(journal_fixture_reconciliation(
                    &intent,
                    O::MatchesReviewedNew,
                ));
                Ok(journal_fixture_outcome(
                    &intent,
                    R::Unknown,
                    O::NotAttempted,
                ))
            },
        )
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(result.status(), SyncAttemptStatus::Uncertain);
        let mut reads = 0;
        let result = reconcile_with(
            &store,
            &db,
            ReconciliationRequest {
                project_id: "proj",
                sequence: result.sequence(),
                expected_revision: result.revision(),
                scope: scope.view(),
            },
            read_credentials(),
            |_| {
                reads += 1;
                read_fixture.take().unwrap()
            },
        )
        .unwrap();
        assert_eq!(reads, 1);
        assert_eq!(result.status(), SyncAttemptStatus::VerifiedRef);
        assert_eq!(result.observed_tip(), Some(scope.new.as_str()));
        let raw = std::fs::read_to_string(dir.path().join(".memory-sync-state.json")).unwrap();
        for sensitive in [
            "fixture-token-not-real",
            "fixture-read-token-not-real",
            "private replacement",
            "fixture@example.invalid",
            "Note.md",
        ] {
            assert!(!raw.contains(sensitive));
        }
    }

    #[test]
    fn crash_or_adapter_error_leaves_durable_uncertainty_without_retry() {
        let (dir, db, store, remote, start) = fixture();
        let scope = OwnedScope::from_start(&start);
        let mut later_read = None;
        let crash = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = dispatch_with(
                &store,
                &db,
                start,
                &remote,
                scope.view(),
                credentials(),
                |_, intent| {
                    later_read = Some(journal_fixture_reconciliation(
                        &intent,
                        O::MatchesReviewedNew,
                    ));
                    panic!("synthetic process interruption after arming")
                },
            );
        }));
        assert!(crash.is_err());
        assert_eq!(
            SyncStateStore::new(dir.path())
                .attempts(&db, "proj")
                .unwrap()[0]
                .status(),
            SyncAttemptStatus::Uncertain
        );
        let reopened = SyncStateStore::new(dir.path());
        let current = reopened.attempts(&db, "proj").unwrap().remove(0);
        let recovered = reconcile_with(
            &reopened,
            &db,
            ReconciliationRequest {
                project_id: "proj",
                sequence: current.sequence(),
                expected_revision: current.revision(),
                scope: scope.view(),
            },
            read_credentials(),
            |_| later_read.take().unwrap(),
        )
        .unwrap();
        assert_eq!(recovered.status(), SyncAttemptStatus::VerifiedRef);
        let (_dir, db, store, remote, start) = fixture();
        let scope = OwnedScope::from_start(&start);
        let result = dispatch_with(
            &store,
            &db,
            start,
            &remote,
            scope.view(),
            credentials(),
            |_, _| Err(GitWriteError::ReviewMismatch),
        );
        assert!(matches!(
            result,
            Err(SyncDispatchError::UnresolvedAfterArm { .. })
        ));
        assert_eq!(
            store.attempts(&db, "proj").unwrap()[0].status(),
            SyncAttemptStatus::Uncertain
        );
    }

    #[test]
    fn in_flight_branch_reservation_prevents_concurrent_facade_write_and_read() {
        let (_dir, db, store, remote, start) = fixture();
        let scope = OwnedScope::from_start(&start);
        let (_other_dir, other_db, other_store, other_remote, other_start) =
            fixture_with_repo(&scope.repo.to_ascii_uppercase());
        let other_scope = OwnedScope::from_start(&other_start);
        let mut read_fixture = None;
        let mut calls = 0;
        let result = dispatch_with(
            &store,
            &db,
            start,
            &remote,
            scope.view(),
            credentials(),
            |_, intent| {
                calls += 1;
                let current = store.attempts(&db, "proj").unwrap().remove(0);
                assert_eq!(current.status(), SyncAttemptStatus::Uncertain);
                let read = ReconciliationRequest {
                    project_id: "proj",
                    sequence: current.sequence(),
                    expected_revision: current.revision(),
                    scope: scope.view(),
                };
                let concurrent_read = reconcile_with(&store, &db, read, read_credentials(), |_| {
                    panic!("overlapping read invoked transport")
                });
                assert!(matches!(concurrent_read, Err(SyncDispatchError::InFlight)));
                let concurrent_write = dispatch_with(
                    &other_store,
                    &other_db,
                    other_start,
                    &other_remote,
                    other_scope.view(),
                    credentials(),
                    |_, _| panic!("overlapping write invoked transport"),
                );
                assert!(matches!(concurrent_write, Err(SyncDispatchError::InFlight)));
                read_fixture = Some(journal_fixture_reconciliation(
                    &intent,
                    O::MatchesReviewedNew,
                ));
                Ok(journal_fixture_outcome(
                    &intent,
                    R::Unknown,
                    O::NotAttempted,
                ))
            },
        )
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(
            other_store.attempts(&other_db, "proj").unwrap()[0].status(),
            SyncAttemptStatus::Planned
        );
        let request = ReconciliationRequest {
            project_id: "proj",
            sequence: result.sequence(),
            expected_revision: result.revision(),
            scope: scope.view(),
        };
        let result = reconcile_with(&store, &db, request, read_credentials(), |_| {
            let overlap = reconcile_with(&store, &db, request, read_credentials(), |_| {
                panic!("overlapping read invoked transport")
            });
            assert!(matches!(overlap, Err(SyncDispatchError::InFlight)));
            read_fixture.take().unwrap()
        })
        .unwrap();
        assert_eq!(result.status(), SyncAttemptStatus::VerifiedRef);
    }

    #[test]
    fn fresh_local_copy_scope_is_rechecked_before_dispatch() {
        let (dir, db, store, remote, start) = fixture();
        let scope = OwnedScope::from_start(&start);
        let note = MemoryLibrary::new(dir.path()).list().unwrap()[0].id;
        MemoryLibrary::new(dir.path())
            .set_project_link(note, "proj", true, false)
            .unwrap();
        let result = dispatch_with(
            &store,
            &db,
            start,
            &remote,
            scope.view(),
            credentials(),
            |_, _| panic!("stale copy invoked transport"),
        );
        assert!(matches!(result, Err(SyncDispatchError::LocalStateChanged)));
        assert_eq!(
            store.attempts(&db, "proj").unwrap()[0].status(),
            SyncAttemptStatus::Planned
        );
    }

    #[test]
    fn concurrent_threads_cannot_cancel_armed_or_dispatch_duplicate_branch_work() {
        use std::{sync::mpsc, time::Duration};
        let (_dir, db, store, remote, start) = fixture();
        let scope = OwnedScope::from_start(&start);
        let (_other_dir, other_db, other_store, other_remote, other_start) =
            fixture_with_repo(&scope.repo.to_ascii_uppercase());
        let other_scope = OwnedScope::from_start(&other_start);
        let (entered_tx, entered_rx) = mpsc::sync_channel(0);
        let (release_tx, release_rx) = mpsc::sync_channel(0);
        std::thread::scope(|threads| {
            let scope_ref = &scope;
            let db_ref = &db;
            let store_ref = &store;
            let remote_ref = &remote;
            let writer = threads.spawn(move || {
                dispatch_with(
                    store_ref,
                    db_ref,
                    start,
                    remote_ref,
                    scope_ref.view(),
                    credentials(),
                    |_, intent| {
                        // Transport seam sees the actual durable write-ahead record.
                        let current = store_ref
                            .attempts_read_only(db_ref, "proj")
                            .unwrap()
                            .remove(0);
                        entered_tx.send(current).unwrap();
                        release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                        Ok(journal_fixture_outcome(
                            &intent,
                            R::Unknown,
                            O::NotAttempted,
                        ))
                    },
                )
            });
            let current = entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            let cancel =
                store.cancel_planned_attempt(&db, "proj", current.sequence(), current.revision());
            let request = ReconciliationRequest {
                project_id: "proj",
                sequence: current.sequence(),
                expected_revision: current.revision(),
                scope: scope.view(),
            };
            let mut reads = 0;
            let concurrent_read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                reconcile_with(&store, &db, request, read_credentials(), |_| {
                    reads += 1;
                    panic!("unexpected concurrent read")
                })
            }));
            let mut writes = 0;
            let concurrent_write = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                dispatch_with(
                    &other_store,
                    &other_db,
                    other_start,
                    &other_remote,
                    other_scope.view(),
                    credentials(),
                    |_, _| {
                        writes += 1;
                        panic!("unexpected concurrent write")
                    },
                )
            }));
            release_tx.send(()).unwrap();
            let record = writer.join().unwrap().unwrap();
            assert_eq!(current.status(), SyncAttemptStatus::Uncertain);
            assert!(cancel.is_err());
            assert!(matches!(
                concurrent_read,
                Ok(Err(SyncDispatchError::InFlight))
            ));
            assert!(matches!(
                concurrent_write,
                Ok(Err(SyncDispatchError::InFlight))
            ));
            assert_eq!((reads, writes), (0, 0));
            assert_eq!(record.status(), SyncAttemptStatus::Uncertain);
            assert_eq!(
                other_store.attempts_read_only(&other_db, "proj").unwrap()[0].status(),
                SyncAttemptStatus::Planned
            );
        });
    }

    #[test]
    fn reconciliation_crash_releases_reservation_but_never_changes_journal_or_auto_retries() {
        let (dir, db, store, remote, start) = fixture();
        let scope = OwnedScope::from_start(&start);
        let mut later_read = None;
        let unresolved = dispatch_with(
            &store,
            &db,
            start,
            &remote,
            scope.view(),
            credentials(),
            |_, intent| {
                later_read = Some(journal_fixture_reconciliation(
                    &intent,
                    O::MatchesReviewedNew,
                ));
                Ok(journal_fixture_outcome(
                    &intent,
                    R::Unknown,
                    O::NotAttempted,
                ))
            },
        )
        .unwrap();
        let request = ReconciliationRequest {
            project_id: "proj",
            sequence: unresolved.sequence(),
            expected_revision: unresolved.revision(),
            scope: scope.view(),
        };
        let mut calls = 0usize;
        let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = reconcile_with(&store, &db, request, read_credentials(), |_| {
                calls += 1;
                panic!("synthetic interrupted read");
            });
        }));
        assert!(crashed.is_err());
        assert_eq!(calls, 1);
        let reopened = SyncStateStore::new(dir.path());
        let retained = reopened.attempts_read_only(&db, "proj").unwrap().remove(0);
        assert_eq!(retained.revision(), unresolved.revision());
        assert_eq!(retained.status(), SyncAttemptStatus::Uncertain);
        let resolved = reconcile_with(&reopened, &db, request, read_credentials(), |_| {
            calls += 1;
            later_read.take().unwrap()
        })
        .unwrap();
        assert_eq!(calls, 2);
        assert_eq!(resolved.status(), SyncAttemptStatus::VerifiedRef);
        assert!(
            reconcile_with(&reopened, &db, request, read_credentials(), |_| panic!(
                "stale read repeated transport"
            ))
            .is_err()
        );
    }
}
