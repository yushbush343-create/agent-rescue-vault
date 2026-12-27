//! Opt-in authenticated exact single-note Git receive-pack transport.
//!
//! This is a separate consuming authorization boundary from the offline write
//! review. A caller must obtain explicit user consent and provider-issued
//! repository write permission; this module cannot inspect token permissions
//! or independently prove a review happened. No credentials are acquired or
//! stored. The only write is one lease-bound exact existing-branch CAS command,
//! with no force/create/delete/merge, retry, redirect or alternate destination.
//! Tests use a private fake transport, not live credentials or a remote write.
//! Raw HTTP tracing is statically disabled by the authenticated-git feature.
#![forbid(unsafe_code)]

use crate::{
    git_authenticated_transport::{
        GitAuthError, contains_secret, ensure_logging_disabled, https_config, sanitize_http_error,
        unique_header,
    },
    git_receive_rehearsal::{
        LocalReceivePackStatus, MAX_REPORT_BYTES, observe_receive_ref, prepare_receive_pack_bytes,
        verify_receive_pack_report,
    },
    git_remote::{MAX_ADVERTISEMENT_BYTES, is_credential_shaped_git_label, public_github_endpoint},
    git_write_plan::{ApprovedGitWriteIntent, GitWriteLease},
    memory_library::validate_source_path,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use thiserror::Error;
use zeroize::Zeroizing;

const MAX_TOKEN_BYTES: usize = 512;
const RECEIVE_SERVICE_PREFIX: &[u8] = b"001f# service=git-receive-pack\n0000";

/// Errors before attempting any POST. Sanitized static categories only.
/// Once a POST is attempted, error/uncertain outcomes return Unknown instead,
/// never an error that a caller may mistake for permission to retry.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum GitWriteError {
    #[error("invalid reviewed Git write scope")]
    InvalidScope,
    #[error("invalid ephemeral Git write credential")]
    InvalidCredential,
    #[error("credential bytes appear in Git write scope or reviewed content")]
    CredentialInPlan,
    #[error("Git approved write and explicit destination grant do not match")]
    ReviewMismatch,
    #[error("Git receive advertisement invalid or unsupported")]
    InvalidAdvertisement,
    #[error("Git branch missing or reviewed old lease changed")]
    StaleReviewedTip,
    #[error("approved Git write intent could not be encoded")]
    InvalidIntent,
    #[error("Git provider rejected credentials or permission")]
    Unauthorized,
    #[error("Git provider rate limited the request; no write retried")]
    RateLimited,
    #[error("unsafe or unsupported Git receive response")]
    UnsafeResponse,
    #[error("Git receive response exceeds bound")]
    ResponseTooLarge,
    #[error("Git HTTPS transport unavailable")]
    Transport,
    #[error("authenticated Git requires statically disabled wire logging")]
    LoggingUnsafe,
}

/// Ephemeral caller-supplied provider token specifically for a write grant.
/// No conversion from a read credential or read grant. The caller must
/// independently provision repository-limited write permissions. Owned
/// buffers are zeroized; HTTP/TLS internals and caller copies may retain bytes.
///
/// ```compile_fail
/// use rescue_core::git_authenticated_write_transport::GitWriteCredentials;
/// fn log_it(creds: &GitWriteCredentials) { let _ = format!("{creds:?}"); }
/// ```
pub struct GitWriteCredentials {
    username: Zeroizing<String>,
    token: Zeroizing<String>,
}
impl GitWriteCredentials {
    pub fn new(username: &str, token: String) -> Result<Self, GitWriteError> {
        let token = Zeroizing::new(token);
        if username.is_empty()
            || username.len() > 39
            || !username
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || token.is_empty()
            || token.len() > MAX_TOKEN_BYTES
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err(GitWriteError::InvalidCredential);
        }
        Ok(Self {
            username: Zeroizing::new(username.to_owned()),
            token,
        })
    }

    fn authorization(&self) -> Zeroizing<String> {
        let len = self.username.len() + 1 + self.token.len();
        let mut raw = Zeroizing::new(Vec::with_capacity(len));
        raw.extend_from_slice(self.username.as_bytes());
        raw.push(b':');
        raw.extend_from_slice(self.token.as_bytes());
        let mut header = Zeroizing::new(String::with_capacity(6 + len.div_ceil(3) * 4));
        header.push_str("Basic ");
        STANDARD.encode_string(raw.as_slice(), &mut header);
        header
    }

    /// Match the complete reversible Basic payload even without its prefix.
    /// The bounded owned authorization buffer is zeroized on drop. This is
    /// an exact credential echo check, not a general secret scanner.
    fn encoded_basic_echo(&self, data: &[u8]) -> bool {
        let encoded_len = (self.username.len() + 1 + self.token.len()).div_ceil(3) * 4;
        if data.len() < encoded_len {
            return false;
        }
        let authorization = self.authorization();
        contains_secret(data, &authorization.as_bytes()[6..])
    }

    fn occurs_in(&self, data: &[u8]) -> bool {
        contains_secret(data, self.token.as_bytes()) || self.encoded_basic_echo(data)
    }

    fn unsafe_ref_metadata(&self, label: &str) -> bool {
        is_credential_shaped_git_label(label)
            || label.split('/').any(|part| part == self.token.as_str())
            || self.echoed_response(label.as_bytes())
    }

    fn echoed_response(&self, data: &[u8]) -> bool {
        (self.token.len() >= 8 && contains_secret(data, self.token.as_bytes()))
            || self.encoded_basic_echo(data)
    }
}

/// Separately reviewed exact destination and immutable write-plan identity.
/// Strings are caller-provided review evidence, not proof of remote identity.
#[derive(Clone, Copy)]
pub struct GitWriteScope<'a> {
    pub owner: &'a str,
    pub repo: &'a str,
    pub branch: &'a str,
    pub path: &'a str,
    pub reviewed_old_oid: &'a str,
    pub reviewed_new_oid: &'a str,
    pub approved_digest: &'a str,
}
struct BoundScope {
    owner: String,
    repo: String,
    branch: String,
    path: String,
    old_oid: String,
    new_oid: String,
    digest: String,
    reference: String,
    ad_url: String,
    receive_url: String,
}

