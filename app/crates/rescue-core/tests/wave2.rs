use rescue_core::agents::{AgentKind, AgentRole, AgentStatus};
use rescue_core::recovery::{RecoveryContext, RecoveryPackage, Reference};
use rescue_core::{Project, Store, TaskState};

fn fixture() -> (tempfile::TempDir, Project) {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path());
    let mut project = Project::new("demo", "Demo project").unwrap();
    for id in ["alpha", "beta"] {
        project
            .register_agent(id, id, AgentRole::Developer, AgentKind::Simulated)
            .unwrap();
    }
    project.add_task("draft", "Draft").unwrap();
    project.assign("draft", "alpha").unwrap();
    project.transition("draft", TaskState::Running).unwrap();
    project
        .record_simulated_status("alpha", AgentStatus::Working)
        .unwrap();
    let saved = store.save(&project, None).unwrap();
    assert_eq!(saved.revision(), 1);
    (temp, store.recover("demo").unwrap())
}

fn context() -> RecoveryContext {
    RecoveryContext {
        summary: "Task interrupted deliberately for recovery QA".into(),
        next_action: "Review the draft and finish".into(),
        remaining_work: vec!["Review the draft".into()],
        attempted_solutions: vec!["Created draft".into()],
        evidence: vec![],
        artifacts: vec![Reference {
            id: "draft-artifact".into(),
            digest: blake3::hash(b"draft").to_hex().to_string(),
        }],
    }
}

#[test]
fn recovered_package_round_trips_and_rejects_tampering_stale_snapshot() {
    let (temp, mut project) = fixture();
    let store = Store::new(temp.path());
    let package = RecoveryPackage::create(&project, "draft", context()).unwrap();
    let raw = package.to_json().unwrap();
    let round_trip = RecoveryPackage::from_json(&raw).unwrap();
    round_trip
        .validate_against(&store.load("demo").unwrap())
        .unwrap();
    let tampered = String::from_utf8(raw)
        .unwrap()
        .replace("Review the draft and finish", "Run an unrelated action");
    assert!(RecoveryPackage::from_json(tampered.as_bytes()).is_err());
    project.handoff_stopped("draft", "alpha", "beta").unwrap();
    let reassigned = store.save(&project, Some(project.revision())).unwrap();
    assert!(round_trip.validate_against(&reassigned).is_err());
    assert_eq!(store.load("demo").unwrap(), reassigned);
}

#[test]
fn recovery_packages_refuse_new_unsaved_or_resumed_tasks() {
    let (temp, mut project) = fixture();
    let store = Store::new(temp.path());
    let mut fresh = Project::new("fresh", "Fresh").unwrap();
    fresh.add_task("draft", "Draft").unwrap();
    fresh.transition("draft", TaskState::Running).unwrap();
    fresh.transition("draft", TaskState::Interrupted).unwrap();
    assert!(RecoveryPackage::create(&fresh, "draft", context()).is_err());
    project.handoff_stopped("draft", "alpha", "beta").unwrap();
    project.transition("draft", TaskState::Running).unwrap();
    let saved = store.save(&project, Some(project.revision())).unwrap();
    assert!(RecoveryPackage::create(&saved, "draft", context()).is_err());
}

