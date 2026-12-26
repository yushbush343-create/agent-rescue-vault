//! Independent public API lifecycle tests. No live credentials or network.
#![cfg(feature = "authenticated-git")]
use rescue_android::credential_read::{CredentialReadRegistry, ReadScope, ReadToken};
use rescue_core::git_authenticated_transport::GitAuthError;

fn token(session: u64, request: u64) -> ReadToken {
    ReadToken::new(session, request).unwrap()
}

#[test]
fn stale_activity_cannot_cancel_or_take_new_tree_slot_and_scope_is_exact() {
    let refs = ReadScope::refs("fixture", "vault").unwrap();
    let mut gate = CredentialReadRegistry::default();
    assert!(gate.register(token(1, 19), refs.clone()));
    let old = gate.start(token(1, 19), &refs).unwrap();
    assert!(gate.cancel(token(1, 19)));
    assert!(!gate.register(token(2, 1), refs.clone()));
    assert!(!gate.finish(old.reject_credentials()));
    let tip = "a".repeat(40);
    let new = ReadScope::tree("fixture", "vault", "docs/main", &tip).unwrap();
    assert!(gate.register(token(2, 1), new.clone()));
    assert!(!gate.register(token(1, 20), refs.clone()));
    assert!(!gate.cancel(token(1, 19)));
    assert!(gate.take(token(1, 19)).is_none());
    assert!(gate.start(token(2, 1), &refs).is_none());
    for altered in [
        ReadScope::tree("fixture", "Vault", "docs/main", &tip).unwrap(),
        ReadScope::tree("fixture", "vault", "Docs/main", &tip).unwrap(),
        ReadScope::tree("fixture", "vault", "docs/main", &"b".repeat(40)).unwrap(),
    ] {
        assert!(gate.start(token(2, 1), &altered).is_none());
    }
    let ticket = gate.start(token(2, 1), &new).unwrap();
    assert!(gate.finish(ticket.reject_credentials()));
    assert!(!gate.cancel(token(1, 19)));
    assert!(gate.take(token(1, 19)).is_none());
    assert!(matches!(
        gate.take(token(2, 1)),
        Some(Err(GitAuthError::InvalidCredential))
    ));
    assert!(!gate.busy());
    assert!(!gate.register(token(1, u64::MAX), refs.clone()));
    assert!(!gate.register(token(2, 1), refs));
}
