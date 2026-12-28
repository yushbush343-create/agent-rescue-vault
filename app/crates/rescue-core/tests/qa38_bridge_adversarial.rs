//! Independent QA38 adversarial integration tests for private, source-scoped
//! evidence and revision-bound local simulation claims. No live agent/provider
//! request or execution is performed.
use rescue_core::{
    Project, Store, TaskState,
    agents::{AgentKind, AgentRole, AgentStatus, EvidenceSource},
    database::DatabaseStore,
    memory_export::render_task_history,
    recovery::RecoveryContext,
    reviewed_local_claim::{ReviewedLocalClaim, ReviewedLocalHandoff},
    simulation,
};
use std::fs;

const LEADER: &str = "team-leader";
const DEVELOPER: &str = "team-developer";
const REVIEWER: &str = "team-reviewer";
const PROVIDER: &str = "provider-agent";

fn fixture(id: &str) -> Project {
    let mut p = Project::new(id, "Private adversarial project").unwrap();
    p.add_task("build", "Build").unwrap();
    p.add_task("review", "Review").unwrap();
    p.create_simulated_team().unwrap();
    p.register_agent(
        PROVIDER,
        "Disconnected provider",
        AgentRole::Tester,
        AgentKind::Provider {
            name: "ExampleProvider".into(),
        },
    )
    .unwrap();
    p
}

fn task(p: &Project) -> &rescue_core::Task {
    p.tasks().iter().find(|task| task.id() == "build").unwrap()
}

fn running_project(id: &str) -> Project {
    let mut p = fixture(id);
    simulation::start(&mut p, "build", DEVELOPER).unwrap();
    p.record_task_progress("build", 50).unwrap();
    p
}

fn context() -> RecoveryContext {
    RecoveryContext {
        summary: "LOCAL_TEST_CANARY".into(),
        next_action: "Review and resume locally".into(),
        remaining_work: vec!["Review".into()],
        attempted_solutions: vec![],
        evidence: vec![],
        artifacts: vec![],
    }
}

fn envelope(raw: &str) -> String {
    format!(
        r#"{{"checksum":"{}","project":{raw}}}"#,
        blake3::hash(raw.as_bytes()).to_hex()
    )
}

#[test]
fn qa37_canonical_empty_project_with_original_checksum_still_opens_without_rewrite() {
    let root = tempfile::tempdir().unwrap();
    let raw = r#"{"schema":1,"id":"legacy","title":"Old","revision":1,"tasks":[]}"#;
    let original = envelope(raw);
    let path = root.path().join("legacy.json");
    fs::write(&path, &original).unwrap();
    let opened = Store::new(root.path()).load("legacy").unwrap();
    assert_eq!(serde_json::to_string(&opened).unwrap(), raw);
    assert_eq!(
        DatabaseStore::new(root.path()).load("legacy").unwrap(),
        opened
    );
    assert_eq!(fs::read(path).unwrap(), original.as_bytes());
}

#[test]
fn stale_local_completion_after_owner_handoff_cannot_mark_current_owner_completed() {
    let root = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(root.path());
    let running = db.save(&running_project("one"), None).unwrap();
    let stale =
        ReviewedLocalClaim::review(&db, "one", "build", DEVELOPER, running.revision()).unwrap();

    let mut stopped = db.load("one").unwrap();
    simulation::interrupt(&mut stopped, "build", DEVELOPER).unwrap();
    let stopped = db.save(&stopped, Some(running.revision())).unwrap();
    let checkpoint = db
        .save_recovery_checkpoint("one", "build", stopped.revision(), context())
        .unwrap();
    let (mut handed, receipt) = ReviewedLocalHandoff::review(
        &db,
        "one",
        "build",
        DEVELOPER,
        REVIEWER,
        stopped.revision(),
        checkpoint.checksum(),
    )
    .unwrap()
    .handoff()
    .unwrap();
    assert_eq!(receipt.package, checkpoint);
    assert_eq!(handed.agents().assignee("build"), Some(REVIEWER));
    simulation::start(&mut handed, "build", REVIEWER).unwrap();
    let expected = handed.revision();
    let current = db.save(&handed, Some(expected)).unwrap();

    assert!(stale.complete().is_err());
    let reopened = DatabaseStore::new(root.path()).load("one").unwrap();
    assert_eq!(reopened, current);
    assert_eq!(task(&reopened).state(), TaskState::Running);
    assert_eq!(task(&reopened).reported_progress(), Some(50));
    assert_eq!(reopened.agents().assignee("build"), Some(REVIEWER));
    assert_eq!(
        reopened.agents().agent(REVIEWER).unwrap().status(),
        AgentStatus::Working
    );
    assert_eq!(
        db.latest_handoff_receipt("one", "build").unwrap().unwrap(),
        receipt
    );
}