/// Consuming exact scope grant. No network at construction; no capability to
/// change destination, suppress the lease, or auto-retry a write.
pub struct AuthorizedGitNoteWrite {
    scope: BoundScope,
    credentials: GitWriteCredentials,
}

fn valid_oid(oid: &str) -> bool {
    oid.len() == 40
        && !oid.bytes().all(|b| b == b'0')
        && oid
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn valid_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Create a separate caller-authorized scope grant, including the one
/// accepted-only fresh ref observation. No automatic retry or fallback.
pub fn authorize_github_single_note_write(
    scope: GitWriteScope<'_>,
    credentials: GitWriteCredentials,
) -> Result<AuthorizedGitNoteWrite, GitWriteError> {
    if scope.owner.len() > 100
        || scope.repo.len() > 100
        || scope.branch.is_empty()
        || scope.branch.len() > 245
        || !scope.branch.is_ascii()
        || scope.branch.chars().any(char::is_control)
        || validate_source_path(scope.path).is_err()
        || !valid_oid(scope.reviewed_old_oid)
        || !valid_oid(scope.reviewed_new_oid)
        || scope.reviewed_old_oid == scope.reviewed_new_oid
        || !valid_digest(scope.approved_digest)
    {
        return Err(GitWriteError::InvalidScope);
    }
    for label in [
        scope.owner,
        scope.repo,
        scope.branch,
        scope.path,
        scope.reviewed_old_oid,
        scope.reviewed_new_oid,
        scope.approved_digest,
    ] {
        if credentials.occurs_in(label.as_bytes()) {
            return Err(GitWriteError::CredentialInPlan);
        }
        if is_credential_shaped_git_label(label) {
            return Err(GitWriteError::InvalidScope);
        }
    }
    let reference = format!("refs/heads/{}", scope.branch);
    if gix_validate::reference::name(reference.as_bytes().into()).is_err() {
        return Err(GitWriteError::InvalidScope);
    }
    let discovery =
        public_github_endpoint(scope.owner, scope.repo).map_err(|_| GitWriteError::InvalidScope)?;
    let prefix = discovery
        .strip_suffix("/info/refs?service=git-upload-pack")
        .ok_or(GitWriteError::InvalidScope)?;
    let ad_url = format!("{prefix}/info/refs?service=git-receive-pack");
    let receive_url = format!("{prefix}/git-receive-pack");
    if credentials.occurs_in(ad_url.as_bytes()) || credentials.occurs_in(receive_url.as_bytes()) {
        return Err(GitWriteError::CredentialInPlan);
    }
    Ok(AuthorizedGitNoteWrite {
        scope: BoundScope {
            owner: scope.owner.into(),
            repo: scope.repo.into(),
            branch: scope.branch.into(),
            path: scope.path.into(),
            old_oid: scope.reviewed_old_oid.into(),
            new_oid: scope.reviewed_new_oid.into(),
            digest: scope.approved_digest.into(),
            reference,
            ad_url,
            receive_url,
        },
        credentials,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitWriteReport {
    /// Exact report-status v1 acceptance, not independent ref observation.
    ReportedAccepted,
    /// Exact report-status v1 rejection. No provider reason retained.
    ReportedRejected,
    /// A POST was attempted but acceptance/rejection cannot be established.
    /// Never automatically retry this outcome.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitWriteRefObservation {
    NotAttempted,
    MatchesReviewedNew,
    MatchesReviewedOld,
    DifferentTip,
    MissingBranch,
    Unavailable,
}

/// Sealed local outcome of one authorized write attempt. No provider raw
/// response, credentials, private body, Debug or Serialize. A matching new
/// tip is an independently read observation, not causal attribution.
pub struct AuthenticatedGitWriteOutcome {
    scope: BoundScope,
    report: GitWriteReport,
    observation: GitWriteRefObservation,
}
impl AuthenticatedGitWriteOutcome {
    pub fn owner(&self) -> &str {
        &self.scope.owner
    }
    pub fn repo(&self) -> &str {
        &self.scope.repo
    }
    pub fn branch(&self) -> &str {
        &self.scope.branch
    }
    pub fn path(&self) -> &str {
        &self.scope.path
    }
    pub fn old_oid(&self) -> &str {
        &self.scope.old_oid
    }
    pub fn new_oid(&self) -> &str {
        &self.scope.new_oid
    }
    pub fn approved_digest(&self) -> &str {
        &self.scope.digest
    }
    pub fn report(&self) -> GitWriteReport {
        self.report
    }
    pub fn observation(&self) -> GitWriteRefObservation {
        self.observation
    }
}

#[cfg(test)]
#[allow(dead_code)]
pub(crate) fn journal_fixture_outcome(
    intent: &ApprovedGitWriteIntent,
    report: GitWriteReport,
    observation: GitWriteRefObservation,
) -> AuthenticatedGitWriteOutcome {
    let update = intent.intent();
    AuthenticatedGitWriteOutcome {
        scope: BoundScope {
            owner: update.owner().into(),
            repo: update.repo().into(),
            branch: update.branch().into(),
            path: intent.path().into(),
            old_oid: update.old_oid().into(),
            new_oid: update.new_oid().into(),
            digest: intent.digest().into(),
            reference: update.reference().into(),
            ad_url: String::new(),
            receive_url: String::new(),
        },
        report,
        observation,
    }
}

fn verify_intent(
    grant: &AuthorizedGitNoteWrite,
    intent: &ApprovedGitWriteIntent,
) -> Result<(), GitWriteError> {
    let s = &grant.scope;
    let update = intent.intent();
    if update.owner() != s.owner
        || update.repo() != s.repo
        || update.branch() != s.branch
        || update.reference() != s.reference
        || intent.path() != s.path
        || intent.digest() != s.digest
        || update.old_oid() != s.old_oid
        || update.new_oid() != s.new_oid
        || update.force()
        || update.create()
        || update.delete()
    {
        return Err(GitWriteError::ReviewMismatch);
    }
    // Check every actual generated object, not just the selected body or
    // metadata. A raw current token or complete Basic payload in commit
    // author/message, tree pointer/name,
    // any object bytes or review hashes must not be uploaded.
    for label in [
        update.owner(),
        update.repo(),
        update.branch(),
        update.reference(),
        intent.path(),
        intent.digest(),
        update.old_oid(),
        update.new_oid(),
        intent.old_blob_id(),
        intent.new_blob_id(),
        intent.root_before(),
        intent.root_after(),
    ] {
        if grant.credentials.occurs_in(label.as_bytes()) {
            return Err(GitWriteError::CredentialInPlan);
        }
    }
    for object in intent.objects() {
        if grant.credentials.occurs_in(object.object_id().as_bytes())
            || grant.credentials.occurs_in(object.as_bytes())
        {
            return Err(GitWriteError::CredentialInPlan);
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WriteRequestKind {
    ReceiveAdvertisement,
    ReceivePack,
}
impl WriteRequestKind {
    fn result_type(self) -> &'static str {
        match self {
            Self::ReceiveAdvertisement => "application/x-git-receive-pack-advertisement",
            Self::ReceivePack => "application/x-git-receive-pack-result",
        }
    }
    fn byte_limit(self) -> usize {
        match self {
            Self::ReceiveAdvertisement => MAX_ADVERTISEMENT_BYTES,
            Self::ReceivePack => MAX_REPORT_BYTES,
        }
    }
}
struct WriteHttpRequest<'a> {
    scope: &'a BoundScope,
    kind: WriteRequestKind,
    authorization: &'a str,
    body: &'a [u8],
}
impl WriteHttpRequest<'_> {
    fn url(&self) -> &str {
        match self.kind {
            WriteRequestKind::ReceiveAdvertisement => &self.scope.ad_url,
            WriteRequestKind::ReceivePack => &self.scope.receive_url,
        }
    }
}
struct WriteHttpReply {
    status: u16,
    content_type: Option<String>,
    content_encoding: Option<String>,
    body: Vec<u8>,
}
// Private test seam. No caller-controlled destination/HTTP verb/backend.
trait WriteTransport {
    fn send(&mut self, request: WriteHttpRequest<'_>) -> Result<WriteHttpReply, GitWriteError>;
}
fn validate_reply_metadata(
    kind: WriteRequestKind,
    status: u16,
    content_type: Option<&str>,
    content_encoding: Option<&str>,
) -> Result<(), GitWriteError> {
    match status {
        200 => {}
        401 | 403 => return Err(GitWriteError::Unauthorized),
        429 => return Err(GitWriteError::RateLimited),
        300..=399 => return Err(GitWriteError::UnsafeResponse),
        _ => return Err(GitWriteError::Transport),
    }
    if !content_type.is_some_and(|ty| ty.eq_ignore_ascii_case(kind.result_type()))
        || content_encoding.is_some_and(|enc| !enc.eq_ignore_ascii_case("identity"))
    {
        return Err(GitWriteError::UnsafeResponse);
    }
    Ok(())
}
fn validated_body(kind: WriteRequestKind, reply: WriteHttpReply) -> Result<Vec<u8>, GitWriteError> {
    validate_reply_metadata(
        kind,
        reply.status,
        reply.content_type.as_deref(),
        reply.content_encoding.as_deref(),
    )?;
    if reply.body.len() > kind.byte_limit() {
        return Err(GitWriteError::ResponseTooLarge);
    }
    Ok(reply.body)
}
fn get_advertisement(
    scope: &BoundScope,
    authorization: &str,
    transport: &mut impl WriteTransport,
) -> Result<Vec<u8>, GitWriteError> {
    let kind = WriteRequestKind::ReceiveAdvertisement;
    validated_body(
        kind,
        transport.send(WriteHttpRequest {
            scope,
            kind,
            authorization,
            body: &[],
        })?,
    )
}

fn receive_advertisement<'a>(
    response: &'a [u8],
    credentials: &GitWriteCredentials,
) -> Result<&'a [u8], GitWriteError> {
    if credentials.echoed_response(response) {
        return Err(GitWriteError::UnsafeResponse);
    }
    response
        .strip_prefix(RECEIVE_SERVICE_PREFIX)
        .ok_or(GitWriteError::InvalidAdvertisement)
}

fn observed_ref(
    ad: &[u8],
    scope: &BoundScope,
    credentials: &GitWriteCredentials,
) -> Result<Option<String>, GitWriteError> {
    let rejected = std::cell::Cell::new(false);
    let observed = observe_receive_ref(ad, &scope.reference, &|label| {
        let sensitive = credentials.unsafe_ref_metadata(label);
        if sensitive {
            rejected.set(true);
        }
        sensitive
    });
    observed.map_err(|_| {
        if rejected.get() {
            GitWriteError::UnsafeResponse
        } else {
            GitWriteError::InvalidAdvertisement
        }
    })
}

fn verify_after_report(
    grant: &AuthorizedGitNoteWrite,
    authorization: &str,
    transport: &mut impl WriteTransport,
) -> GitWriteRefObservation {
    let result = get_advertisement(&grant.scope, authorization, transport).and_then(|response| {
        let ad = receive_advertisement(&response, &grant.credentials)?;
        observed_ref(ad, &grant.scope, &grant.credentials)
    });
    match result {
        Ok(Some(tip)) if tip == grant.scope.new_oid => GitWriteRefObservation::MatchesReviewedNew,
        Ok(Some(tip)) if tip == grant.scope.old_oid => GitWriteRefObservation::MatchesReviewedOld,
        Ok(Some(_)) => GitWriteRefObservation::DifferentTip,
        Ok(None) => GitWriteRefObservation::MissingBranch,
        Err(_) => GitWriteRefObservation::Unavailable,
    }
}

fn execute_with_transport(
    grant: AuthorizedGitNoteWrite,
    intent: ApprovedGitWriteIntent,
    transport: &mut impl WriteTransport,
) -> Result<AuthenticatedGitWriteOutcome, GitWriteError> {
    verify_intent(&grant, &intent)?;
    let authorization = grant.credentials.authorization();
    let response = get_advertisement(&grant.scope, &authorization, transport)?;
    let ad = receive_advertisement(&response, &grant.credentials)?;
    if observed_ref(ad, &grant.scope, &grant.credentials)?.as_deref()
        != Some(grant.scope.old_oid.as_str())
    {
        return Err(GitWriteError::StaleReviewedTip);
    }
    let lease = GitWriteLease {
        owner: &grant.scope.owner,
        repo: &grant.scope.repo,
        branch: &grant.scope.branch,
        observed_tip: &grant.scope.old_oid,
    };
    let rehearsal =
        prepare_receive_pack_bytes(intent, lease, ad).map_err(|_| GitWriteError::InvalidIntent)?;
    if grant.credentials.occurs_in(rehearsal.request_bytes()) {
        return Err(GitWriteError::CredentialInPlan);
    }
    // POST attempt boundary: even an error that appears definitive may have
    // happened after the server processed bytes. Never return an error
    // inviting an automatic retry, and never make another POST.
    let kind = WriteRequestKind::ReceivePack;
    let response = transport
        .send(WriteHttpRequest {
            scope: &grant.scope,
            kind,
            authorization: &authorization,
            body: rehearsal.request_bytes(),
        })
        .and_then(|reply| validated_body(kind, reply));
    let report = match response {
        Ok(bytes) if !grant.credentials.echoed_response(&bytes) => {
            match verify_receive_pack_report(&rehearsal, &bytes) {
                Ok(LocalReceivePackStatus::ReportedAccepted) => GitWriteReport::ReportedAccepted,
                Ok(LocalReceivePackStatus::ReportedRejected) => GitWriteReport::ReportedRejected,
                Err(_) => GitWriteReport::Unknown,
            }
        }
        _ => GitWriteReport::Unknown,
    };
    drop(rehearsal);
    // Only an exact accepted report triggers the one separately covered
    // fresh GET. Never promote Unknown to success based on a later ref.
    let observation = if report == GitWriteReport::ReportedAccepted {
        verify_after_report(&grant, &authorization, transport)
    } else {
        GitWriteRefObservation::NotAttempted
    };
    drop(authorization);
    drop(grant.credentials);
    Ok(AuthenticatedGitWriteOutcome {
        scope: grant.scope,
        report,
        observation,
    })
}

fn map_auth_error(error: GitAuthError) -> GitWriteError {
    match error {
        GitAuthError::LoggingUnsafe => GitWriteError::LoggingUnsafe,
        GitAuthError::Unauthorized => GitWriteError::Unauthorized,
        GitAuthError::RateLimited => GitWriteError::RateLimited,
        GitAuthError::InvalidCredential => GitWriteError::InvalidCredential,
        GitAuthError::ResponseTooLarge => GitWriteError::ResponseTooLarge,
        GitAuthError::UnsafeResponse => GitWriteError::UnsafeResponse,
        _ => GitWriteError::Transport,
    }
}
struct HardenedWriteHttps;
impl WriteTransport for HardenedWriteHttps {
    fn send(&mut self, request: WriteHttpRequest<'_>) -> Result<WriteHttpReply, GitWriteError> {
        ensure_logging_disabled().map_err(map_auth_error)?;
        let agent: ureq::Agent = https_config().into();
        let mut authorization = ureq::http::HeaderValue::from_str(request.authorization)
            .map_err(|_| GitWriteError::InvalidCredential)?;
        authorization.set_sensitive(true);
        let mut response = match request.kind {
            WriteRequestKind::ReceiveAdvertisement => agent
                .get(request.url())
                .header("Authorization", authorization)
                .header("Accept", request.kind.result_type())
                .header("Accept-Encoding", "identity")
                .header("Cache-Control", "no-cache, no-store")
                .header("User-Agent", "Agent-Rescue-Explicit-Write")
                .call(),
            WriteRequestKind::ReceivePack => agent
                .post(request.url())
                .header("Authorization", authorization)
                .header("Accept", request.kind.result_type())
                .header("Content-Type", "application/x-git-receive-pack-request")
                .header("Accept-Encoding", "identity")
                .header("Cache-Control", "no-cache, no-store")
                .header("User-Agent", "Agent-Rescue-Explicit-Write")
                .send(request.body),
        }
        .map_err(|error| map_auth_error(sanitize_http_error(error)))?;
        let status = response.status().as_u16();
        let content_type =
            unique_header(response.headers(), "content-type").map_err(map_auth_error)?;
        let content_encoding =
            unique_header(response.headers(), "content-encoding").map_err(map_auth_error)?;
        validate_reply_metadata(request.kind, status, content_type, content_encoding)?;
        if let Some(declared) =
            unique_header(response.headers(), "content-length").map_err(map_auth_error)?
        {
            let len = declared
                .parse::<u64>()
                .map_err(|_| GitWriteError::UnsafeResponse)?;
            if len > request.kind.byte_limit() as u64 {
                return Err(GitWriteError::ResponseTooLarge);
            }
        }
        let body = response
            .body_mut()
            .with_config()
            .limit(request.kind.byte_limit() as u64)
            .read_to_vec()
            .map_err(|error| map_auth_error(sanitize_http_error(error)))?;
        Ok(WriteHttpReply {
            status,
            content_type: Some(request.kind.result_type().into()),
            content_encoding: None,
            body,
        })
    }
}

/// Execute the separately authorized exact single-note Git write, with a
/// fresh old-tip check before one POST and accepted-only independent read.
/// Pre-POST failures return Err, every attempted POST yields a typed outcome.
/// No automatic retry, including Unknown; use a separately authorized read
/// later to reconcile unknown ref state. No actual authenticated remote
/// write or live token permission has been verified by fixture tests.
pub fn execute_authenticated_git_note_write(
    grant: AuthorizedGitNoteWrite,
    intent: ApprovedGitWriteIntent,
) -> Result<AuthenticatedGitWriteOutcome, GitWriteError> {
    execute_with_transport(grant, intent, &mut HardenedWriteHttps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        git_fetch::{decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope},
        git_write_plan::{
            GitCommitReview, GitNoteWriteSelection, GitWriteLease, prepare_git_note_write_plan,
        },
    };
    use std::collections::VecDeque;
    const TOKEN: &str = "fixture-only-write-token";
    const USER: &str = "fixture-user";
    const OWNER: &str = "fixture-owner";
    const REPO: &str = "fixture-repo";
    const BRANCH: &str = "main";
    const PATH: &str = "Note.md";
    const BLOB: &str = "f1613c438267cc9e34d1b3f0b232e090ceb749f0";
    fn old() -> &'static str {
        include_str!("../tests/fixtures/upload-pack/shallow-oid.txt").trim()
    }
    fn approved(body: &str, message: &str) -> ApprovedGitWriteIntent {
        let req = prepare_shallow_branch_fetch(
            include_bytes!("../tests/fixtures/upload-pack/shallow-advertisement.bin"),
            BRANCH,
        )
        .unwrap();
        let env = verify_fetch_envelope(
            &req,
            include_bytes!("../tests/fixtures/upload-pack/shallow-response.bin"),
        )
        .unwrap();
        let pack = decode_fetch_pack(&req, &env).unwrap();
        let plan = prepare_git_note_write_plan(
            &pack,
            GitNoteWriteSelection {
                owner: OWNER,
                repo: REPO,
                branch: BRANCH,
                reviewed_old_commit: old(),
                path: PATH,
                reviewed_old_blob: BLOB,
            },
            body,
            GitCommitReview {
                author_name: "Fixture",
                author_email: "fixture@example.invalid",
                unix_seconds: 1700000000,
                timezone: "+0000",
                message,
            },
        )
        .unwrap();
        let digest = plan.digest().to_owned();
        plan.confirm(
            &digest,
            GitWriteLease {
                owner: OWNER,
                repo: REPO,
                branch: BRANCH,
                observed_tip: old(),
            },
        )
        .unwrap()
    }
    fn scope(intent: &ApprovedGitWriteIntent) -> GitWriteScope<'_> {
        let update = intent.intent();
        GitWriteScope {
            owner: update.owner(),
            repo: update.repo(),
            branch: update.branch(),
            path: intent.path(),
            reviewed_old_oid: update.old_oid(),
            reviewed_new_oid: update.new_oid(),
            approved_digest: intent.digest(),
        }
    }
    fn creds() -> GitWriteCredentials {
        GitWriteCredentials::new(USER, TOKEN.to_owned()).unwrap()
    }
    fn grant(intent: &ApprovedGitWriteIntent) -> AuthorizedGitNoteWrite {
        authorize_github_single_note_write(scope(intent), creds()).unwrap()
    }
    fn pkt(payload: &str) -> Vec<u8> {
        let mut out = format!("{:04x}", payload.len() + 4).into_bytes();
        out.extend_from_slice(payload.as_bytes());
        out
    }
    fn ad_at(reference: &str, oid: &str) -> Vec<u8> {
        let mut out = b"001f# service=git-receive-pack\n0000".to_vec();
        out.extend(pkt(&format!(
            "{oid} {reference}\0report-status object-format=sha1 agent=fixture\n"
        )));
        out.extend(b"0000");
        out
    }
    fn report(accepted: bool) -> Vec<u8> {
        let mut out = pkt("unpack ok\n");
        out.extend(pkt(if accepted {
            "ok refs/heads/main\n"
        } else {
            "ng refs/heads/main stale update\n"
        }));
        out.extend(b"0000");
        out
    }
    fn reply(kind: WriteRequestKind, body: Vec<u8>) -> WriteHttpReply {
        WriteHttpReply {
            status: 200,
            content_type: Some(kind.result_type().into()),
            content_encoding: None,
            body,
        }
    }
    struct Fake {
        replies: VecDeque<Result<WriteHttpReply, GitWriteError>>,
        calls: Vec<WriteRequestKind>,
    }
    impl Fake {
        fn new(replies: impl IntoIterator<Item = Result<WriteHttpReply, GitWriteError>>) -> Self {
            Self {
                replies: replies.into_iter().collect(),
                calls: vec![],
            }
        }
    }
    impl WriteTransport for Fake {
        fn send(&mut self, request: WriteHttpRequest<'_>) -> Result<WriteHttpReply, GitWriteError> {
            assert_eq!(
                request.url(),
                match request.kind {
                    WriteRequestKind::ReceiveAdvertisement =>
                        "https://github.com/fixture-owner/fixture-repo.git/info/refs?service=git-receive-pack",
                    WriteRequestKind::ReceivePack =>
                        "https://github.com/fixture-owner/fixture-repo.git/git-receive-pack",
                }
            );
            let decoded = base64::engine::general_purpose::STANDARD
                .decode(request.authorization.strip_prefix("Basic ").unwrap())
                .unwrap();
            assert!(decoded == format!("{USER}:{TOKEN}").as_bytes());
            assert!(!request.url().contains(TOKEN));
            assert!(
                !request
                    .body
                    .windows(TOKEN.len())
                    .any(|w| w == TOKEN.as_bytes())
            );
            if request.kind == WriteRequestKind::ReceiveAdvertisement {
                assert!(request.body.is_empty());
            } else {
                let len =
                    usize::from_str_radix(std::str::from_utf8(&request.body[..4]).unwrap(), 16)
                        .unwrap();
                assert!(
                    std::str::from_utf8(&request.body[4..len])
                        .unwrap()
                        .ends_with(" refs/heads/main\0report-status\n")
                );
                assert_eq!(&request.body[len..len + 4], b"0000");
                assert_eq!(&request.body[len + 4..len + 8], b"PACK");
            }
            self.calls.push(request.kind);
            self.replies
                .pop_front()
                .expect("unexpected additional request")
        }
    }
    fn valid_ad() -> WriteHttpReply {
        reply(
            WriteRequestKind::ReceiveAdvertisement,
            ad_at("refs/heads/main", old()),
        )
    }
    #[test]
    fn accepted_report_and_independent_new_tip_observation_separate() {
        let intent = approved("replacement", "fixture update");
        let target = scope(&intent);
        let new = target.reviewed_new_oid.to_owned();
        let digest = target.approved_digest.to_owned();
        let g = grant(&intent);
        let mut fake = Fake::new([
            Ok(valid_ad()),
            Ok(reply(WriteRequestKind::ReceivePack, report(true))),
            Ok(reply(
                WriteRequestKind::ReceiveAdvertisement,
                ad_at("refs/heads/main", &new),
            )),
        ]);
        let result = execute_with_transport(g, intent, &mut fake).unwrap();
        assert_eq!(result.report(), GitWriteReport::ReportedAccepted);
        assert_eq!(
            result.observation(),
            GitWriteRefObservation::MatchesReviewedNew
        );
        assert_eq!(result.owner(), OWNER);
        assert_eq!(result.repo(), REPO);
        assert_eq!(result.branch(), BRANCH);
        assert_eq!(result.path(), PATH);
        assert_eq!(result.old_oid(), old());
        assert_eq!(result.new_oid(), new);
        assert_eq!(result.approved_digest(), digest);
        assert_eq!(
            fake.calls,
            [
                WriteRequestKind::ReceiveAdvertisement,
                WriteRequestKind::ReceivePack,
                WriteRequestKind::ReceiveAdvertisement
            ]
        );
    }
    #[test]
    fn accepted_report_never_implies_tip_observed_and_no_second_post() {
        for (followup, expected) in [
            (
                Ok(reply(
                    WriteRequestKind::ReceiveAdvertisement,
                    ad_at("refs/heads/main", old()),
                )),
                GitWriteRefObservation::MatchesReviewedOld,
            ),
            (
                Ok(reply(
                    WriteRequestKind::ReceiveAdvertisement,
                    ad_at(
                        "refs/heads/main",
                        "a111111111111111111111111111111111111111",
                    ),
                )),
                GitWriteRefObservation::DifferentTip,
            ),
            (
                Ok(reply(
                    WriteRequestKind::ReceiveAdvertisement,
                    ad_at("refs/heads/other", old()),
                )),
                GitWriteRefObservation::MissingBranch,
            ),
            (
                Ok(reply(
                    WriteRequestKind::ReceiveAdvertisement,
                    b"bad ad".to_vec(),
                )),
                GitWriteRefObservation::Unavailable,
            ),
            (
                Err(GitWriteError::Transport),
                GitWriteRefObservation::Unavailable,
            ),
        ] {
            let intent = approved("replacement", "fixture update");
            let g = grant(&intent);
            let mut fake = Fake::new([
                Ok(valid_ad()),
                Ok(reply(WriteRequestKind::ReceivePack, report(true))),
                followup,
            ]);
            let result = execute_with_transport(g, intent, &mut fake).unwrap();
            assert_eq!(result.report(), GitWriteReport::ReportedAccepted);
            assert_eq!(result.observation(), expected);
            assert_eq!(
                fake.calls,
                [
                    WriteRequestKind::ReceiveAdvertisement,
                    WriteRequestKind::ReceivePack,
                    WriteRequestKind::ReceiveAdvertisement
                ]
            );
        }
    }
    #[test]
    fn post_failure_unknown_no_followup_or_retry_and_valid_rejection_is_distinct() {
        let mut bads = vec![
            Err(GitWriteError::Transport),
            Ok(reply(WriteRequestKind::ReceivePack, b"malformed".to_vec())),
        ];
        for status in [302, 401, 403, 429, 500] {
            let mut bad = reply(WriteRequestKind::ReceivePack, TOKEN.as_bytes().to_vec());
            bad.status = status;
            bads.push(Ok(bad));
        }
        let mut mime = reply(WriteRequestKind::ReceivePack, report(true));
        mime.content_type = Some("text/html".into());
        bads.push(Ok(mime));
        bads.push(Ok(reply(WriteRequestKind::ReceivePack, vec![0; 65537])));
        let wrong = String::from_utf8(report(true))
            .unwrap()
            .replace("refs/heads/main", "refs/heads/evil");
        bads.push(Ok(reply(WriteRequestKind::ReceivePack, wrong.into_bytes())));
        for bad in bads {
            let intent = approved("replacement", "fixture update");
            let g = grant(&intent);
            let mut fake = Fake::new([Ok(valid_ad()), bad]);
            let result = execute_with_transport(g, intent, &mut fake).unwrap();
            assert_eq!(result.report(), GitWriteReport::Unknown);
            assert_eq!(result.observation(), GitWriteRefObservation::NotAttempted);
            assert_eq!(
                fake.calls,
                [
                    WriteRequestKind::ReceiveAdvertisement,
                    WriteRequestKind::ReceivePack
                ]
            );
        }
        let intent = approved("replacement", "fixture update");
        let g = grant(&intent);
        let mut fake = Fake::new([
            Ok(valid_ad()),
            Ok(reply(WriteRequestKind::ReceivePack, report(false))),
        ]);
        let result = execute_with_transport(g, intent, &mut fake).unwrap();
        assert_eq!(result.report(), GitWriteReport::ReportedRejected);
        assert_eq!(result.observation(), GitWriteRefObservation::NotAttempted);
        assert_eq!(
            fake.calls,
            [
                WriteRequestKind::ReceiveAdvertisement,
                WriteRequestKind::ReceivePack
            ]
        );
    }
    #[test]
    fn stale_advertisement_or_mismatched_grant_never_posts() {
        let intent = approved("replacement", "fixture update");
        let g = grant(&intent);
        let mut fake = Fake::new([Ok(reply(
            WriteRequestKind::ReceiveAdvertisement,
            ad_at(
                "refs/heads/main",
                "1111111111111111111111111111111111111111",
            ),
        ))]);
        assert!(execute_with_transport(g, intent, &mut fake).is_err());
        assert_eq!(fake.calls, [WriteRequestKind::ReceiveAdvertisement]);
        let intent = approved("replacement", "fixture update");
        let s = scope(&intent);
        let g = authorize_github_single_note_write(
            GitWriteScope {
                repo: "other-repo",
                ..s
            },
            creds(),
        )
        .unwrap();
        let mut fake = Fake::new([]);
        assert_eq!(
            execute_with_transport(g, intent, &mut fake).err().unwrap(),
            GitWriteError::ReviewMismatch
        );
        assert!(fake.calls.is_empty());
        let intent = approved("replacement", "fixture update");
        let s = scope(&intent);
        let g = authorize_github_single_note_write(
            GitWriteScope {
                approved_digest: &"1".repeat(64),
                ..s
            },
            creds(),
        )
        .unwrap();
        let mut fake = Fake::new([]);
        assert!(execute_with_transport(g, intent, &mut fake).is_err());
        assert!(fake.calls.is_empty());
    }
    #[test]
    fn malicious_or_denied_advertisement_is_preflight_error_without_post() {
        let mut bad_replies = Vec::new();
        for status in [302, 401, 403, 429, 500] {
            let mut bad = valid_ad();
            bad.status = status;
            bad_replies.push(bad);
        }
        let mut mime = valid_ad();
        mime.content_type = Some("text/html".into());
        bad_replies.push(mime);
        bad_replies.push(reply(
            WriteRequestKind::ReceiveAdvertisement,
            ad_at("refs/heads/other", old()),
        ));
        bad_replies.push(reply(
            WriteRequestKind::ReceiveAdvertisement,
            ad_at("refs/heads/ghp_fixture", old()),
        ));
        bad_replies.push(reply(
            WriteRequestKind::ReceiveAdvertisement,
            ad_at(&format!("refs/heads/{TOKEN}"), old()),
        ));
        let no_cap = String::from_utf8(ad_at("refs/heads/main", old()))
            .unwrap()
            .replace("report-status ", "report-statux ");
        bad_replies.push(reply(
            WriteRequestKind::ReceiveAdvertisement,
            no_cap.into_bytes(),
        ));
        bad_replies.push(reply(
            WriteRequestKind::ReceiveAdvertisement,
            vec![0; MAX_ADVERTISEMENT_BYTES + 1],
        ));
        for bad in bad_replies {
            let intent = approved("replacement", "fixture update");
            let grant = grant(&intent);
            let mut fake = Fake::new([Ok(bad)]);
            let error = execute_with_transport(grant, intent, &mut fake)
                .err()
                .unwrap();
            assert!(!error.to_string().contains(TOKEN));
            assert_eq!(fake.calls, [WriteRequestKind::ReceiveAdvertisement]);
        }
    }

    #[test]
    fn credential_echo_in_post_report_is_unknown_without_retry() {
        let intent = approved("replacement", "fixture update");
        let g = grant(&intent);
        let mut response = pkt("unpack ok\n");
        response.extend(pkt(&format!("ng refs/heads/main {TOKEN}\n")));
        response.extend(b"0000");
        let mut fake = Fake::new([
            Ok(valid_ad()),
            Ok(reply(WriteRequestKind::ReceivePack, response)),
        ]);
        let result = execute_with_transport(g, intent, &mut fake).unwrap();
        assert_eq!(result.report(), GitWriteReport::Unknown);
        assert_eq!(result.observation(), GitWriteRefObservation::NotAttempted);
        assert_eq!(
            fake.calls,
            [
                WriteRequestKind::ReceiveAdvertisement,
                WriteRequestKind::ReceivePack
            ]
        );
    }

    #[test]
    fn credential_in_unchanged_tree_entry_is_rejected_before_any_request() {
        use std::{
            fs,
            io::Write,
            process::{Command, Stdio},
        };
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str], input: &[u8]| -> Vec<u8> {
            let mut child = Command::new("git")
                .current_dir(dir.path())
                .args(args)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_AUTHOR_NAME", "Fixture")
                .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
                .env("GIT_COMMITTER_NAME", "Fixture")
                .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
                .env_remove("GIT_PROTOCOL")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(input).unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success());
            out.stdout
        };
        git(&["init", "-q", "-b", "main", "--object-format=sha1"], b"");
        fs::write(dir.path().join(PATH), b"old note").unwrap();
        // Synthetic token in an unchanged non-note filename is retained in
        // the replacement tree. Scanning only the new blob would miss it.
        fs::write(dir.path().join(format!("{TOKEN}.txt")), b"other").unwrap();
        git(&["add", "-A"], b"");
        git(&["commit", "-qm", "fixture"], b"");
        let tip = String::from_utf8(git(&["rev-parse", "HEAD"], b""))
            .unwrap()
            .trim()
            .to_owned();
        let blob = String::from_utf8(git(&["rev-parse", "HEAD:Note.md"], b""))
            .unwrap()
            .trim()
            .to_owned();
        let mut ad = b"001e# service=git-upload-pack\n0000".to_vec();
        ad.extend(git(
            &["upload-pack", "--stateless-rpc", "--advertise-refs", "."],
            b"",
        ));
        let request = prepare_shallow_branch_fetch(&ad, BRANCH).unwrap();
        let response = git(&["upload-pack", "--stateless-rpc", "."], request.as_bytes());
        let envelope = verify_fetch_envelope(&request, &response).unwrap();
        let pack = decode_fetch_pack(&request, &envelope).unwrap();
        let plan = prepare_git_note_write_plan(
            &pack,
            GitNoteWriteSelection {
                owner: OWNER,
                repo: REPO,
                branch: BRANCH,
                reviewed_old_commit: &tip,
                path: PATH,
                reviewed_old_blob: &blob,
            },
            "replacement",
            GitCommitReview {
                author_name: "Fixture",
                author_email: "fixture@example.invalid",
                unix_seconds: 1700000000,
                timezone: "+0000",
                message: "fixture update",
            },
        )
        .unwrap();
        let digest = plan.digest().to_owned();
        let intent = plan
            .confirm(
                &digest,
                GitWriteLease {
                    owner: OWNER,
                    repo: REPO,
                    branch: BRANCH,
                    observed_tip: &tip,
                },
            )
            .unwrap();
        let g = grant(&intent);
        let mut fake = Fake::new([]);
        assert_eq!(
            execute_with_transport(g, intent, &mut fake).err().unwrap(),
            GitWriteError::CredentialInPlan
        );
        assert!(fake.calls.is_empty());
    }

    #[test]
    fn encoded_basic_payload_in_approved_note_or_commit_never_reaches_transport() {
        let authorization = creds().authorization();
        let encoded = authorization.strip_prefix("Basic ").unwrap();
        for (body, message) in [
            (
                format!("replacement {encoded}"),
                "fixture update".to_owned(),
            ),
            (
                "replacement".to_owned(),
                format!("fixture update {encoded}"),
            ),
        ] {
            let intent = approved(&body, &message);
            let grant = grant(&intent);
            let mut fake = Fake::new([
                Ok(valid_ad()),
                Ok(reply(WriteRequestKind::ReceivePack, report(false))),
            ]);
            assert_eq!(
                execute_with_transport(grant, intent, &mut fake).err(),
                Some(GitWriteError::CredentialInPlan)
            );
            assert!(fake.calls.is_empty());
        }
    }

    #[test]
    fn encoded_basic_payload_in_scope_or_preflight_advertisement_never_posts() {
        let authorization = creds().authorization();
        let encoded = authorization.strip_prefix("Basic ").unwrap();
        let intent = approved("replacement", "fixture update");
        let branch = format!("topic/{encoded}");
        let path = format!("Docs/{encoded}.md");
        for scope in [
            GitWriteScope {
                branch: &branch,
                ..scope(&intent)
            },
            GitWriteScope {
                path: &path,
                ..scope(&intent)
            },
        ] {
            assert_eq!(
                authorize_github_single_note_write(scope, creds()).err(),
                Some(GitWriteError::CredentialInPlan)
            );
        }
        let mut ad = RECEIVE_SERVICE_PREFIX.to_vec();
        ad.extend(pkt(&format!(
            "{} refs/heads/main\0report-status object-format=sha1 agent=fixture\n",
            old()
        )));
        ad.extend(pkt(&format!("{} refs/heads/{branch}\n", old())));
        ad.extend(b"0000");
        let grant = grant(&intent);
        let mut fake = Fake::new([
            Ok(reply(WriteRequestKind::ReceiveAdvertisement, ad)),
            Ok(reply(WriteRequestKind::ReceivePack, report(false))),
        ]);
        assert_eq!(
            execute_with_transport(grant, intent, &mut fake).err(),
            Some(GitWriteError::UnsafeResponse)
        );
        assert_eq!(fake.calls, [WriteRequestKind::ReceiveAdvertisement]);
    }

    #[test]
    fn encoded_basic_payload_in_post_report_is_unknown_and_after_read_is_unavailable() {
        let authorization = creds().authorization();
        let encoded = authorization.strip_prefix("Basic ").unwrap();
        let intent = approved("replacement", "fixture update");
        let g = grant(&intent);
        let mut response = pkt("unpack ok\n");
        response.extend(pkt(&format!("ng refs/heads/main {encoded}\n")));
        response.extend(b"0000");
        let mut fake = Fake::new([
            Ok(valid_ad()),
            Ok(reply(WriteRequestKind::ReceivePack, response)),
        ]);
        let result = execute_with_transport(g, intent, &mut fake).unwrap();
        assert_eq!(result.report(), GitWriteReport::Unknown);
        assert_eq!(result.observation(), GitWriteRefObservation::NotAttempted);
        assert_eq!(
            fake.calls,
            [
                WriteRequestKind::ReceiveAdvertisement,
                WriteRequestKind::ReceivePack
            ]
        );

        let intent = approved("replacement", "fixture update");
        let g = grant(&intent);
        let mut ad = RECEIVE_SERVICE_PREFIX.to_vec();
        ad.extend(pkt(&format!(
            "{} refs/heads/main\0report-status object-format=sha1 agent={encoded}\n",
            intent.intent().new_oid()
        )));
        ad.extend(b"0000");
        let mut fake = Fake::new([
            Ok(valid_ad()),
            Ok(reply(WriteRequestKind::ReceivePack, report(true))),
            Ok(reply(WriteRequestKind::ReceiveAdvertisement, ad)),
        ]);
        let result = execute_with_transport(g, intent, &mut fake).unwrap();
        assert_eq!(result.report(), GitWriteReport::ReportedAccepted);
        assert_eq!(result.observation(), GitWriteRefObservation::Unavailable);
        assert_eq!(
            fake.calls,
            [
                WriteRequestKind::ReceiveAdvertisement,
                WriteRequestKind::ReceivePack,
                WriteRequestKind::ReceiveAdvertisement
            ]
        );
    }

    #[test]
    fn no_current_credential_bytes_in_approved_objects_or_scope() {
        for (body, message) in [
            ("text fixture-only-write-token inside", "fixture update"),
            ("replacement", "message fixture-only-write-token inside"),
        ] {
            let intent = approved(body, message);
            let g = grant(&intent);
            let mut fake = Fake::new([]);
            let err = execute_with_transport(g, intent, &mut fake).err().unwrap();
            assert_eq!(err, GitWriteError::CredentialInPlan);
            assert!(!err.to_string().contains(TOKEN));
            assert!(fake.calls.is_empty());
        }
        let intent = approved("replacement", "fixture update");
        let s = scope(&intent);
        assert!(
            authorize_github_single_note_write(
                GitWriteScope {
                    owner: "prefix-fixture-only-write-token",
                    ..s
                },
                creds()
            )
            .is_err()
        );
        assert!(
            authorize_github_single_note_write(
                GitWriteScope {
                    repo: "github_pat_fixture",
                    ..s
                },
                creds()
            )
            .is_err()
        );
        assert!(
            authorize_github_single_note_write(
                GitWriteScope {
                    branch: "topic/ghp_fixture",
                    ..s
                },
                creds()
            )
            .is_err()
        );
        let secret_digest = intent.digest().to_owned();
        let bad_credentials = GitWriteCredentials::new(USER, secret_digest).unwrap();
        assert!(authorize_github_single_note_write(s, bad_credentials).is_err());
    }
}
