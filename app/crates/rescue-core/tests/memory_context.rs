use rescue_core::{
    Project, Store, TaskState,
    agents::{AgentKind, AgentRole},
    memory_context::{ContextPreview, MAX_CONTEXT_BYTES, MAX_CONTEXT_NOTES},
    memory_library::MemoryLibrary,
};

fn fixture() -> (tempfile::TempDir, Project, MemoryLibrary, u64, u64) {
    let dir = tempfile::tempdir().unwrap();
    let lib = MemoryLibrary::new(dir.path());
    let mut p = Project::new("project", "Local project").unwrap();
    p.add_task("task", "Work").unwrap();
    p.register_agent(
        "recipient",
        "Local recipient",
        AgentRole::Developer,
        AgentKind::Simulated,
    )
    .unwrap();
    p.register_agent(
        "other",
        "Another local recipient",
        AgentRole::Developer,
        AgentKind::Simulated,
    )
    .unwrap();
    p.assign("task", "recipient").unwrap();
    let first = lib
        .import_at_path(b"# Review\nFirst notes", Some("Docs/Review.md"))
        .unwrap()
        .0;
    let second = lib.import(b"# Build\nSecond notes").unwrap().0;
    for id in [first, second] {
        lib.set_project_link(id, "project", false, true).unwrap();
    }
    (dir, p, lib, first, second)
}

#[test]
fn exact_review_of_selected_notes_creates_deterministic_local_context_only() {
    let (_dir, p, lib, first, second) = fixture();
    let omitted = lib.import(b"not selected").unwrap().0;
    lib.set_project_link(omitted, "project", false, true)
        .unwrap();
    let preview = ContextPreview::prepare(&p, &lib, "task", "recipient", &[second, first]).unwrap();
    let reordered =
        ContextPreview::prepare(&p, &lib, "task", "recipient", &[first, second]).unwrap();
    assert_eq!(preview.digest(), reordered.digest());
    let package = preview.confirm(&p, &lib, preview.digest()).unwrap();
    assert_eq!(package.as_str(), preview.as_str());
    let json: serde_json::Value = serde_json::from_str(package.as_str()).unwrap();
    assert_eq!(json["project_id"], "project");
    assert_eq!(json["task_id"], "task");
    assert_eq!(json["recipient_id"], "recipient");
    assert_eq!(json["delivery"], "local_simulation_only");
    assert_eq!(json["notes"][0]["body"], "# Review\nFirst notes");
    assert_eq!(json["notes"][1]["body"], "# Build\nSecond notes");
    assert!(!package.as_str().contains("not selected"));
    assert_eq!(lib.list().unwrap().len(), 3);
}

#[test]
fn confirmation_rejects_wrong_review_digest_without_releasing_note_contents() {
    let (_dir, p, lib, first, _) = fixture();
    let preview = ContextPreview::prepare(&p, &lib, "task", "recipient", &[first]).unwrap();
    assert!(preview.confirm(&p, &lib, "unapproved").is_err());
}

#[test]
fn selection_is_explicit_project_scoped_and_recipient_must_own_task() {
    let (_dir, p, lib, first, _) = fixture();
    let unlinked = lib.import(b"private unrelated note").unwrap().0;
    assert!(ContextPreview::prepare(&p, &lib, "task", "recipient", &[]).is_err());
    assert!(ContextPreview::prepare(&p, &lib, "task", "recipient", &[first, first]).is_err());
    assert!(ContextPreview::prepare(&p, &lib, "task", "recipient", &[first, unlinked]).is_err());
    assert!(ContextPreview::prepare(&p, &lib, "task", "other", &[first]).is_err());
    assert!(ContextPreview::prepare(&p, &lib, "absent", "recipient", &[first]).is_err());
}

#[test]
fn stale_detachment_and_deletion_reject_prior_review() {
    let (_dir, p, lib, first, second) = fixture();
    let preview = ContextPreview::prepare(&p, &lib, "task", "recipient", &[first, second]).unwrap();
    lib.set_project_link(first, "project", true, false).unwrap();
    assert!(preview.confirm(&p, &lib, preview.digest()).is_err());
    lib.set_project_link(first, "project", false, true).unwrap();
    lib.remove(second).unwrap();
    assert!(preview.confirm(&p, &lib, preview.digest()).is_err());
}