#[test]
fn two_reviews_racing_same_revision_allow_exactly_one_local_completion() {
    let root = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(root.path());
    let p = db.save(&running_project("one"), None).unwrap();
    let other = DatabaseStore::new(root.path());
    let first = ReviewedLocalClaim::review(&db, "one", "build", DEVELOPER, p.revision()).unwrap();
    let second =
        ReviewedLocalClaim::review(&other, "one", "build", DEVELOPER, p.revision()).unwrap();
    let barrier = std::sync::Barrier::new(2);
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| {
            barrier.wait();
            first.complete()
        });
        let b = s.spawn(|| {
            barrier.wait();
            second.complete()
        });
        (a.join().unwrap(), b.join().unwrap())
    });
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    let reopened = db.load("one").unwrap();
    assert_eq!(reopened.revision(), p.revision() + 1);
    assert_eq!(task(&reopened).state(), TaskState::Completed);
    assert_eq!(reopened.agents().assignee("build"), None);
    assert_eq!(db.integrity_check().unwrap(), "ok");
}

#[test]
fn invalid_handoff_scope_or_checkpoint_digest_cannot_mutate_stopped_work() {
    let root = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(root.path());
    let mut p = running_project("one");
    simulation::interrupt(&mut p, "build", DEVELOPER).unwrap();
    let p = db.save(&p, None).unwrap();
    let exact = db
        .save_recovery_checkpoint("one", "build", p.revision(), context())
        .unwrap();
    assert!(
        ReviewedLocalHandoff::review(
            &db,
            "one",
            "build",
            DEVELOPER,
            REVIEWER,
            p.revision(),
            &"0".repeat(64),
        )
        .is_err()
    );
    assert!(
        ReviewedLocalHandoff::review(
            &db,
            "one",
            "build",
            LEADER,
            REVIEWER,
            p.revision(),
            exact.checksum(),
        )
        .is_err()
    );
    assert!(
        ReviewedLocalHandoff::review(
            &db,
            "one",
            "build",
            DEVELOPER,
            PROVIDER,
            p.revision(),
            exact.checksum(),
        )
        .is_err()
    );
    assert!(ReviewedLocalClaim::review(&db, "one", "build", DEVELOPER, p.revision()).is_err());
    let reopened = db.load("one").unwrap();
    assert_eq!(reopened, p);
    assert_eq!(reopened.agents().assignee("build"), Some(DEVELOPER));
    assert_eq!(task(&reopened).state(), TaskState::Interrupted);
    assert!(db.latest_handoff_receipt("one", "build").unwrap().is_none());
}

use rescue_core::bridge_observation::{
    BridgeAgentLabel, BridgeObservation, BridgeObservationKind, MAX_BRIDGE_IMPORT_BYTES,
    MAX_BRIDGE_METADATA_BYTES, MAX_BRIDGE_OBSERVATIONS,
};
use serde_json::{Value, json};

