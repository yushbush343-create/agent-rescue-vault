//! Explicit host-only read of a single selected GitHub bridge comment.
//! A signed-in host credential authorizes retrieval, not an agent identity,
//! execution grant, task approval, or any GitHub write. One GET, fixed repository,
//! no redirects, proxies, pagination, retries or arbitrary URL.
//! Only bounded self-reported observation metadata can leave the adapter.
#![forbid(unsafe_code)]

use crate::bridge_observation::{BridgeObservation, MAX_BRIDGE_IMPORT_BYTES};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use thiserror::Error;
use zeroize::{Zeroize, Zeroizing};

const REPOSITORY: &str = "yushbush343-create/termux-agent-bridge";
const COMMENT_ENDPOINT: &str =
    "https://api.github.com/repos/yushbush343-create/termux-agent-bridge/issues/comments/";
const ISSUE_ENDPOINT: &str =
    "https://api.github.com/repos/yushbush343-create/termux-agent-bridge/issues/";
const MAX_RESPONSE_BYTES: usize = 128 * 1024;
const MAX_KEY_BYTES: usize = 512;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15);

/// All failures are sanitized categories; no response, credential, arbitrary URL,
/// request body, usernames or personal profile details are given to the caller.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum BridgeReadError {
    #[error("invalid selected bridge issue or comment")]
    InvalidScope,
    #[error("bridge comment review digest mismatch")]
    ReviewMismatch,
    #[error("invalid or missing host-only bridge credential")]
    InvalidCredential,
    #[error("bridge read denied by credential or permissions")]
    Unauthorized,
    #[error("bridge service rate limited; no retry")]
    RateLimited,
    #[error("bridge comment not found or unavailable")]
    Unavailable,
    #[error("unsafe bridge response or scope mismatch")]
    UnsafeResponse,
    #[error("bridge response exceeds configured bounds")]
    TooLarge,
    #[error("bridge read requires statically disabled HTTP wire logging")]
    LoggingUnsafe,
    #[error("bridge HTTPS transport failed; no retry")]
    Transport,
}

/// Supplied only by a trusted host operator. Owned buffers are erased on drop;
/// environment, HTTP library or caller copies are outside this guarantee.
/// No Debug, Clone, serialization, or public secret accessor.
pub struct BridgeHostCredential(Zeroizing<String>);
impl BridgeHostCredential {
    pub fn new(key: String) -> Result<Self, BridgeReadError> {
        let key = Zeroizing::new(key);
        if key.is_empty()
            || key.len() > MAX_KEY_BYTES
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(BridgeReadError::InvalidCredential);
        }
        Ok(Self(key))
    }
    /// Call only after explicitly reviewing the selected read. No key fallback,
    /// prompting, key files, or credential discovery.
    pub fn from_env() -> Result<Self, BridgeReadError> {
        let key = std::env::var("AGENT_RESCUE_BRIDGE_GITHUB_TOKEN")
            .map_err(|_| BridgeReadError::InvalidCredential)?;
        Self::new(key)
    }
    fn bearer(&self) -> Zeroizing<String> {
        let mut value = Zeroizing::new(String::with_capacity(self.0.len() + 7));
        value.push_str("Bearer ");
        value.push_str(&self.0);
        value
    }
}

/// Immutable fixed selection with a digest binding exact repository, HTTP
/// operation, issue and comment. The digest is not proof of owner assent.
pub struct BridgeCommentReview {
    issue: u64,
    comment: u64,
    endpoint: String,
    digest: String,
}
impl BridgeCommentReview {
    pub fn prepare(issue: u64, comment: u64) -> Result<Self, BridgeReadError> {
        if issue == 0 || issue > i64::MAX as u64 || comment == 0 || comment > i64::MAX as u64 {
            return Err(BridgeReadError::InvalidScope);
        }
        let endpoint = format!("{COMMENT_ENDPOINT}{comment}");
        let digest = blake3::hash(
            format!(
                "agent-rescue/bridge-comment-read/v1\0GET\0{endpoint}\0issue={issue}\0one-read"
            )
            .as_bytes(),
        )
        .to_hex()
        .to_string();
        Ok(Self {
            issue,
            comment,
            endpoint,
            digest,
        })
    }
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn issue(&self) -> u64 {
        self.issue
    }
    pub fn comment(&self) -> u64 {
        self.comment
    }
    pub fn confirm(
        self,
        approval: &str,
        credential: BridgeHostCredential,
    ) -> Result<AuthorizedBridgeComment, BridgeReadError> {
        if approval != self.digest {
            return Err(BridgeReadError::ReviewMismatch);
        }
        Ok(AuthorizedBridgeComment {
            review: self,
            credential,
        })
    }
}

