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

#[test]
fn durable_handoff_binds_package_to_transaction_and_reopens() {
    use rescue_core::{
        agents::{AgentKind, AgentRole},
        recovery::RecoveryContext,
        simulation,
    };
    let dir = tempfile::tempdir().unwrap();
    let store = DatabaseStore::new(dir.path());
    let mut p = Project::new("demo", "Demo").unwrap();
    p.add_task("work", "Work").unwrap();
    for id in ["a", "b"] {
        p.register_agent(id, id, AgentRole::Developer, AgentKind::Simulated)
            .unwrap();
    }
    simulation::start(&mut p, "work", "a").unwrap();
    simulation::interrupt(&mut p, "work", "a").unwrap();
    let p = store.save(&p, None).unwrap();
    let ctx = RecoveryContext {
        summary: "Interrupted local simulation".into(),
        next_action: "Review and resume".into(),
        remaining_work: vec![],
        attempted_solutions: vec![],
        evidence: vec![],
        artifacts: vec![],
    };
    let (next, receipt) = store
        .handoff_simulated("demo", "work", "a", "b", p.revision(), ctx.clone())
        .unwrap();
    assert_eq!(next.agents().assignee("work"), Some("b"));
    assert!(
        store
            .handoff_simulated("demo", "work", "b", "a", p.revision(), ctx)
            .is_err()
    );
    let reopened = DatabaseStore::new(dir.path());
    let stored = reopened
        .handoff_receipt("demo", "work", p.revision())
        .unwrap();
    assert_eq!(receipt, stored);
    assert_eq!(
        reopened.latest_handoff_receipt("demo", "work").unwrap(),
        Some(stored.clone())
    );
    assert_eq!(
        reopened.latest_handoff_receipt("demo", "unknown").unwrap(),
        None
    );
    assert_eq!(
        stored.package.context().summary,
        "Interrupted local simulation"
    );
    assert_eq!(stored.to_agent, "b");
    assert_eq!(stored.result_revision, next.revision());
    stored.package.validate_against(&p).unwrap();
    assert_eq!(reopened.load("demo").unwrap(), next);
}

#[test]
fn schema_one_upgrades_without_losing_saved_project() {
    let dir = tempfile::tempdir().unwrap();
    let d = DatabaseStore::new(dir.path());
    let p = d
        .save(&Project::new("demo", "Demo").unwrap(), None)
        .unwrap();
    let conn = rusqlite::Connection::open(dir.path().join("agent-rescue.sqlite3")).unwrap();
    conn.execute_batch(
        "DROP TABLE recovery_checkpoints; DROP TABLE handoffs; PRAGMA user_version=1;",
    )
    .unwrap();
    drop(conn);
    assert_eq!(d.load("demo").unwrap(), p);
    let conn = rusqlite::Connection::open(dir.path().join("agent-rescue.sqlite3")).unwrap();
    assert_eq!(
        conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        3
    );
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM handoffs", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn catalogs_multiple_projects_without_migrating_until_selected() {
    use rescue_core::database::ProjectSource;
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let legacy = Store::new(dir.path());
    let old = legacy
        .save(&Project::new("legacy", "Legacy title").unwrap(), None)
        .unwrap();
    let mut native = Project::new("native", "Native title").unwrap();
    native.add_task("task", "Task").unwrap();
    let native = db.save(&native, None).unwrap();
    let catalog = db.list_projects().unwrap();
    assert!(catalog.unreadable.is_empty());
    assert_eq!(catalog.projects.len(), 2);
    assert_eq!(catalog.projects[0].id, "legacy");
    assert_eq!(catalog.projects[0].source, ProjectSource::Legacy);
    assert_eq!(catalog.projects[0].revision, old.revision());
    assert_eq!(catalog.projects[1].id, "native");
    assert_eq!(catalog.projects[1].title, native.title());
    assert_eq!(catalog.projects[1].task_count, 1);
    assert_eq!(catalog.projects[1].source, ProjectSource::Database);
    let conn = rusqlite::Connection::open(dir.path().join("agent-rescue.sqlite3")).unwrap();
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    drop(conn);
    assert_eq!(db.load("legacy").unwrap(), old);
    let original = std::fs::read(dir.path().join("legacy.json")).unwrap();
    assert_eq!(
        db.list_projects().unwrap().projects[0].source,
        ProjectSource::Database
    );
    assert_eq!(
        std::fs::read(dir.path().join("legacy.json")).unwrap(),
        original
    );
}

