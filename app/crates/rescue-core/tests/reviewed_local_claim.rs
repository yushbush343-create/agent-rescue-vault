use rescue_core::{
    Project, TaskState,
    agents::{AgentKind, AgentRole},
    database::DatabaseStore,
    recovery::RecoveryContext,
    reviewed_local_claim::{ReviewedLocalClaim, ReviewedLocalHandoff},
    simulation,
};

fn running(store: &DatabaseStore) -> Project {
    let mut p = Project::new("project", "Review-local claim fixture").unwrap();
    p.add_task("task", "Implement").unwrap();
    p.add_task("other", "Review").unwrap();
    for id in ["a", "b"] {
        p.register_agent(id, id, AgentRole::Developer, AgentKind::Simulated)
            .unwrap();
    }
    p.register_agent(
        "provider",
        "Disconnected provider",
        AgentRole::Developer,
        AgentKind::Provider {
            name: "Example model".into(),
        },
    )
    .unwrap();
    simulation::start(&mut p, "task", "a").unwrap();
    store.save(&p, None).unwrap()
}

fn context() -> RecoveryContext {
    RecoveryContext {
        summary: "Stopped local simulation".into(),
        next_action: "Review remaining work".into(),
        remaining_work: vec!["Review".into()],
        attempted_solutions: vec![],
        evidence: vec![],
        artifacts: vec![],
    }
}

fn task_state(p: &Project) -> TaskState {
    p.tasks().iter().find(|t| t.id() == "task").unwrap().state()
}

#[test]
fn reviewed_completion_is_exact_durable_and_exclusive() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let p = running(&db);
    let first = ReviewedLocalClaim::review(&db, p.id(), "task", "a", p.revision()).unwrap();
    // Two reviewed screens can exist at the same revision. Neither is execution
    // permission and the actual completion must be exclusive.
    let replay = ReviewedLocalClaim::review(&db, p.id(), "task", "a", p.revision()).unwrap();
    assert_eq!(db.load(p.id()).unwrap(), p);
    let completed = first.complete().unwrap();
    assert_eq!(task_state(&completed), TaskState::Completed);
    assert_eq!(completed.agents().assignee("task"), None);
    assert_eq!(completed.revision(), p.revision() + 1);
    assert!(replay.complete().is_err());
    assert_eq!(
        DatabaseStore::new(dir.path()).load(p.id()).unwrap(),
        completed
    );
}

#[test]
fn stale_claim_rejects_even_unchanged_owner_after_unrelated_edit() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let p = running(&db);
    let review = ReviewedLocalClaim::review(&db, p.id(), "task", "a", p.revision()).unwrap();
    let mut edited = p.clone();
    edited.rename_task("other", "New title").unwrap();
    let saved = db.save(&edited, Some(p.revision())).unwrap();
    assert_eq!(saved.agents().assignee("task"), Some("a"));
    assert!(review.complete().is_err());
    assert_eq!(db.load(p.id()).unwrap(), saved);
}

#[test]
fn stale_claim_rejects_same_owner_after_interruption_and_resume() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let p = running(&db);
    let review = ReviewedLocalClaim::review(&db, p.id(), "task", "a", p.revision()).unwrap();
    let interrupted = db.recover_local_task(p.id(), "task", p.revision()).unwrap();
    let mut resumed = interrupted.clone();
    simulation::start(&mut resumed, "task", "a").unwrap();
    let saved = db.save(&resumed, Some(interrupted.revision())).unwrap();
    assert_eq!(task_state(&saved), TaskState::Running);
    assert_eq!(saved.agents().assignee("task"), Some("a"));
    assert!(review.complete().is_err());
    assert_eq!(db.load(p.id()).unwrap(), saved);
}

#[test]
fn review_rejects_wrong_owner_stale_revision_nonrunning_and_disconnected() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let p = running(&db);
    assert!(ReviewedLocalClaim::review(&db, p.id(), "task", "a", 0).is_err());
    assert!(ReviewedLocalClaim::review(&db, p.id(), "task", "b", p.revision()).is_err());
    assert!(ReviewedLocalClaim::review(&db, p.id(), "task", "provider", p.revision()).is_err());
    assert!(ReviewedLocalClaim::review(&db, p.id(), "other", "a", p.revision()).is_err());
    let stopped = db.recover_local_task(p.id(), "task", p.revision()).unwrap();
    assert!(ReviewedLocalClaim::review(&db, p.id(), "task", "a", stopped.revision()).is_err());
    assert_eq!(db.load(p.id()).unwrap(), stopped);
}

#[test]
fn reviewed_handoff_requires_exact_saved_checkpoint_and_is_atomic_single_use() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let p = running(&db);
    let stopped = db.recover_local_task(p.id(), "task", p.revision()).unwrap();
    let rev = stopped.revision();
    let fake_digest = "a".repeat(64);
    assert!(
        ReviewedLocalHandoff::review(&db, p.id(), "task", "a", "b", rev, &fake_digest).is_err()
    );
    let pack = db
        .save_recovery_checkpoint(p.id(), "task", rev, context())
        .unwrap();
    assert!(
        ReviewedLocalHandoff::review(&db, p.id(), "task", "a", "b", rev, &fake_digest).is_err()
    );
    assert!(
        ReviewedLocalHandoff::review(&db, p.id(), "task", "a", "provider", rev, pack.checksum(),)
            .is_err()
    );
    let review =
        ReviewedLocalHandoff::review(&db, p.id(), "task", "a", "b", rev, pack.checksum()).unwrap();
    let replay =
        ReviewedLocalHandoff::review(&db, p.id(), "task", "a", "b", rev, pack.checksum()).unwrap();
    assert_eq!(db.load(p.id()).unwrap(), stopped);
    let (handed, receipt) = review.handoff().unwrap();
    assert_eq!(task_state(&handed), TaskState::Interrupted);
    assert_eq!(handed.agents().assignee("task"), Some("b"));
    assert_eq!(receipt.package, pack);
    assert_eq!(receipt.result_revision, rev + 1);
    assert!(replay.handoff().is_err());
    let reopened = DatabaseStore::new(dir.path());
    assert_eq!(reopened.load(p.id()).unwrap(), handed);
    assert_eq!(
        reopened.handoff_receipt(p.id(), "task", rev).unwrap(),
        receipt
    );
}

#[test]
fn review_of_checkpoint_cannot_be_used_after_an_unrelated_edit() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let p = running(&db);
    let stopped = db.recover_local_task(p.id(), "task", p.revision()).unwrap();
    let rev = stopped.revision();
    let pack = db
        .save_recovery_checkpoint(p.id(), "task", rev, context())
        .unwrap();
    let review =
        ReviewedLocalHandoff::review(&db, p.id(), "task", "a", "b", rev, pack.checksum()).unwrap();
    let mut changed = stopped.clone();
    changed.rename_task("other", "Edited").unwrap();
    let saved = db.save(&changed, Some(rev)).unwrap();
    assert!(review.handoff().is_err());
    assert!(db.latest_handoff_receipt(p.id(), "task").unwrap().is_none());
    assert_eq!(db.load(p.id()).unwrap(), saved);
}
