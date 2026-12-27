//! Opt-in, one-shot, credentialed GitHub smart-HTTP read operations.
//!
//! Only a caller who has separately obtained permission and a scoped token
//! may create a grant. The app restricts requests to the exact repository and
//! operation; it cannot introspect the token's GitHub permissions. No secret
//! source discovery, persistence, login/OAuth, retry, push, or checkout exists.
//! The result is not public-fetch attestation, signature or live branch proof.
//!
//! Credential safety: the owned token and our Basic-header construction buffers
//! are zeroized on drop. HTTP/TLS internals and caller-owned copies may still
//! retain bytes; this is not a secure-memory-erasure guarantee. Ureq-proto
//! traces raw HTTP frames, so this opt-in build statically disables Rust log
//! macros (including dependency traces) and the adapter checks that invariant.
#![forbid(unsafe_code)]

use crate::{
    git_fetch::{
        DecodedPack, MAX_PACK_BYTES, MAX_SHALLOW_RESPONSE_OVERHEAD, PackObjectKind,
        decode_fetch_pack, prepare_shallow_branch_fetch, verify_fetch_envelope,
    },
    git_note_review::{GitNoteSelection, display_note_body, validate_note_body},
    git_remote::{
        MAX_ADVERTISEMENT_BYTES, RemoteRefs, is_credential_shaped_git_label,
        parse_guarded_advertisement, parse_guarded_sha1_advertisement, public_github_endpoint,
    },
    git_tree::{VerifiedTreeSnapshot, validate_wanted_tree},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::time::Duration;
use thiserror::Error;
use zeroize::Zeroizing;

const MAX_TOKEN_BYTES: usize = 512;
const MAX_USERNAME_BYTES: usize = 39;
const MAX_RESPONSE_HEADERS_BYTES: usize = 16 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Sanitized failure categories only. No provider body, header value, URL,
/// credential, or third-party error details are retained.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum GitAuthError {
    #[error("invalid authorized Git repository, branch, or reviewed commit")]
    InvalidScope,
    #[error("invalid ephemeral Git credentials")]
    InvalidCredential,
    #[error("Git credentials rejected or access forbidden")]
    Unauthorized,
    #[error("Git provider rate limit reached; no request retried")]
    RateLimited,
    #[error("Git repository or service unavailable")]
    Unavailable,
    #[error("unsafe or unsupported authenticated Git response")]
    UnsafeResponse,
    #[error("authenticated Git response exceeds byte limit")]
    ResponseTooLarge,
    #[error("invalid or unsupported Git reference advertisement")]
    UnsupportedAdvertisement,
    #[error("advertised Git branch changed; review the current tip again")]
    StaleReviewedTip,
    #[error("authenticated Git pack failed integrity or scope validation")]
    InvalidPack,
    #[error("authenticated Git note selection or content failed validation")]
    InvalidNote,
    #[error("authenticated Git note approval does not match reviewed digest")]
    ReviewMismatch,
    #[error("authenticated Git root tree failed validation")]
    InvalidTree,
    #[error("authenticated Git HTTPS transport failed")]
    Transport,
    #[error("authenticated Git requires statically disabled wire logging")]
    LoggingUnsafe,
}

/// Caller-provided ephemeral username and token. No Debug, Clone, Serialize,
/// accessor or credential-source lookup. Move into one explicit operation.
///
/// ```compile_fail
/// use rescue_core::git_authenticated_transport::GitReadCredentials;
/// fn attempt_log(credentials: &GitReadCredentials) {
///     let _ = format!("{credentials:?}");
/// }
/// ```
pub struct GitReadCredentials {
    username: Zeroizing<String>,
    token: Zeroizing<String>,
}

impl GitReadCredentials {
    /// Use a provider-issued GitHub token scoped to the intended repository
    /// and read access. This validates the input envelope, not remote account
    /// identity or token permissions. The caller owns any pre-existing copies.
    pub fn new(username: &str, token: String) -> Result<Self, GitAuthError> {
        let token = Zeroizing::new(token);
        if username.is_empty()
            || username.len() > MAX_USERNAME_BYTES
            || !username
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || token.is_empty()
            || token.len() > MAX_TOKEN_BYTES
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err(GitAuthError::InvalidCredential);
        }
        Ok(Self {
            username: Zeroizing::new(username.to_owned()),
            token,
        })
    }

    fn authorization(&self) -> Zeroizing<String> {
        let len = self.username.len() + 1 + self.token.len();
        let mut basic = Zeroizing::new(Vec::with_capacity(len));
        basic.extend_from_slice(self.username.as_bytes());
        basic.push(b':');
        basic.extend_from_slice(self.token.as_bytes());
        // Reserve the full capacity up front to avoid reallocating partially
        // encoded credential bytes before zeroizing the temporary buffer.
        let mut header = Zeroizing::new(String::with_capacity(6 + len.div_ceil(3) * 4));
        header.push_str("Basic ");
        STANDARD.encode_string(basic.as_slice(), &mut header);
        header
    }
}

struct RepoScope {
    owner: String,
    repo: String,
    discovery_url: String,
    upload_url: String,
}
impl RepoScope {
    fn new(owner: &str, repo: &str) -> Result<Self, GitAuthError> {
        let discovery_url =
            public_github_endpoint(owner, repo).map_err(|_| GitAuthError::InvalidScope)?;
        let prefix = discovery_url
            .strip_suffix("/info/refs?service=git-upload-pack")
            .ok_or(GitAuthError::InvalidScope)?;
        let upload_url = format!("{prefix}/git-upload-pack");
        Ok(Self {
            owner: owner.to_owned(),
            repo: repo.to_owned(),
            discovery_url,
            upload_url,
        })
    }
}

fn valid_branch(branch: &str) -> bool {
    !branch.is_empty()
        && branch.len() <= 245
        && branch.is_ascii()
        && !branch.chars().any(char::is_control)
        && gix_validate::reference::name(format!("refs/heads/{branch}").as_bytes().into()).is_ok()
}

