#![cfg(all(
    feature = "provider-openai-host",
    unix,
    any(target_os = "linux", target_os = "macos")
))]
use rescue_relay::{TlsMockSummary, exercise_tls_mock_fixture};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use std::{os::unix::fs::PermissionsExt, path::Path, process::Command};
const CA: &[u8] = include_bytes!("fixtures/tls/fixture-ca.der");
const SERVER: &[u8] = include_bytes!("fixtures/tls/fixture-server.der");
const KEY: &[u8] = include_bytes!("fixtures/tls/fixture-server-key.der");
fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/tls")
        .join(name)
}
#[test]
fn reviewed_https_client_and_server_mock_workflow_with_restart() {
    let root = tempfile::tempdir().unwrap();
    std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let summary = exercise_tls_mock_fixture(
        root.path(),
        CA,
        CertificateDer::from(SERVER.to_vec()),
        PrivatePkcs8KeyDer::from(KEY.to_vec()).into(),
    )
    .unwrap();
    assert_eq!(
        summary,
        TlsMockSummary {
            catalog_responses: 1,
            previews: 1,
            mock_completions: 1,
            rejected_requests: 5,
            durable_mock_attempts: 2
        }
    );
    for entry in std::fs::read_dir(root.path()).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        for marker in [
            "Synthetic exact TLS fixture prompt",
            "fixture-model",
            "tls-fixture-project",
            "Bearer ",
        ] {
            assert!(
                !bytes
                    .windows(marker.len())
                    .any(|slice| slice == marker.as_bytes())
            );
        }
    }
}
#[test]
fn explicit_fixture_tls_demo_prints_counts_only_and_cleans_up() {
    let output = Command::new(env!("CARGO_BIN_EXE_rescue-relay"))
        .arg("demo-tls")
        .arg("--test-ca-der")
        .arg(fixture("fixture-ca.der"))
        .arg("--test-cert-der")
        .arg(fixture("fixture-server.der"))
        .arg("--test-key-der")
        .arg(fixture("fixture-server-key.der"))
        .env_remove("OPENAI_API_KEY")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("Reviewed HTTPS numeric-loopback mock-only demo"));
    assert!(text.contains("Catalog responses: 1"));
    assert!(text.contains("Exact text previews: 1"));
    assert!(text.contains("Mock text completions: 1"));
    assert!(text.contains("Rejected requests: 5"));
    assert!(text.contains("Durable mock attempts verified: 2"));
    assert!(text.contains("Temporary fixture removed"));
    for marker in [
        "Synthetic exact TLS fixture prompt",
        "fixture-model",
        "tls-fixture-project",
        "Bearer ",
        "127.0.0.1:",
        "fixture-server-key.der",
    ] {
        assert!(!text.contains(marker));
    }
    let bad = Command::new(env!("CARGO_BIN_EXE_rescue-relay"))
        .args(["demo-tls", "--test-ca-der", "private-synthetic-marker"])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(!String::from_utf8_lossy(&bad.stderr).contains("private-synthetic-marker"));
}

#[test]
fn tls_cli_rejects_non_fixture_der_before_runtime_setup_without_echo() {
    // Valid synthetic but unrelated CA DER is intentionally not the exact
    // approved demo fixture. No external endpoint or alternate trust path.
    for (ca, cert, key) in [
        (
            "fixture-unrelated-ca.der",
            "fixture-server.der",
            "fixture-server-key.der",
        ),
        (
            "fixture-ca.der",
            "fixture-unrelated-ca.der",
            "fixture-server-key.der",
        ),
        (
            "fixture-ca.der",
            "fixture-server.der",
            "fixture-unrelated-ca.der",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_rescue-relay"))
            .arg("demo-tls")
            .arg("--test-ca-der")
            .arg(fixture(ca))
            .arg("--test-cert-der")
            .arg(fixture(cert))
            .arg("--test-key-der")
            .arg(fixture(key))
            .env_remove("OPENAI_API_KEY")
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "TLS mock CLI requires exact synthetic DER fixtures\n"
        );
    }
}
