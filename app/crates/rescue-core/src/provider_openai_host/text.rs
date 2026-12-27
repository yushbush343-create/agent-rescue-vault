//! One reviewed paid Responses API request. No tool execution, context
//! injection, inference retry, price estimate, or background work.
//! Official references: https://developers.openai.com/api/docs/guides/text
//! and https://developers.openai.com/api/reference/resources/responses/methods/create
//! The documented max_output_tokens minimum is 16, including reasoning.
//! store:false is not a guarantee of zero provider retention.
use super::{
    MAX_MODEL_ID_BYTES, MAX_RESPONSE_BYTES, OpenAiHostCredential, https_config, unique_header,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use zeroize::Zeroizing;

const RESPONSE_ENDPOINT: &str = "https://api.openai.com/v1/responses";
pub const MAX_OPENAI_INPUT_BYTES: usize = 4096;
pub const MIN_OPENAI_OUTPUT_TOKENS: u32 = 16;
pub const MAX_OPENAI_OUTPUT_TOKENS: u32 = 512;
const MAX_OUTPUT_BYTES: usize = 64 * 1024;
const MAX_ITEMS: usize = 128;
const MAX_REPORTED_TOKENS: u64 = 1_000_000;

/// Pre-dispatch sanitized errors only. After dispatch is attempted, failures
/// are typed outcomes and do not imply permission to retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum OpenAiResponseError {
    #[error("invalid bounded model ID, text or output token cap")]
    InvalidInput,
    #[error("credential-like content is not allowed in the reviewed request")]
    CredentialInRequest,
    #[error("paid request approval does not match the reviewed digest")]
    ReviewMismatch,
    #[error("paid request encoding failed")]
    Encoding,
    #[error("request requires statically disabled HTTP wire logging")]
    LoggingUnsafe,
}

pub(super) fn credential_shaped(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    // Conservative known token-like prefixes and Bearer header values at
    // word boundaries. This is not arbitrary secret detection or DLP.
    const PREFIXES: &[&str] = &[
        "sk-",
        "sk_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "aiza",
    ];
    let boundary = |i: usize| i == 0 || !lower.as_bytes()[i - 1].is_ascii_alphanumeric();
    PREFIXES.iter().any(|prefix| {
        lower.match_indices(prefix).any(|(i, _)| {
            boundary(i)
                && lower
                    .as_bytes()
                    .get(i + prefix.len())
                    .is_some_and(|b| b.is_ascii_alphanumeric())
        })
    }) || lower.match_indices("bearer").any(|(i, _)| {
        let rest = &lower[i + "bearer".len()..];
        boundary(i)
            && rest.starts_with(char::is_whitespace)
            && rest
                .trim_start()
                .as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_alphanumeric())
    })
}
fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= MAX_MODEL_ID_BYTES
        && model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}
fn valid_text(text: &str) -> bool {
    !text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
}
#[derive(Serialize)]
struct Request<'a> {
    model: &'a str,
    input: &'a str,
    max_output_tokens: u32,
    store: bool,
    stream: bool,
}

