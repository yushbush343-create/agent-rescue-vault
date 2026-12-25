use rescue_core::{Project, RescueError, Store, TaskState};
use std::fs;

#[test]
fn state_transitions_are_explicit() {
    let mut p = Project::new("sample", "Test project").unwrap();
    p.add_task("draft", "Write a draft").unwrap();
    assert!(p.transition("draft", TaskState::Completed).is_err());
    p.transition("draft", TaskState::Running).unwrap();
    p.transition("draft", TaskState::Interrupted).unwrap();
    p.transition("draft", TaskState::Running).unwrap();
    p.transition("draft", TaskState::Completed).unwrap();
    assert!(p.transition("draft", TaskState::Running).is_err());
}
#[test]
fn rejects_invalid_or_duplicate_identifiers() {
    assert!(Project::new("../outside", "Bad").is_err());
    let mut p = Project::new("sample", "Test project").unwrap();
    assert!(p.add_task("x", " ").is_err());
    p.add_task("x", "test").unwrap();
    assert!(p.add_task("x", "other").is_err());
}
#[test]
fn persisted_state_round_trips_and_rejects_stale_revision() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(dir.path());
    let p = Project::new("sample", "Test").unwrap();
    let p = s.save(&p, None).unwrap();
    assert_eq!(p.revision(), 1);
    assert_eq!(s.load("sample").unwrap(), p);
    let mut changed = p.clone();
    changed.add_task("one", "First").unwrap();
    let current = s.save(&changed, Some(1)).unwrap();
    assert_eq!(current.revision(), 2);
    assert!(matches!(
        s.save(&p, Some(1)),
        Err(RescueError::Conflict { .. })
    ));
    assert_eq!(s.load("sample").unwrap(), current);
}
#[test]
fn rejects_corrupt_state_without_overwriting_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(dir.path());
    let p = Project::new("sample", "Test").unwrap();
    s.save(&p, None).unwrap();
    let path = dir.path().join("sample.json");
    let mut bytes = fs::read(&path).unwrap();
    let at = bytes.iter().position(|b| *b == b'T').unwrap();
    bytes[at] = b'Z';
    fs::write(&path, &bytes).unwrap();
    assert!(s.load("sample").is_err());
    assert!(s.save(&p, None).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
}
#[test]
fn interrupted_work_is_convertible_to_safe_pending_review() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(dir.path());
    let mut p = Project::new("sample", "Test").unwrap();
    p.add_task("one", "First").unwrap();
    p.transition("one", TaskState::Running).unwrap();
    let p = s.save(&p, None).unwrap();
    let recovered = s.recover("sample").unwrap();
    assert_eq!(recovered.tasks()[0].state(), TaskState::Interrupted);
    assert_eq!(recovered.revision(), p.revision() + 1);
    assert_eq!(s.recover("sample").unwrap(), recovered);
}

#[test]
fn concurrent_writers_cannot_lose_updates() {
    use std::sync::{Arc, Barrier};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_owned();
    let p = Store::new(&root)
        .save(&Project::new("parallel", "Test").unwrap(), None)
        .unwrap();
    let gate = Arc::new(Barrier::new(2));
    let mut threads = Vec::new();
    for id in ["a", "b"] {
        let mut p = p.clone();
        let root = root.clone();
        let gate = Arc::clone(&gate);
        threads.push(std::thread::spawn(move || {
            p.add_task(id, id).unwrap();
            gate.wait();
            Store::new(&root).save(&p, Some(1))
        }));
    }
    let results: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(RescueError::Conflict { .. })))
            .count(),
        1
    );
    let p = Store::new(&root).load("parallel").unwrap();
    assert_eq!(p.tasks().len(), 1);
    assert_eq!(p.revision(), 2);
}