#[test]
fn catalog_detects_corruption_and_never_falls_back_to_stale_legacy() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let legacy = Store::new(dir.path());
    let old = legacy
        .save(&Project::new("broken", "Legacy title").unwrap(), None)
        .unwrap();
    assert_eq!(db.load("broken").unwrap(), old);
    db.save(&Project::new("good", "Good").unwrap(), None)
        .unwrap();
    let conn = rusqlite::Connection::open(dir.path().join("agent-rescue.sqlite3")).unwrap();
    conn.execute("UPDATE projects SET payload=X'00' WHERE id='broken'", [])
        .unwrap();
    drop(conn);
    std::fs::write(dir.path().join("bad.json"), b"broken").unwrap();
    std::fs::write(dir.path().join("not a project.json"), b"ignored").unwrap();
    let catalog = db.list_projects().unwrap();
    assert_eq!(
        catalog
            .projects
            .iter()
            .map(|p| p.id.as_str())
            .collect::<Vec<_>>(),
        vec!["good"]
    );
    assert_eq!(catalog.unreadable, vec!["bad", "broken"]);
    assert!(db.load("broken").is_err());
    assert_eq!(legacy.load("broken").unwrap(), old);
}

#[cfg(unix)]
#[test]
fn catalog_does_not_follow_legacy_symlinks_or_nonregular_files() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let remote = Store::new(outside.path());
    remote
        .save(&Project::new("secret", "Private title").unwrap(), None)
        .unwrap();
    symlink(
        outside.path().join("secret.json"),
        dir.path().join("secret.json"),
    )
    .unwrap();
    std::fs::create_dir(dir.path().join("dir.json")).unwrap();
    let db = DatabaseStore::new(dir.path());
    let catalog = db.list_projects().unwrap();
    assert!(catalog.projects.is_empty());
    assert_eq!(catalog.unreadable, vec!["dir", "secret"]);
}

#[test]
fn catalog_rejects_excessive_discovery_without_truncating() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..257 {
        std::fs::write(dir.path().join(format!("project{i}.json")), b"invalid").unwrap();
    }
    assert!(DatabaseStore::new(dir.path()).list_projects().is_err());
}

#[test]
fn catalog_capacity_counts_unique_ids_and_blocks_only_new_projects() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = Store::new(dir.path());
    let db = DatabaseStore::new(dir.path());
    let old = legacy
        .save(&Project::new("old", "Old").unwrap(), None)
        .unwrap();
    let old2 = legacy
        .save(&Project::new("old2", "Old 2").unwrap(), None)
        .unwrap();
    db.load("old").unwrap();
    for i in 0..253 {
        std::fs::write(dir.path().join(format!("bad{i}.json")), b"invalid").unwrap();
    }
    let current = db
        .save(&Project::new("current", "Current").unwrap(), None)
        .unwrap();
    let catalog = db.list_projects().unwrap();
    assert_eq!(catalog.projects.len() + catalog.unreadable.len(), 256);
    assert!(matches!(
        db.save(&Project::new("new", "New").unwrap(), None),
        Err(RescueError::Invalid("project catalog limit"))
    ));
    assert!(
        matches!(db.load("new"), Err(RescueError::Io(e)) if e.kind()==std::io::ErrorKind::NotFound)
    );
    let mut edit = current;
    edit.add_task("task", "Task").unwrap();
    assert!(db.save(&edit, Some(edit.revision())).is_ok());
    assert_eq!(db.load("old2").unwrap(), old2);
    assert_eq!(db.load("old").unwrap(), old);
    assert_eq!(legacy.load("old2").unwrap(), old2);
    assert_eq!(db.list_projects().unwrap().projects.len(), 3);
    // If an old installation already had too many projects, don't prevent
    // existing data from being read/migrated/updated via its known ID.
    let _extra = legacy
        .save(&Project::new("extra", "Extra").unwrap(), None)
        .unwrap();
    assert!(db.list_projects().is_err());
    let mut extra = db.load("extra").unwrap();
    assert_eq!(extra.revision(), 1);
    extra.add_task("task", "Task").unwrap();
    assert!(db.save(&extra, Some(extra.revision())).is_ok());
}

