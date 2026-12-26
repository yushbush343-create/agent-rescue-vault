use rescue_core::{
    Project,
    agents::{AgentKind, AgentRole},
    database::DatabaseStore,
    memory_context::ContextPreview,
    memory_context_receipt::ContextReceiptStore,
    memory_library::MemoryLibrary,
};
fn fixture(db: &DatabaseStore) -> Project {
    let mut p = Project::new("project", "Project").unwrap();
    p.add_task("task", "Task").unwrap();
    p.register_agent("agent", "Agent", AgentRole::Developer, AgentKind::Simulated)
        .unwrap();
    p.assign("task", "agent").unwrap();
    db.save(&p, None).unwrap()
}
#[test]
fn identical_other_database_is_not_the_reviewed_database() {
    let dir = tempfile::tempdir().unwrap();
    let first = DatabaseStore::new(dir.path().join("state-a"));
    let second = DatabaseStore::new(dir.path().join("state-b"));
    let p = fixture(&first);
    let p2 = fixture(&second);
    assert_eq!(p, p2);
    let library = MemoryLibrary::new(dir.path());
    let n = library.import(b"# identical private note").unwrap().0;
    library.set_project_link(n, "project", false, true).unwrap();
    let preview =
        ContextPreview::prepare_with_database(&first, &p, &library, "task", "agent", &[n]).unwrap();
    let store = ContextReceiptStore::new(dir.path());
    assert!(
        store
            .confirm_and_record_with_database(&preview, preview.digest(), &second)
            .is_err()
    );
    assert!(store.list_for_task("project", "task").unwrap().is_empty());
    let unbound = ContextPreview::prepare(&p, &library, "task", "agent", &[n]).unwrap();
    assert!(
        store
            .confirm_and_record_with_database(&unbound, unbound.digest(), &first)
            .is_err()
    );
    assert!(
        store
            .confirm_and_record_with_database(&preview, preview.digest(), &first)
            .is_ok()
    );
    #[cfg(unix)]
    {
        let database = dir.path().join("state-a").join("agent-rescue.sqlite3");
        let original = dir.path().join("preserved-db.sqlite3");
        std::fs::rename(&database, &original).unwrap();
        std::fs::copy(&original, &database).unwrap();
        assert_eq!(first.load("project").unwrap(), p);
        assert!(
            store
                .confirm_and_record_with_database(&preview, preview.digest(), &first)
                .is_err()
        );
    }
    assert_eq!(store.list_for_task("project", "task").unwrap().len(), 1);
}