const REPO: &str = "yushbush343-create/termux-agent-bridge";
const READY: &str = "AGENT_READY | Chat BBT | read-only coordination";
const RESULT: &str = "AGENT_RESULT | ChatGPT | PRIVATE_RESULT_BODY_CANARY: planning only.";
const STAMP: &str = "2026-12-27T23:20:31Z";

fn raw_record(issue: u64, comment_id: u64, body: &str) -> Value {
    json!({
        "repository": REPO,
        "issue": issue,
        "comment_id": comment_id,
        "created_at": STAMP,
        "updated_at": STAMP,
        "body": body,
    })
}
fn parse(v: &Value) -> rescue_core::Result<BridgeObservation> {
    BridgeObservation::parse_json(&serde_json::to_vec(v).unwrap())
}
fn ready(issue: u64, comment_id: u64) -> BridgeObservation {
    parse(&raw_record(issue, comment_id, READY)).unwrap()
}

#[test]
fn qa37_canonical_nonempty_collaboration_checkpoint_still_verifies_original_digest() {
    let root = tempfile::tempdir().unwrap();
    let raw = concat!(
        r#"{"schema":1,"id":"legacy-chat","title":"Old chats","revision":1,"tasks":[],"#,
        r#""agents":{"agents":[{"id":"team-leader","name":"Leader","role":"orchestrator","kind":{"kind":"simulated"},"status":"idle","evidence":"local_simulation"}],"assignments":[]},"#,
        r#""collaboration":{"chats":[{"sequence":0,"agent_id":"team-leader","speaker":"operator","body":"Private old chat"}],"task_messages":[],"next_sequence":1}}"#
    );
    let original = envelope(raw);
    let path = root.path().join("legacy-chat.json");
    fs::write(&path, &original).unwrap();
    let loaded = Store::new(root.path()).load("legacy-chat").unwrap();
    assert_eq!(serde_json::to_string(&loaded).unwrap(), raw);
    assert_eq!(
        loaded
            .collaboration()
            .agent_chat(LEADER)
            .next()
            .unwrap()
            .body(),
        "Private old chat"
    );
    assert!(loaded.bridge_observations().entries().is_empty());
    assert_eq!(
        DatabaseStore::new(root.path()).load("legacy-chat").unwrap(),
        loaded
    );
    assert_eq!(fs::read(path).unwrap(), original.as_bytes());
}

#[test]
fn strict_raw_parser_accepts_only_known_protocol_and_discards_result_body() {
    let a = ready(18, 1001);
    let b = parse(&raw_record(19, 1002, RESULT)).unwrap();
    assert_eq!(a.issue(), 18);
    assert_eq!(a.comment_id(), 1001);
    assert_eq!(b.issue(), 19);
    assert_eq!(b.comment_id(), 1002);
    assert_eq!(a.label(), BridgeAgentLabel::ChatBbt);
    assert_eq!(b.label(), BridgeAgentLabel::ChatGpt);
    assert_eq!(a.kind(), BridgeObservationKind::Ready);
    assert_eq!(b.kind(), BridgeObservationKind::Result);
    let url = format!("https://github.com/{REPO}/issues/19#issuecomment-1002");
    assert_eq!(b.source_url(), url);

    let encoded = b.to_metadata_json().unwrap();
    assert!(encoded.len() <= MAX_BRIDGE_METADATA_BYTES);
    assert!(!encoded.contains("PRIVATE_RESULT_BODY_CANARY"));
    assert!(!encoded.contains("\"body\""));
    let decoded = BridgeObservation::parse_metadata_json(encoded.as_bytes()).unwrap();
    assert_eq!(decoded, b);
    let meta: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(
        meta["content_digest"],
        blake3::hash(RESULT.as_bytes()).to_hex().as_str()
    );
    assert!(!format!("{b:?}").contains("PRIVATE_RESULT_BODY_CANARY"));
}

