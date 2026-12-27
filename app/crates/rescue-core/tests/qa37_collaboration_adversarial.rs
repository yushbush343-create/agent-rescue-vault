//! Independent QA37 regressions against the public, app-private collaboration API.
//! No model inference, provider credentials, remote requests or commands.
use rescue_core::{
    Project, RescueError, Store, TaskState,
    agents::{AgentKind, AgentRole, AgentStatus, EvidenceSource},
    collaboration::{
        ChatSpeaker, MAX_AGENT_CHAT_ENTRIES, MAX_COLLABORATION_BYTES, MAX_COLLABORATION_ENTRIES,
        MAX_MESSAGE_BYTES, MAX_TASK_MESSAGE_ENTRIES, MessageKind,
    },
    database::DatabaseStore,
    memory_export::{HistoryExportPreview, render_task_history},
    recovery::RecoveryContext,
    simulation,
};
use std::fs;

const LEADER: &str = "team-leader";
const RESEARCHER: &str = "team-researcher";
const DEVELOPER: &str = "team-developer";
const TESTER: &str = "team-tester";
const REVIEWER: &str = "team-reviewer";
const TEAM: [&str; 5] = [LEADER, RESEARCHER, DEVELOPER, TESTER, REVIEWER];

fn fixture(id: &str) -> Project {
    let mut p = Project::new(id, "Collaboration test project").unwrap();
    p.add_task("build", "Build").unwrap();
    p.add_task("review", "Review").unwrap();
    p.create_simulated_team().unwrap();
    p
}
fn chats<'a>(p: &'a Project, id: &'a str) -> Vec<&'a str> {
    p.collaboration().agent_chat(id).map(|e| e.body()).collect()
}
fn shared<'a>(p: &'a Project, id: &'a str) -> Vec<&'a str> {
    p.collaboration()
        .task_messages(id)
        .map(|e| e.body())
        .collect()
}

#[test]
fn team_creation_is_exact_simulated_and_all_or_nothing() {
    let mut p = fixture("one");
    assert_eq!(p.agents().agents().len(), 5);
    for (id, role) in TEAM.into_iter().zip([
        AgentRole::Orchestrator,
        AgentRole::Researcher,
        AgentRole::Developer,
        AgentRole::Tester,
        AgentRole::Reviewer,
    ]) {
        let agent = p.agents().agent(id).unwrap();
        assert_eq!(agent.role(), role);
        assert_eq!(agent.kind(), &AgentKind::Simulated);
        assert_eq!(agent.status(), AgentStatus::Idle);
        assert_eq!(agent.evidence(), EvidenceSource::LocalSimulation);
    }
    let before = p.clone();
    assert!(p.create_simulated_team().is_err());
    assert_eq!(p, before);
    for collision in [LEADER, REVIEWER] {
        let mut p = Project::new("collision", "Test").unwrap();
        p.register_agent(
            collision,
            "Already registered",
            AgentRole::Tester,
            AgentKind::Simulated,
        )
        .unwrap();
        let old = p.clone();
        assert!(p.create_simulated_team().is_err());
        assert_eq!(p, old);
    }
    // Registry has room for four agents, not the complete five-member team.
    let mut near_capacity = Project::new("capacity", "Test").unwrap();
    for i in 0..252 {
        near_capacity
            .register_agent(
                &format!("existing-{i}"),
                "Existing",
                AgentRole::Tester,
                AgentKind::Simulated,
            )
            .unwrap();
    }
    let old = near_capacity.clone();
    assert!(near_capacity.create_simulated_team().is_err());
    assert_eq!(near_capacity, old);
}

