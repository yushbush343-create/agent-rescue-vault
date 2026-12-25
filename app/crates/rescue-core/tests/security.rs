use rescue_core::{Project, RescueError, Store, TaskState};
use std::fs;

#[test]
fn unsigned_mutation_cannot_bypass_checkpoint_integrity() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(dir.path());
    let mut p = Project::new("safe", "Safe project").unwrap();
    p.add_task("draft", "Draft").unwrap();
    let saved = s.save(&p, None).unwrap();
    let path = dir.path().join("safe.json");
    let raw = fs::read_to_string(&path).unwrap();
    let forged = raw.replace("\"state\":\"pending\"", "\"state\":\"completed\"");
    assert_ne!(raw, forged);
    fs::write(&path, &forged).unwrap();
    assert!(matches!(s.load("safe"), Err(RescueError::Integrity)));
    assert!(s.save(&saved, Some(saved.revision())).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), forged);
}

#[test]
fn rejects_duplicate_json_fields_even_with_original_checksum() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(dir.path());
    let saved = s
        .save(&Project::new("safe", "Safe project").unwrap(), None)
        .unwrap();
    let path = dir.path().join("safe.json");
    let raw = fs::read_to_string(&path).unwrap();
    let duplicate = raw.replace(
        &format!("\"revision\":{}", saved.revision()),
        &format!("\"revision\":999,\"revision\":{}", saved.revision()),
    );
    assert_ne!(raw, duplicate);
    fs::write(&path, &duplicate).unwrap();
    assert!(s.load("safe").is_err());
    assert!(s.save(&saved, Some(saved.revision())).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), duplicate);
}

#[test]
fn refuses_cross_project_checkpoint_even_with_valid_checksum() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(dir.path());
    let p = s
        .save(&Project::new("first", "First project").unwrap(), None)
        .unwrap();
    fs::copy(
        dir.path().join("first.json"),
        dir.path().join("second.json"),
    )
    .unwrap();
    assert!(s.load("second").is_err());
    assert!(
        s.save(&Project::new("second", "Second").unwrap(), None)
            .is_err()
    );
    assert_eq!(s.load("first").unwrap(), p);
}

#[test]
fn oversized_checkpoint_is_rejected_and_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(dir.path());
    let path = dir.path().join("safe.json");
    let big = vec![b'x'; 4 * 1024 * 1024 + 1];
    fs::write(&path, &big).unwrap();
    assert!(matches!(s.load("safe"), Err(RescueError::Invalid(_))));
    assert!(
        s.save(&Project::new("safe", "Safe project").unwrap(), None)
            .is_err()
    );
    assert_eq!(fs::read(path).unwrap(), big);
}

