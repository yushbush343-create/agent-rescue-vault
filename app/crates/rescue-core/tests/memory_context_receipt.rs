use rescue_core::{
    Project,
    agents::{AgentKind, AgentRole},
    database::DatabaseStore,
    memory_context::ContextPreview,
    memory_context_receipt::ContextReceiptStore,
    memory_library::MemoryLibrary,
};

fn fixture() -> (tempfile::TempDir, Project, u64) {
    let dir = tempfile::tempdir().unwrap();
    let mut project = Project::new("proj", "Private Project Title").unwrap();
    project.add_task("task", "Private Task Title").unwrap();
    for id in ["agent", "other"] {
        project
            .register_agent(
                id,
                "Private Name",
                AgentRole::Developer,
                AgentKind::Simulated,
            )
            .unwrap();
    }
    project.assign("task", "agent").unwrap();
    let project = DatabaseStore::new(dir.path()).save(&project, None).unwrap();
    let library = MemoryLibrary::new(dir.path());
    let note = library
        .import_at_path(
            b"# Private Content\nUntrusted data",
            Some("Private/Label.md"),
        )
        .unwrap()
        .0;
    library
        .set_project_link(note, project.id(), false, true)
        .unwrap();
    (dir, project, note)
}

#[test]
fn approved_package_receipt_survives_reopen_and_never_stores_body_or_label() {
    let (dir, project, note) = fixture();
    let library = MemoryLibrary::new(dir.path());
    let preview = ContextPreview::prepare(&project, &library, "task", "agent", &[note]).unwrap();
    let store = ContextReceiptStore::new(dir.path());
    assert!(store.list_for_task("proj", "task").unwrap().is_empty());
    let (package, receipt) = store
        .confirm_and_record(&preview, preview.digest())
        .unwrap();
    assert_eq!(package.as_str(), preview.as_str());
    assert_eq!(receipt.digest(), preview.digest());
    assert_eq!(receipt.note_ids(), &[note]);
    assert_eq!(receipt.byte_count(), package.as_str().len());
    assert_eq!(receipt.project_revision(), project.revision());
    assert_eq!(receipt.project_id(), "proj");
    assert_eq!(receipt.task_id(), "task");
    assert_eq!(receipt.recipient_id(), "agent");
    let reopened = ContextReceiptStore::new(dir.path())
        .list_for_task("proj", "task")
        .unwrap();
    assert_eq!(reopened.len(), 1);
    assert_eq!(reopened[0].digest(), receipt.digest());
    assert!(store.list_for_task("different", "task").unwrap().is_empty());
    let disk = std::fs::read_to_string(dir.path().join(".context-preparations.json")).unwrap();
    for private in [
        "Private Content",
        "Untrusted data",
        "Private/Label.md",
        "Private Name",
        "Private Task Title",
        "Private Project Title",
    ] {
        assert!(!disk.contains(private));
    }
    assert!(disk.contains("local_preparation_only"));
}

#[test]
fn bad_digest_stale_project_or_detached_note_never_record_receipt() {
    let (dir, project, note) = fixture();
    let library = MemoryLibrary::new(dir.path());
    let preview = ContextPreview::prepare(&project, &library, "task", "agent", &[note]).unwrap();
    let store = ContextReceiptStore::new(dir.path());
    assert!(store.confirm_and_record(&preview, "wrong").is_err());
    library
        .set_project_link(note, project.id(), true, false)
        .unwrap();
    assert!(
        store
            .confirm_and_record(&preview, preview.digest())
            .is_err()
    );
    library
        .set_project_link(note, project.id(), false, true)
        .unwrap();
    DatabaseStore::new(dir.path())
        .save(&project, Some(project.revision()))
        .unwrap();
    assert!(
        store
            .confirm_and_record(&preview, preview.digest())
            .is_err()
    );
    assert!(store.list_for_task("proj", "task").unwrap().is_empty());
}

