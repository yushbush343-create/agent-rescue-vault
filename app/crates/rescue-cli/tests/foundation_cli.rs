use std::process::Command;
fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn catalogue_and_dashboard_report_saved_local_state() {
    let root = tempfile::tempdir().unwrap();
    let r = root.path().to_str().unwrap();
    assert!(run(&[r, "new", "one", "First workspace"]).status.success());
    assert!(run(&[r, "new", "two", "Second workspace"]).status.success());
    assert!(
        run(&[r, "add", "one", "task", "Implement"])
            .status
            .success()
    );
    let result = run(&[r, "projects"]);
    assert!(result.status.success(), "{:?}", result);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains("one") && text.contains("two"));
    assert!(text.contains("First workspace"));
    let result = run(&[r, "dashboard", "one"]);
    assert!(result.status.success(), "{:?}", result);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(
        text.contains("1 pending")
            && text.contains("0 completed")
            && text.contains("not live provider telemetry")
    );
    assert!(text.contains("Reported progress: unavailable"));
    assert!(
        run(&[r, "transition", "one", "task", "running"])
            .status
            .success()
    );
    assert!(run(&[r, "progress", "one", "task", "60"]).status.success());
    let result = run(&[r, "dashboard", "one"]);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(result.status.success());
    assert!(text.contains("Reported progress: 60% from 1"));
}

#[test]
fn raw_cli_transition_cannot_bypass_assigned_agent_workflow() {
    use rescue_core::{
        Project,
        agents::{AgentKind, AgentRole},
        database::DatabaseStore,
        simulation,
    };
    let root = tempfile::tempdir().unwrap();
    let r = root.path().to_str().unwrap();
    let store = DatabaseStore::new(root.path());
    let mut p = Project::new("demo", "Demo").unwrap();
    p.add_task("work", "Work").unwrap();
    p.register_agent("agent", "Agent", AgentRole::Developer, AgentKind::Simulated)
        .unwrap();
    simulation::start(&mut p, "work", "agent").unwrap();
    let saved = store.save(&p, None).unwrap();
    assert!(
        !run(&[r, "transition", "demo", "work", "completed"])
            .status
            .success()
    );
    assert_eq!(store.load("demo").unwrap(), saved);
}
