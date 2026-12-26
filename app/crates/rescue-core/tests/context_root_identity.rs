use rescue_core::{
    Project,
    agents::{AgentKind, AgentRole},
    database::DatabaseStore,
    memory_context::ContextPreview,
    memory_context_receipt::ContextReceiptStore,
    memory_library::MemoryLibrary,
};
fn fixture(root: &std::path::Path) -> (Project, MemoryLibrary, u64) {
    let mut p = Project::new("project", "Project").unwrap();
    p.add_task("task", "Task").unwrap();
    p.register_agent("agent", "Agent", AgentRole::Developer, AgentKind::Simulated)
        .unwrap();
    p.assign("task", "agent").unwrap();
    let p = DatabaseStore::new(root).save(&p, None).unwrap();
    let l = MemoryLibrary::new(root);
    let n = l.import(b"# Same identical body").unwrap().0;
    l.set_project_link(n, "project", false, true).unwrap();
    (p, l, n)
}
#[test]
fn context_preview_from_different_private_root_is_not_valid() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let (p, l, n) = fixture(a.path());
    let (p2, l2, n2) = fixture(b.path());
    assert_eq!(p, p2);
    assert_eq!(n, n2);
    let review = ContextPreview::prepare(&p, &l, "task", "agent", &[n]).unwrap();
    assert_eq!(
        review.as_str(),
        ContextPreview::prepare(&p2, &l2, "task", "agent", &[n2])
            .unwrap()
            .as_str()
    );
    assert!(
        ContextReceiptStore::new(b.path())
            .confirm_and_record(&review, review.digest())
            .is_err()
    );
}
