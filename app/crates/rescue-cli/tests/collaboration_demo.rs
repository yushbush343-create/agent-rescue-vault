use rescue_core::{
    Project, TaskState,
    agents::{AgentKind, AgentRole, EvidenceSource},
    collaboration::{ChatSpeaker, MessageKind},
    database::DatabaseStore,
};
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn explicit_demo_persists_five_simulated_roles_and_real_local_handoff() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_str().unwrap();
    let result = run(&[
        path,
        "rehearse-collaboration",
        "demo",
        "--confirm-local-demo",
    ]);
    assert!(result.status.success(), "{:?}", result);
    let output = String::from_utf8(result.stdout).unwrap();
    assert!(output.contains(
        "Scripted local simulation (no AI output, provider requests or external execution)"
    ));
    assert!(output.contains("5 simulated agents"));
    assert!(output.contains("5 completed simulated tasks"));
    assert!(output.contains("Handoff: team-developer -> team-reviewer"));
    assert!(output.contains("10 isolated chat entries"));
    assert!(output.contains("6 shared task messages"));
    assert!(!output.contains("Scripted development response"));
    assert!(!output.contains("Follow five ordered exercise stages."));

    let store = DatabaseStore::new(root.path());
    let project = store.load("demo").unwrap();
    for (id, role) in [
        ("team-leader", AgentRole::Orchestrator),
        ("team-researcher", AgentRole::Researcher),
        ("team-developer", AgentRole::Developer),
        ("team-tester", AgentRole::Tester),
        ("team-reviewer", AgentRole::Reviewer),
    ] {
        let agent = project.agents().agent(id).expect("registered team agent");
        assert_eq!(agent.kind(), &AgentKind::Simulated);
        assert_eq!(agent.role(), role);
        assert_eq!(agent.evidence(), EvidenceSource::LocalSimulation);
        let history: Vec<_> = project.collaboration().agent_chat(id).collect();
        assert_eq!(history.len(), 2);
        assert!(history.iter().all(|entry| entry.agent_id() == id));
        assert_eq!(history[0].speaker(), ChatSpeaker::Operator);
        assert_eq!(history[1].speaker(), ChatSpeaker::SimulatedAgent);
        assert!(history[0].sequence() < history[1].sequence());
    }
    let messages: Vec<_> = project
        .collaboration()
        .task_messages("implementation")
        .collect();
    assert_eq!(
        messages
            .iter()
            .map(|entry| (entry.agent_id(), entry.kind()))
            .collect::<Vec<_>>(),
        vec![
            ("team-leader", MessageKind::Update),
            ("team-researcher", MessageKind::Finding),
            ("team-developer", MessageKind::Update),
            ("team-developer", MessageKind::Handoff),
            ("team-tester", MessageKind::Finding),
            ("team-reviewer", MessageKind::Review),
        ]
    );
    assert!(
        messages
            .windows(2)
            .all(|pair| pair[0].sequence() < pair[1].sequence())
    );
    assert_eq!(project.collaboration().task_messages("planning").count(), 0);
    assert_eq!(project.tasks().len(), 5);
    assert!(
        project
            .tasks()
            .iter()
            .all(|task| task.state() == TaskState::Completed)
    );
    assert!(project.agents().assignments().is_empty());
    let receipt = store
        .latest_handoff_receipt("demo", "implementation")
        .unwrap()
        .expect("persisted receipt");
    assert_eq!(receipt.to_agent, "team-reviewer");
    assert!(
        store
            .latest_recovery_checkpoint("demo", "implementation")
            .unwrap()
            .is_some()
    );
    assert_eq!(store.integrity_check().unwrap(), "ok");

    let retry = run(&[
        path,
        "rehearse-collaboration",
        "demo",
        "--confirm-local-demo",
    ]);
    assert!(!retry.status.success());
    assert_eq!(store.load("demo").unwrap(), project);
    assert_eq!(
        store
            .latest_handoff_receipt("demo", "implementation")
            .unwrap(),
        Some(receipt)
    );
}

#[test]
fn refuses_missing_confirmation_without_creating_storage() {
    let root = tempfile::tempdir().unwrap();
    let unused = root.path().join("unused");
    let path = unused.to_str().unwrap();
    assert!(
        !run(&[path, "rehearse-collaboration", "demo"])
            .status
            .success()
    );
    assert!(!unused.exists());
}

#[test]
fn refuses_to_overwrite_existing_user_project() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_str().unwrap();
    let store = DatabaseStore::new(root.path());
    let mut existing = Project::new("keep-me", "User project").unwrap();
    existing
        .add_task("important", "Preserve this task")
        .unwrap();
    let existing = store.save(&existing, None).unwrap();
    assert!(
        !run(&[
            path,
            "rehearse-collaboration",
            "keep-me",
            "--confirm-local-demo"
        ])
        .status
        .success()
    );
    assert_eq!(store.load("keep-me").unwrap(), existing);
    assert_eq!(store.list_projects().unwrap().projects.len(), 1);
}

#[test]
fn refuses_to_shadow_existing_legacy_project() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_str().unwrap();
    let legacy = rescue_core::Store::new(root.path());
    let existing = legacy
        .save(
            &Project::new("keep-me", "Legacy user project").unwrap(),
            None,
        )
        .unwrap();
    assert!(
        !run(&[
            path,
            "rehearse-collaboration",
            "keep-me",
            "--confirm-local-demo"
        ])
        .status
        .success()
    );
    assert_eq!(legacy.load("keep-me").unwrap(), existing);
    assert_eq!(
        DatabaseStore::new(root.path()).load("keep-me").unwrap(),
        existing
    );
}
