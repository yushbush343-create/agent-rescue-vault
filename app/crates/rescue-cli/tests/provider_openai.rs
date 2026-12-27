use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    let cwd = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .current_dir(cwd.path())
        .env_remove("OPENAI_API_KEY")
        .args(args)
        .output()
        .unwrap();
    assert!(std::fs::read_dir(cwd.path()).unwrap().next().is_none());
    output
}

#[test]
fn probe_requires_exact_read_consent_without_opening_store_or_requesting() {
    for args in [
        vec!["probe-openai-models"],
        vec!["probe-openai-models", "--confirm-read", "unexpected"],
        vec!["probe-openai-models", "--key", "arg-secret-fixture"],
    ] {
        let output = run(&args);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let err = String::from_utf8(output.stderr).unwrap();
        assert!(err.contains("probe-openai-models --confirm-read"));
        assert!(!err.contains("arg-secret-fixture"));
    }
}

#[test]
#[cfg(not(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "windows", target_os = "macos")
)))]
fn unavailable_cli_refuses_provider_probe() {
    let output = run(&["probe-openai-models", "--confirm-read"]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("not enabled")
    );
}

#[test]
#[cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "windows", target_os = "macos")
))]
fn enabled_probe_refuses_missing_or_invalid_host_credential_without_network() {
    let missing = run(&["probe-openai-models", "--confirm-read"]);
    assert!(!missing.status.success());
    assert!(missing.stdout.is_empty());
    assert!(
        String::from_utf8(missing.stderr)
            .unwrap()
            .contains("OPENAI_API_KEY")
    );
    let invalid = Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .env("OPENAI_API_KEY", "invalid\nsecret-fixture")
        .args(["probe-openai-models", "--confirm-read"])
        .output()
        .unwrap();
    assert!(!invalid.status.success());
    assert!(invalid.stdout.is_empty());
    assert!(
        !String::from_utf8(invalid.stderr)
            .unwrap()
            .contains("secret-fixture")
    );
}

#[test]
fn ambient_credential_does_not_authorize_probe() {
    let output = Command::new(env!("CARGO_BIN_EXE_rescue-cli"))
        .env("OPENAI_API_KEY", "synthetic-cli-fixture-not-a-key")
        .arg("probe-openai-models")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let err = String::from_utf8(output.stderr).unwrap();
    assert!(err.contains("probe-openai-models --confirm-read"));
    assert!(!err.contains("synthetic-cli-fixture-not-a-key"));
}