#[test]
fn malformed_raw_protocol_foreign_sources_and_invalid_timestamps_are_rejected() {
    let base = raw_record(18, 1001, READY);
    for (key, value) in [
        ("repository", json!("yushbush343-create/other")),
        (
            "repository",
            json!("YUSHBUSH343-CREATE/termux-agent-bridge"),
        ),
        (
            "repository",
            json!("https://github.com/yushbush343-create/termux-agent-bridge"),
        ),
        ("issue", json!(0)),
        ("issue", json!(u64::MAX)),
        ("issue", json!(-1)),
        ("issue", json!("18")),
        ("comment_id", json!(0)),
        ("comment_id", json!(u64::MAX)),
        ("comment_id", json!(-1)),
        ("created_at", json!("2026-02-30T23:20:31Z")),
        ("created_at", json!("2026-12-27T25:20:31Z")),
        ("created_at", json!("2026-12-27T23:20:31+00:00")),
        ("created_at", json!("2026-12-28T00:00:00Z")),
        (
            "body",
            json!("AGENT_READY | Unknown | read-only coordination"),
        ),
        ("body", json!("AGENT_READY | Chat BBT | I am connected")),
        (
            "body",
            json!(" AGENT_READY | Chat BBT | read-only coordination"),
        ),
        ("body", json!("AGENT_RESULT | ChatGPT |    ")),
        ("body", json!("AGENT_RESULT | Chat GPT | valid words")),
        ("body", json!("AGENT_RESULT | ChatGPT | x\u{202e}")),
        ("body", json!("AGENT_RESULT | ChatGPT | a\u{0000}b")),
    ] {
        let mut forged = base.clone();
        forged[key] = value;
        assert!(parse(&forged).is_err(), "accepted invalid {key}: {forged}");
    }
    let mut extra = base.clone();
    extra["provider_connected"] = json!(true);
    assert!(parse(&extra).is_err());
    let raw = serde_json::to_string(&base).unwrap();
    let duplicate = raw.replacen(
        &format!("\"{REPO}\""),
        &format!("\"{REPO}\",\"repository\":\"{REPO}\""),
        1,
    );
    assert!(BridgeObservation::parse_json(duplicate.as_bytes()).is_err());
    let mut malformed = raw.into_bytes();
    malformed.push(0xff);
    assert!(BridgeObservation::parse_json(&malformed).is_err());
}

#[test]
fn raw_and_metadata_inputs_are_bounded_before_any_storage() {
    let large = vec![b' '; MAX_BRIDGE_IMPORT_BYTES + 1];
    assert!(BridgeObservation::parse_json(&large).is_err());
    let large = vec![b' '; MAX_BRIDGE_METADATA_BYTES + 1];
    assert!(BridgeObservation::parse_metadata_json(&large).is_err());
    let huge_body = format!(
        "AGENT_RESULT | ChatGPT | {}",
        "x".repeat(MAX_BRIDGE_IMPORT_BYTES)
    );
    assert!(parse(&raw_record(19, 1002, &huge_body)).is_err());
    let meta = ready(18, 1001).to_metadata_json().unwrap();
    let mut forged: Value = serde_json::from_str(&meta).unwrap();
    forged["body"] = json!("PRIVATE_BODY_CANARY");
    assert!(BridgeObservation::parse_metadata_json(&serde_json::to_vec(&forged).unwrap()).is_err());
    forged.as_object_mut().unwrap().remove("body");
    forged["content_digest"] = json!("F".repeat(64));
    assert!(BridgeObservation::parse_metadata_json(&serde_json::to_vec(&forged).unwrap()).is_err());
}

