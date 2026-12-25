use rescue_core::{Project, RescueError, Store, TaskState, database::DatabaseStore};
#[test]
fn database_migrates_legacy_once_and_preserves_original() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = Store::new(dir.path());
    let p = legacy
        .save(&Project::new("demo", "Original").unwrap(), None)
        .unwrap();
    let original = std::fs::read(dir.path().join("demo.json")).unwrap();
    let d = DatabaseStore::new(dir.path());
    assert_eq!(d.load("demo").unwrap(), p);
    let mut next = p.clone();
    next.add_task("a", "A").unwrap();
    let next = d.save(&next, Some(1)).unwrap();
    assert_eq!(DatabaseStore::new(dir.path()).load("demo").unwrap(), next);
    assert_eq!(
        std::fs::read(dir.path().join("demo.json")).unwrap(),
        original
    );
    assert!(matches!(
        d.save(&p, Some(1)),
        Err(RescueError::Conflict { .. })
    ));
    assert_eq!(d.integrity_check().unwrap(), "ok");
}
#[test]
fn rejects_corrupt_legacy_and_future_schema() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("demo.json"), b"broken").unwrap();
    let d = DatabaseStore::new(dir.path());
    assert!(d.load("demo").is_err());
    assert!(
        d.save(&Project::new("demo", "Other").unwrap(), None)
            .is_err()
    );
    assert_eq!(
        std::fs::read(dir.path().join("demo.json")).unwrap(),
        b"broken"
    );
    let conn = rusqlite::Connection::open(dir.path().join("agent-rescue.sqlite3")).unwrap();
    conn.pragma_update(None, "user_version", 999).unwrap();
    assert!(d.load("demo").is_err());
}
#[test]
fn preserves_private_state_and_interruption() {
    let dir = tempfile::tempdir().unwrap();
    let d = DatabaseStore::new(dir.path());
    let mut p = Project::new("demo", "Demo").unwrap();
    p.add_task("a", "A").unwrap();
    p.transition("a", TaskState::Running).unwrap();
    let p = d.save(&p, None).unwrap();
    let recovered = d.recover("demo").unwrap();
    assert_eq!(recovered.revision(), p.revision() + 1);
    assert_eq!(recovered.tasks()[0].state(), TaskState::Interrupted);
    assert_eq!(d.load("demo").unwrap(), recovered);
    assert_eq!(d.recover("demo").unwrap(), recovered);
}

#[test]
fn concurrent_writers_same_revision_commit_once() {
    use std::sync::{Arc, Barrier};
    let dir = tempfile::tempdir().unwrap();
    let d = DatabaseStore::new(dir.path());
    let original = d
        .save(&Project::new("demo", "Demo").unwrap(), None)
        .unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let results = std::thread::scope(|scope| {
        let spawn = |id: &'static str| {
            let path = dir.path().to_owned();
            let gate = barrier.clone();
            let mut p = original.clone();
            scope.spawn(move || {
                p.add_task(id, id).unwrap();
                gate.wait();
                DatabaseStore::new(path).save(&p, Some(p.revision()))
            })
        };
        let a = spawn("first");
        let b = spawn("second");
        [a.join().unwrap(), b.join().unwrap()]
    });
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(RescueError::Conflict { .. })))
            .count(),
        1
    );
    let saved = d.load("demo").unwrap();
    assert_eq!(saved.revision(), original.revision() + 1);
    assert_eq!(saved.tasks().len(), 1);
    assert_eq!(
        &saved,
        results.iter().find_map(|r| r.as_ref().ok()).unwrap()
    );
}

#[test]
fn corrupt_database_row_fails_closed_without_legacy_fallback_or_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = Store::new(dir.path());
    let initial = legacy
        .save(&Project::new("demo", "Legacy").unwrap(), None)
        .unwrap();
    let d = DatabaseStore::new(dir.path());
    let mut project = d.load("demo").unwrap();
    project.add_task("draft", "Draft").unwrap();
    let project = d.save(&project, Some(project.revision())).unwrap();
    let db_path = dir.path().join("agent-rescue.sqlite3");
    let conn = rusqlite::Connection::open(db_path).unwrap();
    let broken = b"corrupt-checkpoint-data";
    conn.execute(
        "UPDATE projects SET payload=?1 WHERE id='demo'",
        [broken.as_slice()],
    )
    .unwrap();
    assert!(d.load("demo").is_err());
    assert!(d.save(&project, Some(project.revision())).is_err());
    assert_eq!(legacy.load("demo").unwrap(), initial);
    let preserved: Vec<u8> = conn
        .query_row("SELECT payload FROM projects WHERE id='demo'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(preserved, broken);
}

#[cfg(unix)]
#[test]
fn database_and_sidecar_symlinks_rejected() {
    use std::os::unix::fs::symlink;
    for name in [
        "agent-rescue.sqlite3",
        "agent-rescue.sqlite3-journal",
        "agent-rescue.sqlite3-wal",
        "agent-rescue.sqlite3-shm",
    ] {
        let local = tempfile::tempdir().unwrap();
        let remote = tempfile::tempdir().unwrap();
        let outside = remote.path().join("unrelated");
        std::fs::write(&outside, b"unchanged").unwrap();
        symlink(&outside, local.path().join(name)).unwrap();
        let db = DatabaseStore::new(local.path());
        let p = Project::new("demo", "Demo").unwrap();
        assert!(db.save(&p, None).is_err(), "{name}");
        assert_eq!(std::fs::read(outside).unwrap(), b"unchanged");
        assert!(
            std::fs::symlink_metadata(local.path().join(name))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }
}
