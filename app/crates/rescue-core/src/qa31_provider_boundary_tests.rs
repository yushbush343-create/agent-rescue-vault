//! Cross-module trust boundary regression using genuine mock transport results.
//! No real API key, paid request, or provider connection.
use crate::{
    Project,
    agents::{AgentKind, AgentRole, AgentStatus},
    database::DatabaseStore,
    provider_catalog::{ProviderKind, ProviderProfileStore},
    provider_openai_host::{OpenAiTextStatus, fixture_text_outcome},
    provider_usage_receipt::{ProviderUsageReceiptStore, ReportedTextStatus},
};
use std::fs;

#[test]
fn sealed_host_outcomes_are_historical_receipts_not_provider_execution_authority() {
    let dir = tempfile::tempdir().unwrap();
    let db = DatabaseStore::new(dir.path().join("state"));
    let mut p = Project::new("p", "Private project").unwrap();
    p.add_task("task", "Private task").unwrap();
    p.register_agent(
        "provider",
        "Provider",
        AgentRole::Developer,
        AgentKind::Provider {
            name: "OpenAI".into(),
        },
    )
    .unwrap();
    let saved = db.save(&p, None).unwrap();
    let project_bytes = serde_json::to_vec(&saved).unwrap();
    let catalog = ProviderProfileStore::new(dir.path());
    let profile = catalog
        .register(0, "test-profile", ProviderKind::OpenAi, "Fixture profile")
        .unwrap();
    let receipt_dir = dir.path().join("receipts");
    fs::create_dir(&receipt_dir).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&receipt_dir, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let store = ProviderUsageReceiptStore::new(&receipt_dir);
    let mut digest = None;
    for (index, (status, expected, supplied_usage)) in [
        (
            OpenAiTextStatus::Completed,
            ReportedTextStatus::Completed,
            true,
        ),
        (
            OpenAiTextStatus::Completed,
            ReportedTextStatus::Completed,
            true,
        ),
        (
            OpenAiTextStatus::Incomplete,
            ReportedTextStatus::Incomplete,
            false,
        ),
        (
            OpenAiTextStatus::Rejected,
            ReportedTextStatus::Rejected,
            true,
        ),
        (OpenAiTextStatus::Unknown, ReportedTextStatus::Unknown, true),
    ]
    .into_iter()
    .enumerate()
    {
        // Fixture executes private one-shot mock transport from exact review;
        // it cannot be manufactured by deserializing a public receipt.
        let outcome = fixture_text_outcome(status, supplied_usage);
        let observed_usage = outcome.usage().map(|u| u.total_tokens());
        let d = outcome.review_digest().to_owned();
        if let Some(old) = &digest {
            assert_eq!(&d, old);
        } else {
            digest = Some(d);
        }
        let receipt = store.record(outcome).unwrap();
        assert_eq!(receipt.status(), expected);
        assert_eq!(receipt.sequence(), index as u64 + 1);
        assert_eq!(receipt.usage().map(|u| u.total_tokens()), observed_usage);
        if matches!(
            status,
            OpenAiTextStatus::Rejected | OpenAiTextStatus::Unknown
        ) {
            assert!(receipt.usage().is_none());
        }
        assert!(!format!("{receipt:?}").contains(receipt.review_digest()));
    }
    let reopened = ProviderUsageReceiptStore::new(&receipt_dir).list().unwrap();
    assert_eq!(reopened.len(), 5);
    assert_eq!(reopened[0].review_digest(), reopened[1].review_digest());
    assert_ne!(reopened[0].sequence(), reopened[1].sequence());
    let raw = fs::read_to_string(receipt_dir.join(".provider-usage.json")).unwrap();
    for marker in [
        "private prompt fixture",
        "fixture answer",
        "fixture-model",
        "fixture-only-not-real-key",
        "test-profile",
        "Fixture profile",
        "Private task",
        "Private project",
    ] {
        assert!(!raw.contains(marker));
    }
    assert_eq!(catalog.load().unwrap(), profile);
    let mut loaded = db.load("p").unwrap();
    assert_eq!(serde_json::to_vec(&loaded).unwrap(), project_bytes);
    assert_eq!(
        loaded.agents().agent("provider").unwrap().status(),
        AgentStatus::Disconnected
    );
    assert!(loaded.assign("task", "provider").is_err());
    assert!(crate::simulation::start(&mut loaded, "task", "provider").is_err());
    assert!(loaded.agents().assignee("task").is_none());
}

#[test]
fn persisted_receipt_status_tamper_cannot_restore_usage_or_make_a_new_receipt() {
    let dir = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    }
    let store = ProviderUsageReceiptStore::new(dir.path());
    store
        .record(fixture_text_outcome(OpenAiTextStatus::Rejected, false))
        .unwrap();
    let path = dir.path().join(".provider-usage.json");
    let original = fs::read(&path).unwrap();
    let mut tampered: serde_json::Value = serde_json::from_slice(&original).unwrap();
    tampered["receipts"][0]["usage"] = serde_json::json!({"input":0,"output":0,"total":0});
    let bytes = serde_json::to_vec(&tampered).unwrap();
    fs::write(&path, &bytes).unwrap();
    assert!(store.list().is_err());
    assert!(
        store
            .record(fixture_text_outcome(OpenAiTextStatus::Completed, true))
            .is_err()
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::write(&path, original).unwrap();
    let records = store.list().unwrap();
    assert_eq!(records[0].status(), ReportedTextStatus::Rejected);
    assert_eq!(records[0].usage(), None);
}
