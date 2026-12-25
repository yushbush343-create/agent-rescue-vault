use std::{fs, process::Command};
fn cmd(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn preview_and_reviewed_export_are_explicit_and_no_clobber() {
    let root = tempfile::tempdir().unwrap();
    let vault = tempfile::tempdir().unwrap();
    let r = root.path().to_str().unwrap();
    let v = vault.path().to_str().unwrap();
    assert!(cmd(&[r, "new", "demo", "Private title"]).status.success());
    assert!(
        cmd(&[r, "add", "demo", "task-1", "Private context"])
            .status
            .success()
    );
    let p = cmd(&[r, "preview-history", "demo"]);
    assert!(p.status.success(), "{:?}", p);
    let preview = String::from_utf8(p.stdout).unwrap();
    assert!(!preview.contains("Private title") && !preview.contains("Private context"));
    let digest = preview
        .lines()
        .next()
        .unwrap()
        .strip_prefix("Review digest: ")
        .unwrap();
    assert!(
        !cmd(&[r, "export-history", "demo", v, "Report.md", "bad"])
            .status
            .success()
    );
    assert!(!vault.path().join("Report.md").exists());
    assert!(
        cmd(&[r, "export-history", "demo", v, "Report.md", digest])
            .status
            .success()
    );
    assert!(
        fs::read_to_string(vault.path().join("Report.md"))
            .unwrap()
            .contains("task-1")
    );
    assert!(
        !cmd(&[r, "export-history", "demo", v, "Report.md", digest])
            .status
            .success()
    );
    assert!(
        cmd(&[r, "add", "demo", "task-2", "New private context"])
            .status
            .success()
    );
    assert!(
        !cmd(&[r, "export-history", "demo", v, "Stale.md", digest])
            .status
            .success()
    );
    assert!(!vault.path().join("Stale.md").exists());
}

#[test]
fn rename_command_keeps_id_and_rejects_invalid_pending_title() {
    let root = tempfile::tempdir().unwrap();
    let r = root.path().to_str().unwrap();
    assert!(cmd(&[r, "new", "demo", "Project"]).status.success());
    assert!(
        cmd(&[r, "add", "demo", "task-a", "Original"])
            .status
            .success()
    );
    assert!(!cmd(&[r, "rename", "demo", "task-a", ""]).status.success());
    assert!(
        cmd(&[r, "rename", "demo", "task-a", "New title"])
            .status
            .success()
    );
    let show = cmd(&[r, "show", "demo"]);
    assert!(show.status.success());
    assert!(
        String::from_utf8(show.stdout)
            .unwrap()
            .contains("task-a: New title [Pending]")
    );
    assert!(
        cmd(&[r, "transition", "demo", "task-a", "running"])
            .status
            .success()
    );
    assert!(
        !cmd(&[r, "rename", "demo", "task-a", "Invalid edit"])
            .status
            .success()
    );
}

#[test]
fn show_handoff_only_returns_the_selected_durable_local_record() {
    use rescue_core::{
        Project,
        agents::{AgentKind, AgentRole},
        database::DatabaseStore,
        recovery::RecoveryContext,
        simulation,
    };
    let root = tempfile::tempdir().unwrap();
    let r = root.path().to_str().unwrap();
    let db = DatabaseStore::new(root.path());
    let mut p = Project::new("demo", "Demo").unwrap();
    p.add_task("first", "Work").unwrap();
    for agent in ["a", "b"] {
        p.register_agent(agent, agent, AgentRole::Developer, AgentKind::Simulated)
            .unwrap();
    }
    simulation::start(&mut p, "first", "a").unwrap();
    simulation::interrupt(&mut p, "first", "a").unwrap();
    let p = db.save(&p, None).unwrap();
    assert!(!cmd(&[r, "show-handoff", "demo", "first"]).status.success());
    db.handoff_simulated(
        "demo",
        "first",
        "a",
        "b",
        p.revision(),
        RecoveryContext {
            summary: "Review private context".into(),
            next_action: "Resume explicitly".into(),
            remaining_work: vec![],
            attempted_solutions: vec![],
            evidence: vec![],
            artifacts: vec![],
        },
    )
    .unwrap();
    let result = cmd(&[r, "show-handoff", "demo", "first"]);
    assert!(result.status.success());
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(
        text.contains("recipient b")
            && text.contains("Review private context")
            && text.contains("not external execution")
    );
    assert!(
        !cmd(&[r, "show-handoff", "demo", "unknown"])
            .status
            .success()
    );
}
