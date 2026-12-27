use std::process::Command;

#[test]
fn demo_rejects_missing_or_extra_arguments_without_echo() {
    let bin = env!("CARGO_BIN_EXE_rescue-relay");
    for args in [vec![], vec!["demo", "private-path-fixture"]] {
        let result = Command::new(bin).args(args).output().unwrap();
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        let err = String::from_utf8(result.stderr).unwrap();
        assert!(err.contains("rescue-relay demo"));
        assert!(!err.contains("private-path-fixture"));
    }
}

#[test]
#[cfg(not(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
)))]
fn default_demo_is_disabled() {
    let result = Command::new(env!("CARGO_BIN_EXE_rescue-relay"))
        .arg("demo")
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(
        String::from_utf8(result.stderr)
            .unwrap()
            .contains("not enabled")
    );
}

#[test]
#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
fn enabled_demo_executes_only_mock_and_removes_private_fixture() {
    let dir = tempfile::tempdir().unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_rescue-relay"))
        .current_dir(dir.path())
        .env("TMPDIR", dir.path())
        .env("OPENAI_API_KEY", "synthetic-invalid\nsecret-fixture")
        .env("OPENAI_BASE_URL", "synthetic-invalid-fixture")
        .arg("demo")
        .output()
        .unwrap();
    assert!(result.status.success(), "demo failed");
    assert!(result.stderr.is_empty());
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains("Mock-only local demo"));
    assert!(text.contains("Catalog responses: 1"));
    assert!(text.contains("Text previews: 1"));
    assert!(text.contains("Mock text completions: 1"));
    assert!(text.contains("Rejected confirmations/replays: 3"));
    assert!(text.contains("Durable mock attempts verified: 2"));
    assert!(text.contains("Temporary fixture removed"));
    assert!(text.contains("No live provider"));
    for forbidden in [
        "secret-fixture",
        "fixture prompt",
        "fixture-model",
        "127.0.0.1:",
        "Bearer ",
        dir.path().to_str().unwrap(),
    ] {
        assert!(!text.contains(forbidden));
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