#[test]
fn complete_simulated_recovery_workflow_preserves_context_and_ownership() {
    use rescue_core::simulation;
    let temp = tempfile::tempdir().unwrap();
    let store = Store::new(temp.path());
    let mut project = Project::new("demo", "Demo project").unwrap();
    for id in ["alpha", "beta"] {
        project
            .register_agent(id, id, AgentRole::Developer, AgentKind::Simulated)
            .unwrap();
    }
    project.add_task("draft", "Draft").unwrap();
    simulation::start(&mut project, "draft", "alpha").unwrap();
    let started = store.save(&project, None).unwrap();
    let mut project = store.load("demo").unwrap();
    simulation::interrupt(&mut project, "draft", "alpha").unwrap();
    let snapshot = store.save(&project, Some(project.revision())).unwrap();
    let package = RecoveryPackage::create(&snapshot, "draft", context()).unwrap();
    let encoded_context = package.to_json().unwrap();
    drop(project);
    let mut recovered = store.load("demo").unwrap();
    let restored_context = RecoveryPackage::from_json(&encoded_context).unwrap();
    assert_eq!(restored_context.context(), &context());
    assert_eq!(restored_context.assignee(), Some("alpha"));
    restored_context.validate_against(&recovered).unwrap();
    simulation::reassign(&mut recovered, "draft", "alpha", "beta").unwrap();
    assert_eq!(recovered.tasks()[0].state(), TaskState::Interrupted);
    assert_eq!(recovered.agents().assignee("draft"), Some("beta"));
    let unchanged = recovered.clone();
    assert!(simulation::start(&mut recovered, "draft", "alpha").is_err());
    assert_eq!(recovered, unchanged);
    simulation::start(&mut recovered, "draft", "beta").unwrap();
    simulation::complete(&mut recovered, "draft", "beta").unwrap();
    let final_state = store.save(&recovered, Some(recovered.revision())).unwrap();
    assert!(store.save(&started, Some(started.revision())).is_err());
    assert_eq!(store.load("demo").unwrap(), final_state);
    assert_eq!(final_state.tasks()[0].state(), TaskState::Completed);
    assert_eq!(final_state.agents().assignee("draft"), None);
}

#[test]
fn simulated_helpers_are_atomic_when_dependencies_or_provider_gate_reject() {
    use rescue_core::simulation;
    let mut project = Project::new("demo", "Demo project").unwrap();
    project
        .register_agent("alpha", "Alpha", AgentRole::Developer, AgentKind::Simulated)
        .unwrap();
    project
        .register_agent(
            "provider",
            "Provider",
            AgentRole::Developer,
            AgentKind::Provider {
                name: "Example".into(),
            },
        )
        .unwrap();
    project.add_task("pre", "Prerequisite").unwrap();
    project.add_task("draft", "Draft").unwrap();
    project.set_dependencies("draft", &["pre".into()]).unwrap();
    let before = project.clone();
    assert!(simulation::start(&mut project, "draft", "alpha").is_err());
    assert_eq!(project, before);
    assert!(simulation::start(&mut project, "pre", "provider").is_err());
    assert_eq!(project, before);
    assert!(simulation::complete(&mut project, "draft", "alpha").is_err());
    assert_eq!(project, before);
}

#[test]
fn public_history_excludes_unreviewed_titles_and_does_not_overwrite_vault() {
    use rescue_core::memory_export::{render_task_history, write_new_markdown};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let state = tempfile::tempdir().unwrap();
    let store = Store::new(state.path());
    let title = "TOKEN=VeryPrivate [click](https://example.invalid)";
    let mut project = Project::new("demo", title).unwrap();
    project.add_task("draft", title).unwrap();
    project
        .register_agent("alpha", title, AgentRole::Developer, AgentKind::Simulated)
        .unwrap();
    rescue_core::simulation::start(&mut project, "draft", "alpha").unwrap();
    let saved = store.save(&project, None).unwrap();
    let doc = render_task_history(&saved).unwrap();
    assert!(doc.as_str().contains("`demo`"));
    assert!(doc.as_str().contains("`draft`"));
    assert!(!doc.as_str().contains("VeryPrivate"));
    assert!(!doc.as_str().contains("example.invalid"));
    assert!(std::fs::read_dir(root).unwrap().next().is_none());
    let path = write_new_markdown(root, "demo.md", &doc).unwrap();
    assert!(path.starts_with(root));
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes, doc.as_str().as_bytes());
    assert!(write_new_markdown(root, "demo.md", &doc).is_err());
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    assert!(write_new_markdown(root, "../escape.md", &doc).is_err());
}
