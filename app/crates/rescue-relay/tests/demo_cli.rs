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

#[test]
#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
fn pairing_cli_prints_counts_only_and_requires_exact_synthetic_certificates() {
    use std::path::Path;
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tls");
    let work = tempfile::tempdir().unwrap();
    let run = |ca: &str| {
        Command::new(env!("CARGO_BIN_EXE_rescue-relay"))
            .current_dir(work.path())
            .env("TMPDIR", work.path())
            .env("OPENAI_API_KEY", "synthetic-invalid-secret-fixture")
            .arg("demo-pairing-tls")
            .arg("--test-ca-der")
            .arg(fixtures.join(ca))
            .arg("--test-cert-der")
            .arg(fixtures.join("fixture-server.der"))
            .arg("--test-key-der")
            .arg(fixtures.join("fixture-server-key.der"))
            .output()
            .unwrap()
    };
    let accepted = run("fixture-ca.der");
    assert!(accepted.status.success());
    assert!(accepted.stderr.is_empty());
    let stdout = String::from_utf8(accepted.stdout).unwrap();
    for expected in [
        "Pairing responses: 2",
        "Mock catalog responses: 1",
        "Rejected requests: 2",
        "Observed local enrollment actions: 6",
        "No live provider",
    ] {
        assert!(stdout.contains(expected));
    }
    for forbidden in [
        "Bearer ",
        "fixture-project",
        "127.0.0.1:",
        "synthetic-invalid-secret-fixture",
        work.path().to_str().unwrap(),
    ] {
        assert!(!stdout.contains(forbidden));
    }
    let rejected = run("fixture-unrelated-ca.der");
    assert!(!rejected.status.success());
    assert!(rejected.stdout.is_empty());
    assert!(
        String::from_utf8(rejected.stderr)
            .unwrap()
            .contains("requires exact synthetic DER")
    );
    assert_eq!(std::fs::read_dir(work.path()).unwrap().count(), 0);
}

#[test]
#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
fn provisioning_cli_fixture_exports_and_reimports_then_removes_private_state() {
    use std::path::Path;
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tls");
    let work = tempfile::tempdir().unwrap();
    let run = |ca: &str| {
        Command::new(env!("CARGO_BIN_EXE_rescue-relay"))
            .current_dir(work.path())
            .env("TMPDIR", work.path())
            .env("OPENAI_API_KEY", "synthetic-ignored-secret")
            .arg("demo-provisioning-tls")
            .arg("--test-ca-der")
            .arg(fixtures.join(ca))
            .arg("--test-cert-der")
            .arg(fixtures.join("fixture-server.der"))
            .arg("--test-key-der")
            .arg(fixtures.join("fixture-server-key.der"))
            .output()
            .unwrap()
    };
    let result = run("fixture-ca.der");
    assert!(result.status.success());
    assert!(result.stderr.is_empty());
    let text = String::from_utf8(result.stdout).unwrap();
    for expected in [
        "Exported metadata bytes:",
        "Pairing responses: 1",
        "Mock catalog responses: 1",
        "Native review denials: 8",
        "Spent code replay denied: true",
        "Local revocation audited: true",
        "Temporary fixture removed",
        "No live provider",
    ] {
        assert!(text.contains(expected));
    }
    for forbidden in [
        "Bearer ",
        "fixture-project",
        "127.0.0.1:",
        "synthetic-ignored-secret",
        work.path().to_str().unwrap(),
    ] {
        assert!(!text.contains(forbidden));
    }
    assert_eq!(std::fs::read_dir(work.path()).unwrap().count(), 0);
    let rejected = run("fixture-unrelated-ca.der");
    assert!(!rejected.status.success());
    assert!(rejected.stdout.is_empty());
    assert_eq!(std::fs::read_dir(work.path()).unwrap().count(), 0);
}