#[cfg(unix)]
#[test]
fn refuses_project_symlink_to_checkpoint_outside_store() {
    use std::os::unix::fs::symlink;
    let local = tempfile::tempdir().unwrap();
    let remote = tempfile::tempdir().unwrap();
    let remote_store = Store::new(remote.path());
    let outside = remote_store
        .save(&Project::new("safe", "Outside project").unwrap(), None)
        .unwrap();
    let outside_path = remote.path().join("safe.json");
    let local_path = local.path().join("safe.json");
    symlink(&outside_path, &local_path).unwrap();
    let local_store = Store::new(local.path());
    assert!(local_store.load("safe").is_err());
    assert!(
        local_store
            .save(&outside, Some(outside.revision()))
            .is_err()
    );
    assert_eq!(remote_store.load("safe").unwrap(), outside);
    assert!(
        fs::symlink_metadata(local_path)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn recovery_changes_only_running_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(dir.path());
    let mut p = Project::new("safe", "Safe project").unwrap();
    for id in ["running", "completed", "pending", "failed", "cancelled"] {
        p.add_task(id, id).unwrap();
    }
    p.transition("running", TaskState::Running).unwrap();
    p.transition("completed", TaskState::Running).unwrap();
    p.transition("completed", TaskState::Completed).unwrap();
    p.transition("failed", TaskState::Running).unwrap();
    p.transition("failed", TaskState::Failed).unwrap();
    p.transition("cancelled", TaskState::Cancelled).unwrap();
    let before = s.save(&p, None).unwrap();
    let recovered = s.recover("safe").unwrap();
    assert_eq!(recovered.revision(), before.revision() + 1);
    let expected = [
        TaskState::Interrupted,
        TaskState::Completed,
        TaskState::Pending,
        TaskState::Failed,
        TaskState::Cancelled,
    ];
    assert_eq!(
        recovered
            .tasks()
            .iter()
            .map(|t| t.state())
            .collect::<Vec<_>>(),
        expected
    );
    assert!(s.save(&before, Some(before.revision())).is_err());
}

// A child process lets the test fail on a bounded timeout rather than hanging
// the whole suite if a malicious FIFO were accidentally opened in blocking mode.
#[cfg(unix)]
#[test]
fn fifo_checkpoint_does_not_block_store() {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("safe.json");
    assert!(
        Command::new("mkfifo")
            .arg(&path)
            .status()
            .expect("mkfifo")
            .success()
    );
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "fifo_probe", "--nocapture"])
        .env("AR_FIFO_PROBE_DIR", dir.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "FIFO was not rejected");
            break;
        }
        if start.elapsed() > Duration::from_secs(3) {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("checkpoint load blocked on a FIFO");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
#[test]
fn fifo_probe() {
    if let Some(path) = std::env::var_os("AR_FIFO_PROBE_DIR") {
        assert!(Store::new(path).load("safe").is_err());
    }
}

#[cfg(unix)]
#[test]
fn refuses_symlink_lock_file() {
    use std::os::unix::fs::symlink;
    let local = tempfile::tempdir().unwrap();
    let remote = tempfile::tempdir().unwrap();
    let outside = remote.path().join("unrelated.txt");
    fs::write(&outside, b"unrelated data").unwrap();
    symlink(&outside, local.path().join(".state.lock")).unwrap();
    let s = Store::new(local.path());
    let p = Project::new("safe", "Safe project").unwrap();
    assert!(s.save(&p, None).is_err());
    assert_eq!(fs::read(outside).unwrap(), b"unrelated data");
    assert!(!local.path().join("safe.json").exists());
}

#[test]
fn reads_initial_schema_without_optional_workflow_or_registry() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(dir.path());
    // Exact original v1 field order is part of the checksum representation.
    let original = r#"{"schema":1,"id":"legacy","title":"Legacy","revision":1,"tasks":[{"id":"draft","title":"Draft","state":"running"}]}"#;
    let checksum = blake3::hash(original.as_bytes()).to_hex();
    let envelope = format!(r#"{{"checksum":"{checksum}","project":{original}}}"#);
    fs::write(dir.path().join("legacy.json"), envelope).unwrap();
    let p = s.load("legacy").unwrap();
    assert_eq!(p.revision(), 1);
    assert_eq!(p.tasks()[0].state(), TaskState::Running);
    let q = s.recover("legacy").unwrap();
    assert_eq!(q.revision(), 2);
    assert_eq!(q.tasks()[0].state(), TaskState::Interrupted);
    assert_eq!(s.load("legacy").unwrap(), q);
}

#[test]
fn handoff_persists_owner_and_stale_worker_cannot_overwrite() {
    use rescue_core::agents::{AgentKind, AgentRole, AgentStatus};
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(dir.path());
    let mut p = Project::new("safe", "Safe project").unwrap();
    for id in ["alpha", "beta"] {
        p.register_agent(id, id, AgentRole::Developer, AgentKind::Simulated)
            .unwrap();
    }
    p.add_task("draft", "Draft").unwrap();
    p.assign("draft", "alpha").unwrap();
    p.transition("draft", TaskState::Running).unwrap();
    p.record_simulated_status("alpha", AgentStatus::Working)
        .unwrap();
    let old = s.save(&p, None).unwrap();
    let mut recovering = s.recover("safe").unwrap();
    assert_eq!(recovering.agents().assignee("draft"), Some("alpha"));
    assert_eq!(recovering.tasks()[0].state(), TaskState::Interrupted);
    recovering
        .handoff_stopped("draft", "alpha", "beta")
        .unwrap();
    recovering.transition("draft", TaskState::Running).unwrap();
    recovering
        .record_simulated_status("beta", AgentStatus::Working)
        .unwrap();
    let after = s.save(&recovering, Some(recovering.revision())).unwrap();
    assert!(matches!(
        s.save(&old, Some(old.revision())),
        Err(RescueError::Conflict { .. })
    ));
    let mut next = s.load("safe").unwrap();
    assert_eq!(next, after);
    assert_eq!(next.agents().assignee("draft"), Some("beta"));
    next.transition("draft", TaskState::Completed).unwrap();
    next.record_simulated_status("beta", AgentStatus::Completed)
        .unwrap();
    next.release_stopped("draft", "beta").unwrap();
    let finished = s.save(&next, Some(next.revision())).unwrap();
    assert_eq!(s.load("safe").unwrap(), finished);
    assert_eq!(finished.agents().assignee("draft"), None);
}

#[test]
fn project_does_not_allow_simulation_to_spoof_provider_health() {
    use rescue_core::agents::{AgentKind, AgentRole, AgentStatus};
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(dir.path());
    let mut p = Project::new("safe", "Safe project").unwrap();
    p.register_agent(
        "external",
        "External",
        AgentRole::Developer,
        AgentKind::Provider {
            name: "Example provider".into(),
        },
    )
    .unwrap();
    p.add_task("draft", "Draft").unwrap();
    let unchanged = p.clone();
    assert!(
        p.record_simulated_status("external", AgentStatus::Idle)
            .is_err()
    );
    assert!(p.assign("draft", "external").is_err());
    assert_eq!(p, unchanged);
    let saved = s.save(&p, None).unwrap();
    assert_eq!(s.load("safe").unwrap(), saved);
}
