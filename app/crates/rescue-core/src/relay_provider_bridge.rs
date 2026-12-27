//! Host-only bridge preparation for an independently reviewed provider call.
//! Explicit host-only paid execution is gated by separate exact cost consent.
//! No public RPC/HTTP route, environment key discovery or automatic send.
//! Wire confirmation, catalog/mock results and registration grant no paid
//! authority. The process-local policy reserves conservative request/output
//! caps, not billing or token measurements; it does not track account-wide
//! spend or promise a monetary ceiling. No automatic reset, retry or fallback.
use crate::{
    provider_openai_host::{
        AuthorizedOpenAiText, MAX_OPENAI_INPUT_BYTES, MAX_OPENAI_OUTPUT_TOKENS,
        MIN_OPENAI_OUTPUT_TOKENS, OpenAiHostCredential, OpenAiTextReview,
    },
    relay_attempt_journal::{
        ProviderDispatchObservation, RelayAttempt, RelayAttemptJournal, RelayDispatchAuthorization,
    },
    relay_protocol::{RelayTextConfirmation, RelayTextPreview},
    relay_session::{RelayBearer, RelayScope, RelaySessionBinding, RelaySessionRegistry},
};
use std::{path::Path, sync::Mutex, time::Instant};
use thiserror::Error;

const MAX_REQUESTS: u32 = 128;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ProviderBridgeError {
    #[error("invalid trusted provider budget or model policy")]
    InvalidPolicy,
    #[error("exact request outside server policy")]
    PolicyDenied,
    #[error("separate exact operator approval required")]
    ReviewMismatch,
    #[error("relay session authority denied")]
    SessionDenied,
    #[error("private provider dispatch journal unavailable")]
    JournalDenied,
    #[error("trusted server request/cap budget exhausted")]
    BudgetExhausted,
    #[error("exact provider credential or request preparation denied")]
    ProviderDenied,
}
type Result<T> = std::result::Result<T, ProviderBridgeError>;