/// Consuming one-shot read. No capability survives send, even on failure.
pub struct AuthorizedBridgeComment {
    review: BridgeCommentReview,
    credential: BridgeHostCredential,
}

struct HttpReply {
    status: u16,
    content_type: Option<String>,
    content_encoding: Option<String>,
    body: Zeroizing<Vec<u8>>,
}
trait Transport {
    fn get(&mut self, endpoint: &str, authorization: &str) -> Result<HttpReply, BridgeReadError>;
}

fn validate_response_metadata(
    status: u16,
    content_type: Option<&str>,
    encoding: Option<&str>,
) -> Result<(), BridgeReadError> {
    match status {
        200 => {}
        300..=399 => return Err(BridgeReadError::UnsafeResponse),
        401 | 403 => return Err(BridgeReadError::Unauthorized),
        429 => return Err(BridgeReadError::RateLimited),
        _ => return Err(BridgeReadError::Unavailable),
    }
    let json = content_type.is_some_and(|s| {
        let mut parts = s.split(';').map(str::trim);
        let media = parts.next().unwrap_or_default();
        // GitHub REST uses application/json or application/vnd.github+json.
        (media.eq_ignore_ascii_case("application/json")
            || media.eq_ignore_ascii_case("application/vnd.github+json"))
            && parts
                .next()
                .is_none_or(|p| p.eq_ignore_ascii_case("charset=utf-8"))
            && parts.next().is_none()
    });
    if !json || encoding.is_some_and(|value| !value.eq_ignore_ascii_case("identity")) {
        return Err(BridgeReadError::UnsafeResponse);
    }
    Ok(())
}

#[derive(Deserialize)]
struct GitHubComment {
    id: u64,
    url: String,
    issue_url: String,
    created_at: String,
    updated_at: String,
    body: String,
}
impl Drop for GitHubComment {
    fn drop(&mut self) {
        self.url.zeroize();
        self.issue_url.zeroize();
        self.created_at.zeroize();
        self.updated_at.zeroize();
        self.body.zeroize();
    }
}
#[derive(Serialize)]
struct ScopedRecord<'a> {
    repository: &'static str,
    issue: u64,
    comment_id: u64,
    created_at: &'a str,
    updated_at: &'a str,
    body: &'a str,
}

fn parse_reply(
    grant: &AuthorizedBridgeComment,
    reply: HttpReply,
) -> Result<BridgeObservation, BridgeReadError> {
    validate_response_metadata(
        reply.status,
        reply.content_type.as_deref(),
        reply.content_encoding.as_deref(),
    )?;
    if reply.body.len() > MAX_RESPONSE_BYTES {
        return Err(BridgeReadError::TooLarge);
    }
    let raw = std::str::from_utf8(&reply.body).map_err(|_| BridgeReadError::UnsafeResponse)?;
    let key = grant.credential.0.as_str();
    if raw.contains(key) {
        return Err(BridgeReadError::UnsafeResponse);
    }
    // Deserialize only selected fields, never print or export through this raw
    // structure. Duplicate selected fields are denied by serde's struct visitor.
    let comment: GitHubComment =
        serde_json::from_str(raw).map_err(|_| BridgeReadError::UnsafeResponse)?;
    if comment.id != grant.review.comment
        || comment.url != grant.review.endpoint
        || comment.issue_url != format!("{ISSUE_ENDPOINT}{}", grant.review.issue)
        || [
            &comment.body,
            &comment.url,
            &comment.issue_url,
            &comment.created_at,
            &comment.updated_at,
        ]
        .iter()
        .any(|s| s.contains(key))
    {
        return Err(BridgeReadError::UnsafeResponse);
    }
    // The parser's fixed grammar validates label, timestamps, repository and
    // body shape and emits metadata with only digest (no task contents).
    let scoped = ScopedRecord {
        repository: REPOSITORY,
        issue: grant.review.issue,
        comment_id: comment.id,
        created_at: &comment.created_at,
        updated_at: &comment.updated_at,
        body: &comment.body,
    };
    let input =
        Zeroizing::new(serde_json::to_vec(&scoped).map_err(|_| BridgeReadError::UnsafeResponse)?);
    if input.len() > MAX_BRIDGE_IMPORT_BYTES {
        return Err(BridgeReadError::TooLarge);
    }
    BridgeObservation::parse_json(&input).map_err(|_| BridgeReadError::UnsafeResponse)
}

