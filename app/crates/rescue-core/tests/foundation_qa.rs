//! Independent Phase 1 persistence/dashboard acceptance on a host, not Android runtime.
use rescue_core::agents::{AgentKind, AgentRole};
use rescue_core::{Project, TaskState, dashboard::summarize, database::DatabaseStore};

#[test]
fn dense_project_dashboard_and_reopen_respect_limits_and_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let store = DatabaseStore::new(dir.path());
    let mut p = Project::new("large", "Large project").unwrap();
    for i in 0..4096 {
        let title = format!("Task {i} {}", "αβ中文".repeat(27));
        p.add_task(&format!("task-{i}"), &title).unwrap();
    }
    let before = p.clone();
    assert!(p.add_task("overflow", "Overflow").is_err());
    assert_eq!(p, before);
    p.register_agent(
        "sim",
        "Simulation",
        AgentRole::Developer,
        AgentKind::Simulated,
    )
    .unwrap();
    p.register_agent(
        "provider",
        "Unconnected provider",
        AgentRole::Developer,
        AgentKind::Provider {
            name: "Example".into(),
        },
    )
    .unwrap();
    rescue_core::simulation::start(&mut p, "task-0", "sim").unwrap();
    p.record_task_progress("task-0", 100).unwrap();
    p.transition("task-1", TaskState::Running).unwrap();
    p.transition("task-1", TaskState::Completed).unwrap();
    let saved = store.save(&p, None).unwrap();
    let reopened = DatabaseStore::new(dir.path()).load("large").unwrap();
    assert_eq!(reopened, saved);
    let summary = summarize(&reopened).unwrap();
    assert_eq!(summary.tasks.total, 4096);
    assert_eq!(summary.tasks.running, 1);
    assert_eq!(summary.tasks.completed, 1);
    assert_eq!(summary.tasks.pending, 4094);
    assert_eq!(summary.agents.total, 2);
    assert_eq!(summary.agents.observed_providers, 0);
    assert_eq!(summary.agents.unverified_providers, 1);
    assert_eq!(summary.reported_progress.unwrap().sample_count, 1);
    assert_eq!(summary.ready_tasks, 4094);
    assert_eq!(summary.saved_revision, Some(1));
    assert_eq!(reopened.workflow().events().len(), 1024);
}

#[test]
fn unicode_titles_survive_edit_reopen_and_revision_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let store = DatabaseStore::new(dir.path());
    let mut p = Project::new("demo", "Agent Rescue").unwrap();
    p.add_task("title", "初めまして 👋").unwrap();
    let saved = store.save(&p, None).unwrap();
    let mut edit = store.load("demo").unwrap();
    edit.rename_task("title", "Magandang araw — مرحبًا — 👩🏽‍💻")
        .unwrap();
    let committed = store.save(&edit, Some(edit.revision())).unwrap();
    assert!(store.save(&saved, Some(saved.revision())).is_err());
    assert_eq!(store.load("demo").unwrap(), committed);
    assert_eq!(committed.tasks()[0].title(), "Magandang araw — مرحبًا — 👩🏽‍💻");
}
