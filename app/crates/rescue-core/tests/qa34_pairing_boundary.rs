//! Cross-module regression: actual issued local capabilities, not fabricated
//! packet or history authority. No network or provider credentials.
#![cfg(all(
    feature = "provider-openai-host",
    feature = "relay-pairing",
    any(target_os = "linux", target_os = "macos")
))]

use rescue_core::{
    relay_enrollment_journal::{EnrollmentAction, EnrollmentObservation, RelayEnrollmentJournal},
    relay_pairing::RelayPairingRegistry,
    relay_pairing_protocol::{PairingCode, PairingRequest},
    relay_session::{RelayBearer, RelayScope, RelaySessionRegistry},
};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    sync::{Arc, Barrier},
    time::Duration,
};

#[test]
fn concurrent_journal_redemption_preserves_one_catalog_authority_and_no_secret_history() {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let journal = RelayEnrollmentJournal::open(dir.path()).unwrap();
    let sessions = Arc::new(RelaySessionRegistry::new().unwrap());
    let backend = "e".repeat(64);
    let project = "synthetic-project-scope";
    let registry = RelayPairingRegistry::new(&backend, sessions.clone()).unwrap();
    let (code, _) = journal
        .issue(&registry, project, &backend, Duration::from_secs(30))
        .unwrap()
        .into_parts();
    let transfer = code.into_transfer();
    let gate = Barrier::new(8);
    let mut winners = std::thread::scope(|scope| {
        let jobs = (1..=8)
            .map(|n| {
                let request = PairingRequest::new(
                    project,
                    &format!("{n:032x}"),
                    &backend,
                    PairingCode::from_transfer(transfer.as_str().to_owned()).unwrap(),
                )
                .unwrap();
                let gate = &gate;
                let journal = &journal;
                let registry = &registry;
                scope.spawn(move || {
                    gate.wait();
                    journal.redeem(registry, request).ok()
                })
            })
            .collect::<Vec<_>>();
        jobs.into_iter()
            .filter_map(|job| job.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(winners.len(), 1);
    let bearer = winners.pop().unwrap().into_bearer();
    assert!(
        sessions
            .validate_scope(&bearer, project, RelayScope::CatalogRead)
            .is_ok()
    );
    assert!(
        sessions
            .validate_scope(&bearer, project, RelayScope::TextApproval)
            .is_err()
    );
    assert!(
        sessions
            .validate_scope(&bearer, "other-project", RelayScope::CatalogRead)
            .is_err()
    );
    let header = bearer.into_header();
    let raw = header.as_str().strip_prefix("Bearer ").unwrap();
    let history = fs::read(dir.path().join(".relay-enrollments.json")).unwrap();
    for secret in [
        project,
        backend.as_str(),
        transfer.as_str(),
        raw,
        header.as_str(),
    ] {
        assert!(
            !history
                .windows(secret.len())
                .any(|window| window == secret.as_bytes())
        );
    }
    let rows = journal.list().unwrap();
    assert_eq!(
        rows.iter()
            .filter(|r| r.action() == EnrollmentAction::Redeem
                && r.observation() != EnrollmentObservation::Uncertain)
            .count(),
        1
    );
    let replay = PairingRequest::new(
        project,
        "11111111111111111111111111111111",
        &backend,
        PairingCode::from_transfer(transfer.as_str().to_owned()).unwrap(),
    )
    .unwrap();
    assert!(journal.redeem(&registry, replay).is_err());
    let restarted = RelaySessionRegistry::new().unwrap();
    assert!(
        restarted
            .validate_scope(
                &RelayBearer::from_header(header.as_str()).unwrap(),
                project,
                RelayScope::CatalogRead
            )
            .is_err()
    );
}