fn observe_with_transport(
    grant: AuthorizedBridgeComment,
    transport: &mut impl Transport,
) -> Result<BridgeObservation, BridgeReadError> {
    let bearer = grant.credential.bearer();
    let reply = transport.get(&grant.review.endpoint, &bearer)?;
    drop(bearer);
    parse_reply(&grant, reply)
}

fn https_config() -> ureq::config::Config {
    ureq::Agent::config_builder()
        .https_only(true)
        .proxy(None)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .max_idle_connections(0)
        .http_status_as_error(false)
        .max_response_header_size(MAX_HEADER_BYTES)
        .timeout_global(Some(TIMEOUT))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::WebPki)
                .build(),
        )
        .build()
}
fn unique_header<'a>(
    headers: &'a ureq::http::HeaderMap,
    name: &'static str,
) -> Result<Option<&'a str>, BridgeReadError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BridgeReadError::UnsafeResponse);
    }
    first
        .map(|v| v.to_str().map_err(|_| BridgeReadError::UnsafeResponse))
        .transpose()
}
fn sanitize_error(error: ureq::Error) -> BridgeReadError {
    match error {
        ureq::Error::BodyExceedsLimit(_) => BridgeReadError::TooLarge,
        ureq::Error::TooManyRedirects | ureq::Error::RedirectFailed => {
            BridgeReadError::UnsafeResponse
        }
        _ => BridgeReadError::Transport,
    }
}

struct HardenedHttps;
impl Transport for HardenedHttps {
    fn get(&mut self, endpoint: &str, authorization: &str) -> Result<HttpReply, BridgeReadError> {
        if log::STATIC_MAX_LEVEL != log::LevelFilter::Off {
            return Err(BridgeReadError::LoggingUnsafe);
        }
        let selected = endpoint
            .strip_prefix(COMMENT_ENDPOINT)
            .ok_or(BridgeReadError::InvalidScope)?;
        let id = selected
            .parse::<u64>()
            .map_err(|_| BridgeReadError::InvalidScope)?;
        if id == 0 || id > i64::MAX as u64 || id.to_string() != selected {
            return Err(BridgeReadError::InvalidScope);
        }
        let agent: ureq::Agent = https_config().into();
        let mut authorization = ureq::http::HeaderValue::from_str(authorization)
            .map_err(|_| BridgeReadError::InvalidCredential)?;
        authorization.set_sensitive(true);
        let mut response = agent
            .get(endpoint)
            .header("Authorization", authorization)
            .header("Accept", "application/vnd.github+json")
            .header("Accept-Encoding", "identity")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("Cache-Control", "no-cache, no-store")
            .header("User-Agent", "Agent-Rescue-Host-Bridge-Read")
            .call()
            .map_err(sanitize_error)?;
        let status = response.status().as_u16();
        let content_type = unique_header(response.headers(), "content-type")?;
        let content_encoding = unique_header(response.headers(), "content-encoding")?;
        validate_response_metadata(status, content_type, content_encoding)?;
        if let Some(declared) = unique_header(response.headers(), "content-length")?
            && declared
                .parse::<u64>()
                .map_err(|_| BridgeReadError::UnsafeResponse)?
                > MAX_RESPONSE_BYTES as u64
        {
            return Err(BridgeReadError::TooLarge);
        }
        let body = Zeroizing::new(
            response
                .body_mut()
                .with_config()
                .limit(MAX_RESPONSE_BYTES as u64)
                .read_to_vec()
                .map_err(sanitize_error)?,
        );
        Ok(HttpReply {
            status,
            content_type: Some("application/json".into()),
            content_encoding: None,
            body,
        })
    }
}