/// Immutable server-selected cap policy. One exact model, per-request input
/// bytes/output tokens, cumulative process request/output_CAP limits. Output
/// cap reservations are conservative and never refunded on errors.
pub struct ProviderBudgetPolicy {
    model: String,
    max_input_bytes: usize,
    max_output_tokens: u32,
    max_requests: u32,
    total_output_caps: u32,
}
impl ProviderBudgetPolicy {
    pub fn new(
        model: &str,
        max_input_bytes: usize,
        max_output_tokens: u32,
        max_requests: u32,
        total_output_caps: u32,
    ) -> Result<Self> {
        if !(1..=MAX_OPENAI_INPUT_BYTES).contains(&max_input_bytes)
            || !(MIN_OPENAI_OUTPUT_TOKENS..=MAX_OPENAI_OUTPUT_TOKENS).contains(&max_output_tokens)
            || !(1..=MAX_REQUESTS).contains(&max_requests)
            || total_output_caps < MIN_OPENAI_OUTPUT_TOKENS
            || total_output_caps
                > max_requests
                    .checked_mul(max_output_tokens)
                    .ok_or(ProviderBridgeError::InvalidPolicy)?
            || OpenAiTextReview::prepare(
                model,
                "policy validation fixture",
                MIN_OPENAI_OUTPUT_TOKENS,
            )
            .is_err()
        {
            return Err(ProviderBridgeError::InvalidPolicy);
        }
        Ok(Self {
            model: model.to_owned(),
            max_input_bytes,
            max_output_tokens,
            max_requests,
            total_output_caps,
        })
    }
    fn review(&self, preview: &RelayTextPreview) -> Result<OpenAiTextReview> {
        if preview.model() != self.model
            || preview.prompt().len() > self.max_input_bytes
            || preview.max_output_tokens() > self.max_output_tokens
            || preview.max_output_tokens() > self.total_output_caps
        {
            return Err(ProviderBridgeError::PolicyDenied);
        }
        OpenAiTextReview::prepare(
            preview.model(),
            preview.prompt(),
            preview.max_output_tokens(),
        )
        .map_err(|_| ProviderBridgeError::PolicyDenied)
    }
}
struct Budget {
    requests: u32,
    output_caps: u32,
}
/// Trusted local host component only. Do not expose construction or operator
/// approval across HTTP. Root identity is retained for its lifespan.
pub struct ProviderDispatchBridge {
    journal: RelayAttemptJournal,
    policy: ProviderBudgetPolicy,
    budget: Mutex<Budget>,
}
impl ProviderDispatchBridge {
    pub fn new(root: impl AsRef<Path>, policy: ProviderBudgetPolicy) -> Result<Self> {
        let journal = RelayAttemptJournal::open_bound(root)
            .map_err(|_| ProviderBridgeError::JournalDenied)?;
        journal
            .summary()
            .map_err(|_| ProviderBridgeError::JournalDenied)?;
        let budget = Budget {
            requests: policy.max_requests,
            output_caps: policy.total_output_caps,
        };
        Ok(Self {
            journal,
            policy,
            budget: Mutex::new(budget),
        })
    }
    pub fn prepare<'a, 's>(
        &'a self,
        sessions: &'s RelaySessionRegistry,
        bearer: &RelayBearer,
        preview: RelayTextPreview,
    ) -> Result<ProviderDispatchReview<'a, 's>> {
        let binding = sessions
            .binding_for(bearer, preview.project_id(), RelayScope::TextApproval)
            .map_err(|_| ProviderBridgeError::SessionDenied)?;
        deny_bearer_echo(sessions, &preview)?;
        let provider = self.policy.review(&preview)?;
        Ok(ProviderDispatchReview {
            bridge: self,
            sessions,
            binding,
            preview,
            provider,
        })
    }
    fn spend_budget(&self, cap: u32) -> Result<()> {
        let mut b = self
            .budget
            .lock()
            .map_err(|_| ProviderBridgeError::BudgetExhausted)?;
        let requests = b
            .requests
            .checked_sub(1)
            .ok_or(ProviderBridgeError::BudgetExhausted)?;
        let output_caps = b
            .output_caps
            .checked_sub(cap)
            .ok_or(ProviderBridgeError::BudgetExhausted)?;
        b.requests = requests;
        b.output_caps = output_caps;
        Ok(())
    }
}
/// Immutable exact mapping: local operator must inspect both retained review
/// digests and request content; mere equality is not user assent.
fn deny_bearer_echo(sessions: &RelaySessionRegistry, preview: &RelayTextPreview) -> Result<()> {
    for field in [preview.project_id(), preview.model(), preview.prompt()] {
        if sessions
            .contains_live_bearer(field)
            .map_err(|_| ProviderBridgeError::SessionDenied)?
        {
            return Err(ProviderBridgeError::PolicyDenied);
        }
    }
    Ok(())
}
pub struct ProviderDispatchReview<'a, 's> {
    bridge: &'a ProviderDispatchBridge,
    sessions: &'s RelaySessionRegistry,
    binding: RelaySessionBinding,
    preview: RelayTextPreview,
    provider: OpenAiTextReview,
}
impl<'a, 's> ProviderDispatchReview<'a, 's> {
    pub fn relay_digest(&self) -> &str {
        self.preview.digest()
    }
    pub fn provider_digest(&self) -> &str {
        self.provider.digest()
    }
    pub fn project_id(&self) -> &str {
        self.preview.project_id()
    }
    pub fn request_id(&self) -> &str {
        self.preview.request_id()
    }
    pub fn model(&self) -> &str {
        self.provider.model()
    }
    pub fn input(&self) -> &str {
        self.provider.input()
    }
    pub fn max_output_tokens(&self) -> u32 {
        self.provider.max_output_tokens()
    }
    pub fn endpoint(&self) -> &str {
        self.provider.endpoint()
    }
    /// Trusted operator action, not a client-wire handler. The caller must
    /// supply the independently retained two exact approvals and a live
    /// scoped session after inspecting the complete review.
    pub fn approve(
        self,
        bearer: &RelayBearer,
        approved_relay_digest: &str,
        approved_provider_digest: &str,
    ) -> Result<ApprovedProviderDispatch<'a, 's>> {
        if self.relay_digest() != approved_relay_digest
            || self.provider_digest() != approved_provider_digest
        {
            return Err(ProviderBridgeError::ReviewMismatch);
        }
        let binding = self
            .sessions
            .binding_for(bearer, self.project_id(), RelayScope::TextApproval)
            .map_err(|_| ProviderBridgeError::SessionDenied)?;
        if binding != self.binding {
            return Err(ProviderBridgeError::SessionDenied);
        }
        deny_bearer_echo(self.sessions, &self.preview)?;
        self.sessions
            .approve_text(
                bearer,
                self.project_id(),
                self.request_id(),
                self.relay_digest(),
            )
            .map_err(|_| ProviderBridgeError::SessionDenied)?;
        Ok(ApprovedProviderDispatch { review: self })
    }
}
/// Non-cloneable exact operator approval; no wire/serde constructor.
pub struct ApprovedProviderDispatch<'a, 's> {
    review: ProviderDispatchReview<'a, 's>,
}
impl<'a, 's> ApprovedProviderDispatch<'a, 's> {
    /// Consume exact client confirmation, live matching session and
    /// conservative server budget. Persist provider-specific uncertainty
    /// before returning the opaque prepared authority. No send occurs.
    pub fn reserve(
        self,
        bearer: &RelayBearer,
        confirmation: RelayTextConfirmation,
    ) -> Result<PreparedProviderDispatch<'a, 's>> {
        let review = self.review;
        if !confirmation.matches_preview(&review.preview) {
            return Err(ProviderBridgeError::ReviewMismatch);
        }
        let (binding, expires) = review
            .sessions
            .binding_for_with_deadline(bearer, review.project_id(), RelayScope::TextApproval)
            .map_err(|_| ProviderBridgeError::SessionDenied)?;
        if binding != review.binding {
            return Err(ProviderBridgeError::SessionDenied);
        }
        deny_bearer_echo(review.sessions, &review.preview)?;
        let grant = review
            .sessions
            .consume_text(
                bearer,
                review.project_id(),
                review.request_id(),
                review.relay_digest(),
            )
            .map_err(|_| ProviderBridgeError::SessionDenied)?;
        review.bridge.spend_budget(review.max_output_tokens())?;
        let auth = review
            .bridge
            .journal
            .reserve_provider(grant, review.provider_digest())
            .map_err(|_| ProviderBridgeError::JournalDenied)?;
        review
            .bridge
            .journal
            .check_reserved(&auth)
            .map_err(|_| ProviderBridgeError::JournalDenied)?;
        Ok(PreparedProviderDispatch {
            authorization: auth,
            provider: review.provider,
            journal: &review.bridge.journal,
            sessions: review.sessions,
            expires,
        })
    }
}
/// Sealed reserved preparation. There is no send path until a trusted
/// operator separately acknowledges that the exact paid request may incur
/// charges. Dropping this value leaves a spent uncertain reservation.
pub struct PreparedProviderDispatch<'a, 's> {
    authorization: RelayDispatchAuthorization,
    provider: OpenAiTextReview,
    journal: &'a RelayAttemptJournal,
    sessions: &'s RelaySessionRegistry,
    expires: Instant,
}
impl<'a, 's> PreparedProviderDispatch<'a, 's> {
    pub fn attempt(&self) -> &RelayAttempt {
        self.authorization.attempt()
    }
    /// Trusted operator-only cost acknowledgment, separate from wire/client
    /// confirmation and earlier content approval. The caller must obtain
    /// explicit consent for a potentially paid one-shot operation, and
    /// provide the independently retained exact provider digest. No cost
    /// estimate or monetary ceiling is implied by token caps.
    pub fn acknowledge_paid_request(
        self,
        retained_provider_digest: &str,
    ) -> Result<ReadyProviderDispatch<'a, 's>> {
        if Instant::now() >= self.expires {
            return Err(ProviderBridgeError::SessionDenied);
        }
        if self.provider.digest() != retained_provider_digest {
            return Err(ProviderBridgeError::ReviewMismatch);
        }
        self.journal
            .check_reserved(&self.authorization)
            .map_err(|_| ProviderBridgeError::JournalDenied)?;
        Ok(ReadyProviderDispatch {
            prepared: self,
            approved_digest: retained_provider_digest.to_owned(),
        })
    }
}
/// Consuming paid-request authority, unavailable from any wire type.
/// No credential or environment access before an explicit host call.
pub struct ReadyProviderDispatch<'a, 's> {
    prepared: PreparedProviderDispatch<'a, 's>,
    approved_digest: String,
}
impl<'a, 's> ReadyProviderDispatch<'a, 's> {
    /// The caller must independently supply its authorized scoped backend
    /// credential. This method never discovers a key or retries. The journal
    /// owns the fixed adapter invocation and proof from its exact outcome.
    /// Revocation before its atomic begin boundary denies invocation; after
    /// begin, revocation cannot retroactively cancel potentially sent work.
    /// Unknown or any error is not permission to retry a spent request.
    pub fn execute(self, credential: OpenAiHostCredential) -> Result<ProviderDispatchObservation> {
        let (journal, authorization, grant, deadline, sessions) =
            self.into_authorized(credential)?;
        journal
            .execute_provider(authorization, grant, deadline, sessions)
            .map_err(|_| ProviderBridgeError::JournalDenied)
    }
    fn into_authorized(
        self,
        credential: OpenAiHostCredential,
    ) -> Result<(
        &'a RelayAttemptJournal,
        RelayDispatchAuthorization,
        AuthorizedOpenAiText,
        Instant,
        &'s RelaySessionRegistry,
    )> {
        let prepared = self.prepared;
        // The journal revalidates exact session liveness at irreversible
        // begin, after current durable state and deadline checks. This
        // earlier check also denies an expired held request before encoding.
        if Instant::now() >= prepared.expires {
            return Err(ProviderBridgeError::SessionDenied);
        }
        for field in [prepared.provider.model(), prepared.provider.input()] {
            if prepared
                .sessions
                .contains_live_bearer(field)
                .map_err(|_| ProviderBridgeError::SessionDenied)?
            {
                return Err(ProviderBridgeError::PolicyDenied);
            }
        }
        prepared
            .journal
            .check_reserved(&prepared.authorization)
            .map_err(|_| ProviderBridgeError::JournalDenied)?;
        let grant = prepared
            .provider
            .confirm(&self.approved_digest, credential)
            .map_err(|_| ProviderBridgeError::ProviderDenied)?;
        Ok((
            prepared.journal,
            prepared.authorization,
            grant,
            prepared.expires,
            prepared.sessions,
        ))
    }
    #[cfg(test)]
    fn execute_fixture(
        self,
        credential: OpenAiHostCredential,
        status: crate::provider_openai_host::OpenAiTextStatus,
    ) -> Result<ProviderDispatchObservation> {
        let (journal, authorization, grant, deadline, sessions) =
            self.into_authorized(credential)?;
        journal
            .execute_provider_fixture(authorization, grant, status, deadline, sessions)
            .map_err(|_| ProviderBridgeError::JournalDenied)
    }
}
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn invalid_policy_and_model_or_cap_deny() {
        assert!(ProviderBudgetPolicy::new("fixture", 1024, 16, 0, 16).is_err());
        assert!(ProviderBudgetPolicy::new("fixture", 1024, 16, 2, 15).is_err());
        let policy = ProviderBudgetPolicy::new("fixture", 32, 32, 1, 32).unwrap();
        assert!(
            policy
                .review(
                    &RelayTextPreview::new("project", &"1".repeat(32), "other", "test", 16)
                        .unwrap()
                )
                .is_err()
        );
        assert!(
            policy
                .review(
                    &RelayTextPreview::new("project", &"1".repeat(32), "fixture", "test", 64)
                        .unwrap()
                )
                .is_err()
        );
    }
}

