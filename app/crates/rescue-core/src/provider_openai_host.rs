//! Host/server-only read-only OpenAI model catalog. No inference, account,
//! billing, health or rate limits observation. One consuming explicit grant.
//! This feature is available only for Linux/Windows/macOS server tooling;
//! it is not an Android/iOS/browser secret-entry or deployment design.
//! The GET contract and pagination evidence follow the official
//! [List models](https://developers.openai.com/api/reference/resources/models/methods/list)
//! API. Credentials must stay on an authorized backend according to
//! [API key safety](https://help.openai.com/en/articles/5112595-best-practices-for-api-key-safety).
//! No live authentication is required by our tests. The page is limited to
//! 256 KiB and 1024 model IDs: oversized results fail rather than silently
//! truncate, and the adapter never follows a pagination cursor.
#![forbid(unsafe_code)]

use serde::Deserialize;
use std::time::Duration;
use thiserror::Error;
use zeroize::Zeroizing;

const ENDPOINT: &str = "https://api.openai.com/v1/models";
const MAX_RESPONSE_BYTES: usize = 256 * 1024;
const MAX_MODELS: usize = 1024;
const MAX_MODEL_ID_BYTES: usize = 256;
const MAX_KEY_BYTES: usize = 512;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15);

/// Sanitized categories; no provider error message, request ID, account,
/// endpoint parameters, header or credential is retained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum OpenAiCatalogError {
    #[error("invalid or missing server-side credential")]
    InvalidCredential,
    #[error("catalog approval does not match the reviewed request")]
    ReviewMismatch,
    #[error("catalog credentials rejected or access forbidden")]
    Unauthorized,
    #[error("catalog request rate limited; no retry")]
    RateLimited,
    #[error("catalog service unavailable")]
    Unavailable,
    #[error("unsafe or unsupported catalog response")]
    UnsafeResponse,
    #[error("catalog response exceeds configured bounds")]
    ResponseTooLarge,
    #[error("catalog HTTPS transport failed")]
    Transport,
    #[error("catalog requires statically disabled HTTP wire logging")]
    LoggingUnsafe,
}

/// Host/server credential. No Debug, Clone, serialization or accessor.
/// Owned buffers are erased on drop; caller and TLS-library copies may remain.
///
/// ```compile_fail
/// use rescue_core::provider_openai_host::OpenAiHostCredential;
/// fn leak(key: &OpenAiHostCredential) { let _ = format!("{key:?}"); }
/// ```
pub struct OpenAiHostCredential(Zeroizing<String>);
impl OpenAiHostCredential {
    /// The caller must supply its own authorized, appropriately scoped server
    /// credential. Input shape validation does not verify account permissions.
    pub fn new(key: String) -> Result<Self, OpenAiCatalogError> {
        let key = Zeroizing::new(key);
        if key.is_empty()
            || key.len() > MAX_KEY_BYTES
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(OpenAiCatalogError::InvalidCredential);
        }
        Ok(Self(key))
    }

    /// Explicit host/server invocation only; no automatic secret discovery
    /// or fallback. Do not ship this adapter in client apps.
    pub fn from_env() -> Result<Self, OpenAiCatalogError> {
        let key =
            std::env::var("OPENAI_API_KEY").map_err(|_| OpenAiCatalogError::InvalidCredential)?;
        Self::new(key)
    }

    fn bearer(&self) -> Zeroizing<String> {
        let mut value = Zeroizing::new(String::with_capacity(7 + self.0.len()));
        value.push_str("Bearer ");
        value.push_str(&self.0);
        value
    }
}

/// Immutable fixed operation, separate confirmation boundary. Digest binds
/// the reviewed operation, not a signature or proof of user assent.
pub struct OpenAiCatalogReview {
    digest: String,
}
impl OpenAiCatalogReview {
    pub fn prepare() -> Self {
        Self { digest: blake3::hash(b"agent-rescue/openai-host-catalog/v1\0GET\0https://api.openai.com/v1/models\0one-page-only").to_hex().to_string() }
    }
    pub fn endpoint(&self) -> &'static str {
        ENDPOINT
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn confirm(
        self,
        approved_digest: &str,
        credentials: OpenAiHostCredential,
    ) -> Result<AuthorizedOpenAiCatalog, OpenAiCatalogError> {
        if self.digest != approved_digest {
            return Err(OpenAiCatalogError::ReviewMismatch);
        }
        Ok(AuthorizedOpenAiCatalog { credentials })
    }
}