#[test]
fn five_independent_histories_and_shared_task_threads_survive_database_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let mut p = fixture("one");
    for id in TEAM {
        p.append_agent_chat(id, ChatSpeaker::Operator, &format!("Prompt for {id}"))
            .unwrap();
        p.append_agent_chat(
            id,
            ChatSpeaker::SimulatedAgent,
            &format!("Recorded reply from {id}"),
        )
        .unwrap();
        p.post_task_message(
            "build",
            id,
            MessageKind::Update,
            &format!("Shared update from {id}"),
        )
        .unwrap();
    }
    p.post_task_message(
        "review",
        REVIEWER,
        MessageKind::Review,
        "Review only canary",
    )
    .unwrap();
    let saved = db.save(&p, None).unwrap();
    let opened = DatabaseStore::new(dir.path()).load("one").unwrap();
    assert_eq!(opened, saved);
    for id in TEAM {
        let history: Vec<_> = opened.collaboration().agent_chat(id).collect();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].agent_id(), id);
        assert_eq!(history[1].agent_id(), id);
        assert_eq!(history[0].speaker(), ChatSpeaker::Operator);
        assert_eq!(history[1].speaker(), ChatSpeaker::SimulatedAgent);
        assert_eq!(history[0].body(), format!("Prompt for {id}"));
        assert_eq!(history[1].body(), format!("Recorded reply from {id}"));
        assert!(history[0].sequence() < history[1].sequence());
    }
    let stream: Vec<_> = opened.collaboration().task_messages("build").collect();
    assert_eq!(stream.len(), 5);
    for (message, id) in stream.iter().zip(TEAM) {
        assert_eq!(message.agent_id(), id);
        assert_eq!(message.task_id(), "build");
        assert_eq!(message.kind(), MessageKind::Update);
        assert_eq!(message.body(), format!("Shared update from {id}"));
    }
    assert!(
        stream
            .windows(2)
            .all(|pair| pair[0].sequence() < pair[1].sequence())
    );
    assert_eq!(shared(&opened, "review"), ["Review only canary"]);
    assert_eq!(db.integrity_check().unwrap(), "ok");
}

#[test]
fn collaboration_is_project_local_even_when_projects_reuse_agent_and_task_ids() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let mut first = fixture("first");
    let second = fixture("second");
    first
        .append_agent_chat(LEADER, ChatSpeaker::Operator, "FIRST_PRIVATE_CHAT_CANARY")
        .unwrap();
    first
        .post_task_message("build", LEADER, MessageKind::Question, "FIRST_TASK_CANARY")
        .unwrap();
    db.save(&first, None).unwrap();
    db.save(&second, None).unwrap();
    let first = db.load("first").unwrap();
    let second = db.load("second").unwrap();
    assert_eq!(chats(&first, LEADER), ["FIRST_PRIVATE_CHAT_CANARY"]);
    assert_eq!(shared(&first, "build"), ["FIRST_TASK_CANARY"]);
    assert!(chats(&second, LEADER).is_empty());
    assert!(shared(&second, "build").is_empty());
}

#[test]
fn unknown_and_registered_but_disconnected_agents_can_neither_chat_nor_publish() {
    let mut p = fixture("one");
    p.register_agent(
        "remote-agent",
        "Remote",
        AgentRole::Tester,
        AgentKind::Provider {
            name: "Example".into(),
        },
    )
    .unwrap();
    let before = p.clone();
    for bad_id in ["unknown", "remote-agent", "../outside"] {
        for speaker in [ChatSpeaker::Operator, ChatSpeaker::SimulatedAgent] {
            assert!(
                p.append_agent_chat(bad_id, speaker, "Should not be recorded")
                    .is_err()
            );
        }
        assert!(
            p.post_task_message(
                "build",
                bad_id,
                MessageKind::Update,
                "Should not be published"
            )
            .is_err()
        );
    }
    for bad_task in ["unknown", "../outside"] {
        assert!(
            p.post_task_message(bad_task, LEADER, MessageKind::Update, "Invalid task")
                .is_err()
        );
    }
    assert_eq!(p, before);
    assert_eq!(
        p.agents().agent("remote-agent").unwrap().status(),
        AgentStatus::Disconnected
    );
}

#[test]
fn messages_are_descriptive_and_do_not_fabricate_execution_or_progress() {
    let mut p = fixture("one");
    let before = p.clone();
    p.append_agent_chat(
        DEVELOPER,
        ChatSpeaker::SimulatedAgent,
        "I'm already working",
    )
    .unwrap();
    for kind in [
        MessageKind::Update,
        MessageKind::Finding,
        MessageKind::Review,
        MessageKind::Handoff,
    ] {
        p.post_task_message("build", REVIEWER, kind, "100% done, all tests passed")
            .unwrap();
    }
    assert_eq!(p.tasks(), before.tasks());
    assert_eq!(p.agents(), before.agents());
    assert_eq!(p.workflow(), before.workflow());
    simulation::start(&mut p, "build", DEVELOPER).unwrap();
    p.record_task_progress("build", 31).unwrap();
    let before = p.clone();
    p.post_task_message(
        "build",
        TESTER,
        MessageKind::Review,
        "Claim that this job finished",
    )
    .unwrap();
    assert_eq!(p.tasks(), before.tasks());
    assert_eq!(p.agents(), before.agents());
    assert_eq!(p.workflow(), before.workflow());
    assert_eq!(p.tasks()[0].state(), TaskState::Running);
    assert_eq!(p.tasks()[0].reported_progress(), Some(31));
}