#[cfg(all(test, unix))]
mod dispatch_tests {
    use super::*;
    use crate::relay_attempt_journal::{RelayAttemptOperation, RelayAttemptState};
    use std::{fs, os::unix::fs::PermissionsExt, time::Duration};
    fn root() -> tempfile::TempDir {
        let r = tempfile::tempdir().unwrap();
        fs::set_permissions(r.path(), fs::Permissions::from_mode(0o700)).unwrap();
        r
    }
    fn preview(id: u64, prompt: &str) -> RelayTextPreview {
        RelayTextPreview::new("project", &format!("{id:032x}"), "fixture", prompt, 16).unwrap()
    }
    fn approve<'a, 's>(
        bridge: &'a ProviderDispatchBridge,
        sessions: &'s RelaySessionRegistry,
        bearer: &RelayBearer,
        id: u64,
    ) -> (ApprovedProviderDispatch<'a, 's>, RelayTextConfirmation) {
        let review = bridge
            .prepare(sessions, bearer, preview(id, "synthetic review text"))
            .unwrap();
        let relay = review.relay_digest().to_owned();
        let provider = review.provider_digest().to_owned();
        let confirm =
            RelayTextConfirmation::new(review.project_id(), review.request_id(), &relay).unwrap();
        (review.approve(bearer, &relay, &provider).unwrap(), confirm)
    }
    #[test]
    fn separate_paid_ack_then_exact_synthetic_execution_records_only_bound_observation() {
        use crate::{
            provider_openai_host::{OpenAiHostCredential, OpenAiTextStatus},
            relay_attempt_journal::RelayAttemptState,
        };
        let r = root();
        let bridge = ProviderDispatchBridge::new(
            r.path(),
            ProviderBudgetPolicy::new("fixture", 64, 32, 2, 32).unwrap(),
        )
        .unwrap();
        let sessions = RelaySessionRegistry::new().unwrap();
        let bearer = sessions
            .issue("project", RelayScope::TextApproval, Duration::from_secs(60))
            .unwrap();
        let review = bridge
            .prepare(&sessions, &bearer, preview(1, "synthetic review text"))
            .unwrap();
        let digest = review.provider_digest().to_owned();
        let relay = review.relay_digest().to_owned();
        let confirm =
            RelayTextConfirmation::new(review.project_id(), review.request_id(), &relay).unwrap();
        let prepared = review
            .approve(&bearer, &relay, &digest)
            .unwrap()
            .reserve(&bearer, confirm)
            .unwrap();
        assert_eq!(
            prepared.attempt().state(),
            RelayAttemptState::ProviderUncertain
        );
        let ready = prepared.acknowledge_paid_request(&digest).unwrap();
        let credential = OpenAiHostCredential::new("fixture-only-not-real-key".into()).unwrap();
        let observed = ready
            .execute_fixture(credential, OpenAiTextStatus::Completed)
            .unwrap();
        assert_eq!(
            observed.state(),
            RelayAttemptState::ProviderObservedCompleted
        );
        assert_eq!(
            RelayAttemptJournal::new(r.path()).list().unwrap()[0].state(),
            RelayAttemptState::ProviderObservedCompleted
        );
        let disk = fs::read_to_string(r.path().join(".relay-attempts.json")).unwrap();
        assert!(
            !disk.contains("synthetic review text") && !disk.contains("fixture-only-not-real-key")
        );
    }
    #[test]
    fn revocation_after_cost_ack_before_invocation_denies_send() {
        use crate::{
            provider_openai_host::{OpenAiHostCredential, OpenAiTextStatus},
            relay_attempt_journal::RelayAttemptState,
        };
        let r = root();
        let bridge = ProviderDispatchBridge::new(
            r.path(),
            ProviderBudgetPolicy::new("fixture", 64, 32, 1, 16).unwrap(),
        )
        .unwrap();
        let sessions = RelaySessionRegistry::new().unwrap();
        let bearer = sessions
            .issue("project", RelayScope::TextApproval, Duration::from_secs(60))
            .unwrap();
        let review = bridge
            .prepare(&sessions, &bearer, preview(1, "synthetic text"))
            .unwrap();
        let digest = review.provider_digest().to_owned();
        let relay = review.relay_digest().to_owned();
        let confirm =
            RelayTextConfirmation::new(review.project_id(), review.request_id(), &relay).unwrap();
        let prepared = review
            .approve(&bearer, &relay, &digest)
            .unwrap()
            .reserve(&bearer, confirm)
            .unwrap();
        let ready = prepared.acknowledge_paid_request(&digest).unwrap();
        sessions.revoke(&bearer).unwrap();
        let credential = OpenAiHostCredential::new("fixture-only-not-real-key".into()).unwrap();
        assert!(
            ready
                .execute_fixture(credential, OpenAiTextStatus::Completed)
                .is_err()
        );
        assert_eq!(
            RelayAttemptJournal::new(r.path()).list().unwrap()[0].state(),
            RelayAttemptState::ProviderUncertain
        );
    }
    #[test]
    fn held_paid_authority_expires_before_any_synthetic_send() {
        use crate::{
            provider_openai_host::{OpenAiHostCredential, OpenAiTextStatus},
            relay_attempt_journal::RelayAttemptState,
        };
        let r = root();
        let bridge = ProviderDispatchBridge::new(
            r.path(),
            ProviderBudgetPolicy::new("fixture", 64, 32, 1, 16).unwrap(),
        )
        .unwrap();
        let sessions = RelaySessionRegistry::new().unwrap();
        let bearer = sessions
            .issue("project", RelayScope::TextApproval, Duration::from_secs(60))
            .unwrap();
        let review = bridge
            .prepare(&sessions, &bearer, preview(1, "synthetic text"))
            .unwrap();
        let digest = review.provider_digest().to_owned();
        let relay = review.relay_digest().to_owned();
        let confirm =
            RelayTextConfirmation::new(review.project_id(), review.request_id(), &relay).unwrap();
        let prepared = review
            .approve(&bearer, &relay, &digest)
            .unwrap()
            .reserve(&bearer, confirm)
            .unwrap();
        let mut ready = prepared.acknowledge_paid_request(&digest).unwrap();
        ready.prepared.expires = Instant::now();
        let credential = OpenAiHostCredential::new("fixture-only-not-real-key".into()).unwrap();
        assert!(matches!(
            ready.execute_fixture(credential, OpenAiTextStatus::Completed),
            Err(ProviderBridgeError::SessionDenied)
        ));
        assert_eq!(
            RelayAttemptJournal::new(r.path()).list().unwrap()[0].state(),
            RelayAttemptState::ProviderUncertain
        );
    }
    #[test]
    fn wrong_cost_ack_unknown_and_lost_journal_stay_uncertain() {
        use crate::{
            provider_openai_host::{OpenAiHostCredential, OpenAiTextStatus},
            relay_attempt_journal::RelayAttemptState,
        };
        let r = root();
        let bridge = ProviderDispatchBridge::new(
            r.path(),
            ProviderBudgetPolicy::new("fixture", 64, 32, 3, 48).unwrap(),
        )
        .unwrap();
        let sessions = RelaySessionRegistry::new().unwrap();
        let bearer = sessions
            .issue("project", RelayScope::TextApproval, Duration::from_secs(60))
            .unwrap();
        let credential = || OpenAiHostCredential::new("fixture-only-not-real-key".into()).unwrap();
        let prepare = |id| {
            let review = bridge
                .prepare(&sessions, &bearer, preview(id, "synthetic text"))
                .unwrap();
            let digest = review.provider_digest().to_owned();
            let relay = review.relay_digest().to_owned();
            let confirm =
                RelayTextConfirmation::new(review.project_id(), review.request_id(), &relay)
                    .unwrap();
            (
                review
                    .approve(&bearer, &relay, &digest)
                    .unwrap()
                    .reserve(&bearer, confirm)
                    .unwrap(),
                digest,
            )
        };
        let (prepared, _) = prepare(1);
        assert!(matches!(
            prepared.acknowledge_paid_request("wrong"),
            Err(ProviderBridgeError::ReviewMismatch)
        ));
        let (prepared, digest) = prepare(2);
        let observed = prepared
            .acknowledge_paid_request(&digest)
            .unwrap()
            .execute_fixture(credential(), OpenAiTextStatus::Unknown)
            .unwrap();
        assert_eq!(observed.state(), RelayAttemptState::ProviderUncertain);
        let (prepared, digest) = prepare(3);
        let ready = prepared.acknowledge_paid_request(&digest).unwrap();
        let before = fs::read(r.path().join(".relay-attempts.json")).unwrap();
        fs::remove_file(r.path().join(".relay-attempts.lock")).unwrap();
        assert!(matches!(
            ready.execute_fixture(credential(), OpenAiTextStatus::Completed),
            Err(ProviderBridgeError::JournalDenied)
        ));
        assert!(!r.path().join(".relay-attempts.lock").exists());
        assert_eq!(
            fs::read(r.path().join(".relay-attempts.json")).unwrap(),
            before
        );
    }
    #[test]
    fn exact_operator_and_wire_confirmation_preserve_provider_uncertainty_without_send() {
        let r = root();
        let bridge = ProviderDispatchBridge::new(
            r.path(),
            ProviderBudgetPolicy::new("fixture", 64, 32, 2, 32).unwrap(),
        )
        .unwrap();
        let sessions = RelaySessionRegistry::new().unwrap();
        let bearer = sessions
            .issue("project", RelayScope::TextApproval, Duration::from_secs(60))
            .unwrap();
        let review = bridge
            .prepare(&sessions, &bearer, preview(1, "synthetic review text"))
            .unwrap();
        let relay = review.relay_digest().to_owned();
        assert_ne!(relay, review.provider_digest());
        assert!(review.approve(&bearer, &relay, "bad").is_err());
        assert_eq!(fs::read_dir(r.path()).unwrap().count(), 0);
        let (approved, confirm) = approve(&bridge, &sessions, &bearer, 1);
        let prepared = approved.reserve(&bearer, confirm).unwrap();
        assert_eq!(
            prepared.attempt().operation(),
            RelayAttemptOperation::ProviderText
        );
        assert_eq!(
            prepared.attempt().state(),
            RelayAttemptState::ProviderUncertain
        );
        assert_eq!(RelayAttemptJournal::new(r.path()).list().unwrap().len(), 1);
        drop(prepared);
        let records = RelayAttemptJournal::new(r.path()).list().unwrap();
        assert_eq!(records[0].state(), RelayAttemptState::ProviderUncertain);
        assert!(
            !fs::read_to_string(r.path().join(".relay-attempts.json"))
                .unwrap()
                .contains("synthetic review text")
        );
        assert!(
            crate::provider_usage_receipt::ProviderUsageReceiptStore::new(r.path())
                .list()
                .unwrap()
                .is_empty()
        );
        let (approved, confirm) = approve(&bridge, &sessions, &bearer, 2);
        approved.reserve(&bearer, confirm).unwrap();
        let (approved, confirm) = approve(&bridge, &sessions, &bearer, 3);
        assert!(matches!(
            approved.reserve(&bearer, confirm),
            Err(ProviderBridgeError::BudgetExhausted)
        ));
        assert_eq!(RelayAttemptJournal::new(r.path()).list().unwrap().len(), 2);
    }
    #[test]
    fn wrong_session_or_wire_digest_and_live_bearer_echo_never_reserve() {
        let r = root();
        let bridge = ProviderDispatchBridge::new(
            r.path(),
            ProviderBudgetPolicy::new("fixture", 128, 32, 2, 32).unwrap(),
        )
        .unwrap();
        let sessions = RelaySessionRegistry::new().unwrap();
        let bearer = sessions
            .issue("project", RelayScope::TextApproval, Duration::from_secs(60))
            .unwrap();
        let other = sessions
            .issue("project", RelayScope::TextApproval, Duration::from_secs(60))
            .unwrap();
        let (approved, confirm) = approve(&bridge, &sessions, &bearer, 1);
        assert!(matches!(
            approved.reserve(&other, confirm),
            Err(ProviderBridgeError::SessionDenied)
        ));
        let (approved, _) = approve(&bridge, &sessions, &bearer, 2);
        let wrong =
            RelayTextConfirmation::new("project", &"2".repeat(32), &"a".repeat(64)).unwrap();
        assert!(matches!(
            approved.reserve(&bearer, wrong),
            Err(ProviderBridgeError::ReviewMismatch)
        ));
        let echo = other.into_header();
        let raw = echo.as_str().strip_prefix("Bearer ").unwrap();
        assert!(bridge.prepare(&sessions, &bearer, preview(3, raw)).is_err());
        let invalid_scope = sessions
            .issue(
                "other-project",
                RelayScope::TextApproval,
                Duration::from_secs(60),
            )
            .unwrap();
        assert!(matches!(
            bridge.prepare(&sessions, &invalid_scope, preview(4, raw)),
            Err(ProviderBridgeError::SessionDenied)
        ));
        assert_eq!(fs::read_dir(r.path()).unwrap().count(), 0);
    }
}

