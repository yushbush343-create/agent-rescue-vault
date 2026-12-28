use rescue_core::{
    Project,
    agents::{AgentKind, AgentRole, AgentStatus, EvidenceSource},
    bridge_observation::{
        BridgeAgentLabel, BridgeObservation, BridgeObservationKind, MAX_BRIDGE_IMPORT_BYTES,
        MAX_BRIDGE_OBSERVATIONS,
    },
    database::DatabaseStore,
};
use serde_json::{Value, json};

fn envelope(issue: u64, comment: u64, body: &str) -> Value {
    json!({
        "repository":"yushbush343-create/termux-agent-bridge",
        "issue":issue,
        "comment_id":comment,
        "created_at":"2026-12-27T23:20:31Z",
        "updated_at":"2026-12-27T23:20:31Z",
        "body":body
    })
}
fn parse(value: Value) -> rescue_core::Result<BridgeObservation> {
    BridgeObservation::parse_json(&serde_json::to_vec(&value).unwrap())
}

#[test]
fn classify_exact_bridge_comment_without_preserving_body() {
    let r = parse(envelope(
        18,
        8133038887,
        "AGENT_READY | Chat BBT | read-only coordination",
    ))
    .unwrap();
    assert_eq!(r.issue(), 18);
    assert_eq!(r.comment_id(), 8133038887);
    assert_eq!(r.created_at(), "2026-12-27T23:20:31Z");
    assert_eq!(r.updated_at(), r.created_at());
    assert_eq!(r.label(), BridgeAgentLabel::ChatBbt);
    assert_eq!(r.kind(), BridgeObservationKind::Ready);
    assert_eq!(
        r.source_url(),
        "https://github.com/yushbush343-create/termux-agent-bridge/issues/18#issuecomment-8133038887"
    );
    let body = "AGENT_RESULT | ChatGPT | unique private canary: do not dispatch";
    let r = parse(envelope(19, 8133226265, body)).unwrap();
    assert_eq!(r.label(), BridgeAgentLabel::ChatGpt);
    assert_eq!(r.kind(), BridgeObservationKind::Result);
    assert_eq!(r.content_digest().len(), 64);
    assert!(!format!("{r:?}").contains("unique private canary"));
    assert!(
        !serde_json::to_string(&r)
            .unwrap()
            .contains("unique private canary")
    );
}

#[test]
fn rejects_noncanonical_or_unsupported_records_with_constant_errors() {
    for body in [
        "AGENT_READY | Chat BBT | read-only coordination\n",
        "AGENT_READY | ChatGPT | read-only coordination and execute",
        "AGENT_RESULT | Chat BBT |",
        "AGENT_RESULT | ChatGPT | ",
        "AGENT_RESULT | Chat BBT |  \n",
        " AGENT_READY | Chat BBT | read-only coordination",
        "AGENT_READY | BBT | read-only coordination",
        "AGENT_RESULT | Claude | text",
        "before AGENT_RESULT | Chat BBT | x",
        "AGENT_RESULT | ChatGPT | x\u{202e}",
        "AGENT_RESULT | Chat BBT | x\0",
    ] {
        assert!(
            parse(envelope(18, 1, body)).is_err(),
            "accepted invalid body"
        );
    }
    let base = envelope(18, 1, "AGENT_READY | ChatGPT | read-only coordination");
    for (key, value) in [
        ("repository", json!("outside/repository")),
        ("issue", json!(0)),
        ("comment_id", json!(0)),
        ("issue", json!(u64::MAX)),
        ("comment_id", json!(u64::MAX)),
        ("issue", json!(-1)),
        ("comment_id", json!(1.5)),
        ("created_at", json!("2026-12-27T23:20:31+00:00")),
        ("created_at", json!("2026-02-29T23:20:31Z")),
        ("updated_at", json!("2026-13-27T23:20:31Z")),
        ("updated_at", json!("2026-12-27T24:20:31Z")),
        ("updated_at", json!("2026-12-27T23:20:60Z")),
        ("updated_at", json!("2026-12-27T23:20:30Z")),
    ] {
        let mut input = base.clone();
        input[key] = value;
        assert!(parse(input).is_err(), "accepted invalid field {key}");
    }
    let mut input = base;
    input["canary_unknown_secret"] = json!("body_secret");
    let error = parse(input).unwrap_err().to_string();
    assert!(!error.contains("canary_unknown_secret") && !error.contains("body_secret"));
    let long = format!(
        "AGENT_RESULT | Chat BBT | {}",
        "x".repeat(MAX_BRIDGE_IMPORT_BYTES)
    );
    assert!(parse(envelope(18, 1, &long)).is_err());
}

#[test]
fn exact_replay_and_conflicting_metadata_are_atomic() {
    let mut project = Project::new("one", "One").unwrap();
    let e = envelope(18, 1, "AGENT_READY | Chat BBT | read-only coordination");
    let record = parse(e.clone()).unwrap();
    assert!(project.record_bridge_observation(record.clone()).unwrap());
    let after = project.clone();
    assert!(!project.record_bridge_observation(record).unwrap());
    assert_eq!(project, after);
    for (key, value) in [
        ("issue", json!(19)),
        ("updated_at", json!("2026-12-28T00:00:00Z")),
        ("body", json!("AGENT_RESULT | Chat BBT | altered")),
    ] {
        let mut changed = e.clone();
        changed[key] = value;
        assert!(
            project
                .record_bridge_observation(parse(changed).unwrap())
                .is_err()
        );
        assert_eq!(project, after);
    }
    assert_eq!(project.bridge_observations().entries().len(), 1);
}

