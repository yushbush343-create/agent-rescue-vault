#![cfg(feature = "authenticated-git")]
use rescue_core::git_authenticated_transport::{
    GitReadCredentials, authorize_github_ref_discovery, authorize_github_shallow_fetch,
};
fn credential() -> GitReadCredentials {
    GitReadCredentials::new("fixture-user", "test_fixture_only_1234".into()).unwrap()
}
#[test]
fn credential_like_labels_and_exact_token_are_rejected_before_any_auth_request() {
    let oid = "a".repeat(40);
    for bad in [
        "ghp_fixture_only",
        "github_pat_fixture_only",
        "GHP_fixture_only",
        "test_fixture_only_1234",
    ] {
        assert!(authorize_github_ref_discovery("owner", bad, credential()).is_err());
        assert!(authorize_github_ref_discovery(bad, "repo", credential()).is_err());
        assert!(authorize_github_shallow_fetch("owner", "repo", bad, &oid, credential()).is_err());
        let branch = format!("feature/{bad}/notes");
        let err = authorize_github_shallow_fetch("owner", "repo", &branch, &oid, credential())
            .err()
            .expect("credential-like branch rejected")
            .to_string();
        assert!(!err.contains(bad));
    }
}