/// Immutable exact input/body review, not proof of user assent; caller must
/// obtain separate paid-request approval over the exact digest.
pub struct OpenAiTextReview {
    model: String,
    input: Zeroizing<String>,
    max_output_tokens: u32,
    body: Zeroizing<Vec<u8>>,
    digest: String,
}
impl OpenAiTextReview {
    pub fn prepare(
        model: &str,
        input: &str,
        max_output_tokens: u32,
    ) -> Result<Self, OpenAiResponseError> {
        if !valid_model(model)
            || input.trim().is_empty()
            || input.len() > MAX_OPENAI_INPUT_BYTES
            || !valid_text(input)
            || !(MIN_OPENAI_OUTPUT_TOKENS..=MAX_OPENAI_OUTPUT_TOKENS).contains(&max_output_tokens)
        {
            return Err(OpenAiResponseError::InvalidInput);
        }
        if credential_shaped(model) || credential_shaped(input) {
            return Err(OpenAiResponseError::CredentialInRequest);
        }
        let body = Zeroizing::new(
            serde_json::to_vec(&Request {
                model,
                input,
                max_output_tokens,
                store: false,
                stream: false,
            })
            .map_err(|_| OpenAiResponseError::Encoding)?,
        );
        let mut hash = blake3::Hasher::new();
        hash.update(
            b"agent-rescue/openai-host-text/v1\0POST\0https://api.openai.com/v1/responses\0",
        );
        hash.update(&(body.len() as u64).to_le_bytes());
        hash.update(&body);
        Ok(Self {
            model: model.into(),
            input: Zeroizing::new(input.into()),
            max_output_tokens,
            body,
            digest: hash.finalize().to_hex().to_string(),
        })
    }
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn model(&self) -> &str {
        &self.model
    }
    pub fn input(&self) -> &str {
        &self.input
    }
    pub fn max_output_tokens(&self) -> u32 {
        self.max_output_tokens
    }
    pub fn endpoint(&self) -> &'static str {
        RESPONSE_ENDPOINT
    }

    pub fn confirm(
        self,
        approved_digest: &str,
        credential: OpenAiHostCredential,
    ) -> Result<AuthorizedOpenAiText, OpenAiResponseError> {
        if self.digest != approved_digest {
            return Err(OpenAiResponseError::ReviewMismatch);
        }
        if self.model.contains(credential.0.as_str())
            || self.input.contains(credential.0.as_str())
            || std::str::from_utf8(&self.body)
                .map_err(|_| OpenAiResponseError::Encoding)?
                .contains(credential.0.as_str())
        {
            return Err(OpenAiResponseError::CredentialInRequest);
        }
        Ok(AuthorizedOpenAiText {
            review: self,
            credential,
        })
    }
}