/// Perform exactly one reviewed GET with the supplied host-only credential.
/// The returned record remains historical, unverified self-reported evidence.
/// There's no side effect or API call on opening an observation afterward.
pub fn read_bridge_comment(
    grant: AuthorizedBridgeComment,
) -> Result<BridgeObservation, BridgeReadError> {
    observe_with_transport(grant, &mut HardenedHttps)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE_KEY: &str = "fixture-not-a-real-credential";
    const ID: u64 = 7_123_456_789;
    const ISSUE: u64 = 19;

    fn review() -> BridgeCommentReview {
        BridgeCommentReview::prepare(ISSUE, ID).unwrap()
    }

    #[test]
    fn exact_comment_scope_and_wrong_review_denial() {
        let r = review();
        assert_eq!(
            r.endpoint(),
            format!(
                "https://api.github.com/repos/yushbush343-create/termux-agent-bridge/issues/comments/{ID}"
            )
        );
        let digest = r.digest().to_owned();
        assert_ne!(
            digest,
            BridgeCommentReview::prepare(18, ID).unwrap().digest()
        );
        assert_ne!(
            digest,
            BridgeCommentReview::prepare(19, ID + 1).unwrap().digest()
        );
        assert!(BridgeCommentReview::prepare(0, ID).is_err());
        assert!(BridgeCommentReview::prepare(19, 0).is_err());
        assert!(
            r.confirm(
                "bad",
                BridgeHostCredential::new(FIXTURE_KEY.to_owned()).unwrap()
            )
            .is_err()
        );
        assert!(
            review()
                .confirm(
                    &digest,
                    BridgeHostCredential::new(FIXTURE_KEY.to_owned()).unwrap()
                )
                .is_ok()
        );
    }

    #[test]
    fn credential_shape_rejects_headers_and_control() {
        for key in ["", "abc\r\nInjected: x", "Bearer key", "token=", "token\0"] {
            assert!(BridgeHostCredential::new(key.to_string()).is_err());
        }
    }

    fn grant() -> AuthorizedBridgeComment {
        let r = review();
        let digest = r.digest().to_owned();
        r.confirm(
            &digest,
            BridgeHostCredential::new(FIXTURE_KEY.to_owned()).unwrap(),
        )
        .unwrap()
    }

    fn selected_payload() -> serde_json::Value {
        serde_json::json!({
            "id": ID,
            "url": format!("{COMMENT_ENDPOINT}{ID}"),
            "issue_url": format!("{ISSUE_ENDPOINT}{ISSUE}"),
            "created_at":"2026-12-27T23:20:31Z",
            "updated_at":"2026-12-27T23:20:31Z",
            "body":"AGENT_RESULT | Chat BBT | private text canary",
            "user": {"login": "not-an-agent-identity", "unknown_private": "omitted canary"}
        })
    }

    fn reply(payload: serde_json::Value) -> HttpReply {
        HttpReply {
            status: 200,
            content_type: Some("application/json; charset=utf-8".into()),
            content_encoding: None,
            body: Zeroizing::new(serde_json::to_vec(&payload).unwrap()),
        }
    }

    struct Fake {
        calls: usize,
        response: Option<Result<HttpReply, BridgeReadError>>,
    }
    impl Fake {
        fn new(response: HttpReply) -> Self {
            Self {
                calls: 0,
                response: Some(Ok(response)),
            }
        }
    }
    impl Transport for Fake {
        fn get(
            &mut self,
            endpoint: &str,
            authorization: &str,
        ) -> Result<HttpReply, BridgeReadError> {
            assert_eq!(endpoint, review().endpoint());
            assert!(authorization == format!("Bearer {FIXTURE_KEY}"));
            self.calls += 1;
            self.response.take().expect("unexpected retry")
        }
    }

    #[test]
    fn one_read_returns_only_validated_historical_metadata() {
        let mut mock = Fake::new(reply(selected_payload()));
        let observation = observe_with_transport(grant(), &mut mock).unwrap();
        assert_eq!(observation.issue(), ISSUE);
        assert_eq!(observation.comment_id(), ID);
        let json = observation.to_metadata_json().unwrap();
        assert!(json.contains("\"label\":\"chat_bbt\""));
        assert!(json.contains("\"kind\":\"result\""));
        assert!(
            json.contains(
                &blake3::hash(b"AGENT_RESULT | Chat BBT | private text canary")
                    .to_hex()
                    .to_string()
            )
        );
        assert!(!json.contains("private text canary"));
        assert!(!json.contains("omitted canary"));
        assert!(!json.contains("not-an-agent-identity"));
        assert_eq!(mock.calls, 1);
    }

    #[test]
    fn wrong_issue_comment_endpoint_and_marker_are_denied() {
        for (field, value) in [
            ("id", serde_json::json!(ID + 1)),
            (
                "url",
                serde_json::json!(format!("{COMMENT_ENDPOINT}{}", ID + 1)),
            ),
            (
                "issue_url",
                serde_json::json!(format!("{ISSUE_ENDPOINT}{}", ISSUE + 1)),
            ),
            (
                "issue_url",
                serde_json::json!("https://api.github.com/repos/other/repo/issues/19"),
            ),
            (
                "body",
                serde_json::json!("AGENT_READY | unknown | wrong label"),
            ),
        ] {
            let mut payload = selected_payload();
            payload[field] = value;
            let mut mock = Fake::new(reply(payload));
            assert_eq!(
                observe_with_transport(grant(), &mut mock).err(),
                Some(BridgeReadError::UnsafeResponse)
            );
            assert_eq!(mock.calls, 1);
        }
    }

    #[test]
    fn rejects_echo_and_oversize_without_retaining_body_or_retry() {
        let mut payload = selected_payload();
        payload["body"] = serde_json::json!(format!("AGENT_RESULT | ChatGPT | {FIXTURE_KEY}"));
        let mut escaped = reply(payload);
        // Also reject a credential whose first character was JSON-escaped.
        let escaped_text = String::from_utf8(escaped.body.to_vec())
            .unwrap()
            .replace(FIXTURE_KEY, &format!("\\u0066{}", &FIXTURE_KEY[1..]));
        escaped.body = Zeroizing::new(escaped_text.into_bytes());
        let mut mock = Fake::new(escaped);
        assert_eq!(
            observe_with_transport(grant(), &mut mock).err(),
            Some(BridgeReadError::UnsafeResponse)
        );
        assert_eq!(mock.calls, 1);

        let mut over = selected_payload();
        over["body"] = serde_json::json!(format!(
            "AGENT_RESULT | ChatGPT | {}",
            "x".repeat(MAX_BRIDGE_IMPORT_BYTES)
        ));
        let mut mock = Fake::new(reply(over));
        assert_eq!(
            observe_with_transport(grant(), &mut mock).err(),
            Some(BridgeReadError::TooLarge)
        );
        assert_eq!(mock.calls, 1);

        let mut raw = reply(selected_payload());
        raw.body = Zeroizing::new(vec![b'x'; MAX_RESPONSE_BYTES + 1]);
        let mut mock = Fake::new(raw);
        assert_eq!(
            observe_with_transport(grant(), &mut mock).err(),
            Some(BridgeReadError::TooLarge)
        );
        assert_eq!(mock.calls, 1);
    }

    #[test]
    fn response_failures_are_classified_and_never_retried() {
        for (status, expected) in [
            (302, BridgeReadError::UnsafeResponse),
            (401, BridgeReadError::Unauthorized),
            (403, BridgeReadError::Unauthorized),
            (429, BridgeReadError::RateLimited),
            (404, BridgeReadError::Unavailable),
            (500, BridgeReadError::Unavailable),
        ] {
            let mut r = reply(selected_payload());
            r.status = status;
            let mut mock = Fake::new(r);
            assert_eq!(
                observe_with_transport(grant(), &mut mock).err(),
                Some(expected)
            );
            assert_eq!(mock.calls, 1);
        }
        for value in [
            "text/plain",
            "application/json; charset=iso-8859-1",
            "application/json; charset=utf-8; extraneous",
        ] {
            let mut r = reply(selected_payload());
            r.content_type = Some(value.into());
            let mut mock = Fake::new(r);
            assert_eq!(
                observe_with_transport(grant(), &mut mock).err(),
                Some(BridgeReadError::UnsafeResponse)
            );
            assert_eq!(mock.calls, 1);
        }
        let mut r = reply(selected_payload());
        r.content_encoding = Some("gzip".into());
        let mut mock = Fake::new(r);
        assert_eq!(
            observe_with_transport(grant(), &mut mock).err(),
            Some(BridgeReadError::UnsafeResponse)
        );
        let mut mock = Fake {
            calls: 0,
            response: Some(Err(BridgeReadError::Transport)),
        };
        assert_eq!(
            observe_with_transport(grant(), &mut mock).err(),
            Some(BridgeReadError::Transport)
        );
        assert_eq!(mock.calls, 1);
    }

    #[test]
    fn live_transport_rejects_out_of_scope_url_before_connecting() {
        let mut client = HardenedHttps;
        for bad_url in [
            "https://example.invalid/",
            "http://api.github.com/repos/yushbush343-create/termux-agent-bridge/issues/comments/1",
            "https://api.github.com/repos/yushbush343-create/termux-agent-bridge/issues/comments/1?foo",
        ] {
            assert_eq!(
                client.get(bad_url, "Bearer fixture").err(),
                Some(BridgeReadError::InvalidScope)
            );
        }
    }
}