#[test]
fn changed_assignment_completion_and_persisted_revision_invalidate_preview() {
    let (dir, p, lib, first, _) = fixture();
    let store = Store::new(dir.path().join("projects"));
    let p = store.save(&p, None).unwrap();
    let preview = ContextPreview::prepare(&p, &lib, "task", "recipient", &[first]).unwrap();
    let mut changed = p.clone();
    changed.release_stopped("task", "recipient").unwrap();
    changed.assign("task", "other").unwrap();
    assert!(preview.confirm(&changed, &lib, preview.digest()).is_err());
    let changed = store.save(&p, Some(p.revision())).unwrap();
    assert!(preview.confirm(&changed, &lib, preview.digest()).is_err());
    let mut terminal = p.clone();
    terminal.transition("task", TaskState::Cancelled).unwrap();
    assert!(preview.confirm(&terminal, &lib, preview.digest()).is_err());
}

#[test]
fn selection_count_and_exact_serialized_size_are_bounded() {
    let (_dir, p, lib, first, _) = fixture();
    assert!(
        ContextPreview::prepare(
            &p,
            &lib,
            "task",
            "recipient",
            &[first; MAX_CONTEXT_NOTES + 1]
        )
        .is_err()
    );
    let escaped = lib.import(&vec![b'\\'; MAX_CONTEXT_BYTES / 2]).unwrap().0;
    lib.set_project_link(escaped, "project", false, true)
        .unwrap();
    assert!(ContextPreview::prepare(&p, &lib, "task", "recipient", &[escaped]).is_err());
}

#[test]
fn other_project_same_task_and_recipient_cannot_reuse_review() {
    let (_dir, p, lib, first, _) = fixture();
    lib.set_project_link(first, "other-project", false, true)
        .unwrap();
    let preview = ContextPreview::prepare(&p, &lib, "task", "recipient", &[first]).unwrap();
    let mut other = Project::new("other-project", "Different project").unwrap();
    other.add_task("task", "Work").unwrap();
    other
        .register_agent(
            "recipient",
            "Local recipient",
            AgentRole::Developer,
            AgentKind::Simulated,
        )
        .unwrap();
    other.assign("task", "recipient").unwrap();
    let other_preview =
        ContextPreview::prepare(&other, &lib, "task", "recipient", &[first]).unwrap();
    assert_ne!(preview.digest(), other_preview.digest());
    assert!(preview.confirm(&other, &lib, preview.digest()).is_err());
}

#[test]
fn unrelated_note_import_does_not_grant_or_change_selected_context() {
    let (_dir, p, lib, first, _) = fixture();
    let preview = ContextPreview::prepare(&p, &lib, "task", "recipient", &[first]).unwrap();
    let other = lib.import(b"Unselected private data").unwrap().0;
    lib.set_project_link(other, "project", false, true).unwrap();
    let result = preview.confirm(&p, &lib, preview.digest()).unwrap();
    assert_eq!(result.as_str(), preview.as_str());
    assert!(!result.as_str().contains("Unselected private data"));
}

#[test]
fn exactly_limit_succeeds_and_one_additional_encoded_byte_fails() {
    let (_dir, p, lib, _, _) = fixture();
    let tiny = lib.import(b"x").unwrap().0;
    lib.set_project_link(tiny, "project", false, true).unwrap();
    let sample = ContextPreview::prepare(&p, &lib, "task", "recipient", &[tiny]).unwrap();
    let body_bytes = MAX_CONTEXT_BYTES - sample.as_str().len() + 1;
    let exact = lib.import(&vec![b'x'; body_bytes]).unwrap().0;
    lib.set_project_link(exact, "project", false, true).unwrap();
    let preview = ContextPreview::prepare(&p, &lib, "task", "recipient", &[exact]).unwrap();
    assert_eq!(preview.as_str().len(), MAX_CONTEXT_BYTES);
    assert_eq!(
        preview
            .confirm(&p, &lib, preview.digest())
            .unwrap()
            .as_str()
            .len(),
        MAX_CONTEXT_BYTES
    );
    let excess = lib.import(&vec![b'x'; body_bytes + 1]).unwrap().0;
    lib.set_project_link(excess, "project", false, true)
        .unwrap();
    assert!(ContextPreview::prepare(&p, &lib, "task", "recipient", &[excess]).is_err());
}