/// One consuming authorization. No public constructor or alternate endpoint.
pub struct AuthorizedOpenAiText {
    review: OpenAiTextReview,
    credential: OpenAiHostCredential,
}
impl AuthorizedOpenAiText {
    pub(crate) fn review_digest(&self) -> &str {
        self.review.digest()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenAiTextStatus {
    Completed,
    Incomplete,
    /// Explicit provider rejection is not a proof of zero cost.
    Rejected,
    /// Transport or response integrity not established. Never auto-retry.
    Unknown,
}

/// Provider-reported counts only, never estimated price or billing evidence.
pub struct OpenAiReportedUsage {
    input_tokens: u64,
    output_tokens: u64,
    total_tokens: u64,
}
impl OpenAiReportedUsage {
    pub fn input_tokens(&self) -> u64 {
        self.input_tokens
    }
    pub fn output_tokens(&self) -> u64 {
        self.output_tokens
    }
    pub fn total_tokens(&self) -> u64 {
        self.total_tokens
    }
    fn valid(&self, cap: u32) -> bool {
        self.output_tokens <= u64::from(cap)
            && self.total_tokens <= MAX_REPORTED_TOKENS
            && self.input_tokens.checked_add(self.output_tokens) == Some(self.total_tokens)
    }
}

/// Sealed one-shot observation. Untrusted text must be rendered inertly.
/// No Debug/Serialize/Clone. Receipt digest is not a unique execution ID.
pub struct OpenAiTextOutcome {
    status: OpenAiTextStatus,
    review_digest: String,
    text: Option<Zeroizing<String>>,
    usage: Option<OpenAiReportedUsage>,
}
impl OpenAiTextOutcome {
    pub fn status(&self) -> OpenAiTextStatus {
        self.status
    }
    pub fn review_digest(&self) -> &str {
        &self.review_digest
    }
    pub fn text(&self) -> Option<&str> {
        self.text.as_ref().map(|text| text.as_str())
    }
    pub fn usage(&self) -> Option<&OpenAiReportedUsage> {
        self.usage.as_ref()
    }
}

struct HttpReply {
    status: u16,
    content_type: Option<String>,
    encoding: Option<String>,
    body: Vec<u8>,
}
trait TextTransport {
    fn post(&mut self, endpoint: &str, authorization: &str, body: &[u8]) -> Result<HttpReply, ()>;
}

#[derive(Deserialize)]
struct Response {
    object: String,
    status: String,
    model: String,
    output: Vec<Item>,
    usage: Option<WireUsage>,
    // Optional response echoes. A contradiction to the exact approved
    // request prevents treating the response as completed. Omitted fields
    // remain unknown; they do not establish provider retention guarantees.
    store: Option<bool>,
    stream: Option<bool>,
    background: Option<bool>,
    previous_response_id: Option<serde_json::Value>,
    conversation: Option<serde_json::Value>,
    instructions: Option<serde_json::Value>,
    tools: Option<Vec<serde_json::Value>>,
    max_output_tokens: Option<u32>,
    error: Option<serde_json::Value>,
    incomplete_details: Option<serde_json::Value>,
}
#[derive(Deserialize)]
struct WireUsage {
    input_tokens: u64,
    output_tokens: u64,
    total_tokens: u64,
}
impl From<WireUsage> for OpenAiReportedUsage {
    fn from(value: WireUsage) -> Self {
        Self {
            input_tokens: value.input_tokens,
            output_tokens: value.output_tokens,
            total_tokens: value.total_tokens,
        }
    }
}
#[derive(Deserialize)]
struct Item {
    #[serde(rename = "type")]
    kind: String,
    role: Option<String>,
    status: Option<String>,
    content: Option<Vec<Content>>,
}
#[derive(Deserialize)]
struct Content {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}
fn unknown(review: &OpenAiTextReview) -> OpenAiTextOutcome {
    OpenAiTextOutcome {
        status: OpenAiTextStatus::Unknown,
        review_digest: review.digest.clone(),
        text: None,
        usage: None,
    }
}
fn rejected(review: &OpenAiTextReview) -> OpenAiTextOutcome {
    OpenAiTextOutcome {
        status: OpenAiTextStatus::Rejected,
        review_digest: review.digest.clone(),
        text: None,
        usage: None,
    }
}
fn json_content_type(value: Option<&str>) -> bool {
    value.is_some_and(|ty| {
        ty.eq_ignore_ascii_case("application/json")
            || ty.eq_ignore_ascii_case("application/json; charset=utf-8")
    })
}
fn parse_response(reply: HttpReply, grant: &AuthorizedOpenAiText) -> OpenAiTextOutcome {
    let review = &grant.review;
    // Explicit HTTP rejection categories only. Never return raw provider errors.
    if matches!(reply.status, 400 | 401 | 403 | 404 | 422 | 429) {
        return rejected(review);
    }
    if reply.status != 200
        || !json_content_type(reply.content_type.as_deref())
        || reply
            .encoding
            .as_deref()
            .is_some_and(|e| !e.eq_ignore_ascii_case("identity"))
        || reply.body.len() > MAX_RESPONSE_BYTES
    {
        return unknown(review);
    }
    let bytes = Zeroizing::new(reply.body);
    let Ok(raw) = std::str::from_utf8(&bytes) else {
        return unknown(review);
    };
    if raw.contains(grant.credential.0.as_str()) {
        return unknown(review);
    }
    let Ok(response) = serde_json::from_str::<Response>(raw) else {
        return unknown(review);
    };
    if response.object != "response"
        || response.model != review.model
        || response.output.len() > MAX_ITEMS
        || response.store == Some(true)
        || response.stream == Some(true)
        || response.background == Some(true)
        || response.previous_response_id.is_some()
        || response.conversation.is_some()
        || response.instructions.is_some()
        || response
            .tools
            .as_ref()
            .is_some_and(|tools| !tools.is_empty())
        || response
            .max_output_tokens
            .is_some_and(|cap| cap != review.max_output_tokens)
    {
        return unknown(review);
    }
    let status = match response.status.as_str() {
        "completed" => OpenAiTextStatus::Completed,
        "incomplete" => OpenAiTextStatus::Incomplete,
        "failed" | "cancelled" => return rejected(review),
        _ => return unknown(review),
    };
    if response.error.is_some()
        || (status == OpenAiTextStatus::Completed && response.incomplete_details.is_some())
    {
        return unknown(review);
    }
    let usage = response.usage.map(OpenAiReportedUsage::from);
    if usage
        .as_ref()
        .is_some_and(|usage| !usage.valid(review.max_output_tokens))
    {
        return unknown(review);
    }
    let mut combined = Zeroizing::new(String::new());
    let mut count = 0usize;
    for item in response.output {
        match item.kind.as_str() {
            // Reasoning items are intentionally discarded, never rendered.
            "reasoning" => continue,
            "message"
                if item.role.as_deref() == Some("assistant")
                    && (item.status.as_deref() == Some("completed")
                        || (status == OpenAiTextStatus::Incomplete
                            && item.status.as_deref() == Some("incomplete"))) => {}
            _ => return unknown(review),
        }
        let Some(content) = item.content else {
            return unknown(review);
        };
        for part in content {
            count += 1;
            if count > MAX_ITEMS {
                return unknown(review);
            }
            if part.kind == "refusal" {
                continue;
            }
            if part.kind != "output_text" {
                return unknown(review);
            }
            let Some(text) = part.text else {
                return unknown(review);
            };
            if !valid_text(&text)
                || credential_shaped(&text)
                || text.contains(grant.credential.0.as_str())
                || combined.len().saturating_add(text.len()) > MAX_OUTPUT_BYTES
            {
                return unknown(review);
            }
            combined.push_str(&text);
        }
    }
    // A credential can be split across content items. Check the exact
    // assembled display text before retaining it.
    if combined.contains(grant.credential.0.as_str()) || credential_shaped(&combined) {
        return unknown(review);
    }
    OpenAiTextOutcome {
        status,
        review_digest: review.digest.clone(),
        text: (!combined.is_empty()).then_some(combined),
        usage,
    }
}
fn execute_with_transport(
    grant: AuthorizedOpenAiText,
    transport: &mut impl TextTransport,
) -> Result<OpenAiTextOutcome, OpenAiResponseError> {
    if log::STATIC_MAX_LEVEL != log::LevelFilter::Off {
        return Err(OpenAiResponseError::LoggingUnsafe);
    }
    let bearer = grant.credential.bearer();
    let reply = transport.post(RESPONSE_ENDPOINT, &bearer, &grant.review.body);
    drop(bearer);
    Ok(match reply {
        Ok(reply) => parse_response(reply, &grant),
        Err(()) => unknown(&grant.review),
    })
}
struct HardenedTextHttps;
impl TextTransport for HardenedTextHttps {
    fn post(&mut self, endpoint: &str, authorization: &str, body: &[u8]) -> Result<HttpReply, ()> {
        if endpoint != RESPONSE_ENDPOINT {
            return Err(());
        }
        let agent: ureq::Agent = https_config().into();
        let mut header = ureq::http::HeaderValue::from_str(authorization).map_err(|_| ())?;
        header.set_sensitive(true);
        let mut response = agent
            .post(RESPONSE_ENDPOINT)
            .header("Authorization", header)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .header("Accept-Encoding", "identity")
            .header("Cache-Control", "no-cache, no-store")
            .header("User-Agent", "Agent-Rescue-Host-Text")
            .send(body)
            .map_err(|_| ())?;
        let status = response.status().as_u16();
        // Do not read arbitrary error bodies.
        if status != 200 {
            return Ok(HttpReply {
                status,
                content_type: None,
                encoding: None,
                body: vec![],
            });
        }
        let content_type = unique_header(response.headers(), "content-type").map_err(|_| ())?;
        let encoding = unique_header(response.headers(), "content-encoding").map_err(|_| ())?;
        if !json_content_type(content_type)
            || encoding.is_some_and(|v| !v.eq_ignore_ascii_case("identity"))
        {
            return Err(());
        }
        if let Some(declared) =
            unique_header(response.headers(), "content-length").map_err(|_| ())?
            && declared.parse::<u64>().map_err(|_| ())? > MAX_RESPONSE_BYTES as u64
        {
            return Err(());
        }
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES as u64)
            .read_to_vec()
            .map_err(|_| ())?;
        Ok(HttpReply {
            status,
            content_type: Some("application/json".into()),
            encoding: None,
            body,
        })
    }
}

/// One explicitly paid approved request; no automatic retry or tool use.
pub fn execute_openai_text(
    grant: AuthorizedOpenAiText,
) -> Result<OpenAiTextOutcome, OpenAiResponseError> {
    execute_with_transport(grant, &mut HardenedTextHttps)
}

/// Exercise the actual sealed adapter boundary against a one-call synthetic
/// transport, using the exact owned authorization. Never available outside tests.
#[cfg(test)]
pub(crate) fn execute_openai_text_fixture(
    grant: AuthorizedOpenAiText,
    status: OpenAiTextStatus,
) -> Result<OpenAiTextOutcome, OpenAiResponseError> {
    struct Fixture {
        body: Zeroizing<Vec<u8>>,
        bearer: Zeroizing<String>,
        reply: Option<Result<HttpReply, ()>>,
    }
    impl TextTransport for Fixture {
        fn post(
            &mut self,
            endpoint: &str,
            authorization: &str,
            body: &[u8],
        ) -> Result<HttpReply, ()> {
            assert_eq!(endpoint, RESPONSE_ENDPOINT);
            assert!(authorization == self.bearer.as_str());
            assert!(body == self.body.as_slice());
            self.reply.take().expect("unexpected adapter retry")
        }
    }
    let reply = match status {
        OpenAiTextStatus::Completed | OpenAiTextStatus::Incomplete => {
            let status = if status == OpenAiTextStatus::Completed {
                "completed"
            } else {
                "incomplete"
            };
            let data = serde_json::json!({"object":"response","status":status,"model":grant.review.model(),
                  "output":[{"type":"message","role":"assistant","status":"completed",
                  "content":[{"type":"output_text","text":"synthetic private response"}]}]});
            Ok(HttpReply {
                status: 200,
                content_type: Some("application/json".into()),
                encoding: None,
                body: serde_json::to_vec(&data).expect("fixture encoding"),
            })
        }
        OpenAiTextStatus::Rejected => Ok(HttpReply {
            status: 429,
            content_type: None,
            encoding: None,
            body: vec![],
        }),
        OpenAiTextStatus::Unknown => Err(()),
    };
    let mut fixture = Fixture {
        body: Zeroizing::new(grant.review.body.to_vec()),
        bearer: grant.credential.bearer(),
        reply: Some(reply),
    };
    let result = execute_with_transport(grant, &mut fixture);
    assert!(fixture.reply.is_none(), "adapter did not dispatch fixture");
    result
}

#[cfg(test)]
#[allow(dead_code)]
pub(crate) fn fixture_text_outcome(
    status: OpenAiTextStatus,
    include_usage: bool,
) -> OpenAiTextOutcome {
    tests::fixture_text_outcome(status, include_usage)
}

#[cfg(test)]
mod tests {
    use super::*;
    const TOKEN: &str = "fixture-only-not-real-key";
    const INPUT: &str = "private prompt fixture\r\n";
    const MODEL: &str = "fixture-model";