fn valid_oid(oid: &str) -> bool {
    oid.len() == 40
        && !oid.bytes().all(|b| b == b'0')
        && oid
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Linear, bounded substring search. Prefix table depends only on the
/// caller-supplied credential length, not on the response size.
pub(crate) fn contains_secret(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    let mut prefix = vec![0usize; needle.len()];
    let mut matched = 0;
    for i in 1..needle.len() {
        while matched > 0 && needle[i] != needle[matched] {
            matched = prefix[matched - 1];
        }
        if needle[i] == needle[matched] {
            matched += 1;
        }
        prefix[i] = matched;
    }
    matched = 0;
    for byte in haystack {
        while matched > 0 && *byte != needle[matched] {
            matched = prefix[matched - 1];
        }
        if *byte == needle[matched] {
            matched += 1;
            if matched == needle.len() {
                return true;
            }
        }
    }
    false
}

/// Check the exact Basic credential payload (base64(username:token)), not
/// merely raw token bytes. Match even without the "Basic " prefix, e.g. an
/// echoed credential in a returned branch label or decompressed note. This
/// is a bounded exact echo guard, not a general secret scanner.
fn encoded_basic_echo(bytes: &[u8], credentials: &GitReadCredentials) -> bool {
    let encoded_len = (credentials.username.len() + 1 + credentials.token.len()).div_ceil(3) * 4;
    if bytes.len() < encoded_len {
        return false;
    }
    let authorization = credentials.authorization();
    // authorization() always constructs this prefix, and its owned buffer
    // is zeroized on drop. Do not create a second encoded secret String.
    contains_secret(bytes, &authorization.as_bytes()[6..])
}

/// Long raw token substrings are suspicious. Very short synthetic values
/// use exact metadata-component matching, but a complete Basic credential
/// payload remains sensitive at every length.
fn echoed_secret(bytes: &[u8], credentials: &GitReadCredentials) -> bool {
    (credentials.token.len() >= 8 && contains_secret(bytes, credentials.token.as_bytes()))
        || encoded_basic_echo(bytes, credentials)
}

fn sensitive_metadata(label: &str, credentials: &GitReadCredentials) -> bool {
    credential_in_scope(label, credentials) || echoed_secret(label.as_bytes(), credentials)
}

fn parse_credentialed_advertisement(
    ad: &[u8],
    credentials: &GitReadCredentials,
) -> Result<RemoteRefs, GitAuthError> {
    if echoed_secret(ad, credentials) {
        return Err(GitAuthError::UnsafeResponse);
    }
    let rejected = std::cell::Cell::new(false);
    let result = parse_guarded_advertisement(ad, &|label| {
        let sensitive = sensitive_metadata(label, credentials);
        if sensitive {
            rejected.set(true);
        }
        sensitive
    });
    result.map_err(|_| {
        if rejected.get() {
            GitAuthError::UnsafeResponse
        } else {
            GitAuthError::UnsupportedAdvertisement
        }
    })
}

fn credential_in_scope(label: &str, credentials: &GitReadCredentials) -> bool {
    is_credential_shaped_git_label(label)
        || label
            .split('/')
            .any(|part| part == credentials.token.as_str())
}

/// A consuming grant for one explicit read-only ref discovery. It cannot be
/// converted into a pack-fetch or a write grant.
pub struct AuthorizedGitRefDiscovery {
    scope: RepoScope,
    credentials: GitReadCredentials,
}

/// A consuming grant for one reviewed exact branch and SHA-1 commit. A fresh
/// matching shallow advertisement is required before any upload-pack request.
pub struct AuthorizedGitShallowFetch {
    scope: RepoScope,
    branch: String,
    reviewed_oid: String,
    credentials: GitReadCredentials,
}

/// Bind caller-authorized credentials to one exact repository and one
/// discovery operation. No request is made here.
pub fn authorize_github_ref_discovery(
    owner: &str,
    repo: &str,
    credentials: GitReadCredentials,
) -> Result<AuthorizedGitRefDiscovery, GitAuthError> {
    if owner.len() > 100
        || repo.len() > 100
        || sensitive_metadata(owner, &credentials)
        || sensitive_metadata(repo, &credentials)
    {
        return Err(GitAuthError::InvalidScope);
    }
    let scope = RepoScope::new(owner, repo)?;
    if echoed_secret(scope.discovery_url.as_bytes(), &credentials) {
        return Err(GitAuthError::InvalidScope);
    }
    Ok(AuthorizedGitRefDiscovery { scope, credentials })
}

/// Bind caller-authorized credentials to a single exact reviewed shallow
/// branch tip. No request or credential persistence is performed here.
pub fn authorize_github_shallow_fetch(
    owner: &str,
    repo: &str,
    branch: &str,
    reviewed_oid: &str,
    credentials: GitReadCredentials,
) -> Result<AuthorizedGitShallowFetch, GitAuthError> {
    if owner.len() > 100
        || repo.len() > 100
        || branch.len() > 245
        || sensitive_metadata(owner, &credentials)
        || sensitive_metadata(repo, &credentials)
        || sensitive_metadata(branch, &credentials)
        || sensitive_metadata(reviewed_oid, &credentials)
        || !valid_branch(branch)
        || !valid_oid(reviewed_oid)
    {
        return Err(GitAuthError::InvalidScope);
    }
    let scope = RepoScope::new(owner, repo)?;
    if echoed_secret(scope.discovery_url.as_bytes(), &credentials)
        || echoed_secret(scope.upload_url.as_bytes(), &credentials)
    {
        return Err(GitAuthError::InvalidScope);
    }
    Ok(AuthorizedGitShallowFetch {
        scope,
        branch: branch.to_owned(),
        reviewed_oid: reviewed_oid.to_owned(),
        credentials,
    })
}

/// Separate one-shot read grant for a previously reviewed write identity.
pub struct AuthorizedGitWriteReconciliation {
    scope: ReconciliationScope,
    credentials: GitReadCredentials,
}

struct ReconciliationScope {
    repo_scope: RepoScope,
    branch: String,
    path: String,
    old_oid: String,
    new_oid: String,
    digest: String,
}

/// Sealed branch-tip observation. Matching the reviewed new commit does not
/// establish who updated the branch, nor permission to retry a write.
pub struct AuthenticatedGitReconciliation {
    scope: ReconciliationScope,
    observation: crate::git_authenticated_write_transport::GitWriteRefObservation,
}

impl AuthenticatedGitReconciliation {
    pub fn owner(&self) -> &str {
        &self.scope.repo_scope.owner
    }
    pub fn repo(&self) -> &str {
        &self.scope.repo_scope.repo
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
    pub fn observation(&self) -> crate::git_authenticated_write_transport::GitWriteRefObservation {
        self.observation
    }
}

/// Authorize only a fresh upload-pack advertisement read with ephemeral read
/// credentials. The caller must bind these labels to the original journaled
/// write review; this function validates the envelope, not journal history.
pub fn authorize_github_write_reconciliation(
    scope: crate::git_authenticated_write_transport::GitWriteScope<'_>,
    credentials: GitReadCredentials,
) -> Result<AuthorizedGitWriteReconciliation, GitAuthError> {
    if scope.owner.len() > 100
        || scope.repo.len() > 100
        || !valid_branch(scope.branch)
        || crate::memory_library::validate_source_path(scope.path).is_err()
        || !valid_oid(scope.reviewed_old_oid)
        || !valid_oid(scope.reviewed_new_oid)
        || scope.reviewed_old_oid == scope.reviewed_new_oid
        || scope.approved_digest.len() != 64
        || !scope
            .approved_digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || [
            scope.owner,
            scope.repo,
            scope.branch,
            scope.path,
            scope.reviewed_old_oid,
            scope.reviewed_new_oid,
            scope.approved_digest,
        ]
        .iter()
        .any(|label| sensitive_metadata(label, &credentials))
    {
        return Err(GitAuthError::InvalidScope);
    }
    let repo_scope = RepoScope::new(scope.owner, scope.repo)?;
    if echoed_secret(repo_scope.discovery_url.as_bytes(), &credentials) {
        return Err(GitAuthError::InvalidScope);
    }
    Ok(AuthorizedGitWriteReconciliation {
        scope: ReconciliationScope {
            repo_scope,
            branch: scope.branch.into(),
            path: scope.path.into(),
            old_oid: scope.reviewed_old_oid.into(),
            new_oid: scope.reviewed_new_oid.into(),
            digest: scope.approved_digest.into(),
        },
        credentials,
    })
}

fn reconcile_with_transport(
    grant: AuthorizedGitWriteReconciliation,
    transport: &mut impl Transport,
) -> AuthenticatedGitReconciliation {
    use crate::git_authenticated_write_transport::GitWriteRefObservation::*;
    let authorization = grant.credentials.authorization();
    let observed =
        get_advertisement(&grant.scope.repo_scope, &authorization, transport).and_then(|ad| {
            if echoed_secret(&ad, &grant.credentials) {
                return Err(GitAuthError::UnsafeResponse);
            }
            parse_guarded_sha1_advertisement(&ad, &|label| {
                sensitive_metadata(label, &grant.credentials)
            })
            .map_err(|_| GitAuthError::UnsupportedAdvertisement)
        });
    let observation = match observed {
        Ok(refs) => match refs.branches.get(&grant.scope.branch) {
            Some(oid) if oid == &grant.scope.new_oid => MatchesReviewedNew,
            Some(oid) if oid == &grant.scope.old_oid => MatchesReviewedOld,
            Some(_) => DifferentTip,
            None => MissingBranch,
        },
        Err(_) => Unavailable,
    };
    AuthenticatedGitReconciliation {
        scope: grant.scope,
        observation,
    }
}

/// One read-only GET. All failed or unsafe reads are unavailable, never
/// evidence of a missing branch. No POST, retry, or write authorization.
pub fn reconcile_authenticated_git_write(
    grant: AuthorizedGitWriteReconciliation,
) -> AuthenticatedGitReconciliation {
    reconcile_with_transport(grant, &mut HardenedHttps)
}

#[cfg(test)]
#[allow(dead_code)]
pub(crate) fn journal_fixture_reconciliation(
    intent: &crate::git_write_plan::ApprovedGitWriteIntent,
    observation: crate::git_authenticated_write_transport::GitWriteRefObservation,
) -> AuthenticatedGitReconciliation {
    let update = intent.intent();
    AuthenticatedGitReconciliation {
        scope: ReconciliationScope {
            repo_scope: RepoScope::new(update.owner(), update.repo()).unwrap(),
            branch: update.branch().into(),
            path: intent.path().into(),
            old_oid: update.old_oid().into(),
            new_oid: update.new_oid().into(),
            digest: intent.digest().into(),
        },
        observation,
    }
}

/// Separate exact selected-note grant, not interchangeable with metadata-only
/// snapshot authorization or any write grant.
pub struct AuthorizedGitNoteFetch {
    snapshot: AuthorizedGitShallowFetch,
    path: String,
    blob_id: String,
}

/// Caller-selected immutable identity, not a public or local-origin artifact.
#[derive(serde::Serialize)]
struct AuthenticatedNoteSource {
    owner: String,
    repo: String,
    branch: String,
    commit_id: String,
    root_tree_id: String,
    path: String,
    blob_id: String,
}

struct AuthenticatedNoteContent {
    source: AuthenticatedNoteSource,
    body: String,
    digest: String,
}

/// Ephemeral, exact authenticated read review. No public/local-origin
/// conversion, Debug or Serialize, persistence, or write authorization.
///
/// ```compile_fail
/// use rescue_core::git_authenticated_transport::AuthenticatedGitNoteReview;
/// fn log_private_note(review: &AuthenticatedGitNoteReview) {
///     let _ = format!("{review:?}");
/// }
/// ```
///
/// ```compile_fail
/// use rescue_core::{git_authenticated_transport::ApprovedAuthenticatedGitNote, git_note_review::ApprovedGitNote};
/// fn relabel(note: ApprovedAuthenticatedGitNote) -> ApprovedGitNote {
///     note.into()
/// }
/// ```
pub struct AuthenticatedGitNoteReview(AuthenticatedNoteContent);
/// Approval only confirms review of these exact immutable bytes; no import.
pub struct ApprovedAuthenticatedGitNote(AuthenticatedNoteContent);

macro_rules! authenticated_note_accessors {
    () => {
        pub fn owner(&self) -> &str {
            &self.0.source.owner
        }
        pub fn repo(&self) -> &str {
            &self.0.source.repo
        }
        pub fn branch(&self) -> &str {
            &self.0.source.branch
        }
        pub fn commit_id(&self) -> &str {
            &self.0.source.commit_id
        }
        pub fn root_tree_id(&self) -> &str {
            &self.0.source.root_tree_id
        }
        pub fn path(&self) -> &str {
            &self.0.source.path
        }
        pub fn blob_id(&self) -> &str {
            &self.0.source.blob_id
        }
        pub fn body(&self) -> &str {
            &self.0.body
        }
        pub fn digest(&self) -> &str {
            &self.0.digest
        }
        pub fn byte_count(&self) -> usize {
            self.0.body.len()
        }
    };
}
impl AuthenticatedGitNoteReview {
    authenticated_note_accessors!();
    /// Reversible plain-text rendering; paginate the whole untrusted body.
    pub fn display_body(&self) -> String {
        display_note_body(&self.0.body)
    }
    /// Pass separately retained approval digest only after reviewing full body.
    pub fn confirm(
        self,
        approved_digest: &str,
    ) -> Result<ApprovedAuthenticatedGitNote, GitAuthError> {
        if self.0.digest != approved_digest {
            return Err(GitAuthError::ReviewMismatch);
        }
        Ok(ApprovedAuthenticatedGitNote(self.0))
    }
}
impl ApprovedAuthenticatedGitNote {
    authenticated_note_accessors!();
}

/// Bind exact selected path and blob ID to fresh shallow retrieval. The
/// provider-issued read credential is consumed, not exposed or persisted.
pub fn authorize_github_note_fetch(
    selection: GitNoteSelection<'_>,
    credentials: GitReadCredentials,
) -> Result<AuthorizedGitNoteFetch, GitAuthError> {
    if crate::memory_library::validate_source_path(selection.path).is_err()
        || !valid_oid(selection.blob_id)
        || [
            selection.owner,
            selection.repo,
            selection.branch,
            selection.commit_id,
            selection.path,
            selection.blob_id,
        ]
        .iter()
        .any(|label| sensitive_metadata(label, &credentials))
    {
        return Err(GitAuthError::InvalidScope);
    }
    let snapshot = authorize_github_shallow_fetch(
        selection.owner,
        selection.repo,
        selection.branch,
        selection.commit_id,
        credentials,
    )?;
    Ok(AuthorizedGitNoteFetch {
        snapshot,
        path: selection.path.into(),
        blob_id: selection.blob_id.into(),
    })
}

/// Repository-labelled observation from an explicit credentialed request.
/// Neither private-repo status nor actual server enforcement of the token is
/// inferred merely because a credential was supplied.
pub struct AuthenticatedGitRefs {
    scope: RepoScope,
    refs: RemoteRefs,
}
impl AuthenticatedGitRefs {
    pub fn owner(&self) -> &str {
        &self.scope.owner
    }
    pub fn repo(&self) -> &str {
        &self.scope.repo
    }
    pub fn refs(&self) -> &RemoteRefs {
        &self.refs
    }
}

/// Bounded selected-tree metadata from the exact reviewed credentialed
/// shallow snapshot. Inflated pack and unselected bodies are dropped; this
/// is not a local checkout, persistent import, or public-origin evidence.
pub struct AuthenticatedGitSnapshot {
    scope: RepoScope,
    branch: String,
    commit_id: String,
    object_count: usize,
    snapshot: VerifiedTreeSnapshot,
}
impl AuthenticatedGitSnapshot {
    pub fn owner(&self) -> &str {
        &self.scope.owner
    }
    pub fn repo(&self) -> &str {
        &self.scope.repo
    }
    pub fn branch(&self) -> &str {
        &self.branch
    }
    pub fn commit_id(&self) -> &str {
        &self.commit_id
    }
    pub fn object_count(&self) -> usize {
        self.object_count
    }
    pub fn snapshot(&self) -> &VerifiedTreeSnapshot {
        &self.snapshot
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RequestKind {
    Advertisement,
    ShallowPack,
}
impl RequestKind {
    fn result_type(self) -> &'static str {
        match self {
            Self::Advertisement => "application/x-git-upload-pack-advertisement",
            Self::ShallowPack => "application/x-git-upload-pack-result",
        }
    }
    fn byte_limit(self) -> usize {
        match self {
            Self::Advertisement => MAX_ADVERTISEMENT_BYTES,
            Self::ShallowPack => MAX_PACK_BYTES + MAX_SHALLOW_RESPONSE_OVERHEAD,
        }
    }
}

// The transport seam is module-private; caller code cannot inject a backend
// that receives the authorization header or provide a URL/HTTP verb.
struct HttpRequest<'a> {
    scope: &'a RepoScope,
    kind: RequestKind,
    authorization: &'a str,
    body: &'a [u8],
}
impl HttpRequest<'_> {
    fn url(&self) -> &str {
        match self.kind {
            RequestKind::Advertisement => &self.scope.discovery_url,
            RequestKind::ShallowPack => &self.scope.upload_url,
        }
    }
}

struct HttpReply {
    status: u16,
    content_type: Option<String>,
    content_encoding: Option<String>,
    body: Vec<u8>,
}

trait Transport {
    fn send(&mut self, request: HttpRequest<'_>) -> Result<HttpReply, GitAuthError>;
}

fn validate_reply_metadata(
    kind: RequestKind,
    status: u16,
    content_type: Option<&str>,
    content_encoding: Option<&str>,
) -> Result<(), GitAuthError> {
    match status {
        200 => {}
        300..=399 => return Err(GitAuthError::UnsafeResponse),
        401 | 403 => return Err(GitAuthError::Unauthorized),
        429 => return Err(GitAuthError::RateLimited),
        _ => return Err(GitAuthError::Unavailable),
    }
    if !content_type.is_some_and(|ty| ty.eq_ignore_ascii_case(kind.result_type()))
        || content_encoding.is_some_and(|encoding| !encoding.eq_ignore_ascii_case("identity"))
    {
        return Err(GitAuthError::UnsafeResponse);
    }
    Ok(())
}

fn validated_body(kind: RequestKind, reply: HttpReply) -> Result<Vec<u8>, GitAuthError> {
    validate_reply_metadata(
        kind,
        reply.status,
        reply.content_type.as_deref(),
        reply.content_encoding.as_deref(),
    )?;
    if reply.body.len() > kind.byte_limit() {
        return Err(GitAuthError::ResponseTooLarge);
    }
    Ok(reply.body)
}

fn get_advertisement(
    scope: &RepoScope,
    authorization: &str,
    transport: &mut impl Transport,
) -> Result<Vec<u8>, GitAuthError> {
    let kind = RequestKind::Advertisement;
    validated_body(
        kind,
        transport.send(HttpRequest {
            scope,
            kind,
            authorization,
            body: &[],
        })?,
    )
}

fn discover_with_transport(
    grant: AuthorizedGitRefDiscovery,
    transport: &mut impl Transport,
) -> Result<AuthenticatedGitRefs, GitAuthError> {
    let authorization = grant.credentials.authorization();
    let ad = get_advertisement(&grant.scope, &authorization, transport)?;
    let refs = parse_credentialed_advertisement(&ad, &grant.credentials)?;
    drop(authorization);
    drop(grant.credentials);
    Ok(AuthenticatedGitRefs {
        scope: grant.scope,
        refs,
    })
}

fn fetch_verified_pack(
    grant: &AuthorizedGitShallowFetch,
    transport: &mut impl Transport,
) -> Result<(DecodedPack, VerifiedTreeSnapshot), GitAuthError> {
    let authorization = grant.credentials.authorization();
    let ad = get_advertisement(&grant.scope, &authorization, transport)?;
    let refs = parse_credentialed_advertisement(&ad, &grant.credentials)?;
    if refs.branches.get(&grant.branch).map(String::as_str) != Some(grant.reviewed_oid.as_str()) {
        return Err(GitAuthError::StaleReviewedTip);
    }
    let request = prepare_shallow_branch_fetch(&ad, &grant.branch)
        .map_err(|_| GitAuthError::UnsupportedAdvertisement)?;
    if request.object_id() != grant.reviewed_oid || !request.is_shallow() {
        return Err(GitAuthError::StaleReviewedTip);
    }
    let kind = RequestKind::ShallowPack;
    let bytes = validated_body(
        kind,
        transport.send(HttpRequest {
            scope: &grant.scope,
            kind,
            authorization: &authorization,
            body: request.as_bytes(),
        })?,
    )?;
    // No subsequent request needs the Basic header. Retain the ephemeral
    // token only until bounded returned metadata has been checked for echoes.
    drop(authorization);
    if echoed_secret(&bytes, &grant.credentials) {
        return Err(GitAuthError::UnsafeResponse);
    }
    let envelope =
        verify_fetch_envelope(&request, &bytes).map_err(|_| GitAuthError::InvalidPack)?;
    let pack = decode_fetch_pack(&request, &envelope).map_err(|_| GitAuthError::InvalidPack)?;
    if pack.shallow_tip() != Some(grant.reviewed_oid.as_str())
        || pack.wanted_commit() != grant.reviewed_oid
    {
        return Err(GitAuthError::InvalidPack);
    }
    let snapshot = validate_wanted_tree(&pack).map_err(|_| GitAuthError::InvalidTree)?;
    if snapshot.commit_id() != grant.reviewed_oid {
        return Err(GitAuthError::InvalidTree);
    }
    if sensitive_metadata(snapshot.root_tree_id(), &grant.credentials)
        || snapshot.markdown().iter().any(|entry| {
            sensitive_metadata(entry.path(), &grant.credentials)
                || sensitive_metadata(entry.object_id(), &grant.credentials)
        })
    {
        return Err(GitAuthError::UnsafeResponse);
    }
    Ok((pack, snapshot))
}

fn fetch_with_transport(
    grant: AuthorizedGitShallowFetch,
    transport: &mut impl Transport,
) -> Result<AuthenticatedGitSnapshot, GitAuthError> {
    let (pack, snapshot) = fetch_verified_pack(&grant, transport)?;
    Ok(AuthenticatedGitSnapshot {
        scope: grant.scope,
        branch: grant.branch,
        commit_id: grant.reviewed_oid,
        object_count: pack.object_count(),
        snapshot,
    })
}

fn fetch_note_with_transport(
    grant: AuthorizedGitNoteFetch,
    transport: &mut impl Transport,
) -> Result<AuthenticatedGitNoteReview, GitAuthError> {
    let (pack, snapshot) = fetch_verified_pack(&grant.snapshot, transport)?;
    let entry = snapshot
        .markdown()
        .binary_search_by(|entry| entry.path().cmp(&grant.path))
        .ok()
        .map(|index| &snapshot.markdown()[index])
        .filter(|entry| entry.object_id() == grant.blob_id)
        .ok_or(GitAuthError::InvalidNote)?;
    let object = pack
        .get(&grant.blob_id)
        .filter(|obj| obj.kind() == PackObjectKind::Blob)
        .ok_or(GitAuthError::InvalidNote)?;
    let bytes = object.as_bytes();
    if bytes.len() != entry.byte_count() {
        return Err(GitAuthError::InvalidNote);
    }
    // Check decompressed exact selected body, including short tokens; the
    // compressed wire scan alone cannot detect a compressed credential echo.
    // Reject the exact Basic authorization payload too, which can otherwise
    // expose a reversible credential without containing its raw token.
    if contains_secret(bytes, grant.snapshot.credentials.token.as_bytes())
        || encoded_basic_echo(bytes, &grant.snapshot.credentials)
    {
        return Err(GitAuthError::UnsafeResponse);
    }
    let body = validate_note_body(bytes).map_err(|_| GitAuthError::InvalidNote)?;
    let source = AuthenticatedNoteSource {
        owner: grant.snapshot.scope.owner,
        repo: grant.snapshot.scope.repo,
        branch: grant.snapshot.branch,
        commit_id: grant.snapshot.reviewed_oid,
        root_tree_id: snapshot.root_tree_id().into(),
        path: grant.path,
        blob_id: grant.blob_id,
    };
    let material = Zeroizing::new(
        serde_json::to_vec(&("agent-rescue/authenticated-note-review/v1", &source, body))
            .map_err(|_| GitAuthError::InvalidNote)?,
    );
    let digest = blake3::hash(&material).to_hex().to_string();
    Ok(AuthenticatedGitNoteReview(AuthenticatedNoteContent {
        source,
        body: body.into(),
        digest,
    }))
}

/// Fresh exact selected Markdown read. No checkout, local import, or write.
pub fn fetch_authenticated_git_note(
    grant: AuthorizedGitNoteFetch,
) -> Result<AuthenticatedGitNoteReview, GitAuthError> {
    fetch_note_with_transport(grant, &mut HardenedHttps)
}

/// Ureq-proto's raw wire tracing can expose headers. Refuse even a wrongly
/// configured release build; the feature statically unifies log max_level_off.
pub(crate) fn ensure_logging_disabled() -> Result<(), GitAuthError> {
    if log::STATIC_MAX_LEVEL != log::LevelFilter::Off {
        return Err(GitAuthError::LoggingUnsafe);
    }
    Ok(())
}

pub(crate) fn https_config() -> ureq::config::Config {
    ureq::Agent::config_builder()
        .https_only(true)
        .proxy(None)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .max_idle_connections(0)
        .http_status_as_error(false)
        .max_response_header_size(MAX_RESPONSE_HEADERS_BYTES)
        .timeout_global(Some(REQUEST_TIMEOUT))
        // Use explicit public trust roots, never credentials in local
        // netrc, helper, environment, URL, client cert, or custom CA config.
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::WebPki)
                .build(),
        )
        .build()
}

