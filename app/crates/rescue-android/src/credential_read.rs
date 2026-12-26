//! One-shot credentialed Git read lifecycle for explicitly reviewed scopes.
//!
//! The registry holds only review metadata and typed observations. Credentials
//! move straight into the core transport and never enter controller state,
//! strings serialized for Java widgets, receipts, or the persistent database.
//! A cancelled in-flight operation keeps its slot until it finishes: it may
//! already have contacted the reviewed host, but cannot deliver a result.
//! This module is opt-in and is not itself a login or user interface.
use rescue_core::{
    git_authenticated_transport::{
        AuthenticatedGitNoteReview, AuthenticatedGitRefs, AuthenticatedGitSnapshot, GitAuthError,
        GitReadCredentials, authorize_github_note_fetch, authorize_github_ref_discovery,
        authorize_github_shallow_fetch, discover_authenticated_refs, fetch_authenticated_git_note,
        fetch_authenticated_shallow_snapshot,
    },
    git_note_review::GitNoteSelection,
    git_remote::public_github_endpoint,
};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, PartialEq, Eq)]
enum Purpose {
    Refs,
    Tree {
        branch: String,
        tip: String,
    },
    Note {
        branch: String,
        tip: String,
        path: String,
        blob: String,
    },
}

/// Reviewed non-secret target. Do not serialize or log private repository labels.
#[derive(Clone, PartialEq, Eq)]
pub struct ReadScope {
    owner: String,
    repo: String,
    purpose: Purpose,
}