/// Consuming grant: one exact GET, no pagination or inference.
pub struct AuthorizedOpenAiCatalog {
    credentials: OpenAiHostCredential,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogCompleteness {
    /// Server explicitly reported no more pages (not proof of exhaustive
    /// provider inventory or permission to invoke any listed model).
    Complete,
    /// Server reports more pages; this adapter intentionally stops.
    Partial,
    /// Server omitted pagination evidence.
    Unknown,
}

/// Sealed observation: only model IDs and page completeness. It does not
/// attest inference readiness, account identity, usage, quota or health.
pub struct OpenAiCatalogObservation {
    model_ids: Vec<String>,
    completeness: CatalogCompleteness,
}
impl OpenAiCatalogObservation {
    pub fn model_ids(&self) -> &[String] {
        &self.model_ids
    }
    pub fn model_count(&self) -> usize {
        self.model_ids.len()
    }
    pub fn completeness(&self) -> CatalogCompleteness {
        self.completeness
    }
}

struct HttpReply {
    status: u16,
    content_type: Option<String>,
    content_encoding: Option<String>,
    body: Vec<u8>,
}
/// Private transport seam. No caller-controlled backend, URL or verb.
trait Transport {
    fn get(&mut self, endpoint: &str, authorization: &str)
    -> Result<HttpReply, OpenAiCatalogError>;
}

fn validate_response_metadata(
    status: u16,
    content_type: Option<&str>,
    encoding: Option<&str>,
) -> Result<(), OpenAiCatalogError> {
    match status {
        200 => {}
        300..=399 => return Err(OpenAiCatalogError::UnsafeResponse),
        401 | 403 => return Err(OpenAiCatalogError::Unauthorized),
        429 => return Err(OpenAiCatalogError::RateLimited),
        _ => return Err(OpenAiCatalogError::Unavailable),
    }
    let json = content_type.is_some_and(|ty| {
        ty.eq_ignore_ascii_case("application/json")
            || ty.eq_ignore_ascii_case("application/json; charset=utf-8")
    });
    if !json || encoding.is_some_and(|value| !value.eq_ignore_ascii_case("identity")) {
        return Err(OpenAiCatalogError::UnsafeResponse);
    }
    Ok(())
}

#[derive(Deserialize)]
struct ListResponse {
    object: String,
    data: Vec<Model>,
    first_id: Option<String>,
    last_id: Option<String>,
    has_more: Option<bool>,
}
#[derive(Deserialize)]
struct Model {
    object: String,
    id: String,
    #[serde(rename = "created")]
    _created: i64,
    #[serde(rename = "owned_by")]
    _owned_by: String,
}

fn parse_catalog(
    reply: HttpReply,
    credentials: &OpenAiHostCredential,
) -> Result<OpenAiCatalogObservation, OpenAiCatalogError> {
    validate_response_metadata(
        reply.status,
        reply.content_type.as_deref(),
        reply.content_encoding.as_deref(),
    )?;
    if reply.body.len() > MAX_RESPONSE_BYTES {
        return Err(OpenAiCatalogError::ResponseTooLarge);
    }
    let body = Zeroizing::new(reply.body);
    let body_text = std::str::from_utf8(&body).map_err(|_| OpenAiCatalogError::UnsafeResponse)?;
    if body_text.contains(credentials.0.as_str()) {
        return Err(OpenAiCatalogError::UnsafeResponse);
    }
    let page: ListResponse =
        serde_json::from_str(body_text).map_err(|_| OpenAiCatalogError::UnsafeResponse)?;
    if page.data.len() > MAX_MODELS {
        return Err(OpenAiCatalogError::ResponseTooLarge);
    }
    if page.object != "list"
        || page
            .first_id
            .as_deref()
            .is_some_and(|id| page.data.first().is_none_or(|model| model.id != id))
        || page
            .last_id
            .as_deref()
            .is_some_and(|id| page.data.last().is_none_or(|model| model.id != id))
        || (page.has_more == Some(true) && page.data.is_empty())
    {
        return Err(OpenAiCatalogError::UnsafeResponse);
    }
    let mut ids = Vec::with_capacity(page.data.len());
    let mut seen = std::collections::HashSet::new();
    for model in page.data {
        if model.object != "model"
            || model.id.is_empty()
            || model.id.len() > MAX_MODEL_ID_BYTES
            || !model
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
            || model.id.contains(credentials.0.as_str())
            || text::credential_shaped(&model.id)
            || !seen.insert(model.id.clone())
        {
            return Err(OpenAiCatalogError::UnsafeResponse);
        }
        ids.push(model.id);
    }
    Ok(OpenAiCatalogObservation {
        model_ids: ids,
        completeness: match page.has_more {
            Some(true) => CatalogCompleteness::Partial,
            Some(false) => CatalogCompleteness::Complete,
            None => CatalogCompleteness::Unknown,
        },
    })
}

fn observe_with_transport(
    grant: AuthorizedOpenAiCatalog,
    transport: &mut impl Transport,
) -> Result<OpenAiCatalogObservation, OpenAiCatalogError> {
    let bearer = grant.credentials.bearer();
    let reply = transport.get(ENDPOINT, &bearer)?;
    drop(bearer);
    parse_catalog(reply, &grant.credentials)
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
) -> Result<Option<&'a str>, OpenAiCatalogError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(OpenAiCatalogError::UnsafeResponse);
    }
    first
        .map(|v| v.to_str().map_err(|_| OpenAiCatalogError::UnsafeResponse))
        .transpose()
}
fn sanitize_error(error: ureq::Error) -> OpenAiCatalogError {
    match error {
        ureq::Error::BodyExceedsLimit(_) => OpenAiCatalogError::ResponseTooLarge,
        ureq::Error::TooManyRedirects | ureq::Error::RedirectFailed => {
            OpenAiCatalogError::UnsafeResponse
        }
        _ => OpenAiCatalogError::Transport,
    }
}
struct HardenedHttps;
impl Transport for HardenedHttps {
    fn get(
        &mut self,
        endpoint: &str,
        authorization: &str,
    ) -> Result<HttpReply, OpenAiCatalogError> {
        if log::STATIC_MAX_LEVEL != log::LevelFilter::Off {
            return Err(OpenAiCatalogError::LoggingUnsafe);
        }
        if endpoint != ENDPOINT {
            return Err(OpenAiCatalogError::UnsafeResponse);
        }
        let agent: ureq::Agent = https_config().into();
        let mut authorization = ureq::http::HeaderValue::from_str(authorization)
            .map_err(|_| OpenAiCatalogError::InvalidCredential)?;
        authorization.set_sensitive(true);
        let mut response = agent
            .get(ENDPOINT)
            .header("Authorization", authorization)
            .header("Accept", "application/json")
            .header("Accept-Encoding", "identity")
            .header("Cache-Control", "no-cache, no-store")
            .header("User-Agent", "Agent-Rescue-Host-Catalog")
            .call()
            .map_err(sanitize_error)?;
        let status = response.status().as_u16();
        let content_type = unique_header(response.headers(), "content-type")?;
        let content_encoding = unique_header(response.headers(), "content-encoding")?;
        validate_response_metadata(status, content_type, content_encoding)?;
        if let Some(declared) = unique_header(response.headers(), "content-length")?
            && declared
                .parse::<u64>()
                .map_err(|_| OpenAiCatalogError::UnsafeResponse)?
                > MAX_RESPONSE_BYTES as u64
        {
            return Err(OpenAiCatalogError::ResponseTooLarge);
        }
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES as u64)
            .read_to_vec()
            .map_err(sanitize_error)?;
        Ok(HttpReply {
            status,
            content_type: Some("application/json".into()),
            content_encoding: None,
            body,
        })
    }
}

