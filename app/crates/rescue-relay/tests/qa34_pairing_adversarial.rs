#![cfg(all(
    feature = "provider-openai-host",
    any(target_os = "linux", target_os = "macos")
))]
use rescue_core::{relay_https_client::RelayEnrollmentConfig, relay_pairing_protocol::PairingCode};
use rescue_relay::{OperatorTlsRelay, ServeOutcome};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use std::{fs, os::unix::fs::PermissionsExt, time::Duration};

const CA: &[u8] = include_bytes!("fixtures/tls/fixture-ca.der");
const CERT: &[u8] = include_bytes!("fixtures/tls/fixture-server.der");
const KEY: &[u8] = include_bytes!("fixtures/tls/fixture-server-key.der");

#[test]
fn actual_tls_wrong_project_burns_code_without_history_then_fresh_operator_pairing_works() {
    let root = tempfile::tempdir().unwrap();
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let operator = OperatorTlsRelay::bind(
        root.path(),
        CA,
        vec![CertificateDer::from(CERT.to_vec())],
        PrivatePkcs8KeyDer::from(KEY.to_vec()).into(),
    )
    .unwrap();
    assert!(operator.local_addr().unwrap().ip().is_loopback());
    let project = "trusted-local-project";
    let (code, _) = operator
        .issue_pairing(project, operator.endpoint_digest(), Duration::from_secs(60))
        .unwrap()
        .into_parts();
    let transfer = code.into_transfer();
    let confirm = |project_id: &str, raw: &str, n: u64| {
        // Simulate an untrusted local claimant who asserts a different
        // project during client review. Server trust is independent.
        let review = RelayEnrollmentConfig::prepare(
            operator.local_addr().unwrap(),
            "127.0.0.1",
            CA,
            project_id,
        )
        .unwrap()
        .review(operator.endpoint_digest(), project_id)
        .unwrap()
        .prepare_pairing(
            &format!("{n:032x}"),
            PairingCode::from_transfer(raw.to_owned()).unwrap(),
            Duration::from_secs(30),
        )
        .unwrap();
        let digest = review.digest().to_owned();
        review.confirm(&digest).unwrap()
    };
    for (n, claim) in ["other-project", "other-project", "other-project", project]
        .into_iter()
        .enumerate()
    {
        let grant = confirm(claim, transfer.as_str(), (n + 1) as u64);
        std::thread::scope(|scope| {
            let server = scope.spawn(|| operator.serve_once().unwrap());
            assert!(grant.send().is_err());
            let denied = server.join().unwrap();
            assert_eq!(denied.outcome(), ServeOutcome::Rejected);
            assert!(denied.into_revocation().is_none());
        });
    }
    // Exactly the trusted issue, not any of the four unauthorized wire calls.
    assert_eq!(operator.enrollment_history().unwrap().len(), 1);
    let (fresh, _) = operator
        .issue_pairing(project, operator.endpoint_digest(), Duration::from_secs(60))
        .unwrap()
        .into_parts();
    let fresh = fresh.into_transfer();
    let grant = confirm(project, fresh.as_str(), 5);
    let revoke = std::thread::scope(|scope| {
        let server = scope.spawn(|| operator.serve_once().unwrap());
        let session = grant.send().unwrap();
        assert_eq!(session.project_id(), project);
        let result = server.join().unwrap();
        assert_eq!(result.outcome(), ServeOutcome::Handled);
        result.into_revocation().unwrap()
    });
    assert_eq!(operator.enrollment_history().unwrap().len(), 3);
    operator.revoke_session(revoke).unwrap();
    assert_eq!(operator.enrollment_history().unwrap().len(), 4);
    let history = fs::read(root.path().join(".relay-enrollments.json")).unwrap();
    for secret in [
        project,
        transfer.as_str(),
        fresh.as_str(),
        operator.endpoint_digest(),
    ] {
        assert!(
            !history
                .windows(secret.len())
                .any(|part| part == secret.as_bytes())
        );
    }
}