pub(crate) fn unique_header<'a>(
    headers: &'a ureq::http::HeaderMap,
    name: &'static str,
) -> Result<Option<&'a str>, GitAuthError> {
    let values = headers.get_all(name);
    let mut entries = values.iter();
    let first = entries.next();
    if entries.next().is_some() {
        return Err(GitAuthError::UnsafeResponse);
    }
    first
        .map(|value| value.to_str().map_err(|_| GitAuthError::UnsafeResponse))
        .transpose()
}

pub(crate) fn sanitize_http_error(error: ureq::Error) -> GitAuthError {
    match error {
        ureq::Error::BodyExceedsLimit(_) => GitAuthError::ResponseTooLarge,
        ureq::Error::TooManyRedirects | ureq::Error::RedirectFailed => GitAuthError::UnsafeResponse,
        _ => GitAuthError::Transport,
    }
}

struct HardenedHttps;
impl Transport for HardenedHttps {
    fn send(&mut self, request: HttpRequest<'_>) -> Result<HttpReply, GitAuthError> {
        ensure_logging_disabled()?;
        let agent: ureq::Agent = https_config().into();
        let mut authorization = ureq::http::HeaderValue::from_str(request.authorization)
            .map_err(|_| GitAuthError::InvalidCredential)?;
        authorization.set_sensitive(true);
        let mut response = match request.kind {
            RequestKind::Advertisement => agent
                .get(request.url())
                .header("Authorization", authorization)
                .header("Accept", request.kind.result_type())
                .header("Accept-Encoding", "identity")
                .header("Cache-Control", "no-cache, no-store")
                .header("User-Agent", "Agent-Rescue-Authenticated-Read")
                .call(),
            RequestKind::ShallowPack => agent
                .post(request.url())
                .header("Authorization", authorization)
                .header("Accept", request.kind.result_type())
                .header("Content-Type", "application/x-git-upload-pack-request")
                .header("Accept-Encoding", "identity")
                .header("Cache-Control", "no-cache, no-store")
                .header("User-Agent", "Agent-Rescue-Authenticated-Read")
                .send(request.body),
        }
        .map_err(sanitize_http_error)?;

        let status = response.status().as_u16();
        let content_type = unique_header(response.headers(), "content-type")?;
        let content_encoding = unique_header(response.headers(), "content-encoding")?;
        // Reject errors, redirects, wrong content, and encoding before reading
        // any arbitrary provider body. Never log or return header/body details.
        validate_reply_metadata(request.kind, status, content_type, content_encoding)?;
        if let Some(declared) = unique_header(response.headers(), "content-length")? {
            let len = declared
                .parse::<u64>()
                .map_err(|_| GitAuthError::UnsafeResponse)?;
            if len > request.kind.byte_limit() as u64 {
                return Err(GitAuthError::ResponseTooLarge);
            }
        }
        let body = response
            .body_mut()
            .with_config()
            .limit(request.kind.byte_limit() as u64)
            .read_to_vec()
            .map_err(sanitize_http_error)?;
        Ok(HttpReply {
            status,
            content_type: Some(request.kind.result_type().into()),
            content_encoding: None,
            body,
        })
    }
}