#[test]
fn creation_rejects_directory_bound_without_stranding_existing_ids() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let p = db
        .save(&Project::new("existing", "Existing").unwrap(), None)
        .unwrap();
    for i in 0..4097 {
        std::fs::write(dir.path().join(format!("irrelevant-{i}")), b"").unwrap();
    }
    assert!(matches!(
        db.list_projects(),
        Err(RescueError::Invalid("project directory entry limit"))
    ));
    assert!(matches!(
        db.save(&Project::new("new", "New").unwrap(), None),
        Err(RescueError::Invalid("project directory entry limit"))
    ));
    assert_eq!(db.load("existing").unwrap(), p);
    assert!(db.save(&p, Some(p.revision())).is_ok());
}

#[test]
fn concurrent_new_projects_cannot_exceed_catalog_capacity() {
    use std::sync::{Arc, Barrier};
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    // Legacy unreadable candidates still consume slots so the catalog can
    // never disappear after creating a new valid project.
    for i in 0..255 {
        std::fs::write(dir.path().join(format!("bad{i}.json")), b"invalid").unwrap();
    }
    let gate = Arc::new(Barrier::new(2));
    let results = std::thread::scope(|scope| {
        let spawn = |id: &'static str| {
            let gate = gate.clone();
            let path = dir.path().to_owned();
            scope.spawn(move || {
                gate.wait();
                DatabaseStore::new(path).save(&Project::new(id, id).unwrap(), None)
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
            .filter(|r| matches!(r, Err(RescueError::Invalid("project catalog limit"))))
            .count(),
        1
    );
    let catalog = db.list_projects().unwrap();
    assert_eq!(catalog.projects.len(), 1);
    assert_eq!(catalog.unreadable.len(), 255);
}

#[cfg(unix)]
#[test]
fn android_style_symlinked_ancestor_allows_private_database_creation_and_reopen() {
    use std::{fs, os::unix::fs::symlink};
    let dir = tempfile::tempdir().unwrap();
    let physical = dir.path().join("data");
    fs::create_dir_all(physical.join("app/files")).unwrap();
    let user = dir.path().join("user");
    fs::create_dir(&user).unwrap();
    symlink(&physical, user.join("0")).unwrap();
    let logical = user.join("0/app/files/state");
    let store = DatabaseStore::new(&logical);
    assert!(store.list_projects().unwrap().projects.is_empty());
    let p = store
        .save(&Project::new("demo", "Android storage").unwrap(), None)
        .unwrap();
    assert_eq!(DatabaseStore::new(&logical).load("demo").unwrap(), p);
    assert_eq!(
        DatabaseStore::new(physical.join("app/files/state"))
            .load("demo")
            .unwrap(),
        p
    );
    assert!(
        physical
            .join("app/files/state/agent-rescue.sqlite3")
            .is_file()
    );
    // Canonicalization must not make a database-leaf symlink acceptable.
    let escaped = dir.path().join("unrelated");
    fs::write(&escaped, b"unchanged").unwrap();
    symlink(&escaped, logical.join("agent-rescue.sqlite3-journal")).unwrap();
    assert!(store.list_projects().is_err());
    assert_eq!(fs::read(escaped).unwrap(), b"unchanged");
}

#[cfg(unix)]
#[test]
fn database_state_directory_itself_must_not_be_symlinked() {
    use std::{fs, os::unix::fs::symlink};
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let logical = dir.path().join("state");
    symlink(other.path(), &logical).unwrap();
    assert!(DatabaseStore::new(logical).list_projects().is_err());
    assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
}

#[test]
fn recovery_checkpoint_is_immutable_and_does_not_change_owner_or_revision() {
    use rescue_core::{
        agents::{AgentKind, AgentRole},
        recovery::RecoveryContext,
        simulation,
    };
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let mut p = Project::new("demo", "Demo").unwrap();
    p.add_task("work", "Work").unwrap();
    p.register_agent("a", "Alpha", AgentRole::Developer, AgentKind::Simulated)
        .unwrap();
    simulation::start(&mut p, "work", "a").unwrap();
    simulation::interrupt(&mut p, "work", "a").unwrap();
    let p = db.save(&p, None).unwrap();
    let ctx = RecoveryContext {
        summary: "Actual work details".into(),
        next_action: "Run the next local check".into(),
        remaining_work: vec![],
        attempted_solutions: vec![],
        evidence: vec![],
        artifacts: vec![],
    };
    let checkpoint = db
        .save_recovery_checkpoint("demo", "work", p.revision(), ctx.clone())
        .unwrap();
    assert_eq!(db.load("demo").unwrap(), p);
    assert_eq!(
        db.save_recovery_checkpoint("demo", "work", p.revision(), ctx.clone())
            .unwrap(),
        checkpoint
    );
    let mut changed = ctx.clone();
    changed.summary = "Different context".into();
    assert!(
        db.save_recovery_checkpoint("demo", "work", p.revision(), changed)
            .is_err()
    );
    let reopened = DatabaseStore::new(dir.path());
    assert_eq!(
        reopened.latest_recovery_checkpoint("demo", "work").unwrap(),
        Some(checkpoint.clone())
    );
    let mut newer = p.clone();
    simulation::start(&mut newer, "work", "a").unwrap();
    let newer = db.save(&newer, Some(p.revision())).unwrap();
    assert!(
        db.save_recovery_checkpoint("demo", "work", p.revision(), ctx)
            .is_err()
    );
    assert!(checkpoint.validate_against(&newer).is_err());
    assert_eq!(
        reopened.latest_recovery_checkpoint("demo", "work").unwrap(),
        Some(checkpoint)
    );
}

#[test]
fn schema_two_migrates_checkpoint_table_without_losing_existing_data() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let first = db
        .save(&Project::new("demo", "Demo").unwrap(), None)
        .unwrap();
    let c = rusqlite::Connection::open(dir.path().join("agent-rescue.sqlite3")).unwrap();
    c.execute_batch("DROP TABLE recovery_checkpoints; PRAGMA user_version=2;")
        .unwrap();
    drop(c);
    assert_eq!(db.load("demo").unwrap(), first);
    let c = rusqlite::Connection::open(dir.path().join("agent-rescue.sqlite3")).unwrap();
    assert_eq!(
        c.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        3
    );
    assert_eq!(
        c.query_row("SELECT COUNT(*) FROM recovery_checkpoints", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn checkpoint_history_and_local_recovery_remain_revision_scoped() {
    use rescue_core::{
        agents::{AgentKind, AgentRole},
        recovery::RecoveryContext,
        simulation,
    };
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let mut p = Project::new("demo", "Demo").unwrap();
    p.add_task("work", "Work").unwrap();
    p.add_task("other", "Other").unwrap();
    for id in ["a", "b"] {
        p.register_agent(id, id, AgentRole::Developer, AgentKind::Simulated)
            .unwrap();
    }
    simulation::start(&mut p, "work", "a").unwrap();
    simulation::start(&mut p, "other", "b").unwrap();
    let p = db.save(&p, None).unwrap();
    let p = db.recover_local_task("demo", "work", p.revision()).unwrap();
    assert_eq!(p.tasks()[0].state(), rescue_core::TaskState::Interrupted);
    assert_eq!(p.tasks()[1].state(), rescue_core::TaskState::Running);
    assert!(db.recover_local_task("demo", "work", p.revision()).is_err());
    let ctx = RecoveryContext {
        summary: "First".into(),
        next_action: "Next".into(),
        remaining_work: vec![],
        attempted_solutions: vec![],
        evidence: vec![],
        artifacts: vec![],
    };
    let old = db
        .save_recovery_checkpoint("demo", "work", p.revision(), ctx.clone())
        .unwrap();
    let mut newer = p.clone();
    newer.rename_task("other", "Edit").unwrap_err(); // running task cannot rename
    simulation::start(&mut newer, "work", "a").unwrap();
    simulation::interrupt(&mut newer, "work", "a").unwrap();
    let newer = db.save(&newer, Some(p.revision())).unwrap();
    let latest = db
        .save_recovery_checkpoint("demo", "work", newer.revision(), ctx)
        .unwrap();
    assert_eq!(
        db.recovery_checkpoint_revisions("demo", "work").unwrap(),
        vec![latest.project_revision(), old.project_revision()]
    );
    assert_eq!(
        db.recovery_checkpoint("demo", "work", old.project_revision())
            .unwrap(),
        old
    );
    assert!(
        db.recover_local_task("demo", "other", p.revision())
            .is_err()
    );
}