#[test]
fn stale_message_write_cannot_overwrite_another_agents_history() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let old = db.save(&fixture("one"), None).unwrap();
    let mut writer_a = old.clone();
    let mut writer_b = old.clone();
    writer_a
        .append_agent_chat(DEVELOPER, ChatSpeaker::Operator, "A")
        .unwrap();
    writer_b
        .post_task_message("build", REVIEWER, MessageKind::Review, "B")
        .unwrap();
    let current = db.save(&writer_a, Some(old.revision())).unwrap();
    assert!(matches!(
        db.save(&writer_b, Some(old.revision())),
        Err(RescueError::Conflict { .. })
    ));
    assert_eq!(db.load("one").unwrap(), current);
    let mut retried = db.load("one").unwrap();
    retried
        .post_task_message("build", REVIEWER, MessageKind::Review, "B")
        .unwrap();
    let both = db.save(&retried, Some(current.revision())).unwrap();
    assert_eq!(chats(&both, DEVELOPER), ["A"]);
    assert_eq!(shared(&both, "build"), ["B"]);
}

#[test]
fn actual_interruption_and_handoff_retains_task_context_without_copying_private_chat() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let mut p = fixture("one");
    simulation::start(&mut p, "build", DEVELOPER).unwrap();
    p.record_task_progress("build", 40).unwrap();
    p.append_agent_chat(
        DEVELOPER,
        ChatSpeaker::Operator,
        "PRIVATE_DEVELOPER_CHAT_CANARY",
    )
    .unwrap();
    p.append_agent_chat(TESTER, ChatSpeaker::Operator, "PRIVATE_TESTER_CHAT_CANARY")
        .unwrap();
    p.post_task_message(
        "build",
        DEVELOPER,
        MessageKind::Finding,
        "SHARED_BUILD_CANARY",
    )
    .unwrap();
    p.post_task_message(
        "review",
        REVIEWER,
        MessageKind::Question,
        "UNRELATED_TASK_CANARY",
    )
    .unwrap();
    let p = db.save(&p, None).unwrap();
    let stopped = db.recover("one").unwrap();
    assert_eq!(stopped.revision(), p.revision() + 1);
    assert_eq!(stopped.tasks()[0].state(), TaskState::Interrupted);
    let context = RecoveryContext {
        summary: "User-selected interruption".into(),
        next_action: "Review shared task channel before resuming".into(),
        remaining_work: vec![],
        attempted_solutions: vec![],
        evidence: vec![],
        artifacts: vec![],
    };
    let (next, receipt) = db
        .handoff_simulated(
            "one",
            "build",
            DEVELOPER,
            TESTER,
            stopped.revision(),
            context,
        )
        .unwrap();
    assert_eq!(next.agents().assignee("build"), Some(TESTER));
    assert_eq!(next.tasks()[0].state(), TaskState::Interrupted);
    assert_eq!(next.tasks()[0].reported_progress(), Some(40));
    assert_eq!(chats(&next, DEVELOPER), ["PRIVATE_DEVELOPER_CHAT_CANARY"]);
    assert_eq!(chats(&next, TESTER), ["PRIVATE_TESTER_CHAT_CANARY"]);
    assert_eq!(shared(&next, "build"), ["SHARED_BUILD_CANARY"]);
    assert_eq!(shared(&next, "review"), ["UNRELATED_TASK_CANARY"]);
    let serialized = String::from_utf8(receipt.package.to_json().unwrap()).unwrap();
    for forbidden in [
        "PRIVATE_DEVELOPER_CHAT_CANARY",
        "PRIVATE_TESTER_CHAT_CANARY",
        "UNRELATED_TASK_CANARY",
    ] {
        assert!(!serialized.contains(forbidden));
    }
    let reopened = DatabaseStore::new(dir.path());
    assert_eq!(reopened.load("one").unwrap(), next);
    assert_eq!(
        reopened.latest_handoff_receipt("one", "build").unwrap(),
        Some(receipt)
    );
    // Public exports remain metadata-only, including identity-redacted mobile preview.
    let public = render_task_history(&next).unwrap();
    let native = HistoryExportPreview::new(&next).unwrap();
    for output in [public.as_str(), native.markdown()] {
        for forbidden in [
            "PRIVATE_DEVELOPER_CHAT_CANARY",
            "PRIVATE_TESTER_CHAT_CANARY",
            "SHARED_BUILD_CANARY",
            "UNRELATED_TASK_CANARY",
        ] {
            assert!(!output.contains(forbidden));
        }
    }
}