    struct Fake {
        reply: Option<Result<HttpReply, ()>>,
        calls: usize,
    }
    impl TextTransport for Fake {
        fn post(
            &mut self,
            endpoint: &str,
            authorization: &str,
            body: &[u8],
        ) -> Result<HttpReply, ()> {
            assert_eq!(endpoint, RESPONSE_ENDPOINT);
            assert!(authorization == format!("Bearer {TOKEN}"));
            let parsed: serde_json::Value = serde_json::from_slice(body).unwrap();
            assert_eq!(
                parsed,
                serde_json::json!({"model":MODEL,"input":INPUT,"max_output_tokens":32,"store":false,"stream":false})
            );
            self.calls += 1;
            self.reply.take().expect("unexpected retry")
        }
    }
    fn grant() -> AuthorizedOpenAiText {
        let review = OpenAiTextReview::prepare(MODEL, INPUT, 32).unwrap();
        let digest = review.digest().to_owned();
        review
            .confirm(&digest, OpenAiHostCredential::new(TOKEN.into()).unwrap())
            .unwrap()
    }
    fn response(status: &str, include_usage: bool) -> serde_json::Value {
        let mut value = serde_json::json!({"object":"response","status":status,"model":MODEL,
            "output":[{"type":"reasoning"},{"type":"message","role":"assistant","status":"completed",
                "content":[{"type":"output_text","text":"fixture "},{"type":"output_text","text":"answer\n"}]}]});
        if include_usage {
            value["usage"] =
                serde_json::json!({"input_tokens":12,"output_tokens":3,"total_tokens":15});
        }
        value
    }
    fn fake(value: serde_json::Value) -> Fake {
        Fake {
            reply: Some(Ok(HttpReply {
                status: 200,
                content_type: Some("application/json".into()),
                encoding: None,
                body: serde_json::to_vec(&value).unwrap(),
            })),
            calls: 0,
        }
    }
    pub(super) fn fixture_text_outcome(
        status: OpenAiTextStatus,
        include_usage: bool,
    ) -> OpenAiTextOutcome {
        let mut transport = match status {
            OpenAiTextStatus::Completed => fake(response("completed", include_usage)),
            OpenAiTextStatus::Incomplete => fake(response("incomplete", include_usage)),
            OpenAiTextStatus::Rejected => Fake {
                reply: Some(Ok(HttpReply {
                    status: 429,
                    content_type: None,
                    encoding: None,
                    body: vec![],
                })),
                calls: 0,
            },
            OpenAiTextStatus::Unknown => Fake {
                reply: Some(Err(())),
                calls: 0,
            },
        };
        execute_with_transport(grant(), &mut transport).unwrap()
    }