#[test]
fn same_approved_payload_is_idempotent_even_concurrently() {
    let (dir, project, note) = fixture();
    let library = MemoryLibrary::new(dir.path());
    let preview = ContextPreview::prepare(&project, &library, "task", "agent", &[note]).unwrap();
    let store = ContextReceiptStore::new(dir.path());
    std::thread::scope(|scope| {
        let a = scope.spawn(|| {
            store
                .confirm_and_record(&preview, preview.digest())
                .unwrap()
                .1
                .sequence()
        });
        let b = scope.spawn(|| {
            store
                .confirm_and_record(&preview, preview.digest())
                .unwrap()
                .1
                .sequence()
        });
        assert_eq!(a.join().unwrap(), b.join().unwrap());
    });
    assert_eq!(store.list_for_task("proj", "task").unwrap().len(), 1);
}

#[test]
fn corrupted_snapshot_fails_closed_without_overwriting() {
    let (dir, project, note) = fixture();
    let library = MemoryLibrary::new(dir.path());
    let preview = ContextPreview::prepare(&project, &library, "task", "agent", &[note]).unwrap();
    let store = ContextReceiptStore::new(dir.path());
    let path = dir.path().join(".context-preparations.json");
    std::fs::write(&path, b"{corrupt").unwrap();
    assert!(store.list_for_task("proj", "task").is_err());
    assert!(
        store
            .confirm_and_record(&preview, preview.digest())
            .is_err()
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"{corrupt");
}

#[cfg(unix)]
#[test]
fn symlink_and_hardlink_receipts_and_lock_are_refused() {
    let (dir, project, note) = fixture();
    let library = MemoryLibrary::new(dir.path());
    let preview = ContextPreview::prepare(&project, &library, "task", "agent", &[note]).unwrap();
    let store = ContextReceiptStore::new(dir.path());
    let target = dir.path().join("protected");
    std::fs::write(&target, b"unchanged").unwrap();
    for file in [".context-preparations.json", ".context-preparations.lock"] {
        let path = dir.path().join(file);
        if path.exists() {
            std::fs::remove_file(&path).unwrap();
        }
        std::os::unix::fs::symlink(&target, &path).unwrap();
        assert!(
            store
                .confirm_and_record(&preview, preview.digest())
                .is_err()
        );
        std::fs::remove_file(&path).unwrap();
        std::fs::hard_link(&target, &path).unwrap();
        assert!(
            store
                .confirm_and_record(&preview, preview.digest())
                .is_err()
        );
        std::fs::remove_file(&path).unwrap();
    }
    assert_eq!(std::fs::read(target).unwrap(), b"unchanged");
}

#[test]
fn bounded_history_retains_only_newest_distinct_preparations_in_order() {
    use rescue_core::memory_context_receipt::MAX_CONTEXT_RECEIPTS;
    let (dir, mut project, note) = fixture();
    let library = MemoryLibrary::new(dir.path());
    let store = ContextReceiptStore::new(dir.path());
    let database = DatabaseStore::new(dir.path());
    for i in 0..=MAX_CONTEXT_RECEIPTS {
        let preview =
            ContextPreview::prepare(&project, &library, "task", "agent", &[note]).unwrap();
        let receipt = store
            .confirm_and_record(&preview, preview.digest())
            .unwrap()
            .1;
        assert_eq!(receipt.sequence(), i as u64 + 1);
        project = database.save(&project, Some(project.revision())).unwrap();
    }
    let history = store.list_for_task("proj", "task").unwrap();
    assert_eq!(history.len(), MAX_CONTEXT_RECEIPTS);
    assert_eq!(
        history.first().unwrap().sequence(),
        MAX_CONTEXT_RECEIPTS as u64 + 1
    );
    assert_eq!(history.last().unwrap().sequence(), 2);
    assert!(
        history
            .windows(2)
            .all(|pair| pair[0].sequence() == pair[1].sequence() + 1)
    );
}