#[test]
fn body_validation_uses_byte_limits_and_rejects_control_characters_atomically() {
    let mut p = fixture("one");
    let valid = "é".repeat(MAX_MESSAGE_BYTES / 2);
    p.append_agent_chat(LEADER, ChatSpeaker::Operator, &valid)
        .unwrap();
    p.post_task_message(
        "build",
        LEADER,
        MessageKind::Finding,
        "First line\nsecond line\tcolumn",
    )
    .unwrap();
    let saved = p.clone();
    let over = "é".repeat(MAX_MESSAGE_BYTES / 2 + 1);
    for invalid in [
        "",
        " \t\n ",
        "\0",
        "line\rbreak",
        "a\u{7f}b",
        "a\u{202e}b",
        "a\u{2067}b",
        "sk-test-1234567890abcdef",
        "Authorization: Bearer dummy123456789",
        "-----BEGIN PRIVATE KEY-----",
        &over,
    ] {
        assert!(
            p.append_agent_chat(LEADER, ChatSpeaker::Operator, invalid)
                .is_err()
        );
        assert!(
            p.post_task_message("build", LEADER, MessageKind::Finding, invalid)
                .is_err()
        );
        assert_eq!(p, saved);
    }
}

#[test]
fn stream_caps_reject_extra_messages_without_eviction_and_other_streams_continue() {
    let mut p = fixture("one");
    for i in 0..MAX_AGENT_CHAT_ENTRIES {
        p.append_agent_chat(LEADER, ChatSpeaker::Operator, &format!("Chat {i}"))
            .unwrap();
    }
    for i in 0..MAX_TASK_MESSAGE_ENTRIES {
        p.post_task_message(
            "build",
            REVIEWER,
            MessageKind::Review,
            &format!("Review {i}"),
        )
        .unwrap();
    }
    let old = p.clone();
    assert!(
        p.append_agent_chat(LEADER, ChatSpeaker::Operator, "overflow")
            .is_err()
    );
    assert!(
        p.post_task_message("build", LEADER, MessageKind::Update, "overflow")
            .is_err()
    );
    assert_eq!(p, old);
    assert_eq!(chats(&p, LEADER).first().copied(), Some("Chat 0"));
    assert_eq!(shared(&p, "build").first().copied(), Some("Review 0"));
    p.append_agent_chat(
        TESTER,
        ChatSpeaker::Operator,
        "Independent chat still available",
    )
    .unwrap();
    p.post_task_message(
        "review",
        LEADER,
        MessageKind::Update,
        "Independent thread still available",
    )
    .unwrap();
}

#[test]
fn total_entry_limit_is_project_wide_and_does_not_evict_older_entries() {
    let mut p = fixture("one");
    for i in 0..MAX_COLLABORATION_ENTRIES {
        p.append_agent_chat(
            TEAM[i % TEAM.len()],
            ChatSpeaker::Operator,
            &format!("message-{i}"),
        )
        .unwrap();
    }
    let old = p.clone();
    assert!(
        p.post_task_message("build", TESTER, MessageKind::Update, "overflow")
            .is_err()
    );
    assert_eq!(p, old);
}

#[test]
fn serialized_byte_cap_accounts_for_json_escaping_without_losing_entries() {
    let mut p = fixture("one");
    // Each newline is two serialized bytes, unlike its single UTF-8 input byte.
    // Keep a non-whitespace character so the body is not rejected as empty.
    let body = format!("x{}", "\n".repeat(MAX_MESSAGE_BYTES - 1));
    let mut accepted = 0;
    for i in 0..MAX_COLLABORATION_ENTRIES {
        let old = p.clone();
        if p.append_agent_chat(TEAM[i % TEAM.len()], ChatSpeaker::Operator, &body)
            .is_err()
        {
            assert_eq!(p, old);
            break;
        }
        accepted += 1;
    }
    assert!(accepted > 0 && accepted < MAX_COLLABORATION_ENTRIES);
    assert!(accepted * MAX_MESSAGE_BYTES < MAX_COLLABORATION_BYTES);
    let serialized = serde_json::to_vec(p.collaboration()).unwrap();
    assert!(serialized.len() <= MAX_COLLABORATION_BYTES);
    assert!(serialized.len() + body.len() * 2 + 300 >= MAX_COLLABORATION_BYTES);
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let saved = db.save(&p, None).unwrap();
    assert_eq!(db.load("one").unwrap(), saved);
}