#[test]
fn bridge_observations_are_advisory_local_scope_and_do_not_grant_agent_authority() {
    let mut p = running_project("one");
    let old = p.clone();
    let public_before = render_task_history(&p).unwrap();
    assert!(p.record_bridge_observation(ready(18, 1001)).unwrap());
    let b = parse(&raw_record(19, 1002, RESULT)).unwrap();
    assert!(p.record_bridge_observation(b.clone()).unwrap());
    assert_eq!(p.agents(), old.agents());
    assert_eq!(p.tasks(), old.tasks());
    assert_eq!(p.workflow(), old.workflow());
    assert_eq!(p.collaboration(), old.collaboration());
    assert_eq!(task(&p).state(), TaskState::Running);
    assert_eq!(task(&p).reported_progress(), Some(50));
    assert_eq!(p.agents().assignee("build"), Some(DEVELOPER));
    let provider = p.agents().agent(PROVIDER).unwrap();
    assert_eq!(provider.status(), AgentStatus::Disconnected);
    assert_eq!(provider.evidence(), EvidenceSource::Unverified);
    assert!(p.assign("review", PROVIDER).is_err());
    assert!(simulation::start(&mut p, "review", PROVIDER).is_err());
    assert!(
        p.record_simulated_status(PROVIDER, AgentStatus::Working)
            .is_err()
    );

    // The local Project serializes sanitized metadata only. Public Markdown
    // must omit the entire evidence ledger (not merely strip result text).
    let persisted = serde_json::to_string(&p).unwrap();
    assert!(!persisted.contains("PRIVATE_RESULT_BODY_CANARY"));
    assert!(!format!("{p:?}").contains("PRIVATE_RESULT_BODY_CANARY"));
    let public_after = render_task_history(&p).unwrap();
    assert_eq!(public_after.as_str(), public_before.as_str());
    for denied in [
        REPO,
        "termux-agent-bridge",
        "Chat BBT",
        "ChatGPT",
        "PRIVATE_RESULT_BODY_CANARY",
        blake3::hash(RESULT.as_bytes()).to_hex().as_str(),
    ] {
        assert!(!public_after.as_str().contains(denied));
    }
}

#[test]
fn exact_replay_is_noop_across_reopen_but_same_comment_id_alteration_conflicts() {
    let root = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(root.path());
    let mut p = fixture("one");
    let first = ready(18, 1001);
    assert!(p.record_bridge_observation(first.clone()).unwrap());
    let p = db.save(&p, None).unwrap();
    let mut opened = DatabaseStore::new(root.path()).load("one").unwrap();
    assert_eq!(opened, p);
    assert!(!opened.record_bridge_observation(first.clone()).unwrap());
    assert_eq!(opened, p);
    for conflict in [
        ready(19, 1001),
        parse(&raw_record(18, 1001, RESULT)).unwrap(),
        {
            let mut raw = raw_record(18, 1001, READY);
            raw["updated_at"] = json!("2026-12-27T23:20:32Z");
            parse(&raw).unwrap()
        },
    ] {
        assert!(opened.record_bridge_observation(conflict).is_err());
        assert_eq!(opened, p);
    }
    assert_eq!(db.load("one").unwrap(), p);
    // Evidence is independent in another project even if it cites the exact
    // same source comment; replay in one project's ledger cannot change others.
    let mut other = fixture("two");
    assert!(other.record_bridge_observation(first).unwrap());
    let other = db.save(&other, None).unwrap();
    assert_eq!(db.load("two").unwrap(), other);
    assert_eq!(db.load("one").unwrap(), p);
}

#[test]
fn maximum_observation_count_rejects_new_but_keeps_exact_replay() {
    let mut p = fixture("one");
    for i in 0..MAX_BRIDGE_OBSERVATIONS {
        assert!(
            p.record_bridge_observation(ready(18, i as u64 + 1001))
                .unwrap()
        );
    }
    let before = p.clone();
    assert!(!p.record_bridge_observation(ready(18, 1001)).unwrap());
    assert!(
        p.record_bridge_observation(ready(18, 1001 + MAX_BRIDGE_OBSERVATIONS as u64))
            .is_err()
    );
    assert_eq!(p, before);
    let root = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(root.path());
    let saved = db.save(&p, None).unwrap();
    assert_eq!(db.load("one").unwrap(), saved);
}