/// Execute one explicit server-side GET. No pagination, retries, redirects,
/// inference, account/usage request, secret storage, or Android availability.
pub fn observe_openai_catalog(
    grant: AuthorizedOpenAiCatalog,
) -> Result<OpenAiCatalogObservation, OpenAiCatalogError> {
    observe_with_transport(grant, &mut HardenedHttps)
}

#[cfg(test)]
mod tests {
    use super::*;
    const TOKEN: &str = "fixture-only-not-a-real-openai-key";
    const COMPLETE: &[u8] = br#"{"object":"list","first_id":"model-a","last_id":"ft:model-b","has_more":false,"data":[{"object":"model","id":"model-a","created":1,"owned_by":"fixture"},{"object":"model","id":"ft:model-b","created":2,"owned_by":"fixture"}]}"#;
    struct Fake {
        reply: Option<Result<HttpReply, OpenAiCatalogError>>,
        calls: usize,
    }
    impl Transport for Fake {
        fn get(
            &mut self,
            endpoint: &str,
            authorization: &str,
        ) -> Result<HttpReply, OpenAiCatalogError> {
            assert_eq!(endpoint, ENDPOINT);
            assert!(authorization == format!("Bearer {TOKEN}"));
            self.calls += 1;
            self.reply.take().expect("unexpected retry")
        }
    }
    fn grant() -> AuthorizedOpenAiCatalog {
        let review = OpenAiCatalogReview::prepare();
        let digest = review.digest().to_owned();
        review
            .confirm(&digest, OpenAiHostCredential::new(TOKEN.into()).unwrap())
            .unwrap()
    }
    fn fake(body: &[u8]) -> Fake {
        Fake {
            reply: Some(Ok(HttpReply {
                status: 200,
                content_type: Some("application/json".into()),
                content_encoding: None,
                body: body.to_vec(),
            })),
            calls: 0,
        }
    }
    #[test]
    fn one_reviewed_get_retains_only_model_ids_and_completeness() {
        let mut transport = fake(COMPLETE);
        let result = observe_with_transport(grant(), &mut transport).unwrap();
        assert_eq!(result.model_ids(), ["model-a", "ft:model-b"]);
        assert_eq!(result.model_count(), 2);
        assert_eq!(result.completeness(), CatalogCompleteness::Complete);
        assert_eq!(transport.calls, 1);
        let mut partial = fake(
            &String::from_utf8_lossy(COMPLETE)
                .replace("false", "true")
                .into_bytes(),
        );
        assert_eq!(
            observe_with_transport(grant(), &mut partial)
                .unwrap()
                .completeness(),
            CatalogCompleteness::Partial
        );
        let mut unknown = fake(br#"{"object":"list","data":[]}"#);
        assert_eq!(
            observe_with_transport(grant(), &mut unknown)
                .unwrap()
                .completeness(),
            CatalogCompleteness::Unknown
        );
        assert!(
            OpenAiCatalogReview::prepare()
                .confirm("wrong", OpenAiHostCredential::new(TOKEN.into()).unwrap())
                .is_err()
        );
    }
    #[test]
    fn static_https_policy_and_bounded_metadata_fail_closed() {
        let config = https_config();
        assert_eq!(log::STATIC_MAX_LEVEL, log::LevelFilter::Off);
        assert!(config.https_only());
        assert!(config.proxy().is_none());
        assert_eq!(config.max_redirects(), 0);
        assert_eq!(config.max_idle_connections(), 0);
        assert_eq!(config.max_response_header_size(), MAX_HEADER_BYTES);
        assert_eq!(config.timeouts().global, Some(TIMEOUT));
        assert!(matches!(
            config.tls_config().root_certs(),
            ureq::tls::RootCerts::WebPki
        ));
        for key in ["", "line\nbreak", "has space", "colon:secret"] {
            assert!(OpenAiHostCredential::new(key.into()).is_err());
        }
        assert!(OpenAiHostCredential::new("x".repeat(MAX_KEY_BYTES + 1)).is_err());
        let mut headers = ureq::http::HeaderMap::new();
        headers.append(
            "content-type",
            ureq::http::HeaderValue::from_static("application/json"),
        );
        headers.append(
            "content-type",
            ureq::http::HeaderValue::from_static("text/html"),
        );
        assert_eq!(
            unique_header(&headers, "content-type").err(),
            Some(OpenAiCatalogError::UnsafeResponse)
        );
        let models = (0..=MAX_MODELS).map(|i| serde_json::json!({"object":"model","id":format!("model-{i}"),"created":1,"owned_by":"fixture"})).collect::<Vec<_>>();
        let bytes =
            serde_json::to_vec(&serde_json::json!({"object":"list","data":models})).unwrap();
        assert!(bytes.len() < MAX_RESPONSE_BYTES);
        assert_eq!(
            observe_with_transport(grant(), &mut fake(&bytes)).err(),
            Some(OpenAiCatalogError::ResponseTooLarge)
        );
        let escaped = br#"{"object":"list","data":[{"object":"model","id":"\u0066ixture-only-not-a-real-openai-key","created":1,"owned_by":"fixture"}]}"#;
        assert!(!std::str::from_utf8(escaped).unwrap().contains(TOKEN));
        assert_eq!(
            observe_with_transport(grant(), &mut fake(escaped)).err(),
            Some(OpenAiCatalogError::UnsafeResponse)
        );
    }

    #[test]
    fn catalog_rejects_other_known_credential_shapes_without_echoing_labels() {
        for label in [
            "ghp_fixture",
            "github_pat_fixture",
            "xoxb-fixture",
            "AIzaFixture",
            "ft:sk-ant-fixture",
        ] {
            let body = serde_json::to_vec(&serde_json::json!({"object":"list","data":[{"object":"model","id":label,"created":1,"owned_by":"fixture"}]})).unwrap();
            let mut transport = fake(&body);
            assert_eq!(
                observe_with_transport(grant(), &mut transport).err(),
                Some(OpenAiCatalogError::UnsafeResponse)
            );
            assert_eq!(transport.calls, 1);
        }
        let mut rate = Fake {
            reply: Some(Ok(HttpReply {
                status: 429,
                content_type: None,
                content_encoding: None,
                body: vec![],
            })),
            calls: 0,
        };
        assert_eq!(
            observe_with_transport(grant(), &mut rate).err(),
            Some(OpenAiCatalogError::RateLimited)
        );
        assert_eq!(rate.calls, 1);
    }
    #[test]
    fn rejections_are_sanitized_and_never_retried() {
        for status in [301, 401, 403, 429, 500] {
            let mut transport = Fake {
                reply: Some(Ok(HttpReply {
                    status,
                    content_type: Some("application/json".into()),
                    content_encoding: None,
                    body: TOKEN.as_bytes().to_vec(),
                })),
                calls: 0,
            };
            let error = observe_with_transport(grant(), &mut transport)
                .err()
                .unwrap();
            assert!(!error.to_string().contains(TOKEN));
            assert_eq!(transport.calls, 1);
        }
        for body in [
            br#"{"object":"list","data":[{"object":"model","id":"sk-fixture","created":1,"owned_by":"fixture"}]}"#.as_slice(),
            br#"{"object":"list","data":[{"object":"model","id":"fixture-only-not-a-real-openai-key","created":1,"owned_by":"fixture"}]}"#,
            br#"{"object":"list","data":[{"object":"model","id":"a","created":1,"owned_by":"fixture"},{"object":"model","id":"a","created":2,"owned_by":"fixture"}]}"#,
            br#"{"object":"list","has_more":true,"data":[]}"#,
            br#"{"object":"list","first_id":"wrong","data":[{"object":"model","id":"a","created":1,"owned_by":"fixture"}]}"#,
            b"not JSON",
        ] {
            let mut transport = fake(body);
            assert!(observe_with_transport(grant(), &mut transport).is_err());
            assert_eq!(transport.calls, 1);
        }
        let mut too_large = fake(&vec![0; MAX_RESPONSE_BYTES + 1]);
        assert!(observe_with_transport(grant(), &mut too_large).is_err());
        let mut encoded = fake(COMPLETE);
        if let Some(Ok(reply)) = &mut encoded.reply {
            reply.content_encoding = Some("gzip".into());
        }
        assert!(observe_with_transport(grant(), &mut encoded).is_err());
    }
}

mod text;
pub use text::*;