fn label_has_token_shape(label: &str) -> bool {
    const PREFIXES: [&str; 6] = ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"];
    label.split('/').any(|part| {
        PREFIXES.iter().any(|prefix| {
            part.get(..prefix.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
        })
    })
}

impl ReadScope {
    pub fn refs(owner: &str, repo: &str) -> Option<Self> {
        if label_has_token_shape(owner) || label_has_token_shape(repo) {
            return None;
        }
        public_github_endpoint(owner, repo).ok()?;
        Some(Self {
            owner: owner.into(),
            repo: repo.into(),
            purpose: Purpose::Refs,
        })
    }

    pub fn tree(owner: &str, repo: &str, branch: &str, tip: &str) -> Option<Self> {
        let mut scope = Self::refs(owner, repo)?;
        // This is early shape validation, not authoritative Git ref syntax;
        // core authorization validates the exact ref and credential again.
        if branch.is_empty()
            || branch.len() > 245
            || !branch.is_ascii()
            || branch.bytes().any(|b| b.is_ascii_control() || b == b' ')
            || label_has_token_shape(branch)
            || tip.len() != 40
            || tip.bytes().all(|b| b == b'0')
            || !tip
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        scope.purpose = Purpose::Tree {
            branch: branch.into(),
            tip: tip.into(),
        };
        Some(scope)
    }
    pub fn note(
        owner: &str,
        repo: &str,
        branch: &str,
        tip: &str,
        path: &str,
        blob: &str,
    ) -> Option<Self> {
        let mut scope = Self::tree(owner, repo, branch, tip)?;
        rescue_core::memory_library::validate_source_path(path).ok()?;
        if label_has_token_shape(path)
            || blob.len() != 40
            || blob.bytes().all(|b| b == b'0')
            || !blob
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        scope.purpose = Purpose::Note {
            branch: branch.into(),
            tip: tip.into(),
            path: path.into(),
            blob: blob.into(),
        };
        Some(scope)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ReadToken {
    session: u64,
    request: u64,
}

impl ReadToken {
    pub fn new(session: u64, request: u64) -> Option<Self> {
        (session > 0 && request > 0).then_some(Self { session, request })
    }
}

pub enum ReadObservation {
    Refs(AuthenticatedGitRefs),
    Tree(AuthenticatedGitSnapshot),
    Note(AuthenticatedGitNoteReview),
}

pub type ReadOutcome = Result<ReadObservation, GitAuthError>;

/// Consume the dedicated JNI byte-array copies without accepting a generic
/// serialized action or retaining plaintext in controller state. Wipe these
/// owned Rust buffers on every exit; Java must wipe its original arrays.
/// Third-party JVM, keyboard, TLS and allocator copies are not covered.
pub fn credentials_from_bytes(
    username: Vec<u8>,
    token: Vec<u8>,
) -> Result<GitReadCredentials, GitAuthError> {
    let username = zeroize::Zeroizing::new(username);
    let token = zeroize::Zeroizing::new(token);
    if username.len() > 39 || token.len() > 512 {
        return Err(GitAuthError::InvalidCredential);
    }
    let username =
        std::str::from_utf8(username.as_slice()).map_err(|_| GitAuthError::InvalidCredential)?;
    let token =
        std::str::from_utf8(token.as_slice()).map_err(|_| GitAuthError::InvalidCredential)?;
    GitReadCredentials::new(username, token.to_owned())
}

/// Non-cloneable authority to execute one registered request. Only the
/// registry creates it, and only after exact scope and token matching.
pub struct ReadTicket {
    registry_id: u64,
    token: ReadToken,
    scope: ReadScope,
}

pub struct ReadCompletion {
    registry_id: u64,
    token: ReadToken,
    scope: ReadScope,
    outcome: ReadOutcome,
}

impl ReadTicket {
    /// Call only after the user explicitly submits masked credentials.
    /// Core uses fixed TLS GitHub endpoints, zeroized owned credentials,
    /// disabled wire logging and bounded no-retry read transport.
    pub fn execute(self, credentials: GitReadCredentials) -> ReadCompletion {
        let outcome = match &self.scope.purpose {
            Purpose::Refs => {
                authorize_github_ref_discovery(&self.scope.owner, &self.scope.repo, credentials)
                    .and_then(discover_authenticated_refs)
                    .map(ReadObservation::Refs)
            }
            Purpose::Tree { branch, tip } => authorize_github_shallow_fetch(
                &self.scope.owner,
                &self.scope.repo,
                branch,
                tip,
                credentials,
            )
            .and_then(fetch_authenticated_shallow_snapshot)
            .map(ReadObservation::Tree),
            Purpose::Note {
                branch,
                tip,
                path,
                blob,
            } => authorize_github_note_fetch(
                GitNoteSelection {
                    owner: &self.scope.owner,
                    repo: &self.scope.repo,
                    branch,
                    commit_id: tip,
                    path,
                    blob_id: blob,
                },
                credentials,
            )
            .and_then(fetch_authenticated_git_note)
            .map(ReadObservation::Note),
        };
        self.finish_with(outcome)
    }

    /// Complete a started ticket when the dedicated native credential copy
    /// cannot be validated. No request is made; the caller still finalizes
    /// the exact slot rather than leaving a permanently occupied worker.
    pub fn reject_credentials(self) -> ReadCompletion {
        self.finish_with(Err(GitAuthError::InvalidCredential))
    }

    fn finish_with(self, outcome: ReadOutcome) -> ReadCompletion {
        ReadCompletion {
            registry_id: self.registry_id,
            token: self.token,
            scope: self.scope,
            outcome,
        }
    }
}

enum Phase {
    Pending,
    Running { cancelled: bool },
    Ready(Box<ReadOutcome>),
}

struct Slot {
    token: ReadToken,
    scope: ReadScope,
    phase: Phase,
}

/// Process-scoped, externally mutex-protected single-slot lifecycle.
/// Monotone session/request IDs are controlled by the native controller.
/// A stale callback cannot clear, replace or consume the current slot.
pub struct CredentialReadRegistry {
    instance: u64,
    last: Option<ReadToken>,
    slot: Option<Slot>,
}

static NEXT_REGISTRY_ID: AtomicU64 = AtomicU64::new(1);

impl Default for CredentialReadRegistry {
    fn default() -> Self {
        // Unique process-local identity, even if callers accidentally create
        // two registries. Exhaustion is unreachable in an app lifetime; fail
        // closed rather than wrapping and reusing an authority identifier.
        let mut instance = NEXT_REGISTRY_ID.load(Ordering::Relaxed);
        loop {
            let next = instance
                .checked_add(1)
                .expect("credential registry identity exhausted");
            match NEXT_REGISTRY_ID.compare_exchange_weak(
                instance,
                next,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(current) => instance = current,
            }
        }
        Self {
            instance,
            last: None,
            slot: None,
        }
    }
}

impl CredentialReadRegistry {
    pub fn register(&mut self, token: ReadToken, scope: ReadScope) -> bool {
        if self.slot.is_some()
            || self.last.is_some_and(|last| {
                token.session < last.session
                    || (token.session == last.session && token.request <= last.request)
            })
        {
            return false;
        }
        self.last = Some(token);
        self.slot = Some(Slot {
            token,
            scope,
            phase: Phase::Pending,
        });
        true
    }

    pub fn start(&mut self, token: ReadToken, scope: &ReadScope) -> Option<ReadTicket> {
        let slot = self.slot.as_mut()?;
        if slot.token != token || &slot.scope != scope || !matches!(slot.phase, Phase::Pending) {
            return None;
        }
        slot.phase = Phase::Running { cancelled: false };
        Some(ReadTicket {
            registry_id: self.instance,
            token,
            scope: slot.scope.clone(),
        })
    }

    pub fn finish(&mut self, completion: ReadCompletion) -> bool {
        let Some(slot) = self.slot.as_mut() else {
            return false;
        };
        if completion.registry_id != self.instance
            || slot.token != completion.token
            || slot.scope != completion.scope
        {
            return false;
        }
        match slot.phase {
            Phase::Running { cancelled: false } => {
                slot.phase = Phase::Ready(Box::new(completion.outcome));
                true
            }
            Phase::Running { cancelled: true } => {
                self.slot = None;
                false
            }
            _ => false,
        }
    }

    pub fn take(&mut self, token: ReadToken) -> Option<ReadOutcome> {
        let slot = self.slot.as_ref()?;
        if slot.token != token || !matches!(slot.phase, Phase::Ready(_)) {
            return None;
        }
        let Phase::Ready(outcome) = self.slot.take()?.phase else {
            return None;
        };
        Some(*outcome)
    }

    pub fn cancel(&mut self, token: ReadToken) -> bool {
        let Some(slot) = self.slot.as_mut() else {
            return false;
        };
        if slot.token != token {
            return false;
        }
        match &mut slot.phase {
            Phase::Running { cancelled } => *cancelled = true,
            _ => self.slot = None,
        }
        true
    }

    pub fn busy(&self) -> bool {
        self.slot.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn id(s: u64, r: u64) -> ReadToken {
        ReadToken::new(s, r).unwrap()
    }
    fn scope() -> ReadScope {
        ReadScope::refs("example", "notes").unwrap()
    }
    fn err(ticket: ReadTicket) -> ReadCompletion {
        ticket.finish_with(Err(GitAuthError::Unauthorized))
    }

    #[test]
    fn selected_note_scope_is_disjoint_from_tree_and_binds_exact_path_blob() {
        let tip = "a".repeat(40);
        let blob = "b".repeat(40);
        let scope = ReadScope::note("example", "notes", "main", &tip, "Notes/A.md", &blob).unwrap();
        let mut registry = CredentialReadRegistry::default();
        assert!(registry.register(id(1, 1), scope.clone()));
        assert!(
            registry
                .start(
                    id(1, 1),
                    &ReadScope::tree("example", "notes", "main", &tip).unwrap()
                )
                .is_none()
        );
        assert!(
            registry
                .start(
                    id(1, 1),
                    &ReadScope::note("example", "notes", "main", &tip, "Notes/B.md", &blob)
                        .unwrap()
                )
                .is_none()
        );
        assert!(
            registry
                .start(
                    id(1, 1),
                    &ReadScope::note("example", "notes", "main", &tip, "Notes/A.md", &tip).unwrap()
                )
                .is_none()
        );
        assert!(ReadScope::note("example", "notes", "main", &tip, "../A.md", &blob).is_none());
        assert!(
            ReadScope::note("example", "notes", "main", &tip, "ghp_fixture/A.md", &blob).is_none()
        );
        let ticket = registry.start(id(1, 1), &scope).unwrap();
        assert!(registry.cancel(id(1, 1)));
        assert!(!registry.register(id(1, 2), scope.clone()));
        assert!(!registry.finish(ticket.reject_credentials()));
        assert!(registry.take(id(1, 1)).is_none());
        assert!(registry.register(id(1, 2), scope));
    }

    #[test]
    fn scope_and_token_are_exact_one_shot_and_monotone() {
        let mut registry = CredentialReadRegistry::default();
        assert!(registry.register(id(1, 1), scope()));
        assert!(!registry.register(id(1, 2), scope()));
        assert!(
            registry
                .start(id(1, 1), &ReadScope::refs("example", "other").unwrap())
                .is_none()
        );
        assert!(registry.start(id(1, 2), &scope()).is_none());
        let ticket = registry.start(id(1, 1), &scope()).unwrap();
        assert!(registry.start(id(1, 1), &scope()).is_none());
        assert!(registry.finish(err(ticket)));
        assert!(registry.take(id(1, 2)).is_none());
        assert!(matches!(
            registry.take(id(1, 1)),
            Some(Err(GitAuthError::Unauthorized))
        ));
        assert!(registry.take(id(1, 1)).is_none());
        assert!(!registry.register(id(1, 1), scope()));
        assert!(registry.register(id(1, 2), scope()));
        assert!(registry.cancel(id(1, 2)));
        assert!(registry.register(id(2, 1), scope()));
        assert!(!registry.cancel(id(1, 2)));
    }

    #[test]
    fn cancelled_running_request_blocks_replacement_until_worker_finishes() {
        let mut registry = CredentialReadRegistry::default();
        assert!(registry.register(id(5, 9), scope()));
        let ticket = registry.start(id(5, 9), &scope()).unwrap();
        assert!(registry.cancel(id(5, 9)));
        assert!(registry.busy());
        assert!(!registry.register(id(6, 1), scope()));
        assert!(!registry.finish(err(ticket)));
        assert!(!registry.busy());
        assert!(registry.take(id(5, 9)).is_none());
        assert!(!registry.register(id(5, 9), scope()));
        assert!(registry.register(id(6, 1), scope()));
    }

    #[test]
    fn cancel_pending_or_ready_cannot_be_replayed() {
        let mut registry = CredentialReadRegistry::default();
        assert!(registry.register(id(1, 1), scope()));
        assert!(registry.cancel(id(1, 1)));
        assert!(registry.start(id(1, 1), &scope()).is_none());
        assert!(!registry.register(id(1, 1), scope()));
        assert!(registry.register(id(1, 2), scope()));
        let ticket = registry.start(id(1, 2), &scope()).unwrap();
        assert!(registry.finish(err(ticket)));
        assert!(registry.cancel(id(1, 2)));
        assert!(registry.take(id(1, 2)).is_none());
        assert!(!registry.register(id(1, 2), scope()));
    }

    #[test]
    fn byte_bridge_rejects_invalid_or_oversize_credentials_before_transport() {
        assert!(matches!(
            credentials_from_bytes(vec![0xff], b"fixture".to_vec()),
            Err(GitAuthError::InvalidCredential)
        ));
        assert!(matches!(
            credentials_from_bytes(b"user".to_vec(), vec![b'a'; 513]),
            Err(GitAuthError::InvalidCredential)
        ));
        let credentials =
            credentials_from_bytes(b"user".to_vec(), b"same_fixture".to_vec()).unwrap();
        let mut registry = CredentialReadRegistry::default();
        let target = ReadScope::refs("example", "same_fixture").unwrap();
        assert!(registry.register(id(1, 1), target.clone()));
        let ticket = registry.start(id(1, 1), &target).unwrap();
        let completion = ticket.execute(credentials);
        assert!(registry.finish(completion));
        assert!(matches!(
            registry.take(id(1, 1)),
            Some(Err(GitAuthError::InvalidScope))
        ));
    }

    #[test]
    fn completion_from_distinct_registry_cannot_replace_matching_slot() {
        let mut first = CredentialReadRegistry::default();
        let mut second = CredentialReadRegistry::default();
        assert!(first.register(id(1, 1), scope()));
        assert!(second.register(id(1, 1), scope()));
        let ticket_a = first.start(id(1, 1), &scope()).unwrap();
        let ticket_b = second.start(id(1, 1), &scope()).unwrap();
        assert!(!second.finish(err(ticket_a)));
        assert!(second.busy());
        assert!(second.take(id(1, 1)).is_none());
        assert!(second.finish(err(ticket_b)));
        assert!(matches!(
            second.take(id(1, 1)),
            Some(Err(GitAuthError::Unauthorized))
        ));
    }

    #[test]
    fn invalid_credential_completion_releases_slot() {
        let mut registry = CredentialReadRegistry::default();
        assert!(registry.register(id(1, 1), scope()));
        let ticket = registry.start(id(1, 1), &scope()).unwrap();
        assert!(registry.finish(ticket.reject_credentials()));
        assert!(matches!(
            registry.take(id(1, 1)),
            Some(Err(GitAuthError::InvalidCredential))
        ));
        assert!(registry.register(id(1, 2), scope()));
    }

    #[test]
    fn reject_secret_shaped_scope_and_bad_token_without_network() {
        assert!(ReadToken::new(0, 1).is_none());
        assert!(ReadToken::new(1, 0).is_none());
        assert!(ReadScope::refs("GHp_fixture", "notes").is_none());
        assert!(ReadScope::refs("example", "github_pat_fixture").is_none());
        assert!(ReadScope::tree("example", "notes", "refs/gho_fixture", &"a".repeat(40)).is_none());
        assert!(ReadScope::tree("example", "notes", "main", &"0".repeat(40)).is_none());
        assert!(ReadScope::tree("example", "notes", "main", &"a".repeat(40)).is_some());
        assert!(ReadScope::refs("https://github.com", "notes").is_none());
    }
}