/// Execute an explicit credentialed one-shot ref discovery against the fixed
/// GitHub origin. No automatic retry, fallback, redirect or token storage.
pub fn discover_authenticated_refs(
    grant: AuthorizedGitRefDiscovery,
) -> Result<AuthenticatedGitRefs, GitAuthError> {
    discover_with_transport(grant, &mut HardenedHttps)
}

/// Execute explicit fresh shallow retrieval of the exact reviewed tip,
/// validating pack contents and selected tree without retaining note bodies.
pub fn fetch_authenticated_shallow_snapshot(
    grant: AuthorizedGitShallowFetch,
) -> Result<AuthenticatedGitSnapshot, GitAuthError> {
    fetch_with_transport(grant, &mut HardenedHttps)
}

#[cfg(test)]
#[allow(dead_code)]
pub(crate) fn fixture_approved_authenticated_note() -> ApprovedAuthenticatedGitNote {
    tests::fixture_approved_authenticated_note()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    const AD: &[u8] = include_bytes!("../tests/fixtures/upload-pack/shallow-advertisement.bin");
    const RESPONSE: &[u8] = include_bytes!("../tests/fixtures/upload-pack/shallow-response.bin");
    const OWNER: &str = "fixture-owner";
    const REPO: &str = "fixture-repo";
    const TOKEN: &str = "fixture-only-not-a-real-token";
    const USER: &str = "fixture-user";
    fn tip() -> &'static str {
        include_str!("../tests/fixtures/upload-pack/shallow-oid.txt").trim()
    }

    fn credentials() -> GitReadCredentials {
        GitReadCredentials::new(USER, TOKEN.to_owned()).unwrap()
    }
    fn fetch_grant() -> AuthorizedGitShallowFetch {
        authorize_github_shallow_fetch(OWNER, REPO, "main", tip(), credentials()).unwrap()
    }
    fn discovery_grant() -> AuthorizedGitRefDiscovery {
        authorize_github_ref_discovery(OWNER, REPO, credentials()).unwrap()
    }

    struct Fake {
        replies: VecDeque<Result<HttpReply, GitAuthError>>,
        calls: Vec<RequestKind>,
        token: &'static str,
        expected_tip: &'static str,
    }
    impl Fake {
        fn new(replies: impl IntoIterator<Item = Result<HttpReply, GitAuthError>>) -> Self {
            Self {
                replies: replies.into_iter().collect(),
                calls: vec![],
                token: TOKEN,
                expected_tip: tip(),
            }
        }
    }
    impl Transport for Fake {
        fn send(&mut self, request: HttpRequest<'_>) -> Result<HttpReply, GitAuthError> {
            let expected_url = match request.kind {
                RequestKind::Advertisement => {
                    "https://github.com/fixture-owner/fixture-repo.git/info/refs?service=git-upload-pack"
                }
                RequestKind::ShallowPack => {
                    "https://github.com/fixture-owner/fixture-repo.git/git-upload-pack"
                }
            };
            assert_eq!(request.url(), expected_url);
            // Avoid assert_eq! on any credential value, even synthetic.
            let raw = base64::engine::general_purpose::STANDARD
                .decode(request.authorization.strip_prefix("Basic ").unwrap())
                .unwrap();
            assert!(raw == format!("{USER}:{}", self.token).as_bytes());
            assert!(!request.url().contains(TOKEN));
            match request.kind {
                RequestKind::Advertisement => assert!(request.body.is_empty()),
                RequestKind::ShallowPack => assert_eq!(
                    request.body,
                    format!(
                        "003awant {} shallow\n000ddeepen 1\n00000009done\n",
                        self.expected_tip
                    )
                    .as_bytes()
                ),
            }
            self.calls.push(request.kind);
            self.replies
                .pop_front()
                .expect("unexpected retry or extra request")
        }
    }
    fn reply(kind: RequestKind, body: &[u8]) -> HttpReply {
        HttpReply {
            status: 200,
            content_type: Some(kind.result_type().into()),
            content_encoding: None,
            body: body.to_vec(),
        }
    }

    const OTHER: &str = "1111111111111111111111111111111111111111";
    const NEW: &str = "2222222222222222222222222222222222222222";
    const DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    fn reconciliation_scope() -> crate::git_authenticated_write_transport::GitWriteScope<'static> {
        crate::git_authenticated_write_transport::GitWriteScope {
            owner: OWNER,
            repo: REPO,
            branch: "main",
            path: "Note.md",
            reviewed_old_oid: tip(),
            reviewed_new_oid: NEW,
            approved_digest: DIGEST,
        }
    }
    fn reconciliation_grant() -> AuthorizedGitWriteReconciliation {
        authorize_github_write_reconciliation(reconciliation_scope(), credentials()).unwrap()
    }
    fn reconcile_ad(oid: &str, reference: &str, format: &str) -> Vec<u8> {
        let mut ad = b"001e# service=git-upload-pack\n0000".to_vec();
        let line = format!("{oid} {reference}\0object-format={format}\n");
        ad.extend(format!("{:04x}{line}", line.len() + 4).as_bytes());
        ad.extend(b"0000");
        ad
    }
    #[test]
    fn independent_reconciliation_is_one_read_with_exact_review_identity() {
        use crate::git_authenticated_write_transport::GitWriteRefObservation::*;
        for (ad, expected) in [
            (AD.to_vec(), MatchesReviewedOld),
            (
                reconcile_ad(NEW, "refs/heads/main", "sha1"),
                MatchesReviewedNew,
            ),
            (reconcile_ad(OTHER, "refs/heads/main", "sha1"), DifferentTip),
            (
                reconcile_ad(OTHER, "refs/heads/Main", "sha1"),
                MissingBranch,
            ),
            (
                reconcile_ad(&"0".repeat(40), "capabilities^{}", "sha1"),
                MissingBranch,
            ),
            (
                reconcile_ad(&"0".repeat(64), "capabilities^{}", "sha256"),
                Unavailable,
            ),
            (
                reconcile_ad(OTHER, "refs/heads/ghp_fixture", "sha1"),
                Unavailable,
            ),
            (
                reconcile_ad(OTHER, &format!("refs/heads/{TOKEN}"), "sha1"),
                Unavailable,
            ),
            (b"malformed".to_vec(), Unavailable),
        ] {
            let mut fake = Fake::new([Ok(reply(RequestKind::Advertisement, &ad))]);
            let result = reconcile_with_transport(reconciliation_grant(), &mut fake);
            assert_eq!(result.observation(), expected);
            assert_eq!(result.owner(), OWNER);
            assert_eq!(result.repo(), REPO);
            assert_eq!(result.branch(), "main");
            assert_eq!(result.path(), "Note.md");
            assert_eq!(result.old_oid(), tip());
            assert_eq!(result.new_oid(), NEW);
            assert_eq!(result.approved_digest(), DIGEST);
            assert_eq!(fake.calls, [RequestKind::Advertisement]);
        }
    }
    #[test]
    fn reconciliation_denied_or_unsafe_reads_never_imply_missing_or_retry() {
        use crate::git_authenticated_write_transport::GitWriteRefObservation::Unavailable;
        for status in [302, 401, 403, 404, 429, 500] {
            let mut bad = reply(RequestKind::Advertisement, AD);
            bad.status = status;
            let mut fake = Fake::new([Ok(bad)]);
            assert_eq!(
                reconcile_with_transport(reconciliation_grant(), &mut fake).observation(),
                Unavailable
            );
            assert_eq!(fake.calls, [RequestKind::Advertisement]);
        }
        for bad in [
            Err(GitAuthError::Transport),
            Ok(reply(
                RequestKind::Advertisement,
                &vec![0; MAX_ADVERTISEMENT_BYTES + 1],
            )),
            Ok(HttpReply {
                status: 200,
                content_type: Some("text/html".into()),
                content_encoding: None,
                body: AD.to_vec(),
            }),
        ] {
            let mut fake = Fake::new([bad]);
            assert_eq!(
                reconcile_with_transport(reconciliation_grant(), &mut fake).observation(),
                Unavailable
            );
            assert_eq!(fake.calls, [RequestKind::Advertisement]);
        }
    }
    #[test]
    fn reconciliation_rejects_scope_confusion_before_request() {
        let scope = reconciliation_scope();
        for bad in [
            crate::git_authenticated_write_transport::GitWriteScope {
                owner: "evil.invalid/x",
                ..scope
            },
            crate::git_authenticated_write_transport::GitWriteScope {
                branch: "ghp_fixture",
                ..scope
            },
            crate::git_authenticated_write_transport::GitWriteScope {
                path: "../Note.md",
                ..scope
            },
            crate::git_authenticated_write_transport::GitWriteScope {
                path: TOKEN,
                ..scope
            },
            crate::git_authenticated_write_transport::GitWriteScope {
                reviewed_new_oid: tip(),
                ..scope
            },
            crate::git_authenticated_write_transport::GitWriteScope {
                approved_digest: "not-a-digest",
                ..scope
            },
        ] {
            assert!(authorize_github_write_reconciliation(bad, credentials()).is_err());
        }
    }

    #[test]
    fn production_config_has_static_wire_logging_off_and_no_proxy_or_redirect() {
        assert_eq!(log::STATIC_MAX_LEVEL, log::LevelFilter::Off);
        assert!(ensure_logging_disabled().is_ok());
        let config = https_config();
        assert!(config.https_only());
        assert!(config.proxy().is_none());
        assert_eq!(config.max_redirects(), 0);
        assert_eq!(config.max_idle_connections(), 0);
        assert_eq!(config.timeouts().global, Some(REQUEST_TIMEOUT));
        assert_eq!(
            config.max_response_header_size(),
            MAX_RESPONSE_HEADERS_BYTES
        );
        assert!(matches!(
            config.tls_config().root_certs(),
            ureq::tls::RootCerts::WebPki
        ));
        assert!(!config.http_status_as_error());
    }

    #[test]
    fn duplicate_or_malformed_header_is_rejected_and_transport_errors_are_sanitized() {
        let mut headers = ureq::http::HeaderMap::new();
        headers.append(
            "content-type",
            ureq::http::HeaderValue::from_static("application/x-git-upload-pack-result"),
        );
        headers.append(
            "content-type",
            ureq::http::HeaderValue::from_static("text/html"),
        );
        assert_eq!(
            unique_header(&headers, "content-type").err().unwrap(),
            GitAuthError::UnsafeResponse
        );
        assert_eq!(
            sanitize_http_error(ureq::Error::BodyExceedsLimit(1)),
            GitAuthError::ResponseTooLarge
        );
        assert_eq!(
            sanitize_http_error(ureq::Error::TooManyRedirects),
            GitAuthError::UnsafeResponse
        );
        let error = sanitize_http_error(ureq::Error::Io(std::io::Error::other(TOKEN)));
        assert_eq!(error, GitAuthError::Transport);
        assert!(!error.to_string().contains(TOKEN));
    }

    #[test]
    fn upload_pack_errors_never_fall_back_or_retry() {
        for status in [302, 401, 429] {
            let mut bad = reply(RequestKind::ShallowPack, TOKEN.as_bytes());
            bad.status = status;
            let mut fake = Fake::new([Ok(reply(RequestKind::Advertisement, AD)), Ok(bad)]);
            assert!(fetch_with_transport(fetch_grant(), &mut fake).is_err());
            assert_eq!(
                fake.calls,
                [RequestKind::Advertisement, RequestKind::ShallowPack]
            );
        }
        let forged = &RESPONSE[56..]; // same valid pack but missing shallow marker
        let mut fake = Fake::new([
            Ok(reply(RequestKind::Advertisement, AD)),
            Ok(reply(RequestKind::ShallowPack, forged)),
        ]);
        assert_eq!(
            fetch_with_transport(fetch_grant(), &mut fake)
                .err()
                .unwrap(),
            GitAuthError::InvalidPack
        );
        assert_eq!(
            fake.calls,
            [RequestKind::Advertisement, RequestKind::ShallowPack]
        );
    }

    #[test]
    fn exact_grants_and_credentials_only() {
        for invalid in [
            "../repo",
            "https://evil.invalid/repo",
            "repo?service=git-receive-pack",
            "x@evil.invalid",
        ] {
            assert!(authorize_github_ref_discovery(OWNER, invalid, credentials()).is_err());
        }
        for invalid in ["", "../main", "main\n", "main~1"] {
            assert!(
                authorize_github_shallow_fetch(OWNER, REPO, invalid, tip(), credentials()).is_err()
            );
        }
        for invalid in ["", "not-an-oid", "0000000000000000000000000000000000000000"] {
            assert!(
                authorize_github_shallow_fetch(OWNER, REPO, "main", invalid, credentials())
                    .is_err()
            );
        }
        for invalid_user in ["", "user:pass", "user\r\nInjected", "user@example.invalid"] {
            assert!(GitReadCredentials::new(invalid_user, TOKEN.to_owned()).is_err());
        }
        for invalid_token in ["", "token\nheader", "token basic", "💥"] {
            assert!(GitReadCredentials::new(USER, invalid_token.to_owned()).is_err());
        }
        assert!(GitReadCredentials::new(USER, "a".repeat(513)).is_err());
    }

    #[test]
    fn credential_shaped_scope_metadata_is_rejected_before_requests() {
        for bad in [
            "ghp_mock",
            "github_pat_mock",
            "gho_mock",
            "ghu_mock",
            "ghs_mock",
            "ghr_mock",
            "GHP_mock",
            TOKEN,
        ] {
            assert_eq!(
                authorize_github_ref_discovery(bad, REPO, credentials())
                    .err()
                    .unwrap(),
                GitAuthError::InvalidScope
            );
            assert_eq!(
                authorize_github_ref_discovery(OWNER, bad, credentials())
                    .err()
                    .unwrap(),
                GitAuthError::InvalidScope
            );
            let branch = format!("topic/{bad}");
            let error = authorize_github_shallow_fetch(OWNER, REPO, &branch, tip(), credentials())
                .err()
                .unwrap();
            assert_eq!(error, GitAuthError::InvalidScope);
            assert!(!error.to_string().contains(bad));
        }
        let hex_token = "a".repeat(40);
        let creds = GitReadCredentials::new(USER, hex_token.clone()).unwrap();
        assert_eq!(
            authorize_github_shallow_fetch(OWNER, REPO, "main", &hex_token, creds)
                .err()
                .unwrap(),
            GitAuthError::InvalidScope
        );
    }

    #[test]
    fn short_fixture_tokens_require_exact_metadata_and_linear_scan_handles_overlap() {
        let short = GitReadCredentials::new(USER, "a".into()).unwrap();
        assert!(parse_credentialed_advertisement(AD, &short).is_ok());
        let line = format!("{} refs/heads/a\0shallow object-format=sha1\n", tip());
        let mut ad = b"001e# service=git-upload-pack\n0000".to_vec();
        ad.extend_from_slice(format!("{:04x}{line}0000", line.len() + 4).as_bytes());
        assert_eq!(
            parse_credentialed_advertisement(&ad, &short).err().unwrap(),
            GitAuthError::UnsafeResponse
        );
        assert!(contains_secret(b"aaaaaaab", b"aaaab"));
        assert!(!contains_secret(b"aaaaaaa", b"aaaab"));
        assert!(!contains_secret(b"abc", b""));
    }

    #[test]
    fn echoed_credentials_and_credential_shaped_refs_never_become_metadata() {
        fn ad(name: &str, agent: &str) -> Vec<u8> {
            let mut data = b"001e# service=git-upload-pack\n0000".to_vec();
            let line = format!(
                "{} refs/heads/main\0shallow object-format=sha1 agent={agent}\n",
                tip()
            );
            data.extend(format!("{:04x}{line}", line.len() + 4).as_bytes());
            let line = format!("{} {name}\n", tip());
            data.extend(format!("{:04x}{line}", line.len() + 4).as_bytes());
            data.extend(b"0000");
            data
        }
        for ad in [
            ad("refs/heads/ghp_fixture", "fixture"),
            ad("refs/tags/github_pat_fixture", "fixture"),
            ad("refs/heads/topic/fixture-only-not-a-real-token", "fixture"),
            ad("refs/heads/other", TOKEN),
        ] {
            let mut fake = Fake::new([Ok(reply(RequestKind::Advertisement, &ad))]);
            let error = discover_with_transport(discovery_grant(), &mut fake)
                .err()
                .unwrap();
            assert!(!error.to_string().contains(TOKEN));
            assert_eq!(fake.calls, [RequestKind::Advertisement]);
            let mut fake = Fake::new([Ok(reply(RequestKind::Advertisement, &ad))]);
            assert!(fetch_with_transport(fetch_grant(), &mut fake).is_err());
            assert_eq!(fake.calls, [RequestKind::Advertisement]);
        }
    }

    fn selected_note() -> (String, String) {
        let request = prepare_shallow_branch_fetch(AD, "main").unwrap();
        let envelope = verify_fetch_envelope(&request, RESPONSE).unwrap();
        let pack = decode_fetch_pack(&request, &envelope).unwrap();
        let snapshot = validate_wanted_tree(&pack).unwrap();
        (
            snapshot.markdown()[0].object_id().into(),
            snapshot.root_tree_id().into(),
        )
    }
    fn note_selection(blob: &str) -> GitNoteSelection<'_> {
        GitNoteSelection {
            owner: OWNER,
            repo: REPO,
            branch: "main",
            commit_id: tip(),
            path: "Note.md",
            blob_id: blob,
        }
    }
    fn note_fake() -> Fake {
        Fake::new([
            Ok(reply(RequestKind::Advertisement, AD)),
            Ok(reply(RequestKind::ShallowPack, RESPONSE)),
        ])
    }
    pub(super) fn fixture_approved_authenticated_note() -> ApprovedAuthenticatedGitNote {
        let (blob, _) = selected_note();
        let grant = authorize_github_note_fetch(note_selection(&blob), credentials()).unwrap();
        let review = fetch_note_with_transport(grant, &mut note_fake()).unwrap();
        let digest = review.digest().to_owned();
        review.confirm(&digest).unwrap()
    }

    #[test]
    fn encoded_basic_credential_echo_never_reaches_selected_note_artifact() {
        let ad = include_bytes!("../tests/fixtures/upload-pack/auth-note-basic-echo-ad.bin");
        let response =
            include_bytes!("../tests/fixtures/upload-pack/auth-note-basic-echo-response.bin");
        let oid = include_str!("../tests/fixtures/upload-pack/auth-note-basic-echo-oid.txt").trim();
        let blob =
            include_str!("../tests/fixtures/upload-pack/auth-note-basic-echo-blob.txt").trim();
        let selection = GitNoteSelection {
            commit_id: oid,
            ..note_selection(blob)
        };
        let grant = authorize_github_note_fetch(selection, credentials()).unwrap();
        let mut fake = Fake::new([
            Ok(reply(RequestKind::Advertisement, ad)),
            Ok(reply(RequestKind::ShallowPack, response)),
        ]);
        fake.expected_tip = oid;
        assert_eq!(
            fetch_note_with_transport(grant, &mut fake).err(),
            Some(GitAuthError::UnsafeResponse)
        );
        assert_eq!(
            fake.calls,
            [RequestKind::Advertisement, RequestKind::ShallowPack]
        );
    }

    #[test]
    fn encoded_basic_credential_in_scope_or_advertised_ref_is_rejected() {
        let authorization = credentials().authorization();
        let encoded = authorization.strip_prefix("Basic ").unwrap();
        let branch = format!("topic/{encoded}");
        assert!(
            authorize_github_shallow_fetch(OWNER, REPO, &branch, tip(), credentials()).is_err()
        );
        let ad = reconcile_ad(tip(), &format!("refs/heads/{branch}"), "sha1");
        let mut fake = Fake::new([Ok(reply(RequestKind::Advertisement, &ad))]);
        assert_eq!(
            discover_with_transport(discovery_grant(), &mut fake).err(),
            Some(GitAuthError::UnsafeResponse)
        );
    }

    #[test]
    fn exact_authenticated_note_review_is_immutable_and_domain_separated() {
        let (blob, root) = selected_note();
        let selection = note_selection(&blob);
        let grant = authorize_github_note_fetch(selection, credentials()).unwrap();
        let mut fake = note_fake();
        let review = fetch_note_with_transport(grant, &mut fake).unwrap();
        assert_eq!(review.owner(), OWNER);
        assert_eq!(review.repo(), REPO);
        assert_eq!(review.branch(), "main");
        assert_eq!(review.commit_id(), tip());
        assert_eq!(review.path(), "Note.md");
        assert_eq!(review.blob_id(), blob);
        assert_eq!(review.root_tree_id(), root);
        assert_eq!(review.body(), "fixture current note\n");
        assert_eq!(review.display_body(), review.body());
        assert_eq!(review.byte_count(), review.body().len());
        let digest = review.digest().to_owned();
        let request = prepare_shallow_branch_fetch(AD, "main").unwrap();
        let envelope = verify_fetch_envelope(&request, RESPONSE).unwrap();
        let pack = decode_fetch_pack(&request, &envelope).unwrap();
        let local = crate::git_note_review::GitNoteReview::prepare(&pack, selection).unwrap();
        assert_ne!(local.digest(), digest);
        assert_eq!(review.confirm(&digest).unwrap().digest(), digest);
        assert_eq!(
            fake.calls,
            [RequestKind::Advertisement, RequestKind::ShallowPack]
        );
        let grant = authorize_github_note_fetch(selection, credentials()).unwrap();
        let review = fetch_note_with_transport(grant, &mut note_fake()).unwrap();
        assert_eq!(
            review.confirm("wrong").err(),
            Some(GitAuthError::ReviewMismatch)
        );
    }
    #[test]
    fn authenticated_note_wrong_blob_path_and_stale_tip_fail_closed() {
        let (blob, _) = selected_note();
        for selection in [
            GitNoteSelection {
                blob_id: OTHER,
                ..note_selection(&blob)
            },
            GitNoteSelection {
                path: "note.md",
                ..note_selection(&blob)
            },
            GitNoteSelection {
                path: "Missing.md",
                ..note_selection(&blob)
            },
        ] {
            let grant = authorize_github_note_fetch(selection, credentials()).unwrap();
            let mut fake = note_fake();
            assert_eq!(
                fetch_note_with_transport(grant, &mut fake).err(),
                Some(GitAuthError::InvalidNote)
            );
            assert_eq!(
                fake.calls,
                [RequestKind::Advertisement, RequestKind::ShallowPack]
            );
        }
        let grant = authorize_github_note_fetch(
            GitNoteSelection {
                commit_id: OTHER,
                ..note_selection(&blob)
            },
            credentials(),
        )
        .unwrap();
        let mut fake = Fake::new([Ok(reply(RequestKind::Advertisement, AD))]);
        assert_eq!(
            fetch_note_with_transport(grant, &mut fake).err(),
            Some(GitAuthError::StaleReviewedTip)
        );
        assert_eq!(fake.calls, [RequestKind::Advertisement]);
        for path in ["../Note.md", "ghp_fixture.md", ".Hidden.md"] {
            assert!(
                authorize_github_note_fetch(
                    GitNoteSelection {
                        path,
                        ..note_selection(&blob)
                    },
                    credentials()
                )
                .is_err()
            );
        }
    }
    #[test]
    fn decoded_selected_body_credential_echo_is_rejected_even_when_wire_is_clean() {
        let (blob, _) = selected_note();
        let token = "current";
        assert!(!contains_secret(RESPONSE, token.as_bytes()));
        assert!(!contains_secret(AD, token.as_bytes()));
        let credentials = GitReadCredentials::new(USER, token.into()).unwrap();
        let grant = authorize_github_note_fetch(note_selection(&blob), credentials).unwrap();
        let mut fake = note_fake();
        fake.token = token;
        assert_eq!(
            fetch_note_with_transport(grant, &mut fake).err(),
            Some(GitAuthError::UnsafeResponse)
        );
        assert_eq!(
            fake.calls,
            [RequestKind::Advertisement, RequestKind::ShallowPack]
        );
    }

    const MATRIX_AD: &[u8] =
        include_bytes!("../tests/fixtures/upload-pack/auth-note-matrix-ad.bin");
    const MATRIX_PACK: &[u8] =
        include_bytes!("../tests/fixtures/upload-pack/auth-note-matrix-response.bin");
    const COLLISION_AD: &[u8] =
        include_bytes!("../tests/fixtures/upload-pack/auth-note-collision-ad.bin");
    const COLLISION_PACK: &[u8] =
        include_bytes!("../tests/fixtures/upload-pack/auth-note-collision-response.bin");
    fn matrix_tip() -> &'static str {
        include_str!("../tests/fixtures/upload-pack/auth-note-matrix-oid.txt").trim()
    }
    fn collision_tip() -> &'static str {
        include_str!("../tests/fixtures/upload-pack/auth-note-collision-oid.txt").trim()
    }
    fn matrix_fake() -> Fake {
        let mut fake = Fake::new([
            Ok(reply(RequestKind::Advertisement, MATRIX_AD)),
            Ok(reply(RequestKind::ShallowPack, MATRIX_PACK)),
        ]);
        fake.expected_tip = matrix_tip();
        fake
    }
    #[test]
    fn metadata_omits_invalid_notes_and_exact_alias_reviews_bind_distinct_paths() {
        let result = fetch_with_transport(
            authorize_github_shallow_fetch(OWNER, REPO, "main", matrix_tip(), credentials())
                .unwrap(),
            &mut matrix_fake(),
        )
        .unwrap();
        let snap = result.snapshot();
        assert_eq!(snap.entry_count(), 8);
        assert_eq!(snap.skipped_markdown_count(), 5);
        let notes = snap.markdown();
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].path(), "Docs/Alias.md");
        assert_eq!(notes[1].path(), "Note.md");
        assert_eq!(notes[0].object_id(), notes[1].object_id());
        let blob = notes[0].object_id();
        let select = |path| GitNoteSelection {
            owner: OWNER,
            repo: REPO,
            branch: "main",
            commit_id: matrix_tip(),
            path,
            blob_id: blob,
        };
        let a = fetch_note_with_transport(
            authorize_github_note_fetch(select("Docs/Alias.md"), credentials()).unwrap(),
            &mut matrix_fake(),
        )
        .unwrap();
        let b = fetch_note_with_transport(
            authorize_github_note_fetch(select("Note.md"), credentials()).unwrap(),
            &mut matrix_fake(),
        )
        .unwrap();
        assert_eq!(a.body(), b.body());
        assert_ne!(a.digest(), b.digest());
        assert_eq!(
            a.confirm(b.digest()).err(),
            Some(GitAuthError::ReviewMismatch)
        );
        // Canonical Git blob IDs of the ineligible fixture bodies.
        for (path, id) in [
            ("BadUtf8.md", "6e00d25c6cd705d172279b791d49c6e378416d86"),
            ("Blank.md", "d8babf4c44fd650e6c3f7288d23dce4d81fbc525"),
            ("Control.md", "01ec125a3869428370fa50bc38ad49e54f2bc4cd"),
            ("Large.md", "1b12ad8b6a5c14aef4c17bce1517009d37342155"),
        ] {
            let selection = GitNoteSelection {
                blob_id: id,
                ..select(path)
            };
            let mut fake = matrix_fake();
            assert_eq!(
                fetch_note_with_transport(
                    authorize_github_note_fetch(selection, credentials()).unwrap(),
                    &mut fake
                )
                .err(),
                Some(GitAuthError::InvalidNote)
            );
            assert_eq!(
                fake.calls,
                [RequestKind::Advertisement, RequestKind::ShallowPack]
            );
        }
    }
    #[test]
    fn case_collisions_fail_whole_authenticated_snapshot_and_selected_note() {
        let collision_fake = || {
            let mut fake = Fake::new([
                Ok(reply(RequestKind::Advertisement, COLLISION_AD)),
                Ok(reply(RequestKind::ShallowPack, COLLISION_PACK)),
            ]);
            fake.expected_tip = collision_tip();
            fake
        };
        let mut fake = collision_fake();
        let grant =
            authorize_github_shallow_fetch(OWNER, REPO, "main", collision_tip(), credentials())
                .unwrap();
        assert_eq!(
            fetch_with_transport(grant, &mut fake).err(),
            Some(GitAuthError::InvalidTree)
        );
        assert_eq!(
            fake.calls,
            [RequestKind::Advertisement, RequestKind::ShallowPack]
        );
        let (blob, _) = selected_note();
        let mut fake = collision_fake();
        let grant = authorize_github_note_fetch(
            GitNoteSelection {
                commit_id: collision_tip(),
                ..note_selection(&blob)
            },
            credentials(),
        )
        .unwrap();
        assert_eq!(
            fetch_note_with_transport(grant, &mut fake).err(),
            Some(GitAuthError::InvalidTree)
        );
        assert_eq!(
            fake.calls,
            [RequestKind::Advertisement, RequestKind::ShallowPack]
        );
    }
    #[test]
    fn metadata_grants_reject_embedded_current_token_before_url_or_ref_request() {
        let embedded = format!("safe-{TOKEN}-suffix");
        assert!(authorize_github_ref_discovery(&embedded, REPO, credentials()).is_err());
        assert!(authorize_github_ref_discovery(OWNER, &embedded, credentials()).is_err());
        assert!(
            authorize_github_shallow_fetch(OWNER, REPO, &embedded, tip(), credentials()).is_err()
        );
        assert!(
            authorize_github_shallow_fetch(&embedded, REPO, "main", tip(), credentials()).is_err()
        );
    }

    #[test]
    fn real_shallow_fixture_authenticated_flow_is_bounded_and_explicit() {
        let mut fake = Fake::new([Ok(reply(RequestKind::Advertisement, AD))]);
        let result = discover_with_transport(discovery_grant(), &mut fake).unwrap();
        assert_eq!(result.owner(), OWNER);
        assert_eq!(result.repo(), REPO);
        assert_eq!(result.refs().branches["main"], tip());
        assert_eq!(fake.calls, [RequestKind::Advertisement]);

        let mut fake = Fake::new([
            Ok(reply(RequestKind::Advertisement, AD)),
            Ok(reply(RequestKind::ShallowPack, RESPONSE)),
        ]);
        let result = fetch_with_transport(fetch_grant(), &mut fake).unwrap();
        assert_eq!(result.owner(), OWNER);
        assert_eq!(result.repo(), REPO);
        assert_eq!(result.branch(), "main");
        assert_eq!(result.commit_id(), tip());
        assert_eq!(result.object_count(), 3);
        assert_eq!(result.snapshot().markdown()[0].path(), "Note.md");
        assert_eq!(
            fake.calls,
            [RequestKind::Advertisement, RequestKind::ShallowPack]
        );
    }

    #[test]
    fn stale_tip_or_missing_capability_never_posts() {
        let other = "1111111111111111111111111111111111111111";
        let stale =
            authorize_github_shallow_fetch(OWNER, REPO, "main", other, credentials()).unwrap();
        let mut fake = Fake::new([Ok(reply(RequestKind::Advertisement, AD))]);
        assert_eq!(
            fetch_with_transport(stale, &mut fake).err().unwrap(),
            GitAuthError::StaleReviewedTip
        );
        assert_eq!(fake.calls, [RequestKind::Advertisement]);
        let no_cap = String::from_utf8(AD.to_vec())
            .unwrap()
            .replace(" shallow ", " shallox ");
        let mut fake = Fake::new([Ok(reply(RequestKind::Advertisement, no_cap.as_bytes()))]);
        assert_eq!(
            fetch_with_transport(fetch_grant(), &mut fake)
                .err()
                .unwrap(),
            GitAuthError::UnsupportedAdvertisement
        );
        assert_eq!(fake.calls, [RequestKind::Advertisement]);
    }

    #[test]
    fn status_and_content_errors_are_redacted_and_never_retried() {
        for (status, error) in [
            (302, GitAuthError::UnsafeResponse),
            (401, GitAuthError::Unauthorized),
            (403, GitAuthError::Unauthorized),
            (429, GitAuthError::RateLimited),
            (500, GitAuthError::Unavailable),
        ] {
            let mut bad = reply(RequestKind::Advertisement, TOKEN.as_bytes());
            bad.status = status;
            let mut fake = Fake::new([Ok(bad)]);
            let actual = fetch_with_transport(fetch_grant(), &mut fake)
                .err()
                .unwrap();
            assert_eq!(actual, error);
            assert!(!actual.to_string().contains(TOKEN));
            assert!(!format!("{actual:?}").contains(TOKEN));
            assert_eq!(fake.calls, [RequestKind::Advertisement]);
        }
        let mut fake = Fake::new([Err(GitAuthError::Transport)]);
        assert_eq!(
            discover_with_transport(discovery_grant(), &mut fake)
                .err()
                .unwrap(),
            GitAuthError::Transport
        );
        assert_eq!(fake.calls, [RequestKind::Advertisement]);
        for mut bad in [
            HttpReply {
                status: 200,
                content_type: Some("text/html".into()),
                content_encoding: None,
                body: TOKEN.as_bytes().to_vec(),
            },
            HttpReply {
                status: 200,
                content_type: None,
                content_encoding: None,
                body: vec![],
            },
            HttpReply {
                status: 200,
                content_type: Some(RequestKind::Advertisement.result_type().into()),
                content_encoding: Some("gzip".into()),
                body: vec![],
            },
        ] {
            // A provider-controlled error response never becomes error detail.
            bad.body.extend_from_slice(TOKEN.as_bytes());
            let mut fake = Fake::new([Ok(bad)]);
            let error = discover_with_transport(discovery_grant(), &mut fake)
                .err()
                .unwrap();
            assert_eq!(error, GitAuthError::UnsafeResponse);
            assert!(!error.to_string().contains(TOKEN));
        }
    }

    #[test]
    fn malformed_or_oversized_bodies_and_corrupt_pack_fail_closed() {
        let too_large = vec![0; MAX_ADVERTISEMENT_BYTES + 1];
        let mut fake = Fake::new([Ok(reply(RequestKind::Advertisement, &too_large))]);
        assert_eq!(
            discover_with_transport(discovery_grant(), &mut fake)
                .err()
                .unwrap(),
            GitAuthError::ResponseTooLarge
        );
        let mut fake = Fake::new([Ok(reply(RequestKind::Advertisement, b"not a pkt-line"))]);
        assert_eq!(
            discover_with_transport(discovery_grant(), &mut fake)
                .err()
                .unwrap(),
            GitAuthError::UnsupportedAdvertisement
        );

        let too_large = vec![0; MAX_PACK_BYTES + MAX_SHALLOW_RESPONSE_OVERHEAD + 1];
        let mut fake = Fake::new([
            Ok(reply(RequestKind::Advertisement, AD)),
            Ok(reply(RequestKind::ShallowPack, &too_large)),
        ]);
        assert_eq!(
            fetch_with_transport(fetch_grant(), &mut fake)
                .err()
                .unwrap(),
            GitAuthError::ResponseTooLarge
        );
        let mut corrupt = RESPONSE.to_vec();
        let last = corrupt.len() - 1;
        corrupt[last] ^= 1;
        let mut fake = Fake::new([
            Ok(reply(RequestKind::Advertisement, AD)),
            Ok(reply(RequestKind::ShallowPack, &corrupt)),
        ]);
        assert_eq!(
            fetch_with_transport(fetch_grant(), &mut fake)
                .err()
                .unwrap(),
            GitAuthError::InvalidPack
        );
        assert_eq!(
            fake.calls,
            [RequestKind::Advertisement, RequestKind::ShallowPack]
        );
    }
}