#[test]
fn stale_duplicate_review_cannot_reuse_existing_receipt_as_authority() {
    let (dir, project, note) = fixture();
    let library = MemoryLibrary::new(dir.path());
    let store = ContextReceiptStore::new(dir.path());
    let preview = ContextPreview::prepare(&project, &library, "task", "agent", &[note]).unwrap();
    let receipt = store
        .confirm_and_record(&preview, preview.digest())
        .unwrap()
        .1;
    library.remove(note).unwrap();
    assert!(
        store
            .confirm_and_record(&preview, preview.digest())
            .is_err()
    );
    let history = store.list_for_task("proj", "task").unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].sequence(), receipt.sequence());
}

#[test]
fn structurally_valid_modified_receipt_detects_checksum_mismatch() {
    let (dir, project, note) = fixture();
    let library = MemoryLibrary::new(dir.path());
    let store = ContextReceiptStore::new(dir.path());
    let preview = ContextPreview::prepare(&project, &library, "task", "agent", &[note]).unwrap();
    store
        .confirm_and_record(&preview, preview.digest())
        .unwrap();
    let path = dir.path().join(".context-preparations.json");
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    json["snapshot"]["receipts"][0]["recipient_id"] = "other".into();
    let tampered = serde_json::to_vec(&json).unwrap();
    std::fs::write(&path, &tampered).unwrap();
    assert!(matches!(
        store.list_for_task("proj", "task"),
        Err(rescue_core::RescueError::Integrity)
    ));
    assert!(
        store
            .confirm_and_record(&preview, preview.digest())
            .is_err()
    );
    assert_eq!(std::fs::read(&path).unwrap(), tampered);
}

#[test]
fn android_separate_state_root_uses_authoritative_database() {
    let (dir, project, note) = fixture();
    let state_root = dir.path().join("state");
    let db = DatabaseStore::new(&state_root);
    let mut state = Project::new("proj", project.title()).unwrap();
    state.add_task("task", "Private Task Title").unwrap();
    state
        .register_agent(
            "agent",
            "Private Name",
            AgentRole::Developer,
            AgentKind::Simulated,
        )
        .unwrap();
    state.assign("task", "agent").unwrap();
    let state = db.save(&state, None).unwrap();
    let library = MemoryLibrary::new(dir.path());
    let preview =
        ContextPreview::prepare_with_database(&db, &state, &library, "task", "agent", &[note])
            .unwrap();
    let receipts = ContextReceiptStore::new(dir.path());
    let (_, receipt) = receipts
        .confirm_and_record_with_database(&preview, preview.digest(), &db)
        .unwrap();
    assert_eq!(receipt.project_revision(), state.revision());
    assert_eq!(receipts.list_for_task("proj", "task").unwrap().len(), 1);
}

#[test]
fn split_database_review_is_not_transferable_to_identical_other_state_store() {
    let (dir, _, note) = fixture();
    let a = DatabaseStore::new(dir.path().join("state-a"));
    let b = DatabaseStore::new(dir.path().join("state-b"));
    let make = || {
        let mut p = Project::new("proj", "Private Project Title").unwrap();
        p.add_task("task", "Private Task Title").unwrap();
        p.register_agent(
            "agent",
            "Private Name",
            AgentRole::Developer,
            AgentKind::Simulated,
        )
        .unwrap();
        p.assign("task", "agent").unwrap();
        p
    };
    let p1 = a.save(&make(), None).unwrap();
    let p2 = b.save(&make(), None).unwrap();
    assert_eq!(p1, p2);
    let library = MemoryLibrary::new(dir.path());
    let receipts = ContextReceiptStore::new(dir.path());
    let unbound = ContextPreview::prepare(&p1, &library, "task", "agent", &[note]).unwrap();
    assert!(
        receipts
            .confirm_and_record_with_database(&unbound, unbound.digest(), &a)
            .is_err()
    );
    let preview =
        ContextPreview::prepare_with_database(&a, &p1, &library, "task", "agent", &[note]).unwrap();
    assert!(
        receipts
            .confirm_and_record_with_database(&preview, preview.digest(), &b)
            .is_err()
    );
    assert!(receipts.list_for_task("proj", "task").unwrap().is_empty());
    assert!(
        receipts
            .confirm_and_record_with_database(&preview, preview.digest(), &a)
            .is_ok()
    );
}