// Generate an actual pre-QA37 canonical project envelope with its original
// checksum, not a newly saved project with a potentially changed format.
#[test]
fn pre_qa37_empty_collaboration_checkpoint_loads_with_original_checksum() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = Store::new(dir.path());
    let raw = r#"{"schema":1,"id":"legacy","title":"Old","revision":1,"tasks":[]}"#;
    let file = dir.path().join("legacy.json");
    let original = envelope(raw);
    fs::write(&file, &original).unwrap();
    let p = legacy.load("legacy").unwrap();
    assert!(chats(&p, LEADER).is_empty());
    assert!(shared(&p, "build").is_empty());
    assert_eq!(serde_json::to_string(&p).unwrap(), raw);
    let db = DatabaseStore::new(dir.path());
    assert_eq!(db.load("legacy").unwrap(), p);
    assert_eq!(fs::read(file).unwrap(), original.as_bytes());
}

fn envelope(raw: &str) -> String {
    format!(
        r#"{{"checksum":"{}","project":{raw}}}"#,
        blake3::hash(raw.as_bytes()).to_hex()
    )
}

#[test]
fn valid_checksum_does_not_authorize_unknown_chat_owner_or_damaged_sequence() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let mut p = fixture("one");
    p.register_agent(
        "remote-agent",
        "Disconnected",
        AgentRole::Tester,
        AgentKind::Provider {
            name: "Example".into(),
        },
    )
    .unwrap();
    p.append_agent_chat(DEVELOPER, ChatSpeaker::Operator, "CANARY_BODY")
        .unwrap();
    p.post_task_message("build", REVIEWER, MessageKind::Finding, "CANARY_SHARED")
        .unwrap();
    let p = store.save(&p, None).unwrap();
    let raw = serde_json::to_string(&p).unwrap();
    let (prefix, collab) = raw.split_once("\"collaboration\":").unwrap();
    for (from, to) in [
        (r#""agent_id":"team-developer""#, r#""agent_id":"unknown""#),
        (
            r#""agent_id":"team-developer""#,
            r#""agent_id":"remote-agent""#,
        ),
        (r#""task_id":"build""#, r#""task_id":"unregistered""#),
        (r#""sequence":0"#, r#""sequence":1"#),
        (r#""next_sequence":2"#, r#""next_sequence":99"#),
        (r#""body":"CANARY_BODY""#, r#""body":"""#),
    ] {
        assert!(
            collab.contains(from),
            "fixture serialization changed: {from}"
        );
        let forged = format!("{prefix}\"collaboration\":{}", collab.replacen(from, to, 1));
        let file = dir.path().join("one.json");
        let bytes = envelope(&forged);
        fs::write(&file, &bytes).unwrap();
        // Canonical envelope checksum matches forged state; semantic validation
        // must reject it independently, not merely catch a stale checksum.
        let outcome = store.load("one");
        assert!(
            matches!(outcome, Err(RescueError::Invalid(_))),
            "tampered field {from}: {outcome:?}"
        );
        assert!(store.save(&p, Some(p.revision())).is_err());
        assert_eq!(fs::read(&file).unwrap(), bytes.as_bytes());
    }
}

#[test]
fn old_context_approval_is_invalidated_by_unsaved_and_persisted_collaboration_edits() {
    use rescue_core::{memory_context::ContextPreview, memory_library::MemoryLibrary};
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path().join("state"));
    fs::create_dir_all(dir.path().join("notes")).unwrap();
    let lib = MemoryLibrary::new(dir.path().join("notes"));
    let mut p = fixture("one");
    p.assign("build", DEVELOPER).unwrap();
    let saved = db.save(&p, None).unwrap();
    let note = lib.import(b"Explicitly selected note").unwrap().0;
    lib.set_project_link(note, "one", false, true).unwrap();
    let preview =
        ContextPreview::prepare_with_database(&db, &saved, &lib, "build", DEVELOPER, &[note])
            .unwrap();
    assert!(preview.confirm(&saved, &lib, preview.digest()).is_ok());
    let mut changed = saved.clone();
    changed
        .append_agent_chat(REVIEWER, ChatSpeaker::Operator, "CONTEXT_PRIVATE_CANARY")
        .unwrap();
    changed
        .post_task_message(
            "build",
            RESEARCHER,
            MessageKind::Finding,
            "CONTEXT_SHARED_CANARY",
        )
        .unwrap();
    assert!(preview.confirm(&changed, &lib, preview.digest()).is_err());
    let current = db.save(&changed, Some(saved.revision())).unwrap();
    assert!(preview.confirm(&current, &lib, preview.digest()).is_err());
    let fresh =
        ContextPreview::prepare_with_database(&db, &current, &lib, "build", DEVELOPER, &[note])
            .unwrap();
    let package = fresh.confirm(&current, &lib, fresh.digest()).unwrap();
    assert!(package.as_str().contains("Explicitly selected note"));
    for forbidden in ["CONTEXT_PRIVATE_CANARY", "CONTEXT_SHARED_CANARY"] {
        assert!(!fresh.as_str().contains(forbidden));
        assert!(!package.as_str().contains(forbidden));
    }
}

#[test]
fn recovery_snapshot_binding_includes_new_messages_but_historical_receipt_stays_readable() {
    use rescue_core::recovery::RecoveryPackage;
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path());
    let mut p = fixture("one");
    simulation::start(&mut p, "build", DEVELOPER).unwrap();
    simulation::interrupt(&mut p, "build", DEVELOPER).unwrap();
    let p = db.save(&p, None).unwrap();
    let context = RecoveryContext {
        summary: "Stopped simulation".into(),
        next_action: "Review and resume".into(),
        remaining_work: vec![],
        attempted_solutions: vec![],
        evidence: vec![],
        artifacts: vec![],
    };
    let snapshot = RecoveryPackage::create(&p, "build", context.clone()).unwrap();
    snapshot.validate_against(&p).unwrap();
    assert_eq!(
        db.save_recovery_checkpoint("one", "build", p.revision(), context.clone())
            .unwrap(),
        snapshot
    );
    let mut edited = p.clone();
    edited
        .post_task_message(
            "build",
            RESEARCHER,
            MessageKind::Finding,
            "New task evidence",
        )
        .unwrap();
    assert!(snapshot.validate_against(&edited).is_err());
    let edited = db.save(&edited, Some(p.revision())).unwrap();
    assert!(snapshot.validate_against(&edited).is_err());
    assert!(
        db.handoff_simulated(
            "one",
            "build",
            DEVELOPER,
            TESTER,
            p.revision(),
            context.clone()
        )
        .is_err()
    );
    let (next, receipt) = db
        .handoff_simulated(
            "one",
            "build",
            DEVELOPER,
            TESTER,
            edited.revision(),
            context,
        )
        .unwrap();
    receipt.package.validate_against(&edited).unwrap();
    let mut later = next.clone();
    later
        .append_agent_chat(
            TESTER,
            ChatSpeaker::Operator,
            "A later private conversation",
        )
        .unwrap();
    let later = db.save(&later, Some(next.revision())).unwrap();
    assert!(receipt.package.validate_against(&later).is_err());
    assert_eq!(
        db.recovery_checkpoint("one", "build", p.revision())
            .unwrap(),
        snapshot
    );
    assert_eq!(
        db.recovery_checkpoint_revisions("one", "build").unwrap(),
        [p.revision()]
    );
    assert_eq!(
        db.handoff_receipt("one", "build", edited.revision())
            .unwrap(),
        receipt
    );
}

#[test]
fn rehashed_oversized_ledger_is_rejected_even_with_individually_valid_entries() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let mut p = fixture("one");
    let entries = MAX_COLLABORATION_BYTES / (MAX_MESSAGE_BYTES * 2) + 1;
    assert!(entries <= MAX_AGENT_CHAT_ENTRIES);
    assert!(entries <= MAX_COLLABORATION_ENTRIES);
    for _ in 0..entries {
        p.append_agent_chat(LEADER, ChatSpeaker::Operator, "BODY_CANARY")
            .unwrap();
    }
    let saved = store.save(&p, None).unwrap();
    let raw = serde_json::to_string(&saved).unwrap();
    let long_valid_body = format!("x{}", "\n".repeat(MAX_MESSAGE_BYTES - 1));
    let forged = raw.replace(
        "\"BODY_CANARY\"",
        &serde_json::to_string(&long_valid_body).unwrap(),
    );
    assert!(forged.len() > MAX_COLLABORATION_BYTES);
    let bytes = envelope(&forged);
    let path = dir.path().join("one.json");
    fs::write(&path, &bytes).unwrap();
    assert!(matches!(store.load("one"), Err(RescueError::Invalid(_))));
    assert!(store.save(&saved, Some(saved.revision())).is_err());
    assert_eq!(fs::read(path).unwrap(), bytes.as_bytes());
}
