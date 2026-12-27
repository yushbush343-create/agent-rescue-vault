use rescue_core::{
    Project, RescueError, TaskState,
    agents::{AgentKind, AgentRole},
    collaboration::{ChatSpeaker, MAX_AGENT_CHAT_ENTRIES, MAX_MESSAGE_BYTES, MessageKind},
    database::DatabaseStore,
    recovery::RecoveryContext,
    simulation,
};

fn team() -> Project {
    let mut p = Project::new("demo", "Team demo").unwrap();
    p.create_simulated_team().unwrap();
    p.add_task("work", "Implement a prototype").unwrap();
    p.add_task("other", "Test separately").unwrap();
    p
}

#[test]
fn team_registration_is_atomic_and_never_implies_provider_connectivity() {
    let mut p = team();
    let agents = p.agents().agents();
    assert_eq!(agents.len(), 5);
    let roles = [
        ("team-leader", AgentRole::Orchestrator),
        ("team-researcher", AgentRole::Researcher),
        ("team-developer", AgentRole::Developer),
        ("team-tester", AgentRole::Tester),
        ("team-reviewer", AgentRole::Reviewer),
    ];
    for (id, role) in roles {
        let agent = p.agents().agent(id).unwrap();
        assert_eq!(agent.kind(), &AgentKind::Simulated);
        assert_eq!(agent.role(), role);
    }
    assert!(p.agents().assignments().is_empty());
    let before = p.clone();
    assert!(p.create_simulated_team().is_err());
    assert_eq!(p, before);
    let mut collision = Project::new("collision", "Collision").unwrap();
    collision
        .register_agent(
            "team-reviewer",
            "Existing",
            AgentRole::Tester,
            AgentKind::Simulated,
        )
        .unwrap();
    let before = collision.clone();
    assert!(collision.create_simulated_team().is_err());
    assert_eq!(collision, before);
}

#[test]
fn independent_conversations_and_task_messages_stay_scoped() {
    let mut p = team();
    p.append_agent_chat("team-leader", ChatSpeaker::Operator, "Plan 一")
        .unwrap();
    p.append_agent_chat(
        "team-developer",
        ChatSpeaker::SimulatedAgent,
        "Prototype note",
    )
    .unwrap();
    p.append_agent_chat(
        "team-leader",
        ChatSpeaker::SimulatedAgent,
        "Local plan response",
    )
    .unwrap();
    p.post_task_message(
        "work",
        "team-tester",
        MessageKind::Question,
        "How can I verify?",
    )
    .unwrap();
    p.post_task_message(
        "work",
        "team-developer",
        MessageKind::Update,
        "Ready for review",
    )
    .unwrap();
    p.post_task_message(
        "other",
        "team-reviewer",
        MessageKind::Review,
        "Other feedback",
    )
    .unwrap();
    let leader: Vec<_> = p.collaboration().agent_chat("team-leader").collect();
    assert_eq!(leader.len(), 2);
    assert_eq!(leader[0].body(), "Plan 一");
    assert_eq!(leader[0].speaker(), ChatSpeaker::Operator);
    assert_eq!(leader[1].sequence(), 2);
    assert_eq!(leader[1].agent_id(), "team-leader");
    assert_eq!(p.collaboration().agent_chat("team-developer").count(), 1);
    assert_eq!(p.collaboration().agent_chat("team-tester").count(), 0);
    let work: Vec<_> = p.collaboration().task_messages("work").collect();
    assert_eq!(work.len(), 2);
    assert_eq!(work[0].sequence(), 3);
    assert_eq!(work[0].agent_id(), "team-tester");
    assert_eq!(work[0].task_id(), "work");
    assert_eq!(work[0].kind(), MessageKind::Question);
    assert_eq!(work[1].body(), "Ready for review");
    assert_eq!(p.collaboration().task_messages("other").count(), 1);
    assert!(p.agents().assignments().is_empty());
    assert_eq!(p.tasks()[0].state(), TaskState::Pending);
}

#[test]
fn provider_unknown_scope_and_malformed_text_are_rejected_atomically() {
    let mut p = team();
    p.register_agent(
        "remote",
        "Provider",
        AgentRole::Tester,
        AgentKind::Provider {
            name: "Example".into(),
        },
    )
    .unwrap();
    let before = p.clone();
    for body in ["", " \n\t", "nul\0", "\r"] {
        assert!(
            p.append_agent_chat("team-leader", ChatSpeaker::Operator, body)
                .is_err()
        );
        assert!(
            p.post_task_message("work", "team-leader", MessageKind::Finding, body)
                .is_err()
        );
    }
    assert!(
        p.append_agent_chat("remote", ChatSpeaker::Operator, "text")
            .is_err()
    );
    assert!(
        p.post_task_message("work", "remote", MessageKind::Update, "text")
            .is_err()
    );
    assert!(
        p.append_agent_chat("ghost", ChatSpeaker::Operator, "text")
            .is_err()
    );
    assert!(
        p.post_task_message("ghost", "team-developer", MessageKind::Update, "text")
            .is_err()
    );
    assert!(
        p.post_task_message("work", "ghost", MessageKind::Update, "text")
            .is_err()
    );
    assert!(
        p.append_agent_chat(
            "team-leader",
            ChatSpeaker::Operator,
            &"x".repeat(MAX_MESSAGE_BYTES + 1)
        )
        .is_err()
    );
    assert_eq!(p, before);
}

