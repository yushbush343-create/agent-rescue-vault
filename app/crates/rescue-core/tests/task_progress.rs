use rescue_core::{Project, TaskState, database::DatabaseStore};

#[test]
fn explicitly_recorded_progress_persists_and_is_not_completion() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let mut p = Project::new("demo", "Demo").unwrap();
    p.add_task("a", "A").unwrap();
    assert_eq!(p.tasks()[0].reported_progress(), None);
    assert!(p.record_task_progress("a", 30).is_err());
    p.transition("a", TaskState::Running).unwrap();
    p.record_task_progress("a", 30).unwrap();
    assert_eq!(p.tasks()[0].reported_progress(), Some(30));
    let saved = p.clone();
    assert!(p.record_task_progress("a", 101).is_err());
    assert_eq!(p, saved);
    p.record_task_progress("a", 100).unwrap();
    assert_eq!(p.tasks()[0].state(), TaskState::Running);
    p.transition("a", TaskState::Interrupted).unwrap();
    assert_eq!(p.tasks()[0].reported_progress(), Some(100));
    assert!(p.record_task_progress("a", 10).is_err());
    let saved = db.save(&p, None).unwrap();
    assert_eq!(db.load("demo").unwrap(), saved);
    let report = rescue_core::memory_export::render_task_history(&saved).unwrap();
    assert!(report.as_str().contains("Locally reported progress: 100%"));
    assert!(report.as_str().contains("Interrupted"));
}