#[test]
fn concurrent_external_imports_at_same_revision_cannot_lose_or_overwrite_evidence() {
    let root = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(root.path());
    let p = db.save(&fixture("one"), None).unwrap();
    let mut first = db.load("one").unwrap();
    let mut second = db.load("one").unwrap();
    assert!(first.record_bridge_observation(ready(18, 1001)).unwrap());
    assert!(second.record_bridge_observation(ready(18, 1002)).unwrap());
    let barrier = std::sync::Barrier::new(2);
    let other = DatabaseStore::new(root.path());
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| {
            barrier.wait();
            db.save(&first, Some(p.revision()))
        });
        let b = scope.spawn(|| {
            barrier.wait();
            other.save(&second, Some(p.revision()))
        });
        (a.join().unwrap(), b.join().unwrap())
    });
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    let mut current = db.load("one").unwrap();
    assert_eq!(current.bridge_observations().entries().len(), 1);
    let missing = if a.is_ok() { 1002 } else { 1001 };
    assert!(
        current
            .record_bridge_observation(ready(18, missing))
            .unwrap()
    );
    let saved = db.save(&current, Some(current.revision())).unwrap();
    let reopened = DatabaseStore::new(root.path()).load("one").unwrap();
    assert_eq!(reopened, saved);
    assert_eq!(reopened.bridge_observations().entries().len(), 2);
    assert_eq!(reopened.revision(), p.revision() + 2);
    assert_eq!(db.integrity_check().unwrap(), "ok");
}

#[test]
fn rehashed_project_with_forged_bridge_metadata_or_duplicate_identity_is_rejected() {
    let root = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(root.path());
    let mut p = fixture("one");
    assert!(p.record_bridge_observation(ready(18, 1001)).unwrap());
    assert!(p.record_bridge_observation(ready(19, 1002)).unwrap());
    let saved = db.save(&p, None).unwrap();
    let raw = serde_json::to_string(&saved).unwrap();

    // Preserve the actual canonical field order while altering only semantic
    // values. Recompute the original checksum algorithm, so a reader that
    // only tests checksum integrity cannot pass.
    let mutations = [
        raw.replacen(REPO, "foreign/bridge", 1),
        raw.replacen("\"comment_id\":1002", "\"comment_id\":1001", 1),
        raw.replacen("\"issue\":18", "\"issue\":0", 1),
        raw.replacen("\"content_digest\":\"", "\"content_digest\":\"nothex", 1),
        raw.replacen("\"kind\":\"ready\"", "\"kind\":\"connected\"", 1),
    ];
    // Use the legacy JSON store in a fresh root, not a stale fallback beneath
    // an existing SQLite database.
    for forged in mutations {
        assert_ne!(forged, raw);
        let other = tempfile::tempdir().unwrap();
        let path = other.path().join("one.json");
        let bytes = envelope(&forged);
        fs::write(&path, &bytes).unwrap();
        assert!(Store::new(other.path()).load("one").is_err());
        assert_eq!(fs::read(path).unwrap(), bytes.as_bytes());
    }
    assert_eq!(db.load("one").unwrap(), saved);
}

#[test]
fn ready_metadata_digest_must_correspond_to_exact_self_reported_ready_marker() {
    let data = ready(18, 1001).to_metadata_json().unwrap();
    let original: Value = serde_json::from_str(&data).unwrap();
    let mut label_flipped = original.clone();
    label_flipped["label"] = json!("chat_gpt");
    assert!(
        BridgeObservation::parse_metadata_json(&serde_json::to_vec(&label_flipped).unwrap())
            .is_err(),
        "ready label changed without corresponding marker digest"
    );
    let mut digest_changed = original.clone();
    digest_changed["content_digest"] = json!(blake3::hash(b"unrelated text").to_hex().as_str());
    assert!(
        BridgeObservation::parse_metadata_json(&serde_json::to_vec(&digest_changed).unwrap())
            .is_err(),
        "ready record had a valid-looking digest unrelated to its exact fixed marker"
    );
}