#[cfg(all(test, unix))]
mod root_swap_tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, time::Duration};
    #[test]
    fn replacing_root_after_operator_approval_cannot_reserve() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("journal");
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        let bridge = ProviderDispatchBridge::new(
            &path,
            ProviderBudgetPolicy::new("fixture", 64, 32, 1, 32).unwrap(),
        )
        .unwrap();
        let sessions = RelaySessionRegistry::new().unwrap();
        let bearer = sessions
            .issue("project", RelayScope::TextApproval, Duration::from_secs(60))
            .unwrap();
        let review = bridge
            .prepare(
                &sessions,
                &bearer,
                RelayTextPreview::new("project", &"1".repeat(32), "fixture", "fixture", 16)
                    .unwrap(),
            )
            .unwrap();
        let relay = review.relay_digest().to_owned();
        let provider = review.provider_digest().to_owned();
        let confirm =
            RelayTextConfirmation::new(review.project_id(), review.request_id(), &relay).unwrap();
        let approved = review.approve(&bearer, &relay, &provider).unwrap();
        fs::rename(&path, root.path().join("old")).unwrap();
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(matches!(
            approved.reserve(&bearer, confirm),
            Err(ProviderBridgeError::JournalDenied)
        ));
        assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
        assert_eq!(fs::read_dir(root.path().join("old")).unwrap().count(), 0);
    }
}