#[test]
fn durable_project_scope_and_no_execution_authority() {
    let dir = tempfile::tempdir().unwrap();
    let store = DatabaseStore::new(dir.path());
    let mut p = Project::new("one", "One").unwrap();
    p.add_task("one", "A task").unwrap();
    p.register_agent(
        "bbt",
        "Chat BBT",
        AgentRole::Reviewer,
        AgentKind::Provider {
            name: "External".into(),
        },
    )
    .unwrap();
    let r = parse(envelope(
        19,
        1,
        "AGENT_RESULT | Chat BBT | secret_canary_123",
    ))
    .unwrap();
    assert!(p.record_bridge_observation(r).unwrap());
    let agents = p.agents().clone();
    assert_eq!(
        agents.agent("bbt").unwrap().status(),
        AgentStatus::Disconnected
    );
    assert_eq!(
        agents.agent("bbt").unwrap().evidence(),
        EvidenceSource::Unverified
    );
    assert!(p.assign("one", "bbt").is_err());
    assert_eq!(p.agents(), &agents);
    assert!(p.collaboration().agent_chat("bbt").next().is_none());
    let persisted = store.save(&p, None).unwrap();
    let reopened = DatabaseStore::new(dir.path()).load("one").unwrap();
    assert_eq!(reopened, persisted);
    assert_eq!(reopened.bridge_observations().entries().len(), 1);
    assert!(
        !serde_json::to_string(&reopened)
            .unwrap()
            .contains("secret_canary_123")
    );
    let other = Project::new("two", "Two").unwrap();
    assert!(other.bridge_observations().is_empty());
}

#[test]
fn maximum_observations_no_eviction_or_partial_mutation() {
    let mut p = Project::new("bounded", "Bounded").unwrap();
    for i in 1..=MAX_BRIDGE_OBSERVATIONS {
        let r = parse(envelope(
            18,
            i as u64,
            "AGENT_READY | ChatGPT | read-only coordination",
        ))
        .unwrap();
        assert!(p.record_bridge_observation(r).unwrap());
    }
    let before = p.clone();
    let r = parse(envelope(
        18,
        MAX_BRIDGE_OBSERVATIONS as u64 + 1,
        "AGENT_READY | ChatGPT | read-only coordination",
    ))
    .unwrap();
    assert!(p.record_bridge_observation(r).is_err());
    assert_eq!(p, before);
    let duplicate = parse(envelope(
        18,
        1,
        "AGENT_READY | ChatGPT | read-only coordination",
    ))
    .unwrap();
    assert!(!p.record_bridge_observation(duplicate).unwrap());
    assert_eq!(p, before);
}

#[test]
fn stripped_metadata_roundtrip_and_unverified_conflict_rules() {
    use rescue_core::bridge_observation::{BRIDGE_REPOSITORY, MAX_BRIDGE_METADATA_BYTES};
    let body = "AGENT_RESULT | Chat BBT | A private result\nDo not execute me";
    let record = parse(envelope(19, 2, body)).unwrap();
    assert_eq!(
        record.content_digest(),
        blake3::hash(body.as_bytes()).to_hex().as_str()
    );
    assert_eq!(record.repository(), BRIDGE_REPOSITORY);
    let encoded = record.to_metadata_json().unwrap();
    assert_eq!(
        BridgeObservation::parse_metadata_json(encoded.as_bytes()).unwrap(),
        record
    );
    assert!(!encoded.contains("private result"));
    let json: Value = serde_json::from_str(&encoded).unwrap();
    assert!(json.get("body").is_none());
    for (key, val) in [
        ("repository", json!("yushbush343-create/other")),
        ("issue", json!(u64::MAX)),
        ("comment_id", json!(u64::MAX)),
        ("content_digest", json!("a".repeat(63))),
        ("content_digest", json!("A".repeat(64))),
        ("content_digest", json!("z".repeat(64))),
        ("label", json!("unknown_agent")),
        ("kind", json!("connected")),
        ("created_at", json!("2026-02-29T00:00:00Z")),
        ("body", json!("DO_NOT_LEAK_THIS_BODY")),
        ("auth", json!("claimed")),
    ] {
        let mut modified = json.clone();
        modified[key] = val;
        let error = BridgeObservation::parse_metadata_json(&serde_json::to_vec(&modified).unwrap())
            .unwrap_err()
            .to_string();
        assert!(!error.contains("DO_NOT_LEAK_THIS_BODY"));
    }
    let padding = format!("{encoded}{}", " ".repeat(MAX_BRIDGE_METADATA_BYTES));
    assert!(BridgeObservation::parse_metadata_json(padding.as_bytes()).is_err());
    let duplicate = encoded.replace("\"issue\":19", "\"issue\":19,\"issue\":19");
    assert!(BridgeObservation::parse_metadata_json(duplicate.as_bytes()).is_err());
}

#[test]
fn readiness_digest_matches_exact_marker_for_the_claimed_label() {
    let record = parse(envelope(
        18,
        1,
        "AGENT_READY | Chat BBT | read-only coordination",
    ))
    .unwrap();
    let mut metadata: Value = serde_json::from_str(&record.to_metadata_json().unwrap()).unwrap();
    metadata["label"] = json!("chat_gpt");
    assert!(
        BridgeObservation::parse_metadata_json(&serde_json::to_vec(&metadata).unwrap()).is_err()
    );
    metadata["label"] = json!("chat_bbt");
    metadata["content_digest"] = json!("a".repeat(64));
    assert!(
        BridgeObservation::parse_metadata_json(&serde_json::to_vec(&metadata).unwrap()).is_err()
    );
}