#[test]
fn per_agent_limit_preserves_all_preexisting_entries() {
    let mut p = team();
    for n in 0..MAX_AGENT_CHAT_ENTRIES {
        p.append_agent_chat("team-leader", ChatSpeaker::Operator, &n.to_string())
            .unwrap();
    }
    let before = p.clone();
    assert!(
        p.append_agent_chat("team-leader", ChatSpeaker::Operator, "too many")
            .is_err()
    );
    assert_eq!(p, before);
    assert_eq!(
        p.collaboration()
            .agent_chat("team-leader")
            .next()
            .unwrap()
            .body(),
        "0"
    );
    p.append_agent_chat("team-researcher", ChatSpeaker::Operator, "independent")
        .unwrap();
    assert_eq!(
        p.collaboration().agent_chat("team-leader").count(),
        MAX_AGENT_CHAT_ENTRIES
    );
}

#[test]
fn sql_reopen_and_handoff_preserve_messages_and_private_agent_histories() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let mut p = team();
    p.append_agent_chat(
        "team-developer",
        ChatSpeaker::Operator,
        "Developer-only history",
    )
    .unwrap();
    p.post_task_message(
        "work",
        "team-developer",
        MessageKind::Finding,
        "Shared finding",
    )
    .unwrap();
    simulation::start(&mut p, "work", "team-developer").unwrap();
    simulation::interrupt(&mut p, "work", "team-developer").unwrap();
    let saved = db.save(&p, None).unwrap();
    let context = RecoveryContext {
        summary: "Stopped during local simulation".into(),
        next_action: "Review shared task messages".into(),
        remaining_work: vec![],
        attempted_solutions: vec![],
        evidence: vec![],
        artifacts: vec![],
    };
    let (next, receipt) = db
        .handoff_simulated(
            "demo",
            "work",
            "team-developer",
            "team-reviewer",
            saved.revision(),
            context,
        )
        .unwrap();
    assert_eq!(next.tasks()[0].state(), TaskState::Interrupted);
    assert_eq!(next.agents().assignee("work"), Some("team-reviewer"));
    assert_eq!(receipt.to_agent, "team-reviewer");
    let reopened = DatabaseStore::new(dir.path()).load("demo").unwrap();
    assert_eq!(reopened, next);
    assert_eq!(
        reopened
            .collaboration()
            .agent_chat("team-developer")
            .count(),
        1
    );
    assert_eq!(
        reopened.collaboration().agent_chat("team-reviewer").count(),
        0
    );
    assert_eq!(
        reopened
            .collaboration()
            .task_messages("work")
            .next()
            .unwrap()
            .body(),
        "Shared finding"
    );
    assert!(matches!(
        db.save(&saved, Some(saved.revision())),
        Err(RescueError::Conflict { .. })
    ));
}

#[test]
fn messages_reject_known_credential_shapes_and_bidi_without_echo() {
    let mut p = team();
    let before = p.clone();
    for body in [
        "sk-test-1234567890abcdef",
        "Authorization: Bearer dummy123456789",
        "API_KEY = example123",
        "-----BEGIN PRIVATE KEY-----",
        "-----BEGIN RSA PRIVATE KEY-----",
        "-----BEGIN EC PRIVATE KEY-----",
        "-----BEGIN OPENSSH PRIVATE KEY-----",
        "-----BEGIN ENCRYPTED PRIVATE KEY-----",
        "-----BEGIN DSA PRIVATE KEY-----",
        "-----BEGIN PGP PRIVATE KEY BLOCK-----",
        "AIzaExampleOnly123456789",
        "note\u{202e}hidden",
        "note\u{2067}hidden",
    ] {
        let error = p
            .append_agent_chat("team-leader", ChatSpeaker::Operator, body)
            .unwrap_err();
        assert!(!error.to_string().contains(body));
        let error = p
            .post_task_message("work", "team-reviewer", MessageKind::Finding, body)
            .unwrap_err();
        assert!(!error.to_string().contains(body));
    }
    assert_eq!(p, before);
    // Ordinary multilingual content, newlines, technical identifiers and
    // evidence links are valid local text; this is not a general secret scanner.
    p.append_agent_chat(
        "team-leader",
        ChatSpeaker::Operator,
        "Résumé\n\t日本語 https://example.invalid/guide",
    )
    .unwrap();
    p.post_task_message(
        "work",
        "team-reviewer",
        MessageKind::Review,
        "Private local body",
    )
    .unwrap();
    let debug = format!("{p:?}");
    assert!(!debug.contains("日本語"));
    assert!(!debug.contains("Private local body"));
}

#[test]
fn rejects_bare_common_token_shapes_and_whitespace_bearer() {
    let mut p = team();
    let before = p.clone();
    for body in [
        "AKIAEXAMPLE123456789",
        "ASIAEXAMPLE123456789",
        "eyJhbGciOiJub25lIn0.eyJzdWIiOiJkbW8ifQ.signatureExample",
        "Bearer\tdummy123456789",
        "Bearer   dummy123456789",
    ] {
        assert!(
            p.append_agent_chat("team-leader", ChatSpeaker::Operator, body)
                .is_err(),
            "credential-shaped synthetic fixture accepted"
        );
    }
    assert_eq!(p, before);
}