    #[test]
    fn reviewed_paid_request_is_exact_and_one_shot() {
        let review = OpenAiTextReview::prepare(MODEL, INPUT, 32).unwrap();
        assert_eq!(review.input(), INPUT);
        assert_ne!(
            review.digest(),
            OpenAiTextReview::prepare(MODEL, "private prompt fixture\n", 32)
                .unwrap()
                .digest()
        );
        assert_ne!(
            review.digest(),
            OpenAiTextReview::prepare(MODEL, INPUT, 33)
                .unwrap()
                .digest()
        );
        assert_ne!(
            review.digest(),
            OpenAiTextReview::prepare("different-model", INPUT, 32)
                .unwrap()
                .digest()
        );
        assert!(
            review
                .confirm("wrong", OpenAiHostCredential::new(TOKEN.into()).unwrap())
                .is_err()
        );
        let mut transport = fake(response("completed", true));
        let g = grant();
        let digest = g.review.digest.clone();
        let outcome = execute_with_transport(g, &mut transport).unwrap();
        assert_eq!(transport.calls, 1);
        assert_eq!(outcome.review_digest(), digest);
        assert_eq!(outcome.status(), OpenAiTextStatus::Completed);
        assert_eq!(outcome.text(), Some("fixture answer\n"));
        let usage = outcome.usage().unwrap();
        assert_eq!(
            (
                usage.input_tokens(),
                usage.output_tokens(),
                usage.total_tokens()
            ),
            (12, 3, 15)
        );
        let partial = fixture_text_outcome(OpenAiTextStatus::Incomplete, false);
        assert_eq!(partial.status(), OpenAiTextStatus::Incomplete);
        assert!(partial.usage().is_none());
    }
    #[test]
    fn input_bounds_and_secret_guards_precede_dispatch() {
        for cap in [0, 15, 513] {
            assert!(OpenAiTextReview::prepare(MODEL, INPUT, cap).is_err());
        }
        assert!(OpenAiTextReview::prepare(MODEL, &"é".repeat(2049), 32).is_err());
        assert!(OpenAiTextReview::prepare(MODEL, "\0", 32).is_err());
        assert!(OpenAiTextReview::prepare("sk-fixture", INPUT, 32).is_err());
        assert!(OpenAiTextReview::prepare(MODEL, "paste sk-fixture here", 32).is_err());
        let review = OpenAiTextReview::prepare(MODEL, TOKEN, 32).unwrap();
        let digest = review.digest().to_owned();
        assert!(
            review
                .confirm(&digest, OpenAiHostCredential::new(TOKEN.into()).unwrap())
                .is_err()
        );
        assert!(
            OpenAiTextReview::prepare(
                MODEL,
                &"x".repeat(MAX_OPENAI_INPUT_BYTES),
                MIN_OPENAI_OUTPUT_TOKENS
            )
            .is_ok()
        );
    }
    #[test]
    fn known_token_shapes_beyond_openai_are_denied_before_review() {
        for value in [
            "ghp_fixture",
            "github_pat_fixture",
            "xoxb-fixture",
            "xoxp-fixture",
            "AIzaFixture",
            "sk-ant-fixture",
            "Authorization: Bearer arbitrary-secret",
        ] {
            assert_eq!(
                OpenAiTextReview::prepare(MODEL, &format!("prefix {value}"), 32).err(),
                Some(OpenAiResponseError::CredentialInRequest)
            );
        }
        // Ordinary words with an embedded sk- substring aren't token labels.
        assert!(OpenAiTextReview::prepare(MODEL, "task-based review", 32).is_ok());
    }
    #[test]
    fn post_errors_are_never_retried_or_misrepresented() {
        for (code, expected) in [
            (400, OpenAiTextStatus::Rejected),
            (401, OpenAiTextStatus::Rejected),
            (429, OpenAiTextStatus::Rejected),
            (302, OpenAiTextStatus::Unknown),
            (500, OpenAiTextStatus::Unknown),
        ] {
            let mut transport = Fake {
                reply: Some(Ok(HttpReply {
                    status: code,
                    content_type: None,
                    encoding: None,
                    body: TOKEN.as_bytes().to_vec(),
                })),
                calls: 0,
            };
            let outcome = execute_with_transport(grant(), &mut transport).unwrap();
            assert_eq!(outcome.status(), expected);
            assert!(outcome.text().is_none() && outcome.usage().is_none());
            assert_eq!(transport.calls, 1);
        }
        let mut transport = Fake {
            reply: Some(Err(())),
            calls: 0,
        };
        assert_eq!(
            execute_with_transport(grant(), &mut transport)
                .unwrap()
                .status(),
            OpenAiTextStatus::Unknown
        );
        assert_eq!(transport.calls, 1);
    }
    #[test]
    fn contradictory_response_scope_or_terminal_error_remains_unknown() {
        // Explicit provider echoes conflicting with the reviewed five-field
        // request cannot establish that the observed response matches it.
        for (field, value) in [
            ("store", serde_json::json!(true)),
            ("background", serde_json::json!(true)),
            ("stream", serde_json::json!(true)),
            ("conversation", serde_json::json!({"id":"other-context"})),
            ("previous_response_id", serde_json::json!("other-response")),
            ("instructions", serde_json::json!("unreviewed context")),
            (
                "tools",
                serde_json::json!([{"type":"function","name":"unreviewed"}]),
            ),
            ("max_output_tokens", serde_json::json!(64)),
            ("error", serde_json::json!({"code":"fixture-failure"})),
            (
                "incomplete_details",
                serde_json::json!({"reason":"max_output_tokens"}),
            ),
        ] {
            let mut value_response = response("completed", true);
            value_response[field] = value;
            let mut transport = fake(value_response);
            let result = execute_with_transport(grant(), &mut transport).unwrap();
            assert_eq!(result.status(), OpenAiTextStatus::Unknown);
            assert!(result.text().is_none() && result.usage().is_none());
            assert_eq!(transport.calls, 1);
        }
    }
    #[test]
    fn legal_response_echoes_and_discarded_reasoning_refusal_are_inert() {
        let mut value = response("completed", true);
        value["store"] = false.into();
        value["background"] = false.into();
        value["previous_response_id"] = serde_json::Value::Null;
        value["instructions"] = serde_json::Value::Null;
        value["tools"] = serde_json::json!([]);
        value["max_output_tokens"] = 32.into();
        value["error"] = serde_json::Value::Null;
        value["incomplete_details"] = serde_json::Value::Null;
        value["output"][0]["summary"] =
            serde_json::json!([{"type":"summary_text","text":"never rendered"}]);
        value["output"][1]["content"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"type":"refusal","refusal":"never rendered"}));
        let mut transport = fake(value);
        let result = execute_with_transport(grant(), &mut transport).unwrap();
        assert_eq!(result.status(), OpenAiTextStatus::Completed);
        assert_eq!(result.text(), Some("fixture answer\n"));
        assert_eq!(result.usage().unwrap().total_tokens(), 15);
        assert_eq!(transport.calls, 1);
    }
    #[test]
    fn escaped_and_split_key_echoes_and_content_budget_fail_closed() {
        let escaped = br#"{"object":"response","status":"completed","model":"fixture-model","output":[{"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":"\u0066ixture-only-"},{"type":"output_text","text":"not-real-key"}]}]}"#;
        assert!(!std::str::from_utf8(escaped).unwrap().contains(TOKEN));
        let mut transport = Fake {
            reply: Some(Ok(HttpReply {
                status: 200,
                content_type: Some("application/json".into()),
                encoding: None,
                body: escaped.to_vec(),
            })),
            calls: 0,
        };
        assert_eq!(
            execute_with_transport(grant(), &mut transport)
                .unwrap()
                .status(),
            OpenAiTextStatus::Unknown
        );
        let mut value = response("completed", true);
        value["output"][1]["content"] = serde_json::Value::Array(
            (0..=MAX_ITEMS)
                .map(|_| serde_json::json!({"type":"output_text","text":"x"}))
                .collect(),
        );
        let mut transport = fake(value);
        assert_eq!(
            execute_with_transport(grant(), &mut transport)
                .unwrap()
                .status(),
            OpenAiTextStatus::Unknown
        );
        let mut value = response("completed", true);
        value["output"][1]["content"][0]["text"] = "x".repeat(MAX_OUTPUT_BYTES + 1).into();
        let mut transport = fake(value);
        assert_eq!(
            execute_with_transport(grant(), &mut transport)
                .unwrap()
                .status(),
            OpenAiTextStatus::Unknown
        );
    }

    #[test]
    fn malformed_output_usage_echoes_and_unrequested_items_fail_closed() {
        let mut cases = Vec::new();
        let mut invalid = response("completed", true);
        invalid["usage"]["total_tokens"] = 100.into();
        cases.push(invalid);
        let mut invalid = response("completed", true);
        invalid["usage"] =
            serde_json::json!({"input_tokens":12,"output_tokens":33,"total_tokens":45});
        cases.push(invalid);
        let mut invalid = response("completed", true);
        invalid["model"] = "wrong-model".into();
        cases.push(invalid);
        let mut invalid = response("completed", true);
        invalid["output"][1]["role"] = "user".into();
        cases.push(invalid);
        let mut invalid = response("completed", true);
        invalid["output"][0]["type"] = "function_call".into();
        cases.push(invalid);
        let mut invalid = response("completed", true);
        invalid["output"][1]["content"][0]["text"] = TOKEN.into();
        cases.push(invalid);
        let mut invalid = response("completed", true);
        invalid["output"][1]["content"][0]["text"] = TOKEN[..10].into();
        invalid["output"][1]["content"][1]["text"] = TOKEN[10..].into();
        cases.push(invalid);
        let mut invalid = response("completed", true);
        invalid["output"][1]["content"][0]["text"] = "sk-fixture".into();
        cases.push(invalid);
        for value in cases {
            let mut transport = fake(value);
            let outcome = execute_with_transport(grant(), &mut transport).unwrap();
            assert_eq!(outcome.status(), OpenAiTextStatus::Unknown);
            assert!(outcome.text().is_none() && outcome.usage().is_none());
            assert_eq!(transport.calls, 1);
        }
        let mut transport = Fake {
            reply: Some(Ok(HttpReply {
                status: 200,
                content_type: Some("application/json".into()),
                encoding: None,
                body: vec![0; MAX_RESPONSE_BYTES + 1],
            })),
            calls: 0,
        };
        assert_eq!(
            execute_with_transport(grant(), &mut transport)
                .unwrap()
                .status(),
            OpenAiTextStatus::Unknown
        );
    }
}
