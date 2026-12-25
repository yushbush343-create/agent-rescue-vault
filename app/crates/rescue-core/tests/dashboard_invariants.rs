use rescue_core::{Project, TaskState, dashboard::summarize};

#[test]
fn failed_retry_starts_without_stale_estimate_even_after_persistence() {
    let dir = tempfile::tempdir().unwrap();
    let store = rescue_core::database::DatabaseStore::new(dir.path());
    let mut p = Project::new("retry", "Retry").unwrap();
    p.add_task("a", "A").unwrap();
    p.transition("a", TaskState::Running).unwrap();
    p.record_task_progress("a", 100).unwrap();
    p.transition("a", TaskState::Failed).unwrap();
    assert_eq!(p.tasks()[0].reported_progress(), Some(100));
    assert_eq!(summarize(&p).unwrap().reported_progress, None);
    p.transition("a", TaskState::Pending).unwrap();
    assert_eq!(p.tasks()[0].reported_progress(), None);
    p.transition("a", TaskState::Running).unwrap();
    assert_eq!(summarize(&p).unwrap().reported_progress, None);
    p.record_task_progress("a", 0).unwrap();
    let saved = store.save(&p, None).unwrap();
    assert_eq!(saved, store.load("retry").unwrap());
    let s = summarize(&saved).unwrap();
    assert_eq!(s.completion_percent, Some(0));
    assert_eq!(s.reported_progress.unwrap().mean_percent, 0);
}

#[test]
fn title_limit_is_explicit_utf8_bytes_and_rejects_without_mutation() {
    let mut p = Project::new("title", &"🐉".repeat(128)).unwrap();
    p.add_task("task", &"🐉".repeat(128)).unwrap();
    let baseline = p.clone();
    assert!(p.rename_task("task", &"🐉".repeat(129)).is_err());
    assert!(p.add_task("over", &"🐉".repeat(129)).is_err());
    assert_eq!(p, baseline);
    assert!(Project::new("too_long", &"🐉".repeat(129)).is_err());
}

#[test]
fn one_simulated_owner_and_stale_persistence_revision_rejected() {
    use rescue_core::{
        agents::{AgentKind, AgentRole},
        simulation,
    };
    let d = tempfile::tempdir().unwrap();
    let store = rescue_core::database::DatabaseStore::new(d.path());
    let mut p = Project::new("owners", "Owners").unwrap();
    for id in ["first", "second"] {
        p.register_agent(id, id, AgentRole::Developer, AgentKind::Simulated)
            .unwrap();
        p.add_task(id, id).unwrap();
    }
    let saved = store.save(&p, None).unwrap();
    let mut a = saved.clone();
    let mut b = saved.clone();
    simulation::start(&mut a, "first", "first").unwrap();
    simulation::start(&mut b, "first", "second").unwrap();
    let a = store.save(&a, Some(saved.revision())).unwrap();
    assert!(store.save(&b, Some(saved.revision())).is_err());
    let mut reopened = store.load("owners").unwrap();
    assert_eq!(reopened, a);
    let baseline = reopened.clone();
    assert!(simulation::start(&mut reopened, "first", "second").is_err());
    assert!(simulation::start(&mut reopened, "second", "first").is_err());
    assert_eq!(reopened, baseline);
}

/// Captured from the actual pre-fix CLI, using its SQLite payload, after
/// progress 100 -> Failed -> Pending -> Running; preserve historical snapshots.
#[test]
fn legacy_retry_snapshot_loads_and_new_retry_resets_estimate() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = include_bytes!("fixtures/pre-progress-reset.json");
    std::fs::write(dir.path().join("legacy.json"), fixture).unwrap();
    let store = rescue_core::Store::new(dir.path());
    let mut p = store.load("legacy").unwrap();
    assert_eq!(p.revision(), 7);
    assert_eq!(p.tasks()[0].reported_progress(), Some(100));
    assert_eq!(p.tasks()[0].state(), TaskState::Running);
    p.transition("a", TaskState::Failed).unwrap();
    p.transition("a", TaskState::Pending).unwrap();
    assert_eq!(p.tasks()[0].reported_progress(), None);
    let saved = store.save(&p, Some(7)).unwrap();
    assert_eq!(saved, store.load("legacy").unwrap());
}

#[test]
fn deterministic_dashboard_at_maximum_task_count() {
    let mut p = Project::new("large", "Large").unwrap();
    for i in 0..4096 {
        let id = format!("task-{i}");
        p.add_task(&id, &id).unwrap();
        match i % 4 {
            0 => {}
            1 => p.transition(&id, TaskState::Running).unwrap(),
            2 => {
                p.transition(&id, TaskState::Running).unwrap();
                p.record_task_progress(&id, 0).unwrap();
                p.transition(&id, TaskState::Interrupted).unwrap();
            }
            _ => {
                p.transition(&id, TaskState::Running).unwrap();
                p.transition(&id, TaskState::Completed).unwrap();
            }
        }
    }
    let start = std::time::Instant::now();
    let metrics = summarize(&p).unwrap();
    let elapsed = start.elapsed();
    assert_eq!(metrics.tasks.total, 4096);
    assert_eq!(metrics.tasks.running, 1024);
    assert_eq!(metrics.tasks.interrupted, 1024);
    assert_eq!(metrics.tasks.completed, 1024);
    assert_eq!(metrics.tasks.pending, 1024);
    assert_eq!(metrics.ready_tasks, 2048);
    assert_eq!(metrics.completion_percent, Some(25));
    assert_eq!(metrics.reported_progress.unwrap().sample_count, 1024);
    let repeated = summarize(&p).unwrap();
    assert_eq!(repeated.reported_progress.unwrap().mean_percent, 0);
    // Report host debug timing, but never gate CI on shared machine speed.
    println!("Host dashboard summarize (4096 tasks): {elapsed:?}");
}
